// Taishan browser source worker. Reuses one compiled plugin wasm module across chapter calls.
// The plugin sees only `taishan.http_get`; credentials stay in this worker.

let memory;
let instance;
let source = "";
let hosts = [];
let base = "";
let token = "";

const decoder = new TextDecoder();
const encoder = new TextEncoder();

function pack(ptr, len) {
  return (BigInt(ptr) << 32n) | BigInt(len);
}

function unpack(value) {
  const big = BigInt(value);
  return [Number(big >> 32n), Number(big & 0xffffffffn)];
}

function readString(ptr, len) {
  return decoder.decode(new Uint8Array(memory.buffer, ptr, len));
}

function writeString(text) {
  const bytes = encoder.encode(text);
  const ptr = instance.exports.taishan_alloc(bytes.length);
  if (!ptr) throw new Error("source allocation failed");
  new Uint8Array(memory.buffer, ptr, bytes.length).set(bytes);
  return pack(ptr, bytes.length);
}

function hostAllowed(url) {
  let parsed;
  try {
    parsed = new URL(url);
  } catch (_) {
    return false;
  }
  if (parsed.protocol !== "https:") return false;
  const host = parsed.hostname.toLowerCase();
  if (!host || host === "localhost" || host.endsWith(".localhost")) return false;
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(host) || host.includes(":")) return false;
  return hosts.some((allowed) => {
    const rule = String(allowed).toLowerCase();
    if (rule.startsWith("*.")) return host.endsWith(rule.slice(1)) && host !== rule.slice(2);
    return host === rule;
  });
}

function httpGet(ptr, len) {
  const url = readString(ptr, len);
  if (!hostAllowed(url)) {
    return writeString(JSON.stringify({ error: "source host is not allowed" }));
  }
  const xhr = new XMLHttpRequest();
  try {
    xhr.open("POST", `${base}/api/fetch`, false);
    xhr.setRequestHeader("Content-Type", "application/json");
    xhr.setRequestHeader("Authorization", `Bearer ${token}`);
    xhr.send(JSON.stringify({ source, url }));
  } catch (error) {
    return writeString(JSON.stringify({ error: String(error) }));
  }
  if (xhr.status < 200 || xhr.status >= 300) {
    let message = `source proxy answered ${xhr.status}`;
    try {
      const body = JSON.parse(xhr.responseText);
      if (body && body.error) message = body.error;
    } catch (_) {}
    return writeString(JSON.stringify({ error: message }));
  }
  return writeString(xhr.responseText);
}

self.onmessage = async (event) => {
  try {
    const data = event.data;
    source = data.source;
    hosts = data.hosts || [];
    base = String(data.base || "").replace(/\/+$/, "");
    token = data.token;
    if (!instance || data.wasm) {
      const result = await WebAssembly.instantiate(data.wasm, {
        taishan: { http_get: httpGet },
      });
      instance = result.instance;
      memory = instance.exports.memory;
      if (
        !memory ||
        !instance.exports.taishan_alloc ||
        !instance.exports.taishan_dealloc ||
        !instance.exports.taishan_dispatch
      ) {
        throw new Error("source does not implement the Taishan web ABI");
      }
      if (memory.buffer.byteLength > 256 * 1024 * 1024) {
        throw new Error("source memory limit exceeded");
      }
      if (instance.exports.taishan_abi_version() !== 1) {
        throw new Error("source web ABI is incompatible");
      }
    }
    const request = encoder.encode(data.request);
    const requestPtr = instance.exports.taishan_alloc(request.length);
    if (!requestPtr) throw new Error("source allocation failed");
    new Uint8Array(memory.buffer, requestPtr, request.length).set(request);
    const packed = instance.exports.taishan_dispatch(requestPtr, request.length);
    instance.exports.taishan_dealloc(requestPtr, request.length);
    if (memory.buffer.byteLength > 256 * 1024 * 1024) {
      throw new Error("source memory limit exceeded");
    }
    const [ptr, len] = unpack(packed);
    const response = readString(ptr, len);
    instance.exports.taishan_dealloc(ptr, len);
    const parsed = JSON.parse(response);
    if (!parsed || parsed.ok !== true) {
      self.postMessage({ ok: false, error: String(parsed?.error || "The source failed") });
      return;
    }
    self.postMessage({ ok: true, data: parsed.data ?? null });
  } catch (error) {
    self.postMessage({ ok: false, error: String(error) });
  }
};
