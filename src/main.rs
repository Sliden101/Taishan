//! The reader window. `cargo run -p taishan`; run `cargo run -p taishan --bin taishan-sync` for sync.

fn main() {
    if std::env::args().skip(1).any(|arg| arg == "--version") {
        println!("taishan {}", taishan::VERSION);
        return;
    }
    rune::run(taishan::spec());
}
