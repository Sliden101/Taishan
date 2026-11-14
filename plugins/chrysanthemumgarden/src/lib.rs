//! Chrysanthemum Garden source plugin for Taishan.
//!
//! Chrysanthemum Garden is a WordPress site. The novel archive lives at `books/` (page 1) and
//! `books/page/<n>/`, novels live under `novel-tl/<slug>/`, and chapters live one level below the
//! novel at `novel-tl/<slug>/<chapter-slug>/`. Search is served by the site's own
//! `wp-json/cg/novels` endpoint, which returns every novel in one response, so the plugin filters
//! that list locally and has no second search page.
//!
//! The chapter list markup changed over the site's lifetime: older pages wrap each chapter in
//! `div.chapter-item > a`, newer pages emit `a.chapter-item` with the number, title, and date in
//! child spans. Both shapes are read.
//!
//! Cloudflare fronts the site. The plugin sends browser-like headers and reports challenge or
//! missing-content pages as errors instead of returning an empty chapter.

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use scraper::{ElementRef, Html, Selector};
use serde::Deserialize;
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel};

const SITE: &str = "https://chrysanthemumgarden.com";

const CLOSED: &str = "Chrysanthemum Garden has shut down: the site now serves only a closure \
notice after a RIDI cease-and-desist notice, so no novels or chapters are available.";

const HEADERS: &[(&str, &str)] = &[
    (
        "Accept",
        "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
    ),
    ("Accept-Language", "en-US,en;q=0.9"),
    ("Sec-Fetch-Dest", "document"),
    ("Sec-Fetch-Mode", "navigate"),
    ("Sec-Fetch-Site", "same-origin"),
    ("Upgrade-Insecure-Requests", "1"),
];

const SKIP_TAGS: &[&str] = &[
    "script", "style", "noscript", "iframe", "svg", "canvas", "form", "input", "button", "select",
    "textarea", "object", "embed", "video", "audio", "template", "nav",
];

const SKIP_CLASSES: &[&str] = &[
    "chapter-nav",
    "nav-links",
    "navigation",
    "post-navigation",
    "post-nav",
    "sharedaddy",
    "share-buttons",
    "jp-relatedposts",
    "related-posts",
    "comments",
    "comment-respond",
    "adsbygoogle",
    "advertisement",
    "screen-reader-text",
];

const BREAK_TAGS: &[&str] = &["br", "hr"];

const BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "dd",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "li",
    "main",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
];

const NAV_LABELS: &[&str] = &[
    "previous chapter",
    "next chapter",
    "table of contents",
    "chapter list",
    "chapter index",
    "read more",
    "back to top",
    "report chapter",
    "report",
    "advertisement",
    "sponsored",
    "home",
    "novel",
];

pub struct ChrysanthemumGarden;

#[derive(Deserialize)]
struct ApiNovel {
    name: String,
    link: String,
}

impl ChrysanthemumGarden {
    fn fetch(url: &str) -> Result<String, String> {
        let mut headers = HEADERS.to_vec();
        headers.push(("Referer", SITE));
        let body = match taishan_plugin_api::http::get_with_headers(url, &headers) {
            Ok(body) => body,
            Err(error) => {
                // The site answers 404 on every content path after shutting down, which hides the
                // reason behind a bare status code. Probe the landing page for the closure notice.
                return Err(Self::closure_notice()
                    .unwrap_or_else(|| format!("Chrysanthemum Garden request failed: {error}")));
            }
        };
        ensure_open(&body)?;
        Ok(body)
    }

    fn closure_notice() -> Option<String> {
        taishan_plugin_api::http::get(&format!("{SITE}/"))
            .ok()
            .and_then(|body| closure_reason(&body))
    }

    fn parse_novels(html: &str) -> Vec<NovelItem> {
        let document = Html::parse_document(html);
        let articles = selector("article");
        let genre_links = selector("div.series-genres > a");
        let titles = selector("h2.novel-title > a");
        let covers = selector("div.novel-cover > img");

        let mut novels = Vec::new();
        for article in document.select(&articles) {
            let manhua = article
                .select(&genre_links)
                .any(|genre| text_of(genre).to_ascii_lowercase().contains("manhua"));
            if manhua {
                continue;
            }
            let Some(link) = article.select(&titles).next() else {
                continue;
            };
            let Some(path) = link.value().attr("href").and_then(normalize_path) else {
                continue;
            };
            let name = text_of(link);
            if name.is_empty() {
                continue;
            }
            let cover = article.select(&covers).next().and_then(cover_src);
            novels.push(NovelItem { name, path, cover });
        }
        novels
    }

