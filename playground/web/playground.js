// The playground page: an editor with highlighting, examples, sharing, and a worker that
// runs the program (worker.js).

import { EXAMPLES } from './examples.js';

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
    'интерфейс негіз жеке ортақ').split(' '),
);
const TYPES = new Set('бүтін бөлшек мәтін логикалық тізім сөздік'.split(' '));
const BUILTINS = new Set(
  ('жаз оқы ұзындық мәтінге бүтінге бөлшекке түрі бүтін_бе бөлшек_пе кездейсоқ уақыт күт ' +
    'түбір дәреже модуль ең_кіші ең_үлкен дөңгелекте файл_оқы файл_жаз файл_қос файл_бар_ма')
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
    }
  };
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
  worker.postMessage({ source: source.value, input: text });
}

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
