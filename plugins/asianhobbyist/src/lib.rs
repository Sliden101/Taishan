//! Asian Hobbyist source plugin for Taishan.
//!
//! The site runs a custom WordPress theme. Series pages and chapter pages are plain HTML, while
//! the theme's search box posts to `wp-admin/admin-ajax.php`. Taishan's HTTP helper only issues
//! GETs, so search goes through the WordPress REST series endpoint instead, which returns the same
//! series records without the theme's AJAX token.

use scraper::{ElementRef, Html, Selector};
use serde::Deserialize;
use taishan_plugin_api::http;
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel};

const SITE: &str = "https://www.asianhobbyist.com";
/// The theme's own image for series that have no cover.
const PLACEHOLDER_COVER: &str = "/assets/images/404.jpg";
/// Elements that are script, advertising or reader widgets rather than story text.
const JUNK_TAGS: [&str; 5] = ["script", "style", "noscript", "iframe", "form"];
const JUNK_CLASSES: [&str; 2] = ["code-block", "adsbygoogle"];
/// Blocks that hold one paragraph of a chapter or one line of series details.
const BLOCK_SELECTOR: &str = "p, div, h1, h2, h3, h4, h5, h6, li, blockquote, pre, td";
/// Labels the site puts on its own lines inside `.description`.
const DETAIL_LABELS: [&str; 10] = [
    "author:",
    "illustrator:",
    "artist:",
    "status:",
    "type:",
    "genres:",
    "tags:",
    "synopsis:",
    "summary:",
    "description:",
];
const BADGE_IMAGE: &str = "data:";

#[derive(Default)]
struct SeriesDetails {
    author: Option<String>,
    artist: Option<String>,
    status: Option<String>,
    genres: Option<String>,
    summary: Option<String>,
}

#[derive(Deserialize, Default)]
struct Rendered {
    #[serde(default)]
    rendered: String,
}

#[derive(Deserialize)]
struct RestSeries {
    #[serde(default)]
    slug: String,
    #[serde(default)]
    link: String,
    #[serde(default)]
    title: Rendered,
    #[serde(default)]
    content: Rendered,
}

pub struct AsianHobbyist;

impl AsianHobbyist {
    fn get(url: &str) -> Result<String, String> {
        http::get_with_headers(
            url,
            &[
                (
                    "Accept",
                    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
                ),
                ("Referer", "https://www.asianhobbyist.com/"),
            ],
        )
        .map_err(|error| format!("Asian Hobbyist request failed: {error}"))
    }
}

fn selector(query: &str) -> Selector {
    Selector::parse(query).expect("static selector is valid")
}

fn clean_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            pending_space = true;
        } else {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(ch);
        }
    }
    out
}

fn non_empty(text: &str) -> Option<String> {
    let text = clean_text(text);
    (!text.is_empty()).then_some(text)
}

/// Turns an href into the site-relative path (`/series/slug/`). Links to other hosts, anchors and
/// the home page have no path.
fn site_path(href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty() || href.starts_with('#') {
        return None;
    }
    let (host, path) = if let Some(rest) = href
        .strip_prefix("https://")
        .or_else(|| href.strip_prefix("http://"))
    {
        split_host(rest)
    } else if let Some(rest) = href.strip_prefix("//") {
        split_host(rest)
    } else if href.starts_with('/') {
        ("", href)
    } else {
        return None;
    };
    if !host.is_empty() && !is_site_host(host) {
        return None;
    }
    let path = path.split(['?', '#']).next().unwrap_or(path);
    if path.is_empty() || path == "/" {
        return None;
    }
    Some(path.to_string())
}

fn split_host(rest: &str) -> (&str, &str) {
    match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    }
}

fn is_site_host(host: &str) -> bool {
    let host = host.split(':').next().unwrap_or(host);
    let host = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("WWW."))
        .unwrap_or(host);
    host.eq_ignore_ascii_case("asianhobbyist.com")
}

