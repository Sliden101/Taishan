//! Scribble Hub source plugin for Taishan.
//!
//! Scribble Hub is a WordPress site. Series live under `series/<id>/<slug>/` and chapters under
//! `read/<id>-<slug>/chapter/<chapter-id>/`. The full table of contents is a normal page request
//! with `?toc=-1`, so no POST or pagination loop is needed.
//!
//! Cloudflare protects `read/` pages aggressively. When a request is challenged the plugin
//! returns a descriptive error instead of an empty chapter.

use scraper::{ElementRef, Html, Selector};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, cover};

const SITE: &str = "https://www.scribblehub.com/";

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
    (
        "sec-ch-ua",
        "\"Chromium\";v=\"131\", \"Not_A Brand\";v=\"24\"",
    ),
    ("sec-ch-ua-mobile", "?0"),
    ("sec-ch-ua-platform", "\"Linux\""),
];

pub struct ScribbleHub;

impl ScribbleHub {
    fn fetch(url: &str) -> Result<String, String> {
        Self::fetch_with_referer(url, SITE)
    }

    fn fetch_with_referer(url: &str, referer: &str) -> Result<String, String> {
        let mut headers = HEADERS.to_vec();
        headers.push(("Referer", referer));
        let body =
            taishan_plugin_api::http::get_with_headers(url, &headers).map_err(request_error)?;
        ensure_not_challenge(&body)?;
        Ok(body)
    }

    fn parse_novels(html: &str) -> Vec<NovelItem> {
        let document = Html::parse_document(html);
        let boxes = selector(".search_main_box");
        let links = selector(".search_title a");
        let images = selector(".search_img img");

        let mut novels = Vec::new();
        for entry in document.select(&boxes) {
            let Some(link) = entry.select(&links).next() else {
                continue;
            };
            let Some(href) = link.value().attr("href") else {
                continue;
            };
            let path = relative_url(href);
            if path.is_empty() {
                continue;
            }
            let cover = entry.select(&images).next().and_then(cover_src);
            novels.push(NovelItem {
                name: text_of(link),
                path,
                cover,
            });
        }
        novels
    }

    fn parse_toc(html: &str) -> Vec<ChapterItem> {
        let document = Html::parse_document(html);
        let entries = selector(".toc_w");
        let links = selector("a.toc_a");
        let dates = selector(".fic_date_pub");

        let mut chapters = Vec::new();
        for entry in document.select(&entries) {
            let Some(link) = entry.select(&links).next() else {
                continue;
            };
            let Some(href) = link.value().attr("href") else {
                continue;
            };
            if href.trim().is_empty() {
                continue;
            }
            let release_time = entry
                .select(&dates)
                .next()
                .and_then(|date| {
                    date.value()
                        .attr("title")
                        .map(str::to_string)
                        .filter(|title| !title.trim().is_empty())
                        .or_else(|| Some(text_of(date)))
                })
                .and_then(|value| parse_release_time(&value));
            let chapter_number = entry
                .value()
                .attr("order")
                .and_then(|order| order.trim().parse::<f32>().ok());
            chapters.push(ChapterItem {
                name: text_of(link),
                path: relative_url(href),
                chapter_number,
                release_time,
                page: None,
                scanlator: None,
            });
        }

        // The full table of contents can repeat a chapter when a series is re-published.
        let mut seen = HashSet::new();
        chapters.retain(|chapter| seen.insert(chapter.path.clone()));
        chapters
    }

    fn parse_novel_html(path: &str, html: &str) -> SourceNovel {
        let document = Html::parse_document(html);
        let name = document
            .select(&selector(".fic_title"))
            .next()
            .map(text_of)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Untitled".to_string());
        let cover = document
            .select(&selector(".fic_image img"))
            .next()
            .and_then(cover_src);
        let summary = document
            .select(&selector(".wi_fic_desc"))
            .next()
            .map(summary_text)
            .filter(|summary| !summary.is_empty());
        let author = document
            .select(&selector(".auth_name_fic"))
            .next()
            .map(text_of)
            .filter(|author| !author.is_empty());
        let genres: Vec<String> = document
            .select(&selector(".fic_genre"))
            .map(text_of)
            .filter(|genre| !genre.is_empty())
            .collect();
        let genres = (!genres.is_empty()).then(|| genres.join(", "));

        SourceNovel {
            name,
            path: path.to_string(),
            cover,
            author,
            artist: None,
            status: status_of(&document),
            genres,
            summary,
            total_pages: 0,
            chapters: Vec::new(),
        }
    }

