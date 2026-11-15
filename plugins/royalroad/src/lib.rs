//! Royal Road source plugin for Taishan.
//!
//! The site puts a Cloudflare browser check in front of every page, so each request carries the
//! full navigation header set a desktop Chrome sends. Novel pages embed their chapter list in a
//! `window.chapters` array, and chapter pages mark their anti-copy text with a page-specific
//! class whose inline CSS rule hides it.

use std::sync::LazyLock;

use ego_tree::NodeRef;
use scraper::{ElementRef, Html, Node, Selector};
use serde::Deserialize;
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, cover};

const SITE: &str = "https://www.royalroad.com";
const SEARCH_PATH: &str = "/fictions/search";

const HEADERS: &[(&str, &str)] = &[
    (
        "Accept",
        "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8",
    ),
    ("Accept-Language", "en-US,en;q=0.9"),
    (
        "sec-ch-ua",
        "\"Chromium\";v=\"131\", \"Not_A Brand\";v=\"24\", \"Google Chrome\";v=\"131\"",
    ),
    ("sec-ch-ua-mobile", "?0"),
    ("sec-ch-ua-platform", "\"Windows\""),
    ("Sec-Fetch-Dest", "document"),
    ("Sec-Fetch-Mode", "navigate"),
    ("Sec-Fetch-Site", "none"),
    ("Sec-Fetch-User", "?1"),
    ("Upgrade-Insecure-Requests", "1"),
];

/// Search filters accepted through a query string such as
/// `title=mother&tagsAdd=fantasy,litrpg&orderBy=popularity`.
const FILTER_KEYS: &[&str] = &[
    "title",
    "author",
    "keyword",
    "tagsAdd",
    "tagsRemove",
    "status",
    "type",
    "orderBy",
    "dir",
    "minPages",
    "maxPages",
    "minRating",
    "maxRating",
    "globalFilters",
];

static LIST_ITEM: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.fiction-list-item").expect("list item selector"));
static LIST_TITLE: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("h2.fiction-title a").expect("list title selector"));
static LIST_COVER: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("figure img").expect("list cover selector"));
static NOVEL_TITLE: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("h1").expect("title selector"));
static NOVEL_AUTHOR: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("div.fic-title a[href^=\"/profile/\"]").expect("author selector")
});
static NOVEL_COVER: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("img.thumbnail").expect("cover selector"));
static OG_IMAGE: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("meta[property=\"og:image\"]").expect("og image selector"));
static OG_TITLE: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("meta[property=\"og:title\"]").expect("og title selector"));
static DESCRIPTION: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("div.description div.hidden-content").expect("summary selector")
});
static DESCRIPTION_FALLBACK: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.description").expect("summary fallback selector"));
static SUMMARY_PARAGRAPH: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("p").expect("paragraph selector"));
static STATUS_LABEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.fiction-info span.label-sm").expect("status selector"));
static GENRE_LINK: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.fiction-info span.tags a").expect("genre selector"));
static CHAPTER_CONTENT: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.chapter-content").expect("chapter content selector"));
static AUTHOR_NOTE: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.author-note-portlet").expect("author note selector"));
static AUTHOR_NOTE_BODY: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.author-note").expect("author note body selector"));
static STYLE: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("style").expect("style selector"));

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawChapter {
    title: String,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    order: Option<f32>,
    url: String,
}

pub struct RoyalRoad;

impl RoyalRoad {
    fn get(&self, url: &str) -> Result<String, String> {
        let html = taishan_plugin_api::http::get_with_headers(url, HEADERS).map_err(|e| {
            let message = e.to_string();
            if message.contains("status code 403") {
                "Royal Road blocked the request with HTTP 403 (Cloudflare browser check). The plugin cannot pass the check from this client; open royalroad.com in a browser and try again.".to_string()
            } else {
                format!("Royal Road request failed: {message}")
            }
        })?;
        Self::check_block_page(&html)?;
        Ok(html)
    }

