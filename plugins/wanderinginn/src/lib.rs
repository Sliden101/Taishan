//! The Wandering Inn source plugin for Taishan.
//!
//! The site publishes a single serial. Its table of contents lists every chapter as a link into a
//! date-based WordPress permalink (`/YYYY/MM/DD/slug/`), and each chapter post carries the prose
//! inside `#reader-content article.twi-article`.

use std::borrow::Cow;
use std::collections::HashSet;

use scraper::{Html, Selector};
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel};

const SITE: &str = "https://wanderinginn.com";
const SITE_HOST: &str = "wanderinginn.com";
const NOVEL_PATH: &str = "/table-of-contents/";
const NOVEL_NAME: &str = "The Wandering Inn";
const NOVEL_AUTHOR: &str = "pirateaba";
const NOVEL_COVER: &str =
    "https://wanderinginn.com/wp-content/uploads/2026/03/WanderingInn_Series_rev3-683x1024.jpg";
const STATUS: &str = "Ongoing";
const ACCEPT_HTML: &str = "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";
/// A chapter shorter than this is a paywall stub or a broken fetch, not prose.
const MIN_CHAPTER_TEXT: usize = 200;

const PATREON_ERROR: &str = "The Wandering Inn: this chapter is Patreon-exclusive and is not available without a Patreon subscription.";
const NO_TEXT_ERROR: &str = "The Wandering Inn: no readable chapter text found.";

pub struct WanderingInn;

impl WanderingInn {
    fn fetch(url: &str) -> Result<String, String> {
        taishan_plugin_api::http::get_with_headers(url, &[("Accept", ACCEPT_HTML)])
            .map_err(|e| format!("The Wandering Inn request failed: {e}"))
    }

    /// Site-relative path of a link into this site, or `None` for links elsewhere.
    fn site_path(href: &str) -> Option<String> {
        let href = href.trim();
        if href.is_empty() || href.starts_with('#') {
            return None;
        }
        let path = if let Some(rest) = href
            .strip_prefix("https://")
            .or_else(|| href.strip_prefix("http://"))
            .or_else(|| href.strip_prefix("//"))
        {
            let (host, rest) = split_host(rest)?;
            if !is_site_host(host) {
                return None;
            }
            rest
        } else if href.starts_with('/') {
            href
        } else {
            // The site resolves bare links against its root, like `new URL(href, site)`.
            return Some(format!("/{href}"));
        };
        let path = path.split(['#', '?']).next().unwrap_or_default();
        (!path.is_empty()).then(|| path.to_string())
    }

    /// Absolute URL for a stored path, rejecting addresses on other hosts.
    fn resolve_url(path: &str) -> Result<String, String> {
        let path = path.trim();
        if path.is_empty() {
            return Err("The Wandering Inn: empty page address.".into());
        }
        let suffix = Self::site_path(path)
            .ok_or_else(|| format!("The Wandering Inn: invalid page address {path}."))?;
        Ok(format!("{SITE}{suffix}"))
    }

    fn novel_item() -> NovelItem {
        NovelItem {
            name: NOVEL_NAME.into(),
            path: NOVEL_PATH.into(),
            cover: Some(NOVEL_COVER.into()),
        }
    }

    /// Chapter entries in table-of-contents order, deduplicated by path.
    fn parse_chapters(html: &str) -> Vec<ChapterItem> {
        let document = Html::parse_document(html);
        let selector =
            Selector::parse(".chapter-entry .body-web a").expect("chapter link selector");
        let mut seen = HashSet::new();
        let mut chapters: Vec<ChapterItem> = Vec::new();
        for anchor in document.select(&selector) {
            let Some(href) = anchor.value().attr("href") else {
                continue;
            };
            let Some(path) = Self::site_path(href) else {
                continue;
            };
            let name = collapse_whitespace(&anchor.text().collect::<String>());
            if name.is_empty() || !seen.insert(path.clone()) {
                continue;
            }
            let chapter_number = chapters.len() + 1;
            chapters.push(ChapterItem {
                name,
                release_time: release_date(&path),
                path,
                chapter_number: Some(chapter_number as f32),
                page: None,
                scanlator: None,
            });
        }
        chapters
    }

