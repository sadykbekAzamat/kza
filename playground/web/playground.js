// The playground page: an editor with highlighting, examples, sharing, and a worker that
// runs the program (worker.js).

import { EXAMPLES } from './examples.js';
import { Events, newEventBuffer } from './events.js';
import { answerDialog, newDialogBuffer } from './dialog.js';
import { Media, newMediaBuffer } from './media.js';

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
    'класс сынып конструктор бұл жаңа ақиқат жалған бос және немесе емес байқа ұста лақтыр жүкте ' +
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
    'орта_айнымалысы жүйеде_аш ' +
    // Several windows, the camera and sound (0.10)
    'терезе_аш терезені_таңда таңдалған_терезе белсенді_терезе терезе_суретін_сақта ' +
    'камералар камера_қос камера_тоқтат суретке_түсір микрофон_жазу бейне_жазу жазуды_тоқтат ' +
    'жазып_жатыр_ма дыбыс_деңгейі дыбыс_ойнат дыбысты_тоқтат')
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
      closeWindow(data.number || 1);
    } else if (data.type === 'file') {
      keepFile(data.path, data.data);
    } else if (data.type === 'media') {
      handleMedia(data.request); // камера_қос, микрофон_жазу … (0.10)
    } else if (data.type === 'media-play') {
      playSound(data);
    } else if (data.type === 'media-stop') {
      stopSound();
    } else if (data.type === 'dialog') {
      chooseFile(data.argument);
    } else if (data.type === 'open') {
      window.open(data.address, '_blank', 'noopener'); // жүйеде_аш
    } else if (data.type === 'clipboard') {
      // буферге_жаз: the program keeps its own copy whether or not the browser allows this.
      navigator.clipboard?.writeText(data.text).catch(() => {});
    } else if (data.type === 'window-act' && data.words.startsWith('атауы ')) {
      setWindowTitle(data.number || 1, data.words.slice('атауы '.length)); // терезе_атауы
    }
  };
}

let dialogs = null;

// ------------------------------------------------------------------ cameras and sound (0.10)

let media = null; // the run's shared buffer (media.js)
let camera = null; // {index, stream, video, canvas, timer}
let microphone = null; // {stream, context}
let sound = null; // {context, source}

/** The browser's reason as the program's: `permission`, `none` or `failed`. */
function refusal(error) {
  if (error && (error.name === 'NotAllowedError' || error.name === 'SecurityError')) return 'permission';
  if (error && (error.name === 'NotFoundError' || error.name === 'OverconstrainedError')) return 'none';
  return 'failed';
}

async function cameraDevices() {
  if (!navigator.mediaDevices?.enumerateDevices) return [];
  const devices = await navigator.mediaDevices.enumerateDevices();
  return devices.filter((d) => d.kind === 'videoinput');
}

function cameraOff() {
  if (!camera) return;
  clearInterval(camera.timer);
  camera.stream.getTracks().forEach((t) => t.stop());
  camera = null;
  media?.clearFrames();
}

async function cameraOn(index) {
  if (camera && camera.index === index) return 'ok';
  cameraOff();
  if (!navigator.mediaDevices?.getUserMedia) return 'none';
  const devices = await cameraDevices();
  const device = devices[index];
  const video = { width: { ideal: 640 }, height: { ideal: 480 } };
  if (device?.deviceId) video.deviceId = { exact: device.deviceId };
  let stream;
  try {
    stream = await navigator.mediaDevices.getUserMedia({ video, audio: false });
  } catch (error) {
    return refusal(error);
  }
  const element = document.createElement('video');
  element.muted = true;
  element.playsInline = true;
  element.srcObject = stream;
  await element.play().catch(() => {});
  const canvas = document.createElement('canvas');
  const context = canvas.getContext('2d', { willReadFrequently: true });
  const current = { index, stream, video: element, canvas, timer: 0 };
  // About 30 frames a second, at most 1280 × 720 (bigger ones scaled down).
  current.timer = setInterval(() => {
    const w0 = element.videoWidth;
    const h0 = element.videoHeight;
    if (!w0 || !h0 || !media) return;
    const scale = Math.min(1, 1280 / w0, 720 / h0);
    const w = Math.max(1, Math.round(w0 * scale));
    const h = Math.max(1, Math.round(h0 * scale));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    context.drawImage(element, 0, 0, w, h);
    media.putFrame(index, w, h, context.getImageData(0, 0, w, h).data);
  }, 33);
  camera = current;
  return 'ok';
}

function microphoneOff() {
  if (!microphone) return;
  microphone.stream.getTracks().forEach((t) => t.stop());
  microphone.context.close().catch(() => {});
  microphone = null;
}

// The microphone's samples go to the page in blocks of 128 (an AudioWorklet).
const MIC_WORKLET = `registerProcessor('kza-microphone', class extends AudioWorkletProcessor {
  process(inputs) {
    const channel = inputs[0] && inputs[0][0];
    if (channel) this.port.postMessage(channel.slice(0));
    return true;
  }
});`;

