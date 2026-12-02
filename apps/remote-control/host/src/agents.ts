import fs from "node:fs/promises";
import path from "node:path";
import { runCommand, type ShellHandlers } from "./shell.js";
import type { FolderAcl } from "./folder.js";

export type AgentDef = {
  id: string;
  label: string;
  /** Shell template. `{prompt}` and `{cwd}` are substituted. */
  command: string;
};

export type AgentsConfig = {
  agents: AgentDef[];
};

const DEFAULT_AGENTS: AgentsConfig = {
  agents: [
    {
      id: "cursor",
      label: "Cursor Agent",
      command: 'echo "[stub] cursor agent cwd={cwd} :: {prompt}"',
    },
    {
      id: "claude",
      label: "Claude Code",
      command: 'echo "[stub] claude cwd={cwd} :: {prompt}"',
    },
    {
      id: "codex",
      label: "Codex",
      command: 'echo "[stub] codex cwd={cwd} :: {prompt}"',
    },
    {
      id: "grok",
      label: "Grok",
      command: 'echo "[stub] grok cwd={cwd} :: {prompt}"',
    },
    {
      id: "custom",
      label: "Custom",
      command: 'echo "[stub] custom agent cwd={cwd} :: {prompt}"',
    },
  ],
};

export async function loadAgents(configPath: string): Promise<AgentsConfig> {
  try {
    const raw = await fs.readFile(configPath, "utf8");
    return JSON.parse(raw) as AgentsConfig;
  } catch {
    return DEFAULT_AGENTS;
  }
}

export function launchAgent(
  agentId: string,
  prompt: string,
  cwd: string | undefined,
  agents: AgentsConfig,
  acl: FolderAcl,
  handlers: ShellHandlers,
): void {
  const def = agents.agents.find((a) => a.id === agentId);
  if (!def) {
    throw new Error(`unknown agent: ${agentId}`);
  }
  const safePrompt = prompt.replace(/"/g, "'").slice(0, 4000);
  const work = cwd ? path.resolve(cwd) : process.cwd();
  const cmd = def.command.replaceAll("{prompt}", safePrompt).replaceAll("{cwd}", work);
  runCommand(cmd, work, acl, handlers);
}
