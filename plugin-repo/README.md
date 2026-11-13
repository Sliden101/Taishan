# A local Taishan source repository

This is the smallest useful repository: one manifest and one executable.

```sh
cp target/debug/taishan-source-demo plugin-repo/taishan-source-demo
python3 -m http.server 8788 -d plugin-repo
```

Then in Taishan: **Discover sources → Repositories**, add

```text
http://127.0.0.1:8788/plugins.min.json
```

and install **Taishan Demo Source** from *Available sources*. The same flow works for any native
plugin executable; replace `plugins.min.json` with your own manifest and binaries.

The binary is intentionally not checked in. Build it with `cargo build -p taishan` from the
repository root, or use your own plugin built from `plugin-api`.
