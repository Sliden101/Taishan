//! Native Novel Hall source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_novelhall::NovelHall;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&NovelHall);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
