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
 * `http(request)`: makes an HTTP request at once and returns the answer, or null for none.
 * `request`: `{method, url, headers: [[name, value]…], body, timeout}`; the answer:
 * `{status, headers: "name: value\n…", body}`, or `{failed: true}`, `{timeout: true}`.
 *
 * `ui`: where a program's windows go, or null for none. `open(width, height, title, number,
 * owner)` opens window `number` (1, 2, …; `owner`: the window it belongs to, 0 for none) and
 * returns the pixels per point (0: no window); `frame(pictures, wait)` shows the open
 * windows' pictures — `[{number, rgba, width, height}]`, `rgba` a Uint8ClampedArray (copied)
 * — and returns the next frame's input as event lines, `@k ` before window k's when k is not
 * 1 (see src/lib.rs); `close(number)`; `act(words, number)` — `атауы <title>`, `кішірейт`, …
 * (see session.rs).
 *
 * `clipboard(text)`: what the program put on its clipboard (`буферге_жаз`), for the page to
 * copy; text the user pastes comes as a `буфер` input line.
 *
 * `media` (0.10): the page's cameras, microphone and speakers — `ask(request)` gives the answer
 * to `cameras`, `camera_on N`, `camera_off N`, `mic_on`, `mic_off` (names a line each, or `ok`,
 * `permission`, `none`, `failed`); `frame(camera, seen)` the newest frame `{number, width,
 * height, rgba}` when its number is not `seen`; `takeSamples(max)` the microphone's samples
 * since the last call (an Int16Array, 44 100 Hz); `play(channels, rate, bits, bytes)`, `stop()`.
 *
 * `system(name)`: the answer of `батарея_деңгейі()`, `желі_бар_ма()`, `жүйе_тілі()`,
 * `экран_ені()`, `процессор_саны()`, `жад_көлемі()` (MB) … as text (`"57"`, `"ақиқат"`,
 * `"kk-KZ"`); `""` when the browser does not say. `system.open(address)`:
 * `жүйеде_аш` — the page opens a new tab.
 */
function instantiate(module, write, now, sleep, ui, http = null, files = null, dialog = null, clipboard = null, system = null, media = null) {
  let memory;
  let fact = new Uint8Array(0);
  let answer = new Uint8Array(0);
  let kept = new Uint8Array(0);
  let chosen = new Uint8Array(0);
  let pictures = [];
  let mediaAnswer = new Uint8Array(0);
  const decoders = [new TextDecoder(), new TextDecoder()];
  const instance = new WebAssembly.Instance(module, {
    env: {
      kza_host_write(stream, ptr, len) {
        const bytes = new Uint8Array(memory.buffer, ptr, len);
        write(stream, decoders[stream].decode(bytes, { stream: true }));
      },
      kza_host_now: () => now(),
      kza_host_sleep: (ms) => sleep(ms),
      kza_host_ui_open(number, owner, width, height, titlePtr, titleLen) {
        if (!ui) return 0;
        const title = new TextDecoder().decode(new Uint8Array(memory.buffer, titlePtr, titleLen));
        return ui.open(width, height, title, number, owner) || 0;
      },
      kza_host_ui_picture(number, rgbaPtr, width, height) {
        const rgba = new Uint8ClampedArray(memory.buffer.slice(rgbaPtr, rgbaPtr + width * height * 4));
        pictures.push({ number, rgba, width, height });
      },
      kza_host_ui_frame(wait, outPtr, outLen) {
        const shown = pictures;
        pictures = [];
        // false: a frame; true: until input comes; a number: at most that many ms.
        const limit = wait < 0 ? false : wait === Infinity ? true : wait;
        const events = encoder.encode(ui.frame(shown, limit) || '');
        const n = Math.min(events.length, outLen);
        new Uint8Array(memory.buffer, outPtr, n).set(events.subarray(0, n));
        return n;
      },
      kza_host_ui_close(number) {
        if (ui) ui.close(number);
      },
      kza_host_ui_act(number, wordsPtr, wordsLen) {
        if (ui && ui.act) ui.act(new TextDecoder().decode(new Uint8Array(memory.buffer, wordsPtr, wordsLen)), number);
      },
      kza_host_http(requestPtr, requestLen) {
        const request = JSON.parse(new TextDecoder().decode(new Uint8Array(memory.buffer, requestPtr, requestLen)));
        answer = encoder.encode(JSON.stringify(http ? http(request) : { unavailable: true }));
        return answer.length;
      },
      kza_host_http_take(outPtr) {
        new Uint8Array(memory.buffer, outPtr, answer.length).set(answer);
      },
      kza_host_files() {
        kept = encoder.encode(JSON.stringify(files ? files.load() : {}));
        return kept.length;
      },
      kza_host_files_take(outPtr) {
        new Uint8Array(memory.buffer, outPtr, kept.length).set(kept);
      },
      kza_host_dialog(kindPtr, kindLen, argumentPtr, argumentLen) {
        const text = (ptr, len) => new TextDecoder().decode(new Uint8Array(memory.buffer, ptr, len));
        const result = dialog ? dialog(text(kindPtr, kindLen), text(argumentPtr, argumentLen)) : { unavailable: true };
        chosen = encoder.encode(JSON.stringify(result));
        return chosen.length;
      },
      kza_host_dialog_take(outPtr) {
        new Uint8Array(memory.buffer, outPtr, chosen.length).set(chosen);
      },
      kza_host_system(namePtr, nameLen) {
        const name = new TextDecoder().decode(new Uint8Array(memory.buffer, namePtr, nameLen));
        fact = encoder.encode(system ? String(system(name) ?? '') : '');
        return fact.length;
      },
      kza_host_system_take(outPtr) {
        new Uint8Array(memory.buffer, outPtr, fact.length).set(fact);
      },
      kza_host_open(addressPtr, addressLen) {
        if (system && system.open) system.open(new TextDecoder().decode(new Uint8Array(memory.buffer, addressPtr, addressLen)));
      },
      kza_host_media(requestPtr, requestLen) {
        const request = new TextDecoder().decode(new Uint8Array(memory.buffer, requestPtr, requestLen));
        mediaAnswer = encoder.encode(media ? media.ask(request) : '');
        return mediaAnswer.length;
      },
      kza_host_media_take(outPtr) {
        new Uint8Array(memory.buffer, outPtr, mediaAnswer.length).set(mediaAnswer);
      },
      kza_host_camera_frame(index, seen, outPtr, cap) {
        const frame = media && media.frame(index, seen);
        if (!frame || 8 + frame.rgba.length > cap) return -1;
        const out = new DataView(memory.buffer, outPtr, 8);
        out.setUint32(0, frame.width, true);
        out.setUint32(4, frame.height, true);
        new Uint8Array(memory.buffer, outPtr + 8, frame.rgba.length).set(frame.rgba);
        return frame.number;
      },
      kza_host_mic_take(outPtr, cap) {
        const samples = media ? media.takeSamples(cap) : new Int16Array(0);
        new Int16Array(memory.buffer, outPtr, samples.length).set(samples);
        return samples.length;
      },
      kza_host_play(channels, rate, bits, dataPtr, dataLen) {
        if (media) media.play(channels, rate, bits, new Uint8Array(memory.buffer.slice(dataPtr, dataPtr + dataLen)));
      },
      kza_host_play_stop() {
        if (media) media.stop();
      },
      kza_host_clipboard(textPtr, textLen) {
        if (clipboard) clipboard(new TextDecoder().decode(new Uint8Array(memory.buffer, textPtr, textLen)));
      },
      kza_host_file_save(pathPtr, pathLen, dataPtr, dataLen, present) {
        if (!files) return;
        const path = new TextDecoder().decode(new Uint8Array(memory.buffer, pathPtr, pathLen));
        let data = null;
        if (present) {
          let binary = '';
          for (const byte of new Uint8Array(memory.buffer, dataPtr, dataLen)) binary += String.fromCharCode(byte);
          data = btoa(binary);
        }
        files.save(path, data);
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
export function run(
  module,
  source,
  input,
  { write, now = () => Date.now(), sleep, ui = null, http = null, files = null, dialog = null, clipboard = null, system = null, media = null },
) {
  const instance = instantiate(module, write, now, sleep, ui, http, files, dialog, clipboard, system, media);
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
