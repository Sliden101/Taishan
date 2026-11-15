//! Novel Hall source plugin for Taishan.
//!
//! Novel Hall is a plain HTML site. The popular listing and search results link to novel pages,
//! each novel page embeds its full chapter catalog, and chapter pages separate paragraphs with
//! `<br>` tags inside `#htmlContent`.

use scraper::{ElementRef, Html, Selector};
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, cover};

const SITE: &str = "https://www.novelhall.com";
const UNTITLED: &str = "Untitled";

pub struct NovelHall;

impl NovelHall {
    fn selector(css: &str) -> Selector {
        Selector::parse(css).unwrap_or_else(|error| panic!("Invalid selector {css}: {error:?}"))
    }

    fn first<'a>(document: &'a Html, css: &str) -> Option<ElementRef<'a>> {
        document.select(&Self::selector(css)).next()
    }

    /// Turn a stored path into an absolute request URL. Absolute URLs are accepted so callers can
    /// hand back a path copied from a browser.
    fn absolute(path: &str) -> Result<String, String> {
        let path = path.trim();
        if path.is_empty() {
            return Err("Novel Hall path is empty.".into());
        }
        if path.starts_with("http://") || path.starts_with("https://") {
            return Ok(path.to_string());
        }
        if path.starts_with('/') {
            Ok(format!("{SITE}{path}"))
        } else {
            Ok(format!("{SITE}/{path}"))
        }
    }

    fn fetch(url: &str) -> Result<String, String> {
        // Cloudflare challenges the implicit `accept-encoding` header the native client adds; an
        // explicit value is accepted. Keep this request header stable.
        let headers = [("Accept-Encoding", "gzip")];
        let body = taishan_plugin_api::http::get_with_headers(url, &headers).map_err(|error| {
            if error.contains("status code 403") || error.contains("status code 429") {
                format!(
                    "Novel Hall blocked the request with HTTP 403/429 (Cloudflare browser check). \
                     Open {SITE} in a browser and retry: {error}"
                )
            } else {
                format!("Novel Hall request failed: {error}")
            }
        })?;
        if is_challenge_page(&body) {
            return Err(
                "Novel Hall returned a Cloudflare browser challenge instead of a page. \
                 Open the site in a browser and retry."
                    .into(),
            );
        }
        Ok(body)
    }

    fn popular_url(page: u32) -> String {
        format!("{SITE}/all2022-{}.html", page.max(1))
    }

    fn search_url(query: &str, page: u32) -> String {
        format!(
            "{SITE}/index.php?s=so&module=book&keyword={}&page={}",
            urlencoding::encode(query.trim()),
            page.max(1)
        )
    }

    fn parse_popular(html: &str) -> Vec<NovelItem> {
        let document = Html::parse_document(html);
        document
            .select(&Self::selector("li.btm a"))
            .filter_map(|anchor| {
                let path = anchor.attr("href")?.trim();
                let name = text_of(&anchor);
                (!path.is_empty() && !name.is_empty()).then(|| NovelItem {
                    name,
                    path: path.to_string(),
                    cover: None,
                })
            })
            .collect()
    }

    fn parse_search(html: &str) -> Vec<NovelItem> {
        let document = Html::parse_document(html);
        let rows = Self::selector("table tr");
        let cells = Self::selector("td");
        let links = Self::selector("a");
        let mut novels = Vec::new();

        for row in document.select(&rows) {
            // The search table is: genre, novel title, latest chapter, author, update time.
            let Some(name_cell) = row.select(&cells).nth(1) else {
                continue;
            };
            let Some(link) = name_cell.select(&links).next() else {
                continue;
            };
            let Some(path) = link.attr("href").map(str::trim) else {
                continue;
            };
            let name = text_of(&link);
            if path.is_empty() || name.is_empty() {
                continue;
            }
            novels.push(NovelItem {
                name,
                path: path.to_string(),
                cover: None,
            });
        }

        novels
    }

    fn parse_novel(html: &str, path: &str) -> SourceNovel {
        let document = Html::parse_document(html);

        let name = Self::first(&document, ".book-info h1")
            .map(|heading| text_of(&heading))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| UNTITLED.to_string());

        let cover = cover_url(&document);

        let author = meta_content(&document, "meta[property=\"books:author\"]");

        let status =
            Self::labelled_value(&document, "Status").map(|value| normalize_status(&value));
        let genres = {
            let values: Vec<String> = document
                .select(&Self::selector(".total.booktag a"))
                .map(|anchor| text_of(&anchor))
                .filter(|text| !text.is_empty())
                .collect();
            (!values.is_empty()).then(|| values.join(", "))
        };
        let summary = Self::summary(&document);

        SourceNovel {
            name,
            path: path.to_string(),
            cover,
            author,
            artist: None,
            status,
            genres,
            summary,
            total_pages: 0,
            chapters: Self::chapters(&document),
        }
    }

    /// Read the hidden `<span>` value after `label` (for example `Status：Active`).
    fn labelled_value(document: &Html, label: &str) -> Option<String> {
        for span in document.select(&Self::selector(".total.booktag span")) {
            let text = text_of(&span);
            let Some(value) = text.strip_prefix(label) else {
                continue;
            };
            let value = value.trim_start_matches(['：', ':']).trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
        None
    }

    fn summary(document: &Html) -> Option<String> {
        let text = Self::first(document, ".intro .js-close-wrap")
            .map(|intro| text_of(&intro))
            .or_else(|| Self::first(document, ".intro").map(|intro| text_of(&intro)))?;
        let text = text
            .trim_end_matches("back<<")
            .trim_end_matches("more>>")
            .trim();
        (!text.is_empty()).then(|| text.to_string())
    }

    fn chapters(document: &Html) -> Vec<ChapterItem> {
        let selector = if document
            .select(&Self::selector("#morelist #chapter-list-ul li a"))
            .next()
            .is_some()
        {
            "#morelist #chapter-list-ul li a"
        } else {
            "#morelist ul li a"
        };

        document
            .select(&Self::selector(selector))
            .filter_map(|anchor| {
                let path = anchor.attr("href")?.trim();
                let name = text_of(&anchor);
                if path.is_empty() || name.is_empty() {
                    return None;
                }
                Some(ChapterItem {
                    chapter_number: chapter_number(&name),
                    name,
                    path: path.to_string(),
                    ..ChapterItem::default()
                })
            })
            .collect()
    }

    fn parse_chapter(html: &str) -> Result<String, String> {
        let document = Html::parse_document(html);
        let content = Self::first(&document, "#htmlContent")
            .ok_or_else(|| "Novel Hall chapter page had no chapter body.".to_string())?;
        let text = chapter_text(&content.inner_html());
        if text.is_empty() {
            return Err("Novel Hall returned an empty chapter.".into());
        }
        Ok(text)
    }
}

