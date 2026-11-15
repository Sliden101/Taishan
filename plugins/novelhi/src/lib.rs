//! NovelHi source plugin for Taishan.
//!
//! Novel paths keep the shape the upstream plugin uses (`s/<simpleName>`), which the site answers
//! with a 301 to its canonical `/novel/<genre>/<slug>` URL. Chapter numbers follow the same rule
//! (`s/<simpleName>/<indexNum>`), so saved library entries stay valid.
//!
//! The chapter body is not in the chapter page. The page carries a content path and one-time
//! token; the content endpoint answers with ROT13-obfuscated markup and requires a
//! `userClientMarkKey` cookie plus `X-Requested-With: XMLHttpRequest`.

use scraper::{ElementRef, Html, Node, Selector};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, cover};

const SITE: &str = "https://novelhi.com";
const PAGE_SIZE: u32 = 10;
const MAX_CHAPTERS: u32 = 42_121;
const SKIPPED_TAGS: &[&str] = &["script", "style", "ins", "noscript"];

#[derive(Debug, Deserialize)]
struct Envelope<T> {
    data: Option<T>,
    #[serde(default)]
    msg: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BookList {
    #[serde(default)]
    list: Option<Vec<Book>>,
}

#[derive(Debug, Deserialize)]
struct Book {
    #[serde(rename = "bookName", default)]
    name: String,
    #[serde(rename = "simpleName", default)]
    simple_name: String,
    #[serde(rename = "picUrl", default)]
    cover: Option<String>,
    #[serde(rename = "bookDesc", default)]
    summary: Option<String>,
    #[serde(rename = "authorName", default)]
    author: Option<String>,
    #[serde(rename = "bookStatus", default)]
    status: Option<String>,
    #[serde(default)]
    genres: Option<Vec<Genre>>,
}

#[derive(Debug, Deserialize)]
struct Genre {
    #[serde(rename = "genreName", default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct IndexPage {
    #[serde(default)]
    list: Option<Vec<ChapterIndex>>,
}

#[derive(Debug, Deserialize)]
struct ChapterIndex {
    #[serde(rename = "indexNum", default)]
    number: String,
    #[serde(rename = "indexName", default)]
    name: Option<String>,
    #[serde(rename = "createTime", default)]
    created: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ContentBody {
    #[serde(default)]
    content: Option<String>,
}

/// NovelHi source.
pub struct NovelHi;

impl NovelHi {
    fn list(&self, page: u32, keyword: Option<&str>) -> Result<Vec<NovelItem>, String> {
        let cookie = cookie_value();
        let envelope: Envelope<BookList> = fetch_json(&list_url(page, keyword), &cookie)?;
        let list = unwrap_data(envelope, "a novel list")?
            .list
            .unwrap_or_default();
        Ok(list.into_iter().filter_map(book_item).collect())
    }

