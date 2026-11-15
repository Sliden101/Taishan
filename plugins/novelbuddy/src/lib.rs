//! NovelBuddy source plugin for Taishan.
//!
//! Novel metadata and chapters are read from the site's Next.js page data. Title lists and the
//! full chapter list come from the public JSON API at <https://api.novelbuddy.me>. Chapter pages
//! are only fetched when the API has no content, which keeps reading fast while still working
//! when an id in a stored chapter path goes stale.

use scraper::{ElementRef, Html, Selector};
use serde::Deserialize;
use serde_json::Value;
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, cover};

const SITE: &str = "https://novelbuddy.me";
const API: &str = "https://api.novelbuddy.me";
const PAGE_SIZE: u32 = 24;
/// The search endpoint answers HTTP 400 for queries longer than 50 UTF-16 code units.
const MAX_QUERY_LENGTH: usize = 50;
const JSON_HEADERS: &[(&str, &str)] = &[
    ("Accept", "application/json, text/plain, */*"),
    ("Referer", "https://novelbuddy.me/"),
];
const HTML_HEADERS: &[(&str, &str)] = &[
    (
        "Accept",
        "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
    ),
    ("Referer", "https://novelbuddy.me/"),
];

const NOTICE_START: &str = "find authorized novels in webnovel";
const NOTICE_END: &str = "please click www.webnovel.com for visiting.";
const WATERMARK: &str = "freewebnovel";

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    data: Option<SearchData>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Deserialize)]
struct SearchData {
    #[serde(default)]
    items: Vec<ApiItem>,
}

#[derive(Deserialize)]
struct ChapterListResponse {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    data: Option<ChapterListData>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Deserialize)]
struct ChapterListData {
    #[serde(default)]
    chapters: Vec<ApiItem>,
}

#[derive(Deserialize)]
struct ChapterResponse {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    data: Option<ChapterData>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Deserialize)]
struct ChapterData {
    #[serde(default)]
    chapter: Option<ApiChapter>,
}

#[derive(Deserialize)]
struct ApiChapter {
    #[serde(default)]
    content: Option<String>,
}

#[derive(Clone, Deserialize)]
struct ApiItem {
    #[serde(default)]
    id: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    cover: Option<String>,
    #[serde(default)]
    number: Option<f32>,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(rename = "updatedAt", default)]
    updated_at_camel: Option<String>,
}

#[derive(Deserialize)]
struct Manga {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    cover: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    cv: Option<i64>,
    #[serde(default)]
    content_version: Option<i64>,
    #[serde(default)]
    authors: Vec<Named>,
    #[serde(default)]
    artists: Vec<Named>,
    #[serde(default)]
    genres: Vec<Named>,
    #[serde(default)]
    chapters: Vec<ApiItem>,
}

#[derive(Deserialize)]
struct Named {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct PageChapter {
    #[serde(default)]
    content: Option<String>,
}

struct ChapterPath {
    novel_slug: String,
    chapter_slug: String,
    novel_id: Option<String>,
    chapter_id: Option<String>,
}

impl ChapterPath {
    fn parse(path: &str) -> Result<Self, String> {
        let path = strip_origin(path.trim());
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        let parts: Vec<&str> = route
            .split(['?', '#'])
            .next()
            .unwrap_or(route)
            .trim_matches('/')
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        if parts.len() < 2 {
            return Err(format!("Invalid NovelBuddy chapter path: {path}"));
        }
        let novel_slug = parts[parts.len() - 2].to_string();
        let chapter_slug = parts[parts.len() - 1].to_string();

        let mut novel_id = None;
        let mut chapter_id = None;
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = urlencoding::decode(value)
                .map(|value| value.into_owned())
                .unwrap_or_else(|_| value.to_string());
            if value.is_empty() {
                continue;
            }
            match key {
                "id" if novel_id.is_none() => novel_id = Some(value),
                "chapterId" if chapter_id.is_none() => chapter_id = Some(value),
                _ => {}
            }
        }

