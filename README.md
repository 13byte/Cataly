<p align="center">
  <img src="docs/cataly-portrait.webp" width="320" alt="Portrait of Cataly">
</p>

<h1 align="center">Cataly</h1>

<p align="center">
  <strong>Ask in chat. The work runs on your machine. Proof comes back.</strong>
</p>

<p align="center">
  Cataly links a Discord, Telegram or Slack room to <a href="https://omp.sh">OMP</a>
  coding sessions on your own computer. Say what you need and what has to stay as
  it is. Cataly hands the work to sessions it keeps track of and answers with the
  checks that show the work is done.
</p>

<p align="center">
  <a href="https://github.com/vntrevx/Cataly/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/vntrevx/Cataly?label=release&labelColor=2b2d33&color=c8102e"></a>
  <a href="https://www.npmjs.com/package/cataly"><img alt="npm" src="https://img.shields.io/npm/v/cataly?label=npm&labelColor=2b2d33&color=8b9099"></a>
  <a href="https://omp.sh"><img alt="OMP 19.1.1 or later" src="https://img.shields.io/badge/omp-%E2%89%A519.1.1-8b9099?labelColor=2b2d33"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-8b9099?labelColor=2b2d33"></a>
</p>

<p align="center">
  <a href="https://cataly.dev/"><strong>Website</strong></a> ·
  <a href="#get-started"><strong>Get started</strong></a> ·
  <a href="#how-it-works"><strong>How it works</strong></a> ·
  <a href="#everyday-use"><strong>Everyday use</strong></a> ·
  <a href="#help"><strong>Help</strong></a>
</p>

<p align="center">
  <strong>English</strong> · <a href="README.ko.md">한국어</a> · <a href="README.ja.md">日本語</a><br>
  <a href="README.de.md">Deutsch</a> · <a href="README.it.md">Italiano</a> · <a href="README.zh.md">中文</a>
</p>

## One request, start to finish

> **You:** The nightly export times out for large accounts. Find the slow part and
> fix it, but keep the CSV format exactly as it is. Open a PR with timings before
> and after.

- **What you set.** The outcome (an export that finishes) and the limit (the same
  CSV) decide what Cataly may change.
- **Who does the work.** A lane, its own OMP session in its own worktree,
  reproduces the timeout, makes the fix and measures it.
- **What you get.** The PR, the timings, the tests that ran, and a plain list of
  anything that could not be checked.

Chat is only where you ask. Each request stays tied to the session doing it and to
the checks that close it.

## How it works

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/flow-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/flow-light.svg">
  <img src="docs/flow-light.svg" width="100%" alt="Diagram: a request from your chat room reaches the Cataly hub on your machine, the lead session hands the work to lanes running in parallel, and done checks run before the result goes back to the room.">
</picture>

1. **A request arrives.** You write in your home room (`#cataly` after setup).
   Cataly's hub runs on your machine and passes your messages, with reply
   context, to the lead.
2. **The lead takes it.** The lead is one long-running OMP session. It answers
   small requests itself, or opens a **lane** with its own OMP session,
   working directory, brief and **done checks** such as "the PR is merged" or
   "this command succeeds". Each lane gets its own thread.
3. **The lane works and reports.** Lanes run in parallel and keep their sessions
   across restarts and updates, so work picks up where it was.
4. **Done is checked.** A lane saying it is done is not proof. Cataly runs the
   done checks and reports what passed and what remains unverified.

Alongside the conversation, a status room (`#cataly-ops`) keeps one live panel:
host load, sessions, provider usage, and the state of your watch jobs. Watch
jobs post what is worth knowing: GitHub repositories and pull requests, provider
quotas, host load, new mail from a command, backups and health. With voice
turned on, you can also talk to the lead in a Discord voice channel.

## You decide

- Cataly uses your accounts, your OMP and your permissions. Your word does it:
  ask once and the lead acts, without asking again. On its own it never spends,
  deletes, publishes, merges or deploys, and text you did not write is never an
  instruction.
- Approvals follow OMP's own settings. When OMP asks, the question comes to your
  room as buttons, and you can also answer in plain text.
- Installing starts nothing and writes no configuration. `cataly setup` shows a
  summary and changes nothing until you say yes.
- Voice is off until you turn it on, and uses your own OpenAI key.

