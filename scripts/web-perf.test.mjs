import assert from 'node:assert/strict';
import test from 'node:test';

import {
  bootBytes,
  percentile,
  pickSlowest,
  summarizeRun,
  wasmSummary,
} from './web-perf.mjs';
import { evaluateGate } from './web-perf-gate.mjs';

test('bootBytes counts only boot assets', () => {
  const requests = [
    { url: 'https://taishan.barei.cc/', encodedDataLength: 100 },
    { url: 'https://taishan.barei.cc/config.js', encodedDataLength: 20 },
    { url: 'https://taishan.barei.cc/app.js?v=abc', encodedDataLength: 200 },
    { url: 'https://taishan.barei.cc/snippets/rune/bridge.js', encodedDataLength: 300 },
    { url: 'https://taishan.barei.cc/app_bg.abcdef.wasm', encodedDataLength: 4000 },
    { url: 'https://taishan.barei.cc/app_bg.abcdef.wasm.br', encodedDataLength: 1000 },
    { url: 'https://taishan.barei.cc/Inter-Regular.ttf', encodedDataLength: 500 },
    { url: 'https://taishan.barei.cc/sources/index.json', encodedDataLength: 600 },
  ];

  assert.equal(bootBytes(requests), 5620);
});

test('wasmSummary counts a precompressed wasm body', () => {
  assert.deepEqual(
    wasmSummary([
      {
        url: 'https://taishan.barei.cc/app_bg.abcdef.wasm.br',
        status: 200,
        encodedDataLength: 1234,
      },
    ]),
    {
      found: true,
      status: 200,
      bodyBytes: 1234,
      fromDiskCache: false,
      fromPrefetchCache: false,
      servedFromCache: false,
      revalidated: false,
    },
  );
});

test('wasmSummary distinguishes a cached module from a revalidation', () => {
  assert.deepEqual(
    wasmSummary([
      {
        url: 'https://taishan.barei.cc/app_bg.abcdef.wasm',
        status: 200,
        encodedDataLength: 4953899,
        fromDiskCache: true,
      },
    ]),
    {
      found: true,
      status: 200,
      bodyBytes: 4953899,
      fromDiskCache: true,
      fromPrefetchCache: false,
      servedFromCache: false,
      revalidated: false,
    },
  );

  assert.deepEqual(
    wasmSummary([
      {
        url: 'https://taishan.barei.cc/app_bg.abcdef.wasm',
        status: 304,
        encodedDataLength: 0,
        fromDiskCache: true,
      },
    ]),
    {
      found: true,
      status: 304,
      bodyBytes: 0,
      fromDiskCache: true,
      fromPrefetchCache: false,
      servedFromCache: false,
      revalidated: true,
    },
  );
});

test('summarizeRun reports the measured footprint without double-counting covers', () => {
  const run = summarizeRun({
    profile: 'desktop',
    presentAtMs: 1234,
    requests: [
      { url: 'https://taishan.barei.cc/', encodedDataLength: 100 },
      { url: 'https://taishan.barei.cc/app_bg.abcdef.wasm', encodedDataLength: 4000, status: 200 },
    ],
    heap: { usedSize: 1000, totalSize: 2000 },
    wasm: {
      compileMs: 54,
      initialBytes: 5570560,
      memoryBytes: 10485760,
    },
    covers: { bitmaps: 3, decodedBytes: 6291456, readbackBytes: 6291456 },
    gpu: { textureBytes: 8388608, bufferBytes: 1024 },
    progress: [
      { at: 0, state: 'indeterminate', value: null },
      { at: 10, state: 'determinate', value: 0 },
      { at: 20, state: 'determinate', value: 50 },
      { at: 30, state: 'determinate', value: 100 },
    ],
  });

  assert.equal(run.firstUsableFrameMs, 1234);
  assert.equal(run.bootPayloadBytes, 4100);
  assert.equal(run.wasm.bodyBytes, 4000);
  assert.equal(run.wasmMemoryGrowthBytes, 4915200);
  assert.equal(run.measuredFootprintBytes, 10486760);
  assert.equal(run.decodedCoverBytes, 6291456);
  assert.equal(run.gpuBytes, 8389632);
  assert.equal(run.progressReached100, true);
  assert.equal(run.progressMonotonic, true);
});