/// Series without a cover show the theme's placeholder, old covers point at the bare domain, and
/// the site lazyloads images behind `data:` badges.
fn cover_url(src: Option<&str>) -> Option<String> {
    let src = src?.trim();
    if src.is_empty() || src.starts_with(BADGE_IMAGE) {
        return None;
    }
    let cover = if let Some(rest) = src
        .strip_prefix("https://")
        .or_else(|| src.strip_prefix("http://"))
    {
        let (host, path) = split_host(rest);
        if is_site_host(host) {
            format!("https://www.asianhobbyist.com{path}")
        } else {
            format!("https://{host}{path}")
        }
    } else if let Some(rest) = src.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        format!(
            "https://www.asianhobbyist.com/{}",
            src.trim_start_matches('/')
        )
    };
    let cover = taishan_plugin_api::cover::resolve(SITE, Some(&cover))?;
    if cover.to_ascii_lowercase().ends_with(PLACEHOLDER_COVER) {
        return None;
    }
    Some(cover)
}

fn image_cover(img: &ElementRef) -> Option<String> {
    let src = img
        .attr("data-src")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| img.attr("src"));
    cover_url(src)
}

fn is_junk(element: &ElementRef) -> bool {
    let name = element.value().name();
    if JUNK_TAGS.contains(&name) {
        return true;
    }
    if let Some(class) = element.value().attr("class") {
        if class
            .split_whitespace()
            .any(|token| JUNK_CLASSES.contains(&token))
        {
            return true;
        }
    }
    if let Some(id) = element.value().attr("id") {
        if id.starts_with("vuukle") {
            return true;
        }
    }
    false
}

fn has_junk_ancestor(element: &ElementRef) -> bool {
    element
        .ancestors()
        .filter_map(ElementRef::wrap)
        .any(|ancestor| is_junk(&ancestor))
}

fn insert_label_breaks(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len() + 32);
    let mut index = 0;
    while index < text.len() {
        let previous = text[..index].chars().next_back();
        let after_space = previous.is_none_or(char::is_whitespace);
        if after_space && previous != Some('\n') {
            if let Some(label) = DETAIL_LABELS
                .iter()
                .find(|label| lower[index..].starts_with(**label))
            {
                while out.ends_with([' ', '\t', '\u{a0}']) {
                    out.pop();
                }
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&text[index..index + label.len()]);
                index += label.len();
                continue;
            }
        }
        let ch = text[index..].chars().next().expect("char boundary");
        out.push(ch);
        index += ch.len_utf8();
    }
    out
}

fn label_value<'a>(line: &'a str, lower: &str, label: &str) -> Option<&'a str> {
    lower.starts_with(label).then(|| line[label.len()..].trim())
}

fn series_details(description: &str) -> SeriesDetails {
    let text = insert_label_breaks(description);
    let mut details = SeriesDetails::default();
    let mut summary: Vec<String> = Vec::new();
    let mut pending: Option<&str> = None;
    let mut stop_summary = false;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();

        if let Some(value) = label_value(line, &lower, "author:") {
            details.author = non_empty(value);
            continue;
        }
        if let Some(value) = label_value(line, &lower, "illustrator:") {
            details.artist = non_empty(value);
            continue;
        }
        if let Some(value) = label_value(line, &lower, "artist:") {
            details.artist = details.artist.or_else(|| non_empty(value));
            continue;
        }
        if let Some(value) = label_value(line, &lower, "status:") {
            details.status = non_empty(value);
            continue;
        }
        if label_value(line, &lower, "type:").is_some() {
            continue;
        }
        if let Some(value) = label_value(line, &lower, "genres:") {
            match non_empty(value) {
                Some(value) => details.genres = Some(value),
                None => pending = Some("genres"),
            }
            continue;
        }
        if let Some(value) = label_value(line, &lower, "tags:") {
            match non_empty(value) {
                Some(value) => details.genres = details.genres.or(Some(value)),
                None => pending = Some("tags"),
            }
            stop_summary = true;
            continue;
        }
        if label_value(line, &lower, "synopsis:").is_some()
            || label_value(line, &lower, "summary:").is_some()
            || label_value(line, &lower, "description:").is_some()
        {
            stop_summary = false;
            continue;
        }
        if pending.take().is_some() {
            if details.genres.is_none() {
                details.genres = non_empty(line);
            }
            continue;
        }
        if stop_summary {
            continue;
        }
        summary.push(line.to_string());
    }

    let summary = summary
        .into_iter()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    details.summary = non_empty(&summary);
    details
}

