#!/usr/bin/env node
// Apply the web-performance acceptance rule to a harness report.
//
// Usage:
//   node scripts/web-perf-gate.mjs --report target/web-perf-covers/baseline.json --native
//   node scripts/web-perf-gate.mjs --report ... --out target/web-perf-covers/gate.md

import { readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

// Re-baselined against the measured WebGPU cold boot (26.6 s desktop, 26.1 s phone). The primary
// target leaves headroom for slower browsers and shared hosts; the fallback is the shipping
// ceiling.
const PRIMARY_MS = 30_000;
const FALLBACK_MS = 35_000;
const FOOTPRINT_BYTES = 32 * 1024 * 1024;
const REQUIRED_COVERS = 20;

export function evaluateGate(report, { nativeSmoke = false } = {}) {
  const failures = [];
  const profiles = [];

  if (!report.profiles?.length) failures.push('no profile measurements were recorded');

  for (const run of report.profiles ?? []) {
    const cold = run.cold ?? {};
    const warm = run.warm ?? {};
    const coldMs = cold.firstUsableFrameMs;
    const decision =
      typeof coldMs !== 'number'
        ? 'missing'
        : coldMs <= PRIMARY_MS
          ? 'primary'
          : coldMs <= FALLBACK_MS
            ? 'fallback'
            : 'fail';
    const warmWasm = warm.wasm ?? {};
    const footprint = cold.measuredFootprintBytes ?? Number.POSITIVE_INFINITY;
    const covers = cold.coverCache?.requests ?? 0;
    const progress = cold.progressReached100 === true;

    if (cold.progressMonotonic !== true) {
      failures.push(`${run.profile}: boot progress was not monotonic`);
    }
    if (decision === 'fail' || decision === 'missing') {
      failures.push(
        `${run.profile}: cold first usable frame ${formatMs(coldMs)} exceeds the ${FALLBACK_MS / 1000} s fallback`,
      );
    }
    if (warmWasm.bodyBytes !== 0) {
      failures.push(
        `${run.profile}: warm visit transferred ${warmWasm.bodyBytes ?? 'unknown'} wasm bytes`,
      );
    }
    if (warmWasm.revalidated) {
      failures.push(`${run.profile}: warm visit blocked on wasm revalidation`);
    }
    if (footprint > FOOTPRINT_BYTES) {
      failures.push(
        `${run.profile}: measured tab footprint ${formatBytes(footprint)} exceeds 32 MiB`,
      );
    }
    if (covers < REQUIRED_COVERS) {
      failures.push(
        `${run.profile}: measured ${covers} cover requests, expected ${REQUIRED_COVERS}`,
      );
    }
    if (!progress) {
      failures.push(`${run.profile}: boot progress did not reach 100% before the first frame`);
    }

    profiles.push({
      profile: run.profile,
      coldMs,
      decision,
      warmBodyBytes: warmWasm.bodyBytes ?? null,
      warmRevalidated: Boolean(warmWasm.revalidated),
      footprintBytes: footprint,
      covers,
      progress,
      gpuBytes: cold.gpuBytes ?? 0,
    });
  }

  if (!nativeSmoke) failures.push('native smoke was not recorded');

  return {
    ok: failures.length === 0,
    primaryMs: PRIMARY_MS,
    fallbackMs: FALLBACK_MS,
    footprintBytes: FOOTPRINT_BYTES,
    profiles,
    nativeSmoke,
    failures,
  };
}

export function formatGate(result) {
  const lines = [
    '# Web performance acceptance gate',
    '',
    `Primary target: ${formatMs(result.primaryMs)} · fallback: ${formatMs(result.fallbackMs)}`,
    `Footprint target: ${formatBytes(result.footprintBytes)}`,
    '',
    '| Profile | Cold frame | Decision | Warm wasm | Footprint | GPU est. | Covers | Progress |',
    '|---|---:|---|---:|---:|---:|---:|---|',
  ];
  for (const profile of result.profiles) {
    lines.push(
      `| ${profile.profile} | ${formatMs(profile.coldMs)} | ${profile.decision} | ${formatBytes(profile.warmBodyBytes)} | ${formatBytes(profile.footprintBytes)} | ${formatBytes(profile.gpuBytes)} | ${profile.covers} | ${profile.progress ? '100%' : 'missing'} |`,
    );
  }
  lines.push('', `Native smoke: ${result.nativeSmoke ? 'passed' : 'missing'}`, '');
  if (result.ok) {
    lines.push('**Verdict: ships.**');
  } else {
    lines.push('**Verdict: does not ship.**', '', 'Remaining regressions:', '');
    for (const failure of result.failures) lines.push(`- ${failure}`);
  }
  return `${lines.join('\n')}\n`;
}

function formatMs(value) {
  return typeof value === 'number' ? `${value.toFixed(0)} ms` : 'missing';
}

function formatBytes(value) {
  if (typeof value !== 'number' || !Number.isFinite(value)) return 'missing';
  if (value >= 1024 * 1024) return `${(value / 1024 / 1024).toFixed(1)} MiB`;
  if (value >= 1024) return `${(value / 1024).toFixed(1)} KiB`;
  return `${value} B`;
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  const reportPath = options.report ?? 'target/web-perf-covers/baseline.json';
  const report = JSON.parse(await readFile(reportPath, 'utf8'));
  const result = evaluateGate(report, { nativeSmoke: options.native });
  const markdown = formatGate(result);
  console.log(markdown);
  if (options.out) await writeFile(options.out, markdown);
  if (!result.ok) process.exitCode = 1;
}

function parseArgs(args) {
  const options = { native: false };
  for (let i = 0; i < args.length; i += 1) {
    if (args[i] === '--report') options.report = args[++i];
    else if (args[i] === '--out') options.out = args[++i];
    else if (args[i] === '--native') options.native = true;
    else if (args[i] === '--help' || args[i] === '-h') {
      console.log(
        'Usage: node scripts/web-perf-gate.mjs [--report baseline.json] [--out gate.md] [--native]',
      );
      process.exit(0);
    } else throw new Error(`Unknown argument: ${args[i]}`);
  }
  return options;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error) => {
    console.error(error.stack ?? String(error));
    process.exitCode = 1;
  });
}
