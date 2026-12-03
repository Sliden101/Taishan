//! Shipped executables identify themselves without starting a window or a server.

use std::process::Command;

#[test]
fn reader_and_sync_report_the_package_version() {
    let version = env!("CARGO_PKG_VERSION");
    for (variable, name) in [
        ("CARGO_BIN_EXE_taishan", "taishan"),
        ("CARGO_BIN_EXE_taishan-sync", "taishan-sync"),
    ] {
        let executable = std::env::var(variable).unwrap_or_else(|_| panic!("{variable}"));
        let output = Command::new(executable)
            .arg("--version")
            .output()
            .unwrap_or_else(|error| panic!("run {name}: {error}"));
        assert!(
            output.status.success(),
            "{name} --version failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            format!("{name} {version}")
        );
    }
}
