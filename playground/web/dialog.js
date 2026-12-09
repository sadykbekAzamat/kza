// File dialogs for a running program (файл_ашу_терезесі). The worker asks the page, then
// waits on a SharedArrayBuffer until the page answers: the chosen file's name and bytes, or
// a cancel. Needs cross-origin isolation, like the input of programs that draw.

const HEADER = 16; // Int32: state (0 waiting, 1 a file, 2 cancelled), name length, data length
const CAPACITY = 8 << 20; // the largest file the page passes (8 MB)
const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** A new buffer for one run, or null when the browser cannot share memory with workers. */
export function newDialogBuffer() {
  const shared = typeof SharedArrayBuffer === 'function' && self.crossOriginIsolated;
  return shared ? new SharedArrayBuffer(HEADER + CAPACITY) : null;
}

/** The page: answers with a file (name, bytes), or `null` for a cancel. */
export function answerDialog(buffer, file) {
  const ints = new Int32Array(buffer, 0, 4);
  const bytes = new Uint8Array(buffer, HEADER, CAPACITY);
  if (file && file.data.length + encoder.encode(file.name).length <= CAPACITY) {
    const name = encoder.encode(file.name);
    bytes.set(name, 0);
    bytes.set(file.data, name.length);
    Atomics.store(ints, 1, name.length);
    Atomics.store(ints, 2, file.data.length);
    Atomics.store(ints, 0, 1);
  } else {
    Atomics.store(ints, 0, 2);
  }
  Atomics.notify(ints, 0);
}

/** The worker: waits for the page's answer; `{name, data}` (data as base64) or `{cancel}`. */
export function waitForDialog(buffer) {
  const ints = new Int32Array(buffer, 0, 4);
  Atomics.wait(ints, 0, 0);
  const state = Atomics.load(ints, 0);
  Atomics.store(ints, 0, 0);
  if (state !== 1) return { cancel: true };
  const bytes = new Uint8Array(buffer, HEADER, CAPACITY);
  const nameLength = Atomics.load(ints, 1);
  const dataLength = Atomics.load(ints, 2);
  const name = decoder.decode(bytes.slice(0, nameLength));
  let binary = '';
  const data = bytes.subarray(nameLength, nameLength + dataLength);
  for (let i = 0; i < data.length; i += 0x8000) {
    binary += String.fromCharCode.apply(null, data.subarray(i, i + 0x8000));
  }
  return { name, data: btoa(binary) };
}
