//! NovelBin source plugin for Taishan.
//!
//! NovelBin serves its catalogue as static JSON behind the BunnyCDN pull zone
//! `https://boxnovela.b-cdn.net`. The zone rejects requests that do not carry a NovelBin `Origin`,
//! so every request sends browser-like `Origin` and `Referer` headers.

use scraper::{ElementRef, Html};
use serde::{Deserialize, Deserializer};
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, cover, http};

const SITE: &str = "https://novelbin.xyz";
const SITE_REFERER: &str = "https://novelbin.xyz/";
const CDN: &str = "https://boxnovela.b-cdn.net";
const PAGE_SIZE: usize = 50;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct NovelBin;

#[derive(Debug, Deserialize)]
struct ListNovel {
    #[serde(default)]
    title: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    cover: Option<String>,
    #[serde(default)]
    alternative_titles: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ListPage {
    #[serde(default)]
    data: Vec<ListNovel>,
}

/// The popular list is a bare array while the paged lists are objects with `data`.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum NovelList {
    Items(Vec<ListNovel>),
    Page(ListPage),
}

impl NovelList {
    fn into_items(self) -> Vec<ListNovel> {
        match self {
            NovelList::Items(items) => items,
            NovelList::Page(page) => page.data,
        }
    }
}

#[derive(Debug, Deserialize)]
struct NovelDetail {
    #[serde(deserialize_with = "string_or_number")]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    cover: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    genres: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct ChapterEntry {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    index: Option<u32>,
    #[serde(default, rename = "tocIndex")]
    toc_index: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct ChapterContent {
    #[serde(default)]
    content: Option<String>,
}

fn string_or_number<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum IdValue {
        Number(u64),
        Text(String),
    }

    Ok(match IdValue::deserialize(deserializer)? {
        IdValue::Number(number) => number.to_string(),
        IdValue::Text(text) => text,
    })
}

/// Split a path (or full URL) into its non-empty segments, ignoring query and fragment.
fn path_segments(path: &str) -> Vec<&str> {
    path.split(['/', '?', '#'])
        .filter(|segment| !segment.is_empty())
        .collect()
}

fn marker_index(segments: &[&str], markers: &[&str]) -> Option<usize> {
    segments.iter().position(|segment| {
        markers
            .iter()
            .any(|marker| segment.eq_ignore_ascii_case(marker))
    })
}

/// Validate the percent-encoded slug so it can be placed into a CDN path unchanged.
fn checked_slug(slug: &str) -> Result<String, String> {
    let slug = slug.trim();
    if slug.is_empty() {
        return Err("NovelBin novel path is missing a slug.".into());
    }
    if !slug
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '%' | '~'))
    {
        return Err(format!("Invalid NovelBin novel slug: {slug}"));
    }
    Ok(slug.to_string())
}

/// Extract the novel slug from `novel/<slug>` paths (full URLs are accepted too).
fn novel_slug(path: &str) -> Result<String, String> {
    let segments = path_segments(path);
    if let Some(index) = marker_index(&segments, &["novel", "read", "b"]) {
        return checked_slug(segments.get(index + 1).copied().unwrap_or_default());
    }
    if segments.len() == 1 {
        return checked_slug(segments[0]);
    }
    Err(format!("Invalid NovelBin novel path: {path}"))
}

/// Parse `read/<slug>/chapter-<n>` into the slug and the 1-based chapter number.
fn chapter_parts(path: &str) -> Result<(String, u32), String> {
    let segments = path_segments(path);
    if segments.len() < 2 {
        return Err(format!("Invalid NovelBin chapter path: {path}"));
    }
    let slug_index = marker_index(&segments, &["read", "novel", "b"])
        .ok_or_else(|| format!("Invalid NovelBin chapter path: {path}"))?;
    let slug = checked_slug(segments.get(slug_index + 1).copied().unwrap_or_default())?;

    let last = segments
        .last()
        .copied()
        .ok_or_else(|| format!("Invalid NovelBin chapter path: {path}"))?;
    let number = last
        .strip_prefix("chapter-")
        .or_else(|| last.strip_prefix("Chapter-"))
        .unwrap_or(last)
        .split(['-', '_'])
        .next()
        .unwrap_or_default();
    let number: u32 = number
        .parse()
        .ok()
        .filter(|number| *number > 0)
        .ok_or_else(|| format!("Invalid NovelBin chapter path: {path}"))?;

    Ok((slug, number))
}

