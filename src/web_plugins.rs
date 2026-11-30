//! Browser source host: manifest fetching, wasm installation, and Worker execution.

use std::cell::{Cell, RefCell};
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
const PLUGIN_CACHE: &str = "taishan-plugins";
const PLUGIN_WORKER_JS: &str = include_str!("../web/plugin_worker.js");

const MAX_WORKERS: usize = 4;

struct PluginRuntime {
    worker: web_sys::Worker,
    url: String,
    loaded: bool,
    used: u64,
    alive: Rc<Cell<bool>>,
}

impl Drop for PluginRuntime {
    fn drop(&mut self) {
        self.worker.terminate();
        let _ = web_sys::Url::revoke_object_url(&self.url);
    }
}

#[derive(Default)]
struct WebState {
    session: Option<(String, String)>,
    installed: BTreeMap<String, InstalledPlugin>,
    runtimes: BTreeMap<String, PluginRuntime>,
    uses: u64,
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
        crate::plugins::verify_artifact(meta, &bytes)?;
        store_bytes(&meta.id, &meta.version, &bytes)?;
        // Keep earlier version bytes: the profile may point back at them after a rollback.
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
            previous: None,
            history: Vec::new(),
        })
    }

    pub fn install_upgraded(&self, meta: &PluginMeta) -> Result<InstalledPlugin, String> {
        self.install(meta)
    }

    pub fn restore_previous(&self, id: &str) -> Result<(), String> {
        validate_id(id)?;
        // Version bytes stay in the Cache API; the profile switch is the rollback.
        let _ = id;
        Ok(())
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
        let worker_key = format!("{id}@{}", plugin.version);
        let warm = WEB_STATE.with(|state| {
            state
                .borrow()
                .runtimes
                .get(&worker_key)
                .is_some_and(|runtime| runtime.loaded)
        });
        let bytes =
            if warm {
                None
            } else {
                Some(load_bytes(id, &plugin.version)?.ok_or_else(|| {
                    format!("Source {id} needs to be reinstalled for the browser")
                })?)
            };
        let (base, token) = WEB_STATE
            .with(|state| state.borrow().session.clone())
            .ok_or("Sign in to use web sources")?;
        let payload = serde_json::to_string(request)
            .map_err(|e| format!("Could not encode plugin request: {e}"))?;
        run_worker(
            bytes.as_deref(),
            &payload,
            &plugin.hosts,
            &base,
            &token,
            id,
            &worker_key,
        )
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

/// Web builds keep every downloaded version in the Cache API for rollback, so removal deletes
/// every cached version URL for the ID, plus any pre-migration base64 entries in localStorage.
fn remove_bytes(id: &str) {
    let prefix = format!("https://taishan.invalid/plugins/{id}/");
    if let Ok(cache) = plugin_cache()
        && let Ok(keys) = crate::task_wait(&cache.keys())
        && let Ok(keys) = keys.dyn_into::<js_sys::Array>()
    {
        let urls: Vec<String> = keys
            .iter()
            .filter_map(|value| value.dyn_into::<web_sys::Request>().ok())
            .map(|request| request.url())
            .filter(|url| url.starts_with(&prefix) && url.ends_with(".wasm"))
            .collect();
        for url in urls {
            let _ = crate::task_wait(&cache.delete_with_str(&url));
        }
    }
    let Some(storage) = browser_storage() else {
        return;
    };
    let storage_prefix = format!("{PLUGIN_KEY_PREFIX}{id}.");
    let mut keys = Vec::new();
    for index in 0..storage.length().unwrap_or(0) {
        if let Ok(Some(key)) = storage.key(index) {
            if key.starts_with(&storage_prefix) {
                keys.push(key);
            }
        }
    }
    for key in keys {
        let _ = storage.remove_item(&key);
    }
}

fn plugin_url(id: &str, version: &str) -> String {
    format!("https://taishan.invalid/plugins/{id}/{version}.wasm")
}

fn plugin_cache() -> Result<web_sys::Cache, String> {
    let window = web_sys::window().ok_or("Browser window is unavailable")?;
    let storage = window
        .caches()
        .map_err(|_| "Browser storage is unavailable")?;
    let promise = storage.open(PLUGIN_CACHE);
    crate::task_wait(&promise)?
        .dyn_into::<web_sys::Cache>()
        .map_err(|_| "Browser storage is unavailable".to_string())
}

fn store_bytes(id: &str, version: &str, bytes: &[u8]) -> Result<(), String> {
    let cache = plugin_cache()?;
    let mut body = bytes.to_vec();
    let response = web_sys::Response::new_with_opt_u8_array(Some(&mut body))
        .map_err(|_| "Could not store the web source".to_string())?;
    let promise = cache.put_with_str(&plugin_url(id, version), &response);
    crate::task_wait(&promise).map_err(|_| "Could not store the web source".to_string())?;
    Ok(())
}

fn cache_bytes(cache: &web_sys::Cache, id: &str, version: &str) -> Result<Option<Vec<u8>>, String> {
    let promise = cache.match_with_str(&plugin_url(id, version));
    let value = crate::task_wait(&promise)?;
    if value.is_undefined() || value.is_null() {
        return Ok(None);
    }
    let response: web_sys::Response = value
        .dyn_into()
        .map_err(|_| "The stored web source is unreadable".to_string())?;
    let promise = response
        .array_buffer()
        .map_err(|_| "The stored web source is unreadable".to_string())?;
    let value = crate::task_wait(&promise)?;
    Ok(Some(js_sys::Uint8Array::new(&value).to_vec()))
}

fn load_bytes(id: &str, version: &str) -> Result<Option<Vec<u8>>, String> {
    let cache = plugin_cache()?;
    if let Some(bytes) = cache_bytes(&cache, id, version)? {
        return Ok(Some(bytes));
    }
    // One-time migration from the old base64-in-localStorage store. The cache is the only
    // store after this read; the old key is removed once the bytes land.
    let Some(storage) = browser_storage() else {
        return Ok(None);
    };
    let key = plugin_key(id, version);
    let Some(text) = storage
        .get_item(&key)
        .map_err(|_| "Could not read the web source".to_string())?
    else {
        return Ok(None);
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text)
        .map_err(|_| "The stored web source is unreadable".to_string())?;
    store_bytes(id, version, &bytes)?;
    let _ = storage.remove_item(&key);
    Ok(Some(bytes))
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
    wasm: Option<&[u8]>,
    request: &str,
    hosts: &[String],
    base: &str,
    token: &str,
    source: &str,
    key: &str,
) -> Result<Value, String> {
    let (runtime, used) = WEB_STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.uses += 1;
        (state.runtimes.remove(key), state.uses)
    });
    let mut runtime = match runtime {
        Some(runtime) => runtime,
        None => new_runtime()?,
    };
    runtime.used = used;
    let result = run_in_runtime(&mut runtime, wasm, request, hosts, base, token, source);
    if runtime.alive.get() && runtime.loaded {
        WEB_STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.runtimes.insert(key.to_string(), runtime);
            while state.runtimes.len() > MAX_WORKERS {
                let victim = state
                    .runtimes
                    .iter()
                    .min_by_key(|(_, runtime)| runtime.used)
                    .map(|(key, _)| key.clone());
                let Some(victim) = victim else { break };
                state.runtimes.remove(&victim);
            }
        });
    }
    result
}

