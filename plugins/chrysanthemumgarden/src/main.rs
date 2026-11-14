//! Native Chrysanthemum Garden source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_chrysanthemumgarden::ChrysanthemumGarden;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&ChrysanthemumGarden);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