        Ok(Self {
            novel_slug,
            chapter_slug,
            novel_id,
            chapter_id,
        })
    }

    fn page_path(&self) -> String {
        format!("{}/{}", self.novel_slug, self.chapter_slug)
    }

    fn page_url(&self) -> String {
        match (&self.novel_id, &self.chapter_id) {
            (Some(novel_id), Some(chapter_id)) => format!(
                "{SITE}/{}?id={}&chapterId={}",
                self.page_path(),
                urlencoding::encode(novel_id),
                urlencoding::encode(chapter_id)
            ),
            _ => format!("{SITE}/{}", self.page_path()),
        }
    }
}

pub struct NovelBuddy;

impl NovelBuddy {
    fn get(url: &str, headers: &[(&str, &str)]) -> Result<String, String> {
        taishan_plugin_api::http::get_with_headers(url, headers)
            .map_err(|e| format!("NovelBuddy request failed: {e}"))
    }

    fn search_titles(&self, params: &str) -> Result<Vec<NovelItem>, String> {
        let body = Self::get(&format!("{API}/titles/search?{params}"), JSON_HEADERS)?;
        let response: SearchResponse = serde_json::from_str(&body)
            .map_err(|e| format!("NovelBuddy returned invalid search JSON: {e}"))?;
        search_items(response)
    }

    fn fetch_chapters(&self, manga: &Manga) -> Result<Vec<ApiItem>, String> {
        let id = manga.id.trim();
        if id.is_empty() {
            return Err("NovelBuddy title page has no id".into());
        }
        let mut url = format!("{API}/titles/{}/chapters", urlencoding::encode(id));
        if let Some(cv) = manga.cv.or(manga.content_version) {
            url.push_str(&format!("?cv={cv}"));
        }
        let body = Self::get(&url, JSON_HEADERS)?;
        let response: ChapterListResponse = serde_json::from_str(&body)
            .map_err(|e| format!("NovelBuddy returned invalid chapter JSON: {e}"))?;
        if !response.success {
            return Err(response
                .message
                .unwrap_or_else(|| "NovelBuddy chapter list request failed".into()));
        }
        response
            .data
            .map(|data| data.chapters)
            .ok_or_else(|| "NovelBuddy chapter list was empty".into())
    }
}

impl Source for NovelBuddy {
    fn popular(&self, page: u32, latest: bool) -> Result<Vec<NovelItem>, String> {
        let page = page.max(1);
        let sort = if latest { "latest" } else { "views" };
        self.search_titles(&format!("sort={sort}&page={page}&limit={PAGE_SIZE}"))
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        let page = page.max(1);
        self.search_titles(&format!(
            "q={}&limit={PAGE_SIZE}&page={page}",
            urlencoding::encode(&clamp_query(query))
        ))
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let slug = novel_slug(path)?;
        let body = Self::get(&format!("{SITE}/{slug}"), HTML_HEADERS)?;
        let data = next_data(&body)?;
        let manga = manga_from_page_data(&data)?;
        let mut novel = novel_metadata(&slug, &manga);

        let mut api_error = None;
        let api_chapters = match self.fetch_chapters(&manga) {
            Ok(chapters) => chapters,
            Err(error) => {
                api_error = Some(error);
                Vec::new()
            }
        };
        let raw = if api_chapters.is_empty() {
            manga.chapters.clone()
        } else {
            api_chapters
        };
        novel.chapters = chapter_items(&raw, &manga.id);
        if novel.chapters.is_empty() {
            if let Some(error) = api_error {
                return Err(error);
            }
        }
        Ok(novel)
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let chapter = ChapterPath::parse(path)?;

        let mut api_error = None;
        if let (Some(novel_id), Some(chapter_id)) = (&chapter.novel_id, &chapter.chapter_id) {
            let url = format!(
                "{API}/titles/{}/chapters/{}",
                urlencoding::encode(novel_id),
                urlencoding::encode(chapter_id)
            );
            match Self::get(&url, JSON_HEADERS).and_then(|body| chapter_text_from_api_body(&body)) {
                Ok(text) => return Ok(text),
                Err(error) => api_error = Some(error),
            }
        }

        let body =
            Self::get(&chapter.page_url(), HTML_HEADERS).map_err(|error| match api_error {
                Some(api_error) => format!("{api_error}; chapter page also failed: {error}"),
                None => error,
            })?;
        chapter_text_from_page(&body)
    }
}

