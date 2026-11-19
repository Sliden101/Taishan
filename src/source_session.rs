//! Source content requests: popular, search, story, page, and chapter. Catalog and install jobs
//! stay in `State`; this module owns the source view and one latest-wins content conduit.

use std::path::PathBuf;

use rune::{Latest, TextEdit, Waker};
use serde::de::DeserializeOwned;
use serde_json::Value;
use taishan_plugin_api::{
    ChapterItem, NovelItem, Request as PluginRequest, SourceNovel, SourcePage,
};

use crate::plugins::{InstalledPlugin, PluginHost};
use crate::{Screen, SourceNovelView, SourceReaderView, source_key};

pub(crate) struct SourceSession {
    pub(crate) plugin: Option<InstalledPlugin>,
    pub(crate) browse: Vec<NovelItem>,
    pub(crate) query: TextEdit,
    pub(crate) chapter_query: TextEdit,
    pub(crate) page: u32,
    pub(crate) latest: bool,
    pub(crate) loading: bool,
    pub(crate) error: Option<String>,
    pub(crate) novel: Option<SourceNovelView>,
    pub(crate) reader: Option<SourceReaderView>,
    pub(crate) origin: Option<Screen>,
    dir: PathBuf,
    content: Latest<ContentReply>,
}

pub(crate) enum Ask {
    Popular,
    Search,
    Novel { plugin_id: String, path: String },
    Page(u32),
    Chapter(usize),
}

pub(crate) enum Landed {
    View,
    Novel,
    Page,
    Chapter {
        key: String,
        index: usize,
        count: usize,
    },
}

enum ContentReply {
    Browse(Vec<NovelItem>),
    Novel {
        plugin_id: String,
        path: String,
        novel: SourceNovel,
    },
    Page {
        key: String,
        page: u32,
        chapters: Vec<ChapterItem>,
    },
    Chapter {
        key: String,
        index: usize,
        title: String,
        text: String,
    },
    Failed(String),
}

