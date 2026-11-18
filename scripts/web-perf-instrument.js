// Injected before the app starts. It records first-frame timing, wasm compilation and memory,
// decoded image dimensions, and GPU allocation estimates for scripts/web-perf.mjs.
(() => {
  const perf = (globalThis.__taishanPerf = {
    presentAt: null,
    wasmCompileMs: 0,
    wasmReadyMs: 0,
    wasmDownloadMs: 0,
    wasmStreamBytes: 0,
    wasmInitialBytes: null,
    wasmMemory: null,
    coverBitmaps: 0,
    decodedCoverBytes: 0,
    imageBitmaps: 0,
    decodedImageBytes: 0,
    readbackBytes: 0,
    readbackCalls: 0,
    gpuTextureBytes: 0,
    gpuBufferBytes: 0,
    adapterRequests: 0,
    authBeforeBytes: null,
    authAfterBytes: null,
    progress: [],
    resources: [],
  });

  // The app marks these around a sign-in attempt; the harness reads the wasm memory delta.
  perf.markAuth = (phase) => {
    const bytes = perf.wasmMemory?.buffer?.byteLength ?? null;
    if (phase === 'start') perf.authBeforeBytes = bytes;
    else if (phase === 'end') perf.authAfterBytes = bytes;
  };

  perf.sampleFrames = (durationMs = 1000) =>
    new Promise((resolve) => {
      const start = performance.now();
      let last = start;
      const gaps = [];
      const step = (now) => {
        if (now - start >= durationMs) {
          resolve({ frames: gaps.length, gaps, durationMs: now - start });
          return;
        }
        gaps.push(now - last);
        last = now;
        requestAnimationFrame(step);
      };
      requestAnimationFrame(step);
    });

  perf.scrollSample = (durationMs = 1500) =>
    new Promise((resolve) => {
      const canvas = document.querySelector('canvas');
      const target = canvas ?? window;
      const rect = canvas?.getBoundingClientRect();
      const start = performance.now();
      let last = start;
      let direction = -1;
      const gaps = [];
      const timer = setInterval(() => {
        const x = rect ? rect.left + rect.width / 2 : window.innerWidth / 2;
        const y = rect ? rect.top + rect.height / 2 : window.innerHeight / 2;
        target.dispatchEvent(
          new WheelEvent('wheel', {
            deltaY: direction * 160,
            deltaMode: 0,
            clientX: x,
            clientY: y,
            bubbles: true,
            cancelable: true,
          }),
        );
        direction *= -1;
      }, 16);
      const step = (now) => {
        if (now - start >= durationMs) {
          clearInterval(timer);
          resolve({ frames: gaps.length, gaps, durationMs: now - start });
          return;
        }
        gaps.push(now - last);
        last = now;
        requestAnimationFrame(step);
      };
      requestAnimationFrame(step);
    });

  perf.mirrorSummary = () => {
    const root = document.querySelector('[data-rune-a11y]');
    if (!root) return { nodes: 0, mountedParagraphs: 0 };
    return {
      nodes: root.querySelectorAll('*').length,
      mountedParagraphs: [...root.querySelectorAll('p')].filter(
        (node) => node.textContent.trim().length > 0,
      ).length,
    };
  };

  if (navigator.gpu?.requestAdapter) {
    const requestAdapter = navigator.gpu.requestAdapter.bind(navigator.gpu);
    navigator.gpu.requestAdapter = function (...args) {
      perf.adapterRequests += 1;
      return requestAdapter(...args);
    };
  }

  window.addEventListener('DOMContentLoaded', () => {
    const bar = document.getElementById('boot-progress');
    if (!bar) return;
    let last = '';
    const sample = () => {
      const value = bar.getAttribute('aria-valuenow');
      const state = bar.dataset.state ?? '';
      const key = `${state}:${value}`;
      if (key === last) return;
      last = key;
      perf.progress.push({
        at: performance.now(),
        state,
        value: value == null ? null : Number(value),
      });
    };
    new MutationObserver(sample).observe(bar, {
      attributes: true,
      attributeFilter: ['aria-valuenow', 'data-state'],
    });
    sample();
  });

  document.addEventListener(
    'runepresent',
    () => {
      if (perf.presentAt == null) perf.presentAt = performance.now();
    },
    { once: true },
  );

  const noteMemory = (instance) => {
    const memory = instance?.exports?.memory;
    if (!(memory instanceof WebAssembly.Memory)) return;
    perf.wasmMemory = memory;
    if (perf.wasmInitialBytes == null) {
      perf.wasmInitialBytes = memory.buffer.byteLength;
    }
  };

  const originalStreaming = WebAssembly.instantiateStreaming;
  if (typeof originalStreaming === 'function') {
    WebAssembly.instantiateStreaming = async function (source, imports) {
      const start = performance.now();
      let firstByteAt = null;
      let lastByteAt = null;
      let streamBytes = 0;
      let streamSource = source;
      try {
        if (source instanceof Response && source.body) {
          const reader = source.body.getReader();
          const stream = new ReadableStream({
            async pull(controller) {
              const { done, value } = await reader.read();
              if (done) {
                controller.close();
                return;
              }
              if (firstByteAt == null) firstByteAt = performance.now();
              lastByteAt = performance.now();
              streamBytes += value.byteLength;
              controller.enqueue(value);
            },
            cancel(reason) {
              return reader.cancel(reason);
            },
          });
          streamSource = new Response(stream, {
            status: source.status,
            statusText: source.statusText,
            headers: source.headers,
          });
        }
        const result = await originalStreaming.call(this, streamSource, imports);
        const instance = result instanceof WebAssembly.Instance ? result : result.instance;
        noteMemory(instance);
        return result;
      } finally {
        const end = performance.now();
        perf.wasmReadyMs += end - start;
        perf.wasmDownloadMs += firstByteAt == null ? 0 : lastByteAt - firstByteAt;
        perf.wasmCompileMs += lastByteAt == null ? end - start : end - lastByteAt;
        perf.wasmStreamBytes += streamBytes;
      }
    };
  }

  const originalInstantiate = WebAssembly.instantiate;
  if (typeof originalInstantiate === 'function') {
    WebAssembly.instantiate = async function (...args) {
      const start = performance.now();
      try {
        const result = await originalInstantiate.apply(this, args);
        const instance = result instanceof WebAssembly.Instance ? result : result.instance;
        noteMemory(instance);
        return result;
      } finally {
        const elapsed = performance.now() - start;
        perf.wasmReadyMs += elapsed;
        perf.wasmCompileMs += elapsed;
      }
    };
  }

  const blobUrls = new WeakMap();
  if (typeof Response === 'function' && typeof Response.prototype.blob === 'function') {
    const originalBlob = Response.prototype.blob;
    Response.prototype.blob = async function (...args) {
      const blob = await originalBlob.apply(this, args);
      if (this.url) blobUrls.set(blob, this.url);
      return blob;
    };
  }

  const wrapGetImageData = (proto) => {
    if (!proto || typeof proto.getImageData !== 'function') return;
    const original = proto.getImageData;
    proto.getImageData = function (...args) {
      const data = original.apply(this, args);
      if (data) {
        perf.readbackBytes += data.width * data.height * 4;
        perf.readbackCalls += 1;
      }
      return data;
    };
  };
  wrapGetImageData(globalThis.CanvasRenderingContext2D?.prototype);
  wrapGetImageData(globalThis.OffscreenCanvasRenderingContext2D?.prototype);

  if (typeof globalThis.createImageBitmap === 'function') {
    const original = globalThis.createImageBitmap;
    globalThis.createImageBitmap = async function (...args) {
      const bitmap = await original.apply(this, args);
      const bytes = bitmap.width * bitmap.height * 4;
      perf.imageBitmaps += 1;
      perf.decodedImageBytes += bytes;
      if (blobUrls.get(args[0])?.includes('/api/cover')) {
        perf.coverBitmaps += 1;
        perf.decodedCoverBytes += bytes;
      }
      return bitmap;
    };
  }

  const bytesPerPixel = (format) => {
    switch (String(format ?? '').toLowerCase()) {
      case 'r8unorm':
      case 'r8snorm':
      case 'r8uint':
      case 'r8sint':
        return 1;
      case 'rg8unorm':
      case 'rg8snorm':
      case 'rg8uint':
      case 'rg8sint':
      case 'rg16float':
        return 2;
      case 'rgba16float':
      case 'rgba32float':
      case 'rgba32uint':
      case 'rgba32sint':
        return 8;
      case 'depth24plus':
      case 'depth24plus-stencil8':
        return 4;
      case 'depth32float':
        return 4;
      default:
        return 4;
    }
  };

  if (typeof globalThis.GPUDevice === 'function') {
    const createTexture = GPUDevice.prototype.createTexture;
    if (typeof createTexture === 'function') {
      GPUDevice.prototype.createTexture = function (descriptor) {
        const texture = createTexture.call(this, descriptor);
        try {
          const size = descriptor?.size;
          const width = Array.isArray(size) ? size[0] : size?.width;
          const height = Array.isArray(size) ? size[1] : size?.height;
          const depth = Array.isArray(size) ? size[2] : (size?.depthOrArrayLayers ?? 1);
          if (width && height) {
            perf.gpuTextureBytes +=
              width * height * (depth || 1) * bytesPerPixel(descriptor.format);
          }
        } catch {
          // Estimates are best-effort; a missing descriptor must not break the app.
        }
        return texture;
      };
    }

    const createBuffer = GPUDevice.prototype.createBuffer;
    if (typeof createBuffer === 'function') {
      GPUDevice.prototype.createBuffer = function (descriptor) {
        const buffer = createBuffer.call(this, descriptor);
        if (typeof descriptor?.size === 'number') perf.gpuBufferBytes += descriptor.size;
        return buffer;
      };
    }
  }

  perf.snapshot = () => ({
    presentAt: perf.presentAt,
    wasmCompileMs: perf.wasmCompileMs,
    wasmReadyMs: perf.wasmReadyMs,
    wasmDownloadMs: perf.wasmDownloadMs,
    wasmStreamBytes: perf.wasmStreamBytes,
    wasmInitialBytes: perf.wasmInitialBytes,
    wasmMemoryBytes: perf.wasmMemory?.buffer?.byteLength ?? null,
    coverBitmaps: perf.coverBitmaps,
    decodedCoverBytes: perf.decodedCoverBytes,
    imageBitmaps: perf.imageBitmaps,
    decodedImageBytes: perf.decodedImageBytes,
    readbackBytes: perf.readbackBytes,
    readbackCalls: perf.readbackCalls,
    gpuTextureBytes: perf.gpuTextureBytes,
    gpuBufferBytes: perf.gpuBufferBytes,
    adapterRequests: perf.adapterRequests,
    authBeforeBytes: perf.authBeforeBytes,
    authAfterBytes: perf.authAfterBytes,
    progress: perf.progress,
    resources: performance.getEntriesByType('resource').map((entry) => ({
      name: entry.name,
      transferSize: entry.transferSize,
      encodedBodySize: entry.encodedBodySize,
      decodedBodySize: entry.decodedBodySize,
      duration: entry.duration,
    })),
  });
})();
