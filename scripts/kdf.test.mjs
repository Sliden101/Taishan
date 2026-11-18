import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import vm from 'node:vm';
import test from 'node:test';

async function worker() {
  const source = await readFile(new URL('../web/kdf_worker.js', import.meta.url), 'utf8');
  const self = { close() {}, postMessage() {} };
  const context = vm.createContext({
    self,
    WebAssembly,
    TextEncoder,
    Uint8Array,
    Error,
    String,
    Number,
    console,
  });
  vm.runInContext(source, context);
  return self;
}

test('the verifier wasm matches the Taishan contract', async () => {
  const wasm = await readFile(new URL('../web/kdf.wasm', import.meta.url));
  const self = await worker();
  assert.equal(
    await self.taishanKdfDerive(wasm, 'lanternlight', '11111111111111111111111111111111'),
    '2c3d6e8be444e17cfc3838957d40739ba04342a4a346317cce1a6580bbb4f72b',
  );
});

test('the verifier worker rejects a bad salt without a fallback', async () => {
  const wasm = await readFile(new URL('../web/kdf.wasm', import.meta.url));
  const self = await worker();
  await assert.rejects(
    self.taishanKdfDerive(wasm, 'lanternlight', 'not-a-salt'),
    /invalid salt/,
  );
});
