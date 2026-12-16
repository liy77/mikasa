import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import {
  cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync,
  realpathSync, rmSync, statSync, symlinkSync, utimesSync, writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';

const installer = fileURLToPath(new URL('./install-skills.mjs', import.meta.url));
const source = fileURLToPath(new URL('../skills', import.meta.url));
const skills = ['astra-native', 'mikasa-programming', 'mikasa-toolchain', 'mocidaui-programming'];

function sandbox(t) {
  // Some systems expose tmpdir() through a symlink. Test the real location.
  const root = mkdtempSync(join(realpathSync(tmpdir()), 'mikasa-skills-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const home = join(root, 'fake-home');
  const project = join(root, 'project');
  mkdirSync(home);
  mkdirSync(project);
  return { root, home, project };
}

function run(box, args, script = installer) {
  const output = spawnSync(process.execPath, [script, ...args], {
    cwd: box.project,
    env: {
      ...process.env,
      HOME: box.home,
      USERPROFILE: box.home,
      CODEX_HOME: join(box.home, '.codex'),
      XDG_CONFIG_HOME: join(box.home, '.config'),
    },
    encoding: 'utf8',
  });
  assert.ifError(output.error);
  return output;
}

function assertSuccess(result) {
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stderr, '');
}

function compareTree(actual, expected) {
  const entries = readdirSync(expected).sort();
  assert.deepEqual(readdirSync(actual).sort(), entries);
  for (const entry of entries) {
    const copied = join(actual, entry);
    const original = join(expected, entry);
    const stat = lstatSync(copied);
    assert.equal(stat.isSymbolicLink(), false);
    if (lstatSync(original).isDirectory()) {
      assert.ok(stat.isDirectory());
      compareTree(copied, original);
    } else {
      assert.ok(stat.isFile());
      assert.deepEqual(readFileSync(copied), readFileSync(original), entry);
    }
  }
}

function listSkillFolders(dest) {
  return readdirSync(dest).filter((name) => existsSync(join(dest, name, 'SKILL.md'))).sort();
}

test('--help and --list are read-only, and malformed options fail', (t) => {
  const box = sandbox(t);
  const list = run(box, ['--list']);
  assertSuccess(list);
  assert.deepEqual(list.stdout.trim().split('\n'), skills);
  const help = run(box, ['--help']);
  assertSuccess(help);
  assert.match(help.stdout, /--global/);
  for (const args of [
    [], ['--global'], ['--agent', 'not-an-agent'], ['--agent', 'toString'],
    ['--dest', ''], ['--dest', 'elsewhere', '--agent', 'codex'],
    ['--dest', 'elsewhere', '--global'], ['--list', '--global'],
    ['--agent', 'codex', '--agent', 'claude'], ['--anything'],
  ]) assert.equal(run(box, args).status, 2, JSON.stringify(args));
  assert.deepEqual(readdirSync(box.project), []);
  assert.deepEqual(readdirSync(box.home), []);
});

test('project install discovers every SKILL.md and copies portable support files', (t) => {
  const box = sandbox(t);
  const dest = join(box.project, '.agents', 'skills');
  mkdirSync(join(dest, 'personal'), { recursive: true });
  writeFileSync(join(dest, 'personal', 'SKILL.md'), 'keep my skill intact');
  const result = run(box, ['--agent', 'codex']);
  assertSuccess(result);
  assert.deepEqual(listSkillFolders(dest), [...skills, 'personal'].sort());
  assert.equal(readFileSync(join(dest, 'personal', 'SKILL.md'), 'utf8'), 'keep my skill intact');
  for (const name of skills) {
    const dir = join(dest, name);
    compareTree(dir, join(source, name));
    const text = readFileSync(join(dir, 'SKILL.md'), 'utf8').replaceAll('\r\n', '\n');
    const header = /^---\nname: ([a-z0-9]+(?:-[a-z0-9]+)*)\ndescription: ([^\n]+)\n---\n/.exec(text);
    assert.ok(header, `Invalid Agent Skills metadata in ${name}`);
    assert.equal(header[1], name);
    assert.ok(header[1].length <= 64 && header[2].length <= 1024);
    for (const [, link] of text.matchAll(/\]\(([^)]+)\)/g)) {
      const path = resolve(dir, link);
      assert.ok(path.startsWith(dir + sep), `Escaping or nonlocal link ${link}`);
      assert.ok(statSync(path).isFile(), `Missing installed reference ${link}`);
    }
  }
  assert.deepEqual(readdirSync(box.home), []);
});

