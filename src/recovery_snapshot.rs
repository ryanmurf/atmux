//! Crash-recovery session snapshot.
//!
//! atmux keeps an inert JSON record of the live Claude/Codex sessions so a crash
//! or reboot can be undone: the record names each session's directory, profile,
//! mode, and native conversation id, and restore relaunches the missing ones
//! through the same validated launch path the dashboard uses. The file is data,
//! never executed, so a tampered snapshot can at worst name a different
//! profile/directory/native id — every one of which is revalidated owner-side
//! at launch — and can never inject a command. That is the whole reason restore
//! reads data here instead of regenerating an executable roster.
//!
//! This module owns the file format (read and write) and the trivial
//! missing-versus-live diff. Resolving a profile/mode and performing the launch
//! stay in `control`, next to the launch primitives they reuse.

use std::{
    fs::{self, File},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use rustix::{
    fs::{Mode, OFlags},
    process::geteuid,
};
use serde::{Deserialize, Serialize};

use crate::tmux::Session;

/// Bumped only on an incompatible change to the on-disk shape.
pub(crate) const SNAPSHOT_SCHEMA_VERSION: u32 = 1;

/// One machine's live Claude/Codex sessions at the moment it was written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub version: u32,
    pub machine: String,
    pub written_ms: u64,
    /// The registry owner boot id in effect when this was written. Restore
    /// compares it against the current boot to tell a pre-crash snapshot from
    /// one written during this boot.
    pub boot_id: String,
    pub sessions: Vec<SnapshotEntry>,
}

/// One recreatable session. Every field is data the launch path revalidates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotEntry {
    /// Stable agent session identity (`UUIDv7`), the key restore diffs against
    /// the live sessions so a rerun never double-launches one.
    pub session_key: String,
    pub name: String,
    pub directory: PathBuf,
    /// `claude` or `codex`.
    pub agent: String,
    /// Profile label, resolved back to a configured profile at restore.
    pub profile: String,
    /// Configured mode id the pane was running, when atmux could confirm it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_id: Option<String>,
    /// Native conversation id to resume into. Absent means relaunch fresh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_max_bytes: Option<u64>,
    pub window_index: u32,
    pub pane_index: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub output_activity: u64,
}

/// What restore would do with one snapshot entry before any profile resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    /// A live session already carries this `session_key`; skip it.
    AlreadyLive,
    /// A different live session already holds this name; skip to avoid a clash.
    NameTaken,
    /// Nothing live matches; restore would recreate it.
    Missing,
}

/// One entry paired with what restore would do with it. Owns its entry so a
/// dry-run can print and an apply can act without borrowing the snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedEntry {
    pub entry: SnapshotEntry,
    pub disposition: Disposition,
}

/// Browser/peer-safe summary of a machine's snapshot. Carries no directories or
/// native ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoverySnapshotStatus {
    pub machine: String,
    /// Whether a snapshot exists and could be read.
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_ms: Option<u64>,
    pub session_count: usize,
    /// The snapshot predates the current registry boot, i.e. it was written
    /// before the last restart — the case restore is for.
    pub stale_since_boot: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// What restore did (or, on a dry run, would do) with one session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreResult {
    /// Recreated and resumed into its native conversation.
    Resumed,
    /// Recreated fresh (no native conversation was recorded).
    Launched,
    /// A live session already carries this key; left alone.
    SkippedLive,
    /// A different live session holds this name; left alone.
    SkippedNameTaken,
    /// Could not map the entry to a configured profile/mode/directory.
    Unresolvable,
    /// The launch itself failed.
    Failed,
}

/// One session's restore outcome. Safe for a browser: no directory or native id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreOutcome {
    pub name: String,
    pub session_key: String,
    pub result: RestoreResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The result of one restore request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreReport {
    pub machine: String,
    /// False for a dry run (`atmux recovery restore` without `--apply`).
    pub applied: bool,
    pub outcomes: Vec<RestoreOutcome>,
}

/// Classifies every snapshot entry against the currently live sessions. Pure:
/// no config, no filesystem, no launching.
#[must_use]
pub(crate) fn plan(snapshot: &SessionSnapshot, live: &[Session]) -> Vec<PlannedEntry> {
    snapshot
        .sessions
        .iter()
        .map(|entry| {
            let disposition = if live
                .iter()
                .any(|session| session.session_key.as_deref() == Some(entry.session_key.as_str()))
            {
                Disposition::AlreadyLive
            } else if live.iter().any(|session| session.name == entry.name) {
                Disposition::NameTaken
            } else {
                Disposition::Missing
            };
            PlannedEntry {
                entry: entry.clone(),
                disposition,
            }
        })
        .collect()
}