    fn check_block_page(html: &str) -> Result<(), String> {
        let head = html.get(..html.len().min(8_000)).unwrap_or(html);
        let lower = head.to_ascii_lowercase();
        if lower.contains("just a moment") || lower.contains("cf-mitigated") {
            return Err(
                "Royal Road blocked the request with a Cloudflare challenge. Open royalroad.com in a browser and try again."
                    .into(),
            );
        }
        if lower.contains("anubis_challenge") {
            return Err(
                "Royal Road requires its Anubis browser check. Open a Royal Road page in a browser and try again."
                    .into(),
            );
        }
        Ok(())
    }

    fn parse_novels(html: &str) -> Vec<NovelItem> {
        let document = Html::parse_document(html);
        document
            .select(&LIST_ITEM)
            .filter_map(Self::novel_item)
            .collect()
    }

    fn novel_item(item: ElementRef<'_>) -> Option<NovelItem> {
        let anchor = item.select(&LIST_TITLE).next()?;
        let path = normalize_novel_path(anchor.value().attr("href")?).ok()?;
        let name = anchor.text().collect::<String>();
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let cover = item.select(&LIST_COVER).next().and_then(cover_src);
        Some(NovelItem {
            name: name.to_string(),
            path,
            cover,
        })
    }

    fn parse_novel(&self, path: &str, html: &str) -> Result<SourceNovel, String> {
        let document = Html::parse_document(html);
        let name = document
            .select(&NOVEL_TITLE)
            .next()
            .map(|title| title.text().collect::<String>())
            .or_else(|| {
                document
                    .select(&OG_TITLE)
                    .next()
                    .and_then(|meta| meta.value().attr("content"))
                    .map(str::to_string)
            })
            .map(|title| title.trim().to_string())
            .filter(|title| !title.is_empty())
            .ok_or_else(|| {
                format!("Royal Road returned a page without a novel title for {path}.")
            })?;

        let author = document
            .select(&NOVEL_AUTHOR)
            .next()
            .map(|link| link.text().collect::<String>())
            .map(|author| author.trim().to_string())
            .filter(|author| !author.is_empty());

        let cover = document
            .select(&NOVEL_COVER)
            .next()
            .and_then(cover_src)
            .or_else(|| og_cover(&document));

        let status = document
            .select(&STATUS_LABEL)
            .filter_map(|label| {
                let text = label.text().collect::<String>();
                status_name(text.trim())
            })
            .next();

        let mut genres: Vec<String> = Vec::new();
        for link in document.select(&GENRE_LINK) {
            let genre = link.text().collect::<String>();
            let genre = genre.trim();
            if !genre.is_empty() && !genres.iter().any(|existing| existing == genre) {
                genres.push(genre.to_string());
            }
        }
        let genres = (!genres.is_empty()).then(|| genres.join(", "));

        let summary_root = document
            .select(&DESCRIPTION)
            .next()
            .or_else(|| document.select(&DESCRIPTION_FALLBACK).next());
        let summary = summary_root.and_then(|root| {
            let paragraphs: Vec<String> = root
                .select(&SUMMARY_PARAGRAPH)
                .map(|paragraph| paragraph.text().collect::<Vec<_>>().join(" "))
                .map(|paragraph| paragraph.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|paragraph| !paragraph.is_empty())
                .collect();
            if paragraphs.is_empty() {
                let text = root.text().collect::<Vec<_>>().join(" ");
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                (!text.is_empty()).then_some(text)
            } else {
                Some(paragraphs.join("\n\n"))
            }
        });

        let chapters = parse_chapters(html)?;

        Ok(SourceNovel {
            name,
            path: path.to_string(),
            cover,
            author,
            artist: None,
            status,
            genres,
            summary,
            total_pages: 0,
            chapters,
        })
    }

    fn parse_chapter(&self, path: &str) -> Result<String, String> {
        let html = self.get(&format!("{SITE}/{path}"))?;
        chapter_text(&html)
    }
}