    /// Finds the list entry for a novel, which carries the same metadata the upstream reader reads from the
    /// search API.
    fn find_book(&self, name: &str, slug: &str) -> Result<Option<Book>, String> {
        let cookie = cookie_value();
        let envelope: Envelope<BookList> = fetch_json(&list_url(1, Some(name)), &cookie)?;
        let list = unwrap_data(envelope, "a novel list")?
            .list
            .unwrap_or_default();
        Ok(list
            .into_iter()
            .find(|book| book.simple_name.trim() == slug))
    }
}

fn list_url(page: u32, keyword: Option<&str>) -> String {
    let page = page.max(1);
    let mut url = format!("{SITE}/book/searchByPageInShelf?curr={page}&limit={PAGE_SIZE}");
    if let Some(keyword) = keyword.map(str::trim).filter(|value| !value.is_empty()) {
        url.push_str("&keyword=");
        url.push_str(&urlencoding::encode(keyword));
    }
    url
}

impl Source for NovelHi {
    fn popular(&self, page: u32, _latest: bool) -> Result<Vec<NovelItem>, String> {
        // The shelf endpoint is already ordered by most recent chapter update, and the site's
        // update-period filter currently returns nothing, so `latest` has no separate meaning.
        self.list(page, None)
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        self.list(page, Some(query))
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let slug = novel_slug(path)?;
        let cookie = cookie_value();
        let html = fetch_html(&format!("{SITE}/s/{slug}"), &cookie)?;
        let document = Html::parse_document(&html);

        if let Some(notice) = page_notice(&document) {
            if is_removed_notice(&notice) {
                return Err("This novel has been removed and is no longer available.".into());
            }
        }

        let name = page_name(&document).unwrap_or_else(|| "Untitled".into());
        let Some(book_id) = page_book_id(&document) else {
            return Err(format!("NovelHi has no novel page for {path}."));
        };
        let mut cover = page_cover(&document);
        let mut author = labeled_value(&document, "Author");
        let mut status = labeled_value(&document, "Status").and_then(|value| {
            let status = normalize_status(&value);
            (!status.is_empty()).then_some(status)
        });
        let mut summary = page_summary(&document);

        let mut genres = fetch_genres(&book_id, &cookie).ok().flatten();
        let index_url = format!(
            "{SITE}/book/queryIndexList?bookId={}&curr=1&limit={MAX_CHAPTERS}",
            urlencoding::encode(&book_id)
        );
        let envelope: Envelope<IndexPage> = fetch_json(&index_url, &cookie)?;
        let list = unwrap_data(envelope, "a chapter list")?
            .list
            .unwrap_or_default();
        // The index endpoint returns newest first; readers and Taishan expect oldest first.
        let chapters: Vec<ChapterItem> = list
            .into_iter()
            .rev()
            .filter_map(|chapter| chapter_item(&slug, chapter))
            .collect();

        let missing_metadata =
            author.is_none() || status.is_none() || summary.is_none() || genres.is_none();
        if missing_metadata || cover.is_none() {
            // The list API carries the same metadata the upstream plugin reads from search.
            if let Ok(Some(book)) = self.find_book(&name, &slug) {
                let Book {
                    cover: book_cover,
                    summary: book_summary,
                    author: book_author,
                    status: book_status,
                    genres: book_genres,
                    ..
                } = book;
                if cover.is_none() {
                    cover = resolve_url(book_cover);
                }
                if author.is_none() {
                    author = book_author
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty());
                }
                if status.is_none() {
                    status = book_status
                        .map(|value| normalize_status(&value))
                        .filter(|value| !value.is_empty());
                }
                if summary.is_none() {
                    summary = book_summary.as_deref().and_then(summary_text);
                }
                if genres.is_none() {
                    genres = book_genres.and_then(join_genres);
                }
            }
        }