fn first_number(text: &str) -> Option<f32> {
    let bytes = text.as_bytes();
    let start = bytes.iter().position(u8::is_ascii_digit)?;
    let mut end = start;
    while end < bytes.len() {
        let byte = bytes[end];
        if byte.is_ascii_digit() {
            end += 1;
        } else if byte == b'.' && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
            end += 1;
        } else {
            break;
        }
    }
    text[start..end].parse().ok()
}

/// `Ch. 12`, `Ch. 2.1`, `Chapter 7: Title` and `Vol. 9.5 Ch. 3` all carry a chapter number; the
/// volume prefix must not win.
fn chapter_number(name: &str) -> Option<f32> {
    let lower = name.to_ascii_lowercase();
    for marker in ["chapter", "ch.", "ch "] {
        if let Some(index) = lower.find(marker) {
            if let Some(number) = first_number(&name[index + marker.len()..]) {
                return Some(number);
            }
        }
    }
    first_number(name)
}

fn parse_latest(html: &str) -> Vec<NovelItem> {
    let document = Html::parse_document(html);
    let item_selector = selector("ul.series > li.item");
    let title_selector = selector(".title a");
    let link_selector = selector("a[href]");
    let image_selector = selector("img");

    let mut novels = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in document.select(&item_selector) {
        let link = item
            .select(&title_selector)
            .next()
            .or_else(|| item.select(&link_selector).next());
        let Some(link) = link else { continue };
        let Some(path) = link.attr("href").and_then(site_path) else {
            continue;
        };
        if !path.starts_with("/series/") || !seen.insert(path.clone()) {
            continue;
        }
        let name = clean_text(&link.text().collect::<Vec<_>>().join(" "));
        let name = if name.is_empty() {
            non_empty(link.attr("title").unwrap_or_default()).unwrap_or_default()
        } else {
            name
        };
        if name.is_empty() {
            continue;
        }
        let cover = item
            .select(&image_selector)
            .next()
            .and_then(|img| image_cover(&img));
        novels.push(NovelItem { name, path, cover });
    }
    novels
}

fn parse_ranking(html: &str) -> Vec<NovelItem> {
    let document = Html::parse_document(html);
    let item_selector = selector(".table_pop");
    let title_selector = selector(".table_title a");
    let image_selector = selector(".thumb img");

    let mut novels = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in document.select(&item_selector) {
        let Some(link) = item.select(&title_selector).next() else {
            continue;
        };
        let Some(path) = link.attr("href").and_then(site_path) else {
            continue;
        };
        if !path.starts_with("/series/") || !seen.insert(path.clone()) {
            continue;
        }
        let name = clean_text(&link.text().collect::<Vec<_>>().join(" "));
        if name.is_empty() {
            continue;
        }
        let cover = item
            .select(&image_selector)
            .next()
            .and_then(|img| image_cover(&img));
        novels.push(NovelItem { name, path, cover });
    }
    novels
}