impl Source for RoyalRoad {
    fn popular(&self, page: u32, latest: bool) -> Result<Vec<NovelItem>, String> {
        let page = page.max(1);
        let order = if latest { "last_update" } else { "popularity" };
        let url = format!("{SITE}{SEARCH_PATH}?page={page}&orderBy={order}");
        let html = self.get(&url)?;
        Ok(Self::parse_novels(&html))
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        let url = search_url(query, page)?;
        let html = self.get(&url)?;
        Ok(Self::parse_novels(&html))
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let path = normalize_novel_path(path)?;
        let html = self.get(&format!("{SITE}/{path}"))?;
        self.parse_novel(&path, &html)
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let path = normalize_chapter_path(path)?;
        self.parse_chapter(&path)
    }
}

fn search_url(query: &str, page: u32) -> Result<String, String> {
    let page = page.max(1);
    let query = query.trim();
    let mut params = vec![format!("page={page}")];

    if query.is_empty() {
        params.push("globalFilters=true".into());
    } else if query.contains('=') {
        for pair in query.split('&') {
            let Some((key, value)) = pair.split_once('=') else {
                return Err(format!(
                    "Invalid Royal Road search filter `{pair}`. Use key=value pairs joined by &."
                ));
            };
            let key = key.trim();
            let value = value.trim();
            if !FILTER_KEYS.contains(&key) {
                return Err(format!(
                    "Unknown Royal Road search filter `{key}`. Supported filters: {}.",
                    FILTER_KEYS.join(", ")
                ));
            }
            if value.is_empty() {
                continue;
            }
            if key == "tagsAdd" || key == "tagsRemove" {
                for tag in value
                    .split(',')
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty())
                {
                    params.push(format!("{key}={}", urlencoding::encode(tag)));
                }
            } else {
                params.push(format!("{key}={}", urlencoding::encode(value)));
            }
        }
        if !params
            .iter()
            .any(|param| param.starts_with("globalFilters="))
        {
            params.push("globalFilters=true".into());
        }
    } else {
        params.push(format!("title={}", urlencoding::encode(query)));
        params.push("globalFilters=true".into());
    }

    Ok(format!("{SITE}{SEARCH_PATH}?{}", params.join("&")))
}

/// Turn a site path or absolute URL into the stable `fiction/<id>` form.
fn normalize_novel_path(raw: &str) -> Result<String, String> {
    let parts = path_segments(raw);
    let fiction = parts.iter().position(|part| *part == "fiction");
    let id = fiction
        .and_then(|index| parts.get(index + 1))
        .filter(|part| part.chars().all(|ch| ch.is_ascii_digit()) && !part.is_empty());
    match (fiction, id) {
        (Some(_), Some(id)) => Ok(format!("fiction/{id}")),
        _ => Err(format!(
            "Invalid Royal Road novel path `{raw}`. Expected fiction/<id>."
        )),
    }
}

/// Turn a chapter URL into the stable `fiction/<id>/chapter/<chapter-id>` form.
fn normalize_chapter_path(raw: &str) -> Result<String, String> {
    let parts = path_segments(raw);
    let fiction = parts.iter().position(|part| *part == "fiction");
    let novel_id = fiction
        .and_then(|index| parts.get(index + 1))
        .filter(|part| part.chars().all(|ch| ch.is_ascii_digit()) && !part.is_empty());
    let chapter = parts.iter().position(|part| *part == "chapter");
    let chapter_id = chapter
        .and_then(|index| parts.get(index + 1))
        .filter(|part| part.chars().all(|ch| ch.is_ascii_digit()) && !part.is_empty());
    match (fiction, novel_id, chapter, chapter_id) {
        (Some(fiction), Some(novel_id), Some(chapter), Some(chapter_id)) if chapter > fiction => {
            Ok(format!("fiction/{novel_id}/chapter/{chapter_id}"))
        }
        _ => Err(format!(
            "Invalid Royal Road chapter path `{raw}`. Expected fiction/<id>/chapter/<chapter-id>."
        )),
    }
}

fn path_segments(raw: &str) -> Vec<&str> {
    let raw = raw.trim();
    let without_suffix = raw.split(['?', '#']).next().unwrap_or(raw);
    without_suffix
        .split('/')
        .filter(|part| !part.is_empty())
        .collect()
}

/// Royal Road lazy-loads listing covers behind `data-src`; prefer it so the placeholder `src`
/// never wins, and normalize whatever the page provides.
fn cover_src(image: ElementRef<'_>) -> Option<String> {
    let value = image.value();
    cover::resolve(
        SITE,
        value.attr("data-src").or_else(|| value.attr("src")),
    )
}

