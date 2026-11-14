//! The native source-plugin protocol for Taishan.
//!
//! A plugin is a small executable. Taishan writes one JSON [`Request`] to its stdin and reads one
//! JSON [`Response`] from stdout. [`serve`] implements that loop for a plugin that implements
//! [`Source`]. Keeping the boundary to JSON means plugins are ordinary Rust programs: no unstable
//! Rust ABI, no shared library loading, and a crash or hang is isolated to the plugin process.

#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const WASM_ABI_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NovelItem {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub cover: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChapterItem {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub chapter_number: Option<f32>,
    #[serde(default)]
    pub release_time: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub scanlator: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SourceNovel {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub genres: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    /// Non-zero when the chapter list is split into pages. `chapters` then holds page 1.
    #[serde(default)]
    pub total_pages: u32,
    #[serde(default)]
    pub chapters: Vec<ChapterItem>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SourcePage {
    #[serde(default)]
    pub chapters: Vec<ChapterItem>,
}

/// One plugin call. Serde tags it as `{"action":"popular","page":1,...}`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Request {
    Popular {
        #[serde(default = "first_page")]
        page: u32,
        #[serde(default)]
        latest: bool,
    },
    Search {
        query: String,
        #[serde(default = "first_page")]
        page: u32,
    },
    Novel {
        path: String,
    },
    Page {
        path: String,
        #[serde(default = "first_page_string")]
        page_id: String,
    },
    Chapter {
        path: String,
    },
}

fn first_page() -> u32 {
    1
}

fn first_page_string() -> String {
    "1".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    #[serde(default)]
    pub data: Value,
    #[serde(default)]
    pub error: Option<String>,
}

impl Response {
    pub fn ok(data: impl Serialize) -> Response {
        Response {
            ok: true,
            data: serde_json::to_value(data).unwrap_or(Value::Null),
            error: None,
        }
    }

    pub fn error(message: impl Into<String>) -> Response {
        Response {
            ok: false,
            data: Value::Null,
            error: Some(message.into()),
        }
    }
}

/// What a source plugin implements. `page` has a default so most sources do not need it.
pub trait Source {
    fn popular(&self, page: u32, latest: bool) -> Result<Vec<NovelItem>, String>;
    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String>;
    fn novel(&self, path: &str) -> Result<SourceNovel, String>;
    fn page(&self, _path: &str, _page: &str) -> Result<SourcePage, String> {
        Err("This source has no chapter pagination".into())
    }
    fn chapter(&self, path: &str) -> Result<String, String>;
}

/// Read one request, dispatch it to `source`, write one response. Call this from `main`.
#[cfg(not(target_arch = "wasm32"))]
pub fn serve(source: &impl Source) -> ! {
    let response = match read_request() {
        Ok(request) => dispatch(source, request),
        Err(e) => Response::error(e),
    };
    let text = serde_json::to_string(&response).unwrap_or_else(|e| {
        format!("{{\"ok\":false,\"data\":null,\"error\":\"Could not encode response: {e}\"}}")
    });
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
    std::process::exit(if response.ok { 0 } else { 1 });
}

#[cfg(not(target_arch = "wasm32"))]
fn read_request() -> Result<Request, String> {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| format!("Could not read request: {e}"))?;
    serde_json::from_str(&input).map_err(|e| format!("Invalid plugin request: {e}"))
}

pub fn dispatch(source: &dyn Source, request: Request) -> Response {
    let result = match request {
        Request::Popular { page, latest } => source
            .popular(page.max(1), latest)
            .and_then(|items| serde_json::to_value(items).map_err(|e| e.to_string())),
        Request::Search { query, page } => source
            .search(&query, page.max(1))
            .and_then(|items| serde_json::to_value(items).map_err(|e| e.to_string())),
        Request::Novel { path } => source
            .novel(&path)
            .and_then(|novel| serde_json::to_value(novel).map_err(|e| e.to_string())),
        Request::Page { path, page_id } => source
            .page(&path, &page_id)
            .and_then(|page| serde_json::to_value(page).map_err(|e| e.to_string())),
        Request::Chapter { path } => source.chapter(&path).map(|text| Value::String(text)),
    };
    match result {
        Ok(data) => Response {
            ok: true,
            data,
            error: None,
        },
        Err(e) => Response::error(e),
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm;
#[cfg(target_arch = "wasm32")]
pub use wasm::*;

pub mod http {
    /// Fetch one URL as text. Native uses its own HTTP client; the browser host routes through
    /// the Taishan fetch proxy. Browser headers are deployment-configured in the proxy.
    pub fn get(url: &str) -> Result<String, String> {
        get_with_headers(url, &[])
    }

    pub fn get_with_headers(url: &str, headers: &[(&str, &str)]) -> Result<String, String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let agent = ureq::AgentBuilder::new()
                .timeout(std::time::Duration::from_secs(20))
                .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
                .build();
            let mut request = agent
                .get(url)
                .set("Accept", "application/json, text/plain, */*");
            for (key, value) in headers {
                request = request.set(key, value);
            }
            let response = request
                .call()
                .map_err(|e| format!("Source request failed: {e}"))?;
            response
                .into_string()
                .map_err(|e| format!("Source returned an unreadable answer: {e}"))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = headers;
            crate::wasm::http_get(url)
        }
    }
}