fn parse_novel(html: &str, path: &str) -> Result<SourceNovel, String> {
    let document = Html::parse_document(html);
    let name_selector = selector("h1.entry-title");
    let title_selector = selector(".background .title");
    let cover_selector = selector(".background img");
    let description_selector = selector(".description");
    let row_selector = selector(".tableBody .row");
    let link_selector = selector("a[href]");

    let name = document
        .select(&name_selector)
        .next()
        .or_else(|| document.select(&title_selector).next())
        .map(|node| clean_text(&node.text().collect::<Vec<_>>().join(" ")))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Untitled".to_string());

    let cover = document
        .select(&cover_selector)
        .next()
        .and_then(|img| image_cover(&img));

    let description = document
        .select(&description_selector)
        .next()
        .map(|node| node.text().collect::<Vec<_>>().join(""))
        .unwrap_or_default();
    let details = series_details(&description);

    let mut chapters = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for row in document.select(&row_selector) {
        let Some(link) = row.select(&link_selector).next() else {
            continue;
        };
        let Some(chapter_path) = link.attr("href").and_then(site_path) else {
            continue;
        };
        let chapter_name = clean_text(&link.text().collect::<Vec<_>>().join(" "));
        if chapter_name.is_empty() || !seen.insert(chapter_path.clone()) {
            continue;
        }
        chapters.push(ChapterItem {
            name: chapter_name.clone(),
            path: chapter_path,
            chapter_number: chapter_number(&chapter_name),
            release_time: None,
            page: None,
            scanlator: None,
        });
    }
    if chapters.is_empty() {
        return Err("Asian Hobbyist: no chapters were found.".into());
    }

    Ok(SourceNovel {
        name,
        path: path.to_string(),
        cover,
        author: details.author,
        artist: details.artist,
        status: details.status,
        genres: details.genres,
        summary: details.summary,
        total_pages: 0,
        chapters,
    })
}

fn chapter_text(html: &str) -> String {
    let document = Html::parse_document(html);
    let content_selector = selector(".entry-content");
    let Some(content) = document.select(&content_selector).next() else {
        return String::new();
    };
    let block_selector = selector(BLOCK_SELECTOR);

    let mut blocks = Vec::new();
    for block in content.select(&block_selector) {
        if is_junk(&block) || has_junk_ancestor(&block) {
            continue;
        }
        // Keep the innermost block so a wrapper div or list item does not swallow its paragraphs.
        if block.select(&block_selector).next().is_some() {
            continue;
        }
        let text = clean_text(&block.text().collect::<Vec<_>>().join(" "));
        if !text.is_empty() {
            blocks.push(text);
        }
    }

    if blocks.is_empty() {
        return clean_text(&content.text().collect::<Vec<_>>().join(" "));
    }
    blocks.join("\n\n")
}

fn html_text(html: &str) -> String {
    let fragment = Html::parse_fragment(html);
    clean_text(&fragment.root_element().text().collect::<Vec<_>>().join(""))
}

fn fragment_cover(html: &str) -> Option<String> {
    let fragment = Html::parse_fragment(html);
    let image_selector = selector("img");
    fragment
        .select(&image_selector)
        .next()
        .and_then(|img| image_cover(&img))
}

fn parse_search(json: &str) -> Result<Vec<NovelItem>, String> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|error| format!("Asian Hobbyist returned invalid search data: {error}"))?;
    if value.is_object() {
        // WordPress answers an out-of-range page with an error object instead of a list.
        return Ok(Vec::new());
    }
    let series: Vec<RestSeries> = serde_json::from_value(value)
        .map_err(|error| format!("Asian Hobbyist returned an unexpected search record: {error}"))?;
    let mut novels = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for series in series {
        let name = html_text(&series.title.rendered);
        if name.is_empty() {
            continue;
        }
        let path = site_path(&series.link).or_else(|| {
            let slug = series.slug.trim();
            (!slug.is_empty()).then(|| format!("/series/{slug}/"))
        });
        let Some(path) = path else { continue };
        if !seen.insert(path.clone()) {
            continue;
        }
        novels.push(NovelItem {
            name,
            path,
            cover: fragment_cover(&series.content.rendered),
        });
    }
    Ok(novels)
}

