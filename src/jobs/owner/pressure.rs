//! The host sampler (LANE-08, LANE-09, WS-36). The pressure job only measures: each tick it keeps in
//! its memory whether free memory or free disk is low (`host`/`low`: `disk`, `memory` or both), and
//! tells nobody. The health job reports a low host once and its end once; the panel shows the
//! numbers. The admission rule is a library used by session starts: any failing check holds a
//! start, and an unknown value always holds.

use std::path::{Path, PathBuf};

use super::Tick;
use crate::config::owner::{DISK_CLEAR_MARGIN_GB, MEMORY_CLEAR_MARGIN, Pressure};
use crate::sys::host;

/// Container memory headroom.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) enum Headroom {
    /// Could not be read.
    #[default]
    Unknown,
    /// No container limit applies.
    NoLimit,
    /// Headroom under the limit, in per cent (cgroups: Linux only).
    #[cfg(target_os = "linux")]
    Percent(f64),
}

/// One sample of the host. `None` means unknown.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Sample {
    /// One-minute load per core, in per cent: shown on the panel, never judged.
    pub(crate) load_percent: Option<f64>,
    /// Free memory share in per cent (Linux available/total; macOS the kernel's memory level).
    pub(crate) memory_free_percent: Option<f64>,
    pub(crate) headroom: Headroom,
    pub(crate) disk_free_gb: Option<f64>,
}

/// Why a session start must wait now (LANE req. 18); empty when it may go ahead.
pub(crate) fn admission(s: &Sample, p: &Pressure) -> Vec<String> {
    let mut held = Vec::new();
    let min = f64::from(p.min_free_memory);
    match s.memory_free_percent {
        Some(m) if m < min => held.push(format!("free memory {m:.0}% below {min:.0}%")),
        Some(_) => {}
        None => held.push("free memory unknown".into()),
    }
    match s.headroom {
        #[cfg(target_os = "linux")]
        Headroom::Percent(h) if h < min => {
            held.push(format!("container headroom {h:.0}% below {min:.0}%"));
        }
        #[cfg(target_os = "linux")]
        Headroom::Percent(_) => {}
        Headroom::NoLimit => {}
        Headroom::Unknown => held.push("container headroom unknown".into()),
    }
    #[allow(clippy::cast_precision_loss)]
    let disk_min = p.min_free_disk_gb as f64;
    match s.disk_free_gb {
        Some(d) if d < disk_min => held.push(format!("free disk {d:.0} GB below {disk_min:.0} GB")),
        Some(_) => {}
        None => held.push("free disk unknown".into()),
    }
    held
}

/// Takes one sample.
pub(crate) async fn sample(disk_path: &Path) -> Sample {
    use crate::proto::{HostDisk, HostLoad, HostMemory};
    let load_percent = host::load().await.ok().map(|l| HostLoad::from(l).percent());
    let memory_free_percent = host::memory()
        .await
        .ok()
        .and_then(|m| HostMemory::from(m).free_percent());
    let disk_free_gb = host::disk(disk_path)
        .ok()
        .map(|d| HostDisk::from(d).free_gb());
    Sample {
        load_percent,
        memory_free_percent,
        headroom: headroom(),
        disk_free_gb,
    }
}

/// Container memory headroom (LANE req. 19); an unreadable cgroup is unknown, not "no limit".
#[cfg(target_os = "linux")]
fn headroom() -> Headroom {
    match host::headroom() {
        Ok(Some(h)) => Headroom::Percent(h),
        Ok(None) => Headroom::NoLimit,
        Err(_) => Headroom::Unknown,
    }
}

/// Container memory headroom: cgroups exist on Linux only, so no container limit applies.
#[cfg(not(target_os = "linux"))]
const fn headroom() -> Headroom {
    Headroom::NoLimit
}

/// The file system the disk check reads: the configured path, else home, else `/`.
pub(crate) fn disk_path(p: &Pressure) -> PathBuf {
    p.disk_path
        .clone()
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub(super) async fn tick(t: &mut Tick<'_>, p: &Pressure) -> Result<(), String> {
    let s = sample(&disk_path(p)).await;
    evaluate(t, p, &s);
    Ok(())
}

/// What is low on the host, kept in the job's memory (`host`/`low`) as `disk,memory`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Low {
    /// Free disk below `min_free_disk_gb`, or unknown.
    pub(crate) disk: bool,
    /// Free memory or container headroom below `min_free_memory`, or unknown.
    pub(crate) memory: bool,
}

impl Low {
    /// What `s` is low on. What `was` low stays low until it rises a margin above its line, so a
    /// value near a line cannot flip it every tick.
    pub(crate) fn of(s: &Sample, p: &Pressure, was: Self) -> Self {
        let memory_line =
            f64::from(p.min_free_memory) + if was.memory { MEMORY_CLEAR_MARGIN } else { 0.0 };
        let headroom = match s.headroom {
            #[cfg(target_os = "linux")]
            Headroom::Percent(h) => h < memory_line,
            Headroom::NoLimit => false,
            Headroom::Unknown => true,
        };
        #[allow(clippy::cast_precision_loss)]
        let disk_line =
            p.min_free_disk_gb as f64 + if was.disk { DISK_CLEAR_MARGIN_GB } else { 0.0 };
        Self {
            disk: s.disk_free_gb.is_none_or(|d| d < disk_line),
            memory: headroom || s.memory_free_percent.is_none_or(|m| m < memory_line),
        }
    }

