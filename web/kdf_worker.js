// Derives Taishan's Argon2id verifier in a short-lived Worker. The module's 64 MiB Argon2
// workspace grows this worker's memory, never the reader's main wasm heap.
const OUTPUT_LEN = 32;

function hexToBytes(hex) {
  if (typeof hex !== 'string' || hex.length % 2 !== 0 || /[^0-9a-f]/i.test(hex)) {
    throw new Error('The sync server sent an invalid salt');
  }
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < bytes.length; i += 1) {
    bytes[i] = Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  }
  return bytes;
}

function bytesToHex(bytes) {
  return [...bytes].map((byte) => byte.toString(16).padStart(2, '0')).join('');
}

async function derive(wasm, password, saltHex) {
  const salt = hexToBytes(saltHex);
  if (salt.length !== 16) throw new Error('The sync server sent an invalid salt');
  const { instance } = await WebAssembly.instantiate(new Uint8Array(wasm), {});
  const exports = instance.exports;
  const passwordBytes = new TextEncoder().encode(password);
  const passwordPtr = exports.taishan_kdf_alloc(passwordBytes.length);
  const saltPtr = exports.taishan_kdf_alloc(salt.length);
  const outPtr = exports.taishan_kdf_alloc(OUTPUT_LEN);
  try {
    new Uint8Array(exports.memory.buffer, passwordPtr, passwordBytes.length).set(
      passwordBytes,
    );
    new Uint8Array(exports.memory.buffer, saltPtr, salt.length).set(salt);
    const code = exports.taishan_kdf_derive(
      passwordPtr,
      passwordBytes.length,
      saltPtr,
      salt.length,
      outPtr,
    );
    if (code !== 0) throw new Error(`The account key could not be derived (${code})`);
    return bytesToHex(new Uint8Array(exports.memory.buffer, outPtr, OUTPUT_LEN).slice());
  } finally {
    exports.taishan_kdf_dealloc(passwordPtr, passwordBytes.length);
    exports.taishan_kdf_dealloc(saltPtr, salt.length);
    exports.taishan_kdf_dealloc(outPtr, OUTPUT_LEN);
  }
}

// Exposed for the contract test; the worker itself only uses `onmessage`.
self.taishanKdfDerive = derive;

self.onmessage = async (event) => {
  const { wasm, password, salt } = event.data ?? {};
  try {
    const verifier = await derive(wasm, password, salt);
    self.postMessage({ ok: true, verifier });
  } catch (error) {
    self.postMessage({ ok: false, error: String(error?.message ?? error) });
  } finally {
    self.close();
  }
};
