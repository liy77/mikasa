# Mikasa Agent Skills

Four small [Agent Skills](https://agentskills.io/) give compatible coding agents
Mikasa-specific guidance. The installer copies plain files and bundled examples.
It does not install the compilers, contact a service, or change agent settings.

From a cloned Mikasa repository, with Node.js 20 or newer:

```sh
node scripts/install-skills.mjs --agent codex
```

This example installs into the Mikasa checkout itself. For another project,
change into that project's root and run the installer by its path in the Mikasa
checkout. Use `--dest` only to choose an explicit skill directory. No npm
install is needed.

| Agent profile | Project | With `--global` |
| --- | --- | --- |
| [Codex](https://learn.chatgpt.com/docs/build-skills) (`codex`) | `.agents/skills` | `~/.agents/skills` |
| [Claude Code](https://code.claude.com/docs/en/skills) (`claude`) | `.claude/skills` | `~/.claude/skills` |
| [Cursor](https://cursor.com/changelog/2-4) or [Grok Build Agents Window](https://docs.grok.com/build/agents-window/skills) (`cursor`) | `.cursor/skills` | `~/.cursor/skills` |
| [Grok Build Terminal UI](https://docs.grok.com/build/agents-window/skills#where-each-surface-looks-for-skills) (`grok`) | `.grok/skills` | `~/.grok/skills` |
| [OpenCode](https://opencode.ai/docs/skills) (`opencode`) | `.opencode/skills` | `~/.config/opencode/skills` |

```sh
node scripts/install-skills.mjs --list
node scripts/install-skills.mjs --agent codex --global
node scripts/install-skills.mjs --dest "path/to/skills"
```

`--dest` is an alternative to `--agent`, not a discovery setting. For a
custom configuration directory, choose a path your own client scans.
The installer does not alter that configuration. These are local filesystem
installs, not cloud sync or plugin publication.

Re-running skips byte-identical skills. A differing copy, file, or symlink with
a matching name aborts before copying any skills. Other existing skills are
left untouched. The installer refuses symlinked destination components rather
than following them: pass a real directory with `--dest` if your normal path is
an alias. To upgrade a changed skill, review and move the old copy aside before
re-running; there is no force-overwrite option.

Open the project in a local agent client configured to scan that directory; a
new session may be needed to discover the files. In Codex, ask for a skill by
name (for example, `$astra-native`). Other clients use their own mechanism.
Copying local files does not enable a skill on a cloud account or another
computer.

| Skill | Use it for |
| --- | --- |
| [`mikasa-programming`](mikasa-programming/SKILL.md) | Application syntax, VM utilities, deterministic tests and Rust interop |
| [`astra-native`](astra-native/SKILL.md) | Direct ELF/PE builds, native checking, ownership and refinements |
| [`mikasa-toolchain`](mikasa-toolchain/SKILL.md) | Changes to the compiler, CLI, language tooling or backend |
| [`mocidaui-programming`](mocidaui-programming/SKILL.md) | Declarative views, host/runtime choices, and UI verification |

For a narrow, read-only repair loop, start with the [agent workflow](../docs/en/agent-workflow.md) / [fluxo para agentes](../docs/pt-br/agent-workflow.md).

For installer checks run `node --test scripts/test-install-skills.mjs`. The test
suite installs only into temporary directories.
