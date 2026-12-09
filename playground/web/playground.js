// The playground page: an editor with highlighting, examples, sharing, and a worker that
// runs the program (worker.js).

import { EXAMPLES } from './examples.js';
import { Events, newEventBuffer } from './events.js';
import { answerDialog, newDialogBuffer } from './dialog.js';

// Cross-origin isolation, for the input of programs that draw (sw.js). The first visit
// registers the service worker and loads the page once more, now through it.
if (!self.crossOriginIsolated && 'serviceWorker' in navigator && window.isSecureContext) {
  navigator.serviceWorker.register('sw.js').then(
    () => {
      if (!navigator.serviceWorker.controller && !sessionStorage.getItem('kza-sw-reloaded')) {
        sessionStorage.setItem('kza-sw-reloaded', '1');
        navigator.serviceWorker.ready.then(() => location.reload());
      }
    },
    () => {
      // No service worker: programs still draw, without input.
    },
  );
}

const $ = (id) => document.getElementById(id);
const source = $('source');
const highlight = $('highlight');
const gutter = $('gutter');
const output = $('output');
const input = $('input');
const runButton = $('run');
const stopButton = $('stop');
const examples = $('examples');
const status = $('status');

const STORAGE = 'kza-playground-code';
const MAX_OUTPUT = 200_000;

// ------------------------------------------------------------------ highlighting

const KEYWORDS = new Set(
  ('айнымалы тұрақты функция қайтар егер әйтпесе әзірге үшін ішінде тоқта жалғастыр ' +
    'сынып конструктор бұл жаңа ақиқат жалған бос және немесе емес байқа ұста лақтыр жүкте ' +
    'интерфейс негіз жеке ортақ ретінде').split(' '),
);
const TYPES = new Set('бүтін бөлшек мәтін логикалық тізім сөздік'.split(' '));
const BUILTINS = new Set(
  ('жаз оқы ұзындық мәтінге бүтінге бөлшекке түрі бүтін_бе бөлшек_пе кездейсоқ уақыт күт ' +
    'түбір дәреже модуль ең_кіші ең_үлкен дөңгелекте файл_оқы файл_жаз файл_қос файл_бар_ма ' +
    // Drawing and windows (0.7)
    'терезе терезе_ашық_па кадр оқиға_күт терезе_жап терезе_ені терезе_биіктігі фон ' +
    'тіктөртбұрыш жиек шеңбер сызық мәтін_сал мәтін_ені түс тінтуір_х тінтуір_у ' +
    'тінтуір_басулы тінтуір_басылды тінтуір_жіберілді айналдыру перне_басулы перне_басылды ' +
    'енгізілген_мәтін ' +
    // Networking and JSON (0.8)
    'желі_сұрау желі_бастау желі_дайын_ба желі_нәтиже адрес_кодта json_бөлшектер json_тырнақта ' +
    // Desktop applications (0.8): pictures, clipping, the window, files and dialogs
    'сурет_сал сурет_ені сурет_биіктігі қию қиюды_тоқтат тінтуір_оң_басылды терезе_атауы ' +
    'терезе_кішірейт терезе_үлкейт терезе_сүйре терезе_қараңғы терезе_жақтаусыз жүйе ' +
    'деректер_бумасы бума_жаса бума_тізімі бума_ма файл_жой файл_атын_өзгерт файл_өлшемі ' +
    'жол_біріктір бағдарлама_бумасы файл_ашу_терезесі файл_сақтау_терезесі бума_таңдау_терезесі ' +
    // The clipboard (0.9)
    'буферден_оқы буферге_жаз ' +
    // The system (0.9)
    'батарея_деңгейі қуатқа_қосулы_ма желі_бар_ма жүйе_нұсқасы жүйе_тілі компьютер_аты ' +
    'пайдаланушы_аты экран_ені экран_биіктігі процессор_саны жад_көлемі бос_орын аргументтер ' +
    'орта_айнымалысы жүйеде_аш')
    .split(' '),
);
const TOKEN =
  /(\/\/[^\n]*)|("(?:[^"\\\n]|\\.)*"?)|(\d[\d_]*(?:\.\d+)?)|([\p{L}_][\p{L}\p{N}_]*)/gu;

const escape = (text) =>
  text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