fn is_challenge_page(body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    [
        "just a moment",
        "cf-mitigated",
        "checking your browser",
        "enable javascript and cookies",
        "attention required! | cloudflare",
        "/cdn-cgi/challenge-platform",
    ]
    .iter()
    .any(|marker| body.contains(marker))
}

fn is_html_page(body: &str) -> bool {
    let body = body.trim_start().to_ascii_lowercase();
    body.starts_with("<!doctype html") || body.starts_with("<html")
}

fn is_missing(error: &str) -> bool {
    error.contains("status code 403") || error.contains("status code 404")
}

fn is_skipped_element(name: &str) -> bool {
    matches!(
        name,
        "script"
            | "style"
            | "noscript"
            | "template"
            | "iframe"
            | "svg"
            | "nav"
            | "header"
            | "footer"
            | "form"
            | "button"
            | "select"
            | "input"
    )
}

fn is_block_element(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "aside"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "blockquote"
            | "pre"
            | "table"
            | "thead"
            | "tbody"
            | "tr"
            | "td"
            | "th"
            | "figure"
            | "figcaption"
            | "hr"
    )
}

fn end_block(out: &mut String) {
    if out.is_empty() {
        return;
    }
    while !out.ends_with("\n\n") {
        out.push('\n');
    }
}

fn push_node_text(element: ElementRef<'_>, out: &mut String) {
    for child in element.children() {
        match child.value() {
            scraper::Node::Text(text) => out.push_str(&text.text),
            scraper::Node::Element(element) => {
                let name = element.name();
                if is_skipped_element(name) {
                    continue;
                }
                if name == "br" {
                    out.push('\n');
                    continue;
                }
                let block = is_block_element(name);
                if block {
                    end_block(out);
                }
                if let Some(child) = ElementRef::wrap(child) {
                    push_node_text(child, out);
                }
                if block {
                    end_block(out);
                }
            }
            _ => {}
        }
    }
}

fn normalize_text(raw: &str) -> String {
    let mut out = String::new();
    let mut pending_blank = false;
    for line in raw.split('\n') {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            if !out.is_empty() {
                pending_blank = true;
            }
        } else {
            if pending_blank {
                out.push_str("\n\n");
                pending_blank = false;
            } else if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&line);
        }
    }
    out
}

/// Convert the chapter HTML returned by the CDN into plain text with blank lines between blocks.
fn html_to_text(html: &str) -> String {
    let fragment = Html::parse_fragment(html);
    let mut out = String::new();
    push_node_text(fragment.root_element(), &mut out);
    normalize_text(&out)
}

fn cover_url(raw: Option<String>) -> Option<String> {
    cover::resolve(SITE, raw.as_deref())
}

fn status_name(status: Option<&str>) -> Option<String> {
    let status = status?.trim();
    if status.is_empty() {
        return None;
    }
    Some(
        match status.to_ascii_lowercase().as_str() {
            "ongoing" => "Ongoing",
            "completed" | "complete" => "Completed",
            "hiatus" | "on hiatus" => "On Hiatus",
            "dropped" | "cancelled" | "canceled" => "Cancelled",
            _ => status,
        }
        .to_string(),
    )
}

fn to_novel_item(novel: ListNovel) -> Option<NovelItem> {
    let slug = novel.slug.trim();
    if slug.is_empty() {
        return None;
    }
    let name = novel.title.trim();
    Some(NovelItem {
        name: if name.is_empty() {
            slug.to_string()
        } else {
            name.to_string()
        },
        path: format!("novel/{slug}"),
        cover: cover_url(novel.cover),
    })
}

fn to_novel_items(novels: Vec<ListNovel>) -> Vec<NovelItem> {
    novels.into_iter().filter_map(to_novel_item).collect()
}

