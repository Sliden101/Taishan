#!/usr/bin/env node
// Dev-only performance harness for the deployed web reader. It drives Chromium over CDP,
// throttles the network and CPU, and records the metrics the web-performance tickets use.
//
// Usage:
//   node scripts/web-perf.mjs
//   node scripts/web-perf.mjs --url http://127.0.0.1:8123/ --out target/web-perf
//
// No production telemetry is added. The output is JSON plus a Markdown summary.

import { spawn } from 'node:child_process';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const DEFAULT_URL = 'https://taishan.barei.cc/';
const DEFAULT_OUT = 'target/web-perf';
const NETWORK = {
  latency: 400,
  downloadThroughput: (1.5 * 1024 * 1024) / 8,
  uploadThroughput: (750 * 1024) / 8,
};
const PROFILES = [
  { name: 'desktop', width: 1180, height: 780, scale: 2, mobile: false },
  { name: 'phone', width: 390, height: 844, scale: 2, mobile: true },
];

export function bootBytes(requests) {
  return requests
    .filter((request) => isBootAsset(request.url))
    .reduce((sum, request) => sum + (request.encodedDataLength ?? 0), 0);
}

export function percentile(values, p) {
  if (!values.length) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const rank = Math.ceil(Math.max(0, Math.min(1, p)) * sorted.length) - 1;
  return sorted[Math.max(0, rank)];
}

export function wasmSummary(requests) {
  const wasm = requests.find((request) => isWasm(request.url));
  if (!wasm) {
    return {
      found: false,
      status: 0,
      bodyBytes: 0,
      fromDiskCache: false,
      fromPrefetchCache: false,
      servedFromCache: false,
      revalidated: false,
    };
  }
  return {
    found: true,
    status: wasm.status ?? 0,
    bodyBytes: wasm.encodedDataLength ?? 0,
    fromDiskCache: Boolean(wasm.fromDiskCache),
    fromPrefetchCache: Boolean(wasm.fromPrefetchCache),
    servedFromCache: Boolean(wasm.servedFromCache),
    revalidated: wasm.status === 304,
  };
}