function colour(code) {
  let html = '';
  let last = 0;
  for (const m of code.matchAll(TOKEN)) {
    html += escape(code.slice(last, m.index));
    const [text, comment, string, number, word] = m;
    let kind = null;
    if (comment) kind = 'comment';
    else if (string) kind = 'string';
    else if (number) kind = 'number';
    else if (word && KEYWORDS.has(word)) kind = 'keyword';
    else if (word && TYPES.has(word)) kind = 'type';
    else if (word && BUILTINS.has(word)) kind = 'builtin';
    html += kind ? `<span class="tok-${kind}">${escape(text)}</span>` : escape(text);
    last = m.index + text.length;
  }
  return html + escape(code.slice(last)) + '\n';
}

function refresh() {
  highlight.innerHTML = colour(source.value);
  const lines = source.value.split('\n').length;
  gutter.textContent = Array.from({ length: lines }, (_, i) => i + 1).join('\n') + '\n';
  syncScroll();
}

function syncScroll() {
  highlight.scrollTop = source.scrollTop;
  highlight.scrollLeft = source.scrollLeft;
  gutter.scrollTop = source.scrollTop;
}

function setCode(code) {
  source.value = code;
  refresh();
  source.scrollTop = 0;
  syncScroll();
}

// ------------------------------------------------------------------ editing keys

function insert(text) {
  // execCommand keeps the browser's undo history; setRangeText is the fallback.
  if (!document.execCommand('insertText', false, text)) {
    source.setRangeText(text, source.selectionStart, source.selectionEnd, 'end');
    refresh();
  }
}

source.addEventListener('keydown', (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
    event.preventDefault();
    start();
  } else if (event.key === 'Tab' && !event.shiftKey && !event.ctrlKey && !event.metaKey) {
    event.preventDefault();
    insert('    ');
  } else if (event.key === 'Enter' && !event.isComposing) {
    // Keep the indentation, one level more after "{".
    const before = source.value.slice(0, source.selectionStart);
    const line = before.slice(before.lastIndexOf('\n') + 1);
    let indent = line.match(/^\s*/)[0];
    if (/\{\s*$/.test(line)) indent += '    ';
    event.preventDefault();
    insert('\n' + indent);
  }
});
source.addEventListener('input', () => {
  refresh();
  save();
});
source.addEventListener('scroll', syncScroll);

let saveTimer;
function save() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    try {
      localStorage.setItem(STORAGE, source.value);
    } catch {
      // Private browsing: nothing to keep.
    }
  }, 300);
}

// ------------------------------------------------------------------ running

let worker;
let loaded = false;
let ready = false;
let running = false;
let started = 0;
let pending = [];
let shown = 0;
let frame = 0;

function newWorker() {
  worker = new Worker('worker.js', { type: 'module' });
  worker.onmessage = ({ data }) => {
    if (data.type === 'ready') {
      ready = true;
      $('version').textContent = data.version;
      // Only the first time: a worker started again after "stop" keeps that status.
      if (!running && !loaded) setStatus('Дайын');
      loaded = true;
      if (autorun) {
        autorun = false;
        start();
      }
    } else if (data.type === 'failed') {
      setStatus('KZA жүктелмеді: ' + data.message, 'error');
    } else if (data.type === 'write') {
      show(data.text, data.stream === 1 ? 'err' : null);
    } else if (data.type === 'done') {
      finish(data.code === 0 ? 'ok' : 'error');
    } else if (data.type === 'frame') {
      showFrame(data);
    } else if (data.type === 'window') {
      showWindow(data);
    } else if (data.type === 'window-close') {
      windowPanel.hidden = true;
    } else if (data.type === 'file') {
      keepFile(data.path, data.data);
    } else if (data.type === 'dialog') {
      chooseFile(data.argument);
    } else if (data.type === 'open') {
      window.open(data.address, '_blank', 'noopener'); // жүйеде_аш
    } else if (data.type === 'clipboard') {
      // буферге_жаз: the program keeps its own copy whether or not the browser allows this.
      navigator.clipboard?.writeText(data.text).catch(() => {});
    } else if (data.type === 'window-act' && data.words.startsWith('атауы ')) {
      windowTitle.textContent = data.words.slice('атауы '.length) || 'Терезе'; // терезе_атауы
    }
  };
}

let dialogs = null;

/** A file from the program (base64), downloaded by the browser. */
function download(name, data) {
  const binary = atob(data);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([bytes]));
  link.download = name || 'файл';
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(link.href), 10000);
}

