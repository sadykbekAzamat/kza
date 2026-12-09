// Runs every example and tutorial program with kza.wasm and compares the result with
// `kzrunb run`: the same output, the same errors.
// Usage (after build.sh): node test.mjs [path to kzrunb]

import { readFileSync, readdirSync, writeFileSync, mkdtempSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { run, busySleep } from './web/kza.js';

const here = new URL('.', import.meta.url).pathname;
const root = join(here, '..');
const kzrunb = process.argv[2] ?? join(root, 'target/debug/kzrunb');
const module = await WebAssembly.compile(readFileSync(join(here, 'dist/kza.wasm')));

const input = 'Айгерім\n14\n';
const programs = [];
for (const dir of ['examples', 'docs/oqulyq/examples']) {
  for (const file of readdirSync(join(root, dir)).filter((f) => f.endsWith('.kza'))) {
    programs.push(join(root, dir, file));
  }
}
// Errors: one found while running, several found before.
const scratch = mkdtempSync(join(tmpdir(), 'kza-playground-'));
for (const [name, code] of [
  ['runtime-error.kza', 'жаз("бір");\nжаз([1, 2][5]);\n'],
  ['type-errors.kza', 'айнымалы x: бүтін = "а";\nжаз(белгісіз);\n'],
  // A built-in library as a module (0.9), and a name it does not have.
  [
    'json-module.kza',
    'жүкте "@json" ретінде json;\nтұрақты д: json.JSON = json.json_талда("[1, {\\"а\\": true}]");\nжаз(json.json_жаз(д), түрі(д));\n',
  ],
  ['module-error.kza', 'жүкте "@json" ретінде json;\njson.талда("1");\n'],
]) {
  writeFileSync(join(scratch, name), code);
  programs.push(join(scratch, name));
}

// A program that draws gets a window that closes after the first frame: here a fake page
// window, for kzrunb an invisible one with an empty script.
const noWindow = join(scratch, 'no-window.txt');
writeFileSync(noWindow, '');
const closeAtOnce = { open: () => 1, frame: () => 'жабу', close() {} };

let failed = 0;
for (const path of programs) {
  const source = readFileSync(path, 'utf8');
  const expected = spawnSync(kzrunb, ['run', path], {
    input,
    encoding: 'utf8',
    env: {
      ...process.env,
      NO_COLOR: '1',
      KZA_UI_HEADLESS: noWindow,
      KZA_CURL: join(scratch, 'no-curl'),
      KZA_DATA_HOME: join(scratch, 'data'),
    },
  });
  let out = '';
  let err = '';
  const code = run(module, source, input, {
    write: (stream, text) => (stream === 0 ? (out += text) : (err += text)),
    sleep: busySleep,
    ui: closeAtOnce,
  });
  // Random numbers and time differ from run to run, and the page has no http here while
  // kzrunb has no curl (different messages): only the outcome must agree.
  const random = /кездейсоқ|уақыт|@желі|желі_/.test(source);
  const same =
    code === expected.status &&
    (random || (out === expected.stdout && err === expected.stderr.replaceAll(path, 'main.kza')));
  console.log(`${same ? 'ok  ' : 'FAIL'} ${path.slice(root.length)}`);
  if (!same) {
    failed++;
    console.log({ code, out, err, expected: [expected.status, expected.stdout, expected.stderr] });
  }
}
console.log(failed ? `${failed} failed` : `all ${programs.length} programs behave the same`);

// A program that draws: the page's window (here a fake one, fed by a script) must get the
// same frames as `kzrunb run` without a window (KZA_UI_HEADLESS, KZA_UI_TRACE).
const drawing = `терезе(240, 160, "Сынақ");
айнымалы сан = 0;
әзірге терезе_ашық_па() {
    фон("#f5f6f8");
    егер тінтуір_жіберілді() { сан = сан + 1; }
    тіктөртбұрыш(20, 90, 120, 40, "көк", 8);
    шеңбер(тінтуір_х(), тінтуір_у(), 6, "#e5393580");
    мәтін_сал("Саны: " + мәтінге(сан) + " " + енгізілген_мәтін(), 12, 12, 18, "қара", ақиқат);
    жаз(сан, тінтуір_басулы(), перне_басулы("сол"));
    оқиға_күт();
}
жаз("соңы", сан);
`;
const script = [
  [2, 'тінтуір 50 100'],
  [3, 'басу'],
  [4, 'жіберу'],
  [5, 'мәтін Сәлем'],
  [6, 'перне_басу сол'],
  [7, 'перне_жіберу сол'],
  [8, 'тінтуір 200 20'],
];
const fnv = (rgba) => {
  let h = 0xcbf29ce484222325n;
  for (let i = 0; i < rgba.length; i += 4) {
    const pixel = 0xff000000 + rgba[i] * 0x10000 + rgba[i + 1] * 0x100 + rgba[i + 2];
    h = ((h ^ BigInt(pixel)) * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return h.toString(16).padStart(16, '0');
};
let frames = '';
let shown = 0;
const ui = {
  open: () => 1,
  frame(rgba) {
    shown++;
    frames += `кадр ${shown} ${fnv(rgba)}\n`;
    const last = Math.max(...script.map(([n]) => n));
    if (shown > last) return 'жабу';
    return script.filter(([n]) => n === shown).map(([, e]) => e).join('\n');
  },
  close() {},
};
let uiOut = '';
const uiCode = run(module, drawing, '', {
  write: (stream, text) => (stream === 0 ? (uiOut += text) : (frames += text)),
  sleep: busySleep,
  ui,
});
const scriptFile = join(scratch, 'script.txt');
writeFileSync(scriptFile, script.map(([n, e]) => `${n} ${e}`).join('\n') + '\n');
writeFileSync(join(scratch, 'drawing.kza'), drawing);
const native = spawnSync(kzrunb, ['run', join(scratch, 'drawing.kza')], {
  encoding: 'utf8',
  env: { ...process.env, NO_COLOR: '1', KZA_UI_HEADLESS: scriptFile, KZA_UI_TRACE: '1' },
});
const sameDrawing = uiCode === native.status && uiOut === native.stdout && frames === native.stderr;
console.log(`${sameDrawing ? 'ok  ' : 'FAIL'} a program that draws: ${shown} frames, the same pixels`);
if (!sameDrawing) {
  failed++;
  console.log({ uiCode, uiOut, frames, native: [native.status, native.stdout, native.stderr] });
}
// A program that makes requests: the page's http (here a fake) gets each request as the
// interpreter asks, and the answers come back; without http, a clear error.
const asked = [];
const fakeHttp = (request) => {
  asked.push(request);
  if (request.url.endsWith('/json')) {
    return { status: 200, headers: 'content-type: application/json\n', body: '{"курс": 470.5}' };
  }
  if (request.url.endsWith('/slow')) return { timeout: true };
  if (request.url.endsWith('/down')) return { failed: true };
  return { status: 404, headers: '', body: 'жоқ' };
};
const netProgram = `жүкте "@желі";
жаз(json_ал("https://a.kz/json").ал("курс").саны());
тұрақты ж = json_жібер("https://a.kz/echo", json_нысан().орнат("а", json_бүтін(1)));
жаз(ж.мәртебе, ж.денесі, ж.тақырып("content-type") == "");
үшін адрес ішінде ["https://a.kz/slow", "https://a.kz/down"] {
    байқа {
        ал(адрес);
    } ұста (е) {
        жаз(е);
    }
}
тұрақты с = фонда_ал("https://a.kz/json");
жаз(с.дайын_ба(), с.жауап().json().ал("курс").саны());
`;
let netOut = '';
const netCode = run(module, netProgram, '', {
  write: (_, text) => (netOut += text),
  sleep: busySleep,
  http: fakeHttp,
});
// Files: an in-memory tree; what is under the data folders (деректер_бумасы) goes to the page,
// which gives it back to the next run.
const store = {};
const files = {
  load: () => ({ ...store }),
  save: (path, data) => {
    if (data === null) delete store[path];
    else store[path] = data;
  },
};
const filesProgram = `тұрақты д = деректер_бумасы("Сынақ");
жаз(д, бума_тізімі(д));
тұрақты ж = жол_біріктір(д, "есеп.txt");
егер файл_бар_ма(ж) { жаз("бұрын:", файл_оқы(ж)); }
файл_қос(ж, "ә");
бума_жаса("уақытша/ішкі");
файл_жаз("/уақытша/ішкі/x.txt", "x");
файл_атын_өзгерт("/уақытша/ішкі/x.txt", "/уақытша/y.txt");
жаз(бума_тізімі("/уақытша"), файл_өлшемі(ж), бағдарлама_бумасы(), жүйе());
`;
const filesRuns = [0, 1].map(() => {
  let out = '';
  const code = run(module, filesProgram, '', { write: (_, text) => (out += text), sleep: busySleep, files });
  return [code, out];
});
const filesSame =
  JSON.stringify(filesRuns) ===
    JSON.stringify([
      [0, '/деректер/Сынақ []\n["y.txt", "ішкі"] 2 / веб\n'],
      [0, '/деректер/Сынақ ["есеп.txt"]\nбұрын: ә\n["y.txt", "ішкі"] 4 / веб\n'],
    ]) && JSON.stringify(Object.keys(store)) === JSON.stringify(['/деректер/Сынақ/есеп.txt']);
console.log(`${filesSame ? 'ok  ' : 'FAIL'} files: data folders kept by the page between runs`);
if (!filesSame) {
  failed++;
  console.log(filesRuns, store);
}
// Dialogs: the page gives the chosen file (in /жүктелген); saving goes to /жүктеу, which
// the page downloads; without the page's dialogs, a clear error.
const saved = [];
const utf8 = (text) => Buffer.from(text, 'utf8').toString('base64');
const dialogProgram = `тұрақты ж = файл_ашу_терезесі("txt md");
жаз(ж, файл_оқы(ж));
жаз(файл_ашу_терезесі("") == "");
тұрақты с = файл_сақтау_терезесі("есеп.txt");
файл_жаз(с, "нәтиже");
жаз(с, бума_таңдау_терезесі());
`;
const dialogAsked = [];
let dialogOut = '';
const dialogCode = run(module, dialogProgram, '', {
  write: (_, text) => (dialogOut += text),
  sleep: busySleep,
  files: { load: () => ({}), save: (path, data) => saved.push([path, data]) },
  dialog: (kind, argument) => {
    dialogAsked.push([kind, argument]);
    return dialogAsked.length === 1 ? { name: 'хат.txt', data: utf8('сәлем') } : { cancel: true };
  },
});
let noDialogOut = '';
run(module, 'жаз(файл_ашу_терезесі(""));', '', { write: (_, text) => (noDialogOut += text), sleep: busySleep });
const dialogSame =
  dialogCode === 0 &&
  dialogOut === '/жүктелген/хат.txt сәлем\nақиқат\n/жүктеу/есеп.txt /жүктеу\n' &&
  JSON.stringify(dialogAsked) === JSON.stringify([['ашу', 'txt md'], ['ашу', '']]) &&
  JSON.stringify(saved) === JSON.stringify([['/жүктеу/есеп.txt', utf8('нәтиже')]]) &&
  noDialogOut.includes('файл терезесі ашылмады');
console.log(`${dialogSame ? 'ok  ' : 'FAIL'} dialogs: a chosen file, a download, and none without the page`);
if (!dialogSame) {
  failed++;
  console.log({ dialogCode, dialogOut, dialogAsked, saved, noDialogOut });
}
const netExpected =
  '470.5\n404 жоқ ақиқат\nжелі: күту уақыты бітті\n' +
  'желі: сұрау орындалмады — сервер жоқ немесе ол браузерге рұқсат бермейді (CORS)\nақиқат 470.5\n';
const sent = asked[1] || {};
const netSame =
  netCode === 0 &&
  netOut === netExpected &&
  asked[0].method === 'GET' &&
  asked[0].timeout === 30000 &&
  sent.method === 'POST' &&
  sent.body === '{"а":1}' &&
  sent.headers.some(([n, v]) => n === 'Content-Type' && v.startsWith('application/json'));
console.log(`${netSame ? 'ok  ' : 'FAIL'} a program that makes requests: ${asked.length} through the page`);
if (!netSame) {
  failed++;
  console.log({ netCode, netOut, asked });
}
let noNet = '';
run(module, 'байқа {\n    желі_сұрау("GET", "https://a.kz", {}, "");\n} ұста (е) {\n    жаз(е);\n}\n', '', {
  write: (_, text) => (noNet += text),
  sleep: busySleep,
});
const noNetOk = noNet === 'желі: бұл жерде сұрау жіберуге болмайды\n';
console.log(`${noNetOk ? 'ok  ' : 'FAIL'} no http on the page: a clear error`);
if (!noNetOk) {
  failed++;
  console.log({ noNet });
}
// The clipboard (0.9): what the program writes goes to the page; what the user pastes comes
// as a `буфер` line before ⌘V (the page sends `cmd` for its command key), in the same frame.
const clipboardProgram = `буферге_жаз("бір\\nекі #1");
жаз(буферден_оқы());
терезе(100, 40, "Буфер");
айнымалы кадрлар = 0;
әзірге терезе_ашық_па() {
    кадр();
    кадрлар = кадрлар + 1;
    егер перне_басулы("пәрмен") және перне_басылды("v") {
        жаз(кадрлар, буферден_оқы());
    }
}
`;
const copied = [];
let clipOut = '';
let clipFrames = 0;
const clipCode = run(module, clipboardProgram, '', {
  write: (_, text) => (clipOut += text),
  sleep: busySleep,
  ui: {
    open: () => 1,
    frame() {
      clipFrames++;
      if (clipFrames === 2) return 'перне_басу cmd\nбуфер Сәлем\\nәлем \\#2\nперне_басу v';
      return clipFrames > 3 ? 'жабу' : '';
    },
    close() {},
  },
  clipboard: (text) => copied.push(text),
});
const clipSame =
  clipCode === 0 &&
  clipOut === 'бір\nекі #1\n2 Сәлем\nәлем #2\n' &&
  JSON.stringify(copied) === JSON.stringify(['бір\nекі #1']);
console.log(`${clipSame ? 'ok  ' : 'FAIL'} the clipboard: a copy to the page, a paste with ⌘V`);
if (!clipSame) {
  failed++;
  console.log({ clipCode, clipOut, copied });
}
// The system (0.9): the page's answers; no arguments or variables; жүйеде_аш opens a tab.
let sysOut = '';
const sysAsked = [];
const opened = [];
const pageSystem = (name) => {
  sysAsked.push(name);
  return { батарея_деңгейі: 57, қуатқа_қосулы_ма: 'жалған', желі_бар_ма: 'ақиқат', жүйе_нұсқасы: 'Chrome 131 · macOS', жүйе_тілі: 'kk-KZ', экран_ені: 1512, экран_биіктігі: 982, процессор_саны: 10 }[name];
};
pageSystem.open = (address) => opened.push(address);
run(module, 'жаз(батарея_деңгейі(), қуатқа_қосулы_ма(), желі_бар_ма(), жүйе_нұсқасы(), жүйе_тілі());\nжаз(аргументтер(), "[" + орта_айнымалысы("HOME") + "]");\nжаз("[" + компьютер_аты() + пайдаланушы_аты() + "]", экран_ені(), экран_биіктігі(), процессор_саны(), жад_көлемі());\nбайқа { жаз(бос_орын("main.kza")); } ұста (қ) { жаз(қ); }\nжүйеде_аш("https://kza.kz");\nбайқа { жүйеде_аш("main.kza"); } ұста (қ) { жаз(қ); }\n', '', {
  write: (_, text) => (sysOut += text),
  sleep: busySleep,
  system: pageSystem,
});
const sysSame =
  sysOut === "57 жалған ақиқат Chrome 131 · macOS kk-KZ\n[] []\n[] 1512 982 10 -1\n\"main.kza\" жоқ\n'main.kza' ашылмады: тек http:// не https:// адрес, бар файл не бума ашылады\n" &&
  new Set(sysAsked).size === 9 &&
  JSON.stringify(opened) === '["https://kza.kz"]';
console.log(`${sysSame ? 'ok  ' : 'FAIL'} the system: the page's answers`);
if (!sysSame) {
  failed++;
  console.log({ sysOut, sysAsked, opened });
}
process.exit(failed ? 1 : 0);