export function summarizeRun({
  profile,
  presentAtMs,
  requests,
  heap,
  wasm,
  covers,
  gpu,
  progress = [],
  interaction = {},
}) {
  const wasmInfo = { ...wasmSummary(requests) };
  if (typeof wasm.transferBytes === 'number') {
    wasmInfo.networkBodyBytes = wasmInfo.bodyBytes;
    wasmInfo.bodyBytes = wasm.transferBytes;
    wasmInfo.encodedBodyBytes = wasm.encodedBodyBytes ?? 0;
    const encodedBodyBytes = wasm.encodedBodyBytes ?? 0;
    wasmInfo.servedFromCache =
      wasmInfo.servedFromCache ||
      (encodedBodyBytes > 0 && wasm.transferBytes < encodedBodyBytes * 0.1);
  }
  const initialBytes = wasm.initialBytes ?? 0;
  const memoryBytes = wasm.memoryBytes ?? 0;
  const jsHeapUsedBytes = heap.usedSize ?? 0;
  const idle = interaction.idle ?? {};
  const scroll = interaction.scroll ?? {};
  const mirror = interaction.mirror ?? {};
  const auth = interaction.auth ?? {};
  const authGrowth =
    typeof auth.beforeBytes === "number" && typeof auth.afterBytes === "number"
      ? Math.max(0, auth.afterBytes - auth.beforeBytes)
      : null;
  return {
    profile,
    firstUsableFrameMs: presentAtMs,
    bootPayloadBytes: bootBytes(requests),
    requestCount: requests.length,
    wasm: wasmInfo,
    wasmCompileMs: wasm.compileMs ?? null,
    wasmReadyMs: wasm.readyMs ?? null,
    wasmDownloadMs: wasm.downloadMs ?? null,
    wasmStreamBytes: wasm.streamBytes ?? null,
    wasmInitialBytes: initialBytes,
    wasmMemoryBytes: memoryBytes,
    wasmMemoryGrowthBytes: Math.max(0, memoryBytes - initialBytes),
    jsHeapUsedBytes,
    jsHeapTotalBytes: heap.totalSize ?? 0,
    // Covers live inside the wasm heap, so this is a component, not an addition.
    decodedCoverBytes: covers.readbackBytes ?? 0,
    coverBitmaps: covers.bitmaps ?? 0,
    decodedImageBytes: covers.imageBytes ?? 0,
    imageBitmaps: covers.imageBitmaps ?? 0,
    readbackBytes: covers.readbackBytes ?? 0,
    readbackCalls: covers.readbackCalls ?? 0,
    gpuTextureBytes: gpu.textureBytes ?? 0,
    gpuBufferBytes: gpu.bufferBytes ?? 0,
    gpuBytes: (gpu.textureBytes ?? 0) + (gpu.bufferBytes ?? 0),
    adapterRequests: gpu.adapterRequests ?? null,
    progress,
    progressReached100: progress.some((sample) => sample.value === 100),
    progressMonotonic: progress
      .filter((sample) => sample.value != null)
      .every((sample, index, values) => index === 0 || sample.value >= values[index - 1].value),
    measuredFootprintBytes: jsHeapUsedBytes + memoryBytes,
    idle: {
      frames: idle.frames ?? 0,
      p95Ms: percentile(idle.gaps ?? [], 0.95),
      p99Ms: percentile(idle.gaps ?? [], 0.99),
      durationMs: idle.durationMs ?? 0,
    },
    scroll: {
      frames: scroll.frames ?? 0,
      p95Ms: percentile(scroll.gaps ?? [], 0.95),
      p99Ms: percentile(scroll.gaps ?? [], 0.99),
      durationMs: scroll.durationMs ?? 0,
    },
    mirror: {
      nodes: mirror.nodes ?? 0,
      mountedParagraphs: mirror.mountedParagraphs ?? 0,
    },
    auth: {
      beforeBytes: auth.beforeBytes ?? null,
      afterBytes: auth.afterBytes ?? null,
      growthBytes: authGrowth,
    },
    coverCache: coverCacheSummary(requests),
    requests: requests
      .map((request) => ({
        url: request.url,
        status: request.status ?? 0,
        encodedDataLength: request.encodedDataLength ?? 0,
        fromDiskCache: Boolean(request.fromDiskCache),
        fromPrefetchCache: Boolean(request.fromPrefetchCache),
        servedFromCache: Boolean(request.servedFromCache),
        hasIfNoneMatch: Boolean(request.hasIfNoneMatch),
        coverCache: request.coverCache ?? null,
      }))
      .sort((a, b) => a.url.localeCompare(b.url)),
  };
}

export function pickSlowest(runs) {
  return runs.reduce((slowest, run) =>
    !slowest || run.cold.firstUsableFrameMs > slowest.cold.firstUsableFrameMs
      ? run
      : slowest,
  ).profile;
}

function coverCacheSummary(requests) {
  const covers = requests.filter((request) => request.url.includes("/api/cover"));
  const latency = (request) =>
    typeof request.responseAt === "number" && typeof request.startedAt === "number"
      ? (request.responseAt - request.startedAt) * 1000
      : null;
  const average = (values) => {
    const known = values.filter((value) => typeof value === "number");
    return known.length
      ? known.reduce((sum, value) => sum + value, 0) / known.length
      : null;
  };
  return {
    requests: covers.length,
    hits: covers.filter((request) => request.coverCache === "hit").length,
    misses: covers.filter((request) => request.coverCache === "miss").length,
    hitLatencyMs: average(
      covers.filter((request) => request.coverCache === "hit").map(latency),
    ),
    missLatencyMs: average(
      covers.filter((request) => request.coverCache === "miss").map(latency),
    ),
  };
}

function isWasm(url) {
  const path = pathname(url);
  return path.includes('/app_bg.') && (path.endsWith('.wasm') || path.endsWith('.wasm.br'));
}

function isBootAsset(url) {
  const path = pathname(url);
  return (
    path === '/' ||
    path === '/index.html' ||
    path === '/config.js' ||
    path.endsWith('/app.js') ||
    (path.includes('/app_bg.') && (path.endsWith('.wasm') || path.endsWith('.wasm.br'))) ||
    path.includes('/snippets/')
  );
}

function pathname(url) {
  try {
    return new URL(url).pathname;
  } catch {
    return url;
  }
}

class Cdp {
  constructor(url) {
    this.url = url;
    this.ws = null;
    this.nextId = 0;
    this.pending = new Map();
    this.handlers = new Map();
  }

