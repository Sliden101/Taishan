//! Native Tensurafan source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_tensurafan::Tensurafan;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&Tensurafan);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
