# Gemini through the Antigravity CLI (optional)

If you have a Google AI Pro or Ultra plan, the lead and lanes can hand work to Gemini through
the Antigravity CLI (`agy`). This folder holds three optional files for OMP:

| File | What it is |
| --- | --- |
| `agy-run` | A small shell script that runs `agy -p` once for one job and prints only its result. |
| `reviewer-gemini.md` | An OMP agent: a third reviewer beside your others. It hands a whole review to agy, which reads and runs the code itself. |
| `gemini-task/SKILL.md` | An OMP skill: hand one whole job to Gemini (web research, long PDFs, screenshots, comparing drafts). |

Cataly itself does not change. The hub runs stock OMP, and OMP finds agents and skills in its
agent folder, so sessions started after you install the files can use them.

## What the Antigravity terms allow

From the [Antigravity FAQ](https://antigravity.google/docs/faq) ("Can I use third-party
software…" and "Can I use Antigravity CLI headless mode from another harness…"):

- **Allowed:** running the unmodified Antigravity CLI through its supported interfaces, including
  headless mode (`agy -p`) called as a tool or subagent from another harness.
- **Not allowed:** using Antigravity entitlements or credentials (such as OAuth tokens) directly
  in third-party software; modifying or bypassing the Antigravity runtime; repurposing the harness
  as a raw model proxy for an external agent loop; sharing, pooling or reselling an account.

So these files give agy **one whole job** and take back **only its result**. agy reads files,
runs commands and reads the web with its own tools. Nothing here reads agy's answer and runs tools
for it, signs OMP in to an Antigravity provider, or registers agy as an OMP model or fallback.

## Requirements

- `agy` installed and signed in once interactively (headless runs use the cached sign-in).
  Gemini 4 Neon, the default model here, needs Google AI Pro or Ultra; on other plans pass
  `--model gemini-4-hydrogen-high` or set `AGY_REVIEW_MODEL` and `AGY_TASK_MODEL`.
- `git` and `jq`. On Linux, `bwrap` (bubblewrap) is strongly recommended (see below).

## Install

```sh
AGENT_DIR=${PI_CODING_AGENT_DIR:-$HOME/.omp/agent}
install -m 755 docs/gemini/agy-run ~/.local/bin/agy-run      # any folder on PATH
mkdir -p "$AGENT_DIR/agents" "$AGENT_DIR/skills/gemini-task"
install -m 644 docs/gemini/reviewer-gemini.md "$AGENT_DIR/agents/"
install -m 644 docs/gemini/gemini-task/SKILL.md "$AGENT_DIR/skills/gemini-task/"
```

The reviewer agent runs on OMP's `smol` model role: all it does is write a brief, run one
command and return the text. The review itself runs on Gemini.

## Use

Ask in your room, for example "review PR 12 with reviewer-gemini as well" or "have Gemini read
these three PDFs and summarise them". The lead or a lane starts the agent or reads the skill.

From a shell:

```sh
agy-run review --repo . --rev HEAD -- "Review git diff main..HEAD for bugs."
agy-run review --repo .  -- "Review my uncommitted changes."     # working tree as it is
agy-run task --add-dir ./papers -- "Summarise papers/guide.pdf in ten lines."
agy-run usage                                                     # quota left
```

## Default models

- Review: `gemini-4-neon-xhigh`. Gemini 4 Neon is the top Gemini model in Antigravity (the
  default model and the default Orchestrator planner on Pro and Ultra, 512K context), and `xhigh`
  is its highest reasoning effort. A review is worth the depth.
- Task: `gemini-4-neon-high`, which balances time and quota; pass `--model` per job.

See [Choose a model](https://antigravity.google/docs/models) for the current list.

## What agy-run does on every run

- **One run, one job.** `agy -p` with `--output-format stream-json`, a time limit
  (`--print-timeout`, 40 minutes for a review and 30 for a task by default) and
  `--disable-slash-commands`.
- **Settings for that session only** (`--settings`, never saved): `toolPermission:
  "always-proceed"`, because nobody can answer a permission prompt in headless mode (a prompt is
  refused and the run often ends with no answer); `useG1Credits: false`, so it never spends AI
  credits; `allowNonWorkspaceAccess: false`; deny rules for publishing and remote commands
  (`git push`, `gh`, `glab`, `ssh`, `scp`, `sudo`, `npm publish`, `cargo publish`,
  `docker push`). Deny rules hold in every mode.
- **Review in a copy.** `review` clones the repository (`git clone --shared`) into the run folder
  at the commit given, or at HEAD plus your uncommitted and untracked files, denies file edits, and
  deletes the copy afterwards. Builds and tests run in the copy; your checkout is never touched.
- **Isolation on Linux.** agy's own terminal sandbox needs unprivileged user namespaces. Where
  AppArmor restricts them (Ubuntu's `kernel.apparmor_restrict_unprivileged_userns = 1`), agy logs
  "Terminal sandbox unavailable" and runs commands unconfined. With `bwrap` available, agy-run then
  runs agy itself inside bubblewrap: the whole filesystem read-only except the workspace, the run
  folder, `~/.gemini` and a private `/tmp`, with common credential folders hidden. Other files stay
  readable, so keep secrets out of what you pass with `--add-dir`. `AGY_RUN_ISOLATE=none` turns
  this off (only agy's permission rules then apply).
- **Quota first.** It reads `agy usage` and does not start when the model group's 5-hour or
  weekly quota is below 5% (`--min-quota`).
- **Only the result back.** stdout is agy's final answer plus one `[agy-run]` line (status,
  model, seconds, tool steps, tokens, quota left, run folder). The run folder keeps the prompt, the
  settings, every step agy took (`stream.ndjson`), stderr and the result.

Exit codes: 0 answer received, 2 usage error, 3 quota too low or exhausted, 4 agy failed or gave
no answer, 124 time limit.