  async connect() {
    this.ws = new WebSocket(this.url);
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('CDP connect timed out')), 10_000);
      this.ws.addEventListener('open', () => {
        clearTimeout(timer);
        resolve();
      });
      this.ws.addEventListener('error', () => {
        clearTimeout(timer);
        reject(new Error('CDP websocket error'));
      });
    });
    this.ws.addEventListener('message', (event) => {
      const message = JSON.parse(event.data);
      if (message.id) {
        const pending = this.pending.get(message.id);
        if (!pending) return;
        this.pending.delete(message.id);
        if (message.error) pending.reject(new Error(message.error.message));
        else pending.resolve(message.result);
        return;
      }
      for (const handler of this.handlers.get(message.method) ?? []) {
        handler(message.params);
      }
    });
  }

  send(method, params = {}) {
    const id = ++this.nextId;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }

  on(method, handler) {
    const handlers = this.handlers.get(method) ?? [];
    handlers.push(handler);
    this.handlers.set(method, handlers);
  }

  close() {
    this.ws?.close();
  }
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  if (options.help) {
    printHelp();
    return;
  }

  const chromium = options.chromium ?? process.env.CHROMIUM ?? 'chromium';
  const url = options.url ?? DEFAULT_URL;
  const out = options.out ?? DEFAULT_OUT;
  const timeoutMs = options.timeoutMs ?? 180_000;
  const settleMs = options.settleMs ?? 5_000;
  const instrument = await readFile(
    new URL('./web-perf-instrument.js', import.meta.url),
    'utf8',
  );
  const profileSeed = options.profile
    ? JSON.stringify(JSON.parse(await readFile(options.profile, 'utf8')))
    : null;

  const browser = await launchChromium(chromium);
  const cdp = new Cdp(browser.pageWsUrl);
  await cdp.connect();
  const runs = [];

  try {
    await cdp.send('Page.enable');
    await cdp.send('Runtime.enable');
    await cdp.send('Network.enable');
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 });
    await cdp.send('Network.emulateNetworkConditions', {
      offline: false,
      latency: NETWORK.latency,
      downloadThroughput: NETWORK.downloadThroughput,
      uploadThroughput: NETWORK.uploadThroughput,
      connectionType: 'cellular3g',
    });
    if (profileSeed) {
      await cdp.send('Page.addScriptToEvaluateOnNewDocument', {
        source: `localStorage.setItem('taishan.profile.v1', ${JSON.stringify(profileSeed)});`,
      });
    }
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: instrument });

    for (const profile of PROFILES) {
      await cdp.send('Emulation.setDeviceMetricsOverride', {
        width: profile.width,
        height: profile.height,
        deviceScaleFactor: profile.scale,
        mobile: profile.mobile,
      });

      const cold = await measure(cdp, {
        profile: profile.name,
        url,
        cache: false,
        timeoutMs,
        settleMs,
        navigate: 'navigate',
      });
      const warm = await measure(cdp, {
        profile: profile.name,
        url,
        cache: true,
        timeoutMs,
        settleMs,
        navigate: 'reload',
      });
      runs.push({ profile: profile.name, cold, warm });
    }
  } finally {
    cdp.close();
    await browser.close();
  }

  const report = {
    schema: 'taishan.web-perf.v1',
    generatedAt: new Date().toISOString(),
    url,
    network: {
      latencyMs: NETWORK.latency,
      downloadKbps: 1_500,
      cpuThrottle: 4,
    },
    profiles: runs,
    slowestProfile: pickSlowest(runs),
  };

  await mkdir(out, { recursive: true });
  await writeFile(path.join(out, 'baseline.json'), JSON.stringify(report, null, 2) + '\n');
  await writeFile(path.join(out, 'baseline.md'), formatMarkdown(report));
  console.log(formatMarkdown(report));
  console.log(`\nWrote ${path.join(out, 'baseline.json')}`);
}