    fn parse_novel(path: &str, html: &str) -> SourceNovel {
        let document = Html::parse_document(html);
        let name = novel_name(&document);
        let cover = document
            .select(&selector("div.novel-cover > img"))
            .next()
            .and_then(cover_src)
            .or_else(|| meta_cover(&document));
        let summary = summary(&document);
        let author = author(&document);
        let genres = genres(&document);
        let chapters = parse_chapters(&document);

        SourceNovel {
            name,
            path: path.to_string(),
            cover,
            author,
            artist: None,
            status: None,
            genres,
            summary,
            total_pages: 0,
            chapters,
        }
    }

    fn parse_chapter(html: &str, path: &str) -> Result<String, String> {
        if let Some(reason) = closure_reason(html) {
            return Err(reason.to_string());
        }
        let document = Html::parse_document(html);
        for query in ["#novel-content", "div.entry-content", "article"] {
            let Some(content) = document.select(&selector(query)).next() else {
                continue;
            };
            let text = clean_chapter_text(&html_to_text(&content.inner_html()));
            if !text.is_empty() {
                return Ok(text);
            }
        }
        Err(format!(
            "Chrysanthemum Garden returned no chapter text for {path}; the site may be closed or \
             serving a Cloudflare challenge."
        ))
    }

    fn parse_search(json: &str) -> Result<Vec<NovelItem>, String> {
        let novels: Vec<ApiNovel> = serde_json::from_str(json).map_err(|error| {
            format!("Chrysanthemum Garden returned invalid search data: {error}")
        })?;
        Ok(novels
            .into_iter()
            .filter_map(|novel| {
                let path = normalize_path(&novel.link)?;
                let name = normalize_space(&novel.name);
                (!name.is_empty()).then_some(NovelItem {
                    name,
                    path,
                    cover: None,
                })
            })
            .collect())
    }

    fn search_items(json: &str, query: &str) -> Result<Vec<NovelItem>, String> {
        let needle = query.trim().to_lowercase();
        Ok(Self::parse_search(json)?
            .into_iter()
            .filter(|novel| novel.name.to_lowercase().contains(&needle))
            .collect())
    }
}

impl Source for ChrysanthemumGarden {
    fn popular(&self, page: u32, _latest: bool) -> Result<Vec<NovelItem>, String> {
        let html = Self::fetch(&books_url(page))?;
        Ok(Self::parse_novels(&html))
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        if page > 1 {
            return Ok(Vec::new());
        }
        let url = format!("{SITE}/wp-json/cg/novels");
        let json = Self::fetch(&url)?;
        Self::search_items(&json, query)
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let url = novel_url(path)?;
        let normalized = normalize_path(path).unwrap_or_else(|| path.trim().to_string());
        let html = Self::fetch(&url)?;
        Ok(Self::parse_novel(&normalized, &html))
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let url = chapter_url(path)?;
        let html = Self::fetch(&url)?;
        Self::parse_chapter(&html, path)
    }
}

fn selector(query: &str) -> Selector {
    Selector::parse(query).expect("valid selector")
}

fn books_url(page: u32) -> String {
    let page = page.max(1);
    if page == 1 {
        format!("{SITE}/books/")
    } else {
        format!("{SITE}/books/page/{page}/")
    }
}

fn novel_url(path: &str) -> Result<String, String> {
    let path = normalize_path(path)
        .ok_or_else(|| format!("Invalid Chrysanthemum Garden novel path: {path}"))?;
    Ok(format!("{SITE}/{path}/"))
}

fn chapter_url(path: &str) -> Result<String, String> {
    let path = normalize_path(path)
        .ok_or_else(|| format!("Invalid Chrysanthemum Garden chapter path: {path}"))?;
    Ok(format!("{SITE}/{path}/"))
}