fn search_items(response: SearchResponse) -> Result<Vec<NovelItem>, String> {
    if !response.success {
        return Err(response
            .message
            .unwrap_or_else(|| "NovelBuddy search failed".into()));
    }
    let items = response
        .data
        .map(|data| data.items)
        .ok_or_else(|| "NovelBuddy search returned no data".to_string())?;
    Ok(items
        .into_iter()
        .filter_map(|item| {
            let path = normalize_path(&item.url);
            if path.is_empty() {
                return None;
            }
            let name = item.name.trim();
            Some(NovelItem {
                name: if name.is_empty() {
                    "Untitled".into()
                } else {
                    name.to_string()
                },
                path,
                cover: cover_url(item.cover.as_deref()),
            })
        })
        .collect())
}

fn chapter_items(items: &[ApiItem], manga_id: &str) -> Vec<ChapterItem> {
    let mut chapters: Vec<ChapterItem> = items
        .iter()
        .filter_map(|item| {
            let base = normalize_path(&item.url);
            if base.is_empty() {
                return None;
            }
            let chapter_number = item.number;
            let name = match item.name.trim() {
                "" => chapter_number
                    .map(|number| format!("Chapter {number}"))
                    .unwrap_or_else(|| "Chapter".into()),
                name => name.to_string(),
            };
            let path = if item.id.is_empty() || manga_id.is_empty() {
                base
            } else {
                format!(
                    "{base}?id={}&chapterId={}",
                    urlencoding::encode(manga_id),
                    urlencoding::encode(&item.id)
                )
            };
            Some(ChapterItem {
                name,
                path,
                chapter_number,
                release_time: item
                    .updated_at
                    .clone()
                    .or_else(|| item.updated_at_camel.clone()),
                page: None,
                scanlator: None,
            })
        })
        .collect();
    // The API returns newest first; readers expect the first chapter first.
    chapters.reverse();
    chapters
}

fn novel_metadata(slug: &str, manga: &Manga) -> SourceNovel {
    SourceNovel {
        name: manga
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or("Untitled")
            .to_string(),
        path: slug.to_string(),
        cover: cover_url(manga.cover.as_deref()),
        author: joined_names(&manga.authors),
        artist: joined_names(&manga.artists),
        status: status(manga.status.as_deref()),
        genres: joined_names(&manga.genres),
        summary: manga
            .summary
            .as_deref()
            .map(html_text)
            .filter(|summary| !summary.is_empty()),
        total_pages: 0,
        chapters: Vec::new(),
    }
}

fn joined_names(items: &[Named]) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    for item in items {
        let name = item.name.trim();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    (!names.is_empty()).then(|| names.join(", "))
}

fn status(value: Option<&str>) -> Option<String> {
    let status = match value?.trim().to_ascii_lowercase().as_str() {
        "ongoing" => "Ongoing",
        "hiatus" => "On Hiatus",
        "dropped" | "cancelled" | "canceled" => "Cancelled",
        "completed" | "complete" => "Completed",
        _ => "Unknown",
    };
    Some(status.to_string())
}

