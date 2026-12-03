//! Self-hosted progress sync for Taishan.
//!
//! `taishan-sync [--addr 127.0.0.1:8787] [--data sync.json]`
//!
//! `TAISHAN_SYNC_ADDR` and `TAISHAN_SYNC_DATA` set the same values.

use std::path::PathBuf;

fn main() {
    let mut addr = std::env::var("TAISHAN_SYNC_ADDR").unwrap_or_else(|_| "127.0.0.1:8787".into());
    let mut data = PathBuf::from(
        std::env::var("TAISHAN_SYNC_DATA").unwrap_or_else(|_| "taishan-sync.json".into()),
    );
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--addr" => match args.next() {
                Some(value) => addr = value,
                None => {
                    eprintln!("taishan-sync: --addr needs a value");
                    std::process::exit(2);
                }
            },
            "--data" => match args.next() {
                Some(value) => data = PathBuf::from(value),
                None => {
                    eprintln!("taishan-sync: --data needs a value");
                    std::process::exit(2);
                }
            },
            "-h" | "--help" => {
                println!("usage: taishan-sync [--addr HOST:PORT] [--data FILE]");
                return;
            }
            "--version" => {
                println!("taishan-sync {}", taishan::VERSION);
                return;
            }
            other => {
                eprintln!("taishan-sync: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    match taishan::server::SyncServer::start(&addr, data.clone()) {
        Ok(server) => {
            println!("taishan-sync listening on {}", server.url());
            println!("data: {}", data.display());
            // Park the main thread; the accept loop owns its own.
            loop {
                std::thread::park();
            }
        }
        Err(e) => {
            eprintln!("taishan-sync: {e}");
            std::process::exit(1);
        }
    }
}
