//! Light Novel World source plugin for Taishan.
//!
//! Light Novel World renders browse and novel pages as HTML, but serves search results and
//! chapter lists from a JSON API. This plugin follows the same split: browse results, novel
//! metadata, and chapter text are parsed from HTML, while searches and chapter lists come from
//! `https://lightnovelworld.org/api/`.
//!
//! Paths use the site's own shape:
//!
//! * novel: `novel/<slug>/`
//! * chapter: `novel/<slug>/chapter/<number>/`
//!
//! The chapter API is offset-paginated. [`Source::novel`] walks every offset so the returned
//! chapter list is complete; [`Source::page`] exposes the site's HTML chapter-list pagination
//! (`/novel/<slug>/chapters/?page=N`) when a host prefers page-by-page loading.

use std::cmp::Ordering;
use std::collections::HashSet;

use scraper::node::Node;
use scraper::{CaseSensitivity, ElementRef, Html, Selector};
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use taishan_plugin_api::http::get_with_headers;
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, SourcePage};

const SITE: &str = "https://lightnovelworld.org";
const CHAPTER_PAGE_SIZE: u32 = 500;
const HTML_ACCEPT: &str = "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8";
const JSON_ACCEPT: &str = "application/json, text/plain, */*";

pub struct LightNovelWorld;

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    novels: Vec<SearchNovel>,
}

#[derive(Deserialize)]
struct SearchNovel {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    cover_path: Option<String>,
}

#[derive(Deserialize)]
struct ChaptersResponse {
    #[serde(default)]
    chapters: Vec<ApiChapter>,
    #[serde(default, deserialize_with = "optional_u32")]
    total_chapters: Option<u32>,
}

#[derive(Deserialize)]
struct ApiChapter {
    #[serde(default, deserialize_with = "optional_f32")]
    number: Option<f32>,
    #[serde(default)]
    title: Option<String>,
}

#[derive(Debug)]
struct NovelMetadata {
    name: String,
    cover: Option<String>,
    author: Option<String>,
    status: Option<String>,
    genres: Option<String>,
    summary: Option<String>,
}

impl LightNovelWorld {
    fn fetch_chapters(slug: &str) -> Result<Vec<ChapterItem>, String> {
        let mut chapters = Vec::new();
        let mut offsets = vec![0u32];
        let mut index = 0;

        while index < offsets.len() {
            let offset = offsets[index];
            let page: ChaptersResponse = json_get(&chapters_api_url(slug, offset), "chapter list")?;
            if index == 0 {
                offsets = page_offsets(page.total_chapters.unwrap_or(0), CHAPTER_PAGE_SIZE);
            }
            if page.chapters.is_empty() {
                break;
            }
            chapters.extend(
                page.chapters
                    .into_iter()
                    .filter_map(|chapter| chapter_item(slug, chapter)),
            );
            index += 1;
        }

        chapters.sort_by(|left, right| {
            left.chapter_number
                .partial_cmp(&right.chapter_number)
                .unwrap_or(Ordering::Equal)
        });
        chapters.dedup_by(|left, right| left.chapter_number == right.chapter_number);
        Ok(chapters)
    }
}

impl Source for LightNovelWorld {
    fn popular(&self, page: u32, latest: bool) -> Result<Vec<NovelItem>, String> {
        let html = get_html(&popular_url(page.max(1), latest))?;
        let novels = parse_novel_list(&html);
        if novels.is_empty() {
            if let Some(reason) = unavailable(&html) {
                return Err(unavailable_error(reason));
            }
            if !looks_like_search_page(&html) {
                return Err(
                    "Light Novel World advanced search returned an unreadable page".to_string(),
                );
            }
        }
        Ok(novels)
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        let Some(url) = search_request(query, page) else {
            return Ok(Vec::new());
        };
        let response: SearchResponse = json_get(&url, "search")?;
        Ok(response
            .novels
            .into_iter()
            .filter_map(|novel| {
                let title = novel
                    .title
                    .as_deref()
                    .map(collapse)
                    .filter(|t| !t.is_empty())?;
                let slug = novel
                    .slug
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())?;
                Some(NovelItem {
                    name: title,
                    path: format!("novel/{slug}/"),
                    cover: novel.cover_path.as_deref().and_then(absolute_url),
                })
            })
            .collect())
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let slug = slug_from_novel_path(path)?;
        let html = get_html(&format!("{SITE}/novel/{slug}/"))?;
        let metadata = parse_novel_metadata(&html)?;
        let chapters = Self::fetch_chapters(&slug)?;
        Ok(SourceNovel {
            name: metadata.name,
            path: format!("novel/{slug}/"),
            cover: metadata.cover,
            author: metadata.author,
            artist: None,
            status: metadata.status,
            genres: metadata.genres,
            summary: metadata.summary,
            total_pages: 0,
            chapters,
        })
    }

    fn page(&self, path: &str, page_id: &str) -> Result<SourcePage, String> {
        let slug = slug_from_novel_path(path)?;
        let page: u32 = page_id
            .trim()
            .parse()
            .map_err(|_| format!("Invalid Light Novel World chapter page: {page_id}"))?;
        if page == 0 {
            return Err("Light Novel World chapter pages start at 1".to_string());
        }

        let html = get_html(&chapter_list_url(&slug, page))?;
        if let Some(total) = parse_total_pages(&html) {
            if page > total {
                return Err(format!(
                    "Light Novel World chapter page {page} is out of range (1-{total})"
                ));
            }
        }

        let chapters = parse_chapter_cards(&html, &slug);
        if chapters.is_empty() {
            return Err(match unavailable(&html) {
                Some(reason) => unavailable_error(reason),
                None => format!("Light Novel World chapter list page {page} had no chapters"),
            });
        }
        Ok(SourcePage { chapters })
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let html = get_html(&chapter_url(path)?)?;
        chapter_text(&html).ok_or_else(|| match unavailable(&html) {
            Some(reason) => unavailable_error(reason),
            None => format!("Light Novel World chapter page had no readable text: {path}"),
        })
    }
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(LightNovelWorld);

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("valid built-in selector")
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text_of(element: &ElementRef) -> String {
    collapse(&element.text().collect::<Vec<_>>().join(" "))
}

