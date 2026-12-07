//! The bridge's place in OMP (DESIGN 10.6, 11.2, 12.2 C19): the extension source is compiled into
//! this binary; a release ships it as its own asset (`cataly extension` writes it), the installer
//! puts it next to the binary in the version folder, and OMP's global extension folder links it
//! through the program folder's `current` link. OMP loads it from there in every process; the hub
//! never passes `-e`. Health fails, and session starts are refused, when the link is missing or does
//! not hold this binary's bridge.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The bridge source as written in the repository.
const SOURCE: &str = include_str!("../../extension/cataly.ts");
/// The version line of the source, filled in by [`file`] (IR req. 6).
const VERSION_LINE: &str = "const VERSION = \"0.0.0-source\";";
/// The link's file name in OMP's extension folder.
pub(crate) const LINK_NAME: &str = "cataly.ts";

/// The extension file this binary installs: the source with the product version filled in.
pub(crate) fn file() -> &'static str {
    static FILE: LazyLock<String> = LazyLock::new(|| {
        SOURCE.replacen(
            VERSION_LINE,
            &format!("const VERSION = \"{}\";", crate::sys::release::VERSION),
            1,
        )
    });
    &FILE
}

/// OMP's agent directory: `PI_CODING_AGENT_DIR` when set, else `~/.omp/agent` (OMP's default profile).
fn agent_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("PI_CODING_AGENT_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".omp").join("agent"))
}

/// Where the extension link lives.
pub(crate) fn link() -> Result<PathBuf, String> {
    let agent = agent_dir().ok_or("neither PI_CODING_AGENT_DIR nor HOME is set")?;
    Ok(agent.join("extensions").join(LINK_NAME))
}

/// `Ok` when the link exists and its target holds exactly this binary's bridge.
pub(crate) fn check() -> Result<(), String> {
    check_at(&link()?)
}

fn check_at(link: &Path) -> Result<(), String> {
    let hint = "see `cataly status --install`";
    let meta = std::fs::symlink_metadata(link)
        .map_err(|_| format!("the bridge link {} is missing; {hint}", link.display()))?;
    if !meta.file_type().is_symlink() {
        return Err(format!("{} is not the bridge link; {hint}", link.display()));
    }
    let expected = file().as_bytes();
    let mut text = Vec::with_capacity(expected.len() + 1);
    // One byte beyond the expected end also detects trailing data without reading a large file.
    std::fs::File::open(link)
        .and_then(|file| file.take(expected.len() as u64 + 1).read_to_end(&mut text))
        .map_err(|e| format!("the bridge link {} is broken ({e}); {hint}", link.display()))?;
    if text != expected {
        return Err(format!(
            "the bridge at {} is not this version's; {hint}",
            link.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::fs::tests::scratch;

    fn code_lines(source: &str) -> usize {
        source
            .lines()
            .map(str::trim_start)
            .filter(|line| {
                !line.is_empty()
                    && !["//", "/*", "*", "*/"]
                        .iter()
                        .any(|prefix| line.starts_with(prefix))
            })
            .count()
    }

    #[test]
    fn bridge_size_counts_code_but_not_blank_or_comment_lines() {
        let source = "\n \t\n // citation\n /* explanation\n * detail\n */\n\
                      const first = 1; // counted\nconst second = \"/* code */\";\n";
        assert_eq!(code_lines(source), 2);
    }

    #[test]
    fn check_sees_missing_foreign_and_stale_links() {
        let dir = scratch("bridge-link");
        let link = dir.join("agent/extensions/cataly.ts");
        let target = dir.join("cataly.ts");
        assert!(check_at(&link).unwrap_err().contains("missing"));
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(check_at(&link).unwrap_err().contains("broken"));
        std::fs::write(&target, file()).unwrap();
        check_at(&link).unwrap();
        std::fs::write(&target, SOURCE).unwrap();
        assert!(check_at(&link).unwrap_err().contains("not this version"));

        let expected = file().as_bytes();
        let mut changed = expected.to_vec();
        changed[0] = b'X';
        std::fs::write(&target, &changed).unwrap();
        assert!(check_at(&link).unwrap_err().contains("not this version"));
        std::fs::write(&target, &expected[..expected.len() - 1]).unwrap();
        assert!(check_at(&link).unwrap_err().contains("not this version"));
        let mut trailing = expected.to_vec();
        trailing.push(b'\n');
        std::fs::write(&target, &trailing).unwrap();
        assert!(check_at(&link).unwrap_err().contains("not this version"));
        trailing.resize(expected.len() * 4, b' ');
        std::fs::write(&target, &trailing).unwrap();
        assert!(check_at(&link).unwrap_err().contains("not this version"));
        std::fs::write(&target, expected).unwrap();
        check_at(&link).unwrap();

        std::fs::remove_file(&link).unwrap();
        std::fs::write(&link, expected).unwrap();
        assert!(check_at(&link).unwrap_err().contains("not the bridge link"));
        assert!(code_lines(SOURCE) <= 600);
        assert!(file().contains(&format!(
            "const VERSION = \"{}\";",
            env!("CARGO_PKG_VERSION")
        )));
    }
}
