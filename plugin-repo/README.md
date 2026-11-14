# A local Taishan source repository

This folder carries native Linux builds of the ported sources and their manifest.

```sh
scripts/build-plugin-repo.sh
python3 -m http.server 8788 -d plugin-repo
```

Then in Taishan, paste this into **Discover sources → Add a source link**:

```text
http://127.0.0.1:8788/plugins.min.json#novelbin
```

Replace `novelbin` with any id from `plugins.min.json`. Taishan adds the repository and installs
the source in one step. The same link shape works for any native plugin executable; replace
`plugins.min.json` with your own manifest and the fragment with the plugin ID. You can also add the
bare manifest URL under *Advanced: repositories*.

The binaries are intentionally not checked in. Build them with the script above. The manifest is
native-only; browser sources need a wasm artifact and a Worker host allowlist entry.