impl SourceSession {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self {
            plugin: None,
            browse: Vec::new(),
            query: TextEdit::new(""),
            chapter_query: TextEdit::new(""),
            page: 1,
            latest: false,
            loading: false,
            error: None,
            novel: None,
            reader: None,
            origin: None,
            dir,
            content: Latest::default(),
        }
    }

    pub(crate) fn set_waker(&self, waker: Waker) {
        self.content.set_waker(waker);
    }

    pub(crate) fn cancel(&mut self) {
        self.content.cancel();
        self.loading = false;
    }

    pub(crate) fn ask(&mut self, ask: Ask) {
        match ask {
            Ask::Popular => self.ask_popular(),
            Ask::Search => {
                if self.query.text.trim().is_empty() {
                    self.page = 1;
                    self.ask_popular();
                } else {
                    self.ask_search();
                }
            }
            Ask::Novel { plugin_id, path } => self.ask_novel(plugin_id, path),
            Ask::Page(page) => self.ask_page(page),
            Ask::Chapter(index) => self.ask_chapter(index),
        }
    }

    fn ask_popular(&mut self) {
        let Some(plugin) = self.plugin.as_ref() else {
            return;
        };
        let id = plugin.id.clone();
        let page = self.page.max(1);
        let latest = self.latest;
        let dir = self.dir.clone();
        self.loading = true;
        self.error = None;
        self.content
            .request((dir, id, page, latest), |(dir, id, page, latest)| {
                let host = PluginHost::new(dir);
                match host.call(&id, &PluginRequest::Popular { page, latest }) {
                    Ok(value) => match decode(value, "source answer") {
                        Ok(novels) => ContentReply::Browse(novels),
                        Err(e) => ContentReply::Failed(e),
                    },
                    Err(e) => ContentReply::Failed(e),
                }
            });
    }

    fn ask_search(&mut self) {
        let Some(plugin) = self.plugin.as_ref() else {
            return;
        };
        let id = plugin.id.clone();
        let query = self.query.text.trim().to_string();
        let page = self.page.max(1);
        let dir = self.dir.clone();
        self.loading = true;
        self.error = None;
        self.content
            .request((dir, id, query, page), |(dir, id, query, page)| {
                let host = PluginHost::new(dir);
                match host.call(&id, &PluginRequest::Search { query, page }) {
                    Ok(value) => match decode(value, "source answer") {
                        Ok(novels) => ContentReply::Browse(novels),
                        Err(e) => ContentReply::Failed(e),
                    },
                    Err(e) => ContentReply::Failed(e),
                }
            });
    }

    fn ask_novel(&mut self, plugin_id: String, path: String) {
        let dir = self.dir.clone();
        let reply_path = path.clone();
        self.loading = true;
        self.error = None;
        self.content.request(
            (dir, plugin_id, path, reply_path),
            |(dir, plugin_id, path, reply_path)| {
                let host = PluginHost::new(dir);
                match host.call(&plugin_id, &PluginRequest::Novel { path }) {
                    Ok(value) => match decode::<SourceNovel>(value, "story from source") {
                        Ok(novel) => ContentReply::Novel {
                            plugin_id,
                            path: reply_path,
                            novel,
                        },
                        Err(e) => ContentReply::Failed(e),
                    },
                    Err(e) => ContentReply::Failed(e),
                }
            },
        );
    }

    fn ask_page(&mut self, page: u32) {
        let Some(novel) = self.novel.as_ref() else {
            return;
        };
        let Some(plugin) = self.plugin.as_ref() else {
            return;
        };
        let id = plugin.id.clone();
        let path = novel.meta.path.clone();
        let key = novel.key.clone();
        let page_id = page.to_string();
        let dir = self.dir.clone();
        self.page = page;
        self.loading = true;
        self.error = None;
        self.content.request(
            (dir, id, path, key, page_id, page),
            |(dir, id, path, key, page_id, page)| {
                let host = PluginHost::new(dir);
                match host.call(&id, &PluginRequest::Page { path, page_id }) {
                    Ok(value) => match decode::<SourcePage>(value, "chapter page") {
                        Ok(page_reply) => ContentReply::Page {
                            key,
                            page,
                            chapters: page_reply.chapters,
                        },
                        Err(e) => ContentReply::Failed(e),
                    },
                    Err(e) => ContentReply::Failed(e),
                }
            },
        );
    }

    fn ask_chapter(&mut self, index: usize) {
        let Some(novel) = self.novel.as_ref() else {
            return;
        };
        let Some(plugin) = self.plugin.as_ref() else {
            return;
        };
        let Some(chapter) = novel.chapters.get(index) else {
            return;
        };
        let id = plugin.id.clone();
        let path = chapter.path.clone();
        let key = novel.key.clone();
        let title = chapter.name.clone();
        let dir = self.dir.clone();
        self.loading = true;
        self.error = None;
        self.content.request(
            (dir, id, path, key, index, title),
            |(dir, id, path, key, index, title)| {
                let host = PluginHost::new(dir);
                match host.call(&id, &PluginRequest::Chapter { path }) {
                    Ok(value) => match decode::<String>(value, "chapter from source") {
                        Ok(text) => ContentReply::Chapter {
                            key,
                            index,
                            title,
                            text,
                        },
                        Err(e) => ContentReply::Failed(e),
                    },
                    Err(e) => ContentReply::Failed(e),
                }
            },
        );
    }

    pub(crate) fn landed(&mut self) -> Option<Landed> {
        let reply = self.content.take()?;
        self.loading = false;
        Some(self.fold(reply))
    }

    fn fold(&mut self, reply: ContentReply) -> Landed {
        match reply {
            ContentReply::Browse(novels) => self.apply_browse(novels),
            ContentReply::Novel {
                plugin_id,
                path,
                mut novel,
            } => {
                novel.cover = crate::covers::sanitize_cover(novel.cover.as_deref());
                let key = source_key(&plugin_id, &path);
                let total_pages = novel.total_pages.max(1);
                let chapters = novel.chapters.clone();
                self.novel = Some(SourceNovelView {
                    meta: novel,
                    chapters,
                    page: 1,
                    total_pages,
                    key,
                    plugin_id,
                });
                self.page = 1;
                self.error = None;
                Landed::Novel
            }
            ContentReply::Page {
                key,
                page,
                chapters,
            } => {
                let Some(novel) = self.novel.as_mut() else {
                    return Landed::View;
                };
                if novel.key != key {
                    return Landed::View;
                }
                novel.chapters = chapters;
                novel.page = page;
                self.page = page;
                self.error = None;
                Landed::Page
            }
            ContentReply::Chapter {
                key,
                index,
                title,
                text,
            } => {
                let Some(novel) = self.novel.as_ref() else {
                    return Landed::View;
                };
                if novel.key != key {
                    return Landed::View;
                }
                let key = novel.key.clone();
                let count = novel.chapters.len().max(1);
                self.reader = Some(SourceReaderView::from_text(
                    key.clone(),
                    novel.meta.name.clone(),
                    index,
                    title,
                    &text,
                ));
                self.error = None;
                Landed::Chapter { key, index, count }
            }
            ContentReply::Failed(error) => {
                self.error = Some(error);
                Landed::View
            }
        }
    }

    #[cfg(test)]
    fn deliver(&mut self, reply: ContentReply) -> Landed {
        self.loading = false;
        self.fold(reply)
    }

    fn apply_browse(&mut self, mut novels: Vec<NovelItem>) -> Landed {
        for novel in &mut novels {
            novel.cover = crate::covers::sanitize_cover(novel.cover.as_deref());
        }
        self.browse = novels;
        self.error = None;
        Landed::View
    }

    #[cfg(test)]
    pub(crate) fn deliver_browse(&mut self, novels: Vec<NovelItem>) {
        self.apply_browse(novels);
    }
}

