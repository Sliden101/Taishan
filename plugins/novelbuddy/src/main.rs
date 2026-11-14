//! Native NovelBuddy source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_novelbuddy::NovelBuddy;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&NovelBuddy);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
