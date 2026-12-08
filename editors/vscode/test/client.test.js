// Tests extension.js without VS Code: a stand-in `vscode` module records what the extension
// does, while the real `kzrunb lsp` answers. Usage: KZRUNB=path/to/kzrunb node test/client.test.js

'use strict';

const assert = require('assert');
const Module = require('module');
const path = require('path');

const handlers = {};
const providers = {};
const published = new Map();
const messages = [];

class Range {
  constructor(a, b, c, d) {
    Object.assign(this, { start: { line: a, character: b }, end: { line: c, character: d } });
  }
}
const Uri = { parse: (value) => ({ value, toString: () => value }) };
const vscode = {
  Range,
  Uri,
  Location: class { constructor(uri, range) { Object.assign(this, { uri, range }); } },
  Hover: class { constructor(contents) { this.contents = contents; } },
  MarkdownString: class { constructor(value) { this.value = value; } },
  CompletionItem: class { constructor(label, kind) { Object.assign(this, { label, kind }); } },
  Diagnostic: class { constructor(range, message, severity) { Object.assign(this, { range, message, severity }); } },
  TextEdit: { replace: (range, newText) => ({ range, newText }) },
  DiagnosticSeverity: { Error: 0, Warning: 1, Information: 2, Hint: 3 },
  languages: {
    createDiagnosticCollection: () => ({
      set: (uri, list) => published.set(uri.toString(), list),
      clear: () => published.clear(),
      dispose() {},
    }),
    registerCompletionItemProvider: (_, p) => ((providers.completion = p), { dispose() {} }),
    registerDefinitionProvider: (_, p) => ((providers.definition = p), { dispose() {} }),
    registerHoverProvider: (_, p) => ((providers.hover = p), { dispose() {} }),
    registerDocumentFormattingEditProvider: (_, p) => ((providers.format = p), { dispose() {} }),
  },
  workspace: {
    serverPath: process.env.KZRUNB || 'kzrunb',
    getConfiguration: () => ({
      get: (key, fallback) => (key === 'server.path' ? vscode.workspace.serverPath : fallback),
    }),
    textDocuments: [],
    onDidOpenTextDocument: (h) => ((handlers.open = h), { dispose() {} }),
    onDidChangeTextDocument: (h) => ((handlers.change = h), { dispose() {} }),
    onDidCloseTextDocument: (h) => ((handlers.close = h), { dispose() {} }),
  },
  window: { showInformationMessage: (m) => (messages.push(m), Promise.resolve(undefined)) },
  env: { openExternal() {} },
};

const load = Module._load;
Module._load = function (request, ...rest) {
  return request === 'vscode' ? vscode : load.call(this, request, ...rest);
};

const wait = async (condition) => {
  for (let i = 0; i < 100 && !condition(); i++) await new Promise((r) => setTimeout(r, 30));
  assert.ok(condition(), 'timed out');
};

async function main() {
  const extension = require(path.join(__dirname, '..', 'extension.js'));
  const uri = 'file:///tmp/kza-client-test/main.kza';
  let text = 'функция қос(а: бүтін): бүтін {\n    қайтар а;\n}\nжас(қос(1));\n';
  const document = {
    uri: Uri.parse(uri),
    languageId: 'kza',
    version: 1,
    getText: () => text,
  };
  vscode.workspace.textDocuments = [document];
  await extension.activate({ subscriptions: [] });

  // The error appears while typing, with a hint.
  await wait(() => published.has(uri));
  const [diagnostic] = published.get(uri);
  assert.match(diagnostic.message, /белгісіз атау 'жас'.*'жаз'/);
  assert.deepStrictEqual(diagnostic.range.start, { line: 3, character: 0 });

  // ... and goes when it is fixed.
  text = text.replace('жас(', 'жаз(');
  handlers.change({ document });
  await wait(() => published.get(uri).length === 0);

  const items = await providers.completion.provideCompletionItems(document, { line: 3, character: 0 });
  const labels = items.map((i) => i.label);
  assert.ok(labels.includes('егер') && labels.includes('қос'), labels.join(' '));

  const location = await providers.definition.provideDefinition(document, { line: 3, character: 5 });
  assert.deepStrictEqual(location.range.start, { line: 0, character: 8 });

  const hover = await providers.hover.provideHover(document, { line: 3, character: 5 });
  assert.match(hover.contents.value, /функция қос\(а: бүтін\): бүтін/);

  text = 'егер ақиқат {\nжаз(1);\n}';
  handlers.change({ document });
  const edits = await providers.format.provideDocumentFormattingEdits(document, { tabSize: 4, insertSpaces: true });
  assert.strictEqual(edits[0].newText, 'егер ақиқат {\n    жаз(1);\n}\n');

  await extension.deactivate();

  // Without kzrunb: a message, and no failure.
  vscode.workspace.serverPath = '/nonexistent/kzrunb';
  delete require.cache[require.resolve('../extension.js')];
  await require('../extension.js').activate({ subscriptions: [] });
  await wait(() => messages.length === 1);
  assert.match(messages[0], /табылмады/);
  console.log('extension client: ok');
}

main().then(
  () => process.exit(0),
  (error) => {
    console.error(error);
    process.exit(1);
  },
);