fn select_text(document: &Html, css: &str) -> Option<String> {
    document
        .select(&selector(css))
        .next()
        .map(|element| text_of(&element))
        .filter(|text| !text.is_empty())
}

fn get_html(url: &str) -> Result<String, String> {
    get_with_headers(url, &[("Accept", HTML_ACCEPT), ("Referer", SITE)])
        .map_err(|error| format!("Light Novel World request failed: {error}"))
}

fn json_get<T: DeserializeOwned>(url: &str, what: &str) -> Result<T, String> {
    let text = get_with_headers(url, &[("Accept", JSON_ACCEPT), ("Referer", SITE)])
        .map_err(|error| format!("Light Novel World {what} request failed: {error}"))?;
    serde_json::from_str(&text).map_err(|error| match unavailable(&text) {
        Some(reason) => unavailable_error(reason),
        None => format!("Light Novel World {what} returned unexpected content: {error}"),
    })
}

/// Reported when the site serves its shutdown notice or an interstitial instead of content.
fn unavailable(html: &str) -> Option<String> {
    let lower = html.to_lowercase();
    if lower.contains("this site has shut down") {
        return Some("the site has shut down and moved to chikari.moe".to_string());
    }
    if lower.contains("cf-browser-verification")
        || lower.contains("just a moment...")
        || lower.contains("attention required")
        || lower.contains("error 1020")
    {
        return Some("Cloudflare blocked the request".to_string());
    }
    None
}

fn unavailable_error(reason: impl AsRef<str>) -> String {
    format!("Light Novel World is unavailable: {}", reason.as_ref())
}

/// Distinguishes a legitimately empty result page from an unparseable one.
fn looks_like_search_page(html: &str) -> bool {
    ["recommendations-grid", "results-count", "advanced-search"]
        .iter()
        .any(|marker| html.contains(marker))
}

fn page_error(html: &str) -> String {
    match unavailable(html) {
        Some(reason) => unavailable_error(reason),
        None => {
            "Light Novel World returned an unreadable page; the layout may have changed".to_string()
        }
    }
}

fn path_segments(path: &str) -> Vec<&str> {
    let path = path.trim();
    let path = path.split(['?', '#']).next().unwrap_or(path);
    path.split('/')
        .filter(|segment| !segment.is_empty())
        .collect()
}

/// Canonical `novel/<slug>/` path for a browse link or novel path.
fn normalise_novel_path(href: &str) -> Option<String> {
    let parts = path_segments(href);
    let index = parts.iter().position(|part| *part == "novel")?;
    let slug = parts.get(index + 1)?.trim();
    if slug.is_empty() || matches!(slug, "chapter" | "chapters") {
        return None;
    }
    Some(format!("novel/{slug}/"))
}

fn slug_from_novel_path(path: &str) -> Result<String, String> {
    let parts = path_segments(path);
    let slug = match parts.iter().position(|part| *part == "novel") {
        Some(index) => parts.get(index + 1).copied(),
        None if parts.len() == 1 => parts.first().copied(),
        None => None,
    }
    .map(str::trim)
    .filter(|slug| !slug.is_empty())
    .filter(|slug| !matches!(*slug, "chapter" | "chapters"))
    .ok_or_else(|| format!("Invalid Light Novel World novel path: {path}"))?;
    Ok(slug.to_string())
}