/// Trims a stored path or absolute URL down to `novel-tl/<slug>[/<chapter>]`.
fn normalize_path(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let mut path = raw;
    if let Some(scheme) = raw.find("://") {
        let rest = &raw[scheme + 3..];
        path = rest.split_once('/').map_or("", |(_, tail)| tail);
    } else if let Some(rest) = raw.strip_prefix("//") {
        path = rest.split_once('/').map_or("", |(_, tail)| tail);
    }
    let path = path
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_matches('/');
    (!path.is_empty()).then(|| path.to_string())
}

fn absolute_url(src: &str) -> Option<String> {
    let src = src.trim();
    if src.is_empty() || src.starts_with("data:") {
        return None;
    }
    if src.starts_with("http://") || src.starts_with("https://") {
        return Some(src.to_string());
    }
    if let Some(rest) = src.strip_prefix("//") {
        return Some(format!("https://{rest}"));
    }
    Some(format!("{SITE}/{}", src.trim_start_matches('/')))
}

fn cover_src(image: ElementRef<'_>) -> Option<String> {
    let value = image.value();
    for candidate in [
        value.attr("data-breeze"),
        value.attr("data-src"),
        value.attr("src"),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(url) = absolute_url(candidate) {
            return Some(url);
        }
    }
    None
}

fn meta_cover(document: &Html) -> Option<String> {
    document
        .select(&selector("meta[property=\"og:image\"]"))
        .next()
        .and_then(|meta| meta.value().attr("content"))
        .and_then(absolute_url)
}

fn novel_name(document: &Html) -> String {
    let raw_titles = selector("span.novel-raw-title");
    let name = document
        .select(&selector("h1.novel-title"))
        .next()
        .map(|title| {
            let raw = title
                .select(&raw_titles)
                .map(text_of)
                .collect::<Vec<_>>()
                .join(" ");
            let full = text_of(title);
            if raw.is_empty() {
                full
            } else {
                normalize_space(&full.replace(&raw, " "))
            }
        })
        .filter(|name| !name.is_empty());
    if let Some(name) = name {
        return name;
    }

    document
        .select(&selector("title"))
        .next()
        .map(text_of)
        .and_then(|title| {
            let title = title
                .strip_suffix(" - Chrysanthemum Garden")
                .unwrap_or(&title)
                .trim();
            (!title.is_empty()).then(|| title.to_string())
        })
        .unwrap_or_else(|| "Untitled".to_string())
}

fn summary(document: &Html) -> Option<String> {
    let paragraphs: Vec<String> = document
        .select(&selector("div.entry-content > p"))
        .map(text_of)
        .filter(|paragraph| !paragraph.is_empty())
        .collect();
    (!paragraphs.is_empty()).then(|| paragraphs.join("\n\n"))
}

/// Reads `Author: ...<br>` from the novel info block by scanning its text nodes.
fn author(document: &Html) -> Option<String> {
    for info in document.select(&selector("div.novel-info")) {
        for node in info.descendants() {
            let scraper::Node::Text(text) = node.value() else {
                continue;
            };
            if let Some(author) = author_value(text) {
                return Some(author);
            }
        }
    }
    None
}

fn author_value(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let offset = lower.find("author")?;
    let rest = &text[offset + "author".len()..];
    let rest = rest.strip_prefix("(s)").unwrap_or(rest);
    let rest = rest.trim_start().strip_prefix(':')?;
    let author = normalize_space(rest);
    let lower = author.to_ascii_lowercase();
    if author.is_empty() || lower.contains("total chapters") || lower.contains("translator") {
        return None;
    }
    Some(author)
}

fn genres(document: &Html) -> Option<String> {
    let mut names: Vec<String> = Vec::new();
    for genre in document.select(&selector("div.series-genres > a")) {
        let name = text_of(genre);
        if let Some(name) = genre_name(&name) {
            names.push(name);
        }
    }
    for tag in document.select(&selector("a.series-tag")) {
        let name = text_of(tag);
        if let Some(name) = genre_name(&name) {
            names.push(name);
        }
    }

    let mut seen = HashSet::new();
    names.retain(|name| seen.insert(name.to_ascii_lowercase()));
    (!names.is_empty()).then(|| names.join(", "))
}