/** файл_ашу_терезесі: the page asks for a file; the waiting program gets it, or a cancel. */
function chooseFile(extensions) {
  const buffer = dialogs;
  const box = document.createElement('div');
  box.className = 'file-dialog';
  box.innerHTML =
    '<div class="file-dialog-box" role="dialog" aria-modal="true">' +
    '<div class="file-dialog-title">Файлды таңдаңыз</div>' +
    '<input type="file">' +
    '<div class="file-dialog-buttons"><button type="button">Бас тарту</button></div></div>';
  const input = box.querySelector('input');
  const accept = extensions.split(' ').filter((e) => e !== '');
  if (accept.length) input.accept = accept.map((e) => '.' + e).join(',');
  let answered = false;
  const answer = (file) => {
    if (answered) return;
    answered = true;
    box.remove();
    if (buffer) answerDialog(buffer, file);
  };
  input.addEventListener('change', async () => {
    const file = input.files[0];
    answer(file ? { name: file.name, data: new Uint8Array(await file.arrayBuffer()) } : null);
  });
  box.querySelector('button').addEventListener('click', () => answer(null));
  document.body.append(box);
  input.focus();
}

/** The programs' data folders (деректер_бумасы), kept in this browser: {path: base64}. */
const FILE_PREFIX = 'kza-file:';

function keptFiles() {
  const files = {};
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const key = localStorage.key(i);
      if (key.startsWith(FILE_PREFIX)) files[key.slice(FILE_PREFIX.length)] = localStorage.getItem(key);
    }
  } catch {
    // no storage (a private window): the files last one run
  }
  return files;
}

function keepFile(path, data) {
  // What the program writes under /жүктеу (файл_сақтау_терезесі) the browser downloads.
  if (path.startsWith('/жүктеу/')) {
    if (data !== null) download(path.slice(path.lastIndexOf('/') + 1), data);
    return;
  }
  try {
    if (data === null) localStorage.removeItem(FILE_PREFIX + path);
    else localStorage.setItem(FILE_PREFIX + path, data);
  } catch {
    // full, or no storage
  }
}

function show(text, kind) {
  pending.push([text, kind]);
  if (!frame) frame = requestAnimationFrame(flush);
}

function flush() {
  frame = 0;
  for (const [text, kind] of pending) {
    if (shown >= MAX_OUTPUT) break;
    const part = text.slice(0, MAX_OUTPUT - shown);
    shown += part.length;
    if (kind) {
      const span = document.createElement('span');
      span.className = kind;
      span.textContent = part;
      output.append(span);
    } else {
      output.append(part);
    }
    if (shown >= MAX_OUTPUT) note('\n… нәтиже тым ұзын, қалғаны көрсетілмейді');
  }
  pending = [];
  output.scrollTop = output.scrollHeight;
}

function note(text) {
  const span = document.createElement('span');
  span.className = 'note';
  span.textContent = text;
  output.append(span);
}

function setStatus(text, kind) {
  status.textContent = text;
  status.className = 'status' + (kind ? ' ' + kind : '');
}

// ------------------------------------------------------------------ the program's window

const windowPanel = $('window');
const windowTitle = $('window-title');
const windowBody = $('window-body');
const windowNote = $('window-note');
let canvas = null;
let events = null;
let windowSize = [1, 1];

const KEYS = {
  ArrowLeft: 'left',
  ArrowRight: 'right',
  ArrowUp: 'up',
  ArrowDown: 'down',
  Space: 'space',
  Enter: 'enter',
  NumpadEnter: 'enter',
  Escape: 'escape',
  Backspace: 'backspace',
  Delete: 'delete',
  Home: 'home',
  End: 'end',
  PageUp: 'pageup',
  PageDown: 'pagedown',
  Tab: 'tab',
  ShiftLeft: 'shift',
  ShiftRight: 'shift',
  ControlLeft: 'ctrl',
  ControlRight: 'ctrl',
};

const MAC = /mac|iphone|ipad|ipod/i.test(navigator.userAgentData?.platform || navigator.platform || '');

/** The key shortcuts are made with (`"пәрмен"`): ⌘ on a Mac, Ctrl elsewhere. */
function isCommand(code) {
  return MAC ? code === 'MetaLeft' || code === 'MetaRight' : code === 'ControlLeft' || code === 'ControlRight';
}

/** Text on one line of the input (clipboard::escape): `\n` a line break, `\\` and `\#`. */
function oneLine(text) {
  return text
    .replace(/\r\n?/g, '\n')
    .replace(/\\/g, '\\\\')
    .replace(/\n/g, '\\n')
    .replace(/#/g, '\\#');
}

/** A key by its place on the keyboard, as KZA names it. */
function keyName(code) {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3).toLowerCase();
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  return KEYS[code] || null;
}