fn chapter_parts(path: &str) -> Result<(String, String), String> {
    let parts = path_segments(path);
    let novel = parts
        .iter()
        .position(|part| *part == "novel")
        .ok_or_else(|| invalid_chapter_path(path))?;
    let slug = parts
        .get(novel + 1)
        .map(|slug| slug.trim())
        .filter(|slug| !slug.is_empty())
        .ok_or_else(|| invalid_chapter_path(path))?;
    let chapter = parts
        .iter()
        .position(|part| *part == "chapter")
        .ok_or_else(|| invalid_chapter_path(path))?;
    let number = parts
        .get(chapter + 1)
        .map(|number| number.trim())
        .filter(|number| !number.is_empty())
        .ok_or_else(|| invalid_chapter_path(path))?;
    if number.parse::<f32>().is_err() {
        return Err(invalid_chapter_path(path));
    }
    Ok((slug.to_string(), number.to_string()))
}

fn invalid_chapter_path(path: &str) -> String {
    format!("Invalid Light Novel World chapter path: {path}")
}

fn chapter_url(path: &str) -> Result<String, String> {
    let (slug, number) = chapter_parts(path)?;
    Ok(format!("{SITE}/novel/{slug}/chapter/{number}/"))
}

fn absolute_url(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with("https://") || raw.starts_with("http://") {
        Some(raw.to_string())
    } else if let Some(rest) = raw.strip_prefix("//") {
        Some(format!("https://{rest}"))
    } else {
        Some(format!("{SITE}/{}", raw.trim_start_matches('/')))
    }
}

fn popular_url(page: u32, latest: bool) -> String {
    let mut params = Vec::new();
    if latest {
        params.push("sort=new".to_string());
    }
    params.push("order=desc".to_string());
    if page > 1 {
        params.push(format!("page={page}"));
    }
    format!("{SITE}/advanced-search/?{}", params.join("&"))
}

fn search_url(query: &str) -> String {
    format!(
        "{SITE}/api/search/?q={}&search_type=title",
        urlencoding::encode(query)
    )
}

/// The search API has no page parameter, so only the first page can be requested.
fn search_request(query: &str, page: u32) -> Option<String> {
    let query = query.trim();
    (page <= 1 && !query.is_empty()).then(|| search_url(query))
}

fn chapters_api_url(slug: &str, offset: u32) -> String {
    format!(
        "{SITE}/api/novel/{}/chapters/?limit={CHAPTER_PAGE_SIZE}&offset={offset}",
        urlencoding::encode(slug)
    )
}

fn chapter_list_url(slug: &str, page: u32) -> String {
    if page <= 1 {
        format!("{SITE}/novel/{}/chapters/", urlencoding::encode(slug))
    } else {
        format!(
            "{SITE}/novel/{}/chapters/?page={page}",
            urlencoding::encode(slug)
        )
    }
}

fn page_offsets(total: u32, limit: u32) -> Vec<u32> {
    let mut offsets = vec![0];
    if limit == 0 {
        return offsets;
    }
    let mut offset = limit;
    while offset < total {
        offsets.push(offset);
        offset += limit;
    }
    offsets
}

fn chapter_item(slug: &str, chapter: ApiChapter) -> Option<ChapterItem> {
    let number = chapter.number?;
    let name = chapter
        .title
        .as_deref()
        .map(collapse)
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| format!("Chapter {number}"));
    Some(ChapterItem {
        name,
        path: format!("novel/{slug}/chapter/{number}/"),
        chapter_number: Some(number),
        release_time: None,
        page: None,
        scanlator: None,
    })
}

fn parse_novel_list(html: &str) -> Vec<NovelItem> {
    let document = Html::parse_document(html);
    let links = selector(".card-cover-link");
    let images = selector("img");
    let mut seen = HashSet::new();
    let mut novels = Vec::new();

    for link in document.select(&links) {
        let Some(href) = link.attr("href") else {
            continue;
        };
        let Some(path) = normalise_novel_path(href) else {
            continue;
        };
        let image = link.select(&images).next();
        let name = image
            .and_then(|image| image.attr("alt"))
            .map(collapse)
            .filter(|name| !name.is_empty())
            .or_else(|| ancestor_card_title(&link));
        let Some(name) = name else {
            continue;
        };
        if !seen.insert(path.clone()) {
            continue;
        }
        novels.push(NovelItem {
            name,
            path,
            cover: image
                .and_then(|image| image.attr("src"))
                .and_then(absolute_url),
        });
    }

    novels
}

fn ancestor_card_title(link: &ElementRef) -> Option<String> {
    let titles = selector(".card-title");
    link.ancestors()
        .filter_map(ElementRef::wrap)
        .find_map(|ancestor| ancestor.select(&titles).next().map(|title| text_of(&title)))
        .filter(|title| !title.is_empty())
}

