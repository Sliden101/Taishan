//! Native Skythewood Translations source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_skythewood::Skythewood;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&Skythewood);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
