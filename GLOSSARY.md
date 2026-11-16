# Taishan

A local-first reader for web serials, with a native Rune UI and a browser WebGPU target.

## Language

**Boot payload**:
The compressed network bytes required before the first usable frame.
_Avoid_: bundle size, initial load

**First usable frame**:
The first frame where the shell and library are visible; covers and full fonts may still be loading.
_Avoid_: first paint, fully loaded

**Tab footprint**:
The measured JavaScript, wasm linear-memory, and decoded-image memory of one reader tab. GPU allocations are reported separately.
_Avoid_: heap size, RAM usage

**Cover cache**:
Decoded cover images retained for library and story surfaces, bounded by decoded bytes.
_Avoid_: image cache (Rune's lower-level decoded-image store)
