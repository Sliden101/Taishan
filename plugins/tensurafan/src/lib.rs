//! Tensurafan source plugin for Taishan.
//!
//! The site is a static GitHub Pages build of one fan translation. Every call starts from
//! `volumes.json`; each volume is a single HTML file whose first few kilobytes hold the table of
//! contents. Metadata reads only that prefix with a byte range, while a chapter read downloads the
//! whole volume and cuts out the requested section.
//!
//! Chapter paths are `/read/<volume-id>#<anchor>`, for example `/read/v6#chapter-5`. The anchor is
//! the id the site puts on the section's title card and in the table of contents.

use std::collections::HashSet;

use scraper::{Html, Node, Selector};
use serde::Deserialize;
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, cover};

const SITE: &str = "https://tensurafan.github.io";
const NOVEL_NAME: &str = "That Time I Got Reincarnated as a Slime";
/// Every volume's table of contents fits well inside this prefix; the rest is chapter text.
const TOC_BYTES: usize = 24_000;
const TOC_SELECTOR: &str = "p.toc-chapter a.hlink, p.toc-chapter-space a.hlink";
const CREDITS_SELECTOR: &str = "p.credits-entry, p.credits-entry-space";
const BLOCK_SELECTOR: &str = "p, h1, h2, h3, h4, h5, h6, blockquote, pre, li";
/// Site scaffolding that must never leak into a chapter body.
const STRIPPED_TAGS: &[&str] = &["script", "style", "noscript", "nav", "header", "footer"];

#[derive(Clone, Debug, Deserialize)]
struct Volume {
    id: String,
    name: String,
    path: String,
    #[serde(default)]
    progress: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Section {
    anchor: String,
    title: String,
}

pub struct Tensurafan;

impl Tensurafan {
    fn get(url: &str, headers: &[(&str, &str)]) -> Result<String, String> {
        taishan_plugin_api::http::get_with_headers(url, headers)
            .map_err(|e| format!("Tensurafan request for {url} failed: {e}"))
    }

    fn volume_list() -> Result<Vec<Volume>, String> {
        let text = Self::get(&format!("{SITE}/ln/volumes.json"), &[])?;
        serde_json::from_str(&text)
            .map_err(|e| format!("Tensurafan volume list is not valid JSON: {e}"))
    }

    /// The site lists its in-progress volume with the previous volume's file, so keep only the
    /// first entry for each file.
    fn unique_volumes(listed: Vec<Volume>) -> Vec<Volume> {
        let mut seen = HashSet::new();
        listed
            .into_iter()
            .filter(|volume| seen.insert(volume.path.clone()))
            .collect()
    }

    /// Fetch a volume's table of contents. The range keeps the download small on hosts that
    /// honour it; any host that ignores it still returns a parseable prefix of the same document.
    fn volume_head(volume: &Volume) -> Result<String, String> {
        Self::get(
            &format!("{SITE}{}", volume.path),
            &[("Range", "bytes=0-23999")],
        )
    }

    fn toc_sections(html: &str) -> Vec<Section> {
        let document = Html::parse_fragment(&apply_terms(html));
        let selector = Selector::parse(TOC_SELECTOR).expect("toc selector");
        document
            .select(&selector)
            .filter_map(|link| {
                let anchor = link.value().attr("href")?.trim_start_matches('#').trim();
                let title = collapse_ws(&link.text().collect::<String>());
                (!anchor.is_empty() && !title.is_empty()).then(|| Section {
                    anchor: anchor.to_string(),
                    title,
                })
            })
            .collect()
    }

    fn credits(head: &str) -> (Option<String>, Option<String>) {
        let document = Html::parse_fragment(head);
        let selector = Selector::parse(CREDITS_SELECTOR).expect("credits selector");
        let mut author = None;
        let mut artist = None;
        for entry in document.select(&selector) {
            let text = collapse_ws(&entry.text().collect::<String>());
            if let Some(value) = text.strip_prefix("Author:") {
                author = Some(value.trim().to_string()).filter(|v| !v.is_empty());
            }
            if let Some(value) = text.strip_prefix("Illustration:") {
                artist = Some(value.trim().to_string()).filter(|v| !v.is_empty());
            }
        }
        (author, artist)
    }