test('all documented project and global profiles select their intended locations', (t) => {
  const box = sandbox(t);
  const profiles = [
    ['codex', '.agents', '.agents'],
    ['claude', '.claude', '.claude'],
    ['cursor', '.cursor', '.cursor'],
    ['grok', '.grok', '.grok'],
    ['opencode', '.opencode', join('.config', 'opencode')],
  ];
  for (const [agent, project, global] of profiles) {
    assertSuccess(run(box, ['--agent', agent]));
    assertSuccess(run(box, ['--agent', agent, '--global']));
    assert.deepEqual(listSkillFolders(join(box.project, project, 'skills')), skills);
    assert.deepEqual(listSkillFolders(join(box.home, global, 'skills')), skills);
  }
});

test('custom destinations support spaces, home paths, and idempotent copies', (t) => {
  const box = sandbox(t);
  const path = 'custom skills/skills';
  const dest = join(box.project, path);
  assertSuccess(run(box, ['--dest', path]));
  assert.deepEqual(listSkillFolders(dest), skills);
  const skill = join(dest, 'astra-native', 'SKILL.md');
  const date = new Date('2020-01-02T03:04:05Z');
  utimesSync(skill, date, date);
  const original = statSync(skill).mtimeMs;
  const result = run(box, ['--dest', dest]);
  assertSuccess(result);
  assert.equal(result.stdout.match(/^Unchanged:/gm).length, skills.length);
  assert.equal(statSync(skill).mtimeMs, original);
  assertSuccess(run(box, ['--dest', '~/portable skills']));
  assert.deepEqual(listSkillFolders(join(box.home, 'portable skills')), skills);
});

test('preflight rejects a modified last skill without installing earlier ones', (t) => {
  const box = sandbox(t);
  const dest = join(box.project, 'skills');
  const custom = join(dest, skills.at(-1), 'SKILL.md');
  mkdirSync(dirname(custom), { recursive: true });
  writeFileSync(custom, 'locally edited');
  const result = run(box, ['--dest', dest]);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Conflicting skill contents/);
  assert.deepEqual(readdirSync(dest), [skills.at(-1)]);
  assert.equal(readFileSync(custom, 'utf8'), 'locally edited');
});

test('a non-directory, flat Markdown name, or case alias cannot claim a skill name', (t) => {
  const box = sandbox(t);
  for (const collision of ['astra-native', 'astra-native.md', 'ASTRA-NATIVE']) {
    const dest = join(box.project, `case-${Math.random().toString(36).slice(2)}`);
    mkdirSync(dest);
    writeFileSync(join(dest, collision), 'owned by the user');
    const result = run(box, ['--dest', dest]);
    assert.equal(result.status, 1);
    assert.deepEqual(readdirSync(dest), [collision]);
    assert.equal(readFileSync(join(dest, collision), 'utf8'), 'owned by the user');
  }
});

function directoryLink(t, target, link) {
  try {
    symlinkSync(target, link, 'junction');
    return true;
  } catch (error) {
    if (process.platform !== 'win32' || !['EACCES', 'EPERM', 'ENOSYS'].includes(error.code)) {
      throw error;
    }
    t.skip(`This Windows runner cannot create a test junction: ${error.code}`);
    return false;
  }
}

test('rejects symlinked destination ancestors and skill directories', (t) => {
  const box = sandbox(t);
  const outside = join(box.root, 'untouched');
  const hidden = join(box.project, '.agents');
  mkdirSync(outside);
  if (!directoryLink(t, outside, hidden)) return;
  const link = run(box, ['--agent', 'codex']);
  assert.equal(link.status, 1);
  assert.match(link.stderr, /Symbolic link/);
  assert.deepEqual(readdirSync(outside), []);

  const dest = join(box.project, 'other');
  mkdirSync(dest);
  if (!directoryLink(t, outside, join(dest, 'mocidaui-programming'))) return;
  const skill = run(box, ['--dest', dest]);
  assert.equal(skill.status, 1);
  assert.match(skill.stderr, /Symbolic link/);
  assert.deepEqual(readdirSync(dest), ['mocidaui-programming']);
  assert.deepEqual(readdirSync(outside), []);
});

test('rejects a symlinked resource in the bundle before destination creation', (t) => {
  const box = sandbox(t);
  const local = join(box.root, 'checkout');
  const script = join(local, 'scripts', 'install-skills.mjs');
  mkdirSync(dirname(script), { recursive: true });
  cpSync(installer, script);
  cpSync(source, join(local, 'skills'), { recursive: true });
  const extra = join(local, 'skills', 'mocidaui-programming', 'private');
  if (!directoryLink(t, box.home, extra)) return;
  const result = run(box, ['--agent', 'codex'], script);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Symbolic link/);
  assert.deepEqual(readdirSync(box.project), []);
});

test('refuses to install into its own source bundle', (t) => {
  const box = sandbox(t);
  const result = run(box, ['--dest', join(source, 'nested')]);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /source skills directory/);
  assert.ok(!existsSync(join(source, 'nested')));
});