function send(line) {
  if (events && running) events.push(line);
}

/** A fresh canvas for each run. */
function newCanvas() {
  if (canvas) canvas.remove();
  canvas = document.createElement('canvas');
  canvas.className = 'screen';
  canvas.tabIndex = 0;
  windowBody.append(canvas);
  const at = (event) => {
    const r = canvas.getBoundingClientRect();
    const x = ((event.clientX - r.left) * windowSize[0]) / r.width;
    const y = ((event.clientY - r.top) * windowSize[1]) / r.height;
    return `тінтуір ${x.toFixed(2)} ${y.toFixed(2)}`;
  };
  canvas.addEventListener('pointermove', (event) => send(at(event)));
  canvas.addEventListener('pointerdown', (event) => {
    canvas.focus();
    event.preventDefault();
    send(at(event));
    if (event.button === 2) {
      send('оң_басу'); // a context menu
      return;
    }
    canvas.setPointerCapture(event.pointerId);
    send('басу');
  });
  for (const type of ['pointerup', 'pointercancel']) {
    canvas.addEventListener(type, (event) => {
      if (event.button === 2) return;
      send(at(event));
      send('жіберу');
    });
  }
  canvas.addEventListener('contextmenu', (event) => event.preventDefault());
  canvas.addEventListener(
    'wheel',
    (event) => {
      event.preventDefault();
      const lines = event.deltaMode === 0 ? event.deltaY / 40 : event.deltaY;
      send(`айналдыру ${(-lines).toFixed(3)}`); // up is positive
    },
    { passive: false },
  );
  // ⌘V / Ctrl+V: the browser's paste event brings the text (буферден_оқы); the key goes after
  // it, so that the program has the text in the same frame. Without a paste event (a browser
  // that gives none here), the key goes on its own.
  let pasteKey = null;
  const pressPaste = () => {
    if (pasteKey) send(`перне_басу ${pasteKey}`);
    pasteKey = null;
  };
  canvas.addEventListener('keydown', (event) => {
    const key = keyName(event.code);
    if (isCommand(event.code)) send('перне_басу cmd');
    if ((event.ctrlKey || event.metaKey) && event.code === 'KeyV') {
      pasteKey = key;
      setTimeout(pressPaste, 0);
      return; // not prevented: the paste follows
    }
    if (key) send(`перне_басу ${key}`);
    if ([...event.key].length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      send(`таңба ${event.key.codePointAt(0)}`);
    }
    if (key || [...event.key].length === 1) event.preventDefault(); // no scrolling, no Tab away
  });
  canvas.addEventListener('paste', (event) => {
    event.preventDefault();
    send(`буфер ${oneLine(event.clipboardData?.getData('text/plain') || '')}`);
    pressPaste();
  });
  canvas.addEventListener('keyup', (event) => {
    const key = keyName(event.code);
    if (key) send(`перне_жіберу ${key}`);
    if (isCommand(event.code)) send('перне_жіберу cmd');
  });
}

$('window-close').addEventListener('click', () => {
  send('жабу');
  windowPanel.hidden = true;
});

// Frames come faster than the screen may show them: draw the newest one at each refresh.
let latest = null;
function drawFrame() {
  const frame = latest;
  latest = null;
  if (!frame || !canvas) return;
  if (canvas.width !== frame.width || canvas.height !== frame.height) {
    canvas.width = frame.width;
    canvas.height = frame.height;
  }
  const pixels = new ImageData(new Uint8ClampedArray(frame.rgba), frame.width, frame.height);
  canvas.getContext('2d').putImageData(pixels, 0, 0);
}
function showFrame(frame) {
  if (!latest) requestAnimationFrame(drawFrame);
  latest = frame;
}

function showWindow({ width, height, title, input }) {
  windowSize = [width, height];
  windowTitle.textContent = title || 'Терезе';
  canvas.style.width = `${width}px`;
  canvas.style.aspectRatio = `${width} / ${height}`;
  windowNote.hidden = input;
  windowPanel.hidden = false;
  canvas.focus({ preventScroll: true });
}

function start() {
  if (running || !ready) return;
  running = true;
  windowPanel.hidden = true;
  output.textContent = '';
  pending = [];
  shown = 0;
  runButton.disabled = true;
  stopButton.disabled = false;
  setStatus('Орындалуда…');
  started = performance.now();
  let text = input.value;
  if (text && !text.endsWith('\n')) text += '\n';
  newCanvas();
  latest = null;
  const buffer = newEventBuffer();
  events = buffer ? new Events(buffer) : null;
  dialogs = newDialogBuffer();
  worker.postMessage({
    source: source.value,
    input: text,
    window: true,
    events: buffer,
    scale: window.devicePixelRatio || 1,
    files: keptFiles(),
    dialogs,
    facts: { ...battery, screenWidth: screen.width, screenHeight: screen.height },
  });
}