fn genre_name(raw: &str) -> Option<String> {
    // Tags read "Fantasy (409)"; the count is not part of the name.
    let name = raw.split('(').next().unwrap_or(raw).trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn parse_chapters(document: &Html) -> Vec<ChapterItem> {
    let legacy = selector("div.chapter-item > a");
    let modern = selector("a.chapter-item");
    let numbers = selector("span.chapter-item-number");
    let dates = selector("span.date");

    let mut chapters = Vec::new();
    let mut seen = HashSet::new();
    for link in document.select(&legacy).chain(document.select(&modern)) {
        let Some(path) = link.value().attr("href").and_then(normalize_path) else {
            continue;
        };
        if !seen.insert(path.clone()) {
            continue;
        }
        let name = chapter_name(link);
        if name.is_empty() {
            continue;
        }
        let number = link
            .select(&numbers)
            .next()
            .and_then(|number| leading_number(&text_of(number)))
            .or_else(|| chapter_number(&name));
        let release_time = link
            .select(&dates)
            .next()
            .map(text_of)
            .and_then(|date| relative_release_time(&date));
        chapters.push(ChapterItem {
            name,
            path,
            chapter_number: number,
            release_time,
            page: None,
            scanlator: None,
        });
    }
    chapters
}

fn chapter_name(link: ElementRef<'_>) -> String {
    let number = link
        .select(&selector("span.chapter-item-number"))
        .next()
        .map(text_of)
        .filter(|number| !number.is_empty());
    let name = link
        .select(&selector("span.chapter-item-name"))
        .next()
        .map(text_of)
        .filter(|name| !name.is_empty());
    match (number, name) {
        (Some(number), Some(name)) => normalize_space(&format!("{number} {name}")),
        (None, Some(name)) => name,
        _ => text_of(link),
    }
}

fn leading_number(text: &str) -> Option<f32> {
    let digits: String = text
        .trim()
        .chars()
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    let digits = digits.trim_end_matches('.');
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

fn chapter_number(name: &str) -> Option<f32> {
    let trimmed = name.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = if lower.starts_with("chapter") {
        &trimmed["chapter".len()..]
    } else if lower.starts_with("ch") {
        &trimmed["ch".len()..]
    } else {
        trimmed
    };
    leading_number(rest)
}

fn relative_release_time(raw: &str) -> Option<String> {
    let text = normalize_space(raw).to_ascii_lowercase();
    if text.is_empty() {
        return None;
    }
    if text == "just now" {
        return Some(iso_from_unix(now_unix()?));
    }
    let rest = text.strip_suffix("ago")?.trim();
    let mut parts = rest.split_whitespace();
    let amount: i64 = parts.next()?.parse().ok()?;
    let unit = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let seconds = if unit.starts_with("second") {
        1
    } else if unit.starts_with("minute") {
        60
    } else if unit.starts_with("hour") {
        3_600
    } else if unit.starts_with("day") {
        86_400
    } else if unit.starts_with("week") {
        604_800
    } else if unit.starts_with("month") {
        2_592_000
    } else if unit.starts_with("year") {
        31_536_000
    } else {
        return None;
    };
    Some(iso_from_unix(now_unix()? - amount * seconds))
}

fn now_unix() -> Option<i64> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    i64::try_from(seconds).ok()
}

fn iso_from_unix(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let remainder = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        remainder / 3_600,
        (remainder % 3_600) / 60,
        remainder % 60
    )
}

/// Howard Hinnant's civil-from-days algorithm for a proleptic Gregorian calendar.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

fn closure_reason(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let closed = lower.contains("chrysanthemum garden: closure")
        || lower.contains("cease &amp; desist notice")
        || lower.contains("cease & desist notice")
        || lower.contains("cease and desist notice");
    closed.then(|| CLOSED.to_string())
}

fn ensure_open(html: &str) -> Result<(), String> {
    match closure_reason(html) {
        Some(reason) => Err(reason),
        None => Ok(()),
    }
}

