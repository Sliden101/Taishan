//! Skythewood Translations source plugin for Taishan.
//!
//! Skythewood is a Blogger site. The completed-project index lists the novels, each novel page
//! lists chapters under volume headings, and chapter text lives in the Blogger post body. Blogger
//! wraps almost every line in its own `<div>` and uses `<br>` for blank lines, so chapter
//! extraction walks the DOM and treats block elements as paragraph breaks instead of trusting
//! `<p>` tags.

use std::collections::{HashMap, HashSet};

use scraper::{ElementRef, Html, Selector};
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, cover};

const SITE: &str = "https://skythewood.blogspot.com";
const DONE_URL: &str = "https://skythewood.blogspot.com/p/done.html";

const SKIP_TAGS: &[&str] = &[
    "script", "style", "noscript", "iframe", "svg", "canvas", "form", "input", "button", "select",
    "textarea", "object", "embed", "video", "audio", "template", "ins", "nav",
];

const SKIP_CLASSES: &[&str] = &[
    "blog-pager",
    "post-share-buttons",
    "share-buttons",
    "related-posts",
    "post-nav",
    "nav-links",
];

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
    "header",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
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

/// Elements that introduce a paragraph boundary. `<br>` is a boundary too.
const BREAK_TAGS: &[&str] = &["br", "hr"];

const NAV_LABELS: &[&str] = &[
    "main page",
    "home",
    "projects",
    "done/dropped",
    "next chapter",
    "previous chapter",
    "next post",
    "previous post",
    "older post",
    "newer post",
    "table of contents",
    "contents",
    "chapter list",
    "all chapters",
    "novel page",
    "project page",
    "report chapter",
    "back to homepage",
    "back to home",
    "read more",
    "index",
    "advertisement",
    "advertisements",
    "follow us",
    "join our discord",
    "support us on patreon",
    "donate",
];

const META_KEYS: &[&str] = &[
    "Author",
    "Illustrator",
    "Illustrations",
    "Artist",
    "Publisher",
    "Licensed by",
    "License",
    "Web Novel",
    "Original Title",
    "Original Work",
    "Original",
    "Genres",
    "Genre",
    "Status",
    "Editor",
    "Translator",
    "Chapters",
    "Volume",
    "Type",
    "Format",
];

#[derive(Clone, Debug)]
struct Project {
    name: String,
    names: Vec<String>,
    path: String,
    cover: Option<String>,
}

pub struct Skythewood;

impl Skythewood {
    fn fetch(&self, url: &str) -> Result<String, String> {
        taishan_plugin_api::http::get(url)
            .map_err(|error| format!("Skythewood request failed: {error}"))
    }

    fn projects(&self) -> Result<Vec<Project>, String> {
        let html = self.fetch(DONE_URL)?;
        parse_projects(&html)
    }
}

impl Source for Skythewood {
    fn popular(&self, page: u32, _latest: bool) -> Result<Vec<NovelItem>, String> {
        // The done-projects index is a single Blogger page with no pagination.
        if page > 1 {
            return Ok(Vec::new());
        }
        Ok(self
            .projects()?
            .into_iter()
            .map(|project| NovelItem {
                name: project.name,
                path: project.path,
                cover: project.cover,
            })
            .collect())
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        if page > 1 {
            return Ok(Vec::new());
        }
        let needle = query.trim().to_lowercase();
        Ok(self
            .projects()?
            .into_iter()
            .filter(|project| {
                project
                    .names
                    .iter()
                    .any(|name| name.to_lowercase().contains(&needle))
            })
            .map(|project| NovelItem {
                name: project.name,
                path: project.path,
                cover: project.cover,
            })
            .collect())
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        let path =
            normalize_path(path).ok_or_else(|| format!("Invalid Skythewood path: {path}"))?;
        let html = self.fetch(&page_url(&path))?;
        parse_novel_page(&html, &path)
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        let path =
            normalize_path(path).ok_or_else(|| format!("Invalid Skythewood path: {path}"))?;
        let html = self.fetch(&page_url(&path))?;
        parse_chapter_page(&html)
    }
}

fn page_url(path: &str) -> String {
    format!("{SITE}{path}")
}

