// Runs KZA programs with kza.wasm (the interpreter compiled to WebAssembly). Used by the
// playground's worker and by test.mjs in Node.

const encoder = new TextEncoder();

/** The interpreter's version, e.g. "0.3.0". */
export function version(module) {
  const instance = instantiate(module, () => {}, () => 0, () => {});
  const { memory, kza_version_ptr, kza_version_len } = instance.exports;
  return new TextDecoder().decode(
    new Uint8Array(memory.buffer, kza_version_ptr(), kza_version_len()),
  );
}

function instantiate(module, write, now, sleep) {
  let memory;
  const decoders = [new TextDecoder(), new TextDecoder()];
  const instance = new WebAssembly.Instance(module, {
    env: {
      kza_host_write(stream, ptr, len) {
        const bytes = new Uint8Array(memory.buffer, ptr, len);
        write(stream, decoders[stream].decode(bytes, { stream: true }));
      },
      kza_host_now: () => now(),
      kza_host_sleep: (ms) => sleep(ms),
    },
  });
  memory = instance.exports.memory;
  return instance;
}

/**
 * Runs `source` with `input` as the lines `оқы` reads. `write(stream, text)` receives the
 * output (stream 0) and error reports (stream 1) as they come. Returns 0 when the program
 * ran to its end, 1 after an error. Every run gets a fresh instance, so nothing carries over.
 */
export function run(module, source, input, { write, now = () => Date.now(), sleep }) {
  const instance = instantiate(module, write, now, sleep);
  const { memory, kza_alloc, kza_run } = instance.exports;
  const pass = (text) => {
    const bytes = encoder.encode(text);
    const ptr = kza_alloc(bytes.length);
    new Uint8Array(memory.buffer, ptr, bytes.length).set(bytes);
    return [ptr, bytes.length];
  };
  const [sourcePtr, sourceLen] = pass(source);
  const [inputPtr, inputLen] = pass(input);
  return kza_run(sourcePtr, sourceLen, inputPtr, inputLen);
}

/** Waits by keeping busy: a worker has nothing else to do meanwhile. */
export function busySleep(ms) {
  const end = performance.now() + ms;
  while (performance.now() < end) {
    // waiting
  }
}
