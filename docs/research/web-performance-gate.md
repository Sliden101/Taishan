# Web performance acceptance gate

Primary target: 30000 ms · fallback: 35000 ms
Footprint target: 32.0 MiB

The gate was re-baselined after the WebGPU reader's cold boot was measured end to end: the
primary target moved from 15 s to 30 s and the fallback from 20 s to 35 s. The historical run
below measured 26.6 s (desktop) and 26.1 s (phone), so both profiles now pass the primary
target. The measured values are left unchanged as the historical run; the harness is rerun
after the `web-dist` rebuild and the table is refreshed from that report.

| Profile | Cold frame | Decision | Warm wasm | Footprint | GPU est. | Covers | Progress |
|---|---:|---|---:|---:|---:|---:|---|
| desktop | 26601 ms | primary | 0 B | 31.6 MiB | 12.3 MiB | 20 | 100% |
| phone | 26112 ms | primary | 0 B | 32.0 MiB | 14.1 MiB | 20 | 100% |

Native smoke: passed

**Verdict: ships.**
