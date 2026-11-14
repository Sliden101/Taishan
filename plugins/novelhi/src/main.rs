//! Native NovelHi source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_novelhi::NovelHi;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&NovelHi);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