// The battery, as the page last heard of it (a worker cannot ask): батарея_деңгейі,
// қуатқа_қосулы_ма. Browsers without the API leave it unknown.
const battery = { battery: -1, charging: true };
navigator.getBattery?.().then((b) => {
  const update = () => {
    battery.battery = Math.round(b.level * 100);
    battery.charging = b.charging;
  };
  update();
  b.addEventListener('levelchange', update);
  b.addEventListener('chargingchange', update);
}, () => {});

function elapsed() {
  const ms = performance.now() - started;
  return ms < 1000 ? `${Math.round(ms)} мс` : `${(ms / 1000).toFixed(2).replace('.', ',')} с`;
}

function finish(result) {
  flush();
  running = false;
  runButton.disabled = false;
  stopButton.disabled = true;
  if (result === 'ok') setStatus(`✓ Аяқталды · ${elapsed()}`, 'ok');
  else if (result === 'error') setStatus(`✗ Қатемен аяқталды · ${elapsed()}`, 'error');
  else setStatus(`■ Тоқтатылды · ${elapsed()}`, 'error');
}

function stop() {
  if (!running) return;
  worker.terminate();
  ready = false;
  newWorker();
  flush();
  note('\n■ Бағдарлама тоқтатылды');
  finish('stopped');
}

runButton.addEventListener('click', start);
stopButton.addEventListener('click', stop);

// ------------------------------------------------------------------ examples and links

for (const [group, prefix] of [['Оқулық', 'oqulyq/'], ['Мысалдар', 'examples/']]) {
  const optgroup = document.createElement('optgroup');
  optgroup.label = group;
  for (const example of EXAMPLES.filter((e) => e.id.startsWith(prefix))) {
    const option = document.createElement('option');
    option.value = example.id;
    option.textContent = example.title;
    optgroup.append(option);
  }
  examples.append(optgroup);
}

examples.addEventListener('change', () => {
  const example = EXAMPLES.find((e) => e.id === examples.value);
  if (example) {
    setCode(example.source);
    save();
    history.replaceState(null, '', '#example=' + example.id);
  }
});

function toBase64Url(text) {
  const bytes = new TextEncoder().encode(text);
  let binary = '';
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

function fromBase64Url(text) {
  const binary = atob(text.replace(/-/g, '+').replace(/_/g, '/'));
  return new TextDecoder().decode(Uint8Array.from(binary, (c) => c.charCodeAt(0)));
}

$('share').addEventListener('click', async () => {
  const url = `${location.origin}${location.pathname}#code=${toBase64Url(source.value)}`;
  history.replaceState(null, '', url);
  try {
    await navigator.clipboard.writeText(url);
    setStatus('Сілтеме көшірілді — оны кез келген адамға жіберуге болады', 'ok');
  } catch {
    setStatus('Сілтеме мекенжай жолында — оны көшіріп алыңыз', 'ok');
  }
});

let autorun = false;

/** `#example=<id>` or `#code=<base64url>`; `&run` runs it at once. */
function openFromHash() {
  const params = new URLSearchParams(location.hash.slice(1));
  autorun = params.has('run');
  const id = params.get('example');
  const code = params.get('code');
  if (id) {
    const example = EXAMPLES.find((e) => e.id === id);
    if (example) {
      setCode(example.source);
      examples.value = id;
      return true;
    }
  }
  if (code) {
    try {
      setCode(fromBase64Url(code));
      return true;
    } catch {
      setStatus('Сілтемедегі код бүлінген', 'error');
    }
  }
  return false;
}

window.addEventListener('hashchange', () => {
  if (openFromHash() && autorun && ready) {
    autorun = false;
    start();
  }
});

// ------------------------------------------------------------------ start

if (!openFromHash()) {
  let saved = null;
  try {
    saved = localStorage.getItem(STORAGE);
  } catch {
    // Private browsing.
  }
  setCode(saved ?? EXAMPLES.find((e) => e.id === 'oqulyq/01-salem')?.source ?? 'жаз("Сәлем, әлем!");\n');
}
setStatus('KZA жүктелуде…');
newWorker();
