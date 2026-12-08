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

let failed = 0;
for (const path of programs) {
  const source = readFileSync(path, 'utf8');
  const expected = spawnSync(kzrunb, ['run', path], {
    input,
    encoding: 'utf8',
    env: { ...process.env, NO_COLOR: '1' },
  });
  let out = '';
  let err = '';
  const code = run(module, source, input, {
    write: (stream, text) => (stream === 0 ? (out += text) : (err += text)),
    sleep: busySleep,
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
process.exit(failed ? 1 : 0);