    fn first_cover(head: &str) -> Option<String> {
        let document = Html::parse_fragment(head);
        let selector = Selector::parse("img[src]").expect("image selector");
        document.select(&selector).find_map(|image| {
            let src = image.value().attr("src")?;
            // Unfilled template expressions are not usable URLs.
            if src.contains('{') {
                return None;
            }
            cover_url(src)
        })
    }

    fn novel_item() -> Result<NovelItem, String> {
        let volumes = Self::unique_volumes(Self::volume_list()?);
        let cover = match volumes.first() {
            Some(volume) => Self::first_cover(&Self::volume_head(volume)?),
            None => None,
        };
        Ok(NovelItem {
            name: NOVEL_NAME.to_string(),
            path: "/".to_string(),
            cover,
        })
    }

    /// Splits `/read/<volume>#<anchor>` into its two parts.
    fn chapter_parts(path: &str) -> Result<(String, String), String> {
        let original = path.trim();
        let path = original.strip_prefix(SITE).unwrap_or(original);
        let path = path.trim_start_matches('/');
        let rest = path
            .strip_prefix("read/")
            .ok_or_else(|| format!("Invalid Tensurafan chapter path: {original}"))?;
        let (volume, anchor) = rest
            .split_once('#')
            .ok_or_else(|| format!("Invalid Tensurafan chapter path: {original}"))?;
        let volume = volume.trim_matches('/');
        let anchor = anchor.trim();
        if volume.is_empty() || anchor.is_empty() {
            return Err(format!("Invalid Tensurafan chapter path: {original}"));
        }
        Ok((volume.to_string(), anchor.to_string()))
    }