/// Turns an absolute Skythewood URL or a site-absolute path into `/<path>`.
///
/// Both `skythewood.blogspot.com` and the old `skythewood.blogspot.sg` host are accepted, as are
/// `http` and `https`; the returned path is host-independent.
fn normalize_path(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    let without_scheme = if let Some(rest) = input.strip_prefix("//") {
        rest
    } else if let Some((scheme, rest)) = input.split_once("://") {
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return None;
        }
        rest
    } else {
        input
    };

    let path = if without_scheme.starts_with('/') {
        without_scheme.to_string()
    } else if let Some((host, rest)) = without_scheme.split_once('/') {
        if !is_skythewood_host(host) {
            return None;
        }
        format!("/{rest}")
    } else {
        return None;
    };

    let path = path
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    if path == "/" || path.is_empty() {
        None
    } else {
        Some(path)
    }
}

/// Adds the fragment to a chapter path so that several chapters hosted in one post stay distinct.
fn chapter_path(href: &str) -> Option<String> {
    let path = normalize_path(href)?;
    let fragment = href
        .split_once('#')
        .map(|(_, fragment)| fragment.trim())
        .filter(|fragment| !fragment.is_empty());
    Some(match fragment {
        Some(fragment) => format!("{path}#{fragment}"),
        None => path,
    })
}

fn is_skythewood_host(host: &str) -> bool {
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    host == "skythewood.blogspot.com"
        || host == "skythewood.blogspot.sg"
        || host.starts_with("skythewood.blogspot.")
}

fn normalize_image(src: &str) -> Option<String> {
    let src = src.trim();
    let lower = src.to_ascii_lowercase();
    // Blogger's transparent spacer and its edit pencil are page furniture, not artwork.
    if lower.contains("blank.gif") || lower.contains("icon18_edit") {
        return None;
    }
    cover::resolve(SITE, Some(src))
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn element_text(element: ElementRef<'_>) -> String {
    collapse(&element.text().collect::<String>())
}

fn first_element<'a>(document: &'a Html, selector: &str) -> Option<ElementRef<'a>> {
    let selector = Selector::parse(selector).ok()?;
    document.select(&selector).next()
}

fn parse_projects(html: &str) -> Result<Vec<Project>, String> {
    let document = Html::parse_document(html);
    let body = first_element(&document, ".post-body")
        .ok_or_else(|| "Skythewood project index has no post body".to_string())?;
    let link_selector = Selector::parse(".post-body > div a").expect("static selector");

    let mut projects: Vec<Project> = Vec::new();
    let mut by_path: HashMap<String, usize> = HashMap::new();
    let mut anchor_ids: HashMap<_, usize> = HashMap::new();

    for anchor in document.select(&link_selector) {
        let Some(href) = anchor.value().attr("href") else {
            continue;
        };
        let Some(path) = normalize_path(href) else {
            continue;
        };
        // The index lists novels under /p/ pages; other site links are navigation or posts.
        if !path.starts_with("/p/") {
            continue;
        }
        let name = element_text(anchor);
        if name.is_empty() {
            continue;
        }
        if let Some(&index) = by_path.get(&path) {
            if !projects[index]
                .names
                .iter()
                .any(|existing| *existing == name)
            {
                projects[index].names.push(name);
            }
        } else {
            by_path.insert(path.clone(), projects.len());
            anchor_ids.insert(anchor.id(), projects.len());
            projects.push(Project {
                name: name.clone(),
                names: vec![name],
                path,
                cover: None,
            });
        }
    }

    // Covers on the index page are images placed immediately before the project links.
    let mut last_cover: Option<String> = None;
    for node in body.descendants() {
        let Some(element) = ElementRef::wrap(node) else {
            continue;
        };
        match element.value().name() {
            "img" => {
                if let Some(src) = element.value().attr("src").and_then(normalize_image) {
                    last_cover = Some(src);
                }
            }
            "a" => {
                if let Some(&index) = anchor_ids.get(&element.id()) {
                    if projects[index].cover.is_none() {
                        // Take the image instead of cloning it: the next project must not inherit
                        // this one's cover when its own entry has no image.
                        projects[index].cover = last_cover.take();
                    }
                }
            }
            _ => {}
        }
    }

    Ok(projects)
}

