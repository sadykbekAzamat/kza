// Runs one KZA program at a time, off the page's thread, so that a long or endless program
// never freezes the page (the page stops it by ending this worker).

import { run, version, busySleep } from './kza.js';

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

onmessage = async ({ data: { source, input } }) => {
  const module = await modulePromise;
  const write = (stream, text) => postMessage({ type: 'write', stream, text });
  let code;
  try {
    code = run(module, source, input, { write, sleep: busySleep });
  } catch (error) {
    // The interpreter itself stopped: too deep a recursion for the browser, or a bug.
    const message = error instanceof RangeError ? DEPTH : `Ішкі қате: ${error.message}`;
    write(1, `\n${message}\n`);
    code = 1;
  }
  postMessage({ type: 'done', code });
};
