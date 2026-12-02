import fs from "node:fs/promises";
import path from "node:path";
import type { FsEntry } from "./protocol.js";

/** Roots the host is allowed to expose. Empty = deny all until configured. */
export type FolderAcl = {
  shares: string[];
};

export function loadAcl(configPath: string): Promise<FolderAcl> {
  return fs
    .readFile(configPath, "utf8")
    .then((raw) => JSON.parse(raw) as FolderAcl)
    .catch(() => ({ shares: [] }));
}

export function isPathAllowed(target: string, acl: FolderAcl): boolean {
  const resolved = path.resolve(target);
  return acl.shares.some((share) => {
    const root = path.resolve(share);
    return resolved === root || resolved.startsWith(root + path.sep);
  });
}

export async function listDir(target: string, acl: FolderAcl): Promise<FsEntry[]> {
  if (!isPathAllowed(target, acl)) {
    throw new Error("path outside shared ACL");
  }
  const entries = await fs.readdir(target, { withFileTypes: true });
  return entries.map((ent) => {
    const full = path.join(target, ent.name);
    let kind: FsEntry["kind"] = "other";
    if (ent.isDirectory()) kind = "dir";
    else if (ent.isFile()) kind = "file";
    return { name: ent.name, path: full, kind };
  });
}

export async function readFileLimited(
  target: string,
  acl: FolderAcl,
  maxBytes = 256_000,
): Promise<string> {
  if (!isPathAllowed(target, acl)) {
    throw new Error("path outside shared ACL");
  }
  const buf = await fs.readFile(target);
  if (buf.byteLength > maxBytes) {
    throw new Error(`file too large (>${maxBytes} bytes)`);
  }
  return buf.toString("utf8");
}
