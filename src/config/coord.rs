//! `[coord]`: queued launches (LANE req. 23).
//! Removed feature settings are accepted and ignored.

use std::time::Duration;

use super::{ConfigError, Section};

/// `[coord.planner]`: only the queued launch expiry remains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlannerSettings {
    /// A queued launch expires after this (LANE req. 23).
    pub(crate) queue_expiry: Duration,
}

impl Default for PlannerSettings {
    fn default() -> Self {
        Self {
            queue_expiry: Duration::from_hours(24),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CoordSettings {
    pub(crate) planner: PlannerSettings,
}

/// Any key other than `queue_expiry` is a removed setting, accepted and ignored.
fn parse_planner(
    errors: &mut Vec<ConfigError>,
    p: &mut Section<'_>,
    planner: &mut PlannerSettings,
    retired: &mut Vec<String>,
) {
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
    use std::time::Duration;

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
        assert_eq!(config.coord.planner.queue_expiry, Duration::from_hours(24));
        assert_eq!(
            config.retired,
            [
                "coord.slots",
                "coord.planner.interval",
                "coord.planner.max_open",
                "coord.planner.notes_hour",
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
    fn retired_notes_hour_is_ignored_and_queue_expiry_still_applies() {
        let config = crate::config::parse(
            "[coord.planner]\nnotes_hour = \"not an hour\"\nqueue_expiry = \"3h\"\n",
        )
        .unwrap();
        assert_eq!(config.retired, ["coord.planner.notes_hour"]);
        assert_eq!(config.coord.planner.queue_expiry, Duration::from_hours(3));
    }
}
