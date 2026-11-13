# A local Taishan source repository

This repository carries the demo source and the Asura Scans source.

```sh
cp target/debug/taishan-source-demo plugin-repo/taishan-source-demo
cp target/debug/taishan-source-asurascans plugin-repo/taishan-source-asurascans
python3 -m http.server 8788 -d plugin-repo
```

Then in Taishan: **Discover sources → Repositories**, add

```text
http://127.0.0.1:8788/plugins.min.json
```

and install **Taishan Demo Source** or **Asura Scans** from *Available sources*. The same flow
works for any native plugin executable; replace `plugins.min.json` with your own manifest and
binaries.

The binaries are intentionally not checked in. Build the demo with `cargo build -p taishan` and
the Asura source with `cargo build -p taishan-source-asurascans`.
