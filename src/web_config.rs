//! Runtime configuration supplied by the static page before the wasm app starts.
//!
//! The page sets `window.TAISHAN_CONFIG = { syncUrl, indexUrl }`. No secret belongs here.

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
