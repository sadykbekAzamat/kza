// Cameras, the microphone and sound for a running program (0.10, docs/MEDIA.md). The page has
// the devices (getUserMedia, an AudioContext); the worker asks the page — and waits for its
// answer, as with file dialogs — and reads the newest camera frame and the microphone's
// samples from a SharedArrayBuffer the page fills.
//
// The buffer: Int32 [state (0 waiting, 1 answered), the answer's length] and the answer (UTF-8);
// the camera: Int32 [number, width, height, camera] and RGBA pixels — the number is odd
// while the page writes (a reader that sees it change tries again later); the microphone: a
// ring of 16-bit samples at 44 100 Hz with Int32 [written, read].

const ANSWER_AT = 16;
const ANSWER_MAX = 4096;
const CAMERA_AT = ANSWER_AT + ANSWER_MAX;
export const FRAME_MAX = 1280 * 720 * 4;
const PIXELS_AT = CAMERA_AT + 16;
const RING_AT = PIXELS_AT + FRAME_MAX;
const RING_SAMPLES = 44100 * 10;
const SAMPLES_AT = RING_AT + 16;
const SIZE = SAMPLES_AT + RING_SAMPLES * 2;
const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** A new buffer for one run, or null when the browser cannot share memory with workers. */
export function newMediaBuffer() {
  const shared = typeof SharedArrayBuffer === 'function' && self.crossOriginIsolated;
  return shared ? new SharedArrayBuffer(SIZE) : null;
}

export class Media {
  constructor(buffer) {
    this.control = new Int32Array(buffer, 0, 4);
    this.answerBytes = new Uint8Array(buffer, ANSWER_AT, ANSWER_MAX);
    this.camera = new Int32Array(buffer, CAMERA_AT, 4);
    this.pixels = new Uint8Array(buffer, PIXELS_AT, FRAME_MAX);
    this.ring = new Int32Array(buffer, RING_AT, 4);
    this.samples = new Int16Array(buffer, SAMPLES_AT, RING_SAMPLES);
  }

  // ---------------------------------------------------------------- the page

  /** Answers the worker's request. */
  answer(text) {
    const bytes = encoder.encode(text).subarray(0, ANSWER_MAX);
    this.answerBytes.set(bytes);
    Atomics.store(this.control, 1, bytes.length);
    Atomics.store(this.control, 0, 1);
    Atomics.notify(this.control, 0);
  }

  /** A camera's newest frame (RGBA, at most FRAME_MAX bytes). */
  putFrame(camera, width, height, rgba) {
    if (width * height * 4 > FRAME_MAX) return;
    const number = Atomics.load(this.camera, 0);
    Atomics.store(this.camera, 0, number + 1); // odd: being written
    Atomics.store(this.camera, 1, width);
    Atomics.store(this.camera, 2, height);
    Atomics.store(this.camera, 3, camera);
    this.pixels.set(rgba.subarray(0, width * height * 4));
    Atomics.store(this.camera, 0, number + 2);
  }

  /** No camera's frames any more. */
  clearFrames() {
    Atomics.store(this.camera, 3, -1);
  }

  /** Samples the microphone heard (Float32, -1 to 1); the oldest go when the ring is full. */
  putSamples(floats) {
    let written = Atomics.load(this.ring, 0);
    for (let i = 0; i < floats.length; i++) {
      const v = Math.max(-1, Math.min(1, floats[i]));
      this.samples[written % RING_SAMPLES] = v < 0 ? v * 32768 : v * 32767;
      written++;
    }
    Atomics.store(this.ring, 0, written);
  }

  // ---------------------------------------------------------------- the worker

  /** Waits for the page's answer to a request just posted. */
  waitForAnswer() {
    Atomics.wait(this.control, 0, 0);
    const length = Atomics.load(this.control, 1);
    Atomics.store(this.control, 0, 0);
    return decoder.decode(this.answerBytes.slice(0, length));
  }

  /** Camera `camera`'s newest frame if its number is not `seen`: {number, width, height, rgba}. */
  frame(camera, seen) {
    const number = Atomics.load(this.camera, 0);
    if (number === 0 || number % 2 === 1 || number / 2 === seen) return null;
    if (Atomics.load(this.camera, 3) !== camera) return null;
    const width = Atomics.load(this.camera, 1);
    const height = Atomics.load(this.camera, 2);
    const rgba = this.pixels.slice(0, width * height * 4);
    if (Atomics.load(this.camera, 0) !== number) return null; // written meanwhile: next time
    return { number: number / 2, width, height, rgba };
  }

  /** The samples heard since the last call, at most `max`. */
  takeSamples(max) {
    const written = Atomics.load(this.ring, 0);
    let read = Atomics.load(this.ring, 1);
    if (written - read > RING_SAMPLES) read = written - RING_SAMPLES; // lost: too slow
    const count = Math.min(max, written - read);
    const out = new Int16Array(count);
    for (let i = 0; i < count; i++) out[i] = this.samples[(read + i) % RING_SAMPLES];
    Atomics.store(this.ring, 1, read + count);
    return out;
  }
}