        Ok(SourceNovel {
            name,
            path: format!("s/{slug}"),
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

    fn chapter(&self, path: &str) -> Result<String, String> {
        let (slug, number) = chapter_parts(path)?;
        let cookie = cookie_value();
        let chapter_url = format!("{SITE}/s/{slug}/{number}");
        let html = fetch_html(&chapter_url, &cookie)?;
        let document = Html::parse_document(&html);

        let content_path = attr(&document, "#chapterContentPath", "value");
        let token = attr(&document, "#chapterContentToken", "value");
        let (Some(content_path), Some(token)) = (content_path, token) else {
            if let Some(notice) = page_notice(&document) {
                return Err(format!("NovelHi could not serve this chapter: {notice}"));
            }
            return Err("NovelHi returned no chapter content location.".into());
        };

        let content_url = absolute_url(&content_path);
        let separator = if content_url.contains('?') { '&' } else { '?' };
        let url = format!(
            "{content_url}{separator}token={}",
            urlencoding::encode(&token)
        );
        let body = taishan_plugin_api::http::get_with_headers(
            &url,
            &[
                ("Accept", "application/json, text/plain, */*"),
                ("Cookie", &cookie),
                ("Referer", &chapter_url),
                ("X-Requested-With", "XMLHttpRequest"),
            ],
        )
        .map_err(|error| format!("NovelHi request failed: {error}"))?;
        let envelope: Envelope<ContentBody> = serde_json::from_str(&body)
            .map_err(|error| format!("NovelHi returned invalid chapter JSON: {error}"))?;
        let content = unwrap_data(envelope, "chapter content")?;
        let raw = content
            .content
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "NovelHi returned an empty chapter.".to_string())?;
        let text = chapter_text(&raw);
        if text.is_empty() {
            return Err("NovelHi returned an empty chapter.".to_string());
        }
        Ok(text)
    }
}

fn fetch_json<T: DeserializeOwned>(url: &str, cookie: &str) -> Result<T, String> {
    let body = taishan_plugin_api::http::get_with_headers(
        url,
        &[
            ("Accept", "application/json, text/plain, */*"),
            ("Cookie", cookie),
        ],
    )
    .map_err(|error| format!("NovelHi request failed: {error}"))?;
    serde_json::from_str(&body).map_err(|error| format!("NovelHi returned invalid JSON: {error}"))
}

fn fetch_html(url: &str, cookie: &str) -> Result<String, String> {
    taishan_plugin_api::http::get_with_headers(
        url,
        &[
            (
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            ),
            ("Accept-Language", "en-US,en;q=0.9"),
            ("Cookie", cookie),
        ],
    )
    .map_err(|error| format!("NovelHi request failed: {error}"))
}

fn fetch_genres(book_id: &str, cookie: &str) -> Result<Option<String>, String> {
    let url = format!(
        "{SITE}/book/queryBookGenre?bookId={}",
        urlencoding::encode(book_id)
    );
    let envelope: Envelope<Vec<Genre>> = fetch_json(&url, cookie)?;
    let Some(genres) = envelope.data else {
        return Ok(None);
    };
    Ok(join_genres(genres))
}

fn join_genres(genres: Vec<Genre>) -> Option<String> {
    let names: Vec<String> = genres
        .into_iter()
        .map(|genre| genre.name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();
    (!names.is_empty()).then(|| names.join(", "))
}

fn unwrap_data<T>(envelope: Envelope<T>, what: &str) -> Result<T, String> {
    envelope.data.ok_or_else(|| {
        let message = envelope.msg.unwrap_or_default();
        let message = message.trim();
        if message.is_empty() {
            format!("NovelHi returned no {what}.")
        } else {
            format!("NovelHi could not return {what}: {message}")
        }
    })
}

/// A per-request marker cookie. NovelHi rejects the content endpoint with HTTP 500 unless some
/// `userClientMarkKey` cookie is present; the value itself is not validated.
fn cookie_value() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let mixed = nanos ^ (std::process::id() as u128).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        format!("userClientMarkKey={mixed:032x}")
    }
    #[cfg(target_arch = "wasm32")]
    {
        "userClientMarkKey=6f1a0c4b8d2e5f7a9b3c1d0e2f4a6b8c".to_string()
    }
}

fn book_item(book: Book) -> Option<NovelItem> {
    let simple_name = book.simple_name.trim();
    if simple_name.is_empty() {
        return None;
    }
    let name = book.name.trim();
    Some(NovelItem {
        name: if name.is_empty() {
            simple_name.to_string()
        } else {
            name.to_string()
        },
        path: format!("s/{simple_name}"),
        cover: resolve_url(book.cover),
    })
}

fn chapter_item(slug: &str, chapter: ChapterIndex) -> Option<ChapterItem> {
    let number = chapter.number.trim();
    if number.is_empty() {
        return None;
    }
    let name = chapter
        .name
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("Chapter {number}"));
    Some(ChapterItem {
        name,
        path: format!("s/{slug}/{number}"),
        chapter_number: number.parse::<f32>().ok(),
        release_time: chapter
            .created
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        page: None,
        scanlator: None,
    })
}

fn normalize_status(value: &str) -> String {
    let trimmed = value.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "" => String::new(),
        "0" | "ongoing" => "Ongoing".into(),
        "1" | "completed" | "complete" => "Completed".into(),
        _ => trimmed.to_string(),
    }
}

