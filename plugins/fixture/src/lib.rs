//! Static source used by the browser end-to-end harness.

use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, SourcePage};

#[allow(dead_code)]
struct Fixture;

impl Source for Fixture {
    fn popular(&self, _page: u32, _latest: bool) -> Result<Vec<NovelItem>, String> {
        Ok(vec![
            NovelItem {
                name: "The Browser Road".into(),
                path: "/browser-road".into(),
                cover: None,
            },
            NovelItem {
                name: "Glass Orchard".into(),
                path: "/glass-orchard".into(),
                cover: None,
            },
        ])
    }

    fn search(&self, query: &str, _page: u32) -> Result<Vec<NovelItem>, String> {
        Ok(self
            .popular(1, false)?
            .into_iter()
            .filter(|item| item.name.to_lowercase().contains(&query.to_lowercase()))
            .collect())
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        Ok(SourceNovel {
            name: "The Browser Road".into(),
            path: path.into(),
            author: Some("Mira Vale".into()),
            summary: Some("A story rendered by a WebAssembly source.".into()),
            chapters: (1..=3)
                .map(|index| ChapterItem {
                    name: format!("Chapter {index}"),
                    path: format!("/chapter/{index}"),
                    ..ChapterItem::default()
                })
                .collect(),
            ..SourceNovel::default()
        })
    }

    fn page(&self, _path: &str, _page: &str) -> Result<SourcePage, String> {
        Ok(SourcePage::default())
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        Ok(format!(
            "This chapter came from a WebAssembly source.\n\nThe requested path was {path}."
        ))
    }
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(Fixture);