test('summarizeRun uses resource transfer size to identify a cached wasm body', () => {
  const run = summarizeRun({
    profile: 'desktop',
    presentAtMs: 1800,
    requests: [
      { url: 'https://taishan.barei.cc/app_bg.abcdef.wasm', encodedDataLength: 435, status: 200 },
    ],
    heap: { usedSize: 1000, totalSize: 2000 },
    wasm: {
      compileMs: 200,
      transferBytes: 300,
      encodedBodyBytes: 4959036,
      initialBytes: 5570560,
      memoryBytes: 10485760,
    },
    covers: { bitmaps: 0, decodedBytes: 0 },
    gpu: { textureBytes: 0, bufferBytes: 0 },
  });

  assert.equal(run.wasm.bodyBytes, 300);
  assert.equal(run.wasm.networkBodyBytes, 435);
  assert.equal(run.wasm.encodedBodyBytes, 4959036);
  assert.equal(run.wasm.servedFromCache, true);
});

test('percentile uses the nearest rank and ignores an empty sample', () => {
  assert.equal(percentile([], 0.95), null);
  assert.equal(percentile([16], 0.95), 16);
  assert.equal(percentile([10, 20, 30, 40], 0.95), 40);
  assert.equal(percentile([10, 20, 30, 40], 0.5), 20);
});

test('summarizeRun reports idle, scroll, mirror, and auth counters', () => {
  const run = summarizeRun({
    profile: 'desktop',
    presentAtMs: 1234,
    requests: [],
    heap: { usedSize: 1000, totalSize: 2000 },
    wasm: { initialBytes: 100, memoryBytes: 200 },
    covers: {},
    gpu: {},
    interaction: {
      idle: { frames: 120, gaps: [16, 16, 17, 18, 20], durationMs: 2000 },
      scroll: { frames: 90, gaps: [16, 18, 20, 24, 40], durationMs: 1500 },
      mirror: { nodes: 42, mountedParagraphs: 12 },
      auth: { beforeBytes: 10485760, afterBytes: 20971520 },
    },
  });

  assert.deepEqual(run.idle, {
    frames: 120,
    p95Ms: 20,
    p99Ms: 20,
    durationMs: 2000,
  });
  assert.deepEqual(run.scroll, {
    frames: 90,
    p95Ms: 40,
    p99Ms: 40,
    durationMs: 1500,
  });
  assert.deepEqual(run.mirror, { nodes: 42, mountedParagraphs: 12 });
  assert.deepEqual(run.auth, {
    beforeBytes: 10485760,
    afterBytes: 20971520,
    growthBytes: 10485760,
  });
});

test('pickSlowest identifies the slower profile by first usable frame', () => {
  assert.equal(
    pickSlowest([
      { profile: 'desktop', cold: { firstUsableFrameMs: 12000 } },
      { profile: 'phone', cold: { firstUsableFrameMs: 18000 } },
    ]),
    'phone',
  );
});

test('gate accepts the primary target and explicit fallback', () => {
  const profile = (coldMs) => ({
    profile: 'desktop',
    cold: {
      firstUsableFrameMs: coldMs,
      measuredFootprintBytes: 30 * 1024 * 1024,
      coverCache: { requests: 20 },
      progressReached100: true,
      progressMonotonic: true,
    },
    warm: { wasm: { bodyBytes: 0, revalidated: false } },
  });

  const primary = evaluateGate({ profiles: [profile(14_000)] }, { nativeSmoke: true });
  assert.equal(primary.ok, true);
  assert.equal(primary.profiles[0].decision, 'primary');

  const fallback = evaluateGate({ profiles: [profile(19_000)] }, { nativeSmoke: true });
  assert.equal(fallback.ok, true);
  assert.equal(fallback.profiles[0].decision, 'fallback');
});

test('gate rejects a cold load beyond the fallback', () => {
  const result = evaluateGate(
    {
      profiles: [
        {
          profile: 'phone',
          cold: {
            firstUsableFrameMs: 26_000,
            measuredFootprintBytes: 31 * 1024 * 1024,
            coverCache: { requests: 20 },
            progressReached100: true,
            progressMonotonic: true,
          },
          warm: { wasm: { bodyBytes: 0, revalidated: false } },
        },
      ],
    },
    { nativeSmoke: true },
  );
  assert.equal(result.ok, false);
  assert.equal(result.profiles[0].decision, 'fail');
  assert.match(result.failures[0], /exceeds the 20 s fallback/);
});