impl Source for NovelHall {
    fn popular(&self, page: u32, _latest: bool) -> Result<Vec<NovelItem>, String> {
        let html = Self::fetch(&Self::popular_url(page))?;
        Ok(Self::parse_popular(&html))
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let html = Self::fetch(&Self::search_url(query, page))?;
        Ok(Self::parse_search(&html))
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let html = Self::fetch(&Self::absolute(path)?)?;
        Ok(Self::parse_novel(&html, path))
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let html = Self::fetch(&Self::absolute(path)?)?;
        Self::parse_chapter(&html)
    }
}

fn text_of(element: &ElementRef<'_>) -> String {
    collapse(&element.text().collect::<Vec<_>>().join(" "))
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Novel Hall publishes the cover as `og:image`, with the visible book image as a fallback. Both
/// can be site-relative, and a blocked page leaves the theme's placeholder behind.
fn cover_url(document: &Html) -> Option<String> {
    let raw = meta_content(document, "meta[property=\"og:image\"]").or_else(|| {
        NovelHall::first(document, ".book-img img").and_then(|image| {
            image
                .attr("data-src")
                .or_else(|| image.attr("src"))
                .map(str::trim)
                .filter(|src| !src.is_empty())
                .map(str::to_string)
        })
    });
    cover::resolve(SITE, raw.as_deref())
}

fn meta_content(document: &Html, css: &str) -> Option<String> {
    NovelHall::first(document, css)
        .and_then(|meta| meta.attr("content"))
        .map(collapse)
        .filter(|content| !content.is_empty())
}

fn is_challenge_page(body: &str) -> bool {
    // Real Novel Hall pages also load `/cdn-cgi/challenge-platform/scripts/jsd/main.js` for
    // Cloudflare's bot detection, so only match the interstitial itself.
    let lower = body.to_ascii_lowercase();
    lower.contains("just a moment...")
        || lower.contains("enable javascript and cookies to continue")
        || lower.contains("cf-mitigated")
        || lower.contains("challenge-form")
}

fn normalize_status(value: &str) -> String {
    match value.to_ascii_lowercase().as_str() {
        "active" | "ongoing" => "Ongoing".into(),
        "completed" | "complete" | "finished" => "Completed".into(),
        "hiatus" => "On Hiatus".into(),
        "dropped" | "cancelled" | "canceled" => "Cancelled".into(),
        _ => value.to_string(),
    }
}

fn chapter_number(name: &str) -> Option<f32> {
    let name = name.trim();
    let rest = name
        .strip_prefix("Chapter")
        .or_else(|| name.strip_prefix("chapter"))?
        .trim_start();
    let number: String = rest
        .chars()
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    let number = number.trim_end_matches('.');
    if number.is_empty() {
        return None;
    }
    number.parse().ok()
}

/// Remove an element and everything inside it. Scripts can sit inside the chapter body on some
/// pages and their source would otherwise be returned as reading text.
fn strip_raw_element(html: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;

    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(start) = lower.find(&open) else {
            out.push_str(rest);
            return out;
        };
        let Some(close_start) = lower[start..].find(&close) else {
            out.push_str(&rest[..start]);
            return out;
        };
        let close_start = start + close_start;
        let Some(close_end) = lower[close_start..].find('>') else {
            out.push_str(&rest[..start]);
            return out;
        };
        out.push_str(&rest[..start]);
        rest = &rest[close_start + close_end + 1..];
    }
}