impl NovelBin {
    fn fetch_json<T>(&self, file: &str) -> Result<Option<T>, String>
    where
        T: for<'de> Deserialize<'de>,
    {
        let url = format!("{CDN}/{file}");
        let body =
            match http::get_with_headers(&url, &[("Referer", SITE_REFERER), ("Origin", SITE)]) {
                Ok(body) => body,
                Err(error) => {
                    // The pull zone answers 403/404 for files that do not exist.
                    if is_missing(&error) {
                        return Ok(None);
                    }
                    return Err(format!("NovelBin request failed for {file}: {error}"));
                }
            };
        if is_challenge_page(&body) {
            return Err(
                "NovelBin is showing a security check. Open https://novelbin.xyz/ in a browser to pass it, then try again."
                    .into(),
            );
        }
        if is_html_page(&body) {
            return Err(format!(
                "NovelBin returned a web page instead of data for {file}; the source is blocked or its CDN address changed."
            ));
        }
        serde_json::from_str(&body)
            .map(Some)
            .map_err(|error| format!("NovelBin returned invalid data for {file}: {error}"))
    }

    /// The site reads `web_` files first and falls back to the plain names.
    fn fetch_list<T>(&self, name: &str) -> Result<Option<T>, String>
    where
        T: for<'de> Deserialize<'de>,
    {
        if let Some(list) = self.fetch_json::<T>(&format!("lists/web_{name}.json"))? {
            return Ok(Some(list));
        }
        self.fetch_json(&format!("lists/{name}.json"))
    }

    fn detail(&self, slug: &str) -> Result<NovelDetail, String> {
        self.fetch_json::<NovelDetail>(&format!("novel/{slug}.json"))?
            .ok_or_else(|| {
                "NovelBin could not find that novel; it may have been removed or the source is blocking automated requests."
                    .to_string()
            })
    }

    fn chapters(&self, novel_id: &str) -> Result<Vec<ChapterEntry>, String> {
        Ok(self
            .fetch_json::<Vec<ChapterEntry>>(&format!("chapters/{novel_id}.json"))?
            .unwrap_or_default())
    }
}