    fn chapters_from(page_html: &str, toc_html: Option<&str>) -> Vec<ChapterItem> {
        let page_chapters = Self::parse_toc(page_html);
        let toc_chapters = toc_html.map(Self::parse_toc).unwrap_or_default();
        // The series page only lists the newest chapters, so prefer the full table of contents
        // whenever it produced more entries.
        let mut chapters = if toc_chapters.len() > page_chapters.len() {
            toc_chapters
        } else {
            page_chapters
        };
        chapters.sort_by(|a, b| {
            a.chapter_number
                .unwrap_or(0.0)
                .total_cmp(&b.chapter_number.unwrap_or(0.0))
        });
        chapters
    }
}

impl Source for ScribbleHub {
    fn popular(&self, page: u32, latest: bool) -> Result<Vec<NovelItem>, String> {
        let page = page.max(1);
        let url = if latest {
            format!("{SITE}latest-series/?pg={page}")
        } else {
            format!("{SITE}series-finder/?sf=1&sort=pageviews&order=desc&pg={page}")
        };
        let html = Self::fetch(&url)?;
        Ok(Self::parse_novels(&html))
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        let html = Self::fetch(&search_url(query, page))?;
        Ok(Self::parse_novels(&html))
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let url = absolute_url(path);
        let html = Self::fetch(&url)?;
        let toc_url = toc_url(&url);
        let toc_html = Self::fetch_with_referer(&toc_url, &url).ok();

        let mut novel = Self::parse_novel_html(path, &html);
        novel.chapters = Self::chapters_from(&html, toc_html.as_deref());
        if novel.name == "Untitled" && novel.chapters.is_empty() {
            return Err(format!(
                "Scribble Hub did not return a series page for {path}"
            ));
        }
        Ok(novel)
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let url = absolute_url(path);
        let html = Self::fetch_with_referer(&url, SITE)?;
        let text = clean_chapter(&html);
        if text.is_empty() {
            return Err(if html.contains("chp_raw") {
                "This Scribble Hub chapter has no readable text.".into()
            } else {
                "Scribble Hub did not return chapter content; the chapter may require a login or a browser challenge.".into()
            });
        }
        Ok(text)
    }
}

fn request_error(error: String) -> String {
    if error.contains("403") || error.contains("429") {
        format!(
            "Scribble Hub blocked the request (Cloudflare challenge or rate limit). Open the site in a browser and retry: {error}"
        )
    } else {
        format!("Scribble Hub request failed: {error}")
    }
}

fn ensure_not_challenge(body: &str) -> Result<(), String> {
    if body.contains("Just a moment...")
        || body.contains("Attention Required! | Cloudflare")
        || body.contains("cf-browser-verification")
    {
        return Err(
            "Scribble Hub returned a Cloudflare challenge instead of the page. Open the site in a browser and retry."
                .into(),
        );
    }
    Ok(())
}

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("valid selector")
}