/// Writes the snapshot atomically with `0600` perms, creating the parent
/// directory (`0700`) when missing. A temp file in the same directory is renamed
/// over the target so a reader never sees a half-written file.
pub(crate) fn write_atomic(path: &Path, snapshot: &SessionSnapshot) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| anyhow::anyhow!("snapshot path has no parent directory"))?;
    if !parent.exists() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))
            .with_context(|| format!("securing {}", parent.display()))?;
    }
    let body = serde_json::to_vec_pretty(snapshot).context("serializing session snapshot")?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| anyhow::anyhow!("snapshot path has no file name"))?;
    // Create the temp file ourselves with O_EXCL|O_NOFOLLOW at mode 0600, rather
    // than `fs::write` + chmod: the latter follows a symlink an attacker plants
    // at the predictable temp path (writing through it, then chmod'ing the
    // target 0600) and briefly exposes the file at the umask default before the
    // chmod lands. O_EXCL refuses a file that is already there and O_NOFOLLOW
    // refuses a symlink, so neither trick works; a fresh suffix per attempt
    // avoids colliding with our own leftover temp.
    let (temp, mut file) = loop {
        let suffix = next_temp_suffix();
        let temp = parent.join(format!(".{file_name}.{suffix:016x}.tmp"));
        match rustix::fs::open(
            &temp,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        ) {
            Ok(descriptor) => break (temp, File::from(descriptor)),
            // A name collision with our own leftover temp: try the next suffix.
            Err(rustix::io::Errno::EXIST) => {}
            Err(error) => {
                return Err(anyhow::Error::new(error))
                    .with_context(|| format!("creating {}", temp.display()));
            }
        }
    };
    let write_result = file
        .write_all(&body)
        .and_then(|()| file.sync_all())
        .with_context(|| format!("writing {}", temp.display()));
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    if let Err(error) =
        fs::rename(&temp, path).with_context(|| format!("replacing {}", path.display()))
    {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

/// A per-process-unique temp suffix. `O_EXCL` already makes a predictable name
/// safe; this only keeps our own concurrent or leftover temps from colliding.
fn next_temp_suffix() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let nanos = elapsed
        .as_secs()
        .wrapping_mul(1_000_000_000)
        .wrapping_add(u64::from(elapsed.subsec_nanos()));
    let pid = u64::from(std::process::id());
    nanos ^ (pid << 32) ^ COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// Reads and validates a snapshot. Refuses a symlink or a group/world-writable
/// file, mirroring the ownership checks the Quick Resume script path makes,
/// because restore acts on what it reads.
pub(crate) fn load(path: &Path) -> Result<SessionSnapshot> {
    let euid = geteuid().as_raw();
    let path_metadata =
        fs::symlink_metadata(path).with_context(|| format!("reading {}", path.display()))?;
    if path_metadata.file_type().is_symlink() {
        bail!("{} is a symlink; refusing to read it", path.display());
    }
    // Open without following symlinks and judge the file by the descriptor we
    // actually hold, not by the path: `fs::symlink_metadata` then `fs::read` is
    // a TOCTOU window an attacker can win by swapping a symlink in between. The
    // fstat + dev/ino recheck closes it, mirroring the Quick Resume script path
    // in `recovery.rs`.
    let descriptor = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .with_context(|| format!("opening {}", path.display()))?;
    let mut file = File::from(descriptor);
    let metadata = file
        .metadata()
        .with_context(|| format!("reading {}", path.display()))?;
    if !metadata.file_type().is_file() {
        bail!(
            "{} is not a regular file; refusing to read it",
            path.display()
        );
    }
    if metadata.uid() != euid {
        bail!(
            "{} is not owned by this user; refusing to read it",
            path.display()
        );
    }
    if metadata.mode() & 0o022 != 0 {
        bail!(
            "{} is group- or world-writable; refusing to read it",
            path.display()
        );
    }
    if path_metadata.dev() != metadata.dev() || path_metadata.ino() != metadata.ino() {
        bail!(
            "{} changed while it was being opened; refusing to read it",
            path.display()
        );
    }
    let mut body = Vec::new();
    file.read_to_end(&mut body)
        .with_context(|| format!("reading {}", path.display()))?;
    let snapshot: SessionSnapshot =
        serde_json::from_slice(&body).with_context(|| format!("parsing {}", path.display()))?;
    if snapshot.version != SNAPSHOT_SCHEMA_VERSION {
        bail!(
            "{} uses snapshot version {}, but this atmux writes version {}",
            path.display(),
            snapshot.version,
            SNAPSHOT_SCHEMA_VERSION
        );
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::symlink,
        sync::atomic::{AtomicU64, Ordering},
    };

    struct ScratchDir(PathBuf);

    impl ScratchDir {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let unique = format!(
                "atmux-snapshot-test-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            );
            let path = std::env::temp_dir().join(unique);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entry(session_key: &str, name: &str) -> SnapshotEntry {
        SnapshotEntry {
            session_key: session_key.to_owned(),
            name: name.to_owned(),
            directory: PathBuf::from("/home/u/project"),
            agent: "claude".to_owned(),
            profile: "max".to_owned(),
            mode_id: Some("opus".to_owned()),
            native_session_id: Some("0192f000-0000-7000-8000-000000000000".to_owned()),
            memory_max_bytes: Some(60_129_542_144),
            window_index: 0,
            pane_index: 0,
            description: None,
            output_activity: 1000,
        }
    }

    fn snapshot(entries: Vec<SnapshotEntry>) -> SessionSnapshot {
        SessionSnapshot {
            version: SNAPSHOT_SCHEMA_VERSION,
            machine: "tron".to_owned(),
            written_ms: 42,
            boot_id: "boot".to_owned(),
            sessions: entries,
        }
    }

    fn live_session(session_key: Option<&str>, name: &str) -> Session {
        let mut session = crate::control::test_session(name, "%1", "");
        session.session_key = session_key.map(ToOwned::to_owned);
        session.name = name.to_owned();
        session
    }

    #[test]
    fn write_then_load_round_trips() {
        let dir = ScratchDir::new();
        let path = dir.path().join("nested").join("sessions.json");
        let snapshot = snapshot(vec![entry("key-a", "alpha")]);
        write_atomic(&path, &snapshot).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(load(&path).unwrap(), snapshot);
    }

    #[test]
    fn write_replaces_a_prior_snapshot() {
        let dir = ScratchDir::new();
        let path = dir.path().join("sessions.json");
        write_atomic(&path, &snapshot(vec![entry("key-a", "alpha")])).unwrap();
        let second = snapshot(vec![entry("key-b", "beta")]);
        write_atomic(&path, &second).unwrap();
        assert_eq!(load(&path).unwrap(), second);
    }

    #[test]
    fn load_refuses_a_symlink() {
        let dir = ScratchDir::new();
        let real = dir.path().join("real.json");
        write_atomic(&real, &snapshot(vec![])).unwrap();
        let link = dir.path().join("link.json");
        symlink(&real, &link).unwrap();
        assert!(load(&link).unwrap_err().to_string().contains("symlink"));
    }

    #[test]
    fn load_refuses_a_world_writable_file() {
        let dir = ScratchDir::new();
        let path = dir.path().join("sessions.json");
        write_atomic(&path, &snapshot(vec![])).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).unwrap();
        assert!(load(&path).unwrap_err().to_string().contains("writable"));
    }

    #[test]
    fn load_rejects_an_unknown_version() {
        let dir = ScratchDir::new();
        let path = dir.path().join("sessions.json");
        let mut future = snapshot(vec![]);
        future.version = SNAPSHOT_SCHEMA_VERSION + 1;
        write_atomic(&path, &future).unwrap();
        assert!(load(&path).unwrap_err().to_string().contains("version"));
    }

    #[test]
    fn plan_classifies_live_name_and_missing() {
        let snapshot = snapshot(vec![
            entry("key-live", "live-by-key"),
            entry("key-name", "clashing-name"),
            entry("key-gone", "gone"),
        ]);
        let live = vec![
            live_session(Some("key-live"), "renamed-but-same-key"),
            live_session(Some("other-key"), "clashing-name"),
        ];
        let plan = plan(&snapshot, &live);
        assert_eq!(plan[0].disposition, Disposition::AlreadyLive);
        assert_eq!(plan[1].disposition, Disposition::NameTaken);
        assert_eq!(plan[2].disposition, Disposition::Missing);
    }
}
