# A local Taishan source repository

This repository carries the Asura Scans source.

```sh
cp target/debug/taishan-source-asurascans plugin-repo/taishan-source-asurascans
python3 -m http.server 8788 -d plugin-repo
```

Then in Taishan: **Discover sources → Repositories**, add

```text
http://127.0.0.1:8788/plugins.min.json
```

and install **Asura Scans** from *Available sources*. The same flow works for any native plugin
executable; replace `plugins.min.json` with your own manifest and binaries.

The binary is intentionally not checked in. Build it with
`cargo build -p taishan-source-asurascans`.