impl Source for AsianHobbyist {
    fn popular(&self, page: u32, latest: bool) -> Result<Vec<NovelItem>, String> {
        let page = page.max(1);
        if latest {
            let url = if page == 1 {
                format!("{SITE}/")
            } else {
                format!("{SITE}/page/{page}/")
            };
            return match Self::get(&url) {
                Ok(html) => Ok(parse_latest(&html)),
                Err(error) if error.contains("404") => Ok(Vec::new()),
                Err(error) => Err(error),
            };
        }
        // The ranking is a single table of the week's top series.
        if page > 1 {
            return Ok(Vec::new());
        }
        let html = Self::get(&format!("{SITE}/ranking/"))?;
        Ok(parse_ranking(&html))
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!(
            "{SITE}/?rest_route=/wp/v2/series&search={}&per_page=100&page={}&_fields=slug,title,link,content",
            urlencoding::encode(query),
            page.max(1)
        );
        match Self::get(&url) {
            Ok(json) => parse_search(&json),
            Err(error) if error.contains("400") => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let url = if path.starts_with("http") {
            path.to_string()
        } else {
            format!("{SITE}/{}", path.trim_start_matches('/'))
        };
        let html = Self::get(&url)?;
        parse_novel(&html, path)
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let url = if path.starts_with("http") {
            path.to_string()
        } else {
            format!("{SITE}/{}", path.trim_start_matches('/'))
        };
        let html = Self::get(&url)?;
        let text = chapter_text(&html);
        if text.len() < 100 {
            return Err("Asian Hobbyist: no readable chapter text found.".into());
        }
        Ok(text)
    }
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(AsianHobbyist);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_site_paths() {
        assert_eq!(
            site_path("https://www.asianhobbyist.com/series/kampfer/").as_deref(),
            Some("/series/kampfer/")
        );
        assert_eq!(
            site_path("http://asianhobbyist.com/kampfer/kampfer-2/").as_deref(),
            Some("/kampfer/kampfer-2/")
        );
        assert_eq!(
            site_path("/series/green-skin/").as_deref(),
            Some("/series/green-skin/")
        );
        assert_eq!(
            site_path("https://www.asianhobbyist.com/series/kampfer/?ref=1#top").as_deref(),
            Some("/series/kampfer/")
        );
        assert_eq!(site_path("https://example.com/series/kampfer/"), None);
        assert_eq!(site_path("https://www.asianhobbyist.com/"), None);
        assert_eq!(site_path("#comments"), None);
        assert_eq!(site_path(""), None);
    }

    #[test]
    fn normalizes_covers() {
        assert_eq!(
            cover_url(Some(
                "http://asianhobbyist.com/wp-content/uploads/Kampfer.jpeg"
            ))
            .as_deref(),
            Some("https://www.asianhobbyist.com/wp-content/uploads/Kampfer.jpeg")
        );
        assert_eq!(
            cover_url(Some(
                "https://www.asianhobbyist.com/wp-content/uploads/Black-Demon-King-211x300.jpg"
            ))
            .as_deref(),
            Some("https://www.asianhobbyist.com/wp-content/uploads/Black-Demon-King-211x300.jpg")
        );
        assert_eq!(
            cover_url(Some(
                "https://cdn.novelupdates.com/images/2017/02/book129.jpg"
            ))
            .as_deref(),
            Some("https://cdn.novelupdates.com/images/2017/02/book129.jpg")
        );
        assert_eq!(
            cover_url(Some("//cdn.novelupdates.com/images/2017/02/book129.jpg")).as_deref(),
            Some("https://cdn.novelupdates.com/images/2017/02/book129.jpg")
        );
        assert_eq!(
            cover_url(Some("https://www.asianhobbyist.com/assets/images/404.jpg")),
            None
        );
        assert_eq!(
            cover_url(Some(
                "https://www.asianhobbyist.com/wp-content/uploads/placeholder.webp"
            )),
            None
        );
        assert_eq!(cover_url(Some("data:image/svg+xml;base64,AAAA")), None);
        assert_eq!(cover_url(None), None);
    }

    #[test]
    fn reads_chapter_numbers_from_names() {
        assert_eq!(chapter_number("Vol. 1 Ch. 1"), Some(1.0));
        assert_eq!(chapter_number("Vol. 9.5 Ch. 3"), Some(3.0));
        assert_eq!(chapter_number("Ch. 2.1"), Some(2.1));
        assert_eq!(chapter_number("Chapter 12: The Gate"), Some(12.0));
        assert_eq!(
            chapter_number("Chapter 274. Since It's a World"),
            Some(274.0)
        );
        assert_eq!(chapter_number("Prologue"), None);
    }

    #[test]
    fn splits_series_details() {
        let description = " Author: Toshihiko Tsukiji\nIllustrator: Senmu\nStatus: Completed\nType: Light Novel  Genres: Action, Comedy, Romance\nSynopsis:\nThe plot revolves around Natsuru Senou. Tags:\nGender Bender, School Life";
        let details = series_details(description);
        assert_eq!(details.author.as_deref(), Some("Toshihiko Tsukiji"));
        assert_eq!(details.artist.as_deref(), Some("Senmu"));
        assert_eq!(details.status.as_deref(), Some("Completed"));
        assert_eq!(details.genres.as_deref(), Some("Action, Comedy, Romance"));
        assert_eq!(
            details.summary.as_deref(),
            Some("The plot revolves around Natsuru Senou.")
        );
    }

    #[test]
    fn keeps_plain_descriptions_as_summary() {
        let description = " A man betrayed by a comrade, he dies a wretched death as a third rate swordsman. His existence, his life, his emotions are all a nuisance.";
        let details = series_details(description);
        assert_eq!(details.author, None);
        assert_eq!(details.genres, None);
        assert_eq!(
            details.summary.as_deref(),
            Some(
                "A man betrayed by a comrade, he dies a wretched death as a third rate swordsman. His existence, his life, his emotions are all a nuisance."
            )
        );
    }

    #[test]
    fn reads_tag_list_after_synopsis() {
        let description = "Status: Ongoing\nGenres: Action, Fantasy\nSynopsis:\nTwo lines of story. Tags:\nAction, Adventure, Fantasy";
        let details = series_details(description);
        assert_eq!(details.status.as_deref(), Some("Ongoing"));
        assert_eq!(details.genres.as_deref(), Some("Action, Fantasy"));
        assert_eq!(details.summary.as_deref(), Some("Two lines of story."));
    }

    #[test]
    fn builds_chapter_text() {
        let html = r#"
            <html><body>
            <div class="entry-content">
                <div class="code-block code-block-5"><script>ad()</script> Advertisement</div>
                <p><span style="font-weight: 400">Chapter 1 &#8211; </span><span>Kampfer</span></p>
                <p>When I woke up in the morning, there was an unknown woman in the mirror.</p>
                <div class="markdown"><h3>274. Title</h3><p>Second paragraph.</p><p><i>Third.</i></p></div>
                <p>&nbsp;</p>
                <div class="code-block code-block-2"> Click <a href="/donations/">Donate</a> For More Chapters</div>
                <div id="vuukle-quiz">quiz</div>
            </div>
            </body></html>
        "#;
        assert_eq!(
            chapter_text(html),
            "Chapter 1 – Kampfer\n\nWhen I woke up in the morning, there was an unknown woman in the mirror.\n\n274. Title\n\nSecond paragraph.\n\nThird."
        );
    }

    #[test]
    fn reads_latest_and_ranking_lists() {
        let latest = r#"
            <ul class="flex series">
              <li class="flex item">
                <a href="https://www.asianhobbyist.com/series/black-demon-king/" target="_blank">
                  <img data-lazyloaded="1" src="data:image/svg+xml;base64,AAAA" data-src="https://www.asianhobbyist.com/wp-content/uploads/Black-Demon-King-211x300.jpg" alt="Black Demon King" />
                </a>
                <div class="details">
                  <div class="title"><a href="https://www.asianhobbyist.com/series/black-demon-king/" title="Black Demon King">Black Demon King</a></div>
                  <div class="updates"><ul><li class="flex"><a href="https://www.asianhobbyist.com/kuro-no-maou/bdk-620/">Vol. 1 Ch. 620</a></li></ul></div>
                </div>
              </li>
              <li class="flex item">
                <a href="https://www.asianhobbyist.com/series/kampfer/"><img data-src="https://cdn.novelupdates.com/images/kampfer.jpg" /></a>
                <div class="title"><a href="https://www.asianhobbyist.com/series/kampfer/">Kämpfer</a></div>
              </li>
              <li class="flex item">
                <div class="title"><a href="https://example.com/series/nope/">Elsewhere</a></div>
              </li>
            </ul>
        "#;
        let novels = parse_latest(latest);
        assert_eq!(novels.len(), 2);
        assert_eq!(novels[0].name, "Black Demon King");
        assert_eq!(novels[0].path, "/series/black-demon-king/");
        assert_eq!(
            novels[0].cover.as_deref(),
            Some("https://www.asianhobbyist.com/wp-content/uploads/Black-Demon-King-211x300.jpg")
        );
        assert_eq!(novels[1].name, "Kämpfer");
        assert_eq!(novels[1].path, "/series/kampfer/");

        let ranking = r#"
            <div class="flex table_pop">
              <div class="flex table_left"><a href="https://www.asianhobbyist.com/series/kampfer/">
                <div class="thumb"><img data-src="https://www.asianhobbyist.com/wp-content/uploads/Kampfer.jpeg" /></div>
              </a></div>
              <div class="table_side">
                <div class="table_title"><span class="rank top">#1</span> <a href="https://www.asianhobbyist.com/series/kampfer/">Kämpfer</a></div>
                <div class="table_content">Author: Toshihiko Tsukiji</div>
              </div>
            </div>
        "#;
        let ranked = parse_ranking(ranking);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].name, "Kämpfer");
        assert_eq!(
            ranked[0].cover.as_deref(),
            Some("https://www.asianhobbyist.com/wp-content/uploads/Kampfer.jpeg")
        );
    }

    #[test]
    fn parses_a_series_page() {
        let html = r#"
            <html><body><main class="site-main serieshome">
              <div class="reader-content">
                <div class="background">
                  <img data-lazyloaded="1" src="data:image/svg+xml;base64,AAAA" data-src="https://www.asianhobbyist.com/wp-content/uploads/Kampfer.jpeg" alt="Kämpfer" />
                  <div class="title"> Kämpfer</div>
                </div>
                <div class="details">
                  <header class="page-header title"><h1 class="entry-title">Kämpfer</h1></header>
                  <div class="description"> Author: Toshihiko Tsukiji
Illustrator: Senmu
Status: Completed
Type: Light Novel  Genres: Action, Comedy, Romance
Synopsis:
The plot revolves around Natsuru Senou. Tags:
Gender Bender, School Life</div>
                </div>
              </div>
              <div class="flex mt-16 releases"><div class="releases-wrap"><div class="divTable">
                <div class="flex tableBody">
                  <div class="flex row fn"><div class="cell fnt-14 ta-right">1</div> <a class="cell fnt-14" href="https://www.asianhobbyist.com/kampfer/kampfer-2/">Vol. 1 Ch. 1</a><div class="cell fnt-14">9 months ago</div></div>
                  <div class="flex row fn"><div class="cell fnt-14 ta-right">2</div> <a class="cell fnt-14" href="https://www.asianhobbyist.com/kampfer/kampfer-3/">Vol. 1 Ch. 2</a><div class="cell fnt-14">9 months ago</div></div>
                </div>
              </div></div></div>
            </main></body></html>
        "#;
        let novel = parse_novel(html, "/series/kampfer/").expect("novel");
        assert_eq!(novel.name, "Kämpfer");
        assert_eq!(novel.path, "/series/kampfer/");
        assert_eq!(
            novel.cover.as_deref(),
            Some("https://www.asianhobbyist.com/wp-content/uploads/Kampfer.jpeg")
        );
        assert_eq!(novel.author.as_deref(), Some("Toshihiko Tsukiji"));
        assert_eq!(novel.artist.as_deref(), Some("Senmu"));
        assert_eq!(novel.status.as_deref(), Some("Completed"));
        assert_eq!(novel.genres.as_deref(), Some("Action, Comedy, Romance"));
        assert_eq!(
            novel.summary.as_deref(),
            Some("The plot revolves around Natsuru Senou.")
        );
        assert_eq!(novel.chapters.len(), 2);
        assert_eq!(novel.chapters[0].name, "Vol. 1 Ch. 1");
        assert_eq!(novel.chapters[0].path, "/kampfer/kampfer-2/");
        assert_eq!(novel.chapters[0].chapter_number, Some(1.0));
        assert_eq!(novel.chapters[1].chapter_number, Some(2.0));
        assert_eq!(novel.total_pages, 0);
    }

    #[test]
    fn reports_a_series_page_without_chapters() {
        let error = parse_novel("<html><body>Nothing here</body></html>", "/series/nope/")
            .expect_err("empty page");
        assert!(error.contains("no chapters"));
    }

    #[test]
    fn parses_search_results() {
        let json = r#"[
            {
                "slug": "kampfer",
                "link": "https://www.asianhobbyist.com/series/kampfer/",
                "title": {"rendered": "K&#228;mpfer"},
                "content": {"rendered": "<p><img loading=\"lazy\" src=\"https://www.asianhobbyist.com/wp-content/uploads/Kampfer.jpeg\" /></p><p>Story</p>"}
            },
            {
                "slug": "haunted-dukes-daughter",
                "link": "https://www.asianhobbyist.com/series/haunted-dukes-daughter/",
                "title": {"rendered": "Haunted Duke&#8217;s Daughter"},
                "content": {"rendered": "<p>No cover here.</p>"}
            }
        ]"#;
        let novels = parse_search(json).expect("search");
        assert_eq!(novels.len(), 2);
        assert_eq!(novels[0].name, "Kämpfer");
        assert_eq!(novels[0].path, "/series/kampfer/");
        assert_eq!(
            novels[0].cover.as_deref(),
            Some("https://www.asianhobbyist.com/wp-content/uploads/Kampfer.jpeg")
        );
        assert_eq!(novels[1].name, "Haunted Duke’s Daughter");
        assert_eq!(novels[1].cover, None);
        assert!(parse_search("[]").expect("empty").is_empty());
        assert!(
            parse_search(r#"{"code":"rest_post_invalid_page_number"}"#)
                .expect("overflow")
                .is_empty()
        );
    }

    #[test]
    fn falls_back_to_a_slug_when_the_link_is_missing() {
        let json = r#"[{"slug":"green-skin","link":"","title":{"rendered":"Green Skin"},"content":{"rendered":""}}]"#;
        let novels = parse_search(json).expect("search");
        assert_eq!(novels.len(), 1);
        assert_eq!(novels[0].path, "/series/green-skin/");
    }

    #[test]
    #[ignore = "requires network access to Asian Hobbyist"]
    fn live_series_and_chapter() {
        let source = AsianHobbyist;
        let novel = source.novel("/series/kampfer/").expect("novel");
        assert_eq!(novel.name, "Kämpfer");
        assert!(!novel.chapters.is_empty());
        assert!(novel.cover.is_some());

        let chapter = novel.chapters.first().expect("first chapter").path.clone();
        let text = source.chapter(&chapter).expect("chapter");
        assert!(text.len() > 100);
        assert!(!text.contains("Donate"));

        let latest = source.popular(1, true).expect("popular");
        assert!(!latest.is_empty());
        let ranked = source.popular(1, false).expect("ranking");
        assert!(!ranked.is_empty());
        let found = source.search("kampfer", 1).expect("search");
        assert!(found.iter().any(|item| item.path == "/series/kampfer/"));
    }
}
