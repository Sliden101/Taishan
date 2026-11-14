//! Native The Wandering Inn source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_wanderinginn::WanderingInn;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&WanderingInn);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
