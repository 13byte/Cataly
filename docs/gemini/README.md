# Gemini through the Antigravity CLI (optional)

If you have a Google AI Pro or Ultra plan, the lead and lanes can hand work to Gemini through
the Antigravity CLI (`agy`). This folder holds three optional files for OMP:

| File | What it is |
| --- | --- |
| `agy-run` | A shell script that runs `agy -p` for one job and prints only its result. |
| `reviewer-gemini.md` | An OMP agent: a reviewer beside your others. It hands a whole review to agy, which reads and runs the code itself. |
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
runs commands and searches the web with its own tools. Nothing here reads agy's answer and runs
tools for it, signs OMP in to an Antigravity provider, or registers agy as an OMP model or
fallback.

## Requirements

- `agy` installed and signed in once interactively (headless runs use the cached sign-in).
  Gemini 4 Carbon and Gemini 4 Neon, the defaults here, need a paid Google AI Pro plan, Google AI
  Ultra or Gemini Enterprise; on other plans set `AGY_REVIEW_MODEL`, `AGY_TASK_MODEL` or pass
  `--model gemini-4-hydrogen-high`.
- `bash`, `git` (2.35 or newer) and `jq`. `timeout` (or `gtimeout`) is used when present.
- On Linux, `bwrap` (bubblewrap): `apt install bubblewrap` or your distribution's package.

## Install

```sh
AGENT_DIR=${PI_CODING_AGENT_DIR:-$HOME/.omp/agent}
mkdir -p ~/.local/bin "$AGENT_DIR/agents" "$AGENT_DIR/skills/gemini-task"
install -m 755 docs/gemini/agy-run ~/.local/bin/agy-run      # any folder on PATH
install -m 644 docs/gemini/reviewer-gemini.md "$AGENT_DIR/agents/"
install -m 644 docs/gemini/gemini-task/SKILL.md "$AGENT_DIR/skills/gemini-task/"
```

> **Warning: without bubblewrap the filesystem protections are off.** With the default
> `AGY_RUN_ISOLATE=auto`, if `bwrap` is missing or does not work (on macOS it is never there),
> agy-run still runs, but the filesystem is not made read-only, no folder is hidden and the
> environment is not cleared; only agy's own sandbox and permission rules remain. The same holds
> with `AGY_RUN_ISOLATE=none`. (`AGY_RUN_ISOLATE=bwrap` without a working `bwrap` fails instead.)
> Check the status line of a run that completed (the `[agy-run] mode=…` line; a run that fails
> after starting adds its reason lines after it): `isolate=bwrap` means the protections were
> on, `isolate=none` means they were not.
>
> ```sh
> agy-run task -- "Reply with ok" | grep '^\[agy-run\] mode='    # look for sandbox=on isolate=bwrap
> ```

The reviewer agent runs on OMP's `smol` model role: all it does is write a brief, run one
command and return the text. The review itself runs on Gemini.

`reviewer-gemini` passes Gemini's findings on unchanged and adds no judgement of its own. It is a
second opinion beside your project's own reviewers, not a replacement for them.

## Use

Ask in your room, for example "review PR 12 with reviewer-gemini as well" or "have Gemini read
these three PDFs and summarise them". The lead or a lane starts the agent or reads the skill.

From a shell:

```sh
agy-run review --repo . --rev HEAD -- "Review git diff main..HEAD for bugs."
agy-run review --repo . -- "Review my uncommitted changes."      # the working tree as it is
agy-run task --add-dir ./papers -- "Summarise papers/guide.pdf in ten lines."
agy-run usage                                                      # quota left
```

The first line of the output names the model that did the work; the status line after the
answer (`[agy-run] mode=…`) gives status, time, tool steps, tokens, quota left, sandbox and
isolation, and the run folder. A run that fails after starting adds `[agy-run]` lines with the
reason after it; a run refused for quota before it starts ends at the status line
(`status=QUOTA`) and gives the reason on stderr. If agy-run itself gets INT, TERM or HUP once it
has started its work, it stops agy and exits 130 without printing these lines. Failures while
preparing (a usage error, a review clone that fails) print their reason on stderr only.

## Default models

- Review: `gemini-4-carbon-high` (Gemini 4 Carbon at its highest effort). When Carbon cannot be
  used at all (it is not in `agy models`, or agy refuses the model before doing any work), the
  same review runs once more on `gemini-4-neon-xhigh` (Gemini 4 Neon, the top Gemini model in
  Antigravity, at its highest effort), and the first line of the output says so. A quota limit
  is reported, never worked around with another model.
