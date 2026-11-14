//! Native Asian Hobbyist source plugin.

#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_asianhobbyist::AsianHobbyist;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&AsianHobbyist);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
