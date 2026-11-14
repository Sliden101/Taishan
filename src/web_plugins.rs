//! Browser source host: manifest fetching, wasm installation, and Worker execution.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use base64::Engine;
use serde_json::Value;
use url::Url;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};

use taishan_plugin_api::Request;

use crate::plugins::{
    ABI_VERSION, InstalledPlugin, ManifestResult, PluginMeta, PluginTarget, parse_manifest,
    validate_hosts, validate_id,
};

const WASM_ABI: u32 = taishan_plugin_api::WASM_ABI_VERSION;
const PLUGIN_KEY_PREFIX: &str = "taishan.plugin.";
const PLUGIN_WORKER_JS: &str = include_str!("../web/plugin_worker.js");

#[derive(Default)]
struct WebState {
    session: Option<(String, String)>,
    installed: BTreeMap<String, InstalledPlugin>,
}

thread_local! {
    static WEB_STATE: RefCell<WebState> = RefCell::new(WebState::default());
}

pub struct PluginHost {
    dir: PathBuf,
}

impl PluginHost {
    pub fn new(dir: impl Into<PathBuf>) -> PluginHost {
        PluginHost { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn plugin_path(&self, id: &str) -> PathBuf {
        PathBuf::from(id)
    }

    pub fn set_session(&self, base: &str, token: Option<&str>) {
        WEB_STATE.with(|state| {
            state.borrow_mut().session = token.map(|token| (base.to_string(), token.to_string()));
        });
    }

    pub fn set_installed(&self, plugins: &[InstalledPlugin]) {
        WEB_STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.installed.clear();
            for plugin in plugins {
                state.installed.insert(plugin.id.clone(), plugin.clone());
            }
        });
    }

    pub fn fetch_manifests(&self, urls: &[String]) -> ManifestResult {
        let mut result = ManifestResult::default();
        let mut seen = BTreeMap::<String, PluginMeta>::new();
        for url in urls {
            match fetch_text(url) {
                Ok(body) => match parse_manifest(&body) {
                    Ok(plugins) => {
                        result.fetched += 1;
                        for plugin in plugins {
                            let abi_ok = cfg!(target_arch = "wasm32")
                                || plugin.abi == 0
                                || plugin.abi == ABI_VERSION;
                            if abi_ok {
                                result.origins.insert(plugin.id.clone(), url.clone());
                                seen.insert(plugin.id.clone(), plugin);
                            } else {
                                result.errors.push(format!(
                                    "{}: plugin {} needs ABI {}, Taishan speaks {ABI_VERSION}",
                                    plugin.name, plugin.id, plugin.abi
                                ));
                            }
                        }
                    }
                    Err(e) => result.errors.push(format!("{url}: {e}")),
                },
                Err(e) => result.errors.push(format!("{url}: {e}")),
            }
        }
        result.plugins = seen.into_values().collect();
        result
    }

    pub fn install(&self, meta: &PluginMeta) -> Result<InstalledPlugin, String> {
        validate_id(&meta.id)?;
        if meta.wasm_abi != WASM_ABI {
            return Err(format!(
                "{} needs browser ABI {}, Taishan speaks {WASM_ABI}",
                meta.name, meta.wasm_abi
            ));
        }
        let wasm_url = meta
            .wasm
            .as_deref()
            .filter(|url| web_artifact_url(url))
            .ok_or_else(|| format!("{} has no secure web build", meta.name))?;
        validate_hosts(&meta.hosts)?;
        let bytes = fetch_bytes(wasm_url)?;
        if bytes.len() < 8 || &bytes[..4] != b"\0asm" {
            return Err(format!("{} downloaded an invalid web build", meta.name));
        }
        if bytes.len() > 8 * 1024 * 1024 {
            return Err(format!("{} web build is too large", meta.name));
        }
        store_bytes(&meta.id, &meta.version, &bytes)?;
        remove_other_versions(&meta.id, &meta.version);
        Ok(InstalledPlugin {
            id: meta.id.clone(),
            name: meta.name.clone(),
            site: meta.site.clone(),
            lang: meta.lang.clone(),
            version: meta.version.clone(),
            abi: meta.abi,
            path: String::new(),
            target: PluginTarget::Web,
            wasm: Some(wasm_url.to_string()),
            hosts: meta.hosts.clone(),
        })
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        validate_id(id)?;
        remove_bytes(id);
        WEB_STATE.with(|state| {
            state.borrow_mut().installed.remove(id);
        });
        Ok(())
    }