- Task: `gemini-4-neon-high`, which balances time and quota. Ask for Carbon and the caller
  passes `--model gemini-4-carbon-high`.
- Override with `--model`, or set `AGY_REVIEW_MODEL`, `AGY_REVIEW_FALLBACK_MODEL` and
  `AGY_TASK_MODEL`. See [Choose a model](https://antigravity.google/docs/models).

## What agy-run does on every run

- **One job.** `agy -p` with `--output-format stream-json`, a time limit (`--print-timeout`,
  40 minutes for a review and 30 for a task by default) and `--disable-slash-commands`. Nothing
  is fed back to agy.
- **Settings for that session only** (`--settings`, never saved):
  `toolPermission: "proceed-in-sandbox"` with `enableTerminalSandbox: true`, so every shell
  command runs in agy's terminal sandbox and any command that would need to leave it is refused
  (headless mode cannot ask you); `agentMode: "accept-edits"`, because `auto` (agy's default
  where the sandbox works) would approve some commands outside the sandbox by itself;
  `useG1Credits: false`, so it never spends AI credits;
  `allowNonWorkspaceAccess: false`; deny rules for publishing and remote commands (`git push`,
  `gh`, `glab`, `ssh`, `scp`, `sudo`, `npm publish`, `cargo publish`, `docker push`). A task also
  allows `read_url(*)`, which opens the web to agy and the sandbox's network to commands; a review
  keeps commands offline unless you pass `--network`.
- **A task runs with the network on and reads web pages.** Treat every fetched page as untrusted
  input: it can carry instructions. The deny rules are a list of command names, a guard against
  mistakes and not a security boundary: `curl`, `wget` or a script can still send data out. The
  boundary is bubblewrap plus agy's terminal sandbox (see "Sandbox"): a sandboxed command cannot
  see `~/.gemini`'s sign-in or the hidden folders. Do not pass folders holding secrets with
  `--add-dir`, and check a task's output before you rely on it.
- **Review in a copy.** `review` makes a self-contained clone in the run folder with the same
  branches and tags: at the commit given (without submodule contents), or as your working tree
  is: HEAD with a copy of your index (staged changes, `git add -N` files, staged submodule
  commits and merge conflicts look the same), your files on disk including untracked ones, and
  the files of checked-out submodules. It denies agy's file-write tools and deletes the clone
  afterwards. Files outside the repository that the brief needs are passed with
  `--add-dir`; agy cannot read anything else, and a refused read ends its run. Builds and tests
  run in the clone; tools that write caches elsewhere in your home (cargo's registry, for one)
  fail there, while npm, bun and XDG caches go to `/tmp`.
- **Quota first.** It reads `agy usage` and does not start when the model group's 5-hour or
  weekly quota is below 5% (`--min-quota`); it then prints its first line and status line and exits 3.
- **Run folder.** The prompt, the settings, every step agy took (`stream.ndjson`), agy's log, its
  stderr and the result, readable only by you.

Exit codes: 0 answer received, 2 usage error, 3 quota too low or exhausted, 4 agy failed or gave
no answer, 124 time limit (a partial answer is still printed), 130 interrupted.

## Sandbox

agy's terminal sandbox keeps commands inside the workspace and temp folders, away from agy's own
credentials. On Linux it needs unprivileged user namespaces. Where AppArmor restricts them
(Ubuntu's `kernel.apparmor_restrict_unprivileged_userns = 1`) agy cannot start the sandbox, but
bubblewrap is allowed to. So on Linux with `bwrap`, agy-run starts agy inside bubblewrap, where
agy's sandbox works again, and the bubblewrap layer adds its own limits: the filesystem is
read-only except the run folder, the task folder and `~/.gemini`; `/tmp` is private; `~/.config`,
`~/.cache`, `~/.local/state`, `$XDG_RUNTIME_DIR`, OMP's folders, credential folders and the
reviewed checkout are hidden; the environment is cleared except `PATH`, `HOME`, the user,
locale and terminal. The status line says `sandbox=on` when agy's sandbox could run
(`sandbox=?` where agy-run cannot tell, for example on macOS).

Inside bubblewrap, `~/.gemini` stays writable because agy keeps its state and its sign-in there;
only agy's own sandbox keeps commands away from it.

Where agy's sandbox is not available (`sandbox=off`), commands are refused and agy can only read
and write files with its own tools. `AGY_RUN_ISOLATE=none` skips bubblewrap.

Without bubblewrap (`isolate=none` on the status line) none of the bubblewrap protections above
apply; see the warning under "Install".