impl Source for NovelBin {
    fn popular(&self, page: u32, latest: bool) -> Result<Vec<NovelItem>, String> {
        let page = page.max(1);
        if latest {
            let list = self.fetch_list::<NovelList>(&format!("latest_{page}"))?;
            return Ok(list
                .map(NovelList::into_items)
                .map(to_novel_items)
                .unwrap_or_default());
        }
        // The popular list is a single, unpaged list.
        if page > 1 {
            return Ok(Vec::new());
        }
        let list = self.fetch_list::<NovelList>("popular")?.ok_or_else(|| {
            "NovelBin has no popular list available right now; the source may be blocking automated requests."
                .to_string()
        })?;
        Ok(to_novel_items(list.into_items()))
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Vec::new());
        }
        // The site searches one client-side index; it is large, so fetch it only when needed.
        let index = self
            .fetch_list::<Vec<ListNovel>>("search")?
            .ok_or_else(|| "NovelBin could not load its search index.".to_string())?;
        let skip = ((page.max(1) - 1) as usize).saturating_mul(PAGE_SIZE);
        Ok(to_novel_items(
            index
                .into_iter()
                .filter(|novel| {
                    novel.title.to_lowercase().contains(&needle)
                        || novel
                            .alternative_titles
                            .as_deref()
                            .is_some_and(|titles| titles.to_lowercase().contains(&needle))
                })
                .skip(skip)
                .take(PAGE_SIZE)
                .collect(),
        ))
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let slug = novel_slug(path)?;
        let detail = self.detail(&slug)?;

        let mut chapters: Vec<(u32, String)> = self
            .chapters(&detail.id)?
            .into_iter()
            .enumerate()
            .map(|(position, chapter)| {
                let index = chapter
                    .index
                    .or(chapter.toc_index)
                    .unwrap_or(position as u32);
                let title = chapter.title.unwrap_or_default();
                let name = if title.trim().is_empty() {
                    format!("Chapter {}", index + 1)
                } else {
                    title.trim().to_string()
                };
                (index, name)
            })
            .collect();
        chapters.sort_by_key(|(index, _)| *index);

        Ok(SourceNovel {
            name: if detail.title.trim().is_empty() {
                slug.clone()
            } else {
                detail.title.trim().to_string()
            },
            path: path.to_string(),
            cover: cover_url(detail.cover),
            author: detail
                .author
                .map(|author| author.trim().to_string())
                .filter(|author| !author.is_empty()),
            artist: None,
            status: status_name(detail.status.as_deref()),
            genres: detail
                .genres
                .map(|genres| genres.join(", "))
                .filter(|genres| !genres.is_empty()),
            summary: detail
                .description
                .as_deref()
                .map(html_to_text)
                .filter(|summary| !summary.is_empty()),
            total_pages: 0,
            chapters: chapters
                .into_iter()
                .map(|(index, name)| ChapterItem {
                    name,
                    path: format!("read/{slug}/chapter-{}", index + 1),
                    chapter_number: Some((index + 1) as f32),
                    release_time: None,
                    page: None,
                    scanlator: None,
                })
                .collect(),
        })
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let (slug, number) = chapter_parts(path)?;
        let detail = self.detail(&slug)?;
        let chapter = self
            .fetch_json::<ChapterContent>(&format!("read/{}/{}.json", detail.id, number - 1))?
            .ok_or_else(|| {
                "NovelBin could not load that chapter; it may have been removed or the source is blocking automated requests."
                    .to_string()
            })?;
        let text = chapter
            .content
            .as_deref()
            .map(html_to_text)
            .unwrap_or_default();
        if text.is_empty() {
            return Err("NovelBin returned a chapter without readable text.".into());
        }
        Ok(text)
    }
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(NovelBin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_novel_and_chapter_paths() {
        assert_eq!(
            novel_slug("novel/lord-of-the-mysteries").unwrap(),
            "lord-of-the-mysteries"
        );
        assert_eq!(
            novel_slug("/novel/lord-of-the-mysteries/").unwrap(),
            "lord-of-the-mysteries"
        );
        assert_eq!(
            novel_slug("https://novelbin.xyz/novel/lord-of-the-mysteries").unwrap(),
            "lord-of-the-mysteries"
        );
        assert_eq!(
            novel_slug("novel/there-is-no-world-for-%e2%96%a0%e2%96%a0").unwrap(),
            "there-is-no-world-for-%e2%96%a0%e2%96%a0"
        );
        assert_eq!(
            chapter_parts("read/lord-of-the-mysteries/chapter-12").unwrap(),
            ("lord-of-the-mysteries".to_string(), 12)
        );
        assert_eq!(
            chapter_parts("https://novelbin.xyz/read/lord-of-the-mysteries/chapter-1").unwrap(),
            ("lord-of-the-mysteries".to_string(), 1)
        );
        assert!(chapter_parts("read/lord-of-the-mysteries").is_err());
        assert!(chapter_parts("read/lord-of-the-mysteries/chapter-0").is_err());
        assert!(novel_slug("novel/not a slug").is_err());
    }

    #[test]
    fn cleans_chapter_html_into_paragraphs() {
        let html = concat!(
            "<h3>Chapter 1: Crimson</h3>",
            "<script>window.ads = true;</script>",
            "<p>Hello &amp; goodbye</p>",
            "<div>Second<br>line</div>",
            "<nav>Next chapter</nav>",
            "<p>   </p>",
            "<p><strong>Translator:</strong> Atlas</p>"
        );
        assert_eq!(
            html_to_text(html),
            "Chapter 1: Crimson\n\nHello & goodbye\n\nSecond\nline\n\nTranslator: Atlas"
        );
    }

    #[test]
    fn converts_plain_summary_text() {
        assert_eq!(
            html_to_text("First paragraph.\n\nSecond paragraph."),
            "First paragraph.\n\nSecond paragraph."
        );
    }

    #[test]
    fn detects_challenges_and_html_responses() {
        assert!(is_challenge_page(
            "<html><title>Just a moment...</title><body>Enable JavaScript and cookies to continue</body></html>"
        ));
        assert!(!is_challenge_page(
            "[{\"title\":\"Lord of the Mysteries\"}]"
        ));
        assert!(is_html_page("<!doctype html><html><body></body></html>"));
        assert!(!is_html_page("  [1, 2, 3]"));
    }

    #[test]
    fn reads_list_shapes() {
        let popular: NovelList =
            serde_json::from_str(r#"[{"title":"A","slug":"a","cover":"https://cdn/a.jpg"}]"#)
                .unwrap();
        assert_eq!(popular.into_items().len(), 1);

        let latest: NovelList = serde_json::from_str(
            r#"{"page":2,"has_more":true,"data":[{"title":"B","slug":"b","cover":null}]}"#,
        )
        .unwrap();
        let items = to_novel_items(latest.into_items());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].path, "novel/b");
        assert!(items[0].cover.is_none());
    }

    #[test]
    fn resolves_chapter_indexes() {
        let entries: Vec<ChapterEntry> = serde_json::from_str(
            r#"[
                {"title":"One","index":0,"tocIndex":0},
                {"title":"Two","tocIndex":1},
                {"title":"Three","index":2}
            ]"#,
        )
        .unwrap();
        let indexes: Vec<u32> = entries
            .iter()
            .enumerate()
            .map(|(position, chapter)| {
                chapter
                    .index
                    .or(chapter.toc_index)
                    .unwrap_or(position as u32)
            })
            .collect();
        assert_eq!(indexes, vec![0, 1, 2]);
    }

    #[test]
    fn accepts_string_and_numeric_novel_ids() {
        #[derive(Deserialize)]
        struct Wrapper {
            #[serde(deserialize_with = "string_or_number")]
            id: String,
        }
        let text: Wrapper = serde_json::from_str(r#"{"id":"29231"}"#).unwrap();
        assert_eq!(text.id, "29231");
        let number: Wrapper = serde_json::from_str(r#"{"id":29231}"#).unwrap();
        assert_eq!(number.id, "29231");
    }

    #[test]
    fn normalizes_status_and_covers() {
        assert_eq!(status_name(Some("Completed")).as_deref(), Some("Completed"));
        assert_eq!(status_name(Some("ongoing")).as_deref(), Some("Ongoing"));
        assert_eq!(status_name(Some(" ")), None);
        assert_eq!(
            cover_url(Some("//boxnovela.b-cdn.net/a.jpg".to_string())).as_deref(),
            Some("https://boxnovela.b-cdn.net/a.jpg")
        );
        assert_eq!(
            cover_url(Some("/img/a.jpg".to_string())).as_deref(),
            Some("https://novelbin.xyz/img/a.jpg")
        );
        assert_eq!(
            cover_url(Some("http://boxnovela.b-cdn.net/a.jpg".to_string())).as_deref(),
            Some("https://boxnovela.b-cdn.net/a.jpg")
        );
        assert_eq!(
            cover_url(Some("data:image/gif;base64,AAAA".to_string())),
            None
        );
        assert_eq!(
            cover_url(Some(
                "https://boxnovela.b-cdn.net/cover-not-available.png".to_string()
            )),
            None
        );
    }

    #[test]
    #[ignore = "requires network access to NovelBin"]
    fn live_popular_search_novel_and_chapter() {
        let plugin = NovelBin;

        let popular = plugin.popular(1, false).expect("popular list");
        assert!(!popular.is_empty());
        assert!(popular[0].path.starts_with("novel/"));

        let latest = plugin.popular(1, true).expect("latest list");
        assert!(!latest.is_empty());

        let results = plugin.search("lord of the mysteries", 1).expect("search");
        assert!(
            results
                .iter()
                .any(|novel| novel.name.eq_ignore_ascii_case("Lord of the Mysteries"))
        );

        let novel = plugin
            .novel("novel/lord-of-the-mysteries")
            .expect("novel detail");
        assert_eq!(novel.name, "Lord of the Mysteries");
        assert!(novel.author.is_some());
        assert!(novel.cover.is_some());
        assert_eq!(novel.status.as_deref(), Some("Completed"));
        assert!(novel.chapters.len() > 1_000);
        assert_eq!(novel.chapters[0].chapter_number, Some(1.0));
        assert_eq!(
            novel.chapters[0].path,
            "read/lord-of-the-mysteries/chapter-1"
        );

        let text = plugin
            .chapter("read/lord-of-the-mysteries/chapter-1")
            .expect("chapter text");
        assert!(text.len() > 1_000);
        assert!(text.contains("Crimson"));
        assert!(!text.contains('<'));
    }
}