    /// Plain prose from a chapter post, with blank lines between paragraphs.
    fn chapter_text(html: &str) -> Result<String, String> {
        let cleaned = strip_embedded(html);
        let document = Html::parse_document(&cleaned);
        let article_selector =
            Selector::parse("#reader-content article.twi-article").expect("article selector");
        let Some(article) = document.select(&article_selector).next() else {
            let patreon = Selector::parse(".patreon-protected-post").expect("patreon selector");
            if document.select(&patreon).next().is_some() {
                return Err(PATREON_ERROR.into());
            }
            return Err(NO_TEXT_ERROR.into());
        };
        let block_selector =
            Selector::parse("p, h1, h2, h3, h4, h5, h6").expect("paragraph selector");
        let mut paragraphs = Vec::new();
        for block in article.select(&block_selector) {
            let text = collapse_whitespace(&block.text().collect::<String>());
            if text.is_empty() || is_chapter_navigation(&text) {
                continue;
            }
            paragraphs.push(text);
        }
        if paragraphs.is_empty() {
            return Err(NO_TEXT_ERROR.into());
        }
        Ok(paragraphs.join("\n\n"))
    }
}

impl Source for WanderingInn {
    fn popular(&self, page: u32, _latest: bool) -> Result<Vec<NovelItem>, String> {
        // The site publishes one serial, so the catalogue has a single entry.
        Ok((page == 1).then(Self::novel_item).into_iter().collect())
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        let terms: Vec<String> = query
            .split_whitespace()
            .map(|term| term.to_lowercase())
            .collect();
        if page != 1 || terms.is_empty() {
            return Ok(Vec::new());
        }
        let title = NOVEL_NAME.to_lowercase();
        Ok(terms
            .iter()
            .all(|term| title.contains(term.as_str()))
            .then(Self::novel_item)
            .into_iter()
            .collect())
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let url = Self::resolve_url(path)?;
        let html = Self::fetch(&url)?;
        let chapters = Self::parse_chapters(&html);
        if chapters.is_empty() {
            return Err("The Wandering Inn: no chapters found.".into());
        }
        Ok(SourceNovel {
            name: NOVEL_NAME.into(),
            path: NOVEL_PATH.into(),
            cover: Some(NOVEL_COVER.into()),
            author: Some(NOVEL_AUTHOR.into()),
            artist: None,
            status: Some(STATUS.into()),
            genres: None,
            summary: None,
            total_pages: 0,
            chapters,
        })
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let url = Self::resolve_url(path)?;
        let html = Self::fetch(&url)?;
        let text = Self::chapter_text(&html)?;
        if text.len() < MIN_CHAPTER_TEXT {
            return Err(NO_TEXT_ERROR.into());
        }
        Ok(text)
    }
}

fn split_host(rest: &str) -> Option<(&str, &str)> {
    if rest.is_empty() {
        return None;
    }
    match rest.find('/') {
        Some(index) => Some((&rest[..index], &rest[index..])),
        None => Some((rest, "/")),
    }
}

fn is_site_host(host: &str) -> bool {
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    host.strip_prefix("www.").unwrap_or(&host) == SITE_HOST
}

/// `YYYY-MM-DD` from a WordPress permalink, when the path carries a date.
fn release_date(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let (year, month, day) = match parts.as_slice() {
        [year, month, day, ..] => (*year, *month, *day),
        _ => return None,
    };
    let is_number =
        |part: &str, len: usize| part.len() == len && part.chars().all(|c| c.is_ascii_digit());
    (is_number(year, 4) && is_number(month, 2) && is_number(day, 2))
        .then(|| format!("{year}-{month}-{day}"))
}

/// Collapse runs of whitespace (including non-breaking spaces) to single spaces.
fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// True for the author's trailing "Next Chapter" / "Previous Chapter" link paragraphs.
fn is_chapter_navigation(text: &str) -> bool {
    let mut saw_chapter = false;
    for word in text.split_whitespace() {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        if word.is_empty() {
            continue;
        }
        if word.eq_ignore_ascii_case("chapter") {
            saw_chapter = true;
        } else if !word.eq_ignore_ascii_case("next")
            && !word.eq_ignore_ascii_case("previous")
            && !word.eq_ignore_ascii_case("prev")
        {
            return false;
        }
    }
    saw_chapter
}

