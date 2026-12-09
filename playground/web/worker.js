// Runs one KZA program at a time, off the page's thread, so that a long or endless program
// never freezes the page (the page stops it by ending this worker). A program that draws
// sends each frame to the page as a message (the page puts it on its canvas: an
// OffscreenCanvas would show nothing while the program keeps this worker busy) and gets its
// input through events.js.

import { run, version, busySleep } from './kza.js';
import { Events } from './events.js';
import { waitForDialog } from './dialog.js';

const modulePromise = (async () => {
  const response = await fetch('kza.wasm');
  try {
    return await WebAssembly.compileStreaming(response.clone());
  } catch {
    // A server that does not say "application/wasm".
    return WebAssembly.compile(await response.arrayBuffer());
  }
})();

const DEPTH =
  'Орындау қатесі: шақырулар тым терең — браузерде рекурсия тереңдігі шектеулі.\n' +
  'Бағдарламаны компьютерде орындап көріңіз: kzrunb run main.kza';

modulePromise.then(
  (module) => postMessage({ type: 'ready', version: version(module) }),
  (error) => postMessage({ type: 'failed', message: String(error) }),
);

/** The program's window: the page's canvas. */
function pageWindow(events, scale) {
  return {
    open(width, height, title) {
      postMessage({ type: 'window', width, height, title, input: events !== null });
      return scale;
    },
    frame(rgba, width, height, wait) {
      postMessage({ type: 'frame', width, height, rgba: rgba.buffer }, [rgba.buffer]);
      if (!events) {
        busySleep(1000 / 60); // no input without shared memory: frames still go on
        return '';
      }
      if (wait) events.waitForInput();
      else events.sleep(1000 / 60);
      return events.take();
    },
    close() {
      postMessage({ type: 'window-close' });
    },
    act(words) {
      postMessage({ type: 'window-act', words });
    },
  };
}

/**
 * An HTTP request for the program, made at once: a synchronous XMLHttpRequest, which a
 * worker may make. Only servers that allow it (CORS) answer; when the browser refuses or
 * the server is down, it does not say which.
 */
function pageHttp({ method, url, headers, body, timeout }) {
  const x = new XMLHttpRequest();
  const sends = method === 'POST' || method === 'PUT' || method === 'PATCH' || body !== '';
  try {
    x.open(method, url, false);
    x.timeout = timeout;
    let typed = false;
    for (const [name, value] of headers) {
      typed ||= name.toLowerCase() === 'content-type';
      x.setRequestHeader(name, value);
    }
    if (sends && !typed) x.setRequestHeader('Content-Type', 'text/plain; charset=utf-8');
    x.send(sends ? body : null);
  } catch (e) {
    return e.name === 'TimeoutError' ? { timeout: true } : { failed: true };
  }
  const lines = x.getAllResponseHeaders().split(/\r?\n/).filter((l) => l.trim() !== '');
  return { status: x.status, headers: lines.map((l) => l + '\n').join(''), body: x.responseText };
}

onmessage = async ({ data: { source, input, window: canDraw, events, scale, files, dialogs } }) => {
  const module = await modulePromise;
  const queue = events ? new Events(events) : null;
  const write = (stream, text) => postMessage({ type: 'write', stream, text });
  let code;
  try {
    code = run(module, source, input, {
      write,
      sleep: queue ? (ms) => queue.sleep(ms) : busySleep,
      ui: canDraw ? pageWindow(queue, scale || 1) : null,
      http: pageHttp,
      // The data folders (деректер_бумасы): the page keeps them in localStorage.
      files: {
        load: () => files || {},
        save: (path, data) => postMessage({ type: 'file', path, data }),
      },
      // файл_ашу_терезесі: the page asks the user; the program waits for the answer.
      dialog: (kind, argument) => {
        if (!dialogs) return { unavailable: true };
        postMessage({ type: 'dialog', kind, argument });
        return waitForDialog(dialogs);
      },
    });
  } catch (error) {
    // The interpreter itself stopped: too deep a recursion for the browser, or a bug.
    const message = error instanceof RangeError ? DEPTH : `Ішкі қате: ${error.message}`;
    write(1, `\n${message}\n`);
    code = 1;
  }
  postMessage({ type: 'done', code });
};