fn page_name(document: &Html) -> Option<String> {
    ["b.layui-icon", ".tit h1", ".book_info .tit h1", "h1"]
        .iter()
        .find_map(|selector| text_of(document, selector))
}

fn page_cover(document: &Html) -> Option<String> {
    const IMAGES: &[&str] = &[
        ".cover img",
        ".decorate-img img",
        "img.cover",
        ".book_cover img",
        "img[alt*=\"novel cover\"]",
    ];
    for selector in IMAGES {
        if let Some(value) =
            attr(document, selector, "src").or_else(|| attr(document, selector, "data-src"))
        {
            return resolve_url(Some(value));
        }
    }
    for selector in [".cover", ".decorate-img", "a.book_cover"] {
        if let Some(value) =
            attr(document, selector, "src").or_else(|| attr(document, selector, "href"))
        {
            return resolve_url(Some(value));
        }
    }
    None
}

fn page_summary(document: &Html) -> Option<String> {
    let selector = Selector::parse(".detail-desc, .intro_txt").ok()?;
    let element = document.select(&selector).next()?;
    let html = element.inner_html();
    summary_text(&html)
}

fn page_book_id(document: &Html) -> Option<String> {
    attr(document, "#bookId", "value").or_else(|| attr(document, "input[name=\"bookId\"]", "value"))
}

fn labeled_value(document: &Html, label: &str) -> Option<String> {
    let selector = Selector::parse("span.item, .book_info .list span").ok()?;
    for element in document.select(&selector) {
        if let Some(value) = labeled_text(&element, label) {
            return Some(value);
        }
    }
    let selector = Selector::parse(".book_info .list li").ok()?;
    for element in document.select(&selector) {
        let text = element_text(&element);
        if text.matches(':').count() == 1 {
            if let Some(value) = labeled_text(&element, label) {
                return Some(value);
            }
        }
    }
    None
}

fn labeled_text(element: &ElementRef<'_>, label: &str) -> Option<String> {
    let text = element_text(element);
    let (key, value) = text.split_once(':')?;
    if key.trim().eq_ignore_ascii_case(label) {
        let value = value.trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    None
}

fn page_notice(document: &Html) -> Option<String> {
    let selector = Selector::parse("#translate, .orderBox").ok()?;
    document
        .select(&selector)
        .map(|element| element_text(&element))
        .find(|text| !text.is_empty())
}

fn is_removed_notice(notice: &str) -> bool {
    let notice = notice.to_ascii_lowercase();
    ["removed", "no longer available", "copyright"]
        .iter()
        .any(|needle| notice.contains(needle))
}

fn text_of(document: &Html, selector: &str) -> Option<String> {
    let selector = Selector::parse(selector).ok()?;
    document
        .select(&selector)
        .map(|element| element_text(&element))
        .find(|text| !text.is_empty())
}

fn attr(document: &Html, selector: &str, attribute: &str) -> Option<String> {
    let selector = Selector::parse(selector).ok()?;
    document
        .select(&selector)
        .filter_map(|element| element.value().attr(attribute))
        .map(str::trim)
        .find(|value| !value.is_empty())
        .map(str::to_string)
}

fn element_text(element: &ElementRef<'_>) -> String {
    let mut text = String::new();
    for node in element.descendants() {
        let Node::Text(value) = node.value() else {
            continue;
        };
        let skipped = node.ancestors().any(|ancestor| {
            ancestor
                .value()
                .as_element()
                .is_some_and(|element| SKIPPED_TAGS.contains(&element.name()))
        });
        if !skipped {
            text.push_str(value);
        }
    }
    normalize_whitespace(&text)
}

fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn summary_text(html: &str) -> Option<String> {
    let html = br_to_newline(html);
    let fragment = Html::parse_fragment(&html);
    let selector = Selector::parse("p").expect("valid paragraph selector");
    let paragraphs: Vec<String> = fragment
        .select(&selector)
        .map(|paragraph| element_text(&paragraph))
        .filter(|text| !text.is_empty())
        .collect();
    if !paragraphs.is_empty() {
        return Some(paragraphs.join("\n\n"));
    }
    let text = element_text(&fragment.root_element());
    (!text.is_empty()).then_some(text)
}

fn paragraphs(html: &str) -> Vec<String> {
    let fragment = Html::parse_fragment(html);
    let selector = Selector::parse("p").expect("valid paragraph selector");
    let found: Vec<String> = fragment
        .select(&selector)
        .map(|paragraph| element_text(&paragraph))
        .filter(|text| !text.is_empty())
        .collect();
    if !found.is_empty() {
        return found;
    }
    let text = element_text(&fragment.root_element());
    if text.is_empty() {
        Vec::new()
    } else {
        vec![text]
    }
}

fn chapter_text(content: &str) -> String {
    let decoded = rot13_outside_tags(content);
    let markup = normalize_chapter_markup(&decoded);
    paragraphs(&markup).join("\n\n")
}

/// Rotates ASCII letters outside HTML tags, exactly like the upstream plugin's regex.
fn rot13_outside_tags(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'<' {
            if let Some(offset) = input[index + 1..].find('>') {
                let end = index + 1 + offset + 1;
                output.push_str(&input[index..end]);
                index = end;
                continue;
            }
        }
        let byte = bytes[index];
        if byte.is_ascii_alphabetic() {
            output.push(rot13_byte(byte) as char);
            index += 1;
        } else {
            let character = input[index..]
                .chars()
                .next()
                .expect("index is on a char boundary");
            output.push(character);
            index += character.len_utf8();
        }
    }
    output
}