/// Remove scripts, styles, iframes, and noscript blocks, and turn `<br>` into a space.
fn strip_embedded(html: &str) -> Cow<'_, str> {
    const SKIPPED: [&str; 4] = ["script", "style", "iframe", "noscript"];
    let mut out = String::new();
    let mut copy_from = 0;
    let mut cursor = 0;
    while let Some(offset) = html[cursor..].find('<') {
        let start = cursor + offset;
        let mut name_start = start + 1;
        let closing = html.as_bytes().get(name_start) == Some(&b'/');
        if closing {
            name_start += 1;
        }
        let name_end = html[name_start..]
            .find(|c: char| !c.is_ascii_alphanumeric())
            .map(|index| name_start + index)
            .unwrap_or(html.len());
        if name_end == name_start {
            cursor = start + 1;
            continue;
        }
        let name = &html[name_start..name_end];
        let Some(tag_end) = html[start..].find('>').map(|index| start + index) else {
            break;
        };
        let self_closing = html[start..tag_end].trim_end().ends_with('/');
        let skipped =
            !closing && !self_closing && SKIPPED.iter().any(|tag| name.eq_ignore_ascii_case(tag));
        if skipped {
            out.push_str(&html[copy_from..start]);
            match find_close_tag(html, name, tag_end + 1) {
                Some(close_start) => {
                    let end = html[close_start..]
                        .find('>')
                        .map(|index| close_start + index + 1)
                        .unwrap_or(html.len());
                    copy_from = end;
                    cursor = end;
                }
                None => {
                    copy_from = html.len();
                    cursor = html.len();
                }
            }
            continue;
        }
        if !closing && name.eq_ignore_ascii_case("br") {
            out.push_str(&html[copy_from..start]);
            out.push(' ');
            copy_from = tag_end + 1;
            cursor = copy_from;
            continue;
        }
        cursor = name_end;
    }
    if copy_from == 0 {
        return Cow::Borrowed(html);
    }
    out.push_str(&html[copy_from..]);
    Cow::Owned(out)
}

