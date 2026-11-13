//! A tiny native Taishan source plugin. It is also the fixture the plugin tests use.
//!
//! Run it with a JSON request on stdin, e.g.
//! `echo '{"action":"popular","page":1}' | taishan-source-demo`.

use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, SourcePage, serve};

struct Demo;

const NOVELS: &[(&str, &str, &str)] = &[
    ("The Lantern Keepers", "lantern", "Nia Vale"),
    ("Signal & Static", "signal", "Ivo Marchetti"),
    ("A Court of Salt", "salt", "Ren Okafor"),
];

fn chapters(slug: &str) -> Vec<ChapterItem> {
    (1..=4)
        .map(|n| ChapterItem {
            name: format!("Chapter {n}"),
            path: format!("/{slug}/{n}"),
            chapter_number: Some(n as f32),
            release_time: None,
            page: None,
            scanlator: None,
        })
        .collect()
}

fn title(slug: &str) -> &'static str {
    NOVELS
        .iter()
        .find(|(_, s, _)| *s == slug)
        .map(|(t, _, _)| *t)
        .unwrap_or("Demo novel")
}

impl Source for Demo {
    fn popular(&self, page: u32, _latest: bool) -> Result<Vec<NovelItem>, String> {
        Ok(NOVELS
            .iter()
            .map(|(name, slug, _)| NovelItem {
                name: if page > 1 {
                    format!("{name} · page {page}")
                } else {
                    (*name).to_string()
                },
                path: format!("/{slug}"),
                cover: None,
            })
            .collect())
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        let query = query.to_lowercase();
        Ok(NOVELS
            .iter()
            .filter(|(name, _, author)| {
                name.to_lowercase().contains(&query) || author.to_lowercase().contains(&query)
            })
            .map(|(name, slug, _)| NovelItem {
                name: (*name).to_string(),
                path: format!("/{slug}"),
                cover: None,
            })
            .skip((page.saturating_sub(1) as usize).saturating_mul(10))
            .collect())
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let slug = path.trim_matches('/');
        if !NOVELS.iter().any(|(_, s, _)| *s == slug) {
            return Err(format!("Unknown demo novel {path}"));
        }
        Ok(SourceNovel {
            name: title(slug).to_string(),
            path: path.to_string(),
            cover: None,
            author: NOVELS
                .iter()
                .find(|(_, s, _)| *s == slug)
                .map(|(_, _, a)| (*a).to_string()),
            artist: None,
            status: Some("Ongoing".into()),
            genres: Some("Fantasy, Serial".into()),
            summary: Some(
                "A native Taishan source plugin. It proves the JSON plugin protocol end to end."
                    .into(),
            ),
            total_pages: 0,
            chapters: chapters(slug),
        })
    }

    fn page(&self, _path: &str, _page: &str) -> Result<SourcePage, String> {
        Ok(SourcePage { chapters: vec![] })
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let n = path.rsplit('/').next().unwrap_or("1");
        let slug = path.split('/').nth(1).unwrap_or("lantern");
        Ok(format!(
            "This is chapter {n} of {}. The native plugin host asked the demo source for a chapter, and the demo source answered with plain text. No JavaScript, no Node, no web view: just a Rust process speaking JSON over stdin and stdout.\n\nThe plugin can fetch and parse a real site. This fixture stays offline so tests are deterministic. Progress still uses the same account sync as the bundled serials, so a chapter read here resumes on another device.\n\nA source plugin is a normal Rust binary. It can use any crates it likes, keep its own caches, and fail without taking Taishan down.",
            title(slug)
        ))
    }
}

fn main() {
    serve(&Demo);
}