fn rot13_byte(byte: u8) -> u8 {
    let base = if byte.is_ascii_lowercase() {
        b'a'
    } else {
        b'A'
    };
    base + (byte - base + 13) % 26
}

/// Replaces `<br>` variants with a newline so block text keeps its line breaks.
fn br_to_newline(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'<' {
            let after = &bytes[index + 1..];
            if after.len() >= 2 && after[..2].eq_ignore_ascii_case(b"br") {
                let mut end = index + 3;
                while bytes.get(end).is_some_and(u8::is_ascii_whitespace) {
                    end += 1;
                }
                if bytes.get(end) == Some(&b'/') {
                    end += 1;
                }
                if bytes.get(end) == Some(&b'>') {
                    output.push('\n');
                    index = end + 1;
                    continue;
                }
            }
        }
        let character = input[index..]
            .chars()
            .next()
            .expect("index is on a char boundary");
        output.push(character);
        index += character.len_utf8();
    }
    output
}

/// Rewrites NovelHi's `<sent>` sentence markers into paragraphs and drops `<br>` tags.
fn normalize_chapter_markup(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'<' {
            let after = &bytes[index + 1..];
            if after.len() >= 6 && after[..6].eq_ignore_ascii_case(b"/sent>") {
                output.push_str("</p>");
                index += 7;
                continue;
            }
            if after.len() >= 4 && after[..4].eq_ignore_ascii_case(b"sent") {
                let boundary = after
                    .get(4)
                    .is_none_or(|byte| !byte.is_ascii_alphanumeric() && *byte != b'_');
                if boundary {
                    output.push_str("<p");
                    index += 5;
                    continue;
                }
            }
            if after.len() >= 2 && after[..2].eq_ignore_ascii_case(b"br") {
                let mut end = index + 3;
                while bytes.get(end).is_some_and(u8::is_ascii_whitespace) {
                    end += 1;
                }
                if bytes.get(end) == Some(&b'/') {
                    end += 1;
                }
                if bytes.get(end) == Some(&b'>') {
                    index = end + 1;
                    continue;
                }
            }
        }
        let character = input[index..]
            .chars()
            .next()
            .expect("index is on a char boundary");
        output.push(character);
        index += character.len_utf8();
    }
    output
}

