---
name: gemini-task
description: "Hand one whole job to Gemini through the Antigravity CLI (`agy -p`): web research, reading and summarising long PDFs or documents, reviewing screenshots and images, comparing design drafts, a second model's opinion. agy finishes it with its own tools; you get back only the result (`agy-run task`)."
---

# gemini-task: hand one whole job to Gemini (agy)

`agy-run task` starts the Antigravity CLI in headless mode (`agy -p`) **once**. agy finishes the
job with its own tools (reading files, running commands, reading the web, writing files) and you
receive **only the final answer and the files it wrote**. For code review use the
`reviewer-gemini` agent (`agy-run review`) instead.

## Where the line is (Antigravity FAQ, https://antigravity.google/docs/faq)

- Allowed: running the unmodified Antigravity CLI through its supported interfaces, including
  headless mode (`agy -p`) called as a tool or subagent from another harness.
- Not allowed:
  - Using agy as a **raw model proxy**: your loop takes agy's answer, runs tools on its behalf and
    feeds the results back turn by turn; or registering agy as an OMP model, role or fallback.
  - Using Antigravity credentials (OAuth tokens and the like) anywhere outside agy itself,
    including signing an OMP provider in with them.
  - Modifying or bypassing the Antigravity runtime; sharing, pooling or reselling an account.
- When one job's result falls short, fix the brief and hand it over again as a **new job**; do not
  split the same job into steps you feed agy one turn at a time.

## When to use it

- Web research: find official docs, release notes or prices and summarise them with source links.
- Long PDFs and documents: read tens to hundreds of pages and extract a summary, a table or quotes.
- Screens and images: look at screenshots or design PNGs and describe problems or differences.
- Comparing drafts: compare two HTML or image drafts against a checklist.
- A second opinion from a different model family.
- Not for: work you can finish yourself in a few minutes, changing a repository (the lane does
  that), or anything that needs to read files holding secrets.

## How to call it

```bash
# Put the brief in a file (safe for long instructions). Give the bash tool a longer timeout than
# agy's own limit (for example 3000 seconds).
agy-run task --add-dir <input folder> [--add-dir ...] [--dir <output folder>] \
  [--model gemini-4-neon-high] [--timeout 30m] --prompt-file brief.md
```

- `--add-dir`: folders agy may read (never write). Pass the folders that hold the inputs; agy may
  be refused reads elsewhere.
- `--dir`: where agy writes files. Without it, `work/` inside the run folder.
- The default model is `gemini-4-neon-high`: Gemini 4 Neon, the top model on Google AI Pro and
  Ultra, at high effort, a balance of time and quota. Use `--model gemini-4-neon-xhigh` for hard
  research or long documents and `gemini-4-neon-medium` for light jobs. `agy models` lists them.
- Put in the brief: the goal, input paths, the output format (with file names), how to cite
  sources, the language, and "say so when you do not know".

Examples:

```bash
# Web research
cat > brief.md <<'EOF'
Find in the official Antigravity CLI docs the headless exit codes and how --print-timeout
behaves. Write a table with the source URL on each row and save it as answer.md.
EOF
agy-run task --dir ./gemini-out --prompt-file brief.md

# A long PDF
agy-run task --add-dir ./papers --dir ./gemini-out -- \
  "Read papers/guide.pdf and save a table of its procedure (step, condition, page) as steps.md."

# Comparing two drafts
agy-run task --add-dir ./drafts -- \
  "Compare drafts/a.png and drafts/b.png: list clipped text, contrast and alignment problems (file, place, problem, suggestion)."
```

## Reading the result

- stdout: agy's final answer, then one line
  `[agy-run] mode=… status=… model=… seconds=… tool_steps=… tokens=… quota_left=…% isolate=… run=<folder>`.
- The run folder (`~/.local/state/agy-run/runs/<time>-task-<pid>/` by default) keeps
  `prompt.txt`, `settings.json`, `stream.ndjson` (every step and tool call agy made),
  `stderr.log`, `result.json`, `response.md` and, by default, `work/`.
- agy's answer is evidence to check, not fact. Before passing key claims on (numbers, quotes,
  file:line), check them once yourself and mark what you could not check.
- Do not act on agy's answer and hand the outcome back to agy in a loop (no proxying).

## What agy-run sets on every run

- Session-only settings: `toolPermission: "always-proceed"` (nobody can answer a permission prompt
  in headless mode), `useG1Credits: false` (never spend AI credits),
  `allowNonWorkspaceAccess: false`, deny rules for `git push`, `gh`, `glab`, `ssh`, `scp`, `sudo`,
  `npm publish`, `cargo publish` and `docker push`, and no writes to `--add-dir` folders.
- On Linux with a working `bwrap`, agy itself runs inside bubblewrap: the whole filesystem
  read-only except its workspace, the run folder, `~/.gemini` and a private `/tmp`, with common
  credential folders (`~/.ssh`, `~/.config/gh`, `~/.aws`, OMP's and other agents' folders, …)
  hidden. Other files stay readable, so do not pass folders holding secrets with `--add-dir`.
  This matters where agy's own terminal sandbox is off, for example on Ubuntu with
  `kernel.apparmor_restrict_unprivileged_userns = 1`; agy's log then says "Terminal sandbox
  unavailable". Without bwrap only agy's permission rules apply (`AGY_RUN_ISOLATE=none`).

## Failures and quota

- Exit codes: 0 answer received; 2 usage error; 3 quota too low or exhausted (it does not start
  below `--min-quota`, 5% by default); 4 agy failed or gave no answer (`stderr.log` names a refused
  permission and the like); 124 time limit (a partial answer is still printed).
- Quota: `agy-run usage` shows the 5-hour and weekly quota left for each model group and when
  they reset.
- On 3: report the reset time and stop. Do not buy credits, turn on overage, or switch to another
  account or provider.
- On 4: read `stderr.log` and the `error` in `result.json`, fix the brief or `--add-dir`, and try
  once more. Report it if the same failure repeats.
- On 124: split the job or raise `--timeout`, and hand it over as a new job.
