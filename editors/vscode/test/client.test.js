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
const commands = {};
const terminals = [];

class Range {
  constructor(a, b, c, d) {
    Object.assign(this, { start: { line: a, character: b }, end: { line: c, character: d } });
  }
}
const Uri = { parse: (value) => ({ value, toString: () => value }) };
const fileUri = (fsPath) => ({ fsPath, toString: () => `file://${fsPath}` });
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
    openTextDocument: async (uri) => vscode.workspace.textDocuments.find((d) => d.uri === uri),
    onDidOpenTextDocument: (h) => ((handlers.open = h), { dispose() {} }),
    onDidChangeTextDocument: (h) => ((handlers.change = h), { dispose() {} }),
    onDidCloseTextDocument: (h) => ((handlers.close = h), { dispose() {} }),
  },
  window: {
    showInformationMessage: (m) => (messages.push(m), Promise.resolve(undefined)),
    activeTextEditor: undefined,
    createTerminal: (options) => {
      const terminal = { options, sent: [], shown: false, disposed: false };
      terminal.sendText = (text) => terminal.sent.push(text);
      terminal.show = () => (terminal.shown = true);
      terminal.dispose = () => (terminal.disposed = true);
      terminals.push(terminal);
      return terminal;
    },
    onDidCloseTerminal: () => ({ dispose() {} }),
  },
  commands: {
    registerCommand: (name, run) => ((commands[name] = run), { dispose() {} }),
  },
  env: { openExternal() {}, shell: '/bin/zsh' },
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

  // ▷ runs the program in the KZA terminal, in its folder, after saving the KZA files.
  const saved = [];
  const program = {
    uri: fileUri('/tmp/менің жобам/сәлем.kza'),
    languageId: 'kza',
    isDirty: true,
    isUntitled: false,
    save: async () => (saved.push('сәлем.kza'), true),
  };
  const notes = { uri: fileUri('/tmp/a.txt'), languageId: 'plaintext', isDirty: true, save: async () => saved.push('a.txt') };
  vscode.workspace.textDocuments = [program, notes];
  vscode.window.activeTextEditor = { document: program };
  await commands['kza.run']();
  assert.deepStrictEqual(saved, ['сәлем.kza']);
  assert.strictEqual(terminals.length, 1);
  assert.deepStrictEqual(terminals[0].options, { name: 'KZA', cwd: '/tmp/менің жобам' });
  assert.ok(terminals[0].shown);
  assert.deepStrictEqual(terminals[0].sent, [`${vscode.workspace.serverPath} run сәлем.kza`]);
  // Again, from the explorer's menu, as a build: the last terminal goes, a new one is used.
  vscode.window.activeTextEditor = undefined;
  await commands['kza.build'](program.uri);
  assert.ok(terminals[0].disposed);
  assert.deepStrictEqual(terminals[1].sent, [`${vscode.workspace.serverPath} build сәлем.kza`]);
  // Not a KZA file: a message, no terminal.
  vscode.window.activeTextEditor = { document: notes };
  await commands['kza.run']();
  assert.strictEqual(terminals.length, 2);
  assert.match(messages.pop(), /\.kza файлын ашыңыз/);
  // Every shell gets a line it understands.
  assert.strictEqual(extension.shellKind('C:\\Windows\\System32\\cmd.exe', 'win32'), 'cmd');
  assert.strictEqual(extension.shellKind('C:\\Program Files\\PowerShell\\7\\pwsh.exe', 'win32'), 'powershell');
  assert.strictEqual(extension.shellKind('', 'win32'), 'powershell');
  assert.strictEqual(extension.shellKind('/bin/bash', 'linux'), 'posix');
  assert.strictEqual(
    extension.commandLine('/Users/a b/kzrunb', 'run', "it's мен.kza", 'posix'),
    "'/Users/a b/kzrunb' run 'it'\\''s мен.kza'",
  );
  assert.strictEqual(
    extension.commandLine('C:\\Program Files\\kza\\kzrunb.exe', 'run', "it's.kza", 'powershell'),
    "& 'C:\\Program Files\\kza\\kzrunb.exe' run 'it''s.kza'",
  );
  assert.strictEqual(
    extension.commandLine('C:\\Program Files\\kza\\kzrunb.exe', 'build', 'a b.kza', 'cmd'),
    '"C:\\Program Files\\kza\\kzrunb.exe" build "a b.kza"',
  );
  assert.strictEqual(extension.commandLine('kzrunb', 'run', 'сәлем.kza', 'powershell'), 'kzrunb run сәлем.kza');
  assert.strictEqual(extension.commandLine('C:\\kza\\kzrunb.exe', 'run', 'а.kza', 'cmd'), 'C:\\kza\\kzrunb.exe run а.kza');
  assert.strictEqual(extension.commandLine('kzrunb', 'run', 'a\\b.kza', 'posix'), "kzrunb run 'a\\b.kza'");

  await extension.deactivate();

  // Without kzrunb: a message, and no failure.
  vscode.workspace.serverPath = '/nonexistent/kzrunb';
  delete require.cache[require.resolve('../extension.js')];
  await require('../extension.js').activate({ subscriptions: [] });
  await wait(() => messages.length === 1);
  assert.match(messages[0], /табылмады/);
  // ▷ then says the same instead of typing a command that cannot run.
  vscode.window.activeTextEditor = { document: program };
  await commands['kza.run']();
  assert.strictEqual(terminals.length, 2);
  assert.match(messages[1], /табылмады/);
  console.log('extension client: ok');
}

main().then(
  () => process.exit(0),
  (error) => {
    console.error(error);
    process.exit(1);
  },
);
