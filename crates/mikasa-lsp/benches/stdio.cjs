"use strict";
const { spawn } = require("child_process");
const { performance } = require("perf_hooks");
const { mkdirSync, writeFileSync, mkdtempSync, rmSync } = require("fs");
const { tmpdir } = require("os");
const { pathToFileURL } = require("url");
const { join } = require("path");

const { argv } = process;
const child = spawn(argv[2], { stdio: ["pipe", "pipe", "inherit"] });
const rows = Number(argv[3] ?? 1500);
const steps = Number(argv[4] ?? 24);
const initial = [];
const fixtures = mkdtempSync(join(tmpdir(), "mikasa-lsp-bench-"));
mkdirSync(fixtures, { recursive: true });
writeFileSync(join(fixtures, "properties.kson"), "$dependencies\n" + Array.from({ length: 160 }, (_, i) => `    lib${i} = "1"`).join("\n"));
for (let i = 0; i < 80; i++) initial.push(`import { member${i} } from lib${i};\n`);
for (let i = 0; i < rows; i++) initial.push(`func int label${i}(x: int) {\n    count = x + ${i}\n    return count\n}\n`);
const mainLine = "func main() { println(\"😀 result: ${label5(6)}\") }\n";
initial.push(mainLine);
const earlyArgument = mainLine.indexOf("label5(") + "label5(".length;
initial.push("/// A distinct late-document declaration with its own hover docs.\n");
initial.push("func int editor_probe(value: int) { return value }\n");
const callLine = "func call_probe() { println(editor_probe(42)) }\n";
initial.push(callLine);
const lookupLine = 80 + rows * 4 + 3;
const nameColumn = callLine.indexOf("editor_probe");
const argumentColumn = callLine.indexOf("editor_probe(") + "editor_probe(".length;
const uri = pathToFileURL(join(fixtures,"sample.mika")).href, source = initial.join("");
let buffer = Buffer.alloc(0), id = 0, incoming = [], waiters = [], diagnosticCount = 0;
const push = msg => {
    if (msg.method === "textDocument/publishDiagnostics") diagnosticCount++;
    const i = waiters.findIndex(w => w.pred(msg));
    if (i >= 0) waiters.splice(i,1)[0].resolve(msg);
    else incoming.push(msg);
};
function receive(pred) {
    const i = incoming.findIndex(pred);
    if (i >= 0) return Promise.resolve(incoming.splice(i, 1)[0]);
    return new Promise((resolve, reject) => {
        const timer = setTimeout(() => reject(new Error("LSP timeout")), 30000);
        waiters.push({ pred, resolve: x => { clearTimeout(timer); resolve(x); } });
    });
}
child.stdout.on("data", data => {
    buffer = Buffer.concat([buffer, data]);
    while (true) {
        const marker = buffer.indexOf("\r\n\r\n");
        if (marker < 0) return;
        const header = buffer.subarray(0, marker).toString();
        const match = header.match(/Content-Length:\s*(\d+)/i);
        if (!match) throw new Error(header);
        const len = +match[1], end = marker + 4 + len;
        if (buffer.length < end) return;
        push(JSON.parse(buffer.subarray(marker + 4, end)));
        buffer = buffer.subarray(end);
    }
});
function send(method, params, id) {
    const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", method, params, id }));
    child.stdin.write(Buffer.concat([Buffer.from(`Content-Length: ${body.length}\r\n\r\n`), body]));
}
async function request(method, params) {
    const key = ++id;
    send(method, params, key);
    const reply = await receive(x => x.id === key);
    if (reply.error) throw new Error(JSON.stringify(reply.error));
    return reply.result;
}
function edit(version, number) {
    send("textDocument/didChange", {
        textDocument: { uri, version },
        contentChanges: [{ range: { start: { line: 81, character: 4 }, end: { line: 81, character: 4 + 6 } }, text: `x${number.toString().padStart(5, "0")}` }],
    });
}
const diag = x => x.method === "textDocument/publishDiagnostics" && x.params.uri === uri;
const timer = async f => { const t = performance.now(); await f(); return performance.now() - t; };
const stats = a => { const t = a.slice().sort((a,b)=>a-b); return { p50:+t[Math.floor(t.length * .5)].toFixed(3), p95:+t[Math.floor(t.length * .95)].toFixed(3) }; };
(async () => {
    await request("initialize", { capabilities:{textDocument:{publishDiagnostics:{versionSupport:true}}}, rootUri:pathToFileURL(fixtures).href,processId:null });
    send("initialized", {});
    const openMs = await timer(async () => {
        send("textDocument/didOpen", {textDocument:{uri, version:1, text:source, languageId:"mikasa"}});
        await receive(diag);
    });
    const edits = [], semantic = [], folds = [], signatures = [];
    const hovers = [], definitions = [], lateSignatures = [];
    let firstHoverMs;
    const symbolParams = { textDocument:{uri}, position:{line:lookupLine,character:nameColumn+2} };
    const callParams = { textDocument:{uri}, position:{line:lookupLine,character:argumentColumn} };
    for (let i = 0; i < steps; i++) {
        edits.push(await timer(async () => { edit(i+2, i); await receive(diag); }));
        // Separate diagnostics latency from identical-revision request reuse.
        if (i === steps-1) {
            for (let j=0;j<steps;j++) semantic.push(await timer(() => request("textDocument/semanticTokens/full", {textDocument:{uri}})));
            for (let j=0;j<steps;j++) folds.push(await timer(() => request("textDocument/foldingRange", {textDocument:{uri}})));
            firstHoverMs = await timer(async () => {
                const hover = await request("textDocument/hover", symbolParams);
                if (!hover?.contents?.value?.includes("A distinct late-document declaration")) throw new Error(JSON.stringify(hover));
            });
            for (let j=0;j<steps;j++) hovers.push(await timer(() => request("textDocument/hover", symbolParams)));
            const knownDefinition = await request("textDocument/definition", symbolParams);
            if (knownDefinition?.range?.start?.line !== lookupLine-1) throw new Error(JSON.stringify(knownDefinition));
            for (let j=0;j<steps;j++) definitions.push(await timer(() => request("textDocument/definition", symbolParams)));
            const knownCall = await request("textDocument/signatureHelp", callParams);
            if (!knownCall?.signatures[0]?.label?.includes("editor_probe")) throw new Error(JSON.stringify(knownCall));
            for (let j=0;j<steps;j++) lateSignatures.push(await timer(() => request("textDocument/signatureHelp", callParams)));
            for (let j=0;j<steps;j++) signatures.push(await timer(() => request("textDocument/signatureHelp", {textDocument:{uri},position:{line:80+rows*4,character:earlyArgument}})));
        }
    }
    const before=diagnosticCount, highest=steps+52;
    const burstMs=await timer(async () => {
        for(let i=0;i<50;i++) edit(steps+3+i,900+i);
        // Unique final text makes the before/after fixture comparable even
        // for the legacy server which omitted the version field.
        send("textDocument/didChange",{textDocument:{uri,version:highest+1},contentChanges:[{range:null,text:`import { never } from missing_burst_marker\n${source}`}]});
        await receive(x=>diag(x) && x.params.diagnostics.some(d=>d.message.includes("missing_burst_marker")));
    });
    const count=diagnosticCount-before;
    await request("shutdown");
    send("exit");
    child.stdin.end();
    rmSync(fixtures, { recursive: true, force: true });
    console.log(JSON.stringify({bytes:Buffer.byteLength(source),rows,samples:steps,openMs:+openMs.toFixed(3),isolatedEditMs:stats(edits),warmSemanticMs:stats(semantic),warmFoldingMs:stats(folds),warmSignatureMs:stats(signatures),firstLateHoverMs:+firstHoverMs.toFixed(3),warmLateHoverMs:stats(hovers),warmLateDefinitionMs:stats(definitions),warmLateSignatureMs:stats(lateSignatures),burst51Ms:+burstMs.toFixed(3),burstPublications:count}));
})().catch(err => { console.error(err); child.kill(); rmSync(fixtures, { recursive: true, force: true }); process.exitCode=1; });
