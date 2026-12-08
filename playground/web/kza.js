// Runs KZA programs with kza.wasm (the interpreter compiled to WebAssembly). Used by the
// playground's worker and by test.mjs in Node.

const encoder = new TextEncoder();

/** The interpreter's version, e.g. "0.3.0". */
export function version(module) {
  const instance = instantiate(module, () => {}, () => 0, () => {}, null);
  const { memory, kza_version_ptr, kza_version_len } = instance.exports;
  return new TextDecoder().decode(
    new Uint8Array(memory.buffer, kza_version_ptr(), kza_version_len()),
  );
}

/**
 * `ui`: where a program's window goes, or null for none. `open(width, height, title)` returns
 * the pixels per point (0: no window); `frame(rgba, width, height, wait)` shows the picture
 * (a Uint8ClampedArray, copied) and returns the next frame's input as event lines (see
 * src/lib.rs); `close()`.
 */
function instantiate(module, write, now, sleep, ui) {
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
      kza_host_ui_open(width, height, titlePtr, titleLen) {
        if (!ui) return 0;
        const title = new TextDecoder().decode(new Uint8Array(memory.buffer, titlePtr, titleLen));
        return ui.open(width, height, title) || 0;
      },
      kza_host_ui_frame(rgbaPtr, width, height, wait, outPtr, outLen) {
        const rgba = new Uint8ClampedArray(memory.buffer.slice(rgbaPtr, rgbaPtr + width * height * 4));
        const events = encoder.encode(ui.frame(rgba, width, height, wait !== 0) || '');
        const n = Math.min(events.length, outLen);
        new Uint8Array(memory.buffer, outPtr, n).set(events.subarray(0, n));
        return n;
      },
      kza_host_ui_close() {
        if (ui) ui.close();
      },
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
export function run(module, source, input, { write, now = () => Date.now(), sleep, ui = null }) {
  const instance = instantiate(module, write, now, sleep, ui);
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
