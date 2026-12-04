//! The in-house argument parser (COORD-53): a verb path, then flags. A value flag always takes the next
//! word verbatim, even when it starts with dashes; a value flag at the end, an unknown flag, a missing
//! or extra argument and an empty argument are refused with one line. `--help` prints usage and runs
//! nothing.

use std::fmt::Write as _;

/// One command the CLI knows.
#[derive(Debug)]
pub(crate) struct Spec {
    pub(crate) path: &'static [&'static str],
    pub(crate) args: &'static [&'static str],
    pub(crate) flags: &'static [&'static str],
    pub(crate) values: &'static [&'static str],
    pub(crate) summary: &'static str,
}

pub(crate) const COMMANDS: [Spec; 48] = [
    Spec {
        path: &["work", "interrupt"],
        args: &["key"],
        flags: &["--json"],
        values: &["--revision"],
        summary: "interrupt a work session's turn when it cannot be reached from chat",
    },
    Spec {
        path: &["work", "answer"],
        args: &["key", "dialog", "answer"],
        flags: &["--json"],
        values: &[],
        summary: "answer a work session's dialog with JSON when its question card is unavailable",
    },
    Spec {
        path: &["hub"],
        args: &[],
        flags: &[],
        values: &[],
        summary: "run the hub in the foreground",
    },
    Spec {
        path: &["status"],
        args: &["area?", "key?"],
        flags: &["--json", "--install", "--all"],
        values: &["--prefix", "--dialog"],
        summary: "show the hub, chat, work [key] [--all], discord, telegram, slack, voice, \
                  workers, jobs or stats; work <key> --dialog <id> reads one full dialog as JSON; \
                  --install checks the installation instead",
    },
    Spec {
        path: &["events"],
        args: &[],
        flags: &["--json", "--follow"],
        values: &["--since", "--after", "--limit", "--body"],
        summary: "show events; --since 10m|<instant>, --after <id>, --follow to keep reading, \
                  or --body <id> to write one stored body",
    },
    Spec {
        path: &["job", "run"],
        args: &["name"],
        flags: &["--json"],
        values: &[],
        summary: "run one dry tick of a job now and show its events",
    },
    Spec {
        path: &["config", "check"],
        args: &[],
        flags: &["--json"],
        values: &["--file"],
        summary: "validate the config file (or --file <path>) without applying it",
    },
    Spec {
        path: &["config", "reload"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "apply the config file; an invalid file is refused and the running config kept",
    },
    Spec {
        path: &["version"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "version, commit, target, minimum OMP and bridge protocol; needs no config",
    },
    Spec {
        path: &["extension"],
        args: &[],
        flags: &[],
        values: &[],
        summary: "print the bridge file this binary installs (the release's extension asset)",
    },
    Spec {
        path: &["install"],
        args: &[],
        flags: &[],
        values: &["--from", "--prefix", "--preflight"],
        summary: "install from a folder of release assets (--from); install.sh runs this; --preflight <binary> only checks that binary can read the store (install.sh runs it through the installed version first)",
    },
    Spec {
        path: &["update"],
        args: &[],
        flags: &["--no-restart"],
        values: &["--from", "--tag", "--prefix"],
        summary: "install the latest stable release (or --tag, or --from <folder>) and restart a running hub on it; --no-restart leaves the hub on the old version until it restarts",
    },
    Spec {
        path: &["rollback"],
        args: &[],
        flags: &["--no-restart"],
        values: &["--expect", "--prefix"],
        summary: "switch back to the previous version (--expect <version> to assert which) and restart a running hub on it; --no-restart leaves the hub as it is",
    },
    Spec {
        path: &["check"],
        args: &[],
        flags: &["--json"],
        values: &["--tag"],
        summary: "compare the latest stable release (or --tag) with the installed version; changes nothing",
    },
    Spec {
        path: &["uninstall"],
        args: &[],
        flags: &[],
        values: &["--prefix"],
        summary: "remove the program folder and both links; config and state are kept",
    },
    Spec {
        path: &["service", "enable"],
        args: &[],
        flags: &[],
        values: &[],
        summary: "write and start a user service that runs the hub (systemd user unit or launchd agent)",
    },
    Spec {
        path: &["service", "disable"],
        args: &[],
        flags: &[],
        values: &[],
        summary: "stop and remove the user service Cataly created",
    },
    Spec {
        path: &["service", "refresh"],
        args: &[],
        flags: &[],
        values: &[],
        summary: "rewrite the user service Cataly created from this version (update and rollback run it)",
    },
    Spec {
        path: &["setup"],
        args: &[],
        flags: &["--json", "--yes", "--profile"],
        values: &[
            "--owner",
            "--guild",
            "--wait",
            "--model",
            "--cwd",
            "--approvals",
            "--backup",
            "--backup-repo",
            "--service",
            "--expect",
            "--omp",
            "--log-level",
            "--discord-token-file",
            "--telegram-token-file",
            "--telegram-owner",
            "--telegram-group",
            "--telegram-topic",
            "--slack-token-file",
            "--slack-owner",
            "--voice",
            "--voice-provider",
            "--voice-channel",
            "--voice-daily-minutes",
            "--voice-cap-usd",
            "--voice-key-file",
        ],
        summary: "the whole setup in one run: asks for the Discord bot token, then fills in defaults \
                  (owner, #cataly, #cataly-ops and the #cataly-work forum, Cataly's model, remote approvals, bot avatar and banner, \
                  home backup, health and pressure jobs, user service), shows a short summary and asks \
                  once; again later it changes only what a flag names. --yes answers in scripts; \
                  --owner <id|app>, --guild <id>, --model <provider/id>, --approvals/--backup/--service \
                  on|off, --backup-repo owner/name, --profile re-applies the bot's avatar and banner; \
                  --voice on|off turns Discord voice calls on (paid, on your OpenAI or Gemini key) or \
                  off, with --voice-provider openai|gemini, --voice-channel <id|name>, \
                  --voice-daily-minutes <n>, --voice-cap-usd <usd> and --voice-key-file <path>",
    },
    Spec {
        path: &["health"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "check the hub, OMP, jobs and files; exit 1 while a warning is not ignored",
    },
    Spec {
        path: &["pr", "list"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "list the pull requests followed",
    },
    Spec {
        path: &["pr", "follow"],
        args: &["pr"],
        flags: &["--json"],
        values: &["--job"],
        summary: "0.2.10 spelling, kept for this version: follow a pull request (ask Cataly instead)",
    },
    Spec {
        path: &["pr", "unfollow"],
        args: &["pr"],
        flags: &["--json"],
        values: &["--job"],
        summary: "0.2.10 spelling, kept for this version: stop following a pull request",
    },
    Spec {
        path: &["job", "enable"],
        args: &["name"],
        flags: &["--json", "--ack"],
        values: &[],
        summary: "0.2.10 spelling, kept for this version: resume a held job (ask Cataly instead)",
    },
    Spec {
        path: &["job", "disable"],
        args: &["name"],
        flags: &["--json"],
        values: &[],
        summary: "0.2.10 spelling, kept for this version: put a job on hold (ask Cataly instead)",
    },
    Spec {
        path: &["voice", "restart"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "0.2.10 spelling, kept for this version: lift a voice hold and start voice again",
    },
    Spec {
        path: &["limits"],
        args: &[],
        flags: &["--json", "--refresh"],
        values: &[],
        summary: "0.2.10 spelling, kept for this version: runs `omp usage`, which replaced it",
    },
    Spec {
        path: &["chat", "start"],
        args: &[],
        flags: &["--json", "--fresh"],
        values: &[],
        summary: "start Cataly's chat session (resumes its last session; --fresh starts a new one)",
    },
    Spec {
        path: &["chat", "stop"],
        args: &[],
        flags: &["--json", "--force"],
        values: &[],
        summary: "stop Cataly's chat session (--force interrupts a running turn first)",
    },
    Spec {
        path: &["chat", "status"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "show Cataly's chat session and its inbox",
    },
    Spec {
        path: &["chat", "send"],
        args: &["text"],
        flags: &["--json", "--quiet"],
        values: &["--request-id"],
        summary: "give Cataly a message; exit 5 when it is in doubt (never send it again)",
    },
    Spec {
        path: &["chat", "inbox"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "list Cataly's waiting, sent and in-doubt messages and notes for the next wake",
    },
    Spec {
        path: &["chat", "interrupt"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "interrupt Cataly's running turn",
    },
    Spec {
        path: &["chat", "model"],
        args: &["model"],
        flags: &["--json"],
        values: &[],
        summary: "change Cataly's model while idle (provider/id), with readback",
    },
    Spec {
        path: &["chat", "accept-model"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "accept the model OMP reports after a model mismatch hold",
    },
    Spec {
        path: &["chat", "answer"],
        args: &["dialog", "answer"],
        flags: &["--json"],
        values: &[],
        summary: "answer a Cataly dialog with JSON such as '{\"value\":\"Deny\"}'",
    },
    Spec {
        path: &["chat", "events"],
        args: &[],
        flags: &["--json"],
        values: &["--after"],
        summary: "show Cataly's recent chat events after a sequence number",
    },
    Spec {
        path: &["discord", "reset"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "forget Discord intake state (needed after changing the bot or the owner)",
    },
    Spec {
        path: &["telegram", "reset"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "forget Telegram intake state (needed after changing the bot or the owner)",
    },
    Spec {
        path: &["slack", "reset"],
        args: &[],
        flags: &["--json"],
        values: &[],
        summary: "forget Slack intake state (needed after changing the account or the owner)",
    },
    Spec {
        path: &["slack", "upload"],
        args: &["workspace/channel", "file"],
        flags: &["--json"],
        values: &["--thread"],
        summary: "upload a file into a Slack conversation, named <workspace>/<conversation> (optionally a thread)",
    },
    Spec {
        path: &["voice", "reply"],
        args: &["request", "reply"],
        flags: &["--json"],
        values: &["--subject"],
        summary: "queue Cataly's reply to a voice request; it is read aloud at the next pause",
    },
    Spec {
        path: &["worker", "add"],
        args: &["user@host[:port]"],
        flags: &["--json", "--tailscale"],
        values: &["--name", "--host-key", "--repo", "--work"],
        summary: "enrol another machine to run work sessions over SSH: first run makes its key and prints the \
                  `worker init` line to run there; again with --host-key SHA256:… pins it, connects, \
                  checks and writes [workers.<name>]. --tailscale resolves the host with `tailscale \
                  ip`; --repo origin[,origin…]; --work 1-8",
    },
    Spec {
        path: &["worker", "init"],
        args: &[],
        flags: &["--json", "--remove"],
        values: &["--hub-key", "--from", "--host-key-file"],
        summary: "on the worker: allow the hub's key only for worker mode (--hub-key '<line>', \
                  --from <hub addresses>), check omp, git and the bridge link, and print the host-key \
                  fingerprint for `worker add`; --remove takes the line out",
    },
    Spec {
        path: &["worker", "doctor"],
        args: &["name?"],
        flags: &["--json"],
        values: &[],
        summary: "connect to a worker (or every worker) and check its pin, forced command, protocols, \
                  omp, bridge link, git access per repository and disk",
    },
    Spec {
        path: &["worker", "remove"],
        args: &["name"],
        flags: &["--json"],
        values: &[],
        summary: "remove a worker with no live work session: its line on the worker when it answers, then its \
                  key, pin and config section",
    },
    Spec {
        path: &["worker", "update"],
        args: &["name?"],
        flags: &["--json"],
        values: &[],
        summary: "have a worker (or every worker) run its own `cataly update` to this hub's release, \
                  applied once it has no live work session; an incompatible or package-installed worker is \
                  named for a manual update",
    },
    Spec {
        path: &["worker", "serve"],
        args: &[],
        flags: &[],
        values: &["--hub"],
        summary: "worker mode, started by the worker's sshd for the hub's key; never run by hand",
    },
];

/// A parsed command line.
#[derive(Debug)]
pub(crate) struct Parsed {
    pub(crate) spec: &'static Spec,
    pub(crate) args: Vec<String>,
    flags: Vec<&'static str>,
    values: Vec<(&'static str, String)>,
}

impl Parsed {
    pub(crate) fn flag(&self, name: &str) -> bool {
        self.flags.contains(&name)
    }

    pub(crate) fn value(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.as_str())
    }

    pub(crate) fn is(&self, path: &[&str]) -> bool {
        self.spec.path == path
    }
}

/// What the command line asks for.
#[derive(Debug)]
pub(crate) enum Invocation {
    Run(Parsed),
    /// Usage to print, for one command or for all (`None`); nothing runs.
    Help(Option<&'static Spec>),
}

/// 0.2.10 commands that are now `status` areas, kept for one version with a warning.
const STATUS_SPELLINGS: [(&[&str], &str); 10] = [
    (&["lane", "list"], "work"),
    (&["lane", "board"], "work"),
    (&["lane", "status"], "work"),
    (&["job", "list"], "jobs"),
    (&["stats"], "stats"),
    (&["discord", "status"], "discord"),
    (&["telegram", "status"], "telegram"),
    (&["slack", "status"], "slack"),
    (&["voice", "status"], "voice"),
    (&["worker", "list"], "workers"),
];

/// 0.2.10 commands kept for one version, and what replaces each.
const RETIRING: [(&[&str], &str); 6] = [
    (&["pr", "follow"], "ask Cataly to follow the pull request"),
    (&["pr", "unfollow"], "ask Cataly to stop following it"),
    (&["job", "enable"], "ask Cataly to resume the job"),
    (&["job", "disable"], "ask Cataly to hold the job"),
    (&["voice", "restart"], "ask Cataly to restart voice"),
    (&["limits"], "use `omp usage`"),
];

/// A 0.2.10 `status` spelling as the `status` command it now is, said once on `warn`.
fn status_spelling(words: &[String], warn: &mut impl FnMut(String)) -> Option<Vec<String>> {
    let (old, area) = STATUS_SPELLINGS
        .iter()
        .find(|(old, _)| old.len() <= words.len() && old.iter().zip(words).all(|(o, w)| o == w))?;
    deprecated(
        warn,
        &format!("cataly {}", old.join(" ")),
        &format!("cataly status {area}"),
    );
    let mut now = vec!["status".to_string(), (*area).to_string()];
    now.extend(words.iter().skip(old.len()).cloned());
    Some(now)
}

fn command(
    first: &str,
    words: &[String],
    warn: &mut impl FnMut(String),
) -> Result<&'static Spec, String> {
    let command = match first {
        "lead" => "chat",
        "lane" => "work",
        other => other,
    };
    let tail = words.iter().skip(1);
    let spec = COMMANDS
        .iter()
        .filter(|c| {
            c.path.len() <= words.len()
                && c.path.first() == Some(&command)
                && c.path.iter().skip(1).zip(tail.clone()).all(|(p, w)| p == w)
        })
        .max_by_key(|c| c.path.len())
        .ok_or_else(|| {
            let typed: Vec<&str> = words.iter().take(2).map(String::as_str).collect();
            format!("unknown command '{}'; see cataly --help", typed.join(" "))
        })?;
    if let Some((old, instead)) = RETIRING.iter().find(|(path, _)| *path == spec.path) {
        warn(format!(
            "warning: `cataly {}` is deprecated and supported for one version; {instead} instead",
            old.join(" ")
        ));
    }
    if command != first {
        let typed: Vec<&str> = words
            .iter()
            .take(spec.path.len())
            .map(String::as_str)
            .collect();
        deprecated(
            warn,
            &format!("cataly {}", typed.join(" ")),
            &format!("cataly {}", spec.path.join(" ")),
        );
    }
    Ok(spec)
}

/// Parses the words after the program name, reporting 0.2.10 spellings and aliases via `warn`
/// before dispatch; the error is the one-line refusal.
pub(crate) fn parse(words: &[String], mut warn: impl FnMut(String)) -> Result<Invocation, String> {
    let respelled = status_spelling(words, &mut warn);
    let words = respelled.as_deref().unwrap_or(words);
    let first = match words.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => return Ok(Invocation::Help(None)),
        Some(first) => first,
    };
    let spec = command(first, words, &mut warn)?;
    let mut parsed = Parsed {
        spec,
        args: Vec::new(),
        flags: Vec::new(),
        values: Vec::new(),
    };
    let mut rest = words.iter().skip(spec.path.len());
    while let Some(word) = rest.next() {
        let word = word.as_str();
        if word == "--help" || word == "-h" {
            return Ok(Invocation::Help(Some(spec)));
        }
        let flag = match (spec.path, word) {
            (["setup"], "--lead-model") => "--model",
            (["setup"], "--lead-cwd") => "--cwd",
            (["worker", "add"], "--lanes") => "--work",
            _ => word,
        };
        if flag != word {
            deprecated(&mut warn, word, flag);
        }
        if let Some(name) = spec.values.iter().find(|v| **v == flag) {
            let value = rest.next().ok_or_else(|| format!("{word} needs a value"))?;
            if value.trim().is_empty() {
                return Err(format!("{word} needs a non-empty value"));
            }
            if parsed.value(name).is_some() {
                return Err(format!("{word} given twice"));
            }
            parsed.values.push((name, value.clone()));
        } else if let Some(name) = spec.flags.iter().find(|f| **f == word) {
            parsed.flags.push(name);
        } else if word.starts_with('-') && word.len() > 1 {
            return Err(format!("unknown flag {word} for '{}'", spec.path.join(" ")));
        } else if parsed.args.len() < spec.args.len() {
            if word.trim().is_empty() {
                return Err(format!(
                    "empty {} refused",
                    spec.args.get(parsed.args.len()).unwrap_or(&"argument")
                ));
            }
            let argument = if parsed.is(&["status"]) && parsed.args.is_empty() {
                match word {
                    "lead" => "chat",
                    "lanes" => "work",
                    _ => word,
                }
            } else {
                word
            };
            if argument != word {
                deprecated(
                    &mut warn,
                    &format!("cataly status {word}"),
                    &format!("cataly status {argument}"),
                );
            }
            parsed.args.push(argument.to_string());
        } else {
            return Err(format!(
                "unexpected argument '{word}' for '{}'",
                spec.path.join(" ")
            ));
        }
    }
    if let Some(missing) = spec
        .args
        .get(parsed.args.len())
        .filter(|a| !a.ends_with('?'))
    {
        return Err(format!("'{}' needs <{missing}>", spec.path.join(" ")));
    }
    Ok(Invocation::Run(parsed))
}

fn deprecated(warn: &mut impl FnMut(String), old: &str, new: &str) {
    warn(format!(
        "warning: `{old}` is deprecated and supported for one version; use `{new}` instead"
    ));
}

fn synopsis(spec: &Spec) -> String {
    let mut s = format!("cataly {}", spec.path.join(" "));
    for a in spec.args {
        match a.strip_suffix('?') {
            Some(optional) => {
                let _ = write!(s, " [<{optional}>]");
            }
            None => {
                let _ = write!(s, " <{a}>");
            }
        }
    }
    for v in spec.values {
        let _ = write!(s, " [{v} <value>]");
    }
    for f in spec.flags {
        let _ = write!(s, " [{f}]");
    }
    s
}

/// Usage for one command, or for all.
pub(crate) fn usage(spec: Option<&Spec>) -> String {
    if let Some(spec) = spec {
        return usage_saying(spec, spec.summary);
    }
    let mut text = String::from("usage: cataly <command> [flags]\n\ncommands:\n");
    for c in &COMMANDS {
        let _ = writeln!(text, "  {:<16} {}", c.path.join(" "), c.summary);
    }
    text.push_str(
        "\nflags that take a value use the next word as it is, even when it starts with '-'.\n",
    );
    text
}

/// Usage for one command, with `summary` in place of the command table's English one.
pub(crate) fn usage_saying(spec: &Spec, summary: &str) -> String {
    format!("{}\n  {summary}\n", synopsis(spec))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(words: &[String]) -> Result<Invocation, String> {
        super::parse(words, |_| {})
    }

    fn words(s: &[&str]) -> Vec<String> {
        s.iter().map(|w| (*w).to_string()).collect()
    }

    fn run(s: &[&str]) -> Parsed {
        match parse(&words(s)).unwrap() {
            Invocation::Run(p) => p,
            Invocation::Help(h) => panic!("unexpected help: {h:?}"),
        }
    }

    #[test]
    fn verbs_flags_and_values() {
        let p = run(&["events", "--since", "10m", "--follow", "--json"]);
        assert!(p.is(&["events"]) && p.flag("--follow") && p.flag("--json"));
        assert_eq!(p.value("--since"), Some("10m"));
        let p = run(&["status", "work", "nightly", "--all"]);
        assert!(p.is(&["status"]) && p.flag("--all"));
        assert_eq!(p.args, ["work", "nightly"]);
    }

    #[test]
    fn renamed_inputs_share_canonical_dispatch_without_rewriting_values() {
        for (legacy, canonical) in [
            (
                &["lead", "send", "lane", "--request-id", "lead"][..],
                &["chat", "send", "lane", "--request-id", "lead"][..],
            ),
            (
                &["lane", "interrupt", "lead", "--revision", "8"],
                &["work", "interrupt", "lead", "--revision", "8"],
            ),
            (
                &[
                    "lane",
                    "answer",
                    "work-key",
                    "dialog",
                    r#"{"value":"Deny"}"#,
                ],
                &[
                    "work",
                    "answer",
                    "work-key",
                    "dialog",
                    r#"{"value":"Deny"}"#,
                ],
            ),
            (&["status", "lead"], &["status", "chat"]),
            (
                &["status", "--dialog", "lanes", "lanes", "lead"],
                &["status", "--dialog", "lanes", "work", "lead"],
            ),
            (
                &["setup", "--lead-model", "--lead-cwd"],
                &["setup", "--model", "--lead-cwd"],
            ),
            (
                &["setup", "--lead-cwd", "/srv/work"],
                &["setup", "--cwd", "/srv/work"],
            ),
            (
                &["worker", "add", "a@b", "--lanes", "3"],
                &["worker", "add", "a@b", "--work", "3"],
            ),
        ] {
            let mut warnings = Vec::new();
            let Invocation::Run(old) =
                super::parse(&words(legacy), |warning| warnings.push(warning)).unwrap()
            else {
                panic!("expected to run {legacy:?}");
            };
            assert_eq!(warnings.len(), 1, "{legacy:?}: {warnings:?}");
            let Invocation::Run(new) =
                super::parse(&words(canonical), |warning| panic!("{warning}")).unwrap()
            else {
                panic!("expected to run {canonical:?}");
            };
            assert_eq!(old.spec.path, new.spec.path);
            assert_eq!(old.args, new.args);
            assert_eq!(old.values, new.values);
        }
    }

    #[test]
    fn old_and_new_spellings_cannot_set_the_same_option_twice() {
        let err = parse(&words(&[
            "setup",
            "--model",
            "fake/a",
            "--lead-model",
            "fake/b",
        ]))
        .unwrap_err();
        assert_eq!(err, "--lead-model given twice");
    }

    #[test]
    fn value_flags_take_the_next_word_verbatim() {
        let p = run(&["config", "check", "--file", "--help"]);
        assert_eq!(p.value("--file"), Some("--help"));
        let p = run(&["events", "--after", "-5"]);
        assert_eq!(p.value("--after"), Some("-5"));
        let p = run(&["setup", "--model", "--lead-cwd"]);
        assert_eq!(p.value("--model"), Some("--lead-cwd"));
    }

    #[test]
    fn refusals_are_single_lines() {
        for (input, needle) in [
            (&["events", "--since"][..], "--since needs a value"),
            (&["job", "run"][..], "needs <name>"),
            (&["job", "run", ""][..], "empty name refused"),
            (&["job", "run", "a", "b"][..], "unexpected argument 'b'"),
            (&["status", "--verbose"][..], "unknown flag --verbose"),
            (&["launch"][..], "unknown command 'launch'"),
            (&["events", "--limit", " "][..], "non-empty value"),
            (
                &["events", "--limit", "1", "--limit", "2"][..],
                "given twice",
            ),
        ] {
            let err = parse(&words(input)).unwrap_err();
            assert!(err.contains(needle), "{input:?}: {err}");
            assert!(!err.contains('\n'));
        }
    }

    #[test]
    fn help_runs_nothing() {
        assert!(matches!(parse(&[]).unwrap(), Invocation::Help(_)));
        assert!(matches!(
            parse(&words(&["--help"])).unwrap(),
            Invocation::Help(_)
        ));
        match parse(&words(&["job", "run", "--help"])).unwrap() {
            Invocation::Help(h) => assert!(usage(h).starts_with("cataly job run <name>")),
            Invocation::Run(_) => panic!("help expected"),
        }
        assert!(usage(None).contains("config check"));
    }

    /// A 0.2.10 command still runs for one version: a `status` spelling as that `status` area
    /// with its own arguments, a retiring verb as itself; each says once what replaces it.
    #[test]
    fn old_spellings_run_with_one_warning() {
        for (old, now, area) in [
            (
                &["lane", "list", "--all", "--json"][..],
                &["--all", "--json"][..],
                "work",
            ),
            (&["lane", "status", "w-1"][..], &[][..], "work"),
            (
                &["discord", "status", "--json"][..],
                &["--json"][..],
                "discord",
            ),
            (&["job", "list"][..], &[][..], "jobs"),
            (&["worker", "list"][..], &[][..], "workers"),
        ] {
            let mut said = Vec::new();
            let Invocation::Run(p) = super::parse(&words(old), |w| said.push(w)).unwrap() else {
                panic!("{old:?}")
            };
            assert!(p.is(&["status"]) && p.args[0] == area, "{old:?}: {p:?}");
            assert!(now.iter().all(|f| p.flag(f)), "{old:?}: {p:?}");
            assert_eq!(said.len(), 1, "{old:?}");
            assert!(
                said[0].contains(&format!("use `cataly status {area}` instead")),
                "{said:?}"
            );
        }
        let mut said = Vec::new();
        let Invocation::Run(p) =
            super::parse(&words(&["lane", "board", "w-1"]), |w| said.push(w)).unwrap()
        else {
            panic!()
        };
        assert_eq!(p.args, ["work", "w-1"]);
        for (old, instead) in [
            (&["job", "enable", "nightly", "--ack"][..], "resume the job"),
            (&["pr", "follow", "o/r#1"][..], "follow the pull request"),
            (&["limits", "--json"][..], "`omp usage`"),
        ] {
            let mut said = Vec::new();
            let Invocation::Run(p) = super::parse(&words(old), |w| said.push(w)).unwrap() else {
                panic!("{old:?}")
            };
            assert_eq!(p.spec.path, &old[..p.spec.path.len()], "{old:?}");
            assert_eq!(said.len(), 1, "{old:?}");
            assert!(said[0].contains(instead), "{said:?}");
        }
        let mut said = Vec::new();
        super::parse(&words(&["status", "work"]), |w| said.push(w)).unwrap();
        assert!(said.is_empty(), "{said:?}");
    }
}