fn normalize_space(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text_of(element: ElementRef<'_>) -> String {
    normalize_space(&element.text().collect::<Vec<_>>().join(" "))
}

fn is_hidden(element: ElementRef<'_>) -> bool {
    let value = element.value();
    if value.classes().any(|class| SKIP_CLASSES.contains(&class)) {
        return true;
    }
    if value.attr("hidden").is_some() {
        return true;
    }
    value.attr("style").is_some_and(|style| {
        let style = style.to_ascii_lowercase().replace(' ', "");
        style.contains("display:none")
    })
}

fn html_to_text(html: &str) -> String {
    let fragment = Html::parse_fragment(html);
    let mut walker = TextWalker::default();
    walker.walk(fragment.root_element(), true);
    walker.finish()
}

#[derive(Default)]
struct TextWalker {
    paragraphs: Vec<String>,
    buffer: String,
}

impl TextWalker {
    fn walk(&mut self, element: ElementRef<'_>, root: bool) {
        let node = element.value();
        let tag = node.name();
        if SKIP_TAGS.contains(&tag) {
            return;
        }
        if !root && is_hidden(element) {
            return;
        }
        if BREAK_TAGS.contains(&tag) {
            self.flush();
            return;
        }
        let block = BLOCK_TAGS.contains(&tag);
        if block {
            self.flush();
        }
        for child in element.children() {
            match child.value() {
                scraper::Node::Text(text) => self.buffer.push_str(text),
                scraper::Node::Element(_) => {
                    if let Some(child) = ElementRef::wrap(child) {
                        self.walk(child, false);
                    }
                }
                _ => {}
            }
        }
        if block {
            self.flush();
        }
    }

    fn flush(&mut self) {
        let paragraph = normalize_space(&self.buffer);
        self.buffer.clear();
        if !paragraph.is_empty() {
            self.paragraphs.push(paragraph);
        }
    }

    fn finish(mut self) -> String {
        self.flush();
        self.paragraphs.join("\n\n")
    }
}

fn clean_chapter_text(text: &str) -> String {
    let mut paragraphs: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !is_nav_line(line))
        .collect();
    while paragraphs.last().is_some_and(|line| is_nav_line(line)) {
        paragraphs.pop();
    }
    paragraphs.join("\n\n")
}

