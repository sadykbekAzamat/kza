// Runs one KZA program at a time, off the page's thread, so that a long or endless program
// never freezes the page (the page stops it by ending this worker). A program that draws
// sends each frame to the page as a message (the page puts it on its canvas: an
// OffscreenCanvas would show nothing while the program keeps this worker busy) and gets its
// input through events.js.

import { run, version, busySleep } from './kza.js';
import { Events } from './events.js';
import { waitForDialog } from './dialog.js';
import { Media } from './media.js';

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

/** The program's windows: a canvas each on the page (0.10: several). */
function pageWindow(events, scale) {
  return {
    open(width, height, title, number = 1, owner = 0) {
      postMessage({ type: 'window', number, owner, width, height, title, input: events !== null });
      return scale;
    },
    frame(pictures, wait) {
      const shown = pictures.map(({ number, rgba, width, height }) => ({ number, width, height, rgba: rgba.buffer }));
      postMessage({ type: 'frame', pictures: shown }, shown.map((p) => p.rgba));
      if (!events) {
        // No input without shared memory: frames still go on, and timers keep their time.
        busySleep(typeof wait === 'number' ? wait : 1000 / 60);
        return '';
      }
      if (wait === false) events.sleep(1000 / 60);
      else events.waitForInput(wait === true ? Infinity : wait);
      return events.take();
    },
    close(number = 1) {
      postMessage({ type: 'window-close', number });
    },
    act(words, number = 1) {
      postMessage({ type: 'window-act', number, words });
    },
  };
}

/** The page's cameras, microphone and speakers (0.10): asked by messages, answered and fed
 * through shared memory (media.js). Without shared memory there are none. */
function pageMedia(buffer) {
  if (!buffer) return null;
  const media = new Media(buffer);
  return {
    ask(request) {
      postMessage({ type: 'media', request });
      return media.waitForAnswer();
    },
    frame: (camera, seen) => media.frame(camera, seen),
    takeSamples: (max) => media.takeSamples(max),
    play(channels, rate, bits, bytes) {
      postMessage({ type: 'media-play', channels, rate, bits, data: bytes.buffer }, [bytes.buffer]);
    },
    stop() {
      postMessage({ type: 'media-stop' });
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

/** The browser's name and version, and the system it runs on: «Chrome 131 · macOS». */
function browserVersion() {
  const data = navigator.userAgentData;
  if (data) {
    const brand = data.brands.find((b) => !/Not.?A.?Brand|Chromium/i.test(b.brand)) || data.brands[0];
    return `${brand ? `${brand.brand} ${brand.version}` : 'Браузер'} · ${data.platform}`;
  }
  const ua = navigator.userAgent;
  const found = ua.match(/(Firefox|Edg|OPR|Chrome|Version)\/(\d+)/);
  const name = found ? { Edg: 'Edge', OPR: 'Opera', Version: 'Safari' }[found[1]] || found[1] : 'Браузер';
  const system = /Windows/.test(ua) ? 'Windows' : /Mac OS X|Macintosh/.test(ua) ? 'macOS'
    : /Android/.test(ua) ? 'Android' : /iPhone|iPad/.test(ua) ? 'iOS' : /Linux/.test(ua) ? 'Linux' : '';
  return `${name}${found ? ` ${found[2]}` : ''}${system ? ` · ${system}` : ''}`;
}

/** What the program learns about the system: the worker's own navigator, and what only the
 * page knows (the battery, the screen), sent with the program. Nobody's name: компьютер_аты
 * and пайдаланушы_аты are "" (the program does not ask). */
function pageSystem(facts) {
  const yes = (v) => (v ? 'ақиқат' : 'жалған');
  const answer = (name) => {
    switch (name) {
      case 'батарея_деңгейі': return facts.battery ?? -1;
      case 'қуатқа_қосулы_ма': return yes(facts.charging ?? true);
      case 'желі_бар_ма': return yes(navigator.onLine);
      case 'жүйе_нұсқасы': return browserVersion();
      case 'жүйе_тілі': return navigator.language || '';
      case 'экран_ені': return facts.screenWidth ?? 0;
      case 'экран_биіктігі': return facts.screenHeight ?? 0;
      case 'процессор_саны': return navigator.hardwareConcurrency || 1;
      // Chrome's estimate in GB (0.25 to 8); other browsers do not say.
      case 'жад_көлемі': return navigator.deviceMemory ? Math.round(navigator.deviceMemory * 1024) : -1;
      default: return '';
    }
  };
  // жүйеде_аш: the page opens a new tab (a worker cannot).
  answer.open = (address) => postMessage({ type: 'open', address });
  return answer;
}

onmessage = async ({ data: { source, input, window: canDraw, events, scale, files, dialogs, facts, media } }) => {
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
      system: pageSystem(facts || {}),
      media: pageMedia(media),
      // буферге_жаз: the page copies the text to the system's clipboard.
      clipboard: (text) => postMessage({ type: 'clipboard', text }),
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