    /// Byte offset of the element carrying `id="<anchor>"`, including a wrapping `<div>` when the
    /// id sits on an image inside one.
    fn section_start(html: &str, anchor: &str) -> Option<usize> {
        let needle = format!("id=\"{anchor}\"");
        let at = html.find(&needle)?;
        let mut start = html.get(..at)?.rfind('<')?;
        if html[..start].ends_with("<div>") {
            start -= 5;
        }
        Some(start)
    }
}

impl Source for Tensurafan {
    fn popular(&self, page: u32, _latest: bool) -> Result<Vec<NovelItem>, String> {
        if page > 1 {
            return Ok(Vec::new());
        }
        Ok(vec![Self::novel_item()?])
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        if page > 1 {
            return Ok(Vec::new());
        }
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let haystack = format!("{NOVEL_NAME} Tensura Tensurafan").to_lowercase();
        let matches = query.split_whitespace().all(|word| haystack.contains(word));
        if matches {
            Ok(vec![Self::novel_item()?])
        } else {
            Ok(Vec::new())
        }
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let listed = Self::volume_list()?;
        // An unfinished volume means the translation itself is still ongoing.
        let status = if listed
            .iter()
            .any(|volume| volume.progress.unwrap_or(100) < 100)
        {
            "Ongoing"
        } else {
            "Completed"
        };
        let volumes = Self::unique_volumes(listed);
        if volumes.is_empty() {
            return Err("Tensurafan returned no volumes".to_string());
        }

        let mut heads = Vec::with_capacity(volumes.len());
        for volume in &volumes {
            heads.push(Self::volume_head(volume)?);
        }

        let (author, artist) = Self::credits(&heads[0]);
        let cover = Self::first_cover(&heads[0]);

        let mut chapters = Vec::new();
        for (volume, head) in volumes.iter().zip(&heads) {
            for section in Self::toc_sections(head) {
                let number = chapters.len() as f32 + 1.0;
                chapters.push(ChapterItem {
                    name: format!("{} - {}", volume.name, section.title),
                    path: format!("/read/{}#{}", volume.id, section.anchor),
                    chapter_number: Some(number),
                    ..Default::default()
                });
            }
        }

        Ok(SourceNovel {
            name: NOVEL_NAME.to_string(),
            path: path.to_string(),
            cover,
            author,
            artist,
            status: Some(status.to_string()),
            genres: None,
            summary: None,
            total_pages: 0,
            chapters,
        })
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let (volume_id, anchor) = Self::chapter_parts(path)?;
        let volume = Self::unique_volumes(Self::volume_list()?)
            .into_iter()
            .find(|volume| volume.id == volume_id)
            .ok_or_else(|| format!("Unknown Tensurafan volume: {volume_id}"))?;

        let html = Self::get(&format!("{SITE}{}", volume.path), &[])?;
        let sections = Self::toc_sections(head_slice(&html, TOC_BYTES));
        let position = sections
            .iter()
            .position(|section| section.anchor == anchor)
            .ok_or_else(|| format!("Section {anchor} is not listed in {}", volume.name))?;
        let start = Self::section_start(&html, &anchor)
            .ok_or_else(|| format!("Section {anchor} has no text in {}", volume.name))?;
        let end = sections
            .get(position + 1)
            .and_then(|next| Self::section_start(&html, &next.anchor));
        let body = match end {
            Some(end) if end > start => &html[start..end],
            _ => &html[start..],
        };

        let text = chapter_text(body);
        if text.is_empty() {
            return Err(format!(
                "Section {anchor} in {} has no readable text",
                volume.name
            ));
        }
        Ok(text)
    }
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(Tensurafan);

/// Largest prefix of `html` of at most `max_bytes` that stops on a character boundary.
fn head_slice(html: &str, max_bytes: usize) -> &str {
    if html.len() <= max_bytes {
        return html;
    }
    let mut end = max_bytes;
    while end > 0 && !html.is_char_boundary(end) {
        end -= 1;
    }
    &html[..end]
}

fn collapse_ws(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Percent-encodes each path segment, leaving the separators intact.
fn encode_path(path: &str) -> String {
    path.split('/')
        .map(|segment| urlencoding::encode(segment).into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Covers are site-relative paths under the volume's illustration folder, and they contain
/// spaces that must stay percent-encoded.
fn cover_url(src: &str) -> Option<String> {
    let src = src.trim();
    // Anything with a scheme (or a protocol-relative address) is already a URL; `cover::resolve`
    // decides whether it is fetchable. Bare path segments need percent-encoding first.
    let first_segment = src.split('/').next().unwrap_or("");
    if src.starts_with("//") || first_segment.contains(':') {
        return cover::resolve(SITE, Some(src));
    }
    let path = if src.starts_with('/') {
        encode_path(src)
    } else {
        format!("/{}", encode_path(src))
    };
    cover::resolve(SITE, Some(&path))
}

/// Index just past the `>` that closes the tag starting at `tag`'s first character.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (index, character) in tag.char_indices() {
        match character {
            '"' | '\'' if quote.is_none() => quote = Some(character),
            character if Some(character) == quote => quote = None,
            '>' if quote.is_none() => return Some(index + 1),
            _ => {}
        }
    }
    None
}

/// Value of attribute `name` in a single opening tag. `None` when the attribute is absent.
fn attr_value(tag: &str, name: &str) -> Option<String> {
    let mut offset = 0;
    while let Some(found) = tag[offset..].find(name) {
        let at = offset + found;
        let before = tag[..at].chars().next_back();
        let after = tag[at + name.len()..].strip_prefix('=').is_some();
        if before.is_some_and(char::is_whitespace) && after {
            let value = tag[at + name.len() + 1..].trim_start();
            let quote = value.chars().next()?;
            if quote == '"' || quote == '\'' {
                let rest = &value[1..];
                return Some(rest[..rest.find(quote)?].to_string());
            }
            let end = value
                .find(|character: char| character.is_whitespace() || character == '>')
                .unwrap_or(value.len());
            return Some(value[..end].to_string());
        }
        offset = at + name.len();
    }
    None
}

fn unescape_entities(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn escape_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Capitalises the first word, or every word, after lower-casing the phrase. Mirrors the site's
/// own `capitalCase` helper.
fn capital_case(phrase: &str, every_word: bool) -> String {
    phrase
        .to_lowercase()
        .split(' ')
        .enumerate()
        .map(|(index, word)| {
            if word.is_empty() || (index > 0 && !every_word) {
                return word.to_string();
            }
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => first.to_uppercase().chain(characters).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The site writes every name as a `<span data-term>` holding a template expression. Replace the
/// span with the site's default wording for that term, honouring the case the template asks for.
fn render_term(key: &str, expression: &str) -> String {
    let text = if expression.contains(".toLowerCase()") {
        key.to_lowercase()
    } else if expression.contains("capitalCase(") && expression.contains(", true)") {
        capital_case(key, true)
    } else if expression.contains("capitalCase(") {
        capital_case(key, false)
    } else {
        key.to_string()
    };
    escape_text(&text)
}

fn apply_terms(html: &str) -> String {
    const OPEN: &str = "<span class=\"clickable ";
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0;
    while cursor < html.len() {
        let Some(found) = html[cursor..].find(OPEN) else {
            break;
        };
        let span_start = cursor + found;
        let Some(open_end) = tag_end(&html[span_start..]).map(|len| span_start + len) else {
            break;
        };
        let Some(key) = attr_value(&html[span_start..open_end], "data-term") else {
            out.push_str(&html[cursor..open_end]);
            cursor = open_end;
            continue;
        };
        let Some(close_found) = html[open_end..].find("</span>") else {
            break;
        };
        let close_start = open_end + close_found;
        out.push_str(&html[cursor..span_start]);
        out.push_str(&render_term(
            &unescape_entities(&key),
            &html[open_end..close_start],
        ));
        cursor = close_start + "</span>".len();
    }
    out.push_str(&html[cursor..]);
    out
}

/// The footnote icon keeps its text in an attribute and shows it on tap.
fn inline_footnotes(html: &str) -> String {
    const MARKER: &str = "data-hover-text=\"";
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0;
    while let Some(found) = html[cursor..].find(MARKER) {
        let marker = cursor + found;
        let Some(span_start) = html[..marker].rfind("<span") else {
            break;
        };
        if span_start < cursor {
            let keep = marker + MARKER.len();
            out.push_str(&html[cursor..keep]);
            cursor = keep;
            continue;
        }
        let Some(open_end) = tag_end(&html[span_start..]).map(|len| span_start + len) else {
            break;
        };
        let Some(note) = attr_value(&html[span_start..open_end], "data-hover-text") else {
            out.push_str(&html[cursor..open_end]);
            cursor = open_end;
            continue;
        };
        let Some(close_found) = html[open_end..].find("</span></span>") else {
            break;
        };
        let close_end = open_end + close_found + "</span></span>".len();
        out.push_str(&html[cursor..span_start]);
        out.push('[');
        out.push_str(&escape_text(&unescape_entities(&note)));
        out.push(']');
        cursor = close_end;
    }
    out.push_str(&html[cursor..]);
    out
}

/// Scene breaks are an ornament image; keep the break as a plain marker paragraph.
fn scene_break_markers(html: &str) -> String {
    const OPEN: &str = "<div class=\"scenebreak\"";
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0;
    while let Some(found) = html[cursor..].find(OPEN) {
        let start = cursor + found;
        let Some(tag_len) = tag_end(&html[start..]) else {
            break;
        };
        let Some(close_found) = html[start + tag_len..].find("</div>") else {
            break;
        };
        out.push_str(&html[cursor..start]);
        out.push_str("<p class=\"scene-break\"></p>");
        cursor = start + tag_len + close_found + "</div>".len();
    }
    out.push_str(&html[cursor..]);
    out
}

/// Remove whole `<tag>…</tag>` blocks, including their contents.
fn strip_tag_blocks(html: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0;
    while let Some(found) = html[cursor..].find(&open) {
        let start = cursor + found;
        let continues = html[start + open.len()..]
            .chars()
            .next()
            .is_some_and(|character| {
                character.is_whitespace() || character == '>' || character == '/'
            });
        if !continues {
            let keep = start + open.len();
            out.push_str(&html[cursor..keep]);
            cursor = keep;
            continue;
        }
        let Some(close_found) = html[start..].find(&close) else {
            out.push_str(&html[cursor..start]);
            return out;
        };
        out.push_str(&html[cursor..start]);
        cursor = start + close_found + close.len();
    }
    out.push_str(&html[cursor..]);
    out
}

/// Turns one chapter's HTML into plain text, one paragraph per blank-line-separated block.
fn chapter_text(body: &str) -> String {
    let with_terms = apply_terms(body);
    let with_notes = inline_footnotes(&with_terms);
    let with_breaks = scene_break_markers(&with_notes);
    let mut cleaned = with_breaks;
    for tag in STRIPPED_TAGS {
        cleaned = strip_tag_blocks(&cleaned, tag);
    }

    let document = Html::parse_fragment(&cleaned);
    let selector = Selector::parse(BLOCK_SELECTOR).expect("block selector");
    let mut paragraphs = Vec::new();
    for element in document.select(&selector) {
        let classes: Vec<&str> = element
            .value()
            .attr("class")
            .unwrap_or_default()
            .split_whitespace()
            .collect();
        if classes.contains(&"scene-break") {
            paragraphs.push("***".to_string());
            continue;
        }
        if classes.contains(&"pagebreak") {
            continue;
        }
        let text = collapse_ws(&element.text().collect::<String>());
        if !text.is_empty() {
            paragraphs.push(text);
        }
    }
    if paragraphs.is_empty() {
        let mut stack: Vec<_> = document.tree.root().children().collect();
        let mut fallback = String::new();
        while let Some(node) = stack.pop() {
            match node.value() {
                Node::Text(text) => fallback.push_str(text),
                Node::Element(element) => {
                    if !STRIPPED_TAGS.contains(&element.name()) {
                        stack.extend(node.children().collect::<Vec<_>>().into_iter().rev());
                    }
                }
                _ => {}
            }
        }
        let text = collapse_ws(&fallback);
        if !text.is_empty() {
            paragraphs.push(text);
        }
    }
    paragraphs.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chapter_paths() {
        assert_eq!(
            Tensurafan::chapter_parts("/read/v6#chapter-5").unwrap(),
            ("v6".to_string(), "chapter-5".to_string())
        );
        assert_eq!(
            Tensurafan::chapter_parts("read/v8_5#line-1").unwrap(),
            ("v8_5".to_string(), "line-1".to_string())
        );
        assert_eq!(
            Tensurafan::chapter_parts("https://tensurafan.github.io/read/v6#prologue").unwrap(),
            ("v6".to_string(), "prologue".to_string())
        );
        assert!(Tensurafan::chapter_parts("/read/v6").is_err());
        assert!(Tensurafan::chapter_parts("/read/v6#").is_err());
        assert!(Tensurafan::chapter_parts("/read/#chapter-1").is_err());
        assert!(Tensurafan::chapter_parts("/ln/v6.html").is_err());
    }

    #[test]
    fn renders_term_spans() {
        let html = concat!(
            r#"<p id="line_1">"#,
            r#"<span class="clickable {:x:}|{y}|" data-term="Western Holy Church" onclick="this.app.selectNameEventHandler(event)">{:this.app.allTermsChosen[this.parentNode.dataset.term]:}|{allTermsChosen[this.parentNode.dataset.term]}|</span> and "#,
            r#"<span class="clickable {:x:}|{y}|" data-term="Demon Lord" onclick="select(event)">{:this.app.allTermsChosen[this.parentNode.dataset.term].toLowerCase():}|{allTermsChosen[this.parentNode.dataset.term]}|</span>, "#,
            r#"<span class="clickable {:x:}|{y}|" data-term="demon lord" onclick="select(event)">{:this.app.capitalCase(this.app.allTermsChosen[this.parentNode.dataset.term], false):}|{allTermsChosen[this.parentNode.dataset.term]}|</span>, "#,
            r#"<span class="clickable {:x:}|{y}|" data-term="holy church" onclick="select(event)">{:this.app.capitalCase(this.app.allTermsChosen[this.parentNode.dataset.term], true):}|{allTermsChosen[this.parentNode.dataset.term]}|</span></p>"#,
        );
        assert_eq!(
            apply_terms(html),
            "<p id=\"line_1\">Western Holy Church and demon lord, Demon lord, Holy Church</p>"
        );
    }

    #[test]
    fn term_text_is_unescaped_and_re_escaped() {
        let html = concat!(
            r#"<span class="clickable {:x:}|{y}|" data-term="A &amp; B" onclick="select(event)">"#,
            r#"{:this.app.allTermsChosen[this.parentNode.dataset.term]:}|{allTermsChosen[this.parentNode.dataset.term]}|</span>"#,
        );
        assert_eq!(
            apply_terms(html),
            "A &amp; B",
            "the key is decoded, then escaped back into valid HTML"
        );
    }

    #[test]
    fn parses_table_of_contents() {
        let head = concat!(
            r##"<p class="toc-chapter-space" id="line_14"><a class="hlink" href="#prologue">Prologue: <span class="clickable {:x:}|{y}|" data-term="majin" onclick="select(event)">{:this.app.capitalCase(this.app.allTermsChosen[this.parentNode.dataset.term], false):}|{allTermsChosen[this.parentNode.dataset.term]}|</span>s’ Conspiracy</a></p>"##,
            r##"<p class="toc-chapter" id="line_15"><a class="hlink" href="#chapter-1">Chapter 1:  Meeting   of Man</a></p>"##,
            r#"<p class="credits-entry" id="line_4">Author: Fuse</p>"#,
        );
        assert_eq!(
            Tensurafan::toc_sections(head),
            vec![
                Section {
                    anchor: "prologue".to_string(),
                    title: "Prologue: Majins’ Conspiracy".to_string(),
                },
                Section {
                    anchor: "chapter-1".to_string(),
                    title: "Chapter 1: Meeting of Man".to_string(),
                },
            ]
        );
    }

    #[test]
    fn finds_section_start_including_title_card_div() {
        let html = concat!(
            r#"<p>toc</p><div><img alt="" class="full" id="chapter-5" src="/x.png"/></div>"#,
            r#"<p>body</p>"#,
        );
        let start = Tensurafan::section_start(html, "chapter-5").expect("start");
        assert!(html[start..].starts_with("<div><img"));
        assert!(Tensurafan::section_start(html, "chapter-6").is_none());
    }

    #[test]
    fn finds_section_start_after_multibyte_text() {
        let html = "’<div><img id=\"a\" src=\"/x.png\"/></div>";
        let start = Tensurafan::section_start(html, "a").expect("start");
        assert_eq!(&html[start..], "<div><img id=\"a\" src=\"/x.png\"/></div>");

        let heading = "<p>text</p><h1 id=\"b\">Heading</h1>";
        let start = Tensurafan::section_start(heading, "b").expect("start");
        assert_eq!(&heading[start..], "<h1 id=\"b\">Heading</h1>");
    }

    #[test]
    fn extracts_chapter_text() {
        let body = concat!(
            r#"<div><img alt="" class="full" id="prologue" src="/ln/sources/Volume 6/title_cards/prologue.png"/></div>"#,
            r#"<p class="pagebreak" id="line_25"></p>"#,
            r#"<h1 class="ch-number">Prologue</h1>"#,
            r#"<h1 class="ch-name">Demon Lord’s Conspiracy</h1>"#,
            r#"<script>var hidden = "no";</script>"#,
            r#"<nav><p>Next volume</p></nav>"#,
            r#"<p id="line_26">“I-I’m dying here, <em>seriously</em>…”</p>"#,
            r#"<div class="scenebreak"><img alt="Soft scene break." src="/ln/sources/Volume 6/figures/softscenebreak.png"/></div>"#,
            r#"<p id="line_27">Doraemon<span class="icon color-primary color-in indent" data-hover-text="Closest reference to the source &amp; more" onclick="this.app.showFootnote(this, this.getAttribute('data-hover-text'), event)"> <span class="footnote clickable indent"></span></span> and answers</p>"#,
            r#"<style>.hidden { display: none; }</style>"#,
        );
        assert_eq!(
            chapter_text(body),
            concat!(
                "Prologue\n\n",
                "Demon Lord’s Conspiracy\n\n",
                "“I-I’m dying here, seriously…”\n\n",
                "***\n\n",
                "Doraemon[Closest reference to the source & more] and answers",
            )
        );
    }

    #[test]
    fn falls_back_to_document_text_without_blocks() {
        assert_eq!(chapter_text("  bare   text  "), "bare text");
        assert_eq!(
            chapter_text("<script>ignore()</script><div>kept</div>"),
            "kept"
        );
    }

    #[test]
    fn resolves_cover_urls() {
        let head = concat!(
            r#"<div><img alt="" class="full" src="/ln/sources/Volume 6/illustrations/cover.png"/></div>"#,
        );
        assert_eq!(
            Tensurafan::first_cover(head).as_deref(),
            Some("https://tensurafan.github.io/ln/sources/Volume%206/illustrations/cover.png")
        );
        let templated = concat!(
            r#"<img src="{: t.color ? 'a' : 'b' :}|{x}|"/>"#,
            r#"<img src="/ln/sources/Volume 7/illustrations/cover.png"/>"#,
        );
        assert_eq!(
            Tensurafan::first_cover(templated).as_deref(),
            Some("https://tensurafan.github.io/ln/sources/Volume%207/illustrations/cover.png")
        );
        assert!(Tensurafan::first_cover("<p>no images</p>").is_none());
        assert!(Tensurafan::first_cover(r#"<img src="data:image/gif;base64,AAAA">"#).is_none());
        assert_eq!(
            Tensurafan::first_cover(r#"<img src="http://tensurafan.github.io/x.png">"#).as_deref(),
            Some("https://tensurafan.github.io/x.png")
        );
    }

    #[test]
    fn reads_credits() {
        let head = concat!(
            r#"<p class="credits-entry-space" id="line_4">Author: Fuse</p>"#,
            r#"<p class="credits-entry" id="line_5">Illustration: Mitz Vah</p>"#,
            r#"<p class="credits-entry" id="line_6">Translation: DasRay</p>"#,
            r#"<p class="credits-entry" id="line_7">Editors: Voxel, Sierra</p>"#,
        );
        assert_eq!(
            Tensurafan::credits(head),
            (Some("Fuse".to_string()), Some("Mitz Vah".to_string()))
        );
    }

    #[test]
    fn deduplicates_volumes_by_file() {
        let listed = vec![
            Volume {
                id: "v20".to_string(),
                name: "Volume 20".to_string(),
                path: "/ln/v20.html".to_string(),
                progress: Some(100),
            },
            Volume {
                id: "v21".to_string(),
                name: "Volume 21".to_string(),
                path: "/ln/v20.html".to_string(),
                progress: Some(20),
            },
            Volume {
                id: "b1".to_string(),
                name: "Booklets".to_string(),
                path: "/ln/b1.html".to_string(),
                progress: None,
            },
        ];
        let ids: Vec<String> = Tensurafan::unique_volumes(listed)
            .into_iter()
            .map(|volume| volume.id)
            .collect();
        assert_eq!(ids, vec!["v20".to_string(), "b1".to_string()]);
    }

    #[test]
    fn truncates_heads_on_character_boundaries() {
        let text = "aé日";
        assert_eq!(head_slice(text, 0), "");
        assert_eq!(head_slice(text, 1), "a");
        assert_eq!(head_slice(text, 2), "a", "2 is inside é");
        assert_eq!(head_slice(text, 3), "aé");
        assert_eq!(head_slice(text, 100), text);
    }

    #[test]
    #[ignore = "requires network access to tensurafan.github.io"]
    fn live_novel_and_chapter() {
        let popular = Tensurafan.popular(1, false).expect("popular");
        assert_eq!(popular.len(), 1);
        assert_eq!(popular[0].name, NOVEL_NAME);
        assert!(
            popular[0]
                .cover
                .as_deref()
                .unwrap_or_default()
                .starts_with(SITE)
        );

        assert!(Tensurafan.search("slime tensura", 1).expect("search").len() == 1);
        assert!(
            Tensurafan
                .search("xenoblade", 1)
                .expect("search")
                .is_empty()
        );

        let novel = Tensurafan.novel("/").expect("novel");
        assert_eq!(novel.name, NOVEL_NAME);
        assert_eq!(novel.author.as_deref(), Some("Fuse"));
        assert_eq!(novel.artist.as_deref(), Some("Mitz Vah"));
        assert_eq!(novel.status.as_deref(), Some("Ongoing"));
        assert!(novel.chapters.len() > 100);
        assert!(novel.chapters[0].path.starts_with("/read/"));
        assert!(novel.chapters[0].path.contains('#'));
        assert_eq!(novel.chapters[0].chapter_number, Some(1.0));

        let text = Tensurafan
            .chapter(&novel.chapters[0].path)
            .expect("chapter");
        assert!(text.len() > 10_000, "chapter text was {} bytes", text.len());
        assert!(text.contains("Laplace"));
        assert!(!text.contains("data-term"));
        assert!(!text.contains("toc-chapter"));
    }
}
