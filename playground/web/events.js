// Input for a running program. The page writes events — lines in the words of a headless
// script without frame numbers, like "тінтуір 12 30" or "таңба 1241" — into a
// SharedArrayBuffer; the worker takes them at each frame, or waits for them, while the
// program runs. Needs cross-origin isolation (sw.js gives it on GitHub Pages).

const HEADER = 16; // Int32: bytes written, bytes read, a signal, an idle cell
const CAPACITY = 1 << 16;
const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** A new buffer for one run, or null when the browser cannot share memory with workers. */
export function newEventBuffer() {
  const shared = typeof SharedArrayBuffer === 'function' && self.crossOriginIsolated;
  return shared ? new SharedArrayBuffer(HEADER + CAPACITY) : null;
}

export class Events {
  constructor(buffer) {
    this.ints = new Int32Array(buffer, 0, 4);
    this.bytes = new Uint8Array(buffer, HEADER, CAPACITY);
  }

  /** The page: one event. Dropped if the program has not read the last 64 KB. */
  push(line) {
    const data = encoder.encode(line + '\n');
    const written = Atomics.load(this.ints, 0);
    const read = Atomics.load(this.ints, 1);
    if (written - read + data.length > CAPACITY) return;
    for (let i = 0; i < data.length; i++) this.bytes[(written + i) % CAPACITY] = data[i];
    Atomics.store(this.ints, 0, written + data.length);
    Atomics.add(this.ints, 2, 1);
    Atomics.notify(this.ints, 2);
  }

  /** The worker: everything written since the last call. */
  take() {
    const written = Atomics.load(this.ints, 0);
    const read = Atomics.load(this.ints, 1);
    if (written === read) return '';
    const out = new Uint8Array(written - read);
    for (let i = 0; i < out.length; i++) out[i] = this.bytes[(read + i) % CAPACITY];
    Atomics.store(this.ints, 1, written);
    return decoder.decode(out);
  }

  /** The worker: waits until there is something to take, at most `ms` (0.10: оқиға_күт(мс)). */
  waitForInput(ms = Infinity) {
    const signal = Atomics.load(this.ints, 2);
    if (Atomics.load(this.ints, 0) === Atomics.load(this.ints, 1)) {
      Atomics.wait(this.ints, 2, signal, ms);
    }
  }

  /** The worker: sleeps without keeping the processor busy. */
  sleep(ms) {
    if (ms > 0) Atomics.wait(this.ints, 3, 0, ms);
  }
}
