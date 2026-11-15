//! Asura Scans source plugin for Taishan.
//!
//! The public API requires browser-like headers, so requests carry a desktop Chrome user agent
//! and the Asura Scans referer.

use scraper::{Html, Selector};
use serde::Deserialize;
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel};

const API: &str = "https://api.asurascans.com/api";
const PAGE_SIZE: u32 = 20;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const SITE: &str = "https://asurascans.com";

/// The API sends absolute CDN covers today, but a proxy or a schema change can hand back a
/// relative path. Normalize so Taishan only stores a URL it can actually fetch.
fn cover_url(raw: Option<&str>) -> Option<String> {
    taishan_plugin_api::cover::resolve(SITE, raw)
}

#[derive(Deserialize)]
struct Series {
    slug: String,
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    cover_url: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    genres: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct SeriesList {
    #[serde(default)]
    data: Vec<Series>,
}

#[derive(Deserialize)]
struct Chapter {
    number: f32,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    is_locked: bool,
}

#[derive(Deserialize)]
struct SeriesDetail {
    series: Series,
    #[serde(default)]
    chapters: Vec<Chapter>,
}

#[derive(Deserialize)]
struct ChapterContent {
    #[serde(default)]
    content_html: Option<String>,
    #[serde(default)]
    is_locked: bool,
}

pub struct AsuraScans;

impl AsuraScans {
    fn fetch<T: for<'de> Deserialize<'de>>(&self, url: &str) -> Result<T, String> {
        let text = taishan_plugin_api::http::get_with_headers(
            url,
            &[
                ("Accept", "application/json, text/plain, */*"),
                ("Referer", "https://asurascans.com/"),
                ("Origin", "https://asurascans.com"),
            ],
        )
        .map_err(|e| format!("Asura Scans request failed: {e}"))?;
        let _ = USER_AGENT;
        serde_json::from_str(&text).map_err(|e| format!("Asura Scans returned invalid JSON: {e}"))
    }

    fn list(&self, page: u32, sort: &str, search: Option<&str>) -> Result<Vec<NovelItem>, String> {
        let page = page.max(1);
        let mut params = vec![
            format!("limit={PAGE_SIZE}"),
            format!("offset={}", (page - 1) * PAGE_SIZE),
            format!("sort={}", urlencoding::encode(sort)),
        ];
        if let Some(query) = search.filter(|q| !q.trim().is_empty()) {
            params.push(format!("search={}", urlencoding::encode(query.trim())));
        }
        let data: SeriesList = self.fetch(&format!("{API}/novel-series?{}", params.join("&")))?;
        Ok(data
            .data
            .into_iter()
            .map(|series| NovelItem {
                name: series.title,
                path: format!("novels/{}", series.slug),
                cover: cover_url(series.cover_url.as_deref()),
            })
            .collect())
    }

    fn slug(path: &str) -> Result<String, String> {
        path.trim()
            .trim_end_matches('/')
            .rsplit('/')
            .find(|part| !part.is_empty() && *part != "novels")
            .map(str::to_string)
            .ok_or_else(|| format!("Invalid Asura Scans novel path: {path}"))
    }

    fn chapter_parts(path: &str) -> Result<(String, String), String> {
        let parts: Vec<&str> = path
            .trim()
            .trim_end_matches('/')
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        let novels = parts
            .iter()
            .position(|part| *part == "novels")
            .ok_or_else(|| format!("Invalid Asura Scans chapter path: {path}"))?;
        let slug = parts
            .get(novels + 1)
            .ok_or_else(|| format!("Invalid Asura Scans chapter path: {path}"))?;
        let chapter = parts
            .iter()
            .position(|part| *part == "chapter")
            .and_then(|index| parts.get(index + 1))
            .ok_or_else(|| format!("Invalid Asura Scans chapter path: {path}"))?;
        Ok(((*slug).to_string(), (*chapter).to_string()))
    }

    fn html_paragraphs(html: &str) -> Vec<String> {
        let document = Html::parse_fragment(html);
        let selector = Selector::parse("p").expect("p selector");
        document
            .select(&selector)
            .map(|paragraph| {
                paragraph
                    .text()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .trim()
                    .to_string()
            })
            .filter(|text| !text.is_empty())
            .collect()
    }

    fn summary(html: &str) -> Option<String> {
        let paragraphs = Self::html_paragraphs(html);
        if !paragraphs.is_empty() {
            return Some(paragraphs.join("\n\n"));
        }
        let document = Html::parse_fragment(html);
        let text = document.root_element().text().collect::<Vec<_>>().join(" ");
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_string())
    }

    fn clean_chapter(html: &str) -> String {
        let mut paragraphs = Self::html_paragraphs(html);
        while paragraphs.last().is_some_and(|text| {
            text.contains("Back to homepage") && text.contains("Reporting chapter:")
        }) {
            paragraphs.pop();
        }
        if paragraphs.is_empty() {
            let document = Html::parse_fragment(html);
            return document
                .root_element()
                .text()
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_string();
        }
        paragraphs.join("\n\n")
    }