fn parse_novel_page(html: &str, path: &str) -> Result<SourceNovel, String> {
    let document = Html::parse_document(html);
    let body = first_element(&document, ".post-body")
        .ok_or_else(|| "Skythewood novel page has no post body".to_string())?;

    let name = first_element(&document, ".post-title")
        .map(element_text)
        .filter(|name| !name.is_empty())
        .or_else(|| {
            document
                .select(&Selector::parse("h1").expect("static selector"))
                .next()
                .map(element_text)
                .filter(|name| !name.is_empty())
        })
        .unwrap_or_else(|| "Skythewood Translations".to_string());

    let text = html_to_text(&body.inner_html());
    let lines: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();

    let author = metadata_value(&lines, &["Author"]);
    let artist = metadata_value(&lines, &["Illustrator", "Illustrations", "Artist"]);
    let status = metadata_value(&lines, &["Status"]).and_then(|value| normalize_status(&value));
    let genres = metadata_value(&lines, &["Genres", "Genre"]);
    let summary = summary_from(&lines, &name);
    let cover = first_cover(body);

    Ok(SourceNovel {
        name,
        path: path.to_string(),
        cover,
        author,
        artist,
        status,
        genres,
        summary,
        total_pages: 0,
        chapters: parse_chapters(body, path),
    })
}

fn parse_chapter_page(html: &str) -> Result<String, String> {
    let document = Html::parse_document(html);
    let body = first_element(&document, ".post-body")
        .ok_or_else(|| "Skythewood chapter page has no post body".to_string())?;
    let text = html_to_text(&body.inner_html());
    let cleaned = clean_chapter_text(&text);
    if cleaned.is_empty() {
        return Err("This Skythewood chapter has no readable text.".to_string());
    }
    Ok(cleaned)
}

fn first_cover(body: ElementRef<'_>) -> Option<String> {
    let selector = Selector::parse("img").expect("static selector");
    body.select(&selector).find_map(|image| {
        image
            .value()
            .attr("src")
            .and_then(normalize_image)
            .or_else(|| image.value().attr("data-src").and_then(normalize_image))
    })
}

fn parse_chapters(body: ElementRef<'_>, novel_path: &str) -> Vec<ChapterItem> {
    let mut chapters = Vec::new();
    let mut seen = HashSet::new();
    let mut volume: Option<String> = None;
    let novel_path = novel_path.split('#').next().unwrap_or(novel_path);

    for node in body.descendants() {
        let Some(element) = ElementRef::wrap(node) else {
            continue;
        };
        let tag = element.value().name();

        if is_volume_heading(&element, tag) {
            let text = element_text(element);
            if !text.is_empty() {
                volume = Some(text);
            }
            continue;
        }

        if tag != "a" {
            continue;
        }
        let Some(href) = element.value().attr("href") else {
            continue;
        };
        let Some(path) = chapter_path(href) else {
            continue;
        };
        let base = path.split('#').next().unwrap_or_default();
        if base == novel_path || is_index_page(base) {
            continue;
        }
        let title = element_text(element);
        if title.is_empty() || is_navigation_title(&title) || !seen.insert(path.clone()) {
            continue;
        }
        let name = match &volume {
            Some(volume) => format!("{volume} - {title}"),
            None => title.clone(),
        };
        chapters.push(ChapterItem {
            name,
            path,
            chapter_number: chapter_number(&title),
            release_time: None,
            page: None,
            scanlator: None,
        });
    }

    chapters
}

fn is_volume_heading(element: &ElementRef<'_>, tag: &str) -> bool {
    let is_heading = matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
    let is_bold = matches!(tag, "b" | "strong");
    if !is_heading && !is_bold {
        return false;
    }
    element_text(*element).to_lowercase().starts_with("volume ")
}