fn manga_from_page_data(data: &Value) -> Result<Manga, String> {
    let manga = data
        .pointer("/props/pageProps/initialManga")
        .filter(|manga| !manga.is_null())
        .ok_or_else(|| "NovelBuddy page has no title data".to_string())?;
    serde_json::from_value(manga.clone())
        .map_err(|e| format!("NovelBuddy page has invalid title data: {e}"))
}

fn chapter_text_from_page(html: &str) -> Result<String, String> {
    let data = next_data(html)?;
    let chapter = data
        .pointer("/props/pageProps/initialChapter")
        .filter(|chapter| !chapter.is_null())
        .ok_or_else(|| "NovelBuddy chapter page has no chapter data".to_string())?;
    let chapter: PageChapter = serde_json::from_value(chapter.clone())
        .map_err(|e| format!("NovelBuddy chapter page has invalid data: {e}"))?;
    finish_chapter(chapter.content.as_deref())
}

fn chapter_text_from_api_body(body: &str) -> Result<String, String> {
    let response: ChapterResponse = serde_json::from_str(body)
        .map_err(|e| format!("NovelBuddy returned invalid chapter JSON: {e}"))?;
    if !response.success {
        return Err(response
            .message
            .unwrap_or_else(|| "NovelBuddy chapter request failed".into()));
    }
    let content = response
        .data
        .and_then(|data| data.chapter)
        .and_then(|chapter| chapter.content);
    finish_chapter(content.as_deref())
}

fn finish_chapter(content: Option<&str>) -> Result<String, String> {
    let Some(content) = content.filter(|content| !content.trim().is_empty()) else {
        return Err("This NovelBuddy chapter has no content".into());
    };
    let text = clean_chapter(content);
    if text.is_empty() {
        return Err("This NovelBuddy chapter has no readable text".into());
    }
    Ok(text)
}

fn next_data(html: &str) -> Result<Value, String> {
    let document = Html::parse_document(html);
    let selector = Selector::parse("script#__NEXT_DATA__").expect("static selector");
    let script = document
        .select(&selector)
        .next()
        .ok_or_else(|| "Could not find __NEXT_DATA__ on the NovelBuddy page".to_string())?;
    let json = script.text().collect::<String>();
    serde_json::from_str(&json)
        .map_err(|e| format!("NovelBuddy page returned malformed page data: {e}"))
}

fn strip_origin(path: &str) -> &str {
    for prefix in [
        "https://novelbuddy.me",
        "http://novelbuddy.me",
        "//novelbuddy.me",
    ] {
        if let Some(rest) = path.strip_prefix(prefix) {
            return rest;
        }
    }
    path
}

fn novel_slug(path: &str) -> Result<String, String> {
    let path = strip_origin(path.trim());
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let slug = path
        .trim_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim();
    if slug.is_empty() {
        Err(format!("Invalid NovelBuddy novel path: {path}"))
    } else {
        Ok(slug.to_string())
    }
}

fn normalize_path(url: &str) -> String {
    strip_origin(url.trim())
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_matches('/')
        .to_string()
}

/// The API sends absolute `rs.novelbuddy.me` covers today; older records and the page proxy can
/// still hand back a relative path.
fn cover_url(raw: Option<&str>) -> Option<String> {
    cover::resolve(SITE, raw)
}

/// Clamp a search term to the API's 50 UTF-16 code unit limit without splitting a surrogate
/// pair, matching the JavaScript plugin's `slice` behaviour for the same endpoint.
fn clamp_query(query: &str) -> String {
    if query.encode_utf16().count() <= MAX_QUERY_LENGTH {
        return query.to_string();
    }
    let mut units = 0;
    let mut end = 0;
    for (index, character) in query.char_indices() {
        let length = character.len_utf16();
        if units + length > MAX_QUERY_LENGTH {
            break;
        }
        units += length;
        end = index + character.len_utf8();
    }
    query[..end].to_string()
}

fn clean_chapter(html: &str) -> String {
    let text = html_text(html);
    let text = strip_webnovel_notice(&text);
    let text = strip_watermarks(&text);
    normalize_paragraphs(&text)
}

