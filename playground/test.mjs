// Runs every example and tutorial program with kza.wasm and compares the result with
// `kzrunb run`: the same output, the same errors.
// Usage (after build.sh): node test.mjs [path to kzrunb]

import { readFileSync, readdirSync, writeFileSync, mkdtempSync, mkdirSync } from 'node:fs';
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
  frame([{ rgba }]) {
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
// оқиға_күт(мс) (0.10): the page is told how long to wait — false a frame, true until input,
// a number at most that many ms; a limit below 0 is the usual error.
const waits = [];
let waitOut = '';
const waitCode = run(module, 'терезе(10, 10, "т");\nкадр();\nоқиға_күт();\nоқиға_күт(25);\nоқиға_күт(0);\nбайқа { оқиға_күт(-1); } ұста (қ) { жаз(қ); }\n', '', {
  write: (_, text) => (waitOut += text),
  sleep: busySleep,
  ui: { open: () => 1, frame: (pictures, wait) => (waits.push(wait), ''), close() {} },
});
const waitSame = waitCode === 0 && JSON.stringify(waits) === '[false,true,25,0]' && waitOut === 'оқиға_күт: күту уақыты 0-ден кем болмауы керек\n';
console.log(`${waitSame ? 'ok  ' : 'FAIL'} waiting: a frame, until input, at most 25 ms`);
if (!waitSame) {
  failed++;
  console.log({ waitCode, waits, waitOut });
}
// Timers in @терезе (0.10): the app waits for its next timer with a number of ms.
const timerWaits = [];
let timerOut = '';
const timerCode = run(module, 'жүкте "@терезе";\nтұрақты жазу = жаңа Жазу("0");\nайнымалы рет = 0;\nтұрақты қ = жаңа Қосымша("Таймер", 200, 100);\nқ.қос(жазу);\nқ.таймер_қос(50, функция() {\n    рет = рет + 1;\n    жазу.мәтіні = мәтінге(рет);\n    егер рет == 3 {\n        қ.жап();\n    }\n});\nқ.іске_қос();\nжаз(рет, жазу.мәтіні);\n', '', {
  write: (_, text) => (timerOut += text),
  sleep: busySleep,
  ui: { open: () => 1, frame: (pictures, wait) => { timerWaits.push(wait); if (typeof wait === 'number') busySleep(wait); return ''; }, close() {} },
});
const timerSame = timerCode === 0 && timerOut === '3 3\n' && timerWaits.length >= 3 && timerWaits.every((w) => typeof w === 'number' && w <= 50);
console.log(`${timerSame ? 'ok  ' : 'FAIL'} timers: three ticks of 50 ms, each wait a number`);
if (!timerSame) {
  failed++;
  console.log({ timerCode, timerOut, timerWaits });
}
// Several windows (0.10): a canvas for each — the page is told each window's number and
// owner, gets every open window's picture in a frame and answers with `@k` input; a palette,
// a modal window and a message in @терезе give the same output and frames as `kzrunb run`.
const appWindows = readFileSync(join(root, 'tests/app_windows.kza'), 'utf8');
const appScript = `2 @2 тінтуір 40 30
2 @2 басу
3 @2 жіберу
4 тінтуір 40 65
4 басу
5 жіберу
6 тінтуір 40 115
6 басу
7 жіберу
9 тінтуір 40 65
9 басу
10 жіберу
11 @3 перне tab
12 @3 мәтін Айгерім
13 @3 перне tab
14 @3 перне енгізу
16 тінтуір 40 65
16 басу
17 жіберу
18 тінтуір 40 115
18 басу
19 жіберу
21 @4 перне шығу
23 @2 тінтуір 40 78
23 @2 басу
24 @2 жіберу
26 тінтуір 40 65
26 басу
27 жіберу
28 @2 перне енгізу
30 @2 жабу
32 жабу
`;
const appEvents = appScript.trim().split('\n').map((l) => [Number(l.split(' ')[0]), l.slice(l.indexOf(' ') + 1)]);
const appLast = Math.max(...appEvents.map(([n]) => n));
let appTrace = '';
let appOut = '';
let appShown = 0;
const appOpened = [];
const appClosed = [];
const appCode = run(module, appWindows, '', {
  write: (stream, text) => (stream === 0 ? (appOut += text) : (appTrace += text)),
  sleep: busySleep,
  ui: {
    open(width, height, title, number, owner) {
      appOpened.push([number, owner, width, height]);
      if (number > 1) appTrace += `терезе @${number} ашу ${title}\n`;
      return 1;
    },
    frame(pictures) {
      appShown++;
      for (const { number, rgba } of pictures) {
        appTrace += `кадр ${appShown}${number > 1 ? ` @${number}` : ''} ${fnv(rgba)}\n`;
      }
      if (appShown > appLast) return pictures.map(({ number }) => (number > 1 ? `@${number} жабу` : 'жабу')).join('\n');
      return appEvents.filter(([n]) => n === appShown).map(([, e]) => e).join('\n');
    },
    close: (number) => appClosed.push(number),
    act(words, number) {
      appTrace += `терезе ${number > 1 ? `@${number} ` : ''}${words}\n`;
    },
  },
});
const appScriptFile = join(scratch, 'app-windows.txt');
writeFileSync(appScriptFile, appScript);
const appNative = spawnSync(kzrunb, ['run', join(root, 'tests/app_windows.kza')], {
  encoding: 'utf8',
  env: { ...process.env, NO_COLOR: '1', KZA_UI_HEADLESS: appScriptFile, KZA_UI_TRACE: '1' },
});
const appSame =
  appCode === appNative.status &&
  appOut === appNative.stdout &&
  appTrace === appNative.stderr &&
  JSON.stringify(appOpened) === '[[1,0,320,220],[2,1,160,120],[3,1,260,160],[4,1,260,160]]' &&
  JSON.stringify(appClosed) === '[3,4]';
console.log(`${appSame ? 'ok  ' : 'FAIL'} several windows: ${appShown} frames, a palette and a modal window`);
if (!appSame) {
  failed++;
  console.log({ appCode, appOut, appOpened, appClosed, appTrace, native: [appNative.status, appNative.stdout, appNative.stderr] });
}
// терезе_суретін_сақта (0.10): the window's picture as a PNG file in a data folder, which the
// page keeps (base64) — the same bytes as kzrunb run.
const pictures = {};
let pictureOut = '';
const pictureProgram = 'терезе(40, 30, "т");\nфон("көк");\nшеңбер(20, 15, 9, "#e53935");\nтұрақты ж = жол_біріктір(деректер_бумасы("Сурет"), "а.png");\nтерезе_суретін_сақта(ж);\nжаз(сурет_ені(ж), сурет_биіктігі(ж), файл_бар_ма(ж));\n';
const pictureCode = run(module, pictureProgram, '', {
  write: (_, text) => (pictureOut += text),
  sleep: busySleep,
  ui: closeAtOnce,
  files: { load: () => ({ ...pictures }), save: (path, data) => (pictures[path] = data) },
});
const pictureDir = join(scratch, 'picture');
mkdirSync(pictureDir);
writeFileSync(join(pictureDir, 'p.kza'), pictureProgram.replace('жол_біріктір(деректер_бумасы("Сурет"), "а.png")', '"а.png"'));
spawnSync(kzrunb, ['run', 'p.kza'], { cwd: pictureDir, encoding: 'utf8', env: { ...process.env, KZA_UI_HEADLESS: noWindow } });
const pictureSame =
  pictureCode === 0 &&
  pictureOut === '40 30 ақиқат\n' &&
  pictures['/деректер/Сурет/а.png'] === readFileSync(join(pictureDir, 'а.png')).toString('base64');
console.log(`${pictureSame ? 'ok  ' : 'FAIL'} a window's picture: a PNG in a data folder, the same bytes`);
if (!pictureSame) {
  failed++;
  console.log({ pictureCode, pictureOut, keys: Object.keys(pictures) });
}
// Cameras and sound (0.10): the page's devices (here a fake page) — a camera whose frame is new
// at each look, a microphone that hears three samples after each `mic_on`, speakers that
// take PCM; a snapshot and a recording in a data folder, a video downloaded (/жүктеу).
const mediaAsked = [];
const mediaPlayed = [];
let mediaFrame = 0;
let heard = false;
const fakeMedia = {
  ask(request) {
    mediaAsked.push(request);
    if (request === 'cameras') return 'Сынақ камерасы';
    if (request === 'mic_on') heard = false;
    return request.startsWith('camera_on') || request === 'mic_on' ? 'ok' : '';
  },
  frame(camera, seen) {
    mediaFrame++;
    const rgba = new Uint8Array(8 * 6 * 4).map((_, i) => (i % 4 === 3 ? 255 : (mediaFrame * 40 + i) % 256));
    return { number: mediaFrame, width: 8, height: 6, rgba };
  },
  takeSamples() {
    if (heard) return new Int16Array(0);
    heard = true;
    return Int16Array.from([1000, -2000, 3000]);
  },
  play: (channels, rate, bits, bytes) => mediaPlayed.push([channels, rate, bits, bytes.length]),
  stop() {},
};
const mediaFiles = {};
let mediaOut = '';
const mediaCode = run(module, 'жаз(камералар());\nтұрақты к = камера_қос();\nтерезе(40, 30, "к");\nайнымалы н = 0;\nәзірге терезе_ашық_па() және н < 3 {\n    сурет_сал(к, 0, 0);\n    н = н + 1;\n    кадр();\n}\nжаз(сурет_ені(к), сурет_биіктігі(к));\nтұрақты д = деректер_бумасы("Камера");\nсуретке_түсір(к, жол_біріктір(д, "сурет.png"));\nмикрофон_жазу(жол_біріктір(д, "дыбыс.wav"));\nкадр();\nжаз(дыбыс_деңгейі());\nжазуды_тоқтат();\nдыбыс_ойнат(жол_біріктір(д, "дыбыс.wav"));\nбейне_жазу(к, "/жүктеу/бейне.mov");\nкадр();\nкадр();\nжазуды_тоқтат();\nкамера_тоқтат(к);\nжаз("бітті");\n', '', {
  write: (_, text) => (mediaOut += text),
  sleep: busySleep,
  ui: { open: () => 1, frame: () => '', close() {} },
  files: { load: () => ({ ...mediaFiles }), save: (path, data) => (mediaFiles[path] = data) },
  media: fakeMedia,
});
const wav = Buffer.from(mediaFiles['/деректер/Камера/дыбыс.wav'] || '', 'base64');
const movie = Buffer.from(mediaFiles['/жүктеу/бейне.mov'] || '', 'base64');
const mediaSame =
  mediaCode === 0 &&
  mediaOut === '["Сынақ камерасы"]\n8 6\n9\nбітті\n' &&
  JSON.stringify(mediaAsked) === JSON.stringify(['cameras', 'cameras', 'camera_on 0', 'mic_on', 'mic_off', 'mic_on', 'mic_off', 'camera_off 0']) &&
  wav.length === 44 + 6 &&
  wav.readInt16LE(44) === 1000 && wav.readInt16LE(46) === -2000 && wav.readInt16LE(48) === 3000 &&
  JSON.stringify(mediaPlayed) === '[[1,44100,16,6]]' &&
  Buffer.from(mediaFiles['/деректер/Камера/сурет.png'] || '', 'base64').subarray(1, 4).toString() === 'PNG' &&
  movie.subarray(4, 12).toString() === 'ftypqt  ' &&
  movie.includes(Buffer.from('jpeg')) && movie.includes(Buffer.from('sowt'));
console.log(`${mediaSame ? 'ok  ' : 'FAIL'} cameras and sound: the page's devices, files kept and downloaded`);
if (!mediaSame) {
  failed++;
  console.log({ mediaCode, mediaOut, mediaAsked, mediaPlayed, keys: Object.keys(mediaFiles), wav: wav.length, movie: movie.length });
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