async function measure(cdp, { profile, url, cache, timeoutMs, settleMs, navigate }) {
  const requests = new Map();
  const networkHandlers = attachNetwork(cdp, requests);
  await cdp.send('Network.setCacheDisabled', { cacheDisabled: !cache });
  if (navigate === 'reload') {
    await cdp.send('Page.reload', { ignoreCache: false });
  } else {
    await cdp.send('Page.navigate', { url });
  }

  const presentAtMs = await waitForPresent(cdp, timeoutMs);
  await sleep(settleMs);
  const idle = await evaluate(cdp, "window.__taishanPerf?.sampleFrames?.(2000)", {
    frames: 0,
    gaps: [],
    durationMs: 0,
  });
  const scroll = await evaluate(cdp, "window.__taishanPerf?.scrollSample?.(1500)", {
    frames: 0,
    gaps: [],
    durationMs: 0,
  });
  const mirror = await evaluate(cdp, "window.__taishanPerf?.mirrorSummary?.()", {
    nodes: 0,
    mountedParagraphs: 0,
  });
  const perf = await snapshot(cdp);
  const heap = await cdp.send('Runtime.getHeapUsage');
  detachNetwork(cdp, networkHandlers);

  return summarizeRun({
    profile,
    presentAtMs,
    requests: [...requests.values()],
    heap,
    wasm: {
      compileMs: perf.wasmCompileMs,
      readyMs: perf.wasmReadyMs,
      downloadMs: perf.wasmDownloadMs,
      streamBytes: perf.wasmStreamBytes,
      transferBytes: resourceFor(perf.resources, 'app_bg.')?.transferSize,
      encodedBodyBytes: resourceFor(perf.resources, 'app_bg.')?.encodedBodySize,
      initialBytes: perf.wasmInitialBytes,
      memoryBytes: perf.wasmMemoryBytes,
    },
    covers: {
      bitmaps: perf.coverBitmaps,
      decodedBytes: perf.decodedCoverBytes,
      imageBitmaps: perf.imageBitmaps,
      imageBytes: perf.decodedImageBytes,
      readbackBytes: perf.readbackBytes,
      readbackCalls: perf.readbackCalls,
    },
    gpu: {
      textureBytes: perf.gpuTextureBytes,
      bufferBytes: perf.gpuBufferBytes,
      adapterRequests: perf.adapterRequests,
    },
    progress: perf.progress,
    interaction: {
      idle,
      scroll,
      mirror,
      auth: {
        beforeBytes: perf.authBeforeBytes,
        afterBytes: perf.authAfterBytes,
      },
    },
  });
}

function attachNetwork(cdp, records) {
  const onRequest = (event) => {
    const headers = event.request?.headers ?? {};
    const hasIfNoneMatch = Object.keys(headers).some(
      (key) => key.toLowerCase() === 'if-none-match',
    );
    records.set(event.requestId, {
      url: event.request?.url ?? '',
      startedAt: event.timestamp,
      hasIfNoneMatch,
      status: 0,
      encodedDataLength: 0,
      fromDiskCache: false,
      fromPrefetchCache: false,
      fromServiceWorker: false,
      servedFromCache: false,
    });
  };
  const onResponse = (event) => {
    const record = records.get(event.requestId);
    if (!record) return;
    record.status = event.response?.status ?? 0;
    record.responseAt = event.timestamp;
    record.fromDiskCache = Boolean(event.response?.fromDiskCache);
    record.fromPrefetchCache = Boolean(event.response?.fromPrefetchCache);
    record.fromServiceWorker = Boolean(event.response?.fromServiceWorker);
    const headers = event.response?.headers ?? {};
    const cacheHeader = Object.keys(headers).find(
      (key) => key.toLowerCase() === "x-taishan-cover-cache",
    );
    if (cacheHeader) record.coverCache = String(headers[cacheHeader]).toLowerCase();
  };
  const onFinished = (event) => {
    const record = records.get(event.requestId);
    if (!record) return;
    record.encodedDataLength = event.encodedDataLength ?? 0;
    record.finishedAt = event.timestamp;
  };
  const onServedFromCache = (event) => {
    const record = records.get(event.requestId);
    if (record) record.servedFromCache = true;
  };
  const onFailed = (event) => {
    const record = records.get(event.requestId);
    if (!record) return;
    record.failed = event.errorText ?? 'failed';
  };
  cdp.on('Network.requestWillBeSent', onRequest);
  cdp.on('Network.responseReceived', onResponse);
  cdp.on('Network.loadingFinished', onFinished);
  cdp.on('Network.loadingFailed', onFailed);
  cdp.on('Network.requestServedFromCache', onServedFromCache);
  return { onRequest, onResponse, onFinished, onFailed, onServedFromCache };
}