fn og_cover(document: &Html) -> Option<String> {
    document
        .select(&OG_IMAGE)
        .next()
        .and_then(|meta| meta.value().attr("content"))
        .and_then(|content| cover::resolve(SITE, Some(content)))
}

fn status_name(raw: &str) -> Option<String> {
    let status = match raw.trim().to_ascii_uppercase().as_str() {
        "ONGOING" => "Ongoing",
        "COMPLETED" | "COMPLETE" => "Completed",
        "HIATUS" => "On Hiatus",
        "DROPPED" => "Cancelled",
        "STUB" => "STUB",
        "UNKNOWN" => "Unknown",
        _ => return None,
    };
    Some(status.to_string())
}

fn parse_chapters(html: &str) -> Result<Vec<ChapterItem>, String> {
    let Some(json) = script_array(html, "window.chapters") else {
        return Ok(Vec::new());
    };
    let raw: Vec<RawChapter> = serde_json::from_str(json)
        .map_err(|e| format!("Could not read Royal Road's chapter list: {e}"))?;
    Ok(raw
        .into_iter()
        .filter_map(|chapter| {
            let path = normalize_chapter_path(&chapter.url).ok()?;
            Some(ChapterItem {
                name: chapter.title,
                path,
                chapter_number: chapter.order,
                release_time: chapter.date.filter(|date| !date.trim().is_empty()),
                page: None,
                scanlator: None,
            })
        })
        .collect())
}

/// Return the JSON array assigned to `variable`, balanced so titles containing brackets work.
fn script_array<'a>(html: &'a str, variable: &str) -> Option<&'a str> {
    let start = html.find(variable)?;
    let after_name = &html[start + variable.len()..];
    let equals = after_name.find('=')?;
    let after_equals = &after_name[equals + 1..];
    let array_start = after_equals.find('[')?;
    let bytes = after_equals.as_bytes();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, byte) in bytes.iter().enumerate().skip(array_start) {
        if in_string {
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return after_equals.get(array_start..=offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn chapter_text(html: &str) -> Result<String, String> {
    let document = Html::parse_document(html);
    let hidden = hidden_classes(&document);
    let content = document.select(&CHAPTER_CONTENT).next().ok_or_else(|| {
        "Royal Road returned a page without chapter content. The chapter may be locked or removed."
            .to_string()
    })?;

    let mut before = Vec::new();
    let mut after = Vec::new();
    for note in document.select(&AUTHOR_NOTE) {
        let body = note.select(&AUTHOR_NOTE_BODY).next().unwrap_or(note);
        let blocks = text_blocks(body, &hidden);
        if blocks.is_empty() {
            continue;
        }
        if note.id() < content.id() {
            before.extend(blocks);
        } else {
            after.extend(blocks);
        }
    }

    let chapter = text_blocks(content, &hidden);
    if chapter.is_empty() {
        return Err(
            "Royal Road returned an empty chapter. It may be locked, paid, or removed.".into(),
        );
    }

    let mut parts = before;
    if !parts.is_empty() {
        parts.push("---".into());
    }
    parts.extend(chapter);
    if !after.is_empty() {
        parts.push("---".into());
        parts.extend(after);
    }
    Ok(parts.join("\n\n"))
}

/// Find classes hidden by an inline `display: none` rule. Royal Road uses them for anti-copy text.
fn hidden_classes(document: &Html) -> Vec<String> {
    let mut classes = Vec::new();
    for style in document.select(&STYLE) {
        let css: String = style.text().collect();
        scan_css_hidden(&css, &mut classes);
    }
    classes
}

fn scan_css_hidden(css: &str, classes: &mut Vec<String>) {
    let bytes = css.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'.' {
            index += 1;
            continue;
        }
        let name_start = index + 1;
        let mut name_end = name_start;
        while name_end < bytes.len() && is_class_char(bytes[name_end]) {
            name_end += 1;
        }
        if name_end == name_start {
            index += 1;
            continue;
        }
        let name = &css[name_start..name_end];
        let mut brace = name_end;
        while brace < bytes.len() && bytes[brace].is_ascii_whitespace() {
            brace += 1;
        }
        if brace < bytes.len() && bytes[brace] == b'{' {
            if let Some(close) = css[brace..].find('}') {
                let body = &css[brace + 1..brace + close];
                let compact: String = body
                    .chars()
                    .filter(|ch| !ch.is_whitespace())
                    .collect::<String>()
                    .to_ascii_lowercase();
                if compact.contains("display:none") && !classes.iter().any(|known| known == name) {
                    classes.push(name.to_string());
                }
                index = brace + close + 1;
                continue;
            }
        }
        index = name_end;
    }
}

fn is_class_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

fn text_blocks(root: ElementRef<'_>, hidden: &[String]) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current = String::new();
    walk(*root, hidden, &mut blocks, &mut current);
    flush(&mut blocks, &mut current);
    blocks
}

fn walk(
    node: NodeRef<'_, Node>,
    hidden: &[String],
    blocks: &mut Vec<String>,
    current: &mut String,
) {
    match node.value() {
        Node::Text(text) => current.push_str(text),
        Node::Element(element) => {
            let tag = element.name();
            if matches!(tag, "script" | "style" | "noscript") || is_hidden(element, hidden) {
                return;
            }
            if tag == "br" {
                current.push('\n');
                return;
            }
            let block = is_block(tag);
            if block {
                flush(blocks, current);
            }
            for child in node.children() {
                walk(child, hidden, blocks, current);
            }
            if block {
                flush(blocks, current);
            }
        }
        _ => {}
    }
}

fn is_hidden(element: &scraper::node::Element, hidden: &[String]) -> bool {
    !hidden.is_empty()
        && element.attr("class").is_some_and(|classes| {
            classes
                .split_whitespace()
                .any(|class| hidden.iter().any(|known| known == class))
        })
}

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "div"
            | "figcaption"
            | "figure"
            | "footer"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "li"
            | "main"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "td"
            | "th"
            | "tr"
            | "ul"
    )
}