fn decode<T: DeserializeOwned>(value: Value, what: &str) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| format!("Invalid {what}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session_with_story() -> SourceSession {
        let mut session = SourceSession::new(std::env::temp_dir());
        session.novel = Some(SourceNovelView {
            meta: SourceNovel {
                name: "Story B".into(),
                path: "/b".into(),
                ..SourceNovel::default()
            },
            chapters: vec![ChapterItem {
                name: "B1".into(),
                path: "/b/1".into(),
                ..ChapterItem::default()
            }],
            page: 1,
            total_pages: 1,
            key: "story-b".into(),
            plugin_id: "fixture".into(),
        });
        session
    }

    #[test]
    fn a_page_reply_for_another_story_is_ignored() {
        let mut session = session_with_story();
        let landed = session.deliver(ContentReply::Page {
            key: "story-a".into(),
            page: 2,
            chapters: vec![ChapterItem {
                name: "A1".into(),
                path: "/a/1".into(),
                ..ChapterItem::default()
            }],
        });
        assert!(matches!(landed, Landed::View));
        assert_eq!(session.novel.as_ref().unwrap().chapters.len(), 1);
        assert_eq!(session.page, 1);
    }

    #[test]
    fn a_chapter_reply_for_another_story_is_ignored() {
        let mut session = session_with_story();
        let landed = session.deliver(ContentReply::Chapter {
            key: "story-a".into(),
            index: 0,
            title: "A1".into(),
            text: "wrong story".into(),
        });
        assert!(matches!(landed, Landed::View));
        assert!(session.reader.is_none());
    }

    #[test]
    fn a_chapter_reply_for_the_current_story_opens_it() {
        let mut session = session_with_story();
        let landed = session.deliver(ContentReply::Chapter {
            key: "story-b".into(),
            index: 0,
            title: "B1".into(),
            text: "right story".into(),
        });
        assert!(matches!(landed, Landed::Chapter { .. }));
        assert_eq!(session.reader.as_ref().unwrap().paragraph(0), "right story");
    }
}
