import http from "node:http";
import { randomInt } from "node:crypto";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { WebSocketServer } from "ws";
import { loadAcl, listDir } from "./folder.js";
import { loadAgents } from "./agents.js";
import { attachSession } from "./session.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..", "..");
const PORT = Number(process.env.RC_PORT ?? 7788);
const HOST = process.env.RC_HOST ?? "127.0.0.1";

async function main(): Promise<void> {
  const aclPath = path.join(ROOT, "shared", "shares.json");
  const agentsPath = path.join(ROOT, "shared", "agents.json");
  const acl = await loadAcl(aclPath);
  const agents = await loadAgents(agentsPath);
  const pairCode = String(randomInt(100000, 999999));

  if (acl.shares.length === 0) {
    // Sensible Windows default for first boot — Public folder only.
    acl.shares.push(path.resolve(process.env.PUBLIC ?? "C:\\Users\\Public"));
  }

  const server = http.createServer(async (req, res) => {
    if (req.method === "GET" && req.url === "/health") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({ ok: true, pairCode, transport: "ws-loopback" }));
      return;
    }

    if (req.method === "POST" && req.url === "/v1/fs/list") {
      let body = "";
      for await (const chunk of req) body += chunk;
      try {
        const { path: target } = JSON.parse(body) as { path: string };
        const entries = await listDir(target, acl);
        res.writeHead(200, { "content-type": "application/json" });
        res.end(JSON.stringify({ entries }));
      } catch (err) {
        res.writeHead(400, { "content-type": "application/json" });
        res.end(JSON.stringify({ error: String(err) }));
      }
      return;
    }

    res.writeHead(404);
    res.end("not found");
  });

  const wss = new WebSocketServer({ server, path: "/session" });
  wss.on("connection", (ws) => {
    attachSession(ws, { acl, agents, pairCode });
  });

  server.listen(PORT, HOST, () => {
    console.log(`Remote Control host listening on http://${HOST}:${PORT}`);
    console.log(`  WebSocket session: ws://${HOST}:${PORT}/session`);
    console.log(`  Pair code: ${pairCode}`);
    console.log(`  Shares (${acl.shares.length}):`);
    for (const s of acl.shares) console.log(`    - ${s}`);
    console.log(`  Agents: ${agents.agents.map((a) => a.id).join(", ")}`);
  });
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