fn find_close_tag(html: &str, name: &str, from: usize) -> Option<usize> {
    let mut cursor = from;
    while let Some(offset) = html[cursor..].find("</") {
        let start = cursor + offset;
        let name_start = start + 2;
        let name_end = name_start + name.len();
        let matches = html.len() >= name_end
            && html[name_start..name_end].eq_ignore_ascii_case(name)
            && html[name_end..]
                .chars()
                .next()
                .is_none_or(|c| c == '>' || c.is_ascii_whitespace());
        if matches {
            return Some(start);
        }
        cursor = start + 2;
    }
    None
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(WanderingInn);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_site_paths_and_urls() {
        assert_eq!(
            WanderingInn::site_path("https://wanderinginn.com/2017/03/03/rw1-00/").as_deref(),
            Some("/2017/03/03/rw1-00/")
        );
        assert_eq!(
            WanderingInn::site_path("https://www.wanderinginn.com/2020/01/02/part/?utm=1#top")
                .as_deref(),
            Some("/2020/01/02/part/")
        );
        assert_eq!(
            WanderingInn::site_path("//wanderinginn.com/2021/05/05/part/").as_deref(),
            Some("/2021/05/05/part/")
        );
        assert_eq!(
            WanderingInn::site_path("/2021/05/05/part/").as_deref(),
            Some("/2021/05/05/part/")
        );
        assert_eq!(
            WanderingInn::site_path("2021/05/05/part/").as_deref(),
            Some("/2021/05/05/part/")
        );
        assert_eq!(
            WanderingInn::site_path("https://example.com/2021/05/05/part/"),
            None
        );
        assert_eq!(WanderingInn::site_path("#nav"), None);

        assert_eq!(
            WanderingInn::resolve_url("/2017/03/03/rw1-00/").unwrap(),
            "https://wanderinginn.com/2017/03/03/rw1-00/"
        );
        assert_eq!(
            WanderingInn::resolve_url("2017/03/03/rw1-00/").unwrap(),
            "https://wanderinginn.com/2017/03/03/rw1-00/"
        );
        assert_eq!(
            WanderingInn::resolve_url("https://wanderinginn.com/table-of-contents/").unwrap(),
            "https://wanderinginn.com/table-of-contents/"
        );
        assert!(WanderingInn::resolve_url("https://example.com/chapter").is_err());
        assert!(WanderingInn::resolve_url("  ").is_err());
    }

    #[test]
    fn extracts_chapter_entries_in_order() {
        let html = r#"
            <div class="chapter-entry">
                <div class="body-web table-cell">
                    <a href="https://wanderinginn.com/2017/03/03/rw1-00/"> 1.00 </a>
                </div>
                <div class="body-audiobook"><a href="https://wanderinginn.com/audio/">Chapter 1</a></div>
            </div>
            <div class="chapter-entry">
                <div class="body-web table-cell">
                    <a href="https://wanderinginn.com/2017/03/03/rw1-00/">1.00 duplicate</a>
                </div>
            </div>
            <div class="chapter-entry">
                <div class="body-web table-cell">
                    <a href="https://example.com/2020/01/01/elsewhere/">Elsewhere</a>
                </div>
            </div>
            <div class="chapter-entry">
                <div class="body-web table-cell">
                    <a href="https://wanderinginn.com/2026/10/06/interlude-cormeng-pt-2/">
                        Interlude &#8212; Cormeng (Pt. 2)
                    </a>
                </div>
            </div>
        "#;
        let chapters = WanderingInn::parse_chapters(html);
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].name, "1.00");
        assert_eq!(chapters[0].path, "/2017/03/03/rw1-00/");
        assert_eq!(chapters[0].chapter_number, Some(1.0));
        assert_eq!(chapters[0].release_time.as_deref(), Some("2017-03-03"));
        assert_eq!(chapters[1].name, "Interlude — Cormeng (Pt. 2)");
        assert_eq!(chapters[1].path, "/2026/10/06/interlude-cormeng-pt-2/");
        assert_eq!(chapters[1].chapter_number, Some(2.0));
        assert_eq!(chapters[1].release_time.as_deref(), Some("2026-10-06"));
    }

    #[test]
    fn strips_scripts_and_navigation_from_chapter_text() {
        let html = r#"
            <html>
            <head><style>p { color: red; }</style></head>
            <body>
            <div id="reader-content">
                <main><article class="twi-article">
                    <p>The inn was dark&nbsp;&amp; empty.</p>
                    <script>alert('not prose');</script>
                    <p>Second <em>line</em> here.</p>
                    <p>Line one<br>line two.</p>
                    <p>&nbsp;</p>
                    <p><a href="/2023/05/01/break/">Previous Chapter</a>
                       <a href="/2023/06/05/9-42-e/">Next Chapter</a></p>
                    <hr />
                    <p>Third paragraph<iframe src="https://example.com/audio">fallback</iframe>.</p>
                </article></main>
            </div>
            </body>
            </html>
        "#;
        let text = WanderingInn::chapter_text(html).expect("chapter text");
        assert_eq!(
            text,
            "The inn was dark & empty.\n\nSecond line here.\n\nLine one line two.\n\nThird paragraph."
        );
    }

    #[test]
    fn reports_patreon_exclusive_and_missing_content() {
        let patreon = r#"
            <div id="reader-content">
                <div class="patreon-protected-post">
                    <h2>Patreon Exclusive</h2>
                    <p>Support us on Patreon to access this content.</p>
                </div>
            </div>
        "#;
        let error = WanderingInn::chapter_text(patreon).unwrap_err();
        assert!(error.contains("Patreon"), "{error}");

        let empty = r#"<div id="reader-content"><p>Nothing here.</p></div>"#;
        let error = WanderingInn::chapter_text(empty).unwrap_err();
        assert!(error.contains("no readable chapter text"), "{error}");
    }

    #[test]
    #[ignore = "requires network access to wanderinginn.com"]
    fn live_table_of_contents_and_first_chapter() {
        let novel = WanderingInn.novel(NOVEL_PATH).expect("table of contents");
        assert_eq!(novel.name, NOVEL_NAME);
        assert_eq!(novel.author.as_deref(), Some(NOVEL_AUTHOR));
        assert!(
            novel.chapters.len() > 800,
            "chapters: {}",
            novel.chapters.len()
        );
        assert!(
            novel
                .chapters
                .iter()
                .any(|chapter| chapter.path == "/2017/03/03/rw1-00/"),
            "first chapter missing from the table of contents"
        );
        let text = WanderingInn
            .chapter("/2017/03/03/rw1-00/")
            .expect("first chapter");
        assert!(text.len() > 5_000, "chapter length: {}", text.len());
        assert!(text.contains("Innkeeper"));
    }
}
