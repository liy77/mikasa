/** Wire protocol shared by host + future Mikasa client bridge. */

export type ClientMessage =
  | { type: "hello"; clientId?: string; pairCode?: string }
  | { type: "fs.list"; path: string; requestId: string }
  | { type: "fs.read"; path: string; requestId: string }
  | { type: "shell.exec"; cmd: string; cwd?: string; requestId: string }
  | { type: "agent.launch"; agentId: string; prompt: string; cwd?: string; requestId: string }
  | { type: "ping" };

export type ServerMessage =
  | { type: "welcome"; sessionId: string; pairCode: string; transport: "ws-loopback" }
  | { type: "fs.list.result"; requestId: string; entries: FsEntry[]; error?: string }
  | { type: "fs.read.result"; requestId: string; content?: string; error?: string }
  | { type: "shell.stdout"; requestId: string; chunk: string }
  | { type: "shell.stderr"; requestId: string; chunk: string }
  | { type: "shell.exit"; requestId: string; code: number | null }
  | { type: "agent.log"; requestId: string; chunk: string }
  | { type: "agent.exit"; requestId: string; code: number | null }
  | { type: "error"; message: string; requestId?: string }
  | { type: "pong" };

export type FsEntry = {
  name: string;
  path: string;
  kind: "file" | "dir" | "other";
  size?: number;
};

export function parseClientMessage(raw: string): ClientMessage | null {
  try {
    const msg = JSON.parse(raw) as ClientMessage;
    if (!msg || typeof msg !== "object" || typeof (msg as { type?: unknown }).type !== "string") {
      return null;
    }
    return msg;
  } catch {
    return null;
  }
}