fn segments(path: &str) -> Vec<String> {
    let path = path.trim();
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let (path, absolute) = if let Some(rest) = path
        .strip_prefix("https://")
        .or_else(|| path.strip_prefix("http://"))
    {
        (rest, true)
    } else if let Some(rest) = path.strip_prefix("//") {
        (rest, true)
    } else {
        (path, false)
    };
    let mut parts: Vec<String> = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    if absolute {
        if !parts.is_empty() {
            parts.remove(0);
        }
    } else if parts.len() > 1
        && parts
            .first()
            .is_some_and(|part| part.contains('.') && !part.starts_with('.'))
    {
        parts.remove(0);
    }
    parts
}

fn novel_slug(path: &str) -> Result<String, String> {
    let mut parts = segments(path);
    if parts.len() >= 3 && parts.last().is_some_and(|part| part.parse::<u32>().is_ok()) {
        parts.pop();
    }
    let slug = parts
        .pop()
        .ok_or_else(|| format!("Invalid NovelHi novel path: {path}"))?;
    if slug.is_empty() || slug == "s" || slug == "novel" {
        return Err(format!("Invalid NovelHi novel path: {path}"));
    }
    Ok(slug)
}

fn chapter_parts(path: &str) -> Result<(String, String), String> {
    let parts = segments(path);
    let number = parts
        .last()
        .filter(|part| part.parse::<u32>().is_ok())
        .ok_or_else(|| format!("Invalid NovelHi chapter path: {path}"))?
        .clone();
    if parts.len() < 2 {
        return Err(format!("Invalid NovelHi chapter path: {path}"));
    }
    let slug = parts[parts.len() - 2].clone();
    if slug.is_empty() || slug == "s" || slug == "novel" {
        return Err(format!("Invalid NovelHi chapter path: {path}"));
    }
    Ok((slug, number))
}

/// Covers come from the list API (`picUrl`) and from the page itself; both can be relative.
fn resolve_url(value: Option<String>) -> Option<String> {
    cover::resolve(SITE, value.as_deref())
}

