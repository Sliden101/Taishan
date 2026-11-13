# A local Taishan source repository

This repository carries the Asura Scans source.

```sh
cp target/debug/taishan-source-asurascans plugin-repo/taishan-source-asurascans
python3 -m http.server 8788 -d plugin-repo
```

Then in Taishan, paste this into **Discover sources → Add a source link**:

```text
http://127.0.0.1:8788/plugins.min.json#asurascans
```

Taishan adds the repository and installs **Asura Scans** in one step. The same link shape works for
any native plugin executable; replace `plugins.min.json` with your own manifest and `asurascans`
with the plugin ID. You can also add the bare manifest URL under *Advanced: repositories*.

The binary is intentionally not checked in. Build it with
`cargo build -p taishan-source-asurascans`.