fn is_nav_line(line: &str) -> bool {
    let line = line.trim();
    if line.is_empty() {
        return true;
    }
    if line
        .chars()
        .all(|character| character.is_whitespace() || "|·•-–—~»«<>←→/".contains(character))
    {
        return true;
    }
    let lower = line.to_ascii_lowercase();
    if NAV_LABELS.contains(&lower.as_str()) {
        return true;
    }
    // Navigation rows are short. Prose can mention a "next chapter", so length gates the rest.
    let short = line.chars().count() <= 80;
    if short
        && (lower.starts_with("previous chapter")
            || lower.starts_with("next chapter")
            || lower.starts_with("table of contents"))
    {
        return true;
    }
    short && lower.contains("chrysanthemumgarden.com") && lower.contains("read")
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(ChrysanthemumGarden);

#[cfg(test)]
mod tests {
    use super::*;

    const BOOKS: &str = r#"
        <html><body>
          <article id="post-131789" class="lb_novel">
            <div class="novel-container">
              <div class="novel-cover">
                <img class="materialboxed br-lazy"
                     src="data:image/svg+xml;base64,PHN2Zz48L3N2Zz4="
                     data-breeze="https://chrysanthemumgarden.com/wp-content/uploads/2026/08/profiler.jpg" />
              </div>
              <div class="novel-info">
                <h2 class="novel-title"><a href="https://chrysanthemumgarden.com/novel-tl/profiler/">[Criminal Investigation] Atypical Profiler</a></h2>
                <div class='series-genres'><a class='series-genre' href='/genre/cultivation/'>Cultivation</a></div>
              </div>
            </div>
          </article>
          <article id="post-14834" class="lb_novel">
            <div class="novel-container">
              <div class="novel-cover"><img src="https://media.chrysanthemumgarden.com/2020/06/heal.jpg" /></div>
              <div class="novel-info">
                <h2 class="novel-title"><a href="https://chrysanthemumgarden.com/novel-tl/heal/">100 Ways to Heal a Psychopath</a></h2>
                <div class='series-genres'><a class='series-genre' href='/genre/comedy/'>Comedy</a></div>
              </div>
            </div>
          </article>
          <article id="post-7" class="lb_novel">
            <div class="novel-container">
              <div class="novel-info">
                <h2 class="novel-title"><a href="https://chrysanthemumgarden.com/novel-tl/manhua-story/">Manhua Story</a></h2>
                <div class='series-genres'><a class='series-genre' href='/genre/manhua/'>Manhua</a></div>
              </div>
            </div>
          </article>
          <article id="post-9" class="lb_novel">
            <div class="novel-container">
              <div class="novel-cover">
                <img class="materialboxed br-lazy"
                     src="data:image/svg+xml;base64,PHN2Zz48L3N2Zz4="
                     data-breeze="" src="" />
              </div>
              <div class="novel-info">
                <h2 class="novel-title"><a href="/novel-tl/bare/">Bare Cover Story</a></h2>
              </div>
            </div>
          </article>
        </body></html>
    "#;

    const NOVEL: &str = r#"
        <html><head>
          <title>Test Novel - Chrysanthemum Garden</title>
          <meta property="og:image" content="https://chrysanthemumgarden.com/wp-content/uploads/og.jpg" />
        </head><body>
          <div class="novel-container">
            <div class="novel-cover">
              <img src="data:image/svg+xml;base64,PHN2Zz48L3N2Zz4="
                   data-breeze="https://chrysanthemumgarden.com/wp-content/uploads/cover.jpg" />
            </div>
            <div class='novel-info'>
              <div class='series-genres'><a class='series-genre'>Fantasy</a>, <a class='series-genre'>Romance</a></div>
              <h1 class='novel-title'>Test Novel <span class='novel-raw-title'>[测试小说]</span></h1>
              <a href='https://www.jjwxc.net/onebook.php?novelid=1'>RAW Source</a><br />
              Author: Test Author<br />Total Chapters: 2<br />
              <div class='separator'>&nbsp;</div>
            </div>
          </div>
          <div class="entry-content" itemprop="text">
            <p>First paragraph.</p>
            <p>Second &amp; third.</p>
            <p>&nbsp;</p>
          </div>
          <h2>Tags</h2>
          <a class='series-tag' href='/tag/fantasy/'>Fantasy (12)</a>
          <a class='series-tag' href='/tag/action/'>Action (3)</a>
          <div class='translated-chapters'>
            <h4 class='arc-title'>Volume One</h4>
            <div class='chapter-item' chapter-id='1'>
              <a href='https://chrysanthemumgarden.com/novel-tl/test-novel/test-novel-1/' class='unread'>
                Ch1 - Beginning
              </a>
            </div>
            <div class='chapter-item' chapter-id='2'>
              <a href='https://chrysanthemumgarden.com/novel-tl/test-novel/test-novel-2/' class='unread'>
                Ch2 - Middle
              </a>
            </div>
          </div>
        </body></html>
    "#;

    const MODERN_NOVEL: &str = r#"
        <html><head><title>[Criminal Investigation] Atypical Profiler - Chrysanthemum Garden</title></head><body>
          <h1 class="entry-title">[Criminal Investigation] Atypical Profiler</h1>
          <div class='novel-info'><h1 class='novel-title'>[Criminal Investigation] Atypical Profiler</h1>Author: 弈珩<br /></div>
          <div class='translated-chapters'>
            <ul class='list'>
              <h4 class='arc-title'>Volume One: The Unending Summer Rain</h4>
              <li class='chapter-item-wrapper'>
                <a class='chapter-item' chapter-id='131962' href='https://chrysanthemumgarden.com/novel-tl/profiler/profiler-1/'>
                  <span class='chapter-item-number unread'>1.</span>
                  <span class='chapter-item-info'>
                    <span class='chapter-item-name unread'>Departure</span>
                    <ul class='chapter-item-details'><li><span class="date">3 weeks ago</span></li> &bull; <li>1,635 words</li></ul>
                  </span>
                </a>
              </li>
              <li class='chapter-item-wrapper'>
                <a class='chapter-item' chapter-id='131963' href='https://chrysanthemumgarden.com/novel-tl/profiler/profiler-2/'>
                  <span class='chapter-item-number unread'>2.</span>
                  <span class='chapter-item-info'>
                    <span class='chapter-item-name unread'>Storm</span>
                  </span>
                </a>
              </li>
            </ul>
          </div>
        </body></html>
    "#;

    const CHAPTER: &str = r#"
        <html><body>
          <div id="novel-content" class="entry-content">
            <p>First line &amp; more.</p>
            <p>Second &ldquo;quoted&rdquo; line.</p>
            <div class="chapter-nav"><a href="/prev">Previous Chapter</a> | <a href="/next">Next Chapter</a></div>
            <script>track()</script>
            <style>.x{color:red}</style>
            <p>Third line.<br />After break.</p>
            <div style="display: none">Hidden ad text</div>
            <p>Please read this at chrysanthemumgarden.com</p>
          </div>
        </body></html>
    "#;

    const SEARCH_JSON: &str = r#"[
      {"name":"[Criminal Investigation] Atypical Profiler","link":"https://chrysanthemumgarden.com/novel-tl/profiler/"},
      {"name":"100 Ways to Heal a Psychopath","link":"https://chrysanthemumgarden.com/novel-tl/heal/"}
    ]"#;

    const CLOSURE: &str = r#"
        <html><head><title>Chrysanthemum Garden: Closure</title></head><body>
          <p>RIDI's content is being deleted and [chrysanthemumgarden.com] is shutting down due to a
          Cease &amp; Desist Notice from RIDI Corporation.</p>
        </body></html>
    "#;

    #[test]
    fn parses_listing_cards_and_skips_manhua() {
        let novels = ChrysanthemumGarden::parse_novels(BOOKS);
        assert_eq!(novels.len(), 3);
        assert_eq!(novels[0].name, "[Criminal Investigation] Atypical Profiler");
        assert_eq!(novels[0].path, "novel-tl/profiler");
        assert_eq!(
            novels[0].cover.as_deref(),
            Some("https://chrysanthemumgarden.com/wp-content/uploads/2026/08/profiler.jpg")
        );
        assert_eq!(novels[1].name, "100 Ways to Heal a Psychopath");
        assert_eq!(
            novels[1].cover.as_deref(),
            Some("https://media.chrysanthemumgarden.com/2020/06/heal.jpg")
        );
        assert_eq!(novels[2].name, "Bare Cover Story");
        assert_eq!(novels[2].path, "novel-tl/bare");
        assert_eq!(novels[2].cover, None);
    }

    #[test]
    fn parses_novel_metadata() {
        let novel = ChrysanthemumGarden::parse_novel("novel-tl/test-novel", NOVEL);
        assert_eq!(novel.name, "Test Novel");
        assert_eq!(novel.path, "novel-tl/test-novel");
        assert_eq!(
            novel.cover.as_deref(),
            Some("https://chrysanthemumgarden.com/wp-content/uploads/cover.jpg")
        );
        assert_eq!(novel.author.as_deref(), Some("Test Author"));
        assert_eq!(novel.genres.as_deref(), Some("Fantasy, Romance, Action"));
        assert_eq!(
            novel.summary.as_deref(),
            Some("First paragraph.\n\nSecond & third.")
        );
        assert_eq!(novel.status, None);
        assert_eq!(novel.total_pages, 0);
        assert_eq!(novel.chapters.len(), 2);
        assert_eq!(novel.chapters[0].name, "Ch1 - Beginning");
        assert_eq!(novel.chapters[0].path, "novel-tl/test-novel/test-novel-1");
        assert_eq!(novel.chapters[0].chapter_number, Some(1.0));
        assert_eq!(novel.chapters[1].chapter_number, Some(2.0));
    }

    #[test]
    fn parses_modern_chapter_list() {
        let novel = ChrysanthemumGarden::parse_novel("novel-tl/profiler", MODERN_NOVEL);
        assert_eq!(novel.name, "[Criminal Investigation] Atypical Profiler");
        assert_eq!(novel.chapters.len(), 2);
        assert_eq!(novel.chapters[0].name, "1. Departure");
        assert_eq!(novel.chapters[0].path, "novel-tl/profiler/profiler-1");
        assert_eq!(novel.chapters[0].chapter_number, Some(1.0));
        let release = novel.chapters[0]
            .release_time
            .as_deref()
            .expect("release time");
        assert!(release.ends_with('Z') && release.len() == 20, "{release}");
        assert_eq!(novel.chapters[1].name, "2. Storm");
        assert_eq!(novel.chapters[1].release_time, None);
    }

    #[test]
    fn extracts_chapter_text() {
        let text = ChrysanthemumGarden::parse_chapter(CHAPTER, "novel-tl/test-novel/test-novel-1")
            .expect("chapter");
        assert_eq!(
            text,
            "First line & more.\n\nSecond “quoted” line.\n\nThird line.\n\nAfter break."
        );
    }

    #[test]
    fn reports_closed_site_instead_of_empty_chapter() {
        let error = ChrysanthemumGarden::parse_chapter(CLOSURE, "novel-tl/profiler/profiler-1")
            .expect_err("closure");
        assert!(error.contains("shut down"), "{error}");
        assert!(ensure_open(CLOSURE).is_err());
        assert!(ensure_open(NOVEL).is_ok());
    }

    #[test]
    fn searches_parsed_api_novels() {
        let matches = ChrysanthemumGarden::search_items(SEARCH_JSON, "PROFILER").expect("search");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].path, "novel-tl/profiler");
        assert_eq!(matches[0].cover, None);

        let all = ChrysanthemumGarden::search_items(SEARCH_JSON, "  ").expect("search");
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].path, "novel-tl/heal");
    }

    #[test]
    fn builds_page_urls() {
        assert_eq!(books_url(1), "https://chrysanthemumgarden.com/books/");
        assert_eq!(
            books_url(42),
            "https://chrysanthemumgarden.com/books/page/42/"
        );
        assert_eq!(
            novel_url("novel-tl/profiler").unwrap(),
            "https://chrysanthemumgarden.com/novel-tl/profiler/"
        );
        assert_eq!(
            chapter_url("https://chrysanthemumgarden.com/novel-tl/profiler/profiler-1/").unwrap(),
            "https://chrysanthemumgarden.com/novel-tl/profiler/profiler-1/"
        );
        assert!(novel_url("   ").is_err());
    }

    #[test]
    fn normalizes_paths() {
        assert_eq!(
            normalize_path("https://chrysanthemumgarden.com/novel-tl/profiler/").as_deref(),
            Some("novel-tl/profiler")
        );
        assert_eq!(
            normalize_path("/novel-tl/profiler/profiler-1/#comment").as_deref(),
            Some("novel-tl/profiler/profiler-1")
        );
        assert_eq!(
            normalize_path("//chrysanthemumgarden.com/novel-tl/profiler").as_deref(),
            Some("novel-tl/profiler")
        );
        assert_eq!(normalize_path("/"), None);
        assert_eq!(normalize_path(""), None);
    }

    #[test]
    fn parses_chapter_numbers() {
        assert_eq!(chapter_number("Ch1 - Beginning"), Some(1.0));
        assert_eq!(chapter_number("Chapter 12: Storm"), Some(12.0));
        assert_eq!(chapter_number("2.5 Interlude"), Some(2.5));
        assert_eq!(chapter_number("Prologue"), None);
        assert_eq!(chapter_number("Afterword"), None);
    }

    #[test]
    fn converts_relative_and_unix_dates() {
        assert_eq!(iso_from_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_from_unix(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(iso_from_unix(-86_400), "1969-12-31T00:00:00Z");
        assert_eq!(relative_release_time("unknown"), None);
        assert_eq!(relative_release_time(""), None);
        let day_ago = relative_release_time("1 day ago").expect("relative date");
        assert!(day_ago.ends_with('Z'));
    }

    #[test]
    #[ignore = "requires network access to Chrysanthemum Garden"]
    fn live_popular_search_novel_and_chapter() {
        let popular = ChrysanthemumGarden.popular(1, false).expect("popular");
        assert!(!popular.is_empty());

        let novel = ChrysanthemumGarden.novel(&popular[0].path).expect("novel");
        assert!(!novel.name.is_empty());
        assert!(!novel.chapters.is_empty());

        let chapter = ChrysanthemumGarden
            .chapter(&novel.chapters[0].path)
            .expect("chapter");
        assert!(chapter.len() > 1_000);

        let found = ChrysanthemumGarden.search(&novel.name, 1).expect("search");
        assert!(!found.is_empty());
    }
}
