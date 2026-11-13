//! Build or validate the curated source index published on Cloudflare Pages.
//!
//! ```text
//! taishan-catalog build --input catalog/curated.json --out catalog/public
//! taishan-catalog check --index catalog/public/sources.min.json
//! taishan-catalog smoke [--url https://taishan-sources.pages.dev/sources.min.json]
//! ```

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let Some(command) = args.next() else {
        return Err(usage());
    };
    match command.as_str() {
        "build" => {
            let input = flag(&mut args, "--input")?;
            let out = flag(&mut args, "--out")?;
            let summary = taishan::catalog::build(&PathBuf::from(input), &PathBuf::from(out))?;
            println!("wrote {} curated sources", summary.sources);
            Ok(())
        }
        "check" => {
            let index = flag(&mut args, "--index")?;
            let summary = taishan::catalog::check(&PathBuf::from(index))?;
            println!("validated {} curated sources", summary.sources);
            Ok(())
        }
        "smoke" => {
            let url = optional_flag(&mut args, "--url")?
                .unwrap_or_else(|| taishan::catalog::production_url().to_string());
            let summary = taishan::catalog::smoke(&url)?;
            println!("validated {} deployed curated sources", summary.sources);
            Ok(())
        }
        "-h" | "--help" | "help" => {
            println!("{}", usage());
            Ok(())
        }
        other => Err(format!("unknown command {other:?}\n{}", usage())),
    }
}

fn flag(args: &mut impl Iterator<Item = String>, name: &str) -> Result<String, String> {
    optional_flag(args, name)?.ok_or_else(|| format!("missing {name}\n{}", usage()))
}

fn optional_flag(
    args: &mut impl Iterator<Item = String>,
    name: &str,
) -> Result<Option<String>, String> {
    let mut value = None;
    while let Some(arg) = args.next() {
        if arg == name {
            value = args.next();
            break;
        }
    }
    Ok(value)
}

fn usage() -> String {
    "usage:\n  taishan-catalog build --input <curated.json> --out <dir>\n  taishan-catalog check --index <sources.min.json>\n  taishan-catalog smoke [--url <index-url>]".into()
}