fn normalize_space(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text_of(element: ElementRef<'_>) -> String {
    normalize_space(&element.text().collect::<String>())
}

/// Visible text of an element with `script`, `style`, and `nav` subtrees removed.
fn visible_text(element: ElementRef<'_>) -> String {
    let mut text = String::new();
    for node in element.descendants() {
        let Some(value) = node.value().as_text() else {
            continue;
        };
        let mut skip = false;
        let mut parent = node.parent();
        while let Some(current) = parent {
            if let Some(element) = current.value().as_element() {
                if matches!(element.name(), "script" | "style" | "nav") {
                    skip = true;
                    break;
                }
            }
            if current.id() == element.id() {
                break;
            }
            parent = current.parent();
        }
        if !skip {
            text.push_str(value);
            text.push(' ');
        }
    }
    normalize_space(&text)
}

fn summary_text(element: ElementRef<'_>) -> String {
    let paragraphs: Vec<String> = element
        .select(&selector("p"))
        .map(text_of)
        .filter(|paragraph| !paragraph.is_empty())
        .collect();
    if paragraphs.is_empty() {
        visible_text(element)
    } else {
        paragraphs.join("\n\n")
    }
}

fn clean_chapter(html: &str) -> String {
    let document = Html::parse_document(html);
    let Some(content) = document.select(&selector("div.chp_raw")).next() else {
        return String::new();
    };
    let paragraphs: Vec<String> = content
        .select(&selector("p"))
        .map(text_of)
        .filter(|paragraph| !paragraph.is_empty())
        .collect();
    if paragraphs.is_empty() {
        visible_text(content)
    } else {
        paragraphs.join("\n\n")
    }
}

fn status_of(document: &Html) -> Option<String> {
    let icon = document.select(&selector("i.status")).next()?;
    let mut current = icon.parent();
    let label = loop {
        let node = current?;
        if let Some(element) = ElementRef::wrap(node) {
            if element.value().name() == "li" {
                break text_of(element);
            }
        }
        current = node.parent();
    };
    Some(
        if label.contains("Ongoing") {
            "Ongoing"
        } else if label.contains("Hiatus") {
            "On Hiatus"
        } else if label.contains("Completed") {
            "Completed"
        } else {
            "Unknown"
        }
        .to_string(),
    )
}

fn relative_url(url: &str) -> String {
    let url = url.trim();
    for prefix in [
        "https://www.scribblehub.com/",
        "http://www.scribblehub.com/",
        "https://scribblehub.com/",
        "http://scribblehub.com/",
        "//www.scribblehub.com/",
    ] {
        if let Some(rest) = url.strip_prefix(prefix) {
            return rest.to_string();
        }
    }
    url.trim_start_matches('/').to_string()
}

fn absolute_url(path: &str) -> String {
    let path = path.trim();
    if path.starts_with("http://") || path.starts_with("https://") {
        path.to_string()
    } else {
        format!("{SITE}{}", path.trim_start_matches('/'))
    }
}

fn toc_url(url: &str) -> String {
    let base = url.split('?').next().unwrap_or(url);
    format!("{base}?toc=-1")
}

fn search_url(query: &str, page: u32) -> String {
    let page = page.max(1);
    format!(
        "{SITE}series-finder/?sf=1&sh={}&pg={page}",
        urlencoding::encode(query.trim())
    )
}

/// Scribble Hub serves covers from its CDN, but a lazy-load placeholder or a relative path must
/// never be stored as artwork.
fn cover_src(image: ElementRef<'_>) -> Option<String> {
    let value = image.value();
    let raw = value
        .attr("data-src")
        .or_else(|| value.attr("src"))
        .map(str::trim)
        .filter(|src| !src.is_empty());
    cover::resolve(SITE, raw)
}

fn parse_release_time(raw: &str) -> Option<String> {
    let text = normalize_space(raw);
    if text.is_empty() {
        return None;
    }
    relative_iso(&text).or_else(|| absolute_iso(&text))
}

fn relative_iso(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let rest = lower.strip_suffix("ago")?.trim();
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
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(iso_from_unix(now - amount * seconds))
}

fn absolute_iso(text: &str) -> Option<String> {
    let cleaned = text.replace(',', " ");
    let parts: Vec<&str> = cleaned.split_whitespace().collect();
    if !(3..=5).contains(&parts.len()) {
        return None;
    }
    let month = month_number(parts[0])?;
    let day: u32 = parts[1].parse().ok()?;
    let year: i64 = parts[2].parse().ok()?;
    if !(1..=31).contains(&day) {
        return None;
    }

    let mut hour = 0u32;
    let mut minute = 0u32;
    let mut meridiem = None;
    if let Some(time) = parts.get(3) {
        let mut pieces = time.split(':');
        let parsed_hour: u32 = pieces.next()?.parse().ok()?;
        let parsed_minute: u32 = pieces.next().unwrap_or("0").parse().ok()?;
        if parsed_hour > 23 || parsed_minute > 59 {
            return None;
        }
        hour = parsed_hour;
        minute = parsed_minute;
        if let Some(value) = parts.get(4) {
            meridiem = Some(value.to_ascii_lowercase());
        }
    }
    if let Some(meridiem) = meridiem.as_deref() {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour %= 12;
        match meridiem {
            "pm" => hour += 12,
            "am" => {}
            _ => return None,
        }
    }

    let days = days_from_civil(year, month, day);
    Some(iso_from_unix(
        days * 86_400 + hour as i64 * 3_600 + minute as i64 * 60,
    ))
}

fn month_number(token: &str) -> Option<u32> {
    let prefix: String = token.chars().take(3).flat_map(char::to_lowercase).collect();
    Some(match prefix.as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    })
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = (i64::from(month) + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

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
    (
        if month <= 2 { year + 1 } else { year },
        month as u32,
        day as u32,
    )
}

fn iso_from_unix(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let remainder = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = remainder / 3_600;
    let minute = (remainder % 3_600) / 60;
    let second = remainder % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.000Z")
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(ScribbleHub);

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH_HTML: &str = r#"
        <div class="error_msg_profile sf_results">
          <div class="search_main_box">
            <div class="search_img">
              <img src="https://cdn.scribblehub.com/seriesimg/mid/20/mid_413997.jpg" />
            </div>
            <div class="search_body">
              <div class="search_title">
                <a href="https://www.scribblehub.com/series/413997/the-young-master-in-the-shadows/">The Young Master in the Shadows</a>
              </div>
            </div>
          </div>
        </div>
    "#;

    const NOVEL_HTML: &str = r#"
        <!DOCTYPE html>
        <html lang="en-US"><body>
          <div class="novel-container">
            <div class="fic_title" property="name">The Young Master in the Shadows</div>
            <div class="novel-cover">
              <div class="fic_image">
                <img src="https://cdn.scribblehub.com/seriesimg/mid/20/mid_413997.jpg" />
              </div>
            </div>
            <div class="box_fictionpage details">
              <div class="fic_row details">
                <div class="wi_novel_title">Synopsis</div>
                <div class="wi_fic_desc" property="description"><p>He has returned to the past.<br />
                  And this time he will live up to his role.</p><p>Second paragraph.</p></div>
                <div class="wi_novel_title">Genre</div>
                <span class="wi_fic_genre">
                  <span property="genre"><a class="fic_genre" href="/genre/action/">Action</a></span>
                  <span property="genre"><a class="fic_genre" href="/genre/fantasy/"> Fantasy </a></span>
                </span>
              </div>
            </div>
            <ul class="statUser">
              <li><span class="rnd_stats"><i class="fa fa-question status" aria-hidden="true"></i></span>
                <span>Ongoing - Updated <span title="Last updated: Nov 7, 2026 09:25 AM">Nov 7, 2026</span></span></li>
            </ul>
            <div class="author_extra"></div>
            <span property="name"><a href="/profile/72409/"><span class="auth_name_fic">Akaichi</span></a></span>
            <ol class="toc_ol">
              <li title="Bookmark Chapter" class="toc_w" order="2"><a class="toc_a" href="https://www.scribblehub.com/read/413997-the-young-master-in-the-shadows/chapter/200/">Chapter 2 : Second</a><span class="fic_date_pub" title="Nov 2, 2026 01:05 PM">Nov 2, 2026</span></li>
              <li title="Bookmark Chapter" class="toc_w" order="1"><a class="toc_a" href="https://www.scribblehub.com/read/413997-the-young-master-in-the-shadows/chapter/100/"> Chapter 1 : First </a><span class="fic_date_pub">Nov 1, 2026</span></li>
            </ol>
          </div>
        </body></html>
    "#;

    const TOC_HTML: &str = r#"
        <div class="wi_fic_table main"><div class="wi_fic_table toc"><ol class="toc_ol">
          <li title="Bookmark Chapter" class="toc_w" order="3"><a class="toc_a" href="https://www.scribblehub.com/read/413997-the-young-master-in-the-shadows/chapter/300/">Chapter 3 : Third</a><span class="fic_date_pub" title="Nov 3, 2026 09:00 AM">Nov 3, 2026</span></li>
          <li title="Bookmark Chapter" class="toc_w" order="2"><a class="toc_a" href="https://www.scribblehub.com/read/413997-the-young-master-in-the-shadows/chapter/200/">Chapter 2 : Second</a><span class="fic_date_pub" title="Nov 2, 2026 01:05 PM">Nov 2, 2026</span></li>
          <li title="Bookmark Chapter" class="toc_w" order="1"><a class="toc_a" href="https://www.scribblehub.com/read/413997-the-young-master-in-the-shadows/chapter/100/">Chapter 1 : First</a><span class="fic_date_pub" title="Nov 1, 2026 08:00 AM">Nov 1, 2026</span></li>
          <li title="Bookmark Chapter" class="toc_w" order="1"><a class="toc_a" href="https://www.scribblehub.com/read/413997-the-young-master-in-the-shadows/chapter/100/">Chapter 1 : First</a><span class="fic_date_pub" title="Nov 1, 2026 08:00 AM">Nov 1, 2026</span></li>
        </ol></div></div>
    "#;

    const CHAPTER_HTML: &str = r#"
        <!DOCTYPE html>
        <html lang="en-US"><body>
          <nav class="site-nav">Scribble Hub navigation</nav>
          <div class="chp_raw">
            <script>window.tracker();</script>
            <p>First paragraph.</p>
            <p>Second <em>paragraph</em>.</p>
            <style>.hidden { display: none; }</style>
          </div>
        </body></html>
    "#;

    #[test]
    fn normalizes_paths() {
        assert_eq!(
            relative_url(
                "https://www.scribblehub.com/series/413997/the-young-master-in-the-shadows/"
            ),
            "series/413997/the-young-master-in-the-shadows/"
        );
        assert_eq!(
            relative_url("https://scribblehub.com/series/413997/the-young-master-in-the-shadows/"),
            "series/413997/the-young-master-in-the-shadows/"
        );
        assert_eq!(
            relative_url("/read/413997-the-young-master-in-the-shadows/chapter/414024/"),
            "read/413997-the-young-master-in-the-shadows/chapter/414024/"
        );
        assert_eq!(
            absolute_url("read/413997-the-young-master-in-the-shadows/chapter/414024/"),
            "https://www.scribblehub.com/read/413997-the-young-master-in-the-shadows/chapter/414024/"
        );
        assert_eq!(
            absolute_url("/series/413997/the-young-master-in-the-shadows/"),
            "https://www.scribblehub.com/series/413997/the-young-master-in-the-shadows/"
        );
        assert_eq!(
            absolute_url("https://www.scribblehub.com/series/1/example/"),
            "https://www.scribblehub.com/series/1/example/"
        );
    }

    #[test]
    fn builds_urls() {
        assert_eq!(
            search_url("", 1),
            "https://www.scribblehub.com/series-finder/?sf=1&sh=&pg=1"
        );
        assert_eq!(
            search_url("a b", 2),
            "https://www.scribblehub.com/series-finder/?sf=1&sh=a%20b&pg=2"
        );
        assert_eq!(
            search_url("shadow", 0),
            "https://www.scribblehub.com/series-finder/?sf=1&sh=shadow&pg=1"
        );
        assert_eq!(
            toc_url("https://www.scribblehub.com/series/1/example/?toc=2"),
            "https://www.scribblehub.com/series/1/example/?toc=-1"
        );
    }

    #[test]
    fn parses_search_results() {
        let novels = ScribbleHub::parse_novels(SEARCH_HTML);
        assert_eq!(novels.len(), 1);
        assert_eq!(novels[0].name, "The Young Master in the Shadows");
        assert_eq!(
            novels[0].path,
            "series/413997/the-young-master-in-the-shadows/"
        );
        assert_eq!(
            novels[0].cover.as_deref(),
            Some("https://cdn.scribblehub.com/seriesimg/mid/20/mid_413997.jpg")
        );
    }

    #[test]
    fn normalizes_lazy_and_relative_covers() {
        let html = r#"
            <div class="search_main_box">
              <div class="search_img">
                <img src="data:image/gif;base64,AAAA" data-src="/seriesimg/mid/1/cover.jpg" />
              </div>
              <div class="search_title"><a href="/series/1/one/">One</a></div>
            </div>"#;
        let novels = ScribbleHub::parse_novels(html);
        assert_eq!(novels.len(), 1);
        assert_eq!(
            novels[0].cover.as_deref(),
            Some("https://www.scribblehub.com/seriesimg/mid/1/cover.jpg")
        );
    }

    #[test]
    fn parses_novel_metadata_and_page_chapters() {
        let novel = ScribbleHub::parse_novel_html(
            "series/413997/the-young-master-in-the-shadows/",
            NOVEL_HTML,
        );
        assert_eq!(novel.name, "The Young Master in the Shadows");
        assert_eq!(novel.path, "series/413997/the-young-master-in-the-shadows/");
        assert_eq!(
            novel.cover.as_deref(),
            Some("https://cdn.scribblehub.com/seriesimg/mid/20/mid_413997.jpg")
        );
        assert_eq!(novel.author.as_deref(), Some("Akaichi"));
        assert_eq!(novel.status.as_deref(), Some("Ongoing"));
        assert_eq!(novel.genres.as_deref(), Some("Action, Fantasy"));
        assert_eq!(
            novel.summary.as_deref(),
            Some(
                "He has returned to the past. And this time he will live up to his role.\n\nSecond paragraph."
            )
        );

        let chapters = ScribbleHub::chapters_from(NOVEL_HTML, None);
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].name, "Chapter 1 : First");
        assert_eq!(chapters[0].chapter_number, Some(1.0));
        assert_eq!(
            chapters[0].path,
            "read/413997-the-young-master-in-the-shadows/chapter/100/"
        );
        assert_eq!(
            chapters[0].release_time.as_deref(),
            Some("2026-11-01T00:00:00.000Z")
        );
        assert_eq!(chapters[1].chapter_number, Some(2.0));
    }

    #[test]
    fn prefers_the_full_table_of_contents() {
        let chapters = ScribbleHub::chapters_from(NOVEL_HTML, Some(TOC_HTML));
        assert_eq!(chapters.len(), 3);
        assert_eq!(
            chapters
                .iter()
                .map(|chapter| chapter.chapter_number.unwrap_or(0.0))
                .collect::<Vec<_>>(),
            vec![1.0, 2.0, 3.0]
        );
        assert_eq!(
            chapters[2].release_time.as_deref(),
            Some("2026-11-03T09:00:00.000Z")
        );
    }

    #[test]
    fn parses_absolute_release_times() {
        assert_eq!(
            parse_release_time("Nov 7, 2026 09:25 AM").as_deref(),
            Some("2026-11-07T09:25:00.000Z")
        );
        assert_eq!(
            parse_release_time("Nov 7, 2026").as_deref(),
            Some("2026-11-07T00:00:00.000Z")
        );
        assert_eq!(
            parse_release_time("Feb 29, 2024 12:30 PM").as_deref(),
            Some("2024-02-29T12:30:00.000Z")
        );
        assert_eq!(
            parse_release_time("Jan 1, 2024 12:00 AM").as_deref(),
            Some("2024-01-01T00:00:00.000Z")
        );
        assert_eq!(
            parse_release_time("Jan 1, 2024 12:00 PM").as_deref(),
            Some("2024-01-01T12:00:00.000Z")
        );
        assert_eq!(parse_release_time("Smarch 1, 2024"), None);
        assert_eq!(parse_release_time(""), None);
    }

    #[test]
    fn parses_relative_release_times() {
        let release = parse_release_time("2 days ago").expect("relative date");
        assert_eq!(release.len(), 24);
        assert!(release.ends_with('Z'));
        assert!(release.contains('T'));
        assert!(parse_release_time("2 fortnights ago").is_none());
    }

    #[test]
    fn cleans_chapter_html() {
        assert_eq!(
            clean_chapter(CHAPTER_HTML),
            "First paragraph.\n\nSecond paragraph."
        );
        assert_eq!(
            clean_chapter(r#"<div class="chp_raw">No paragraphs<br />here.</div>"#),
            "No paragraphs here."
        );
        assert_eq!(
            clean_chapter(
                r#"<div class="chp_raw">Visible.<script>hidden()</script><style>.hidden{}</style></div>"#
            ),
            "Visible."
        );
        assert_eq!(
            clean_chapter("<html><body><p>Navigation</p></body></html>"),
            ""
        );
    }

    #[test]
    fn detects_cloudflare_challenge_pages() {
        assert!(ensure_not_challenge("<title>Just a moment...</title>").is_err());
        assert!(ensure_not_challenge("<title>Attention Required! | Cloudflare</title>").is_err());
        assert!(ensure_not_challenge("<div class=\"chp_raw\"><p>Text</p></div>").is_ok());
    }

    #[test]
    #[ignore = "requires network access to Scribble Hub"]
    fn live_popular_search_and_novel() {
        let popular = ScribbleHub.popular(1, false).expect("popular novels");
        assert!(!popular.is_empty());
        let latest = ScribbleHub.popular(1, true).expect("latest novels");
        assert!(!latest.is_empty());
        let results = ScribbleHub.search("shadow", 1).expect("search results");
        assert!(!results.is_empty());

        let novel = ScribbleHub.novel(&popular[0].path).expect("novel");
        assert!(!novel.name.is_empty());
        assert!(!novel.chapters.is_empty());
        assert!(novel.chapters.windows(2).all(|pair| {
            pair[0].chapter_number.unwrap_or(0.0) <= pair[1].chapter_number.unwrap_or(0.0)
        }));
    }
}
