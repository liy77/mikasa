import * as fs from 'fs';
import * as path from 'path';
import * as vscode from 'vscode';
import { registerDebugger } from './debug';
import {
  LanguageClient,
  LanguageClientOptions,
  ServerOptions,
  TransportKind,
} from 'vscode-languageclient/node';

let client: LanguageClient | undefined;
let output: vscode.OutputChannel | undefined;
let status: vscode.StatusBarItem | undefined;
let pending: Promise<void> = Promise.resolve();

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  output = vscode.window.createOutputChannel('Mikasa Language Server');
  status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 90);
  status.command = 'mikasa.restartLanguageServer';
  context.subscriptions.push(output, status);

  registerDebugger(context);

  const restart = () => {
    pending = pending.then(async () => {
      await deactivate();
      await startServer(context);
    });
    return pending;
  };
  context.subscriptions.push(
    vscode.commands.registerCommand('mikasa.restartLanguageServer', restart),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (
        event.affectsConfiguration('mikasa.serverPath') ||
        event.affectsConfiguration('mikasa.diagnosticTarget')
      ) {
        void restart();
      }
    })
  );
  // Open completion as soon as an import list or module path is started.
  context.subscriptions.push(
    vscode.workspace.onDidChangeTextDocument((event) => {
      const editor = vscode.window.activeTextEditor;
      if (
        event.document.languageId !== 'mikasa' ||
        editor?.document !== event.document ||
        event.contentChanges.length !== 1
      ) {
        return;
      }
      const change = event.contentChanges[0];
      if (change.rangeLength !== 0 || !['{', ' ', ',', '"'].includes(change.text)) return;
      const line = event.document.lineAt(change.range.start.line).text;
      const before = line.slice(0, change.range.start.character + 1);
      if (/^\s*import\s*(?:\{(?:[^}]*,)?\s*|.*\bfrom\s+"?)$/.test(before)) {
        setTimeout(() => vscode.commands.executeCommand('editor.action.triggerSuggest'), 50);
      }
    })
  );
  await restart();
}

async function reportFailure(message: string): Promise<void> {
  if (status) {
    status.text = '$(error) Mikasa';
    status.tooltip = `${message}\nClick to retry.`;
    status.show();
  }
  const choice = await vscode.window.showErrorMessage(message, 'Open Settings', 'Retry');
  if (choice === 'Open Settings') {
    await vscode.commands.executeCommand('workbench.action.openSettings', 'mikasa.serverPath');
  } else if (choice === 'Retry') {
    await vscode.commands.executeCommand('mikasa.restartLanguageServer');
  }
}

async function startServer(context: vscode.ExtensionContext): Promise<void> {
  const config = vscode.workspace.getConfiguration('mikasa');
  const rawPath = config.get<string>('serverPath', 'mikasa-lsp').trim() || 'mikasa-lsp';
  let serverPath = resolvePath(rawPath);

  // The bare default searches the dev tree and the Mikasa install location.
  if (rawPath === 'mikasa-lsp') {
    serverPath = locateServer(context) ?? serverPath;
  }
  output?.appendLine(`[mikasa] serverPath (raw)=${rawPath} resolved=${serverPath}`);

  if (path.isAbsolute(serverPath) && !fs.existsSync(serverPath)) {
    void reportFailure(`mikasa-lsp not found at "${serverPath}".`);
    return;
  }

  const serverOptions: ServerOptions = {
    run: { command: serverPath, transport: TransportKind.stdio },
    debug: { command: serverPath, transport: TransportKind.stdio },
  };
  const clientOptions: LanguageClientOptions = {
    documentSelector: [{ scheme: 'file', language: 'mikasa' }],
    initializationOptions: { mikasaTarget: config.get('diagnosticTarget', {}) },
    outputChannel: output,
  };
  const next = new LanguageClient('mikasa', 'Mikasa Language Server', serverOptions, clientOptions);
  status?.hide();
  try {
    await next.start();
    client = next;
  } catch (err) {
    void reportFailure(`Could not start mikasa-lsp at "${serverPath}". (${err})`);
  }
}

/**
 * Expand `${workspaceFolder}` and `${workspaceFolder:NAME}` placeholders.
 * VSCode resolves these automatically inside `launch.json`/`tasks.json` but
 * not inside arbitrary extension settings — the extension has to do it.
 */
function resolvePath(input: string): string {
  const folders = vscode.workspace.workspaceFolders ?? [];
  const primary = folders[0]?.uri.fsPath;

  let out = input.replace(/\$\{workspaceFolder(?::([^}]+))?\}/g, (_match, name) => {
    if (name) {
      const found = folders.find((f) => f.name === name);
      return found ? found.uri.fsPath : '';
    }
    return primary ?? '';
  });

  // Tilde-expansion for ~/ paths.
  if (out.startsWith('~/') || out.startsWith('~\\')) {
    out = path.join(require('os').homedir(), out.slice(2));
  }

  // Normalize separators on Windows so a posix-style path still resolves.
  if (process.platform === 'win32' && out.includes('/')) {
    out = path.normalize(out);
  }

  return out;
}

/**
 * Locate a built `mikasa-lsp` binary under a `target/{release,debug}` directory
 * by walking up from the workspace folders and the extension itself. Returns the
 * path, or undefined to fall back to a PATH lookup of the bare name.
 */
function locateServer(context: vscode.ExtensionContext): string | undefined {
  const exe = process.platform === 'win32' ? 'mikasa-lsp.exe' : 'mikasa-lsp';
  const roots: string[] = [];
  for (const f of vscode.workspace.workspaceFolders ?? []) {
    roots.push(f.uri.fsPath);
  }
  roots.push(context.extensionPath);

  for (const root of roots) {
    let dir = root;
    for (let i = 0; i < 6; i++) {
      for (const profile of ['release', 'debug']) {
        const cand = path.join(dir, 'target', profile, exe);
        if (fs.existsSync(cand)) {
          return cand;
        }
      }
      const parent = path.dirname(dir);
      if (parent === dir) break;
      dir = parent;
    }
  }
  const home = require('os').homedir();
  const installs = [process.env.MIKASA_PATH, path.join(home, '.mikasa')];
  for (const root of installs) {
    const cand = root && path.join(root, 'bin', exe);
    if (cand && fs.existsSync(cand)) {
      return cand;
    }
  }
  return undefined;
}

export async function deactivate(): Promise<void> {
  const current = client;
  client = undefined;
  if (current) {
    await current.stop();
  }
}
