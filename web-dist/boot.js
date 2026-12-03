const boot = document.getElementById('boot');
const copy = document.getElementById('boot-copy');
const unsupported = document.getElementById('unsupported');
const title = document.getElementById('boot-title');
const progress = document.getElementById('boot-progress');
const progressFill = progress.querySelector('span');
const status = document.getElementById('boot-status');
const retry = document.getElementById('boot-retry');
let lastPercent = -1;
let lastAnnounced = -1;

retry.addEventListener('click', () => {
  location.reload();
});

function setIndeterminate(label) {
  progress.dataset.state = 'indeterminate';
  progress.removeAttribute('aria-valuenow');
  progressFill.style.transform = '';
  status.textContent = label;
}
function setProgress(received, total) {
  const ratio = total > 0 ? Math.min(1, received / total) : 0;
  const percent = Math.round(ratio * 100);
  if (percent === lastPercent) return;
  lastPercent = percent;
  progress.dataset.state = 'determinate';
  progress.setAttribute('aria-valuenow', String(percent));
  progressFill.style.transform = `scaleX(${ratio})`;
  if (percent === 100 || lastAnnounced < 0 || percent - lastAnnounced >= 5) {
    lastAnnounced = percent;
    status.textContent = `Downloading Taishan… ${percent}%`;
  }
}
function countedResponse(response, total) {
  const reader = response.body.getReader();
  let received = 0;
  const stream = new ReadableStream({
    async pull(controller) {
      const { done, value } = await reader.read();
      if (done) {
        controller.close();
        return;
      }
      received += value.byteLength;
      setProgress(received, total);
      controller.enqueue(value);
    },
    cancel(reason) {
      return reader.cancel(reason);
    },
  });
  const headers = new Headers(response.headers);
  headers.delete('content-encoding');
  headers.delete('content-length');
  return new Response(stream, {
    status: response.status,
    statusText: response.statusText,
    headers,
  });
}
// The page probe and Rune's wgpu both ask for an adapter; cache the first request so
// Rune reuses it instead of creating a second one.
let adapterPromise;
if (navigator.gpu) {
  const requestAdapter = navigator.gpu.requestAdapter.bind(navigator.gpu);
  navigator.gpu.requestAdapter = (...args) =>
    (adapterPromise ??= requestAdapter(...args));
}
async function hasAdapter() {
  if (!navigator.gpu) return false;
  try {
    return !!(await navigator.gpu.requestAdapter({ powerPreference: 'low-power' }));
  } catch (_) {
    return false;
  }
}

function showFailure(heading, message) {
  boot.hidden = false;
  title.textContent = heading;
  copy.textContent = message;
  progress.hidden = true;
  status.hidden = true;
  retry.hidden = false;
}

if (!(await hasAdapter())) {
  showFailure(
    'WebGPU adapter unavailable',
    'Enable hardware acceleration and WebGPU, then reload. Chrome/Edge users can check chrome://gpu and try chrome://flags/#enable-unsafe-webgpu.',
  );
  unsupported.hidden = false;
} else {
  document.addEventListener('runepresent', () => { boot.hidden = true; }, { once: true });
  try {
    const modulePromise = import('./app.js?v=42d1dd9d86de');
    const wasmLink = document.querySelector(
      'link[rel="preload"][as="fetch"][type="application/wasm"]',
    );
    const knownBytes = Number(
      wasmLink?.dataset.wasmDecodedBytes || wasmLink?.dataset.wasmBytes || 0,
    );
    let wasmResponse = null;
    let wasmTotal = 0;
    if (wasmLink && window.ReadableStream) {
      try {
        wasmResponse = await fetch(wasmLink.href);
        if (!wasmResponse.ok) throw new Error(`HTTP ${wasmResponse.status}`);
        const encoded = wasmResponse.headers.get('content-encoding');
        const length = Number(wasmResponse.headers.get('content-length') || 0);
        wasmTotal = knownBytes || (!encoded ? length : 0);
        if (!wasmResponse.body || !wasmTotal) {
          wasmResponse = wasmResponse.body ? wasmResponse : null;
          setIndeterminate('Downloading Taishan…');
        } else {
          setProgress(0, wasmTotal);
          wasmResponse = countedResponse(wasmResponse, wasmTotal);
        }
      } catch (error) {
        setIndeterminate('Starting Taishan…');
        wasmResponse = null;
      }
    } else {
      setIndeterminate('Starting Taishan…');
    }
    const { default: init, start_web } = await modulePromise;
    let initialized = false;
    if (wasmResponse) {
      try {
        await init({ module_or_path: wasmResponse });
        initialized = true;
      } catch (error) {
        // A host that serves the precompressed file without its Content-Encoding lands
        // here; the plain module is the fallback.
        console.warn('Precompressed wasm failed; using the plain module.', error);
        setIndeterminate('Starting Taishan…');
      }
    }
    if (!initialized) await init();
    if (progress.dataset.state === 'determinate') status.textContent = 'Starting Taishan…';
    else setIndeterminate('Starting Taishan…');
    await start_web();
  } catch (error) {
    showFailure(
      'Could not start Taishan',
      'Taishan could not finish loading. Check your connection, then reload to try again.',
    );
    console.error(error);
  }
}