fn html_text(html: &str) -> String {
    let fragment = Html::parse_fragment(html);
    let mut text = String::new();
    collect_text(fragment.root_element(), &mut text);
    normalize_paragraphs(&text)
}

fn collect_text(element: ElementRef<'_>, out: &mut String) {
    for child in element.children() {
        match child.value() {
            scraper::Node::Text(text) => out.push_str(&text.text),
            scraper::Node::Element(node) => {
                let name = node.name();
                if is_skipped(name) {
                    continue;
                }
                let is_break = name == "br";
                let is_block = is_block(name);
                if is_block || is_break {
                    out.push('\n');
                }
                if !is_break {
                    if let Some(child) = ElementRef::wrap(child) {
                        collect_text(child, out);
                    }
                }
                if is_block {
                    out.push('\n');
                }
            }
            _ => {}
        }
    }
}

fn is_skipped(name: &str) -> bool {
    matches!(
        name,
        "script" | "style" | "nav" | "noscript" | "iframe" | "form" | "button" | "svg"
    )
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "header"
            | "footer"
            | "aside"
            | "blockquote"
            | "li"
            | "ul"
            | "ol"
            | "dl"
            | "dt"
            | "dd"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "tr"
            | "table"
            | "figure"
            | "figcaption"
            | "hr"
    )
}

fn normalize_paragraphs(text: &str) -> String {
    text.split('\n')
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Locate an ASCII needle case-insensitively. The returned byte offset is always a character
/// boundary because a match is made only of ASCII bytes.
fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .find(|&index| haystack[index..index + needle.len()].eq_ignore_ascii_case(needle))
}

fn strip_webnovel_notice(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    while let Some(start) = find_ascii_ci(&text[cursor..], NOTICE_START).map(|i| cursor + i) {
        out.push_str(&text[cursor..start]);
        match find_ascii_ci(&text[start..], NOTICE_END).map(|i| start + i + NOTICE_END.len()) {
            Some(end) => cursor = end,
            None => {
                out.push_str(&text[start..]);
                cursor = text.len();
                break;
            }
        }
    }
    out.push_str(&text[cursor..]);
    out
}

