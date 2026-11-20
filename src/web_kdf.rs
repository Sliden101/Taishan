//! The browser sign-in verifier runs in a short-lived Worker with its own small wasm module.
//! The 64 MiB Argon2 workspace grows that worker's memory, not the reader's main wasm heap.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::Value;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};

use crate::task_wait;

const KDF_WORKER_JS: &str = include_str!("../web/kdf_worker.js");

thread_local! {
    static KDF_WASM: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
}

/// Derives the verifier in a Worker and terminates it once the answer lands. No main-thread
/// fallback exists: a worker failure is an auth error.
pub fn derive_verifier(password: &str, salt_hex: &str) -> Result<String, String> {
    let wasm = kdf_wasm()?;
    let window = web_sys::window().ok_or("Browser window is unavailable")?;

    let parts = js_sys::Array::new();
    parts.push(&JsValue::from_str(KDF_WORKER_JS));
    let blob = web_sys::Blob::new_with_str_sequence(&parts)
        .map_err(|_| "Could not create the sign-in worker")?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|_| "Could not create the sign-in worker URL")?;
    let worker = web_sys::Worker::new(&url).map_err(|_| "Could not start the sign-in worker")?;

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
        .ok_or("Could not prepare the sign-in worker")?;
    let reject = reject_slot
        .borrow()
        .clone()
        .ok_or("Could not prepare the sign-in worker")?;

    let message = js_sys::Object::new();
    set(
        &message,
        "wasm",
        &js_sys::Uint8Array::from(wasm.as_slice()).buffer().into(),
    )?;
    set(&message, "password", &JsValue::from_str(password))?;
    set(&message, "salt", &JsValue::from_str(salt_hex))?;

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
        let _ = timeout_reject.call1(
            &JsValue::NULL,
            &JsValue::from_str("Deriving the account key timed out"),
        );
    });
    let timer = window
        .set_timeout_with_callback_and_timeout_and_arguments_0(timeout.unchecked_ref(), 30_000)
        .ok();

    worker
        .post_message(&message)
        .map_err(|_| "Could not send the sign-in request")?;
    let result = task_wait(&promise);
    worker.terminate();
    if let Some(timer) = timer {
        window.clear_timeout_with_handle(timer);
    }
    let _ = web_sys::Url::revoke_object_url(&url);

    let text = result?
        .as_string()
        .ok_or("The sign-in worker returned an invalid answer")?;
    let reply: Value = serde_json::from_str(&text)
        .map_err(|e| format!("The sign-in worker returned invalid JSON: {e}"))?;
    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
        reply
            .get("verifier")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "The sign-in worker returned no verifier".to_string())
    } else {
        Err(reply
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("The account key could not be derived")
            .to_string())
    }
}

fn kdf_wasm() -> Result<Vec<u8>, String> {
    if let Some(wasm) = KDF_WASM.with(|cached| cached.borrow().clone()) {
        return Ok(wasm);
    }
    let wasm = crate::web_plugins::fetch_bytes("kdf.wasm")?;
    if wasm.len() < 8 || &wasm[..4] != b"\0asm" {
        return Err("The sign-in module is unavailable".into());
    }
    KDF_WASM.with(|cached| *cached.borrow_mut() = Some(wasm.clone()));
    Ok(wasm)
}

fn set(object: &js_sys::Object, key: &str, value: &JsValue) -> Result<(), String> {
    js_sys::Reflect::set(object, &JsValue::from_str(key), value)
        .map(|_| ())
        .map_err(|_| format!("Could not prepare {key}"))
}