function detachNetwork(cdp, handlers) {
  for (const [method, handler] of Object.entries(handlers)) {
    const name = {
      onRequest: 'Network.requestWillBeSent',
      onResponse: 'Network.responseReceived',
      onFinished: 'Network.loadingFinished',
      onFailed: 'Network.loadingFailed',
      onServedFromCache: 'Network.requestServedFromCache',
    }[method];
    const handlersFor = cdp.handlers.get(name);
    if (!handlersFor) continue;
    cdp.handlers.set(
      name,
      handlersFor.filter((candidate) => candidate !== handler),
    );
  }
}

async function waitForPresent(cdp, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const state = await cdp.send('Runtime.evaluate', {
      expression: `(() => ({
        present: window.__taishanPerf?.presentAt ?? null,
        text: (document.body?.innerText ?? '').slice(0, 240)
      }))()`,
      returnByValue: true,
    });
    const value = state.result?.value;
    if (typeof value?.present === 'number') return value.present;
    if (value?.text?.includes('WebGPU adapter unavailable')) {
      throw new Error('WebGPU adapter unavailable in the harness browser');
    }
    if (value?.text?.includes('Could not start Taishan')) {
      throw new Error(value.text);
    }
    await sleep(100);
  }
  throw new Error(`No first usable frame within ${timeoutMs} ms`);
}

function resourceFor(resources, suffix) {
  return resources?.find((entry) => entry.name.includes(suffix));
}

async function evaluate(cdp, expression, fallback) {
  try {
    const result = await cdp.send('Runtime.evaluate', {
      expression: `(async () => (${expression}) ?? ${JSON.stringify(fallback)})()`,
      awaitPromise: true,
      returnByValue: true,
    });
    return result.result?.value ?? fallback;
  } catch {
    return fallback;
  }
}

async function snapshot(cdp) {
  const result = await cdp.send('Runtime.evaluate', {
    expression: 'JSON.stringify(window.__taishanPerf?.snapshot?.() ?? {})',
    returnByValue: true,
  });
  return JSON.parse(result.result?.value ?? '{}');
}

async function launchChromium(binary) {
  const userDataDir = await mkdtemp(path.join(tmpdir(), 'taishan-web-perf-'));
  const args = [
    '--headless=new',
    '--no-sandbox',
    '--disable-dev-shm-usage',
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-background-networking',
    '--disable-component-update',
    '--enable-unsafe-webgpu',
    '--use-angle=vulkan',
    '--enable-features=Vulkan',
    '--remote-debugging-port=0',
    `--user-data-dir=${userDataDir}`,
    'about:blank',
  ];
  const child = spawn(binary, args, { stdio: ['ignore', 'ignore', 'pipe'] });
  let stderr = '';
  const wsUrl = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      reject(new Error(`Chromium did not start:\n${stderr.slice(-2000)}`));
    }, 20_000);
    child.stderr.on('data', (chunk) => {
      stderr += chunk.toString();
      const match = stderr.match(/DevTools listening on (ws:\/\/\S+)/);
      if (match) {
        clearTimeout(timer);
        resolve(match[1]);
      }
    });
    child.on('exit', (code) => {
      clearTimeout(timer);
      reject(new Error(`Chromium exited with ${code}:\n${stderr.slice(-2000)}`));
    });
  });

  const base = wsUrl.replace(/^ws:/, 'http:').replace(/\/devtools\/browser\/.*$/, '');
  const targets = await fetch(`${base}/json/list`).then((response) => response.json());
  const page = targets.find((target) => target.type === 'page');
  if (!page?.webSocketDebuggerUrl) {
    child.kill('SIGTERM');
    await rm(userDataDir, { recursive: true, force: true });
    throw new Error('Chromium did not expose a page target');
  }

  return {
    pageWsUrl: page.webSocketDebuggerUrl,
    async close() {
      if (child.exitCode == null) {
        const exited = new Promise((resolve) => child.once('exit', resolve));
        child.kill('SIGTERM');
        const timer = setTimeout(() => child.kill('SIGKILL'), 5_000);
        await Promise.race([exited, sleep(7_000)]);
        clearTimeout(timer);
      }
      await rm(userDataDir, {
        recursive: true,
        force: true,
        maxRetries: 10,
        retryDelay: 200,
      });
    },
  };
}