    pub(crate) const fn any(self) -> bool {
        self.disk || self.memory
    }

    pub(crate) fn name(self) -> String {
        [(self.disk, "disk"), (self.memory, "memory")]
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, n)| *n)
            .collect::<Vec<_>>()
            .join(",")
    }

    pub(crate) fn parse(text: &str) -> Self {
        let has = |n: &str| text.split(',').any(|c| c.trim() == n);
        Self {
            disk: has("disk"),
            memory: has("memory"),
        }
    }
}

fn evaluate(t: &mut Tick<'_>, p: &Pressure, s: &Sample) {
    let was = t.memory.get("host", "low").map_or_default(Low::parse);
    let low = Low::of(s, p, was);
    if low.any() {
        t.memory.transition("host", "low", &low.name());
    } else {
        t.memory.clear("host", "low");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::memory::Memory;
    use crate::jobs::tests::ctx_with;

    fn limits() -> Pressure {
        Pressure {
            min_free_memory: 12,
            min_free_disk_gb: 30,
            disk_path: None,
        }
    }

    fn good() -> Sample {
        Sample {
            load_percent: Some(40.0),
            memory_free_percent: Some(60.0),
            headroom: Headroom::NoLimit,
            disk_free_gb: Some(200.0),
        }
    }

    #[test]
    fn admission_holds_on_any_failure_and_on_unknown() {
        assert_eq!(admission(&good(), &limits()), Vec::<String>::new());
        let low = Sample {
            memory_free_percent: Some(5.0),
            ..good()
        };
        assert_eq!(admission(&low, &limits()), ["free memory 5% below 12%"]);
        let unknown = Sample {
            headroom: Headroom::Unknown,
            disk_free_gb: None,
            ..good()
        };
        assert_eq!(admission(&unknown, &limits()).len(), 2);
        let busy = Sample {
            load_percent: Some(900.0),
            ..good()
        };
        assert!(admission(&busy, &limits()).is_empty(), "load never holds");
        #[cfg(target_os = "linux")]
        {
            let low = Sample {
                headroom: Headroom::Percent(5.0),
                ..unknown
            };
            assert_eq!(admission(&low, &limits()).len(), 2);
        }
    }

    /// The default rule (no pressure job configured) holds a start below the default free disk;
    /// the integration tests set their own floors so they never depend on the host's disk.
    #[test]
    fn the_default_rule_refuses_a_small_disk() {
        let d = Pressure::default();
        #[allow(clippy::cast_precision_loss)]
        let floor = d.min_free_disk_gb as f64;
        let small = Sample {
            disk_free_gb: Some(floor - 4.0),
            ..good()
        };
        assert_eq!(
            admission(&small, &d),
            [format!(
                "free disk {:.0} GB below {floor:.0} GB",
                floor - 4.0
            )]
        );
        let enough = Sample {
            disk_free_gb: Some(floor),
            ..good()
        };
        assert_eq!(admission(&enough, &d), Vec::<String>::new());
    }

    /// The job keeps what is low and clears it only a margin above the line; load is never judged
    /// and the job emits nothing.
    #[tokio::test]
    async fn low_memory_and_disk_are_kept_with_a_margin() {
        let (ctx, _stop, _dir) = ctx_with("[jobs.host]\nkind = \"pressure\"\n", "pressure-ctx");
        let job = ctx.config().jobs.get("host").cloned().unwrap();
        let mut t = Tick {
            ctx: &ctx,
            job: &job,
            dry: false,
            first: false,
            memory: Memory::new("host", false, Vec::new()),
            emits: Vec::new(),
            now: 0,
            soft_failure: None,
        };
        let at = |t: &mut Tick<'_>, memory: f64, disk: f64| {
            let s = Sample {
                memory_free_percent: Some(memory),
                disk_free_gb: Some(disk),
                load_percent: Some(900.0),
                ..good()
            };
            evaluate(t, &limits(), &s);
            t.memory.get("host", "low").map(str::to_string)
        };
        let memory_clear = 12.0 + MEMORY_CLEAR_MARGIN;
        let disk_clear = 30.0 + DISK_CLEAR_MARGIN_GB;
        assert_eq!(at(&mut t, 60.0, 200.0), None, "a busy host is not low");
        assert_eq!(at(&mut t, 9.0, 200.0).as_deref(), Some("memory"));
        assert_eq!(
            at(&mut t, memory_clear - 1.0, 200.0).as_deref(),
            Some("memory"),
            "inside the margin stays low"
        );
        assert_eq!(at(&mut t, memory_clear, 29.0).as_deref(), Some("disk"));
        assert_eq!(
            at(&mut t, 9.0, disk_clear - 1.0).as_deref(),
            Some("disk,memory")
        );
        assert_eq!(at(&mut t, memory_clear, disk_clear), None);
        assert_eq!(at(&mut t, 13.0, 31.0), None, "above the lines is not low");
        assert!(t.emits.is_empty());
        let live = sample(Path::new("/")).await;
        assert!(live.load_percent.is_some() && live.disk_free_gb.is_some());
    }

    #[test]
    fn unknown_values_count_as_low() {
        let unknown = Sample {
            memory_free_percent: None,
            disk_free_gb: None,
            ..good()
        };
        let low = Low::of(&unknown, &limits(), Low::default());
        assert_eq!(low.name(), "disk,memory");
        assert_eq!(Low::parse(&low.name()), low);
    }
}