fn absolute_url(path: &str) -> String {
    let path = path.trim();
    if path.starts_with("http://") || path.starts_with("https://") {
        path.to_string()
    } else if let Some(rest) = path.strip_prefix("//") {
        format!("https://{rest}")
    } else if path.starts_with('/') {
        format!("{SITE}{path}")
    } else {
        format!("{SITE}/{path}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_novel_and_chapter_paths() {
        assert_eq!(
            novel_slug("s/Bewitching-Prince-Spoils-His-Wife").unwrap(),
            "Bewitching-Prince-Spoils-His-Wife"
        );
        assert_eq!(
            novel_slug("/novel/fantasy/bewitching-prince").unwrap(),
            "bewitching-prince"
        );
        assert_eq!(
            novel_slug("https://novelhi.com/novel/fantasy/bewitching-prince").unwrap(),
            "bewitching-prince"
        );
        assert_eq!(novel_slug("s/1920").unwrap(), "1920");
        assert_eq!(novel_slug("s/Novel/12").unwrap(), "Novel");
        assert_eq!(
            chapter_parts("s/Bewitching-Prince-Spoils-His-Wife/12").unwrap(),
            ("Bewitching-Prince-Spoils-His-Wife".into(), "12".into())
        );
        assert_eq!(
            chapter_parts("https://novelhi.com/s/Bewitching-Prince-Spoils-His-Wife/12?ref=1")
                .unwrap(),
            ("Bewitching-Prince-Spoils-His-Wife".into(), "12".into())
        );
        assert_eq!(
            chapter_parts("/novel/fantasy/bewitching-prince/7").unwrap(),
            ("bewitching-prince".into(), "7".into())
        );
        assert!(chapter_parts("s/Only-A-Novel").is_err());
        assert!(novel_slug("/s/").is_err());
    }

    #[test]
    fn decodes_rot13_only_outside_tags() {
        assert_eq!(
            rot13_outside_tags("<sent id=0>Cnva.</sent><br><br>Uryyb"),
            "<sent id=0>Pain.</sent><br><br>Hello"
        );
        assert_eq!(rot13_outside_tags("<sent>N</sent>"), "<sent>A</sent>");
    }

    #[test]
    fn turns_sentences_into_paragraphs() {
        let text =
            chapter_text("<sent id=0>Cnva.</sent><br><br><sent id=1>Uryyb \"jbeyq\".</sent>");
        assert_eq!(text, "Pain.\n\nHello \"world\".");
    }

    #[test]
    fn drops_scripts_styles_and_ins() {
        let text = chapter_text(
            "<sent id=0>Uryyb<script>alert(1)</script><ins>uggcf</ins> <style>.x{}</style>Jbeyq</sent><br>",
        );
        assert_eq!(text, "Hello World");
    }

    #[test]
    fn falls_back_to_text_without_sentence_tags() {
        let text = chapter_text("Nyy gur jbeyq.");
        assert_eq!(text, "All the world.");
    }

    #[test]
    fn normalizes_statuses() {
        assert_eq!(normalize_status("Ongoing"), "Ongoing");
        assert_eq!(normalize_status("completed"), "Completed");
        assert_eq!(normalize_status("1"), "Completed");
        assert_eq!(normalize_status("0"), "Ongoing");
        assert_eq!(normalize_status("Hiatus"), "Hiatus");
    }

    #[test]
    fn maps_book_lists_to_items() {
        let envelope: Envelope<BookList> = serde_json::from_str(
            r#"{"code":"200","msg":"SUCCESS","data":{"list":[
                {"bookName":"A","simpleName":"A-Slug","picUrl":"","bookStatus":"0"},
                {"bookName":"","simpleName":"B-Slug","picUrl":"//img.novelhi.com/b.webp","bookStatus":"1"}
            ]}}"#,
        )
        .unwrap();
        let items: Vec<NovelItem> = unwrap_data(envelope, "a novel list")
            .unwrap()
            .list
            .unwrap()
            .into_iter()
            .filter_map(book_item)
            .collect();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "A");
        assert_eq!(items[0].path, "s/A-Slug");
        assert!(items[0].cover.is_none());
        assert_eq!(items[1].name, "B-Slug");
        assert_eq!(
            items[1].cover.as_deref(),
            Some("https://img.novelhi.com/b.webp")
        );
    }

    #[test]
    fn reverses_chapter_indexes_and_keeps_numbers() {
        let envelope: Envelope<IndexPage> = serde_json::from_str(
            r#"{"code":"200","msg":"SUCCESS","data":{"list":[
                {"indexNum":"2","indexName":"Chapter 2","createTime":"2022-06-11T13:14:23.000+0000"},
                {"indexNum":"1","indexName":"","createTime":null}
            ]}}"#,
        )
        .unwrap();
        let list = unwrap_data(envelope, "a chapter list")
            .unwrap()
            .list
            .unwrap();
        let chapters: Vec<ChapterItem> = list
            .into_iter()
            .rev()
            .filter_map(|chapter| chapter_item("Novel", chapter))
            .collect();
        assert_eq!(chapters[0].name, "Chapter 1");
        assert_eq!(chapters[0].path, "s/Novel/1");
        assert_eq!(chapters[0].chapter_number, Some(1.0));
        assert!(chapters[0].release_time.is_none());
        assert_eq!(chapters[1].path, "s/Novel/2");
        assert_eq!(
            chapters[1].release_time.as_deref(),
            Some("2022-06-11T13:14:23.000+0000")
        );
    }

    #[test]
    fn reports_server_messages_for_missing_data() {
        let envelope: Envelope<IndexPage> = serde_json::from_str(
            r#"{"code":"30002","msg":"Sorry, your request is too fast.","data":null}"#,
        )
        .unwrap();
        let error = unwrap_data(envelope, "a chapter list").unwrap_err();
        assert!(error.contains("too fast"));
    }

    #[test]
    fn summarises_html_with_paragraph_breaks() {
        assert_eq!(
            summary_text("<p>One</p><p>Two &amp; three</p>").as_deref(),
            Some("One\n\nTwo & three")
        );
        assert_eq!(
            summary_text("Plain <b>bold</b> text").as_deref(),
            Some("Plain bold text")
        );
    }

    #[test]
    fn extracts_metadata_from_novel_markup() {
        let document = Html::parse_document(
            r#"<input type="hidden" id="bookId" value="42"/>
            <a href="https://img.novelhi.com/cover/42.webp" class="book_cover">
              <img class="cover" src="https://img.novelhi.com/cover/42.webp" alt="X | novel cover"/>
            </a>
            <div class="tit"><h1>Example Novel</h1></div>
            <ul class="list"><li>
              <span class="item">Status: <em>Ongoing</em></span>
              <span class="item">Author: <em>Example Author</em></span>
            </li></ul>
            <p class="detail-desc">First line.<br>Second line.</p>"#,
        );
        assert_eq!(page_name(&document).as_deref(), Some("Example Novel"));
        assert_eq!(
            page_cover(&document).as_deref(),
            Some("https://img.novelhi.com/cover/42.webp")
        );
        assert_eq!(page_book_id(&document).as_deref(), Some("42"));
        assert_eq!(
            labeled_value(&document, "Author").as_deref(),
            Some("Example Author")
        );
        assert_eq!(
            labeled_value(&document, "Status").as_deref(),
            Some("Ongoing")
        );
        assert_eq!(
            page_summary(&document).as_deref(),
            Some("First line. Second line.")
        );
    }

    #[test]
    fn keeps_absolute_and_relative_content_urls() {
        assert_eq!(
            absolute_url("/novel/fantasy/x/1/content"),
            "https://novelhi.com/novel/fantasy/x/1/content"
        );
        assert_eq!(
            absolute_url("https://cdn.example/content"),
            "https://cdn.example/content"
        );
        assert_eq!(
            absolute_url("//cdn.example/content"),
            "https://cdn.example/content"
        );
    }

    #[test]
    fn cover_urls_are_absolute_https_images() {
        assert_eq!(
            resolve_url(Some("https://img.novelhi.com/cover/1.webp".into())).as_deref(),
            Some("https://img.novelhi.com/cover/1.webp")
        );
        assert_eq!(
            resolve_url(Some("/cover/1.webp".into())).as_deref(),
            Some("https://novelhi.com/cover/1.webp")
        );
        assert_eq!(
            resolve_url(Some("http://img.novelhi.com/cover/1.webp".into())).as_deref(),
            Some("https://img.novelhi.com/cover/1.webp")
        );
        assert_eq!(resolve_url(Some("data:image/gif;base64,AAAA".into())), None);
        assert_eq!(resolve_url(Some("   ".into())), None);
        assert_eq!(resolve_url(None), None);
    }

    #[test]
    #[ignore = "requires network access to NovelHi"]
    fn live_popular_search_novel_and_chapter() {
        let source = NovelHi;
        let popular = source.popular(1, false).expect("popular novels");
        assert!(!popular.is_empty());
        assert!(popular[0].path.starts_with("s/"));

        let found = source
            .search("Bewitching Prince Spoils His Wife", 1)
            .expect("search results");
        assert!(found.iter().any(|item| item.path
            == "s/Bewitching-Prince-Spoils-His-Wife-Genius-Doctor-Unscrupulous-Consort"));

        let novel = source
            .novel("s/Bewitching-Prince-Spoils-His-Wife-Genius-Doctor-Unscrupulous-Consort")
            .expect("novel");
        assert!(novel.name.contains("Bewitching Prince"));
        assert!(novel.chapters.len() > 1_000);
        assert_eq!(
            novel.chapters[0].path,
            "s/Bewitching-Prince-Spoils-His-Wife-Genius-Doctor-Unscrupulous-Consort/1"
        );
        assert_eq!(novel.chapters[0].chapter_number, Some(1.0));
        assert!(novel.author.is_some());
        assert!(novel.status.is_some());

        let text = source.chapter(&novel.chapters[0].path).expect("chapter");
        assert!(text.len() > 500);
        assert!(!text.contains("<sent"));
        assert!(!text.contains("\n\n\n"));
    }
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(NovelHi);