function formatMarkdown(report) {
  const lines = [
    '# Taishan web performance baseline',
    '',
    `URL: ${report.url}`,
    `Network: ${report.network.downloadKbps} kbps, ${report.network.latencyMs} ms RTT, ${report.network.cpuThrottle}× CPU`,
    `Slowest profile: **${report.slowestProfile}**`,
    '',
    '| Profile | Run | First usable frame | Boot payload | Wasm body | Wasm compile | Wasm download | Wasm heap | JS heap | Covers | GPU est. | Idle p95 | Scroll p95 | Scroll p99 | Mirror nodes | Mounted paragraphs | Auth Δ |',
    '|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|',
  ];
  for (const run of report.profiles) {
    for (const [name, metric] of [
      ['cold', run.cold],
      ['warm', run.warm],
    ]) {
      lines.push(
        `| ${run.profile} | ${name} | ${ms(metric.firstUsableFrameMs)} | ${bytes(metric.bootPayloadBytes)} | ${bytes(metric.wasm.bodyBytes)} | ${ms(metric.wasmCompileMs)} | ${ms(metric.wasmDownloadMs)} | ${bytes(metric.wasmMemoryBytes)} | ${bytes(metric.jsHeapUsedBytes)} | ${bytes(metric.decodedCoverBytes)} | ${bytes(metric.gpuBytes)} | ${ms(metric.idle?.p95Ms)} | ${ms(metric.scroll?.p95Ms)} | ${ms(metric.scroll?.p99Ms)} | ${metric.mirror?.nodes ?? '—'} | ${metric.mirror?.mountedParagraphs ?? '—'} | ${bytes(metric.auth?.growthBytes)} |`,
      );
    }
  }
  lines.push(
    '',
    'Warm wasm status:',
    '',
    ...report.profiles.map(
      (run) =>
        `- **${run.profile}**: ${run.warm.wasm.status || 'none'} · transfer ${bytes(run.warm.wasm.bodyBytes)} · network ${bytes(run.warm.wasm.networkBodyBytes ?? run.warm.wasm.bodyBytes)} · cache ${run.warm.wasm.servedFromCache} · revalidated ${run.warm.wasm.revalidated} · disk ${run.warm.wasm.fromDiskCache}`,
    ),
    '',
    ...report.profiles.map(
      (run) =>
        `- **${run.profile}**: adapter requests cold ${run.cold.adapterRequests ?? '—'} · warm ${run.warm.adapterRequests ?? '—'}`,
    ),
    '',
    ...report.profiles.map(
      (run) =>
        `- **${run.profile}**: cover cache hits/misses cold ${run.cold.coverCache.hits}/${run.cold.coverCache.misses} · warm ${run.warm.coverCache.hits}/${run.warm.coverCache.misses}`,
    ),
    '',
    'Covers live inside the wasm heap; `Covers` is a reported component, not added to `Wasm heap`.',
    'GPU is an allocation estimate from texture and buffer descriptors, not a VRAM measurement.',
    '',
  );
  return lines.join('\n');
}

function ms(value) {
  return typeof value === 'number' ? `${value.toFixed(0)} ms` : '—';
}

function bytes(value) {
  if (typeof value !== 'number') return '—';
  if (value >= 1024 * 1024) return `${(value / 1024 / 1024).toFixed(1)} MiB`;
  if (value >= 1024) return `${(value / 1024).toFixed(1)} KiB`;
  return `${value} B`;
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function parseArgs(argv) {
  const options = {};
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--help' || arg === '-h') options.help = true;
    else if (arg === '--url') options.url = argv[++i];
    else if (arg === '--out') options.out = argv[++i];
    else if (arg === '--chromium') options.chromium = argv[++i];
    else if (arg === '--profile') options.profile = argv[++i];
    else if (arg === '--timeout-ms') options.timeoutMs = Number(argv[++i]);
    else if (arg === '--settle-ms') options.settleMs = Number(argv[++i]);
    else throw new Error(`Unknown argument: ${arg}`);
  }
  return options;
}

function printHelp() {
  console.log(`Usage: node scripts/web-perf.mjs [options]

Options:
  --url <url>           Reader URL (default: ${DEFAULT_URL})
  --out <dir>           Output directory (default: ${DEFAULT_OUT})
  --chromium <path>     Chromium binary (default: $CHROMIUM or chromium)
  --profile <path>      Seed the browser profile from a profile JSON file
  --timeout-ms <ms>     First-frame timeout (default: 180000)
  --settle-ms <ms>      Post-frame settle time (default: 5000)
  -h, --help            Show this help`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error) => {
    console.error(error.stack ?? String(error));
    process.exitCode = 1;
  });
}