fn chapter_number(name: &str) -> Option<f32> {
    let lower = name.to_lowercase();
    if let Some(position) = lower.rfind("chapter") {
        let rest = &name[position + "chapter".len()..];
        let token = rest.trim_start();
        let number: String = token
            .chars()
            .take_while(|character| character.is_ascii_digit() || *character == '.')
            .collect();
        if let Ok(number) = number.parse::<f32>() {
            return Some(number);
        }
    }

    // Some volumes label chapters "1 of 5" or "Post 1 of 6" instead of "Chapter 1".
    let trimmed = name.trim();
    if let Some((first, second)) = trimmed.rsplit_once(" of ") {
        if second.chars().all(|character| character.is_ascii_digit()) {
            let number: String = first
                .chars()
                .rev()
                .take_while(|character| character.is_ascii_digit())
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            if let Ok(number) = number.parse::<f32>() {
                return Some(number);
            }
        }
    }
    None
}

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    let needle_bytes = needle.as_bytes();
    haystack.char_indices().find_map(|(index, _)| {
        let slice = haystack.get(index..index + needle_bytes.len())?;
        slice.eq_ignore_ascii_case(needle).then_some(index)
    })
}

fn metadata_label(line: &str, key: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(offset) = find_ci(&line[from..], key) {
        let start = from + offset;
        let end = start + key.len();
        let boundary = line[..start]
            .chars()
            .next_back()
            .is_none_or(|character| !character.is_alphanumeric());
        if boundary {
            let rest = &line[end..];
            let trimmed = rest.trim_start_matches(|character: char| {
                character == ' ' || character == '\t' || character == '\u{a0}'
            });
            let spaces = rest.len() - trimmed.len();
            if trimmed.starts_with(':') {
                return Some((start, end + spaces + 1));
            }
            if trimmed.starts_with('：') {
                return Some((start, end + spaces + '：'.len_utf8()));
            }
        }
        from = end;
    }
    None
}

fn metadata_position(line: &str) -> Option<&'static str> {
    let mut best: Option<(&'static str, usize)> = None;
    for key in META_KEYS {
        if let Some((start, _)) = metadata_label(line, key) {
            if best.is_none_or(|(_, current)| start < current) {
                best = Some((key, start));
            }
        }
    }
    best.map(|(key, _)| key)
}

fn metadata_value(lines: &[String], keys: &[&str]) -> Option<String> {
    for line in lines {
        for key in keys {
            if let Some((_, value_start)) = metadata_label(line, key) {
                let value = cut_metadata_value(&line[value_start..]);
                if !value.is_empty() {
                    return Some(value);
                }
            }
        }
    }
    None
}

fn cut_metadata_value(rest: &str) -> String {
    let mut end = rest.len();
    for key in META_KEYS {
        if let Some((start, _)) = metadata_label(rest, key) {
            if start > 0 {
                end = end.min(start);
            }
        }
    }
    rest[..end]
        .trim()
        .trim_matches(|character: char| {
            matches!(character, '-' | '|' | ',' | ';' | '/' | '·' | ' ' | '\t')
        })
        .trim()
        .to_string()
}

fn normalize_status(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    let status = if lower.contains("ongoing") {
        "Ongoing"
    } else if lower.contains("complete") {
        "Completed"
    } else if lower.contains("hiatus") {
        "On Hiatus"
    } else if lower.contains("drop") || lower.contains("cancel") || lower.contains("axed") {
        "Cancelled"
    } else {
        let raw = raw.trim();
        if raw.is_empty() {
            return None;
        }
        return Some(raw.to_string());
    };
    Some(status.to_string())
}

