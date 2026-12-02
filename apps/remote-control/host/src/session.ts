import { randomBytes } from "node:crypto";
import type { WebSocket } from "ws";
import { listDir, readFileLimited, type FolderAcl } from "./folder.js";
import { launchAgent, type AgentsConfig } from "./agents.js";
import { runCommand } from "./shell.js";
import { parseClientMessage, type ServerMessage } from "./protocol.js";

export type SessionContext = {
  acl: FolderAcl;
  agents: AgentsConfig;
  pairCode: string;
};

function send(ws: WebSocket, msg: ServerMessage): void {
  if (ws.readyState === ws.OPEN) {
    ws.send(JSON.stringify(msg));
  }
}

export function attachSession(ws: WebSocket, ctx: SessionContext): void {
  const sessionId = randomBytes(8).toString("hex");
  send(ws, {
    type: "welcome",
    sessionId,
    pairCode: ctx.pairCode,
    transport: "ws-loopback",
  });

  ws.on("message", async (data) => {
    const raw = typeof data === "string" ? data : data.toString("utf8");
    const msg = parseClientMessage(raw);
    if (!msg) {
      send(ws, { type: "error", message: "invalid JSON message" });
      return;
    }

    try {
      switch (msg.type) {
        case "hello":
          send(ws, {
            type: "welcome",
            sessionId,
            pairCode: ctx.pairCode,
            transport: "ws-loopback",
          });
          break;
        case "ping":
          send(ws, { type: "pong" });
          break;
        case "fs.list": {
          try {
            const entries = await listDir(msg.path, ctx.acl);
            send(ws, { type: "fs.list.result", requestId: msg.requestId, entries });
          } catch (err) {
            send(ws, {
              type: "fs.list.result",
              requestId: msg.requestId,
              entries: [],
              error: String(err),
            });
          }
          break;
        }
        case "fs.read": {
          try {
            const content = await readFileLimited(msg.path, ctx.acl);
            send(ws, { type: "fs.read.result", requestId: msg.requestId, content });
          } catch (err) {
            send(ws, {
              type: "fs.read.result",
              requestId: msg.requestId,
              error: String(err),
            });
          }
          break;
        }
        case "shell.exec": {
          runCommand(msg.cmd, msg.cwd, ctx.acl, {
            onStdout: (chunk) =>
              send(ws, { type: "shell.stdout", requestId: msg.requestId, chunk }),
            onStderr: (chunk) =>
              send(ws, { type: "shell.stderr", requestId: msg.requestId, chunk }),
            onExit: (code) =>
              send(ws, { type: "shell.exit", requestId: msg.requestId, code }),
          });
          break;
        }
        case "agent.launch": {
          launchAgent(msg.agentId, msg.prompt, msg.cwd, ctx.agents, ctx.acl, {
            onStdout: (chunk) =>
              send(ws, { type: "agent.log", requestId: msg.requestId, chunk }),
            onStderr: (chunk) =>
              send(ws, { type: "agent.log", requestId: msg.requestId, chunk }),
            onExit: (code) =>
              send(ws, { type: "agent.exit", requestId: msg.requestId, code }),
          });
          break;
        }
        default:
          send(ws, { type: "error", message: "unknown message type" });
      }
    } catch (err) {
      send(ws, { type: "error", message: String(err) });
    }
  });
}
