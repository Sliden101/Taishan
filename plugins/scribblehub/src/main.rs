//! Native Scribble Hub source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_scribblehub::ScribbleHub;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&ScribbleHub);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
