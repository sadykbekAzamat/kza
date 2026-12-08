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
    env: { ...process.env, NO_COLOR: '1', KZA_UI_HEADLESS: noWindow },
  });
  let out = '';
  let err = '';
  const code = run(module, source, input, {
    write: (stream, text) => (stream === 0 ? (out += text) : (err += text)),
    sleep: busySleep,
    ui: closeAtOnce,
  });
  // Random numbers and time differ from run to run: only the outcome must agree.
  const random = /кездейсоқ|уақыт/.test(source);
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
process.exit(failed ? 1 : 0);