fn is_content_marker(line: &str) -> bool {
    let lower = line.trim().to_ascii_lowercase();
    if lower == "contents" || lower.starts_with("volume ") || lower.starts_with("note:") {
        return true;
    }
    [
        "prologue",
        "chapter ",
        "epilogue",
        "afterword",
        "afterwords",
        "illustrations",
        "intermission",
        "side story",
        "extra ",
        "special short",
        "translated character sheet",
        "please click here",
        "advertisement",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

fn is_header_noise(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.starts_with("available on amazon")
        || lower.starts_with("licensed by")
        || lower.starts_with("click here")
        || lower.starts_with("http")
        || (line.starts_with('(') && lower.contains("http"))
}

fn summary_from(lines: &[String], title: &str) -> Option<String> {
    if lines.is_empty() {
        return None;
    }
    let mut start = lines
        .iter()
        .position(|line| metadata_position(line).is_some())
        .map(|position| position + 1)
        .unwrap_or(1);
    while start < lines.len()
        && (metadata_position(&lines[start]).is_some() || is_header_noise(&lines[start]))
    {
        start += 1;
    }

    let mut selected: Vec<String> = Vec::new();
    for line in lines.iter().skip(start) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if is_content_marker(line) {
            break;
        }
        if metadata_position(line).is_some() || is_header_noise(line) {
            continue;
        }
        if line.eq_ignore_ascii_case(title) {
            continue;
        }
        selected.push(line.to_string());
    }

    while selected.last().is_some_and(|line| {
        line.len() < 40
            && !line.ends_with('.')
            && !line.ends_with('!')
            && !line.ends_with('?')
            && !line.ends_with('"')
    }) {
        selected.pop();
    }

    if selected.is_empty() {
        None
    } else {
        Some(selected.join("\n\n"))
    }
}

/// Converts Blogger post HTML into plain paragraphs.
///
/// Every block element and every `<br>` ends a paragraph. Inline markup stays in the same
/// paragraph and whitespace (including the hard wraps Blogger puts inside sentences) is collapsed.
fn html_to_text(html: &str) -> String {
    let fragment = Html::parse_fragment(html);
    let mut walker = TextWalker::default();
    walker.walk(fragment.root_element());
    walker.finish()
}

#[derive(Default)]
struct TextWalker {
    paragraphs: Vec<String>,
    buffer: String,
}

impl TextWalker {
    fn walk(&mut self, element: ElementRef<'_>) {
        let node = element.value();
        let tag = node.name();
        if SKIP_TAGS.contains(&tag) || node.classes().any(|class| SKIP_CLASSES.contains(&class)) {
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
                        self.walk(child);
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
        let paragraph = collapse(&self.buffer);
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

fn is_index_page(path: &str) -> bool {
    matches!(
        path,
        "/p/projects.html"
            | "/p/done.html"
            | "/p/reccomendation.html"
            | "/p/links.html"
            | "/p/blog-page.html"
    )
}

fn is_navigation_title(title: &str) -> bool {
    let lower = title.trim().to_ascii_lowercase();
    lower.starts_with("click here") || NAV_LABELS.contains(&lower.as_str())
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
    let parts: Vec<String> = line
        .split('|')
        .map(|part| part.trim().to_ascii_lowercase())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() > 1 {
        let core = ["main page", "home", "next chapter", "previous chapter"];
        if parts.iter().any(|part| core.contains(&part.as_str()))
            && parts.iter().all(|part| part.len() < 80)
        {
            return true;
        }
    }
    parts.len() > 1 && parts.iter().all(|part| NAV_LABELS.contains(&part.as_str()))
}

fn clean_chapter_text(text: &str) -> String {
    let mut lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !is_nav_line(line))
        .collect();
    while lines.last().is_some_and(|line| is_nav_line(line)) {
        lines.pop();
    }
    lines.join("\n\n")
}

#[cfg(target_arch = "wasm32")]
taishan_plugin_api::wasm_plugin!(Skythewood);

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = r#"
        <html><body>
          <div class="post-body entry-content">
            <a href="http://skythewood.blogspot.sg/p/projects.html">Click here for Current Projects</a>
            <div>
              <div class="separator"><img src="https://example.com/alpha.jpg" /></div>
              <div><a href="http://skythewood.blogspot.sg/p/alpha.html">Alpha Story</a></div>
              <div><a href="http://skythewood.blogspot.sg/p/alpha.html">アルファ</a></div>
            </div>
            <div>
              <div class="separator">
                <a href="https://blogger.googleusercontent.com/x"><img src="//example.com/beta.jpg" /></a>
              </div>
              <div><a href="https://skythewood.blogspot.com/p/beta.html">Beta Story</a></div>
            </div>
            <div>
              <div><a href="http://skythewood.blogspot.sg/p/gamma.html">Gamma Story</a></div>
            </div>
            <div><a href="http://skythewoodtl.com/">Elsewhere</a></div>
          </div>
        </body></html>
    "#;

    const NOVEL: &str = r#"
        <html><head><title>Test Novel</title></head><body>
          <h3 class="post-title entry-title">Test Novel</h3>
          <div class="post-body entry-content">
            <h2><div>Test Novel: A Subtitle</div></h2>
            <div>Author: A. Writer</div>
            <div>Illustrator: B. Artist</div>
            <div>Publisher: Example Press</div>
            <div>A synopsis paragraph that explains the story in enough detail to read.</div>
            <div>Contents</div>
            <div class="separator">
              <a href="https://blogger.googleusercontent.com/x">
                <img src="https://example.com/cover.jpg" />
              </a>
            </div>
            <h3>Volume 1: Start</h3>
            <div><a href="http://skythewood.blogspot.sg/2020/01/one.html">Prologue</a></div>
            <div><a href="http://skythewood.blogspot.sg/2020/01/two.html">Chapter 1</a></div>
            <div><a href="http://skythewood.blogspot.sg/2020/01/two.html">Chapter 1</a></div>
            <h3>Volume 2: End</h3>
            <div><a href="https://skythewood.blogspot.com/2020/02/three.html">Chapter 1</a></div>
            <div><a href="https://skythewood.blogspot.com/p/chapter-page.html">Extra Chapter</a></div>
            <div><a href="https://skythewood.blogspot.com/p/projects.html">Projects</a></div>
          </div>
        </body></html>
    "#;

    const CHAPTER: &str = r#"
        <html><body>
          <div class="post-body entry-content">
            <div class="separator"><img src="cover.jpg" /></div>
            <div>Translator: Someone</div>
            <div>First paragraph with <b>bold</b> text &amp; entities.</div>
            <div><br /></div>
            <div>Second paragraph<br />wrapped line</div>
            <style>.hidden { display: none }</style>
            <script>alert('no')</script>
            <nav>Home Projects</nav>
            <span><a href="https://skythewood.blogspot.com/">Main Page</a>&nbsp;| <a href="https://skythewood.blogspot.com/next">Next Chapter</a></span>
            <div>Previous Chapter | Main Page | Project Complete</div>
            <div>Volume 7 (1/2) | Main Page</div>
            <div>Third paragraph</div>
            <div>|</div>
          </div>
        </body></html>
    "#;

    #[test]
    fn normalizes_page_paths() {
        assert_eq!(
            normalize_path("https://skythewood.blogspot.com/p/alpha.html").unwrap(),
            "/p/alpha.html"
        );
        assert_eq!(
            normalize_path("http://skythewood.blogspot.sg/2020/01/one.html?x=1#top").unwrap(),
            "/2020/01/one.html"
        );
        assert_eq!(
            normalize_path("//skythewood.blogspot.com/p/beta.html").unwrap(),
            "/p/beta.html"
        );
        assert_eq!(normalize_path("/p/gamma.html").unwrap(), "/p/gamma.html");
        assert!(normalize_path("https://example.com/p/alpha.html").is_none());
        assert!(normalize_path("https://skythewood.blogspot.com/").is_none());
        assert!(normalize_path("").is_none());
    }

    #[test]
    fn parses_project_index_with_covers_and_names() {
        let projects = parse_projects(INDEX).expect("index");
        assert_eq!(projects.len(), 3);

        assert_eq!(projects[0].name, "Alpha Story");
        assert_eq!(projects[0].path, "/p/alpha.html");
        assert_eq!(projects[0].names, vec!["Alpha Story", "アルファ"]);
        assert_eq!(
            projects[0].cover.as_deref(),
            Some("https://example.com/alpha.jpg")
        );

        assert_eq!(projects[1].name, "Beta Story");
        assert_eq!(projects[1].path, "/p/beta.html");
        assert_eq!(
            projects[1].cover.as_deref(),
            Some("https://example.com/beta.jpg")
        );

        // A text-only entry must not inherit the previous project's cover.
        assert_eq!(projects[2].name, "Gamma Story");
        assert_eq!(projects[2].cover, None);
    }

    #[test]
    fn parses_novel_metadata_summary_and_volume_chapters() {
        let novel = parse_novel_page(NOVEL, "/p/test-novel.html").expect("novel");
        assert_eq!(novel.name, "Test Novel");
        assert_eq!(novel.path, "/p/test-novel.html");
        assert_eq!(novel.author.as_deref(), Some("A. Writer"));
        assert_eq!(novel.artist.as_deref(), Some("B. Artist"));
        assert_eq!(
            novel.cover.as_deref(),
            Some("https://example.com/cover.jpg")
        );
        assert_eq!(
            novel.summary.as_deref(),
            Some("A synopsis paragraph that explains the story in enough detail to read.")
        );
        assert!(novel.genres.is_none());
        assert!(novel.status.is_none());

        let chapters: Vec<(&str, &str, Option<f32>)> = novel
            .chapters
            .iter()
            .map(|chapter| {
                (
                    chapter.name.as_str(),
                    chapter.path.as_str(),
                    chapter.chapter_number,
                )
            })
            .collect();
        assert_eq!(
            chapters,
            vec![
                ("Volume 1: Start - Prologue", "/2020/01/one.html", None),
                (
                    "Volume 1: Start - Chapter 1",
                    "/2020/01/two.html",
                    Some(1.0)
                ),
                (
                    "Volume 2: End - Chapter 1",
                    "/2020/02/three.html",
                    Some(1.0)
                ),
                (
                    "Volume 2: End - Extra Chapter",
                    "/p/chapter-page.html",
                    None
                ),
            ]
        );
    }

    #[test]
    fn extracts_metadata_from_a_single_line() {
        let lines = vec![
            "Title (原生)".to_string(),
            "Author : A Writer  Illustrator : B Artist  Publisher : C Press".to_string(),
            "Status: Ongoing".to_string(),
            "Translator: Later Credit".to_string(),
        ];
        assert_eq!(
            metadata_value(&lines, &["Author"]).as_deref(),
            Some("A Writer")
        );
        assert_eq!(
            metadata_value(&lines, &["Illustrator", "Artist"]).as_deref(),
            Some("B Artist")
        );
        assert_eq!(
            normalize_status("Ongoing (Web Novel)").as_deref(),
            Some("Ongoing")
        );
    }

    #[test]
    fn parses_chapter_paragraphs_and_drops_navigation() {
        let text = parse_chapter_page(CHAPTER).expect("chapter");
        assert_eq!(
            text,
            "Translator: Someone\n\n\
             First paragraph with bold text & entities.\n\n\
             Second paragraph\n\n\
             wrapped line\n\n\
             Third paragraph"
        );
        assert!(!text.contains("alert"));
        assert!(!text.contains("display: none"));
        assert!(!text.contains("Next Chapter"));
    }

    #[test]
    fn keeps_chapter_fragments_distinct() {
        let href = "http://skythewood.blogspot.sg/2016/12/YJ15.html#YS_V1_afterwords";
        assert_eq!(
            chapter_path(href).unwrap(),
            "/2016/12/YJ15.html#YS_V1_afterwords"
        );
        assert_eq!(normalize_path(href).unwrap(), "/2016/12/YJ15.html");
    }

    #[test]
    fn parses_blogger_line_labels() {
        assert_eq!(chapter_number("Chapter 12: Homecoming"), Some(12.0));
        assert_eq!(
            chapter_number("Prologue & Chapter 1 & Intermission"),
            Some(1.0)
        );
        assert_eq!(chapter_number("1 of 5"), Some(1.0));
        assert_eq!(chapter_number("Post 3 of 6"), Some(3.0));
        assert_eq!(chapter_number("Prologue"), None);
        assert_eq!(chapter_number("Afterword"), None);
    }

    #[test]
    #[ignore = "requires network access to Skythewood"]
    fn live_popular_novel_and_chapter() {
        let popular = Skythewood.popular(1, false).expect("popular");
        assert!(popular.len() > 20);

        let gate = popular
            .iter()
            .find(|novel| novel.path.contains("gate-thus-jsdf-fought-there"))
            .expect("Gate project");
        assert!(gate.cover.is_some());

        let novel = Skythewood.novel(&gate.path).expect("novel");
        assert!(novel.name.contains("Gate"));
        assert!(novel.author.is_some());
        assert!(novel.chapters.len() > 50);

        let text = Skythewood
            .chapter(&novel.chapters[0].path)
            .expect("chapter");
        assert!(text.len() > 1_000);
    }
}