async function microphoneOn() {
  microphoneOff();
  if (!navigator.mediaDevices?.getUserMedia) return 'none';
  let stream;
  try {
    stream = await navigator.mediaDevices.getUserMedia({
      audio: { channelCount: 1, echoCancellation: false, noiseSuppression: false, autoGainControl: false },
    });
  } catch (error) {
    return refusal(error);
  }
  try {
    const context = new AudioContext({ sampleRate: 44100 });
    const url = URL.createObjectURL(new Blob([MIC_WORKLET], { type: 'text/javascript' }));
    await context.audioWorklet.addModule(url);
    URL.revokeObjectURL(url);
    const node = new AudioWorkletNode(context, 'kza-microphone');
    node.port.onmessage = ({ data }) => media?.putSamples(data);
    const silent = context.createGain();
    silent.gain.value = 0;
    context.createMediaStreamSource(stream).connect(node).connect(silent).connect(context.destination);
    await context.resume();
    microphone = { stream, context };
    return 'ok';
  } catch {
    stream.getTracks().forEach((t) => t.stop());
    return 'failed';
  }
}

/** A request of the worker (media.js): answered through the shared buffer. */
async function handleMedia(request) {
  const [what, argument] = request.split(' ');
  let answer = '';
  try {
    if (what === 'cameras') {
      answer = (await cameraDevices()).map((d, i) => d.label || `Камера ${i + 1}`).join('\n');
    } else if (what === 'camera_on') {
      answer = await cameraOn(Number(argument));
    } else if (what === 'camera_off') {
      if (camera?.index === Number(argument)) cameraOff();
    } else if (what === 'mic_on') {
      answer = await microphoneOn();
    } else if (what === 'mic_off') {
      microphoneOff();
    }
  } catch {
    answer = 'failed';
  }
  media?.answer(answer);
}

/** дыбыс_ойнат: PCM into an AudioBuffer (16-bit signed or 8-bit unsigned, as in WAV). */
function playSound({ channels, rate, bits, data }) {
  stopSound();
  const bytes = new DataView(data);
  const step = (bits / 8) * channels;
  const frames = Math.floor(data.byteLength / step);
  if (!frames) return;
  const context = new AudioContext();
  const buffer = context.createBuffer(channels, frames, rate);
  for (let c = 0; c < channels; c++) {
    const out = buffer.getChannelData(c);
    for (let i = 0; i < frames; i++) {
      const at = i * step + c * (bits / 8);
      out[i] = bits === 16 ? bytes.getInt16(at, true) / 32768 : (bytes.getUint8(at) - 128) / 128;
    }
  }
  const source = context.createBufferSource();
  source.buffer = buffer;
  source.connect(context.destination);
  source.onended = () => context.close().catch(() => {});
  source.start();
  sound = { context, source };
}

function stopSound() {
  if (!sound) return;
  try {
    sound.source.stop();
  } catch {
    // ended already
  }
  sound = null;
}

/** The program ended or was stopped: its camera and microphone go off (a sound plays on). */
function mediaOff() {
  cameraOff();
  microphoneOff();
}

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
let events = null;
// The program's windows by number: window 1 in its panel beside the output, the others
// (0.10) in panels over the page that can be dragged. Each: {panel, title, canvas, size,
// floating}.
const windows = new Map();
let topLayer = 20;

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

function sendInput(line) {
  if (events && running) events.push(line);
}