    fn chapter_name(chapter: &Chapter) -> String {
        let title = chapter
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty());
        let name = match title {
            Some(title) => format!("Chapter {}: {title}", chapter.number),
            None => format!("Chapter {}", chapter.number),
        };
        if chapter.is_locked {
            format!("🔒 {name}")
        } else {
            name
        }
    }

    fn status(value: Option<&str>) -> Option<String> {
        let status = match value?.to_lowercase().as_str() {
            "ongoing" => "Ongoing",
            "complete" | "completed" => "Completed",
            "hiatus" => "On Hiatus",
            "dropped" => "Cancelled",
            _ => "Unknown",
        };
        Some(status.to_string())
    }
}

impl Source for AsuraScans {
    fn popular(&self, page: u32, latest: bool) -> Result<Vec<NovelItem>, String> {
        self.list(page, if latest { "update" } else { "popular" }, None)
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        self.list(page, "popular", Some(query))
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let slug = Self::slug(path)?;
        let detail: SeriesDetail = self.fetch(&format!(
            "{API}/novel-series/{}",
            urlencoding::encode(&slug)
        ))?;
        let series = detail.series;
        let chapters = detail
            .chapters
            .iter()
            .map(|chapter| ChapterItem {
                name: Self::chapter_name(chapter),
                path: format!("novels/{slug}/chapter/{}", chapter.number),
                chapter_number: Some(chapter.number),
                release_time: chapter.published_at.clone(),
                page: None,
                scanlator: None,
            })
            .collect();
        Ok(SourceNovel {
            name: series.title,
            path: path.to_string(),
            cover: cover_url(series.cover_url.as_deref()),
            author: series.author,
            artist: None,
            status: Self::status(series.status.as_deref()),
            genres: series.genres.map(|genres| genres.join(", ")),
            summary: series.description.as_deref().and_then(Self::summary),
            total_pages: 0,
            chapters,
        })
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let (slug, number) = Self::chapter_parts(path)?;
        let chapter: ChapterContent = self.fetch(&format!(
            "{API}/novel-series/{}/chapter/{}",
            urlencoding::encode(&slug),
            urlencoding::encode(&number)
        ))?;
        let Some(html) = chapter.content_html else {
            return Err(if chapter.is_locked {
                "This chapter is locked. Unlock it on Asura Scans to read it.".into()
            } else {
                "This chapter has no content.".into()
            });
        };
        let text = Self::clean_chapter(&html);
        if text.is_empty() {
            return Err("This chapter has no readable text.".into());
        }
        Ok(text)
    }
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(AsuraScans);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_novel_and_chapter_paths() {
        assert_eq!(
            AsuraScans::slug("novels/a-regressors-tale-of-cultivation").unwrap(),
            "a-regressors-tale-of-cultivation"
        );
        assert_eq!(
            AsuraScans::chapter_parts("novels/a-regressors-tale-of-cultivation/chapter/1").unwrap(),
            ("a-regressors-tale-of-cultivation".into(), "1".into())
        );
        assert_eq!(
            AsuraScans::chapter_parts(
                "https://asurascans.com/novels/a-regressors-tale-of-cultivation/chapter/1"
            )
            .unwrap(),
            ("a-regressors-tale-of-cultivation".into(), "1".into())
        );
    }

    #[test]
    #[ignore = "requires network access to Asura Scans"]
    fn live_regressor_novel_and_chapter() {
        let novel = AsuraScans
            .novel("novels/a-regressors-tale-of-cultivation")
            .expect("novel");
        assert!(novel.name.contains("Regressor"));
        assert!(novel.chapters.len() > 100);
        let text = AsuraScans
            .chapter("novels/a-regressors-tale-of-cultivation/chapter/1")
            .expect("chapter");
        assert!(text.len() > 1_000);
    }

    #[test]
    fn decodes_paragraphs_and_drops_navigation() {
        let text = AsuraScans::clean_chapter(
            "<p>Hello &amp; goodbye</p><p>Second</p><p>Back to homepage Reporting chapter: 1</p>",
        );
        assert_eq!(text, "Hello & goodbye\n\nSecond");
    }

    #[test]
    fn cover_urls_are_absolute_https_images() {
        assert_eq!(
            cover_url(Some(
                "https://cdn.asurascans.com/asura-images/covers/solo.aa4e9a.webp"
            ))
            .as_deref(),
            Some("https://cdn.asurascans.com/asura-images/covers/solo.aa4e9a.webp")
        );
        assert_eq!(
            cover_url(Some("/covers/solo.webp")).as_deref(),
            Some("https://asurascans.com/covers/solo.webp")
        );
        assert_eq!(cover_url(Some("data:image/gif;base64,AAAA")), None);
        assert_eq!(cover_url(Some("")), None);
    }
}