fn parse_novel_metadata(html: &str) -> Result<NovelMetadata, String> {
    let document = Html::parse_document(html);
    let name = select_text(&document, ".novel-title")
        .or_else(|| select_text(&document, ".novel-header h1"))
        .ok_or_else(|| page_error(html))?;
    let cover = document
        .select(&selector(".novel-cover"))
        .next()
        .and_then(|image| image.attr("src"))
        .and_then(absolute_url);
    let author = author_name(&document);
    let status = document
        .select(&selector(".status-badge"))
        .next()
        .and_then(|badge| status_label(&badge));
    let genres = {
        let tags: Vec<String> = document
            .select(&selector(".genre-tag"))
            .filter(|tag| {
                !tag.value()
                    .has_class("more", CaseSensitivity::AsciiCaseInsensitive)
            })
            .map(|tag| text_of(&tag))
            .filter(|tag| !tag.is_empty())
            .collect();
        (!tags.is_empty()).then(|| tags.join(", "))
    };
    let summary = summary_text(&document);

    Ok(NovelMetadata {
        name,
        cover,
        author,
        status,
        genres,
        summary,
    })
}

fn author_name(document: &Html) -> Option<String> {
    for css in [".author-link", ".novel-author"] {
        if let Some(raw) = select_text(document, css) {
            let without_label = raw.strip_prefix("Author:").unwrap_or(&raw).trim();
            if !without_label.is_empty() {
                return Some(without_label.to_string());
            }
        }
    }
    None
}

fn summary_text(document: &Html) -> Option<String> {
    let paragraphs: Vec<String> = document
        .select(&selector(".summary-content p"))
        .map(|paragraph| text_of(&paragraph))
        .filter(|paragraph| !paragraph.is_empty())
        .collect();
    if !paragraphs.is_empty() {
        return Some(paragraphs.join("\n\n"));
    }
    select_text(document, ".summary-content")
}

fn status_label(badge: &ElementRef) -> Option<String> {
    let text = text_of(badge);
    let key = if text.is_empty() {
        badge
            .attr("class")
            .unwrap_or_default()
            .split_whitespace()
            .find(|class| *class != "status-badge")
            .unwrap_or_default()
            .to_lowercase()
    } else {
        text.to_lowercase()
    };
    Some(
        match key.as_str() {
            "ongoing" => "Ongoing",
            "completed" | "complete" => "Completed",
            "hiatus" | "paused" => "On Hiatus",
            _ => "Unknown",
        }
        .to_string(),
    )
}

fn parse_chapter_cards(html: &str, slug: &str) -> Vec<ChapterItem> {
    let document = Html::parse_document(html);
    let numbers = selector(".chapter-number");
    let titles = selector(".chapter-title");
    let times = selector(".chapter-time");

    document
        .select(&selector(".chapter-card"))
        .filter_map(|card| {
            let number = card
                .select(&numbers)
                .next()
                .map(|number| text_of(&number))
                .filter(|number| !number.is_empty())
                .or_else(|| {
                    card.attr("onclick")
                        .and_then(chapter_number_from_onclick)
                        .map(str::to_string)
                })?;
            let number: f32 = number.parse().ok()?;
            let name = card
                .select(&titles)
                .next()
                .map(|title| text_of(&title))
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| format!("Chapter {number}"));
            let release_time = card
                .select(&times)
                .next()
                .map(|time| text_of(&time))
                .filter(|time| !time.is_empty());
            Some(ChapterItem {
                name,
                path: format!("novel/{slug}/chapter/{number}/"),
                chapter_number: Some(number),
                release_time,
                page: None,
                scanlator: None,
            })
        })
        .collect()
}

fn chapter_number_from_onclick(onclick: &str) -> Option<&str> {
    let (_, rest) = onclick.split_once("/chapter/")?;
    let number = rest.split(['/', '\'', '"', '?']).next()?;
    (!number.is_empty()).then_some(number)
}

fn parse_total_pages(html: &str) -> Option<u32> {
    Html::parse_document(html)
        .select(&selector(".page-select option"))
        .filter_map(|option| option.attr("value"))
        .filter_map(|value| value.trim().parse::<u32>().ok())
        .max()
}

fn chapter_text(html: &str) -> Option<String> {
    let document = Html::parse_document(html);
    let container = document.select(&selector("#chapterText")).next()?;
    let mut blocks = Vec::new();
    let mut buffer = String::new();
    walk_text(*container, &mut blocks, &mut buffer);
    flush(&mut blocks, &mut buffer);
    (!blocks.is_empty()).then(|| blocks.join("\n\n"))
}

/// `ElementRef` derefs to its tree node, which is the type this walker recurses over.
type TreeNode<'a> = <ElementRef<'a> as std::ops::Deref>::Target;

fn walk_text(node: TreeNode<'_>, blocks: &mut Vec<String>, buffer: &mut String) {
    for child in node.children() {
        match child.value() {
            Node::Text(text) => buffer.push_str(&text),
            Node::Element(element) => {
                if unwanted_element(&element) {
                    continue;
                }
                match element.name() {
                    "br" => flush(blocks, buffer),
                    "p" | "div" | "section" | "article" | "blockquote" | "li" | "ul" | "ol"
                    | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "tr" | "table" => {
                        flush(blocks, buffer);
                        let mut inner = String::new();
                        walk_text(child, blocks, &mut inner);
                        flush(blocks, &mut inner);
                    }
                    _ => walk_text(child, blocks, buffer),
                }
            }
            _ => {}
        }
    }
}