fn chapter_text(html: &str) -> String {
    let html = strip_raw_element(html, "script");
    let html = strip_raw_element(&html, "style");
    let html = strip_raw_element(&html, "noscript");
    // Paragraphs are separated by `<br>` tags; paragraph tags are handled as well in case the
    // source starts using them.
    let html = html
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<p>", "\n")
        .replace("</p>", "\n");

    let document = Html::parse_fragment(&html);
    let text = document.root_element().text().collect::<Vec<_>>().join("");
    text.split('\n')
        .map(collapse)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(NovelHall);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_absolute_paths() {
        assert_eq!(
            NovelHall::absolute("/counterfeit-hero-36631/").unwrap(),
            "https://www.novelhall.com/counterfeit-hero-36631/"
        );
        assert_eq!(
            NovelHall::absolute("counterfeit-hero-36631/16243801.html").unwrap(),
            "https://www.novelhall.com/counterfeit-hero-36631/16243801.html"
        );
        assert_eq!(
            NovelHall::absolute("https://www.novelhall.com/counterfeit-hero-36631/").unwrap(),
            "https://www.novelhall.com/counterfeit-hero-36631/"
        );
        assert!(NovelHall::absolute("   ").is_err());
    }

    #[test]
    fn parses_chapter_numbers() {
        assert_eq!(
            chapter_number("Chapter 1: Revised - 1 The Fleeing Mechanic Soldier"),
            Some(1.0)
        );
        assert_eq!(chapter_number("Chapter 12.5: Interlude"), Some(12.5));
        assert_eq!(chapter_number("Chapter 1645: Solo Dance_4"), Some(1645.0));
        assert_eq!(chapter_number("Prologue"), None);
        assert_eq!(chapter_number("Chapter"), None);
    }

    #[test]
    fn builds_popular_and_search_urls() {
        assert_eq!(
            NovelHall::popular_url(1),
            "https://www.novelhall.com/all2022-1.html"
        );
        assert_eq!(
            NovelHall::popular_url(351),
            "https://www.novelhall.com/all2022-351.html"
        );
        assert_eq!(
            NovelHall::popular_url(0),
            "https://www.novelhall.com/all2022-1.html"
        );
        assert_eq!(
            NovelHall::search_url("hero & villain", 2),
            "https://www.novelhall.com/index.php?s=so&module=book&keyword=hero%20%26%20villain&page=2"
        );
    }

    #[test]
    fn parses_popular_listing() {
        let html = r#"
            <ul>
                <li class="btm"><a href="/counterfeit-hero-36631/">Counterfeit Hero</a></li>
                <li class="btm"><a href="/marvel-the-awakened-one-43394/">Marvel: The Awakened One</a></li>
                <li class="btm"><a>Missing link</a></li>
            </ul>
        "#;
        let novels = NovelHall::parse_popular(html);
        assert_eq!(novels.len(), 2);
        assert_eq!(novels[0].name, "Counterfeit Hero");
        assert_eq!(novels[0].path, "/counterfeit-hero-36631/");
        assert!(novels[0].cover.is_none());
        assert_eq!(novels[1].name, "Marvel: The Awakened One");
    }

    #[test]
    fn parses_search_results() {
        let html = r#"
            <table>
                <tbody>
                    <tr>
                        <td class="hidden-xs type"><a href="/genre/action3/">Action</a></td>
                        <td><a href="/counterfeit-hero-36631/">Counterfeit Hero</a></td>
                        <td class="hidden-xs"><a class="chapter" href="/counterfeit-hero-36631/20782471.html">Chapter 1653: Scheming Against...</a></td>
                        <td class="hidden-xs"><a class="writer" href="javascript:"></a></td>
                        <td class="w30"><span class="time">01-01 08:01</span></td>
                    </tr>
                    <tr>
                        <td class="hidden-xs type"><a href="/genre/action3/">Action</a></td>
                        <td><a href="/marvel-the-awakened-one-43394/">Marvel: The Awakened One</a></td>
                        <td class="hidden-xs"><a class="chapter" href="/marvel-the-awakened-one-43394/1.html">Chapter 1</a></td>
                        <td class="hidden-xs"><a class="writer" href="javascript:"></a></td>
                        <td class="w30"><span class="time">01-01 08:01</span></td>
                    </tr>
                </tbody>
            </table>
        "#;
        let novels = NovelHall::parse_search(html);
        assert_eq!(novels.len(), 2);
        assert_eq!(novels[0].name, "Counterfeit Hero");
        assert_eq!(novels[1].path, "/marvel-the-awakened-one-43394/");
    }

    #[test]
    fn parses_novel_metadata_and_chapters() {
        let html = r#"
            <html>
                <head>
                    <meta property="og:image" content="https://www.novelhall.com/upload/images/article/20250602/counterfeit-hero.jpg">
                    <meta property="books:author" content="72 Bian">
                </head>
                <body>
                    <div class="book-info">
                        <div class="book-title-wrap"><h1>Counterfeit Hero</h1></div>
                        <div class="total booktag">
                            <a class="red" href="/genre/action3/">Action</a>
                            <span class="blue">Author：72 Bian<p style="display: none;"><span id="dr_show_hits_36631">0</span><script>$.ajax({type: "GET"});</script></p></span>
                            <span class="blue">Status：Active</span>
                            <span class="blue">UpdateTime：2026-11-12 14:11</span>
                        </div>
                        <div class="intro">
                            <span class="js-open-wrap">What can a machinery maintenance soldier do?<span class="blue"> more>></span></span>
                            <span class="js-close-wrap" style="display: none">What can a machinery maintenance soldier do? Research, modifications, creative thinking?<span class="blue"> back<<</span></span>
                        </div>
                    </div>
                    <div id="morelist">
                        <ul id="chapter-list-ul">
                            <li class="chapter-li"><a href="/counterfeit-hero-36631/16243801.html">Chapter 1: Revised - 1 The Fleeing Mechanic Soldier</a></li>
                            <li class="chapter-li"><a href="/counterfeit-hero-36631/16243802.html">Chapter 2 Advance, Honor 15</a></li>
                        </ul>
                    </div>
                </body>
            </html>
        "#;

        let novel = NovelHall::parse_novel(html, "/counterfeit-hero-36631/");
        assert_eq!(novel.name, "Counterfeit Hero");
        assert_eq!(novel.path, "/counterfeit-hero-36631/");
        assert_eq!(
            novel.cover.as_deref(),
            Some("https://www.novelhall.com/upload/images/article/20250602/counterfeit-hero.jpg")
        );
        assert_eq!(novel.author.as_deref(), Some("72 Bian"));
        assert_eq!(novel.status.as_deref(), Some("Ongoing"));
        assert_eq!(novel.genres.as_deref(), Some("Action"));
        assert_eq!(
            novel.summary.as_deref(),
            Some(
                "What can a machinery maintenance soldier do? Research, modifications, creative thinking?"
            )
        );
        assert_eq!(novel.total_pages, 0);
        assert_eq!(novel.chapters.len(), 2);
        assert_eq!(
            novel.chapters[0].name,
            "Chapter 1: Revised - 1 The Fleeing Mechanic Soldier"
        );
        assert_eq!(
            novel.chapters[0].path,
            "/counterfeit-hero-36631/16243801.html"
        );
        assert_eq!(novel.chapters[0].chapter_number, Some(1.0));
        assert_eq!(novel.chapters[1].chapter_number, Some(2.0));
    }

    #[test]
    fn cover_urls_are_absolute_https_images() {
        let insecure = r#"
            <html><head>
                <meta property="og:image" content="http://www.novelhall.com/upload/cover.jpg">
            </head><body><div class="book-info"><h1>Book</h1></div></body></html>
        "#;
        assert_eq!(
            NovelHall::parse_novel(insecure, "/book/").cover.as_deref(),
            Some("https://www.novelhall.com/upload/cover.jpg")
        );

        let relative = r#"
            <html><body>
                <div class="book-img"><img data-src="/upload/cover.jpg"></div>
                <div class="book-info"><h1>Book</h1></div>
            </body></html>
        "#;
        assert_eq!(
            NovelHall::parse_novel(relative, "/book/").cover.as_deref(),
            Some("https://www.novelhall.com/upload/cover.jpg")
        );

        let placeholder = r#"
            <html><head>
                <meta property="og:image" content="data:image/gif;base64,AAAA">
            </head><body><div class="book-info"><h1>Book</h1></div></body></html>
        "#;
        assert_eq!(NovelHall::parse_novel(placeholder, "/book/").cover, None);
    }

    #[test]
    fn converts_chapter_breaks_to_blank_lines() {
        let html = r#"
            <html>
                <body>
                    <div class="entry-content" id="htmlContent">
                        Chapter 1: Test<br><br>First paragraph &amp; more.<br><br><script>alert('tracking')</script>
                        Second &nbsp; paragraph.
                    </div>
                    <nav class="nav-single"><a href="/next">Next</a></nav>
                </body>
            </html>
        "#;
        let text = NovelHall::parse_chapter(html).unwrap();
        assert_eq!(
            text,
            "Chapter 1: Test\n\nFirst paragraph & more.\n\nSecond paragraph."
        );
        assert!(!text.contains("tracking"));
        assert!(!text.contains("Next"));
    }

    #[test]
    fn reports_missing_or_empty_chapter_bodies() {
        assert!(NovelHall::parse_chapter("<html><body>no body</body></html>").is_err());
        assert!(
            NovelHall::parse_chapter(
                r#"<html><body><div id="htmlContent"><script>only()</script></div></body></html>"#
            )
            .is_err()
        );
    }

    #[test]
    fn detects_cloudflare_challenges() {
        assert!(is_challenge_page(
            "<html><head><title>Just a moment...</title></head><body>Enable JavaScript and cookies to continue</body></html>"
        ));
        assert!(is_challenge_page(
            "<html><body>cf-mitigated: challenge</body></html>"
        ));
        assert!(!is_challenge_page(
            "<html><body><li class=\"btm\"><a href=\"/book/\">Book</a></li><script src=\"/cdn-cgi/challenge-platform/scripts/jsd/main.js\"></script></body></html>"
        ));
    }

    #[test]
    #[ignore = "requires network access to NovelHall"]
    fn live_popular_search_novel_and_chapter() {
        let source = NovelHall;

        let popular = match source.popular(1, false) {
            Ok(popular) => popular,
            Err(error) if error.contains("Cloudflare") || error.contains("HTTP 403/429") => {
                eprintln!(
                    "Novel Hall challenged the native HTTP client; parser checks are offline only: {error}"
                );
                return;
            }
            Err(error) => panic!("popular list failed: {error}"),
        };
        assert!(popular.len() > 50);
        assert!(popular.iter().all(|item| !item.name.is_empty()));

        let search = source.search("counterfeit", 1).expect("search results");
        assert!(search.iter().any(|item| item.name.contains("Counterfeit")));

        let novel = source.novel("/counterfeit-hero-36631/").expect("novel");
        assert_eq!(novel.name, "Counterfeit Hero");
        assert!(
            novel
                .author
                .as_deref()
                .is_some_and(|author| !author.is_empty())
        );
        assert!(novel.chapters.len() > 1_000);

        let first = &novel.chapters[0];
        let text = source.chapter(&first.path).expect("chapter text");
        assert!(text.len() > 500);
        assert!(!text.contains("<br"));
    }
}
