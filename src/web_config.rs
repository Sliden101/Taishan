//! Runtime configuration supplied by the static page before the wasm app starts.
//!
//! The page sets `window.TAISHAN_CONFIG = { syncUrl, indexUrl }`. No secret belongs here.

#[cfg(any(test, debug_assertions))]
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;

fn value(key: &str) -> Option<String> {
    let window = web_sys::window()?;
    let config = js_sys::Reflect::get(&window, &JsValue::from_str("TAISHAN_CONFIG")).ok()?;
    if config.is_undefined() || config.is_null() {
        return None;
    }
    let value = js_sys::Reflect::get(&config, &JsValue::from_str(key)).ok()?;
    value
        .as_string()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn sync_url() -> Option<String> {
    value("syncUrl")
}

pub fn index_url() -> Option<String> {
    value("indexUrl")
}

/// A same-origin Worker URL that fetches a cover with the source's headers and returns it with
/// CORS. Rune's browser image loader cannot attach an Authorization header or bypass a source
/// host's CORS policy, so remote covers go through the proxy.
pub fn cover_proxy_url(source: &str, url: &str) -> Option<String> {
    let base = sync_url()?;
    let mut proxy = url::Url::parse(&format!("{}/api/cover", base.trim_end_matches('/'))).ok()?;
    proxy
        .query_pairs_mut()
        .append_pair("source", source)
        .append_pair("url", url);
    Some(proxy.to_string())
}

/// Dev-only harness hook: record the main wasm heap around a sign-in attempt.
#[cfg(any(test, debug_assertions))]
pub fn mark_auth(phase: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Ok(perf) = js_sys::Reflect::get(&window, &JsValue::from_str("__taishanPerf")) else {
        return;
    };
    let Ok(mark) = js_sys::Reflect::get(&perf, &JsValue::from_str("markAuth")) else {
        return;
    };
    if let Ok(mark) = mark.dyn_into::<js_sys::Function>() {
        let _ = mark.call1(&JsValue::NULL, &JsValue::from_str(phase));
    }
}
