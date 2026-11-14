//! Browser target ABI for Taishan source plugins.
//!
//! The host writes one JSON request into plugin memory and calls `taishan_dispatch`; the plugin
//! writes one JSON response back. The only host capability is `taishan.http_get`.

use serde_json::Value;

use crate::{Request, Response, Source, dispatch};

#[link(wasm_import_module = "taishan")]
unsafe extern "C" {
    #[link_name = "http_get"]
    fn host_http_get(ptr: *const u8, len: usize) -> u64;
}

pub extern "C" fn taishan_abi_version() -> i32 {
    1
}

pub extern "C" fn taishan_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::NonNull::<u8>::dangling().as_ptr();
    }
    let mut bytes = Vec::<u8>::with_capacity(len);
    let ptr = bytes.as_mut_ptr();
    std::mem::forget(bytes);
    ptr
}

pub unsafe extern "C" fn taishan_dealloc(ptr: *mut u8, len: usize) {
    if len == 0 || ptr.is_null() {
        return;
    }
    unsafe {
        drop(Vec::from_raw_parts(ptr, len, len));
    }
}

pub unsafe extern "C" fn taishan_dispatch(ptr: *const u8, len: usize) -> u64 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    let response = match serde_json::from_slice::<Request>(input) {
        Ok(request) => SOURCE
            .with(|source| {
                source
                    .borrow()
                    .as_ref()
                    .map(|source| dispatch(source.as_ref(), request))
            })
            .unwrap_or_else(|| Response::error("source is not initialized")),
        Err(error) => Response::error(format!("Invalid plugin request: {error}")),
    };
    let text = serde_json::to_string(&response).unwrap_or_else(|error| {
        serde_json::json!({
            "ok": false,
            "data": null,
            "error": format!("Could not encode response: {error}")
        })
        .to_string()
    });
    write_string(&text)
}

thread_local! {
    static SOURCE: std::cell::RefCell<Option<Box<dyn Source>>> = std::cell::RefCell::new(None);
}

/// Install the source used by this wasm module. Call this from the plugin's entrypoint.
pub fn set_source(source: impl Source + 'static) {
    SOURCE.with(|slot| *slot.borrow_mut() = Some(Box::new(source)));
}

pub fn http_get(url: &str) -> Result<String, String> {
    let bytes = url.as_bytes();
    let packed = unsafe { host_http_get(bytes.as_ptr(), bytes.len()) };
    let (ptr, len) = unpack(packed);
    if ptr == 0 {
        return Err("Source request failed".into());
    }
    let text = unsafe { std::str::from_utf8(std::slice::from_raw_parts(ptr as *const u8, len)) }
        .map_err(|e| format!("Source proxy returned invalid UTF-8: {e}"))?
        .to_string();
    unsafe { taishan_dealloc(ptr as *mut u8, len) };
    let value: Value = serde_json::from_str(&text)
        .map_err(|e| format!("Source proxy returned invalid JSON: {e}"))?;
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        return Err(error.to_string());
    }
    let status = value.get("status").and_then(Value::as_u64).unwrap_or(0);
    if !(200..300).contains(&status) {
        return Err(format!("Source request answered HTTP {status}"));
    }
    value
        .get("body")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "Source proxy returned no body".to_string())
}

fn write_string(text: &str) -> u64 {
    let bytes = text.as_bytes();
    let ptr = taishan_alloc(bytes.len());
    if !ptr.is_null() {
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len()) };
    }
    pack(ptr as usize, bytes.len())
}

fn pack(ptr: usize, len: usize) -> u64 {
    ((ptr as u64) << 32) | (len as u64 & 0xffff_ffff)
}

fn unpack(value: u64) -> (usize, usize) {
    ((value >> 32) as usize, (value & 0xffff_ffff) as usize)
}

/// Export the Taishan web ABI for a source value.
#[macro_export]
macro_rules! wasm_plugin {
    ($source:expr) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn taishan_abi_version() -> i32 {
            $crate::taishan_abi_version()
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn taishan_alloc(len: usize) -> *mut u8 {
            $crate::taishan_alloc(len)
        }

        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn taishan_dealloc(ptr: *mut u8, len: usize) {
            unsafe { $crate::taishan_dealloc(ptr, len) }
        }

        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn taishan_dispatch(ptr: *const u8, len: usize) -> u64 {
            $crate::set_source($source);
            unsafe { $crate::taishan_dispatch(ptr, len) }
        }
    };
}
