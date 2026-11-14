#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::serve;
#[cfg(not(target_arch = "wasm32"))]
use taishan_source_royalroad::RoyalRoad;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    serve(&RoyalRoad);
}

#[cfg(target_arch = "wasm32")]
fn main() {}