fn flush(blocks: &mut Vec<String>, buffer: &mut String) {
    let text = collapse(buffer);
    buffer.clear();
    if !text.is_empty() {
        blocks.push(text);
    }
}

fn unwanted_element(element: &scraper::node::Element) -> bool {
    matches!(
        element.name(),
        "script" | "style" | "ins" | "iframe" | "noscript"
    ) || ["ads", "ad-container", "watermark"]
        .iter()
        .any(|class| element.has_class(class, CaseSensitivity::AsciiCaseInsensitive))
}

fn optional_f32<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f32>, D::Error> {
    match Option::<serde_json::Value>::deserialize(deserializer)? {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(number)) => number
            .as_f64()
            .map(|number| Some(number as f32))
            .ok_or_else(|| D::Error::custom("chapter number is out of range")),
        Some(serde_json::Value::String(text)) => {
            let text = text.trim();
            if text.is_empty() {
                Ok(None)
            } else {
                text.parse::<f32>().map(Some).map_err(D::Error::custom)
            }
        }
        Some(_) => Err(D::Error::custom(
            "chapter number must be a number or a numeric string",
        )),
    }
}

fn optional_u32<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    match Option::<serde_json::Value>::deserialize(deserializer)? {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(number)) => {
            let number = number
                .as_u64()
                .ok_or_else(|| D::Error::custom("chapter total is out of range"))?;
            u32::try_from(number)
                .map(Some)
                .map_err(|_| D::Error::custom("chapter total is out of range"))
        }
        Some(serde_json::Value::String(text)) => {
            let text = text.trim();
            if text.is_empty() {
                Ok(None)
            } else {
                text.parse::<u32>().map(Some).map_err(D::Error::custom)
            }
        }
        Some(_) => Err(D::Error::custom(
            "chapter total must be a number or a numeric string",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST_FIXTURE: &str = r#"
<!doctype html>
<html><body>
<div class="pagination-info">15569 novels found</div>
<div class="recommendations-grid">
    <div class="recommendation-card">
        <a href="/novel/at-the-end-of-that-memory/" class="card-cover-link">
            <div class="card-cover skel-wrap">
                <img src="/media/covers/batch_20/novel_15625.jpg" alt="At the End of That Memory" class="skel-img">
            </div>
        </a>
        <h3 class="card-title">At the End of That Memory</h3>
    </div>
    <div class="recommendation-card">
        <a href="https://lightnovelworld.org/novel/shadow-slave/?ref=home" class="card-cover-link">
            <img src="https://cdn.example.com/shadow-slave.jpg" alt="Shadow Slave">
        </a>
    </div>
    <a href="/novel/duplicate/" class="card-cover-link">
        <img src="/media/covers/duplicate.jpg" alt="Duplicate">
    </a>
    <a href="/novel/duplicate/" class="card-cover-link">
        <img src="/media/covers/duplicate.jpg" alt="Duplicate Again">
    </a>
    <a class="card-cover-link"><img src="/media/covers/no-href.jpg" alt="No Href"></a>
    <a href="/manga/not-a-novel/" class="card-cover-link"><img src="/media/covers/manga.jpg" alt="Not A Novel"></a>
    <div class="recommendation-card">
        <a href="/novel/title-from-card/" class="card-cover-link">
            <img src="/media/covers/title-from-card.jpg">
        </a>
        <h3 class="card-title">Title From Card</h3>
    </div>
</div>
</body></html>
"#;

    const NOVEL_FIXTURE: &str = r#"
<!doctype html>
<html><body>
<section class="novel-header" data-novel-id="53">
    <div class="container">
        <div class="novel-hero">
            <div class="novel-cover-container">
                <img src="/media/covers/batch_0/novel_53.jpg" alt="Shadow Slave" class="novel-cover">
            </div>
            <div class="novel-info">
                <h1 class="novel-title">Shadow Slave</h1>
                <p class="novel-author">Author: Guiltythree</p>
                <div class="novel-stats-grid">
                    <div class="stat-box status-box">
                        <span class="status-badge ongoing">Ongoing</span>
                    </div>
                </div>
                <div class="novel-genres">
                    <span class="genres-label">Genres</span>
                    <div class="genre-tags">
                        <span class="genre-tag action">ACTION</span>
                        <span class="genre-tag adventure">ADVENTURE</span>
                        <span class="genre-tag fantasy">FANTASY</span>
                        <span class="genre-tag more">+4</span>
                    </div>
                </div>
            </div>
        </div>
    </div>
</section>
<div class="summary-section">
    <h2 class="summary-title">Summary</h2>
    <div class="summary-content">
        <p>Growing up in poverty, Sunny never expected anything good from life.</p>
        <p>However, even he did not anticipate being chosen by the Nightmare Spell.</p>
    </div>
</div>
</body></html>
"#;

    const CHAPTER_API_FIXTURE: &str = r#"{
        "chapters": [
            {"number": 2, "title": "  Chapter 2 - Slave Caravan  "},
            {"number": 1, "title": ""},
            {"number": "3", "title": "Chapter 3 - The Strings of Fate"},
            {"title": "Chapter without a number"}
        ],
        "total_chapters": "3"
    }"#;

    const CHAPTER_LIST_FIXTURE: &str = r#"
<!doctype html>
<html><body>
<div class="pagination-controls">
    <div class="pagination-pages">
        <div class="page-selector">
            <span>Page</span>
            <select id="pageSelect" class="page-select">
                <option value="1" selected>1</option>
                <option value="2">2</option>
                <option value="58">58</option>
            </select>
            <span>of 58</span>
        </div>
    </div>
</div>
<div class="chapters-grid">
    <div class="chapter-card" onclick="location.href='/novel/shadow-slave/chapter/1/'">
        <div class="chapter-number">1</div>
        <div class="chapter-info">
            <h3 class="chapter-title">
                Chapter 1 - 1: Nightmare Begins
            </h3>
            <p class="chapter-time">3 weeks, 2 days ago</p>
        </div>
    </div>
    <div class="chapter-card" onclick="location.href='/novel/shadow-slave/chapter/2/'">
        <div class="chapter-number">2</div>
        <div class="chapter-info">
            <h3 class="chapter-title">Chapter 2 - 2: Slave Caravan</h3>
            <p class="chapter-time">3 weeks, 2 days ago</p>
        </div>
    </div>
    <div class="chapter-card" onclick="location.href='/novel/shadow-slave/chapter/3/'">
        <div class="chapter-info">
            <h3 class="chapter-title">Chapter 3 - 3: The Strings of Fate</h3>
        </div>
    </div>
</div>
</body></html>
"#;

    const CHAPTER_TEXT_FIXTURE: &str = r#"
<!doctype html>
<html><body>
<div id="chapterText">
    <script>console.log("tracking")</script>
    <style>.x { color: red; }</style>
    <p>First paragraph with <strong>bold</strong> text.</p>
    <p>Second&nbsp;paragraph.</p>
    <ins class="adsbygoogle">Advertisement</ins>
    <div class="ad-container"><p>Buy the ebook</p></div>
    <iframe src="https://ads.example/frame"></iframe>
    <div class="watermark">Watermarked by a scraper</div>
    <p>  Third   line
        with whitespace.</p>
    <p>Before<br>After</p>
</div>
</body></html>
"#;

    const SHUTDOWN_FIXTURE: &str = r#"
<!doctype html>
<html>
<head><title>This site has shut down — Light Novel World</title></head>
<body>
<p>This site is now closed. It has been merged into chikari.moe.</p>
</body>
</html>
"#;

    fn status_of(html: &str) -> Option<String> {
        let document = Html::parse_fragment(html);
        document
            .select(&selector(".status-badge"))
            .next()
            .and_then(|badge| status_label(&badge))
    }

    #[test]
    fn parses_novel_paths() {
        assert_eq!(
            slug_from_novel_path("novel/shadow-slave/").unwrap(),
            "shadow-slave"
        );
        assert_eq!(
            slug_from_novel_path("novel/shadow-slave").unwrap(),
            "shadow-slave"
        );
        assert_eq!(
            slug_from_novel_path("https://lightnovelworld.org/novel/shadow-slave/?ref=home#top")
                .unwrap(),
            "shadow-slave"
        );
        assert_eq!(
            slug_from_novel_path("/novel/shadow-slave/chapter/1/").unwrap(),
            "shadow-slave"
        );
        assert_eq!(
            slug_from_novel_path("shadow-slave").unwrap(),
            "shadow-slave"
        );
        assert!(slug_from_novel_path("").is_err());
        assert!(slug_from_novel_path("novel/").is_err());
        assert!(slug_from_novel_path("https://lightnovelworld.org").is_err());

        assert_eq!(
            normalise_novel_path("/novel/at-the-end-of-that-memory/").as_deref(),
            Some("novel/at-the-end-of-that-memory/")
        );
        assert_eq!(
            normalise_novel_path("https://lightnovelworld.org/novel/shadow-slave/?ref=home")
                .as_deref(),
            Some("novel/shadow-slave/")
        );
        assert_eq!(normalise_novel_path("/manga/not-a-novel/"), None);
        assert_eq!(normalise_novel_path("/novel/"), None);
    }

    #[test]
    fn parses_chapter_paths() {
        assert_eq!(
            chapter_parts("novel/shadow-slave/chapter/42/").unwrap(),
            ("shadow-slave".to_string(), "42".to_string())
        );
        assert_eq!(
            chapter_parts("https://lightnovelworld.org/novel/shadow-slave/chapter/42/?page=1")
                .unwrap(),
            ("shadow-slave".to_string(), "42".to_string())
        );
        assert_eq!(
            chapter_parts("/novel/shadow-slave/chapter/42").unwrap(),
            ("shadow-slave".to_string(), "42".to_string())
        );
        assert!(chapter_parts("novel/shadow-slave/").is_err());
        assert!(chapter_parts("novel/shadow-slave/chapter/").is_err());
        assert!(chapter_parts("novel/shadow-slave/chapter/not-a-number/").is_err());

        assert_eq!(
            chapter_url("novel/shadow-slave/chapter/42/").unwrap(),
            "https://lightnovelworld.org/novel/shadow-slave/chapter/42/"
        );
        assert_eq!(
            chapter_url("https://lightnovelworld.org/novel/shadow-slave/chapter/1/?from=list")
                .unwrap(),
            "https://lightnovelworld.org/novel/shadow-slave/chapter/1/"
        );
    }

    #[test]
    fn builds_request_urls() {
        assert_eq!(
            popular_url(1, false),
            "https://lightnovelworld.org/advanced-search/?order=desc"
        );
        assert_eq!(
            popular_url(3, false),
            "https://lightnovelworld.org/advanced-search/?order=desc&page=3"
        );
        assert_eq!(
            popular_url(1, true),
            "https://lightnovelworld.org/advanced-search/?sort=new&order=desc"
        );
        assert_eq!(
            search_url("shadow slave"),
            "https://lightnovelworld.org/api/search/?q=shadow%20slave&search_type=title"
        );
        assert_eq!(
            chapters_api_url("shadow-slave", 500),
            "https://lightnovelworld.org/api/novel/shadow-slave/chapters/?limit=500&offset=500"
        );
        assert_eq!(
            chapter_list_url("shadow-slave", 1),
            "https://lightnovelworld.org/novel/shadow-slave/chapters/"
        );
        assert_eq!(
            chapter_list_url("shadow-slave", 2),
            "https://lightnovelworld.org/novel/shadow-slave/chapters/?page=2"
        );

        assert!(search_request("  ", 1).is_none());
        assert!(search_request("shadow", 2).is_none());
        assert_eq!(search_request("  shadow  ", 1), Some(search_url("shadow")));
    }

    #[test]
    fn plans_chapter_offsets() {
        assert_eq!(page_offsets(0, 500), vec![0]);
        assert_eq!(page_offsets(1, 500), vec![0]);
        assert_eq!(page_offsets(500, 500), vec![0]);
        assert_eq!(page_offsets(501, 500), vec![0, 500]);
        assert_eq!(
            page_offsets(2882, 500),
            vec![0, 500, 1000, 1500, 2000, 2500]
        );
        assert_eq!(page_offsets(100, 0), vec![0]);
    }

    #[test]
    fn parses_novel_list() {
        let novels = parse_novel_list(LIST_FIXTURE);
        assert_eq!(novels.len(), 4);

        assert_eq!(novels[0].name, "At the End of That Memory");
        assert_eq!(novels[0].path, "novel/at-the-end-of-that-memory/");
        assert_eq!(
            novels[0].cover.as_deref(),
            Some("https://lightnovelworld.org/media/covers/batch_20/novel_15625.jpg")
        );

        assert_eq!(novels[1].name, "Shadow Slave");
        assert_eq!(novels[1].path, "novel/shadow-slave/");
        assert_eq!(
            novels[1].cover.as_deref(),
            Some("https://cdn.example.com/shadow-slave.jpg")
        );

        assert_eq!(novels[2].name, "Duplicate");
        assert_eq!(novels[2].path, "novel/duplicate/");

        assert_eq!(novels[3].name, "Title From Card");
        assert_eq!(novels[3].path, "novel/title-from-card/");
        assert_eq!(
            novels[3].cover.as_deref(),
            Some("https://lightnovelworld.org/media/covers/title-from-card.jpg")
        );
    }

    #[test]
    fn parses_novel_metadata() {
        let novel = parse_novel_metadata(NOVEL_FIXTURE).unwrap();
        assert_eq!(novel.name, "Shadow Slave");
        assert_eq!(
            novel.cover.as_deref(),
            Some("https://lightnovelworld.org/media/covers/batch_0/novel_53.jpg")
        );
        assert_eq!(novel.author.as_deref(), Some("Guiltythree"));
        assert_eq!(novel.status.as_deref(), Some("Ongoing"));
        assert_eq!(novel.genres.as_deref(), Some("ACTION, ADVENTURE, FANTASY"));
        assert_eq!(
            novel.summary.as_deref(),
            Some(
                "Growing up in poverty, Sunny never expected anything good from life.\n\n\
                 However, even he did not anticipate being chosen by the Nightmare Spell."
            )
        );
    }

    #[test]
    fn maps_status_labels() {
        assert_eq!(
            status_of(r#"<span class="status-badge ongoing">Ongoing</span>"#).as_deref(),
            Some("Ongoing")
        );
        assert_eq!(
            status_of(r#"<span class="status-badge">Completed</span>"#).as_deref(),
            Some("Completed")
        );
        assert_eq!(
            status_of(r#"<span class="status-badge">complete</span>"#).as_deref(),
            Some("Completed")
        );
        assert_eq!(
            status_of(r#"<span class="status-badge">Hiatus</span>"#).as_deref(),
            Some("On Hiatus")
        );
        assert_eq!(
            status_of(r#"<span class="status-badge">Paused</span>"#).as_deref(),
            Some("On Hiatus")
        );
        assert_eq!(
            status_of(r#"<span class="status-badge dropped"></span>"#).as_deref(),
            Some("Unknown")
        );
        assert_eq!(
            status_of(r#"<span class="status-badge">Dropped</span>"#).as_deref(),
            Some("Unknown")
        );
        assert_eq!(status_of("<p>No badge</p>"), None);
    }

    #[test]
    fn parses_chapter_api_json() {
        let response: ChaptersResponse = serde_json::from_str(CHAPTER_API_FIXTURE).unwrap();
        assert_eq!(response.total_chapters, Some(3));
        assert_eq!(response.chapters.len(), 4);

        let mut chapters: Vec<ChapterItem> = response
            .chapters
            .into_iter()
            .filter_map(|chapter| chapter_item("shadow-slave", chapter))
            .collect();
        chapters.sort_by(|left, right| {
            left.chapter_number
                .partial_cmp(&right.chapter_number)
                .unwrap_or(Ordering::Equal)
        });

        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[0].name, "Chapter 1");
        assert_eq!(chapters[0].path, "novel/shadow-slave/chapter/1/");
        assert_eq!(chapters[0].chapter_number, Some(1.0));
        assert_eq!(chapters[1].name, "Chapter 2 - Slave Caravan");
        assert_eq!(chapters[1].path, "novel/shadow-slave/chapter/2/");
        assert_eq!(chapters[2].name, "Chapter 3 - The Strings of Fate");
        assert_eq!(chapters[2].path, "novel/shadow-slave/chapter/3/");
        assert_eq!(chapters[2].chapter_number, Some(3.0));
    }

    #[test]
    fn parses_chapter_list_html() {
        let chapters = parse_chapter_cards(CHAPTER_LIST_FIXTURE, "shadow-slave");
        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[0].name, "Chapter 1 - 1: Nightmare Begins");
        assert_eq!(chapters[0].path, "novel/shadow-slave/chapter/1/");
        assert_eq!(chapters[0].chapter_number, Some(1.0));
        assert_eq!(
            chapters[0].release_time.as_deref(),
            Some("3 weeks, 2 days ago")
        );
        assert_eq!(chapters[1].path, "novel/shadow-slave/chapter/2/");
        assert_eq!(chapters[2].path, "novel/shadow-slave/chapter/3/");
        assert_eq!(chapters[2].chapter_number, Some(3.0));
        assert_eq!(chapters[2].release_time, None);
        assert_eq!(parse_total_pages(CHAPTER_LIST_FIXTURE), Some(58));
        assert!(parse_chapter_cards("<div class='chapters-grid'></div>", "x").is_empty());
    }

    #[test]
    fn extracts_chapter_text() {
        assert_eq!(
            chapter_text(CHAPTER_TEXT_FIXTURE).as_deref(),
            Some(
                "First paragraph with bold text.\n\nSecond paragraph.\n\n\
                 Third line with whitespace.\n\nBefore\n\nAfter"
            )
        );
        assert_eq!(
            chapter_text("<main><p>No chapter text container.</p></main>"),
            None
        );
    }

    #[test]
    fn reports_shutdown_page() {
        assert_eq!(
            unavailable(SHUTDOWN_FIXTURE).as_deref(),
            Some("the site has shut down and moved to chikari.moe")
        );
        assert!(parse_novel_list(SHUTDOWN_FIXTURE).is_empty());
        let error = parse_novel_metadata(SHUTDOWN_FIXTURE).unwrap_err();
        assert!(error.contains("unavailable"), "{error}");
        assert!(error.contains("shut down"), "{error}");
        assert_eq!(
            unavailable("<title>Just a moment...</title>").as_deref(),
            Some("Cloudflare blocked the request")
        );
        assert_eq!(unavailable("<p>Ordinary page.</p>"), None);
        assert!(looks_like_search_page(
            r#"<p class="results-count">0 novels found</p>"#
        ));
        assert!(!looks_like_search_page("<p>Ordinary page.</p>"));
    }

    #[test]
    #[ignore = "requires network access to Light Novel World"]
    fn live_site_responds() {
        let source = LightNovelWorld;
        match source.novel("novel/shadow-slave/") {
            Ok(novel) => {
                assert!(!novel.name.is_empty());
                assert!(!novel.chapters.is_empty());
                assert!(
                    novel
                        .chapters
                        .iter()
                        .all(|chapter| chapter.path.starts_with("novel/shadow-slave/chapter/"))
                );
                eprintln!(
                    "live check parsed {} chapters for {}",
                    novel.chapters.len(),
                    novel.name
                );
            }
            Err(error) => {
                assert!(
                    error.contains("unavailable"),
                    "unexpected live error: {error}"
                );
                eprintln!("live check reported: {error}");
            }
        }
    }
}