    pub fn call(&self, id: &str, request: &Request) -> Result<Value, String> {
        validate_id(id)?;
        let plugin = WEB_STATE
            .with(|state| state.borrow().installed.get(id).cloned())
            .ok_or_else(|| format!("Source {id} is not installed"))?;
        if plugin.target != PluginTarget::Web {
            return Err(format!("Source {id} is a desktop-only source"));
        }
        let bytes = load_bytes(id, &plugin.version)?
            .ok_or_else(|| format!("Source {id} needs to be reinstalled for the browser"))?;
        let (base, token) = WEB_STATE
            .with(|state| state.borrow().session.clone())
            .ok_or("Sign in to use web sources")?;
        let payload = serde_json::to_string(request)
            .map_err(|e| format!("Could not encode plugin request: {e}"))?;
        run_worker(&bytes, &payload, &plugin.hosts, &base, &token, id)
    }
}

fn web_artifact_url(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    if parsed.scheme() == "https" {
        return true;
    }
    if parsed.scheme() == "http" {
        return matches!(parsed.host_str(), Some("localhost" | "127.0.0.1"));
    }
    false
}

fn browser_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn plugin_key(id: &str, version: &str) -> String {
    format!("{PLUGIN_KEY_PREFIX}{id}.{version}")
}

fn remove_other_versions(id: &str, keep: &str) {
    let Some(storage) = browser_storage() else {
        return;
    };
    let prefix = format!("{PLUGIN_KEY_PREFIX}{id}.");
    let keep_key = plugin_key(id, keep);
    let mut keys = Vec::new();
    for index in 0..storage.length().unwrap_or(0) {
        if let Ok(Some(key)) = storage.key(index) {
            if key.starts_with(&prefix) && key != keep_key {
                keys.push(key);
            }
        }
    }
    for key in keys {
        let _ = storage.remove_item(&key);
    }
}

fn remove_bytes(id: &str) {
    let Some(storage) = browser_storage() else {
        return;
    };
    let prefix = format!("{PLUGIN_KEY_PREFIX}{id}.");
    let mut keys = Vec::new();
    for index in 0..storage.length().unwrap_or(0) {
        if let Ok(Some(key)) = storage.key(index) {
            if key.starts_with(&prefix) {
                keys.push(key);
            }
        }
    }
    for key in keys {
        let _ = storage.remove_item(&key);
    }
}

fn store_bytes(id: &str, version: &str, bytes: &[u8]) -> Result<(), String> {
    let storage = browser_storage().ok_or("Browser storage is unavailable")?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    storage
        .set_item(&plugin_key(id, version), &encoded)
        .map_err(|_| "Could not store the web source".to_string())
}

fn load_bytes(id: &str, version: &str) -> Result<Option<Vec<u8>>, String> {
    let storage = browser_storage().ok_or("Browser storage is unavailable")?;
    let Some(text) = storage
        .get_item(&plugin_key(id, version))
        .map_err(|_| "Could not read the web source".to_string())?
    else {
        return Ok(None);
    };
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .map(Some)
        .map_err(|_| "The stored web source is unreadable".to_string())
}

pub fn fetch_text(url: &str) -> Result<String, String> {
    let bytes = fetch_bytes(url)?;
    String::from_utf8(bytes).map_err(|e| format!("Could not read {url}: {e}"))
}

pub fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    let window = web_sys::window().ok_or("Browser window is unavailable")?;
    let controller =
        web_sys::AbortController::new().map_err(|_| "Could not prepare the request")?;
    let init = web_sys::RequestInit::new();
    init.set_method("GET");
    init.set_signal(Some(&controller.signal()));
    let timeout_controller = controller.clone();
    let timeout = Closure::once_into_js(move || timeout_controller.abort());
    let timer = window
        .set_timeout_with_callback_and_timeout_and_arguments_0(timeout.unchecked_ref(), 20_000);
    let result = (|| {
        let promise = window.fetch_with_str_and_init(url, &init);
        let value = crate::task_wait(&promise)?;
        let response: web_sys::Response = value
            .dyn_into()
            .map_err(|_| format!("Could not read {url}"))?;
        if !response.ok() {
            return Err(format!("Could not fetch {url}: HTTP {}", response.status()));
        }
        if let Ok(Some(length)) = response.headers().get("content-length") {
            if length
                .parse::<usize>()
                .is_ok_and(|length| length > 8 * 1024 * 1024)
            {
                return Err(format!("Could not fetch {url}: response is too large"));
            }
        }
        let buffer = response
            .array_buffer()
            .map_err(|_| format!("Could not read {url}"))?;
        let value = crate::task_wait(&buffer)?;
        let bytes = js_sys::Uint8Array::new(&value).to_vec();
        if bytes.len() > 8 * 1024 * 1024 {
            return Err(format!("Could not fetch {url}: response is too large"));
        }
        Ok(bytes)
    })();
    if let Ok(timer) = timer {
        window.clear_timeout_with_handle(timer);
    }
    result
}

