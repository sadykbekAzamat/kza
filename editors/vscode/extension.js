// The KZA extension. Highlighting and snippets come from package.json; this file starts the
// KZA language server (`kzrunb lsp`) for errors while typing, completion, go to definition,
// hover and formatting. It speaks the Language Server Protocol itself, so the extension
// needs no other packages. Without `kzrunb`, everything else still works.

'use strict';

const vscode = require('vscode');
const { spawn } = require('child_process');

const INSTALL_URL = 'https://github.com/sadykbekAzamat/kza#install';

let server = null;
let buffer = Buffer.alloc(0);
let nextId = 1;
const pending = new Map();
let diagnostics = null;

function send(message) {
  if (!server) return;
  const body = Buffer.from(JSON.stringify({ jsonrpc: '2.0', ...message }), 'utf8');
  server.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
  server.stdin.write(body);
}

function request(method, params) {
  if (!server) return Promise.resolve(null);
  const id = nextId++;
  return new Promise((resolve) => {
    pending.set(id, resolve);
    send({ id, method, params });
  });
}

function notify(method, params) {
  send({ method, params });
}

/** Reads the server's messages: `Content-Length: n` headers, then n bytes of JSON. */
function onData(chunk) {
  buffer = Buffer.concat([buffer, chunk]);
  for (;;) {
    const headerEnd = buffer.indexOf('\r\n\r\n');
    if (headerEnd < 0) return;
    const header = buffer.subarray(0, headerEnd).toString('ascii');
    const match = /Content-Length: *(\d+)/i.exec(header);
    const length = match ? Number(match[1]) : 0;
    if (buffer.length < headerEnd + 4 + length) return;
    const body = buffer.subarray(headerEnd + 4, headerEnd + 4 + length).toString('utf8');
    buffer = buffer.subarray(headerEnd + 4 + length);
    let message;
    try {
      message = JSON.parse(body);
    } catch {
      continue;
    }
    if (message.id !== undefined && pending.has(message.id)) {
      pending.get(message.id)(message.result ?? null);
      pending.delete(message.id);
    } else if (message.method === 'textDocument/publishDiagnostics') {
      const uri = vscode.Uri.parse(message.params.uri);
      diagnostics.set(uri, message.params.diagnostics.map(toDiagnostic));
    }
  }
}

function toRange(range) {
  return new vscode.Range(
    range.start.line,
    range.start.character,
    range.end.line,
    range.end.character,
  );
}

function toDiagnostic(d) {
  const severity = [
    vscode.DiagnosticSeverity.Error,
    vscode.DiagnosticSeverity.Warning,
    vscode.DiagnosticSeverity.Information,
    vscode.DiagnosticSeverity.Hint,
  ][(d.severity || 1) - 1];
  const diagnostic = new vscode.Diagnostic(toRange(d.range), d.message, severity);
  diagnostic.source = d.source || 'kza';
  return diagnostic;
}

const isKza = (document) => document.languageId === 'kza';

function textDocument(document) {
  return { uri: document.uri.toString() };
}

function opened(document) {
  if (!isKza(document)) return;
  notify('textDocument/didOpen', {
    textDocument: {
      uri: document.uri.toString(),
      languageId: 'kza',
      version: document.version,
      text: document.getText(),
    },
  });
}

function position(document, pos) {
  return { textDocument: textDocument(document), position: { line: pos.line, character: pos.character } };
}

function stop() {
  for (const resolve of pending.values()) resolve(null);
  pending.clear();
  if (diagnostics) diagnostics.clear();
  server = null;
}

async function activate(context) {
  diagnostics = vscode.languages.createDiagnosticCollection('kza');
  context.subscriptions.push(diagnostics);

  const config = vscode.workspace.getConfiguration('kza');
  if (!config.get('server.enable', true)) return;
  const command = config.get('server.path') || 'kzrunb';

  server = spawn(command, ['lsp'], { stdio: ['pipe', 'pipe', 'ignore'] });
  server.on('error', (error) => {
    stop();
    if (error.code === 'ENOENT') {
      vscode.window
        .showInformationMessage(
          `KZA: '${command}' табылмады. Қателерді жазу кезінде көру үшін KZA-ны орнатыңыз ` +
            `(не "kza.server.path" баптауын көрсетіңіз). / kzrunb was not found.`,
          'Орнату / Install',
        )
        .then((choice) => {
          if (choice) vscode.env.openExternal(vscode.Uri.parse(INSTALL_URL));
        });
    }
  });
  server.on('exit', stop);
  server.stdout.on('data', onData);

  const init = await request('initialize', {
    processId: process.pid,
    rootUri: null,
    capabilities: {},
  });
  if (!init) return;
  notify('initialized', {});

  vscode.workspace.textDocuments.forEach(opened);
  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument(opened),
    vscode.workspace.onDidChangeTextDocument((event) => {
      if (!isKza(event.document)) return;
      notify('textDocument/didChange', {
        textDocument: { uri: event.document.uri.toString(), version: event.document.version },
        contentChanges: [{ text: event.document.getText() }],
      });
    }),
    vscode.workspace.onDidCloseTextDocument((document) => {
      if (isKza(document)) notify('textDocument/didClose', { textDocument: textDocument(document) });
    }),
    vscode.languages.registerCompletionItemProvider(
      'kza',
      {
        async provideCompletionItems(document, pos) {
          const items = (await request('textDocument/completion', position(document, pos))) || [];
          return items.map((item) => {
            const completion = new vscode.CompletionItem(item.label, (item.kind || 1) - 1);
            completion.detail = item.detail;
            return completion;
          });
        },
      },
      '.',
    ),
    vscode.languages.registerDefinitionProvider('kza', {
      async provideDefinition(document, pos) {
        const location = await request('textDocument/definition', position(document, pos));
        if (!location) return null;
        return new vscode.Location(vscode.Uri.parse(location.uri), toRange(location.range));
      },
    }),
    vscode.languages.registerHoverProvider('kza', {
      async provideHover(document, pos) {
        const hover = await request('textDocument/hover', position(document, pos));
        if (!hover) return null;
        return new vscode.Hover(new vscode.MarkdownString(hover.contents.value));
      },
    }),
    vscode.languages.registerDocumentFormattingEditProvider('kza', {
      async provideDocumentFormattingEdits(document, options) {
        const edits =
          (await request('textDocument/formatting', {
            textDocument: textDocument(document),
            options: { tabSize: options.tabSize, insertSpaces: options.insertSpaces },
          })) || [];
        return edits.map((edit) => vscode.TextEdit.replace(toRange(edit.range), edit.newText));
      },
    }),
  );
}

function deactivate() {
  if (!server) return undefined;
  const running = server;
  return request('shutdown', null).then(() => {
    notify('exit', null);
    setTimeout(() => running.kill(), 500);
  });
}

module.exports = { activate, deactivate };
