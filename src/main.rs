//! The reader window. `cargo run -p taishan`; run `cargo run -p taishan --bin taishan-sync` for sync.

fn main() {
    rune::run(taishan::spec());
}