fn run_worker(
    wasm: &[u8],
    request: &str,
    hosts: &[String],
    base: &str,
    token: &str,
    source: &str,
) -> Result<Value, String> {
    let window = web_sys::window().ok_or("Browser window is unavailable")?;
    let parts = js_sys::Array::new();
    parts.push(&JsValue::from_str(PLUGIN_WORKER_JS));
    let blob = web_sys::Blob::new_with_str_sequence(&parts)
        .map_err(|_| "Could not create the source worker")?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|_| "Could not create the source worker URL")?;
    let worker = web_sys::Worker::new(&url).map_err(|_| "Could not start the source worker")?;

    let resolve_slot = Rc::new(RefCell::new(None::<js_sys::Function>));
    let reject_slot = Rc::new(RefCell::new(None::<js_sys::Function>));
    let resolve_slot2 = resolve_slot.clone();
    let reject_slot2 = reject_slot.clone();
    let promise = js_sys::Promise::new(&mut move |resolve, reject| {
        *resolve_slot2.borrow_mut() = Some(resolve);
        *reject_slot2.borrow_mut() = Some(reject);
    });
    let resolve = resolve_slot
        .borrow()
        .clone()
        .ok_or("Could not prepare worker")?;
    let reject = reject_slot
        .borrow()
        .clone()
        .ok_or("Could not prepare worker")?;

    let message = js_sys::Object::new();
    set(
        &message,
        "wasm",
        &js_sys::Uint8Array::from(wasm).buffer().into(),
    )?;
    set(&message, "request", &JsValue::from_str(request))?;
    set(&message, "source", &JsValue::from_str(source))?;
    let host_list = js_sys::Array::new();
    for host in hosts {
        host_list.push(&JsValue::from_str(host));
    }
    set(&message, "hosts", &host_list)?;
    set(&message, "base", &JsValue::from_str(base))?;
    set(&message, "token", &JsValue::from_str(token))?;

    let on_message = Closure::once_into_js(move |event: web_sys::MessageEvent| {
        let text = event.data().as_string().unwrap_or_default();
        let _ = resolve.call1(&JsValue::NULL, &JsValue::from_str(&text));
    });
    worker.set_onmessage(Some(on_message.unchecked_ref()));
    let error_reject = reject.clone();
    let on_error = Closure::once_into_js(move |event: web_sys::ErrorEvent| {
        let _ = error_reject.call1(&JsValue::NULL, &JsValue::from_str(&event.message()));
    });
    worker.set_onerror(Some(on_error.unchecked_ref()));

    let timeout_worker = worker.clone();
    let timeout_reject = reject.clone();
    let timeout = Closure::once_into_js(move || {
        timeout_worker.terminate();
        let _ = timeout_reject.call1(&JsValue::NULL, &JsValue::from_str("Source timed out"));
    });
    let _ = window
        .set_timeout_with_callback_and_timeout_and_arguments_0(timeout.unchecked_ref(), 20_000);

    worker
        .post_message(&message)
        .map_err(|_| "Could not send the source request")?;
    let result = crate::task_wait(&promise);
    worker.terminate();
    let _ = web_sys::Url::revoke_object_url(&url);
    let text = result?
        .as_string()
        .ok_or("The source worker returned an invalid answer")?;
    let reply: Value = serde_json::from_str(&text)
        .map_err(|e| format!("The source worker returned invalid JSON: {e}"))?;
    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
        let response = reply
            .get("response")
            .and_then(Value::as_str)
            .ok_or("The source worker returned no response")?;
        let response: Value = serde_json::from_str(response)
            .map_err(|e| format!("The source returned invalid JSON: {e}"))?;
        if response.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(response.get("data").cloned().unwrap_or(Value::Null))
        } else {
            Err(response
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("The source failed")
                .to_string())
        }
    } else {
        Err(reply
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("The source failed")
            .to_string())
    }
}

fn set(object: &js_sys::Object, key: &str, value: &JsValue) -> Result<(), String> {
    js_sys::Reflect::set(object, &JsValue::from_str(key), value)
        .map(|_| ())
        .map_err(|_| format!("Could not prepare {key}"))
}
