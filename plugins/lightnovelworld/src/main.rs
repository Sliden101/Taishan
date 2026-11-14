//! Native Light Novel World source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_lightnovelworld::LightNovelWorld;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&LightNovelWorld);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
