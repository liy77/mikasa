#!/usr/bin/env node
import {
  constants, lstatSync, mkdirSync, readFileSync, readdirSync, writeFileSync,
} from 'node:fs';
import { homedir } from 'node:os';
import { join, parse, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const source = fileURLToPath(new URL('../skills', import.meta.url));
const names = ['astra-native', 'mikasa-programming', 'mikasa-toolchain', 'mocidaui-programming'];
const profiles = {
  codex: ['.agents/skills', '.agents/skills'],
  claude: ['.claude/skills', '.claude/skills'],
  cursor: ['.cursor/skills', '.cursor/skills'],
  grok: ['.grok/skills', '.grok/skills'],
  opencode: ['.opencode/skills', '.config/opencode/skills'],
};

const usage = `Install the Mikasa Agent Skills from this checkout (Node.js 20+).

  node scripts/install-skills.mjs --agent <codex|claude|cursor|grok|opencode> [--global]
  node scripts/install-skills.mjs --dest <skills-directory>
  node scripts/install-skills.mjs --list
  node scripts/install-skills.mjs --help

The project destination is relative to the directory you run the command in.
--global uses the selected agent's directory under your home instead.
Identical skills are skipped. Conflicting files, directories and symlinks are
never overwritten. --dest does not configure discovery in your agent.`;

function options() {
  const { values, tokens } = parseArgs({
    options: {
      agent: { type: 'string' },
      dest: { type: 'string' },
      global: { type: 'boolean' },
      list: { type: 'boolean' },
      help: { type: 'boolean', short: 'h' },
    },
    tokens: true,
  });
  const seen = new Set();
  for (const token of tokens) {
    if (token.kind !== 'option') continue;
    if (seen.has(token.name)) throw new Error(`Duplicate option --${token.name}`);
    seen.add(token.name);
  }
  if (values.help || values.list) {
    if (seen.size !== 1) throw new Error('Use --help or --list by itself');
    return values;
  }
  if (values.dest !== undefined) {
    if (!values.dest.trim()) throw new Error('--dest needs a nonempty directory');
    if (values.agent !== undefined || values.global) {
      throw new Error('--dest cannot be combined with --agent or --global');
    }
    return values;
  }
  if (!Object.hasOwn(profiles, values.agent)) {
    throw new Error(`Select --agent ${Object.keys(profiles).join('|')} or specify --dest`);
  }
  return values;
}

function destination({ agent, dest, global }) {
  if (dest !== undefined) {
    if (dest === '~') return resolve(homedir());
    if (dest.startsWith('~/') || (sep === '\\' && dest.startsWith('~\\'))) {
      return resolve(homedir(), dest.slice(2));
    }
    return resolve(dest);
  }
  return global ? resolve(homedir(), profiles[agent][1]) : resolve(profiles[agent][0]);
}

function lstat(path) {
  try {
    return lstatSync(path);
  } catch (error) {
    if (error.code === 'ENOENT') return undefined;
    throw error;
  }
}

function checkDirectory(path, info) {
  if (info.isSymbolicLink()) throw new Error(`Symbolic link is not allowed: ${path}`);
  if (!info.isDirectory()) throw new Error(`Expected a directory: ${path}`);
}

// Do not use mkdir({recursive:true}): it follows directory symlinks. Validate
// each component before creating any child. Windows junctions also fail lstat.
function directoryChain(path, create = false) {
  const root = parse(path).root;
  let component = root;
  checkDirectory(root, lstatSync(root));
  for (const part of path.slice(root.length).split(sep).filter(Boolean)) {
    component = join(component, part);
    let info = lstat(component);
    if (!info && create) {
      try {
        mkdirSync(component);
      } catch (error) {
        if (error.code !== 'EEXIST') throw error;
      }
      info = lstatSync(component);
    }
    if (!info) return false;
    checkDirectory(component, info);
  }
  return true;
}

function readRegular(path) {
  return readFileSync(path, { flag: constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) });
}

function readTree(dir) {
  const info = lstatSync(dir);
  checkDirectory(dir, info);
  return readdirSync(dir).sort().map((name) => {
    const path = join(dir, name);
    const stat = lstatSync(path);
    if (stat.isSymbolicLink()) throw new Error(`Symbolic link is not allowed: ${path}`);
    if (stat.isDirectory()) return { name, children: readTree(path) };
    if (stat.isFile()) return { name, data: readRegular(path) };
    throw new Error(`Only regular files are allowed: ${path}`);
  });
}

function isIdentical(dir, tree) {
  checkDirectory(dir, lstatSync(dir));
  const actual = readdirSync(dir).sort();
  if (actual.length !== tree.length || actual.some((name, i) => name !== tree[i].name)) {
    return false;
  }
  return tree.every(({ name, children, data }) => {
    const path = join(dir, name);
    const info = lstatSync(path);
    if (info.isSymbolicLink()) throw new Error(`Symbolic link is not allowed: ${path}`);
    if (children) return info.isDirectory() && isIdentical(path, children);
    return info.isFile() && info.size === data.length && readRegular(path).equals(data);
  });
}

function writeTree(dir, tree) {
  // Exclusive creation: never replace an existing directory, even if something
  // created it after preflight. Files likewise use exclusive creation.
  mkdirSync(dir);
  for (const { name, children, data } of tree) {
    const path = join(dir, name);
    if (children) writeTree(path, children);
    else writeFileSync(path, data, { flag: 'wx' });
  }
}

function isWithin(root, path) {
  const diff = relative(root, path);
  return diff === '' || (diff !== '..' && !diff.startsWith(`..${sep}`) && !parse(diff).root);
}

function install(dest) {
  if (isWithin(source, dest)) throw new Error('Cannot install into the source skills directory');
  if (!directoryChain(source)) throw new Error('Missing skills directory beside this installer');
  const installedEntries = directoryChain(dest) ? readdirSync(dest) : [];
  // Read and validate all source trees and existing targets before any writes.
  // A conflict in one skill does not leave a batch half installed.
  const plan = names.map((name) => {
    const tree = readTree(join(source, name));
    if (!tree.some((entry) => entry.name === 'SKILL.md' && entry.data?.length)) {
      throw new Error(`Missing or empty source definition: ${name}/SKILL.md`);
    }
    const target = join(dest, name);
    const alias = installedEntries.find((entry) => {
      const folded = entry.toLowerCase();
      return (folded === name && entry !== name) || folded === `${name}.md`;
    });
    if (alias) throw new Error(`Conflicting skill path: ${join(dest, alias)} (nothing changed)`);
    const unchanged = Boolean(lstat(target));
    if (unchanged && !isIdentical(target, tree)) {
      throw new Error(`Conflicting skill contents: ${target} (nothing changed)`);
    }
    return { name, tree, target, unchanged };
  });

  for (const { name, tree, target, unchanged } of plan) {
    if (!unchanged) {
      try {
        directoryChain(dest, true);
        writeTree(target, tree);
      } catch (error) {
        throw new Error(`Install interrupted at ${target}; inspect the destination before retrying: ${error.message}`);
      }
    }
    console.log(`${unchanged ? 'Unchanged' : 'Installed'}: ${name}`);
  }
  console.log(`Skills directory: ${dest}`);
}

let args;
try {
  args = options();
} catch (error) {
  console.error(`install-skills: ${error.message}\nRun with --help for usage.`);
  process.exitCode = 2;
}

if (args) {
  try {
    if (args.help) console.log(usage);
    else if (args.list) console.log(names.join('\n'));
    else install(destination(args));
  } catch (error) {
    console.error(`install-skills: ${error.message}`);
    process.exitCode = 1;
  }
}