fn strip_watermarks(text: &str) -> String {
    let mut cleaned: String = text
        .chars()
        .filter(|character| {
            !matches!(
                character,
                '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}'
            )
        })
        .collect();
    while let Some(index) = find_ascii_ci(&cleaned, WATERMARK) {
        cleaned.replace_range(index..index + WATERMARK.len(), "");
    }
    cleaned
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(NovelBuddy);

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH_BODY: &str = r#"{"success":true,"data":{"items":[
        {"id":"one","url":"/one","name":"One","cover":"/covers/one.png"},
        {"id":"two","url":"https://novelbuddy.me/two","name":"Two","cover":"https://cdn.example/two.png"},
        {"id":"three","url":"","name":"Broken","cover":null}
    ],"pagination":{"page":1,"limit":24,"has_next":false}}}"#;

    const NOVEL_PAGE: &str = r#"<!doctype html><html><body>
        <script id="__NEXT_DATA__" type="application/json">
        {"props":{"pageProps":{"initialManga":{
            "id":"title1","url":"/test-novel","name":"Test Novel",
            "cover":"https://cdn.example/cover.png","status":"OnGoing",
            "summary":"<p>First paragraph.</p><p>Second &amp; last.</p>",
            "authors":[{"name":"Alice"},{"name":"Alice"},{"name":"Bob"}],
            "artists":[{"name":"Eve"}],
            "genres":[{"name":"Fantasy"},{"name":"Action"},{"name":"Fantasy"}],
            "cv":12345,
            "chapters":[
                {"id":"ch2","url":"/test-novel/chapter-2","name":"Chapter 2","number":2,"updatedAt":"2024-02-01T00:00:00.000Z"},
                {"id":"ch1","url":"/test-novel/chapter-1","name":"Chapter 1","number":1,"updatedAt":"2024-01-01T00:00:00.000Z"}
            ]
        }}}}
        </script></body></html>"#;

    const CHAPTER_PAGE: &str = r#"<!doctype html><html><body>
        <script id="__NEXT_DATA__" type="application/json">
        {"props":{"pageProps":{"initialChapter":{"name":"Chapter 1","content":
        "<div><p>Hello &amp; welcome.</p><script>alert(1)<\/script><p>Second   line.</p><nav>Menu</nav></div>"}}}}
        </script></body></html>"#;

    #[test]
    fn parses_novel_and_chapter_paths() {
        assert_eq!(
            novel_slug("https://novelbuddy.me/shadows-oath/").unwrap(),
            "shadows-oath"
        );
        assert_eq!(novel_slug("shadows-oath").unwrap(), "shadows-oath");

        let chapter =
            ChapterPath::parse("shadows-oath/chapter-1?id=eDkM6O8Q&chapterId=8AXblVL2").unwrap();
        assert_eq!(chapter.novel_slug, "shadows-oath");
        assert_eq!(chapter.chapter_slug, "chapter-1");
        assert_eq!(chapter.novel_id.as_deref(), Some("eDkM6O8Q"));
        assert_eq!(chapter.chapter_id.as_deref(), Some("8AXblVL2"));
        assert_eq!(chapter.page_path(), "shadows-oath/chapter-1".to_string());

        let bare = ChapterPath::parse("https://novelbuddy.me/shadows-oath/chapter-1").unwrap();
        assert_eq!(bare.novel_id, None);
        assert_eq!(bare.chapter_id, None);
        assert_eq!(
            bare.page_url(),
            "https://novelbuddy.me/shadows-oath/chapter-1"
        );

        assert!(ChapterPath::parse("chapter-1").is_err());
        assert!(novel_slug("  ").is_err());
    }

    #[test]
    fn clamps_long_queries_without_splitting_surrogates() {
        assert_eq!(clamp_query("short query"), "short query");
        assert_eq!(clamp_query(&"a".repeat(60)), "a".repeat(50));

        let emoji = "😀";
        let query = format!("{}{}", "a".repeat(49), emoji);
        let clamped = clamp_query(&query);
        assert_eq!(clamped, "a".repeat(49));
        assert!(clamped.encode_utf16().count() <= MAX_QUERY_LENGTH);
    }

    #[test]
    fn maps_search_results_and_covers() {
        let response: SearchResponse = serde_json::from_str(SEARCH_BODY).unwrap();
        let items = search_items(response).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "One");
        assert_eq!(items[0].path, "one");
        assert_eq!(
            items[0].cover.as_deref(),
            Some("https://novelbuddy.me/covers/one.png")
        );
        assert_eq!(items[1].path, "two");
        assert_eq!(
            items[1].cover.as_deref(),
            Some("https://cdn.example/two.png")
        );
        assert_eq!(
            cover_url(Some("http://cdn.example/two.png")).as_deref(),
            Some("https://cdn.example/two.png")
        );
        assert_eq!(cover_url(Some("data:image/gif;base64,AAAA")), None);
        assert_eq!(cover_url(Some("/covers/placeholder.png")), None);
    }

    #[test]
    fn reads_title_metadata_from_page_data() {
        let data = next_data(NOVEL_PAGE).unwrap();
        let manga = manga_from_page_data(&data).unwrap();
        let novel = novel_metadata("test-novel", &manga);

        assert_eq!(novel.name, "Test Novel");
        assert_eq!(novel.path, "test-novel");
        assert_eq!(
            novel.cover.as_deref(),
            Some("https://cdn.example/cover.png")
        );
        assert_eq!(novel.status.as_deref(), Some("Ongoing"));
        assert_eq!(novel.author.as_deref(), Some("Alice, Bob"));
        assert_eq!(novel.artist.as_deref(), Some("Eve"));
        assert_eq!(novel.genres.as_deref(), Some("Fantasy, Action"));
        assert_eq!(
            novel.summary.as_deref(),
            Some("First paragraph.\n\nSecond & last.")
        );
    }

    #[test]
    fn builds_numbered_chapters_oldest_first_with_ids() {
        let data = next_data(NOVEL_PAGE).unwrap();
        let manga = manga_from_page_data(&data).unwrap();
        let chapters = chapter_items(&manga.chapters, &manga.id);

        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].name, "Chapter 1");
        assert_eq!(chapters[0].chapter_number, Some(1.0));
        assert_eq!(
            chapters[0].path,
            "test-novel/chapter-1?id=title1&chapterId=ch1"
        );
        assert_eq!(
            chapters[0].release_time.as_deref(),
            Some("2024-01-01T00:00:00.000Z")
        );
        assert_eq!(chapters[1].chapter_number, Some(2.0));
    }

    #[test]
    fn maps_statuses() {
        assert_eq!(status(Some("OnGoing")).as_deref(), Some("Ongoing"));
        assert_eq!(status(Some("Completed")).as_deref(), Some("Completed"));
        assert_eq!(status(Some("Hiatus")).as_deref(), Some("On Hiatus"));
        assert_eq!(status(Some("Dropped")).as_deref(), Some("Cancelled"));
        assert_eq!(status(Some("weird")).as_deref(), Some("Unknown"));
    }

    #[test]
    fn cleans_summary_and_chapter_html() {
        assert_eq!(
            html_text("<p>One</p><br><p>Two &amp; three</p>"),
            "One\n\nTwo & three"
        );
        assert_eq!(
            chapter_text_from_page(CHAPTER_PAGE).unwrap(),
            "Hello & welcome.\n\nSecond line."
        );
    }

    #[test]
    fn strips_webnovel_ads_and_watermarks() {
        let body = r#"{"success":true,"data":{"chapter":{"content":"<p>Keep this.</p><p>Find authorized novels in Webnovel for faster updates, better experience. Please click www.webnovel.com for visiting.</p><p>Free\u200bwebnovel and done.</p>"}}}"#;
        let text = chapter_text_from_api_body(body).unwrap();
        assert_eq!(text, "Keep this.\n\nand done.");
        assert_eq!(
            strip_webnovel_notice("Find authorized novels in Webnovel somewhere"),
            "Find authorized novels in Webnovel somewhere"
        );
    }

    #[test]
    fn reports_missing_chapter_content() {
        let body = r#"{"success":false,"message":"Chapter not found","data":null}"#;
        assert!(
            chapter_text_from_api_body(body)
                .unwrap_err()
                .contains("not found")
        );
        assert!(chapter_text_from_page("<html><body></body></html>").is_err());
    }

    #[test]
    #[ignore = "requires network access to NovelBuddy"]
    fn live_popular_search_novel_and_chapter() {
        let popular = NovelBuddy.popular(1, false).expect("popular");
        assert!(!popular.is_empty());
        assert!(popular.iter().all(|item| !item.path.starts_with('/')));

        let results = NovelBuddy.search("shadow", 1).expect("search");
        assert!(!results.is_empty());

        let novel = NovelBuddy.novel("shadows-oath").expect("novel");
        assert_eq!(novel.name, "Shadow's Oath");
        assert!(novel.cover.is_some());
        assert!(novel.chapters.len() > 50);
        let first = novel.chapters.first().expect("first chapter");
        assert_eq!(first.chapter_number, Some(1.0));
        assert!(first.path.contains("chapterId="));

        let text = NovelBuddy.chapter(&first.path).expect("chapter");
        assert!(text.len() > 1_000);
        assert!(!text.contains("<p>"));
    }
}