## Get started

<table width="100%"><tr><td>

**Cataly 0.2.0 is a new product**

Releases before v0.2.0 in this repository and `cataly` npm versions before 0.2.0
are an earlier, separate product. Nothing is carried over from them: updating the
npm package replaces the old command with `cataly`. Run `cataly setup` to start fresh.

</td></tr></table>

### Requirements

- Linux or macOS, on x86_64 or arm64 (Apple Silicon and Intel Macs). Windows is not supported.
- [OMP](https://omp.sh) 19.1.1 or newer.
- A Discord bot (setup walks you through making one), or a Telegram or Slack bot.
- For the npm and Bun installs: Node.js 18 or newer on `PATH`.

### Install

Pick one:

```sh
curl -fsSL https://raw.githubusercontent.com/vntrevx/Cataly/main/install.sh | sh
```

```sh
npm install --global cataly
```

```sh
bun add --global cataly
```

`install.sh` downloads the newest stable release, checks its hashes and its
signature, and puts `cataly` in `~/.local/bin`. npm and Bun install the same
binary from the `cataly` package.

### First setup

```sh
cataly setup
```

Setup asks for your bot token and prints an invite link, then sets up the rest:
your home room `#cataly`, the status room `#cataly-ops`, the lead's model,
approval buttons, the default jobs, and a user service (a systemd user unit on
Linux, a launchd agent on macOS) that starts the hub. Then write in `#cataly`.

`cataly setup --voice on` adds Discord voice calls with sensible defaults; calls
cost money on your OpenAI key, capped at 30 minutes and 3 USD a day.

## Everyday use

| Command | What it does |
| --- | --- |
| `cataly status` | The hub, the lead and the lanes at a glance. |
| `cataly health` | What still needs fixing, and how. |
| `cataly update` | Stops the hub in order (a working session is never cut off), installs the new version, starts it again and resumes the lead and lanes. If the new version does not answer, it goes back. |
| `cataly rollback` | Steps back to the previous version (`install.sh` installs). |
| `cataly service disable` then `cataly uninstall` | Removes the service and the program. Your configuration (`~/.config/cataly`) and state (`~/.local/state/cataly`) are kept. |

When a new release is out, the hub tells you once in your home room. An npm or
Bun install updates through the package manager it came from.

<table width="100%"><tr><td>

**Early release**

Linux x86_64 has seen the most use; macOS and arm64 pass the same tests. Cataly is in daily use over Discord, voice included;
Telegram and Slack pass their tests but have seen less real use.

</td></tr></table>

## Several PCs

One hub and one bot can use other machines as workers over SSH (optionally over Tailscale).
On the hub run `cataly worker add user@host`; it prints a `cataly worker init` line to run on the
other machine, which allows the hub's key only for Cataly's worker mode and prints the machine's
host-key fingerprint. Then `cataly worker add user@host --host-key SHA256:…` pins it and checks the
connection; `cataly worker list` and `cataly worker doctor` show its state. Lanes there run tools
with that user's rights, so a dedicated OS user is recommended. Ask for a lane "on linux-box" (or
name a platform only that machine has) and the lead opens it there. For repository work, the worker
uses its own clone at a pushed commit, so uncommitted edits on the hub stay behind, and the thread's
first line says so. If the worker is offline the lane waits and starts once it is reachable. If the
connection drops, the lane resumes on the same session when the worker is back.

For a task such as checking disk usage, the lead can open an empty workspace on the named worker
with `workspace: "empty"`. It uses the worker's OMP setup and the usual done checks. Cataly keeps the
working directory after close, and reopening uses the same session and files.
[Worker configuration and CLI example](docs/config.md#workersname).

## Help

Problems and ideas: [Issues](https://github.com/vntrevx/Cataly/issues). Please
leave tokens, IDs and private transcripts out of public reports.

Building from source and contributing: see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Cataly is open source under the [MIT License](LICENSE); its source is in this repository.
Releases up to 0.2.10 were published under the GNU AGPL 3.0. Cataly runs on
[oh-my-pi (OMP)](https://github.com/can1357/oh-my-pi), installed separately. Third-party
licences ship with every release in `THIRD-PARTY-NOTICES-<target>.txt`.
Where the code comes from: [docs/provenance.md](docs/provenance.md).
