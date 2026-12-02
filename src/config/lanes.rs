//! `[lanes]` (LANE req. 2, 56, 72; COORD req. 6-12; EVR req. 19): defaults for opening lanes, the
//! objection window and thread posting policy. Retired keys (the lane count, start budget, ceilings,
//! commit identities, per-lane shell settings and oversight timings) remain accepted and ignored.

use std::path::PathBuf;
use std::time::Duration;

use super::{ConfigError, Section};
use crate::omp::tools::Eval;
use crate::omp::transcript::model_selector;

const SECOND: Duration = Duration::from_secs(1);
const DAY: Duration = Duration::from_hours(24);

/// The removed oversight's keys under `[lanes.oversight]`, kept accepted after its removal.
const OVERSIGHT_RETIRED: [&str; 8] = [
    "enabled",
    "first_reminder",
    "second_reminder",
    "stall",
    "busy",
    "quiet",
    "sweep",
    "thread_quiet",
];

/// The removed lane count, start budget, ceilings and policy identities under `[lanes]`, kept
/// accepted after their removal.
const LANES_RETIRED: [&str; 6] = [
    "max",
    "start_budget",
    "ceiling_minutes",
    "ceiling_tokens",
    "ceiling_cost",
    "identities",
];

/// `[lanes]`.
#[derive(Debug, Clone)]
pub(crate) struct LaneSettings {
    pub(crate) model: Option<String>,
    pub(crate) cwd: Option<PathBuf>,
    pub(crate) objection: Duration,
    /// Report kinds that post to the lane's thread automatically (EVR req. 19).
    pub(crate) post_kinds: Vec<String>,
    /// Raw report text may be posted (else only owner summaries).
    pub(crate) post_raw: bool,
    /// Add the owner to a lane thread the hub creates (OJ-28).
    pub(crate) thread_member: bool,
    /// Every lane alert also reaches the owner, in the lane's room (else his home room); off, only
    /// urgent ones do and the rest reach him through the lead.
    pub(crate) owner_alerts: bool,
    /// The lanes' eval setting (`ask` by default); generic subagents inherit it, look-only lanes deny.
    pub(crate) eval: Eval,
}

pub(crate) const KINDS: [&str; 5] = ["progress", "stuck", "waiting", "stopped", "finished"];

impl Default for LaneSettings {
    fn default() -> Self {
        Self {
            model: None,
            cwd: None,
            objection: Duration::from_mins(5),
            post_kinds: KINDS.iter().map(|k| (*k).to_string()).collect(),
            post_raw: true,
            thread_member: true,
            owner_alerts: true,
            eval: Eval::Ask,
        }
    }
}

pub(super) fn parse(
    errors: &mut Vec<ConfigError>,
    root: &mut Section<'_>,
    lanes: &mut LaneSettings,
    retired: &mut Vec<String>,
) {
    let Some(mut s) = root.table(errors, "lanes") else {
        return;
    };
    if let Some(m) = s.string(errors, "model") {
        if model_selector(m) {
            lanes.model = Some(m.to_string());
        } else {
            errors.push(s.error("model", "expected provider/id"));
        }
    }
    if let Some(cwd) = s.string(errors, "cwd") {
        if std::path::Path::new(cwd).is_absolute() {
            lanes.cwd = Some(PathBuf::from(cwd));
        } else {
            errors.push(s.error("cwd", "must be an absolute path"));
        }
    }
    if let Some(d) = s.duration(errors, "objection", SECOND, DAY) {
        lanes.objection = d;
    }
    for key in LANES_RETIRED {
        s.retired(key, retired);
    }
    if let Some(kinds) = s.strings(errors, "post_kinds") {
        if kinds.iter().all(|k| KINDS.contains(&k.as_str())) {
            lanes.post_kinds = kinds;
        } else {
            errors.push(s.error(
                "post_kinds",
                &format!("expected kinds from {}", KINDS.join(", ")),
            ));
        }
    }
    if let Some(raw) = s.bool(errors, "post_raw") {
        lanes.post_raw = raw;
    }
    if let Some(member) = s.bool(errors, "thread_member") {
        lanes.thread_member = member;
    }
    if let Some(owner) = s.bool(errors, "owner_alerts") {
        lanes.owner_alerts = owner;
    }
    lanes.eval = super::session::eval(errors, &mut s);
    if let Some(mut o) = s.table(errors, "oversight") {
        for key in OVERSIGHT_RETIRED {
            o.retired(key, retired);
        }
        o.finish(errors);
    }
    s.retired("shell", retired);
    s.finish(errors);
}

#[cfg(test)]
mod tests {
    #[test]
    fn lanes_section_parses_and_names_errors() {
        let config = crate::config::parse(
            "[lanes]\nmodel = \"p/m\"\nobjection = \"2s\"\nceiling_cost = 1.5\n\
             [lanes.oversight]\nenabled = false\nfirst_reminder = \"1s\"\nstall = \"4s\"\nthread_quiet = 3\n\
             [lanes.shell]\ndeny = [\"git push\"]\n[[lanes.shell.allow]]\nlanes = \"web-*\"\npatterns = [\"git push origin x\"]\n",
        )
        .unwrap();
        assert_eq!(config.lanes.model.as_deref(), Some("p/m"));
        assert_eq!(
            config.retired,
            [
                "lanes.ceiling_cost",
                "lanes.oversight.enabled",
                "lanes.oversight.first_reminder",
                "lanes.oversight.stall",
                "lanes.oversight.thread_quiet",
                "lanes.shell"
            ]
        );
        assert_eq!(config.lanes.eval, crate::omp::tools::Eval::Ask);
        let deny = crate::config::parse("[lanes]\neval = \"deny\"\n").unwrap();
        assert_eq!(deny.lanes.eval, crate::omp::tools::Eval::Deny);
        let errors = crate::config::parse(
            "[lanes]\nmodel = \"bad\"\nceiling_cost = -1\nbogus = 1\neval = \"allow\"\n[lanes.oversight]\nnudge = \"1m\"\n[lanes.shell]\ndeny = [\"(\"]\n",
        )
        .unwrap_err();
        let paths: Vec<&str> = errors.iter().map(|e| e.path.as_str()).collect();
        for p in [
            "lanes.model",
            "lanes.bogus",
            "lanes.eval",
            "lanes.oversight.nudge",
        ] {
            assert!(paths.contains(&p), "{p}: {paths:?}");
        }
        // A retired key is ignored, even with a value it once refused.
        assert!(!paths.contains(&"lanes.ceiling_cost"), "{paths:?}");
    }

    #[test]
    fn owner_alerts_default_on_and_can_be_turned_off() {
        assert!(crate::config::parse("").unwrap().lanes.owner_alerts);
        let off = crate::config::parse("[lanes]\nowner_alerts = false\n").unwrap();
        assert!(!off.lanes.owner_alerts);
        let errors = crate::config::parse("[lanes]\nowner_alerts = \"no\"\n").unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.path == "lanes.owner_alerts" && e.message == "expected true or false"),
            "{errors:?}"
        );
    }
}
