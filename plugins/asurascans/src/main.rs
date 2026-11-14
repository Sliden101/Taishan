//! Native Asura Scans source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_asurascans::AsuraScans;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&AsuraScans);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
