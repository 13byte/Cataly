//! `[coord]` (milestone 3b): the owner-notes hour and queued launches (COORD req. 49, LANE req. 23).
//! Removed feature settings are accepted and ignored.

use std::time::Duration;

use super::{ConfigError, Section};

/// `[coord.planner]`: what is left after the planner's removal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlannerSettings {
    /// Local hour of the daily owner-notes refresh (COORD req. 49).
    pub(crate) notes_hour: Option<i64>,
    /// A queued launch expires after this (LANE req. 23).
    pub(crate) queue_expiry: Duration,
}

impl Default for PlannerSettings {
    fn default() -> Self {
        Self {
            notes_hour: None,
            queue_expiry: Duration::from_hours(24),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CoordSettings {
    pub(crate) planner: PlannerSettings,
}

/// `notes_hour` and `queue_expiry`; any other key under `[coord.planner]` is a removed planner
/// setting, accepted and ignored.
fn parse_planner(
    errors: &mut Vec<ConfigError>,
    p: &mut Section<'_>,
    planner: &mut PlannerSettings,
    retired: &mut Vec<String>,
) {
    planner.notes_hour = p.integer(errors, "notes_hour", 0, 23);
    if let Some(d) = p.duration(
        errors,
        "queue_expiry",
        Duration::from_hours(1),
        Duration::from_hours(24 * 30),
    ) {
        planner.queue_expiry = d;
    }
    p.retired_rest(retired);
}

pub(super) fn parse(
    errors: &mut Vec<ConfigError>,
    root: &mut Section<'_>,
    out: &mut CoordSettings,
    retired: &mut Vec<String>,
) {
    let Some(mut c) = root.table(errors, "coord") else {
        return;
    };
    c.retired("slots", retired);
    if let Some(mut p) = c.table(errors, "planner") {
        parse_planner(errors, &mut p, &mut out.planner, retired);
        p.finish(errors);
    }
    c.retired("review", retired);
    c.retired("events", retired);
    c.retired("publish", retired);
    c.retired("board", retired);
    c.finish(errors);
}

#[cfg(test)]
mod tests {
    #[test]
    fn coord_section_parses_and_names_errors() {
        let config = crate::config::parse(
            "[coord.slots]\ncount = 2\nload = 80\nsizes = { build = 1 }\n[coord.planner]\n\
             max_open = 4\ninterval = 3\nnotes_hour = 9\nsomething_else = true\n\
             [coord.events]\nfinished = [\"/bin/echo\", \"{nope}\"]\n\
             [coord.review]\nmodel = 3\n\
             [[coord.publish]]\nurl = \"https://x.test/p\"\n",
        )
        .unwrap();
        assert_eq!(config.coord.planner.notes_hour, Some(9));
        assert_eq!(
            config.retired,
            [
                "coord.slots",
                "coord.planner.interval",
                "coord.planner.max_open",
                "coord.planner.something_else",
                "coord.review",
                "coord.events",
                "coord.publish"
            ]
        );
        let config = crate::config::parse("[coord]\nboard = [\"x\"]\n").unwrap();
        assert_eq!(config.retired, ["coord.board"]);
    }

    #[test]
    fn notes_hour_is_checked_at_load() {
        let paths = |text: &str| -> Vec<String> {
            crate::config::parse(text)
                .unwrap_err()
                .into_iter()
                .map(|e| e.path)
                .collect()
        };
        assert_eq!(
            paths("[coord.planner]\nnotes_hour = 24\n"),
            ["coord.planner.notes_hour"]
        );
    }
}
