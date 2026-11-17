# Web performance acceptance gate

Primary target: 15000 ms · fallback: 20000 ms
Footprint target: 32.0 MiB

| Profile | Cold frame | Decision | Warm wasm | Footprint | GPU est. | Covers | Progress |
|---|---:|---|---:|---:|---:|---:|---|
| desktop | 26601 ms | fail | 0 B | 31.6 MiB | 12.3 MiB | 20 | 100% |
| phone | 26112 ms | fail | 0 B | 32.0 MiB | 14.1 MiB | 20 | 100% |

Native smoke: passed

**Verdict: does not ship.**

Remaining regressions:

- desktop: cold first usable frame 26601 ms exceeds the 20 s fallback
- phone: cold first usable frame 26112 ms exceeds the 20 s fallback