/** A canvas for window `number`: what happens on it is that window's input (`@2 басу`). */
function newCanvas(number) {
  const canvas = document.createElement('canvas');
  canvas.className = 'screen';
  canvas.tabIndex = 0;
  const prefix = number === 1 ? '' : `@${number} `;
  const send = (line) => sendInput(prefix + line);
  const at = (event) => {
    const [width, height] = windows.get(number)?.size || [1, 1];
    const r = canvas.getBoundingClientRect();
    const x = ((event.clientX - r.left) * width) / r.width;
    const y = ((event.clientY - r.top) * height) / r.height;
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
  return canvas;
}

$('window-close').addEventListener('click', () => {
  sendInput('жабу');
  windowPanel.hidden = true;
});

/** Brings a window's panel over the others. */
function raise(w) {
  if (w.floating) w.panel.style.zIndex = String(++topLayer);
}

/** Dragging `handle` (a panel's title bar) moves `panel` (one over the page). */
function dragBy(handle, panel) {
  handle.addEventListener('pointerdown', (event) => {
    if (event.button !== 0 || event.target.closest('button')) return;
    event.preventDefault();
    const r = panel.getBoundingClientRect();
    const dx = event.clientX - r.left;
    const dy = event.clientY - r.top;
    handle.setPointerCapture(event.pointerId);
    const move = (e) => {
      panel.style.left = `${Math.max(0, Math.min(e.clientX - dx, innerWidth - 48))}px`;
      panel.style.top = `${Math.max(0, Math.min(e.clientY - dy, innerHeight - 32))}px`;
    };
    const up = () => {
      handle.removeEventListener('pointermove', move);
      handle.removeEventListener('pointerup', up);
      handle.removeEventListener('pointercancel', up);
    };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('pointerup', up);
    handle.addEventListener('pointercancel', up);
  });
}

/** Window `number` after the first (терезе_аш): a panel over the page, near its owner's. */
function newFloatingWindow(number, owner) {
  const panel = document.createElement('div');
  panel.className = 'panel window-panel float-window';
  const bar = document.createElement('div');
  bar.className = 'panel-title window-bar';
  const title = document.createElement('span');
  const close = document.createElement('button');
  close.textContent = '✕';
  close.title = 'Терезені жабу';
  bar.append(title, close);
  const body = document.createElement('div');
  body.className = 'window-body';
  const canvas = newCanvas(number);
  body.append(canvas);
  panel.append(bar, body);
  document.body.append(panel);
  const w = { panel, title, canvas, size: [1, 1], floating: true };
  windows.set(number, w);
  close.addEventListener('click', () => {
    sendInput(`@${number} жабу`);
    closeWindow(number);
  });
  panel.addEventListener('pointerdown', () => raise(w), true);
  dragBy(bar, panel);
  w.owner = owner;
  raise(w);
  return w;
}

/**
 * Puts a new window's panel beside its owner's (or window 1's, or the output's) so that it
 * covers neither: to the left (over the editor), else to the right, else a little lower and
 * to the right over it; windows of one owner go one under the other. Inside the page.
 */
function place(w) {
  const near = [windows.get(w.owner), windows.get(1)].find((o) => o && o !== w && !o.panel.hidden);
  const base = (near ? near.panel : $('output')).getBoundingClientRect();
  const r = w.panel.getBoundingClientRect();
  const siblings = [...windows.values()].filter((o) => o.floating && o !== w && o.owner === w.owner).length;
  let left = base.left - r.width - 12;
  let top = base.top + 28 * siblings;
  if (left < 8) left = base.right + 12;
  if (left + r.width > innerWidth - 8) {
    left = base.left + 32 + 24 * siblings;
    top = base.top + 32 + 24 * siblings;
  }
  w.panel.style.left = `${Math.max(8, Math.min(left, innerWidth - r.width - 8))}px`;
  w.panel.style.top = `${Math.max(8, Math.min(top, innerHeight - r.height - 8))}px`;
}

function closeWindow(number) {
  const w = windows.get(number);
  if (!w) return;
  if (w.floating) {
    w.panel.remove();
    windows.delete(number);
  } else {
    w.panel.hidden = true;
  }
}

/** A fresh window 1 for each run; the others of the last run go. */
function resetWindows() {
  for (const w of windows.values()) {
    if (w.floating) w.panel.remove();
    else w.canvas.remove();
  }
  windows.clear();
  latest.clear();
  windowPanel.hidden = true;
  const canvas = newCanvas(1);
  windowBody.append(canvas);
  windows.set(1, { panel: windowPanel, title: windowTitle, canvas, size: [1, 1], floating: false });
}

// Frames come faster than the screen may show them: draw the newest of each window at each
// refresh.
const latest = new Map();
let drawing = false;
function drawFrames() {
  drawing = false;
  for (const [number, frame] of latest) {
    const canvas = windows.get(number)?.canvas;
    if (!canvas) continue;
    if (canvas.width !== frame.width || canvas.height !== frame.height) {
      canvas.width = frame.width;
      canvas.height = frame.height;
    }
    const pixels = new ImageData(new Uint8ClampedArray(frame.rgba), frame.width, frame.height);
    canvas.getContext('2d').putImageData(pixels, 0, 0);
  }
  latest.clear();
}
function showFrame({ pictures }) {
  for (const picture of pictures) latest.set(picture.number, picture);
  if (!drawing) {
    drawing = true;
    requestAnimationFrame(drawFrames);
  }
}

function showWindow({ number = 1, owner = 0, width, height, title, input }) {
  const w = windows.get(number) || newFloatingWindow(number, owner);
  w.size = [width, height];
  w.title.textContent = title || 'Терезе';
  w.canvas.style.width = `${width}px`;
  w.canvas.style.aspectRatio = `${width} / ${height}`;
  if (number === 1) windowNote.hidden = input;
  w.panel.hidden = false;
  if (w.floating) place(w);
  w.canvas.focus({ preventScroll: true });
}

function setWindowTitle(number, title) {
  const w = windows.get(number);
  if (w) w.title.textContent = title || 'Терезе';
}

function start() {
  if (running || !ready) return;
  running = true;
  output.textContent = '';
  pending = [];
  shown = 0;
  runButton.disabled = true;
  stopButton.disabled = false;
  setStatus('Орындалуда…');
  started = performance.now();
  let text = input.value;
  if (text && !text.endsWith('\n')) text += '\n';
  resetWindows();
  const buffer = newEventBuffer();
  events = buffer ? new Events(buffer) : null;
  dialogs = newDialogBuffer();
  mediaOff();
  stopSound();
  const mediaBuffer = newMediaBuffer();
  media = mediaBuffer ? new Media(mediaBuffer) : null;
  worker.postMessage({
    source: source.value,
    input: text,
    window: true,
    events: buffer,
    scale: window.devicePixelRatio || 1,
    files: keptFiles(),
    dialogs,
    media: mediaBuffer,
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
  mediaOff();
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