fn new_runtime() -> Result<PluginRuntime, String> {
    let parts = js_sys::Array::new();
    parts.push(&JsValue::from_str(PLUGIN_WORKER_JS));
    let blob = web_sys::Blob::new_with_str_sequence(&parts)
        .map_err(|_| "Could not create the source worker")?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|_| "Could not create the source worker URL")?;
    let worker = web_sys::Worker::new(&url).map_err(|_| "Could not start the source worker")?;
    Ok(PluginRuntime {
        worker,
        url,
        loaded: false,
        used: 0,
        alive: Rc::new(Cell::new(true)),
    })
}

fn run_in_runtime(
    runtime: &mut PluginRuntime,
    wasm: Option<&[u8]>,
    request: &str,
    hosts: &[String],
    base: &str,
    token: &str,
    source: &str,
) -> Result<Value, String> {
    let window = web_sys::window().ok_or("Browser window is unavailable")?;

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
    if let Some(wasm) = wasm {
        set(
            &message,
            "wasm",
            &js_sys::Uint8Array::from(wasm).buffer().into(),
        )?;
    }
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
        let _ = resolve.call1(&JsValue::NULL, &event.data());
    });
    runtime
        .worker
        .set_onmessage(Some(on_message.unchecked_ref()));
    let error_alive = runtime.alive.clone();
    let error_reject = reject.clone();
    let on_error = Closure::once_into_js(move |event: web_sys::ErrorEvent| {
        error_alive.set(false);
        let _ = error_reject.call1(&JsValue::NULL, &JsValue::from_str(&event.message()));
    });
    runtime.worker.set_onerror(Some(on_error.unchecked_ref()));

    let timeout_worker = runtime.worker.clone();
    let timeout_alive = runtime.alive.clone();
    let timeout_reject = reject.clone();
    let timeout = Closure::once_into_js(move || {
        timeout_alive.set(false);
        timeout_worker.terminate();
        let _ = timeout_reject.call1(&JsValue::NULL, &JsValue::from_str("Source timed out"));
    });
    let timer = window
        .set_timeout_with_callback_and_timeout_and_arguments_0(timeout.unchecked_ref(), 20_000)
        .ok();

    if runtime.worker.post_message(&message).is_err() {
        runtime.alive.set(false);
        return Err("Could not send the source request".into());
    }
    let result = crate::task_wait(&promise);
    if let Some(timer) = timer {
        window.clear_timeout_with_handle(timer);
    }
    let reply = result?;
    runtime.loaded = true;
    if !reply.is_object() {
        return Err("The source worker returned an invalid answer".into());
    }
    if js_sys::Reflect::get(&reply, &JsValue::from_str("ok"))
        .ok()
        .and_then(|ok| ok.as_bool())
        == Some(true)
    {
        let data =
            js_sys::Reflect::get(&reply, &JsValue::from_str("data")).unwrap_or(JsValue::NULL);
        let text = js_sys::JSON::stringify(&data)
            .map_err(|_| "The source returned invalid JSON".to_string())?;
        let text = text.as_string().unwrap_or_else(|| "null".into());
        serde_json::from_str(&text).map_err(|e| format!("The source returned invalid JSON: {e}"))
    } else {
        Err(js_sys::Reflect::get(&reply, &JsValue::from_str("error"))
            .ok()
            .and_then(|error| error.as_string())
            .unwrap_or_else(|| "The source failed".into()))
    }
}

fn set(object: &js_sys::Object, key: &str, value: &JsValue) -> Result<(), String> {
    js_sys::Reflect::set(object, &JsValue::from_str(key), value)
        .map(|_| ())
        .map_err(|_| format!("Could not prepare {key}"))
}
