import { spawn } from "node:child_process";
import path from "node:path";
import type { FolderAcl } from "./folder.js";
import { isPathAllowed } from "./folder.js";

export type ShellHandlers = {
  onStdout: (chunk: string) => void;
  onStderr: (chunk: string) => void;
  onExit: (code: number | null) => void;
};

const DENY = [/rm\s+-rf\s+[\\/]/i, /format\s+[a-z]:/i, /del\s+\/s\s+\/q\s+[a-z]:\\/i];

export function assertSafeCommand(cmd: string): void {
  for (const re of DENY) {
    if (re.test(cmd)) {
      throw new Error("command blocked by host sandbox policy");
    }
  }
}

export function runCommand(
  cmd: string,
  cwd: string | undefined,
  acl: FolderAcl,
  handlers: ShellHandlers,
): void {
  assertSafeCommand(cmd);
  const workdir = cwd ? path.resolve(cwd) : process.cwd();
  if (cwd && !isPathAllowed(workdir, acl) && acl.shares.length > 0) {
    throw new Error("cwd outside shared ACL");
  }

  const child = spawn(cmd, {
    cwd: workdir,
    shell: true,
    windowsHide: true,
    env: {
      ...process.env,
      REMOTE_CONTROL_HOST: "1",
    },
  });

  child.stdout?.on("data", (buf: Buffer) => handlers.onStdout(buf.toString("utf8")));
  child.stderr?.on("data", (buf: Buffer) => handlers.onStderr(buf.toString("utf8")));
  child.on("error", (err) => {
    handlers.onStderr(String(err));
    handlers.onExit(1);
  });
  child.on("close", (code) => handlers.onExit(code));
}