fn flush(blocks: &mut Vec<String>, current: &mut String) {
    let text = current.trim();
    if !text.is_empty() {
        let mut block = String::new();
        for line in text.lines() {
            let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
            if line.is_empty() {
                continue;
            }
            if !block.is_empty() {
                block.push('\n');
            }
            block.push_str(&line);
        }
        if !block.is_empty() {
            blocks.push(block);
        }
    }
    current.clear();
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(RoyalRoad);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_novel_and_chapter_paths() {
        assert_eq!(
            normalize_novel_path("/fiction/21220/mother-of-learning").unwrap(),
            "fiction/21220"
        );
        assert_eq!(
            normalize_novel_path("https://www.royalroad.com/fiction/21220/mother-of-learning")
                .unwrap(),
            "fiction/21220"
        );
        assert_eq!(
            normalize_chapter_path(
                "/fiction/21220/mother-of-learning/chapter/301778/1-good-morning-brother"
            )
            .unwrap(),
            "fiction/21220/chapter/301778"
        );
        assert_eq!(
            normalize_chapter_path("fiction/21220/chapter/301778").unwrap(),
            "fiction/21220/chapter/301778"
        );
        assert!(normalize_novel_path("fiction/mother-of-learning").is_err());
        assert!(normalize_chapter_path("fiction/21220").is_err());
    }

    #[test]
    fn parses_listing_cards() {
        let html = r#"
            <div class="fiction-list">
              <div class="fiction-list-item row">
                <figure>
                  <a href="/fiction/21220/mother-of-learning">
                    <img src="https://www.royalroadcdn.com/public/covers-full/21220.webp" alt="Mother of Learning">
                  </a>
                </figure>
                <h2 class="fiction-title"><a href="/fiction/21220/mother-of-learning">Mother of Learning</a></h2>
              </div>
              <div class="fiction-list-item row">
                <figure>
                  <a href="/fiction/12345/the-perfect-run">
                    <img data-src="/covers/12345.png" alt="The Perfect Run">
                  </a>
                </figure>
                <h2 class="fiction-title"><a href="/fiction/12345/the-perfect-run">The Perfect Run</a></h2>
              </div>
              <div class="fiction-list-item row">
                <figure>
                  <a href="/fiction/99999/no-cover">
                    <img src="data:image/gif;base64,AAAA" alt="No Cover">
                  </a>
                </figure>
                <h2 class="fiction-title"><a href="/fiction/99999/no-cover">No Cover</a></h2>
              </div>
            </div>"#;
        let novels = RoyalRoad::parse_novels(html);
        assert_eq!(novels.len(), 3);
        assert_eq!(novels[0].name, "Mother of Learning");
        assert_eq!(novels[0].path, "fiction/21220");
        assert_eq!(
            novels[0].cover.as_deref(),
            Some("https://www.royalroadcdn.com/public/covers-full/21220.webp")
        );
        assert_eq!(novels[1].path, "fiction/12345");
        assert_eq!(
            novels[1].cover.as_deref(),
            Some("https://www.royalroad.com/covers/12345.png")
        );
        assert_eq!(novels[2].cover, None);
    }

    #[test]
    fn falls_back_to_a_normalized_og_cover() {
        let html = r#"
            <html><head>
              <meta property="og:image" content="/static/covers/fallback.webp">
            </head><body>
              <div class="fic-title"><h1>Fallback Title</h1></div>
              <script>window.chapters = [];</script>
            </body></html>"#;
        let novel = RoyalRoad.parse_novel("fiction/1/fallback", html).unwrap();
        assert_eq!(
            novel.cover.as_deref(),
            Some("https://www.royalroad.com/static/covers/fallback.webp")
        );
    }

    #[test]
    fn parses_novel_metadata_and_chapters() {
        let html = r#"
            <html><head>
              <meta property="og:title" content="Fallback Title | Royal Road">
              <meta property="og:image" content="https://cdn.example/fallback.jpg">
            </head><body>
              <div class="fic-title">
                <h1 class="font-white">Mother of Learning</h1>
                <h4><a href="/profile/100374" class="font-white">nobody103</a></h4>
              </div>
              <div class="cover-art-container">
                <img class="thumbnail inline-block" src="https://www.royalroadcdn.com/public/covers-full/21220.webp">
              </div>
              <div class="fiction-info">
                <span class="label label-sm bg-blue-hoki">Original</span>
                <span class="label label-sm bg-blue-hoki">COMPLETED</span>
                <span class="tags">
                  <a class="label label-sm bg-blue-dark fiction-tag" href="/fictions/search?tagsAdd=loop">Time Loop</a>
                  <a class="label label-sm bg-blue-dark fiction-tag" href="/fictions/search?tagsAdd=fantasy">Fantasy</a>
                </span>
                <div class="description">
                  <input type="checkbox" id="showMore">
                  <div class="hidden-content">
                    <p>Zorian is a teenage mage.</p>
                    <p>Repetition is the mother of learning.</p>
                  </div>
                </div>
              </div>
              <script>
                window.chapters = [{"id":301778,"volumeId":null,"title":"1. Good Morning Brother","slug":"1-good-morning-brother","date":"2018-10-28T21:34:43Z","order":0,"visible":1,"url":"/fiction/21220/mother-of-learning/chapter/301778/1-good-morning-brother"},{"id":301781,"volumeId":null,"title":"2. Life's Little Problems","date":"2018-10-28T21:45:44Z","order":1,"visible":1,"url":"/fiction/21220/mother-of-learning/chapter/301781/2-lifes-little-problems"}];
                window.volumes = [];
              </script>
            </body></html>"#;
        let novel = RoyalRoad.parse_novel("fiction/21220", html).unwrap();
        assert_eq!(novel.name, "Mother of Learning");
        assert_eq!(novel.author.as_deref(), Some("nobody103"));
        assert_eq!(novel.status.as_deref(), Some("Completed"));
        assert_eq!(novel.genres.as_deref(), Some("Time Loop, Fantasy"));
        assert_eq!(
            novel.summary.as_deref(),
            Some("Zorian is a teenage mage.\n\nRepetition is the mother of learning.")
        );
        assert_eq!(
            novel.cover.as_deref(),
            Some("https://www.royalroadcdn.com/public/covers-full/21220.webp")
        );
        assert_eq!(novel.chapters.len(), 2);
        assert_eq!(novel.chapters[0].path, "fiction/21220/chapter/301778");
        assert_eq!(novel.chapters[0].chapter_number, Some(0.0));
        assert_eq!(
            novel.chapters[0].release_time.as_deref(),
            Some("2018-10-28T21:34:43Z")
        );
        assert_eq!(novel.chapters[1].name, "2. Life's Little Problems");
    }

    #[test]
    fn extracts_chapter_text_and_skips_hidden_text() {
        let html = r#"
            <html><head><style>
              .secret-abc { display: none; speak: never; }
              .other { color: red; }
            </style></head><body>
              <div class="portlet solid author-note-portlet">
                <div class="portlet-body author-note"><p>Before note.</p></div>
              </div>
              <div class="chapter-inner chapter-content">
                <p class="cn-one" style="text-align: center"><strong>Chapter 001</strong></p>
                <p>Zorian’s eyes <span class="secret-abc">ignore this</span>shot open.</p>
                <p>Second paragraph.<br>New line.</p>
                <p class="secret-abc">Fake hidden paragraph.</p>
              </div>
              <div class="portlet solid author-note-portlet">
                <div class="portlet-body author-note"><p>After note.</p></div>
              </div>
            </body></html>"#;
        let text = chapter_text(html).unwrap();
        assert_eq!(
            text,
            "Before note.\n\n---\n\nChapter 001\n\nZorian’s eyes shot open.\n\nSecond paragraph.\nNew line.\n\n---\n\nAfter note."
        );
        assert!(!text.contains("ignore this"));
        assert!(!text.contains("Fake hidden paragraph"));
    }

    #[test]
    fn builds_search_urls() {
        assert_eq!(
            search_url("Mother of Learning", 2).unwrap(),
            "https://www.royalroad.com/fictions/search?page=2&title=Mother%20of%20Learning&globalFilters=true"
        );
        assert_eq!(
            search_url("title=mother&tagsAdd=fantasy,litrpg&orderBy=popularity", 1).unwrap(),
            "https://www.royalroad.com/fictions/search?page=1&title=mother&tagsAdd=fantasy&tagsAdd=litrpg&orderBy=popularity&globalFilters=true"
        );
        assert_eq!(
            search_url("tagsRemove=harem&status=COMPLETED", 1).unwrap(),
            "https://www.royalroad.com/fictions/search?page=1&tagsRemove=harem&status=COMPLETED&globalFilters=true"
        );
        assert!(search_url("bogus=value", 1).is_err());
    }

    #[test]
    fn ignores_unbalanced_script_arrays() {
        assert!(script_array("window.chapters = [{", "window.chapters").is_none());
        assert_eq!(
            script_array(
                r#"window.chapters = [{"title":"A [bracket]"}]; window.volumes = [];"#,
                "window.chapters"
            ),
            Some(r#"[{"title":"A [bracket]"}]"#)
        );
    }

    #[test]
    #[ignore = "requires network access to Royal Road"]
    fn live_popular_search_novel_and_chapter() {
        let popular = RoyalRoad.popular(1, false).expect("popular");
        assert!(!popular.is_empty());
        assert!(
            popular
                .iter()
                .any(|novel| novel.path.starts_with("fiction/"))
        );

        let latest = RoyalRoad.popular(1, true).expect("latest");
        assert!(!latest.is_empty());

        let results = RoyalRoad.search("Mother of Learning", 1).expect("search");
        assert!(
            results
                .iter()
                .any(|novel| novel.name.contains("Mother of Learning"))
        );

        let novel = RoyalRoad.novel("fiction/21220").expect("novel");
        assert!(novel.name.contains("Mother of Learning"));
        assert!(novel.author.is_some());
        assert!(novel.chapters.len() > 100);

        let text = RoyalRoad.chapter(&novel.chapters[0].path).expect("chapter");
        assert!(text.len() > 500);
        assert!(!text.contains("<p>"));
    }
}
