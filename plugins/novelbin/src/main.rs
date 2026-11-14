//! Native NovelBin source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_novelbin::NovelBin;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&NovelBin);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
