use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    os::unix::{
        fs::{MetadataExt as _, PermissionsExt as _},
        process::CommandExt as _,
    },
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

use crate::{
    config::{
        AgentProfile, AgentResourcesConfig, ClaudeRelaunchPermissions, ProfileMode, StatusConfig,
    },
    old_sessions::{self, ResumeCandidate},
    status::{self, AgentKind, AgentStatus},
    systemd_scope::{self, PreparedScope},
};

static BUFFER_ID: AtomicU64 = AtomicU64::new(1);
static PANE_IDENTITY_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[cfg(target_os = "linux")]
#[path = "tmux_process.rs"]
mod linux_process;

thread_local! {
    static TMUX_SOCKET_OVERRIDE: RefCell<Option<String>> = const { RefCell::new(None) };
}

struct SocketOverrideRestore(Option<String>);

impl Drop for SocketOverrideRestore {
    fn drop(&mut self) {
        TMUX_SOCKET_OVERRIDE.with(|current| {
            *current.borrow_mut() = self.0.take();
        });
    }
}

const MODEL_MENU_TIMEOUT: Duration = Duration::from_secs(4);
const MODEL_MENU_POLL: Duration = Duration::from_millis(25);
/// How much pane text a model control reads. A tall pane pushes the harness's
/// confirmation far above the prompt, so this has to outrun the pane height.
const MENU_CAPTURE_LINES: usize = 120;
const CLAUDE_SKIP_PERMISSIONS_FLAG: &str = "--dangerously-skip-permissions";
const CLAUDE_PERMISSION_MODE_FLAG: &str = "--permission-mode";
const CLAUDE_BYPASS_PERMISSIONS_MODE: &str = "bypassPermissions";
/// Give interactive TUIs one input turn to finish decoding bracketed paste
/// before Enter arrives. Without this boundary Claude and Codex can consume
/// both terminal writes in one read and leave the pasted text unsubmitted.
const TEXT_PASTE_SUBMIT_SETTLE: Duration = Duration::from_millis(75);

/// One model the installed interactive harness exposes through its native
/// model picker. These ids are fixed atmux control values, never commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KnownModel {
    pub id: &'static str,
    pub label: &'static str,
}

/// Model state observed from the owning tmux pane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelObservation {
    pub version: Option<String>,
    pub current: Option<String>,
    pub effort: Option<String>,
    /// Whether the harness's session-scoped fast mode is on, when observable.
    pub fast: Option<bool>,
    /// Whether this pane's harness has refused `/fast` outright, so no fast
    /// mode can be switched on it however new the installed CLI is.
    pub fast_unavailable: bool,
    /// The opaque profile-scoped mode chosen by atmux, when available.
    pub mode: Option<String>,
}

/// The launch controls atmux itself recorded on a pane, independent of any
/// configured profile mode.
struct RecordedControls {
    model: String,
    effort: Option<String>,
    service_tier: Option<String>,
    fast: Option<bool>,
}

impl RecordedControls {
    /// Codex asks for its fast mode with a launch-time `service_tier`, so a
    /// recorded fast state is only reproducible when the recorded tier agrees.
    /// Claude's fast mode is session-only with no launch flag at all, so a
    /// Claude pane left fast is never reproducible.
    fn reproducible(&self) -> bool {
        match self.fast {
            Some(true) => self.service_tier.as_deref() == Some("fast"),
            Some(false) => self.service_tier.is_none(),
            None => true,
        }
    }

    /// Whether relaunching with `mode` reproduces exactly what this pane runs.
    fn reproduced_by(&self, mode: &ProfileMode) -> bool {
        mode.model == self.model
            && mode.effort == self.effort
            && mode.service_tier == self.service_tier
    }

    /// A synthetic mode describing the pane as it runs. Its id cannot collide
    /// with a configured mode id, which is a bare profile-name token.
    fn into_mode(self) -> ProfileMode {
        ProfileMode {
            id: format!("recorded:{}", self.model),
            label: None,
            model: self.model,
            effort: self.effort,
            service_tier: self.service_tier,
        }
    }
}

/// Marker error for a harness whose interactive picker no longer matches the
/// narrow versioned protocol atmux knows how to drive.
#[derive(Debug)]
pub struct UnsupportedModelControl(String);

impl std::fmt::Display for UnsupportedModelControl {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for UnsupportedModelControl {}

/// Marker error for a harness that answered `/fast` with a refusal: the account
/// or its organization forbids fast mode, so no retry on this pane can succeed.
#[derive(Debug)]
pub struct ClaudeFastUnavailable;

impl std::fmt::Display for ClaudeFastUnavailable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("fast mode is disabled for this account or organization")
    }
}

impl std::error::Error for ClaudeFastUnavailable {}

/// Marker error for a resume launcher which disappeared or stopped satisfying
/// the owner-local trust boundary before tmux could be invoked.
#[derive(Debug)]
pub(crate) struct ClaudeResumeUnavailable(pub(crate) String);

impl std::fmt::Display for ClaudeResumeUnavailable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ClaudeResumeUnavailable {}

const CLAUDE_MODELS: &[KnownModel] = &[
    KnownModel {
        id: "default",
        label: "Default",
    },
    KnownModel {
        id: "opus",
        label: "Opus",
    },
    KnownModel {
        id: "fable",
        label: "Fable",
    },
    KnownModel {
        id: "sonnet",
        label: "Sonnet",
    },
    KnownModel {
        id: "haiku",
        label: "Haiku",
    },
];

/// Codex's `/model` rows as of 0.172.0, followed by the rows older releases
/// still draw. Labels are the names Codex prints in its picker and status
/// footer, which is how a footer such as `GPT-6.1 Terra high` maps back to an
/// id. The order here is only a fallback for a pane whose picker cannot be
/// read; the walk itself matches the rendered row labels, so a vendor
/// reordering never moves the selection to a neighbouring model.
const CODEX_MODELS: &[KnownModel] = &[
    KnownModel {
        id: "gpt-6.2-sol",
        label: "GPT-6.2-Sol",
    },
    KnownModel {
        id: "gpt-6.2-astra",
        label: "GPT-6.2-Astra",
    },
    KnownModel {
        id: "gpt-6.1-terra",
        label: "GPT-6.1 Terra",
    },
    KnownModel {
        id: "gpt-6.1-sol",
        label: "GPT-6.1-Sol",
    },
    KnownModel {
        id: "gpt-6-astra",
        label: "GPT-6-Astra",
    },
    KnownModel {
        id: "gpt-6-sol",
        label: "GPT-6-Sol",
    },
    KnownModel {
        id: "gpt-6-luna",
        label: "GPT-6-Luna",
    },
    KnownModel {
        id: "gpt-5.6-sol",
        label: "GPT-5.6-Sol",
    },
    KnownModel {
        id: "gpt-5.6-terra",
        label: "GPT-5.6-Terra",
    },
    KnownModel {
        id: "gpt-5.6-luna",
        label: "GPT-5.6-Luna",
    },
    KnownModel {
        id: "gpt-daybreak-blue-latest",
        label: "Daybreak Blue",
    },
    KnownModel {
        id: "gpt-5.5",
        label: "GPT-5.5",
    },
    KnownModel {
        id: "gpt-5.4-mini",
        label: "GPT-5.4 Mini",
    },
    KnownModel {
        id: "gpt-5.3-codex-spark",
        label: "GPT-5.3 Codex Spark",
    },
];

/// Claude's `/effort` slider, in its displayed order.
const CLAUDE_EFFORTS: &[KnownModel] = &[
    KnownModel {
        id: "low",
        label: "Low",
    },
    KnownModel {
        id: "medium",
        label: "Medium",
    },
    KnownModel {
        id: "high",
        label: "High",
    },
    KnownModel {
        id: "xhigh",
        label: "Extra high",
    },
    KnownModel {
        id: "max",
        label: "Max",
    },
];

/// Codex's reasoning levels. The first four are rows of its `/model` picker;
/// `max` and `ultra` sit one page further in, behind "More reasoning…".
const CODEX_EFFORTS: &[KnownModel] = &[
    KnownModel {
        id: "low",
        label: "Low",
    },
    KnownModel {
        id: "medium",
        label: "Medium",
    },
    KnownModel {
        id: "high",
        label: "High",
    },
    KnownModel {
        id: "xhigh",
        label: "Extra high",
    },
    KnownModel {
        id: "max",
        label: "Max",
    },
    KnownModel {
        id: "ultra",
        label: "Ultra",
    },
];

/// The dashboard's own service process is kept in a tmux session on hosts so
/// it survives terminal disconnects. It is infrastructure rather than an
/// agent workspace, so never expose it as a controllable dashboard session.
pub(crate) const RESERVED_SERVICE_SESSION: &str = "atmux-web";

#[derive(Clone, Debug)]
pub struct Session {
    pub name: String,
    /// Optional short note set from the dashboard, stored as tmux session
    /// metadata so it lives and dies with the session itself.
    pub description: Option<String>,
    pub description_source: Option<String>,
    pub attached: bool,
    pub windows: u32,
    pub activity: u64,
    /// Last pane output (`#{window_activity}`). Unlike `activity`, which only
    /// moves on attached-client input, this also moves when an agent finishes
    /// a turn, a resumed CLI redraws, or keys arrive through `send-keys`.
    pub output_activity: u64,
    pub window_index: u32,
    pub pane_index: u32,
    pub pane_id: String,
    pub pane_pid: u32,
    /// Set-once owner-tmux pane generation used with pane id/pid to reject a
    /// stale/reused pane identity before filesystem mutations.
    pub(crate) pane_identity: String,
    /// Exact descendant CLI process, distinct from an intermediate tmux shell.
    pub(crate) agent_pid: Option<u32>,
    /// Approximate CLI process start in Unix milliseconds, used only to map
    /// this pane to its own agent-native session log.
    pub(crate) agent_started_ms: Option<u64>,
    pub path: PathBuf,
    pub command: String,
    /// A safe, abbreviated descriptor of the command tmux used to start this pane.
    pub launch_command: String,
    pub title: String,
    pub content: String,
    pub content_hash: u64,
    pub agent: AgentKind,
    /// Explicit or safely inferred Claude/Codex profile label.
    pub profile: String,
    /// Stable opaque saved-conversation lease persisted only in tmux metadata.
    pub(crate) resume_lease: Option<String>,
    /// Stable agent session identity (a lowercase `UUIDv7`) kept in the pane
    /// option `@atmux_session_key`. It survives respawns, relaunches, renames
    /// and resume elsewhere; pane ids and native conversation ids are only
    /// attributes of it. `None` only when tmux refused to store one.
    #[allow(clippy::struct_field_names)]
    pub(crate) session_key: Option<String>,
    /// Unique transient systemd scope containing this agent process generation.
    pub systemd_scope: Option<String>,
    /// Scope-level cgroup `MemoryMax`, in bytes.
    pub memory_max_bytes: Option<u64>,
    pub status: AgentStatus,
}

/// What [`Tmux::fit_detached_window`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaneFit {
    Resized,
    Unchanged,
    /// A terminal client is attached and owns the window size.
    Attached,
    /// The window holds more than one pane.
    Split,
}

impl PaneFit {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Resized => "resized",
            Self::Unchanged => "unchanged",
            Self::Attached => "attached",
            Self::Split => "split",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LivePaneIdentity {
    pub pane_id: String,
    pub pane_pid: u32,
    pub pane_identity: String,
    pub path: PathBuf,
}

/// Tab-separated fields emitted per pane by `sessions_with_capture`.
const PANE_FIELDS: usize = 26;

/// Longest dashboard session description, in characters.
pub(crate) const MAX_SESSION_DESCRIPTION_CHARS: usize = 120;
const DESCRIPTION_OPTION: &str = "@atmux_description";
const DESCRIPTION_SOURCE_OPTION: &str = "@atmux_description_source";

/// How [`Tmux::update_session_metadata`] changes a session's description.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DescriptionUpdate {
    Keep,
    Clear,
    Set(String),
}

#[derive(Clone, Debug)]
struct RawPane {
    name: String,
    description: String,
    description_source: String,
    session_key: String,
    attached: bool,
    windows: u32,
    activity: u64,
    output_activity: u64,
    window_index: u32,
    window_active: bool,
    pane_index: u32,
    pane_active: bool,
    pane_pid: u32,
    pane_identity: String,
    command: String,
    start_command: String,
    path: PathBuf,
    title: String,
    pane_id: String,
    status_override: String,
    model_override: String,
    agent_version: String,
    profile: String,
    resume_lease: String,
    systemd_scope: String,
    memory_max_bytes: String,
}

impl RawPane {
    fn score(&self) -> u8 {
        u8::from(self.window_active) * 2 + u8::from(self.pane_active)
    }
}

fn pane_rank(pane: &RawPane, agent: AgentKind) -> (bool, u8) {
    (agent != AgentKind::Other, pane.score())
}

#[derive(Clone, Debug, Default)]
pub struct Tmux;

/// One browser-exposed, fixed tmux key action.
///
/// Keeping this as an enum prevents request data from ever becoming a tmux
/// argument. Each variant maps to a single audited tmux key name below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneSpecialKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    TmuxPrefixTwice,
}

impl PaneSpecialKey {
    #[must_use]
    pub(crate) const fn wire_name(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
            Self::Enter => "enter",
            Self::TmuxPrefixTwice => "tmux_prefix_twice",
        }
    }
}

impl Tmux {
    /// Replaces this process with one exact command in a configured agent scope.
    ///
    /// This is the fail-closed bridge used by fixed boot/Quick Resume scripts:
    /// it loads the active configuration itself, requires an enabled memory
    /// policy, preflights the user scope, publishes metadata on the owning pane,
    /// and only then performs an argv-preserving `exec`.
    ///
    /// # Errors
    ///
    /// Returns an error for absent isolation, an unsafe/missing pane identity,
    /// failed scope preflight/metadata, or an empty/unexecutable command.
    pub fn scoped_exec(
        config_path: &Path,
        requested_memory_max_bytes: Option<u64>,
        recovery_service_memory_max_bytes: Option<u64>,
        command: Vec<String>,
    ) -> Result<()> {
        if command.is_empty() {
            bail!("scoped-exec requires a command after --");
        }
        if requested_memory_max_bytes.is_some() && recovery_service_memory_max_bytes.is_some() {
            bail!("scoped-exec worker and recovery service caps are mutually exclusive");
        }
        let (config, _) = crate::config::Config::load(Some(config_path))?;
        if config.agent_resources.memory_max_bytes.is_none() {
            bail!(
                "scoped-exec requires [agent_resources].memory_max_bytes; recovery is fail-closed"
            );
        }
        let pane_id = env::var("TMUX_PANE")
            .ok()
            .filter(|pane_id| valid_tmux_pane_id(pane_id))
            .context("scoped-exec requires a valid TMUX_PANE")?;
        let scope = if let Some(service_memory_max_bytes) = recovery_service_memory_max_bytes {
            systemd_scope::prepare_recovery_service(
                &config.agent_resources,
                service_memory_max_bytes,
                &pane_id,
            )?
        } else {
            systemd_scope::prepare_override(
                &config.agent_resources,
                requested_memory_max_bytes,
                &pane_id,
            )?
        };
        let command = crate::events::inject_command(
            command,
            config
                .events
                .as_ref()
                .is_some_and(|events| events.inject_hooks),
        )?;
        let invocation = scope.wrap(command)?;
        publish_scope_metadata(&pane_id, &scope)?;
        let (program, arguments) = invocation
            .split_first()
            .context("scoped-exec produced an empty command")?;
        let error = Command::new(program).args(arguments).exec();
        Err(error).with_context(|| format!("could not execute scoped agent through {program}"))
    }

    /// Probes configured agent cgroup support without touching tmux.
    ///
    /// The transient probe scope is bounded, immediately collected, and uses
    /// the same `MemoryMax` property as a real launch.
    ///
    /// # Errors
    ///
    /// Returns an error when isolation is configured but the systemd user
    /// manager, scope support, or `MemoryMax` property is unavailable.
    pub fn check_agent_resources(resources: &AgentResourcesConfig) -> Result<Option<u64>> {
        systemd_scope::prepare(resources, "doctor").map(|scope| scope.memory_max_bytes())
    }

    /// Reports the largest override this owner can advertise after clamping
    /// the configured policy to the current host and inherited cgroup limit.
    /// A real launch repeats the check to close the observation/use race.
    ///
    /// # Errors
    ///
    /// Returns an error when an override is configured but the effective
    /// cgroup-v2/host ceiling cannot be read safely.
    pub fn check_agent_memory_override_ceiling(
        resources: &AgentResourcesConfig,
    ) -> Result<Option<u64>> {
        systemd_scope::advertised_override_ceiling(resources)
    }

    /// Runs an integration probe against one explicit tmux socket without
    /// mutating process-global environment or the user's default server.
    ///
    /// This is public only so black-box integration tests can exercise the real
    /// tmux transport. Application requests never select a socket.
    #[doc(hidden)]
    pub fn with_socket_for_test<T>(socket: &str, action: impl FnOnce() -> Result<T>) -> Result<T> {
        if !valid_socket_name(socket) {
            bail!("invalid tmux test socket name");
        }
        let prior = TMUX_SOCKET_OVERRIDE.with(|current| current.replace(Some(socket.to_owned())));
        let _restore = SocketOverrideRestore(prior);
        action()
    }

    /// Verifies that a working tmux executable is available.
    ///
    /// # Errors
    ///
    /// Returns an error when tmux is missing or exits unsuccessfully.
    pub fn check() -> Result<()> {
        let output = bounded_output(tmux_command().arg("-V"))
            .context("tmux is required but was not found")?;
        check_output(&output, "tmux -V").map(|_| ())
    }

    /// Reads active-pane metadata and inferred agent state for every session.
    ///
    /// # Errors
    ///
    /// Returns an error when tmux session metadata cannot be queried.
    pub fn sessions(
        &self,
        previous_hashes: &HashMap<String, u64>,
        status_config: &StatusConfig,
    ) -> Result<Vec<Session>> {
        self.sessions_with_capture(previous_hashes, status_config, 36)
    }

    /// Reads session metadata while retaining the requested number of pane lines.
    ///
    /// # Errors
    ///
    /// Returns an error when tmux session metadata cannot be queried.
    #[allow(clippy::too_many_lines)] // One scan keeps pane metadata and process state coherent.
    pub fn sessions_with_capture(
        &self,
        previous_hashes: &HashMap<String, u64>,
        status_config: &StatusConfig,
        capture_lines: usize,
    ) -> Result<Vec<Session>> {
        // Field order is load bearing. A tab is the record separator, and a
        // pane title, cwd, or command can contain one, so every validated or
        // atmux-owned field is read before any free text and the unbounded
        // title stays last. See `parse_pane`.
        let format = [
            "#{pane_id}",
            "#{session_attached}",
            "#{session_windows}",
            "#{session_activity}",
            "#{window_activity}",
            "#{window_index}",
            "#{window_active}",
            "#{pane_index}",
            "#{pane_active}",
            "#{pane_pid}",
            "#{@atmux_status}",
            "#{@atmux_model}",
            "#{@atmux_agent_version}",
            "#{@atmux_profile}",
            "#{@atmux_resume_lease}",
            "#{@atmux_identity}",
            "#{@atmux_systemd_scope}",
            "#{@atmux_memory_max_bytes}",
            "#{@atmux_description}",
            "#{@atmux_description_source}",
            "#{@atmux_session_key}",
            "#{session_name}",
            "#{pane_current_command}",
            "#{pane_start_command}",
            "#{pane_current_path}",
            "#{pane_title}",
        ]
        .join("\t");
        let (raw_output, summary) = Self::run(["list-panes", "-a", "-F", &format])?;
        if !raw_output.status.success() && is_missing_server_output(&raw_output) {
            return Ok(Vec::new());
        }
        let output = check_output(&raw_output, &summary)?;
        let roots = output
            .lines()
            .filter_map(parse_pane)
            .filter(|pane| pane.name != RESERVED_SERVICE_SESSION)
            .map(|pane| pane.pane_pid)
            .collect::<Vec<_>>();
        let process_table = ProcessTable::load(&roots);
        let selected = select_session_panes(&output, &process_table);

        let mut sessions = Vec::with_capacity(selected.len());
        for (pane, detected_agent) in selected.into_values() {
            let content = self
                .capture(&pane.pane_id, capture_lines)
                .unwrap_or_default();
            // Claude's current launcher replaces `claude` with a versioned
            // executable name. If process inspection could not identify the
            // harness, the bounded pane banner remains an authoritative
            // fallback and makes existing sessions controllable too.
            let agent = if detected_agent == AgentKind::Other {
                status::detect_kind(&pane.command, &content)
            } else {
                detected_agent
            };
            let (agent_pid, agent_started_ms) = process_table
                .agent_process_under(pane.pane_pid, agent)
                .map_or((None, None), |(pid, started)| (Some(pid), started));
            remember_model_metadata(
                &pane.pane_id,
                agent,
                &content,
                &pane.model_override,
                &pane.agent_version,
            );
            let content_hash = hash(&content);
            let changed = previous_hashes
                .get(&pane.pane_id)
                .is_some_and(|previous| *previous != content_hash);
            let agent_status = status::classify(
                agent,
                &content,
                &pane.title,
                &pane.status_override,
                changed,
                status_config,
            );
            let pane_identity =
                ensure_pane_identity(&pane.pane_id, &pane.pane_identity).unwrap_or_default();
            let session_key = ensure_session_key(&pane.pane_id, &pane.session_key).ok();
            let (systemd_scope, memory_max_bytes) =
                scope_metadata(&pane.systemd_scope, &pane.memory_max_bytes);
            sessions.push(Session {
                name: pane.name,
                description: decode_session_description(&pane.description),
                description_source: match pane.description_source.as_str() {
                    "auto" | "user" => Some(pane.description_source),
                    _ => None,
                },
                attached: pane.attached,
                windows: pane.windows,
                activity: pane.activity,
                output_activity: pane.output_activity,
                window_index: pane.window_index,
                pane_index: pane.pane_index,
                pane_id: pane.pane_id,
                pane_pid: pane.pane_pid,
                pane_identity,
                agent_pid,
                agent_started_ms,
                path: pane.path,
                command: pane.command,
                launch_command: launch_command_label(&pane.start_command),
                title: pane.title,
                content,
                content_hash,
                agent,
                profile: agent_profile_label(&pane.start_command, &pane.profile, agent),
                session_key,
                resume_lease: valid_resume_lease(&pane.resume_lease)
                    .then(|| pane.resume_lease.clone()),
                systemd_scope,
                memory_max_bytes,
                status: agent_status,
            });
        }
        sessions.sort_by(|left, right| {
            right
                .status
                .eq(&AgentStatus::Waiting)
                .cmp(&left.status.eq(&AgentStatus::Waiting))
                .then_with(|| right.activity.cmp(&left.activity))
                .then_with(|| left.name.cmp(&right.name))
        });
        Ok(sessions)
    }

    /// Captures recent plain text from a tmux pane.
    ///
    /// # Errors
    ///
    /// Returns an error when the target pane does not exist or tmux cannot capture it.
    pub fn capture(&self, pane_id: &str, lines: usize) -> Result<String> {
        Self::output([
            "capture-pane",
            "-p",
            "-t",
            pane_id,
            "-S",
            &format!("-{}", lines.max(1)),
        ])
    }

    /// Reads the exact current identity and cwd for one owner-local pane. The
    /// id, tmux creation epoch, and shell pid together prevent a stale cached
    /// pane from authorizing a filesystem mutation after kill/reuse.
    ///
    /// # Errors
    ///
    /// Returns an error for a malformed pane id or an unexpected tmux failure.
    pub(crate) fn live_pane_identity(pane_id: &str) -> Result<Option<LivePaneIdentity>> {
        if !valid_tmux_pane_id(pane_id) {
            bail!("invalid tmux pane id");
        }
        let format = "#{pane_id}\t#{pane_pid}\t#{@atmux_identity}\t#{pane_current_path}";
        let (output, summary) = Self::run(["display-message", "-p", "-t", pane_id, format])?;
        if !output.status.success() {
            let stderr = output_stderr(&output);
            if is_missing_server_message(&stderr)
                || stderr.contains("can't find pane")
                || stderr.contains("can't find session")
                || stderr.contains("no such pane")
            {
                return Ok(None);
            }
            return check_output(&output, &summary).map(|_| None);
        }
        let value = check_output(&output, &summary)?;
        let mut fields = value.splitn(4, '\t');
        let (Some(observed_id), Some(pid), Some(identity), Some(path)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            bail!("tmux returned malformed live pane metadata");
        };
        if observed_id != pane_id
            || !valid_pane_identity(identity)
            || path.is_empty()
            || path.chars().any(char::is_control)
        {
            bail!("tmux returned unsafe live pane metadata");
        }
        Ok(Some(LivePaneIdentity {
            pane_id: observed_id.to_owned(),
            pane_pid: pid.parse().context("tmux returned an invalid pane pid")?,
            pane_identity: identity.to_owned(),
            path: PathBuf::from(path),
        }))
    }

    /// A minimal read for hook peer validation before the short client deadline.
    pub(crate) fn hook_pane_pid(pane_id: &str) -> Result<u32> {
        if !valid_tmux_pane_id(pane_id) {
            bail!("invalid hook pane");
        }
        let result = Self::output([
            "display-message",
            "-p",
            "-t",
            pane_id,
            "#{pane_id}\t#{pane_pid}",
        ])?;
        let (observed, pid) = result.split_once('\t').context("missing hook pane")?;
        if observed != pane_id {
            bail!("hook pane no longer exists");
        }
        pid.parse().context("invalid hook pane process")
    }

    /// Creates a detached session running the chosen agent profile.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid directory or a failed tmux launch.
    pub(crate) fn launch(
        name: &str,
        directory: &Path,
        profile: &AgentProfile,
        mode: Option<&ProfileMode>,
        // Consume the one-launch plan so a successful preflight cannot be
        // reused for another process generation.
        #[allow(clippy::needless_pass_by_value)] scope: PreparedScope,
    ) -> Result<()> {
        Self::launch_inner(name, directory, profile, mode, None, None, None, scope)
    }

    /// Creates a detached session that resumes one owner-revalidated native
    /// Claude or Codex conversation.
    ///
    /// # Errors
    ///
    /// Returns an error for a harness mismatch, an ambiguous configured resume
    /// selector, invalid server-derived resume data, or failed tmux launch.
    pub(crate) fn launch_resumed(
        name: &str,
        directory: &Path,
        profile: &AgentProfile,
        mode: Option<&ProfileMode>,
        resume: &ResumeCandidate,
        resume_lease: &str,
        scope: PreparedScope,
    ) -> Result<()> {
        if !valid_resume_lease(resume_lease) {
            bail!("saved-conversation lease is invalid");
        }
        Self::launch_inner(
            name,
            directory,
            profile,
            mode,
            Some(resume),
            Some(resume_lease),
            None,
            scope,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn launch_imported(
        name: &str,
        directory: &Path,
        profile: &AgentProfile,
        mode: Option<&ProfileMode>,
        resume: &ResumeCandidate,
        resume_lease: &str,
        session_key: &str,
        scope: PreparedScope,
    ) -> Result<()> {
        if !valid_resume_lease(resume_lease) || !valid_session_key(session_key) {
            bail!("invalid imported session identity");
        }
        Self::launch_inner(
            name,
            directory,
            profile,
            mode,
            Some(resume),
            Some(resume_lease),
            Some(session_key),
            scope,
        )
    }

    #[allow(clippy::needless_pass_by_value, clippy::too_many_arguments)] // One preflight per process generation.
    fn launch_inner(
        name: &str,
        directory: &Path,
        profile: &AgentProfile,
        mode: Option<&ProfileMode>,
        resume: Option<&ResumeCandidate>,
        resume_lease: Option<&str>,
        session_key: Option<&str>,
        scope: PreparedScope,
    ) -> Result<()> {
        if !command_available(&profile.command) {
            bail!(
                "agent command was not found or is not executable: {}",
                profile.command
            );
        }
        let invocation = Self::build_launch_invocation(profile, mode, resume)?;
        let invocation = scope.wrap(invocation)?;
        let shell_command = shell_words::join(invocation);
        let shell_command = escape_tmux_argument(&shell_command);
        let directory = directory
            .to_str()
            .with_context(|| format!("directory is not valid UTF-8: {}", directory.display()))?;
        let directory = escape_tmux_argument(directory);
        // Publish every durable claim on a harmless placeholder pane before
        // the native agent starts. If atmux exits mid-launch, restart recovery
        // can either see the lease or see no resumed conversation at all.
        let created = Self::output([
            "new-session",
            "-d",
            "-P",
            "-F",
            "#{session_id}\t#{pane_id}",
            "-s",
            name,
            "-c",
            &directory,
            "/bin/sleep 2147483647",
        ])?;
        let Some((session_id, pane_id)) = parse_tmux_created_target(&created) else {
            bail!("tmux did not return a valid identity for session {name}");
        };
        if let Err(error) = Self::output([
            "set-option",
            "-p",
            "-t",
            &pane_id,
            "@atmux_profile",
            &profile.name,
        ]) {
            let _ = Self::output(["kill-session", "-t", &session_id]);
            return Err(error);
        }
        if let Some(mode) = mode {
            for (key, value) in [
                ("@atmux_mode", Some(mode.id.as_str())),
                ("@atmux_model", Some(mode.model.as_str())),
                ("@atmux_effort", mode.effort.as_deref()),
                ("@atmux_service_tier", mode.service_tier.as_deref()),
            ] {
                let Some(value) = value else {
                    continue;
                };
                if let Err(error) = Self::output(["set-option", "-p", "-t", &pane_id, key, value]) {
                    let _ = Self::output(["kill-session", "-t", &session_id]);
                    return Err(error);
                }
            }
        }
        if let Some(key) = session_key
            && let Err(error) =
                Self::output(["set-option", "-p", "-t", &pane_id, SESSION_KEY_OPTION, key])
        {
            let _ = Self::output(["kill-session", "-t", &session_id]);
            return Err(error);
        }
        if let Some(lease) = resume_lease
            && let Err(error) = Self::output([
                "set-option",
                "-p",
                "-t",
                &pane_id,
                "@atmux_resume_lease",
                lease,
            ])
        {
            let _ = Self::output(["kill-session", "-t", &session_id]);
            return Err(error);
        }
        if let Err(error) = publish_scope_metadata(&pane_id, &scope) {
            let _ = Self::output(["kill-session", "-t", &session_id]);
            return Err(error);
        }
        reserve_spare_pty_slots();
        if let Err(error) = Self::output([
            "respawn-pane",
            "-k",
            "-t",
            &pane_id,
            "-c",
            &directory,
            &shell_command,
        ]) {
            let _ = Self::output(["kill-session", "-t", &session_id]);
            return Err(error);
        }
        if let Err(error) = Self::wait_until_session_is_stable(&session_id, name) {
            let _ = Self::output(["kill-session", "-t", &session_id]);
            return Err(error);
        }
        Ok(())
    }

    /// Checks the owner tmux server for one persistent saved-conversation lease.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid lease or an unexpected tmux failure.
    pub(crate) fn resume_lease_active(lease: &str) -> Result<bool> {
        if !valid_resume_lease(lease) {
            bail!("saved-conversation lease is invalid");
        }
        let (output, summary) = Self::run(["list-panes", "-a", "-F", "#{@atmux_resume_lease}"])?;
        if !output.status.success() && is_missing_server_output(&output) {
            return Ok(false);
        }
        Ok(check_output(&output, &summary)?
            .lines()
            .any(|active| active == lease))
    }

    fn build_launch_invocation(
        profile: &AgentProfile,
        mode: Option<&ProfileMode>,
        resume: Option<&ResumeCandidate>,
    ) -> Result<Vec<String>> {
        Self::build_invocation(profile, mode, resume)
    }

    fn build_invocation(
        profile: &AgentProfile,
        mode: Option<&ProfileMode>,
        resume: Option<&ResumeCandidate>,
    ) -> Result<Vec<String>> {
        let mut arguments = profile.args.clone();
        let claude_permissions = profile
            .harness
            .eq_ignore_ascii_case("claude")
            .then(|| profile.effective_claude_relaunch_permissions());
        let atmux_manages_claude_permissions =
            claude_permissions == Some(ClaudeRelaunchPermissions::AtmuxInjects);
        if let Some(mode) = mode {
            if !valid_model_id(&mode.model) {
                bail!("profile mode has an invalid model id");
            }
            let mode_arguments = match profile.harness.to_ascii_lowercase().as_str() {
                "claude" => {
                    if mode.service_tier.is_some() {
                        bail!("Claude profile modes cannot set a service tier");
                    }
                    let mut mode_arguments = vec!["--model".to_owned(), mode.model.clone()];
                    if let Some(effort) = &mode.effort {
                        if !valid_claude_effort(effort) {
                            bail!("Claude profile mode has unsupported effort");
                        }
                        mode_arguments.extend(["--effort".to_owned(), effort.clone()]);
                    }
                    mode_arguments
                }
                "codex" => {
                    let mut mode_arguments = vec!["--model".to_owned(), mode.model.clone()];
                    if let Some(effort) = &mode.effort {
                        if !valid_codex_effort(effort) {
                            bail!("profile mode has unsupported Codex effort");
                        }
                        mode_arguments.extend([
                            "-c".to_owned(),
                            format!("model_reasoning_effort=\"{effort}\""),
                        ]);
                    }
                    if let Some(tier) = &mode.service_tier {
                        if tier != "fast" {
                            bail!("profile mode has unsupported Codex service tier");
                        }
                        mode_arguments
                            .extend(["-c".to_owned(), format!("service_tier=\"{tier}\"")]);
                    }
                    mode_arguments
                }
                _ => bail!("profile harness does not support configured modes"),
            };
            if atmux_manages_claude_permissions {
                insert_before_option_terminator(&mut arguments, mode_arguments);
            } else {
                // Opaque launchers and non-Claude harnesses retain their
                // established ordering. Atmux-managed Claude arguments move
                // ahead of the native option terminator so they remain active.
                arguments.extend(mode_arguments);
            }
        }
        if let Some(resume) = resume {
            let harness = profile.harness.to_ascii_lowercase();
            if harness != resume.harness().as_str() {
                bail!("saved conversation does not match the selected profile harness");
            }
            let has_selector = match harness.as_str() {
                "claude" if claude_permissions == Some(ClaudeRelaunchPermissions::AtmuxInjects) => {
                    active_arguments(&arguments)
                        .iter()
                        .any(|arg| is_claude_resume_selector(arg))
                }
                "claude" => arguments.iter().any(|arg| is_claude_resume_selector(arg)),
                "codex" => arguments.iter().any(|arg| arg == "resume"),
                _ => true,
            };
            if has_selector {
                bail!("selected profile already defines a resume selector");
            }
            let resume_arguments = old_sessions::resume_arguments(resume)?;
            if atmux_manages_claude_permissions {
                insert_before_option_terminator(&mut arguments, resume_arguments);
            } else {
                arguments.extend(resume_arguments);
            }
        }
        if atmux_manages_claude_permissions {
            normalize_claude_permission_arguments(&mut arguments);
        }
        let mut invocation = vec!["env".to_owned()];
        invocation.extend(
            profile
                .env
                .iter()
                .map(|(key, value)| format!("{key}={value}")),
        );
        invocation.push(profile.command.clone());
        invocation.extend(arguments);
        Ok(invocation)
    }

    /// Replaces one stopped-or-waiting Claude process in place with the
    /// current `claude` launcher and its validated native conversation.
    ///
    /// The caller supplies only server-derived values.  In particular, this
    /// never replays a pane's raw start command: that command can pin an old
    /// versioned executable or contain custom environment and arguments.
    ///
    /// # Errors
    ///
    /// Returns an error when the current Claude launcher is unavailable, the
    /// server-derived values are malformed, or tmux rejects the respawn.
    #[allow(clippy::needless_pass_by_value)] // Enforce one preflight per process generation.
    pub(crate) fn resume_claude(
        pane_id: &str,
        directory: &Path,
        claude_program: &Path,
        config_dir: &Path,
        session_id: &str,
        // Consume the one-launch plan so a successful preflight cannot be
        // reused for another process generation.
        scope: PreparedScope,
        inject_hooks: bool,
    ) -> Result<()> {
        let claude_program = crate::config::revalidate_resume_claude_program(claude_program)
            .ok_or_else(|| {
                ClaudeResumeUnavailable(
                    "the current Claude launcher is unavailable on this machine".to_owned(),
                )
            })?;
        let directory = directory
            .to_str()
            .with_context(|| format!("directory is not valid UTF-8: {}", directory.display()))?;
        let invocation = claude_resume_invocation(&claude_program, config_dir, session_id)?;
        let invocation = crate::events::inject_command(invocation, inject_hooks)?;
        let invocation = scope.wrap(invocation)?;
        let command = escape_tmux_argument(&shell_words::join(invocation)).into_owned();
        let directory = escape_tmux_argument(directory);
        ensure_pane_can_respawn(pane_id)?;
        publish_scope_metadata(pane_id, &scope)?;
        reserve_spare_pty_slots();
        Self::output(respawn_pane_args(pane_id, &directory, &command))?;
        Ok(())
    }

    /// Replaces one exact idle native Claude/Codex process after its owner CLI
    /// changed. All launch values are server-resolved configuration and native
    /// log identity; the old pane start command is never replayed.
    #[allow(clippy::needless_pass_by_value)] // Enforce one preflight per process generation.
    #[allow(clippy::too_many_arguments)] // All values are independently revalidated owner state.
    pub(crate) fn resume_after_cli_update(
        pane_id: &str,
        directory: &Path,
        launcher: &Path,
        harness: crate::auto_update::Harness,
        profile: &AgentProfile,
        mode: &ProfileMode,
        target: &crate::transcript::NativeResumeTarget,
        // Consume the one-launch plan so a successful preflight cannot be
        // reused for another process generation.
        scope: PreparedScope,
    ) -> Result<()> {
        if !crate::auto_update::revalidate_launcher(harness, launcher) {
            bail!("the updated native launcher changed during maintenance preflight");
        }
        let expected_harness = harness.name();
        if !profile.harness.eq_ignore_ascii_case(expected_harness)
            || !(profile.command == expected_harness
                || Path::new(&profile.command).canonicalize().ok().as_deref() == Some(launcher))
        {
            bail!("pane profile is not provably bound to the updated native CLI");
        }
        let config_key = match harness {
            crate::auto_update::Harness::Claude => "CLAUDE_CONFIG_DIR",
            crate::auto_update::Harness::Codex => "CODEX_HOME",
        };
        let resume_args = crate::auto_update::resume_arguments(harness, &target.session_id)?;
        let configured = profile
            .env
            .get(config_key)
            .map(PathBuf::from)
            .and_then(|path| path.canonicalize().ok());
        if configured.as_deref() != target.config_dir.canonicalize().ok().as_deref() {
            bail!("pane profile no longer selects its exact native session store");
        }
        let has_selector = match harness {
            crate::auto_update::Harness::Claude => active_arguments(&profile.args)
                .iter()
                .any(|arg| is_claude_resume_selector(arg)),
            crate::auto_update::Harness::Codex => profile.args.iter().any(|arg| arg == "resume"),
        };
        if has_selector {
            bail!("pane profile already defines a native resume selector");
        }
        let mut exact_profile = profile.clone();
        exact_profile.command = launcher.to_string_lossy().into_owned();
        let invocation =
            build_native_relaunch_invocation(&exact_profile, mode, harness, resume_args)?;
        let invocation = scope.wrap(invocation)?;
        let command = escape_tmux_argument(&shell_words::join(invocation)).into_owned();
        let directory = directory
            .to_str()
            .with_context(|| format!("directory is not valid UTF-8: {}", directory.display()))?;
        let directory = escape_tmux_argument(directory);
        ensure_pane_can_respawn(pane_id)?;
        publish_scope_metadata(pane_id, &scope)?;
        reserve_spare_pty_slots();
        Self::output(respawn_pane_args(pane_id, &directory, &command))?;
        Ok(())
    }

    /// Switches the current tmux client to a session.
    ///
    /// # Errors
    ///
    /// Returns an error when no client or target session can be found.
    pub fn switch(&self, name: &str) -> Result<()> {
        Self::output(["switch-client", "-t", name]).map(|_| ())
    }

    /// Opens an interactive attachment to a session in a tmux popup.
    ///
    /// # Errors
    ///
    /// Returns an error outside tmux, for a malformed tmux environment, or when the popup fails.
    pub fn popup(&self, name: &str) -> Result<()> {
        let tmux_environment = env::var("TMUX").context("quick edit requires atmux inside tmux")?;
        let command = popup_attach_command(name, &tmux_environment)?;
        let title = format!(" atmux · {name} ");
        Self::output([
            "display-popup",
            "-E",
            "-w",
            "94%",
            "-h",
            "92%",
            "-T",
            &title,
            &command,
        ])
        .map(|_| ())
    }

    /// Attaches the process terminal to a tmux session until it detaches.
    ///
    /// # Errors
    ///
    /// Returns an error when tmux cannot attach or exits unsuccessfully.
    pub fn attach(name: &str) -> Result<()> {
        let status = tmux_command()
            .args(["attach-session", "-t", name])
            .status()
            .with_context(|| format!("failed to attach to tmux session {name}"))?;
        if !status.success() {
            bail!("tmux attach-session exited with {status}");
        }
        Ok(())
    }

    /// Kills one named tmux session.
    ///
    /// # Errors
    ///
    /// Returns an error when the session does not exist or tmux rejects the request.
    pub fn kill(&self, name: &str) -> Result<()> {
        Self::output(["kill-session", "-t", &format!("={name}")]).map(|_| ())
    }

    /// Kills the session that owns one pane. Session names can be changed from
    /// the dashboard, so a name read from the last refresh may already belong
    /// to a different session; the pane id cannot.
    ///
    /// # Errors
    ///
    /// Returns an error for a malformed pane id, a missing pane, or a tmux failure.
    pub fn kill_pane_session(&self, pane_id: &str) -> Result<()> {
        if !valid_tmux_pane_id(pane_id) {
            bail!("invalid tmux pane id");
        }
        Self::output(["kill-session", "-t", pane_id]).map(|_| ())
    }

    /// Checks every pane, including shells omitted from agent discovery.
    /// # Errors
    /// Rejects attached sessions, extra windows/panes or a vanished target.
    pub(crate) fn supervisor_close_allowed(pane_id: &str) -> Result<bool> {
        if !valid_tmux_pane_id(pane_id) {
            bail!("invalid tmux pane id");
        }
        let state = Self::output([
            "display-message",
            "-p",
            "-t",
            pane_id,
            "#{session_attached}:#{session_windows}:#{window_panes}",
        ])?;
        Ok(state.trim() == "0:1:1")
    }

    /// Renames and/or describes the session that owns one pane in a single
    /// tmux command list. tmux discards the rest of a list after a failed
    /// command, so a refused rename leaves the description untouched too.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid input, a duplicate name, or a tmux failure.
    pub fn update_session_metadata(
        &self,
        pane_id: &str,
        name: Option<&str>,
        description: &DescriptionUpdate,
    ) -> Result<()> {
        if !valid_tmux_pane_id(pane_id) {
            bail!("invalid tmux pane id");
        }
        if let Some(name) = name
            && (name.is_empty()
                || !name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')))
        {
            bail!("invalid tmux session name");
        }
        let description = match description {
            DescriptionUpdate::Set(text) if !valid_session_description(text) => {
                bail!("invalid session description")
            }
            DescriptionUpdate::Set(text) => {
                DescriptionUpdate::Set(encode_session_description(text))
            }
            other => other.clone(),
        };
        // `--` keeps a name such as `-dev` from being parsed as flags. Neither
        // a validated name nor base64url can contain tmux's `;` separator.
        let mut arguments: Vec<String> = Vec::new();
        if let Some(name) = name {
            arguments.extend(["rename-session", "-t", pane_id, "--", name].map(str::to_owned));
        }
        let value = match &description {
            DescriptionUpdate::Keep => None,
            DescriptionUpdate::Clear => Some(""),
            DescriptionUpdate::Set(value) => Some(value.as_str()),
        };
        if let Some(value) = value {
            if !arguments.is_empty() {
                arguments.push(";".into());
            }
            arguments.extend(
                [
                    "set-option",
                    "-t",
                    pane_id,
                    DESCRIPTION_OPTION,
                    value,
                    ";",
                    "set-option",
                    "-t",
                    pane_id,
                    DESCRIPTION_SOURCE_OPTION,
                    "user",
                ]
                .map(str::to_owned),
            );
        }
        if arguments.is_empty() {
            return Ok(());
        }
        let output = bounded_output(tmux_command().args(&arguments))?;
        check_output(&output, "tmux update session metadata").map(|_| ())
    }

    /// Atomically updates only automatic or unset metadata on the expected pane
    /// generation. A user clear counts as a user edit and stays cleared.
    pub(crate) fn apply_automatic_description(
        pane_id: &str,
        instance_id: &str,
        session_key: &str,
        description: &str,
    ) -> Result<()> {
        if !valid_tmux_pane_id(pane_id)
            || !valid_pane_identity(instance_id)
            || !valid_session_key(session_key)
            || !valid_session_description(description)
        {
            bail!("invalid automatic description target or text");
        }
        let condition = format!(
            "#{{&&:#{{&&:#{{==:#{{@atmux_identity}},{instance_id}}},#{{==:#{{@atmux_session_key}},{session_key}}}}},#{{||:#{{==:#{{@atmux_description_source}},auto}},#{{&&:#{{==:#{{@atmux_description_source}},}},#{{==:#{{@atmux_description}},}}}}}}}}"
        );
        let commands = format!(
            "set-option -t {pane_id} {DESCRIPTION_OPTION} {} ; set-option -t {pane_id} {DESCRIPTION_SOURCE_OPTION} auto",
            encode_session_description(description)
        );
        // -F evaluates a tmux format; it never runs a shell. All interpolated
        // values are validated pane identities or base64url text.
        Self::output(["if-shell", "-F", "-t", pane_id, &condition, &commands]).map(|_| ())
    }

    /// Pastes literal text into a pane and optionally submits it.
    ///
    /// # Errors
    ///
    /// Returns an error for oversized/NUL-containing input or a failed tmux operation.
    pub fn send_text(&self, pane_id: &str, text: &str, submit: bool) -> Result<()> {
        Self::send_text_checked(pane_id, text, submit, || Ok(()))
    }

    /// Sends text with a caller-supplied pane-generation check immediately
    /// before paste and again before submit.
    pub(crate) fn send_text_checked(
        pane_id: &str,
        text: &str,
        submit: bool,
        mut validate_target: impl FnMut() -> Result<()>,
    ) -> Result<()> {
        const MAX_INPUT_BYTES: usize = 64 * 1024;
        if text.len() > MAX_INPUT_BYTES {
            bail!("message exceeds the {MAX_INPUT_BYTES}-byte limit");
        }
        if text.contains('\0') {
            bail!("message cannot contain a NUL byte");
        }

        let buffer = format!(
            "atmux-{}-{}",
            std::process::id(),
            BUFFER_ID.fetch_add(1, Ordering::Relaxed)
        );
        let mut child = tmux_command()
            .args(["load-buffer", "-b", &buffer, "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("failed to run tmux load-buffer")?;
        let write_result = child
            .stdin
            .take()
            .context("tmux load-buffer stdin was unavailable")?
            .write_all(text.as_bytes())
            .context("failed to write message to tmux buffer");
        let output = child
            .wait_with_output()
            .context("failed to wait for tmux load-buffer")?;
        write_result?;
        check_output(&output, "tmux load-buffer")?;

        if let Err(error) = validate_target() {
            let _ = Self::output(["delete-buffer", "-b", &buffer]);
            return Err(error);
        }
        if let Err(error) = Self::output(paste_buffer_args(&buffer, pane_id)) {
            let _ = Self::output(["delete-buffer", "-b", &buffer]);
            return Err(error);
        }
        if submit {
            thread::sleep(TEXT_PASTE_SUBMIT_SETTLE);
            validate_target()?;
        }
        for key in submission_keys(submit) {
            Self::output(["send-keys", "-t", pane_id, key])?;
        }
        Ok(())
    }

    /// Reads the owner-local auto-compact claim persisted on a pane.
    ///
    /// Quiet lookup distinguishes a genuinely absent option from a failed
    /// tmux command; callers must not compact when this read fails.
    pub(crate) fn auto_compact_marker(pane_id: &str) -> Result<Option<String>> {
        let value = Self::output([
            "show-options",
            "-p",
            "-q",
            "-v",
            "-t",
            pane_id,
            crate::auto_compact::MARKER_OPTION,
        ])?;
        Ok((!value.is_empty()).then_some(value))
    }

    /// Persists an auto-compact claim before the literal command is sent.
    pub(crate) fn set_auto_compact_marker(pane_id: &str, marker: &str) -> Result<()> {
        if marker.len() > 160 || !marker.is_ascii() || marker.contains(['\n', '\r', '\0']) {
            bail!("auto-compact marker is malformed");
        }
        Self::output([
            "set-option",
            "-p",
            "-t",
            pane_id,
            crate::auto_compact::MARKER_OPTION,
            marker,
        ])
        .map(|_| ())
    }

    /// Clears the durable claim after the native log proves context reset.
    pub(crate) fn clear_auto_compact_marker(pane_id: &str) -> Result<()> {
        Self::output([
            "set-option",
            "-p",
            "-u",
            "-t",
            pane_id,
            crate::auto_compact::MARKER_OPTION,
        ])
        .map(|_| ())
    }

    /// Submits the fixed `/compact` text and Enter as one tmux client command
    /// list. Once its durable marker exists, any failure is delivery-ambiguous
    /// and the caller must retain the marker rather than retry.
    pub(crate) fn deliver_auto_compact(pane_id: &str) -> Result<()> {
        Self::output(auto_compact_delivery_args(pane_id)).map(|_| ())
    }

    pub(crate) fn cli_update_marker(pane_id: &str) -> Result<Option<String>> {
        let value = Self::output([
            "show-options",
            "-p",
            "-q",
            "-v",
            "-t",
            pane_id,
            crate::auto_update::PENDING_OPTION,
        ])?;
        Ok((!value.is_empty()).then_some(value))
    }

    pub(crate) fn set_cli_update_marker(pane_id: &str, marker: &str) -> Result<()> {
        if crate::auto_update::PendingMarker::parse(marker).is_none() {
            bail!("CLI update marker is malformed");
        }
        Self::output([
            "set-option",
            "-p",
            "-t",
            pane_id,
            crate::auto_update::PENDING_OPTION,
            marker,
        ])
        .map(|_| ())
    }

    pub(crate) fn clear_cli_update_marker(pane_id: &str) -> Result<()> {
        Self::output([
            "set-option",
            "-p",
            "-u",
            "-t",
            pane_id,
            crate::auto_update::PENDING_OPTION,
        ])
        .map(|_| ())
    }

    pub(crate) fn cli_update_service_tier(pane_id: &str) -> Result<Option<String>> {
        let value = Self::output([
            "show-options",
            "-p",
            "-q",
            "-v",
            "-t",
            pane_id,
            "@atmux_service_tier",
        ])?;
        Ok((!value.is_empty()).then_some(value))
    }

    /// Reads the durable sequence advanced before every atmux pane mutation.
    pub(crate) fn pane_mutation_sequence(pane_id: &str) -> Result<u64> {
        let value = Self::output([
            "show-options",
            "-p",
            "-q",
            "-v",
            "-t",
            pane_id,
            "@atmux_mutation_sequence",
        ])?;
        if value.is_empty() {
            return Ok(0);
        }
        value.parse().context("pane mutation sequence is malformed")
    }

    /// Advances the sequence before delivery. If atmux crashes after this
    /// write, pending maintenance plans are invalidated rather than replayed.
    pub(crate) fn advance_pane_mutation_sequence(pane_id: &str) -> Result<u64> {
        let next = Self::pane_mutation_sequence(pane_id)?
            .checked_add(1)
            .context("pane mutation sequence is exhausted")?;
        Self::output([
            "set-option",
            "-p",
            "-t",
            pane_id,
            "@atmux_mutation_sequence",
            &next.to_string(),
        ])?;
        Ok(next)
    }

    /// Submits the current agent composer without pasting additional text.
    ///
    /// Image-aware TUIs may need a moment after a paste to convert a local path
    /// into their native attachment object, so attachment delivery invokes this
    /// separately after that bounded settle interval.
    ///
    /// # Errors
    ///
    /// Returns an error when tmux cannot send Enter to the pane.
    pub fn submit(&self, pane_id: &str) -> Result<()> {
        Self::output(submit_args(pane_id)).map(|_| ())
    }

    /// Sends the standard agent-interrupt key to a pane.
    ///
    /// # Errors
    ///
    /// Returns an error when the pane does not exist or tmux rejects the key.
    pub fn interrupt(&self, pane_id: &str) -> Result<()> {
        Self::output(["send-keys", "-t", pane_id, "Escape"]).map(|_| ())
    }

    /// Sizes a detached pane's window to a browser viewport.
    ///
    /// tmux gives a window with no attached client its `default-size`
    /// (80x24), so a full-screen agent draws only 24 short rows and the raw
    /// view cannot show more. Only a single-pane window with no attached
    /// client is resized: a terminal client owns its own size, and resizing a
    /// split window would reflow panes the browser is not showing. The
    /// window's `window-size` option is unset again afterwards, so the next
    /// terminal that attaches takes over the size exactly as before.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid pane id or a failed tmux command.
    pub(crate) fn fit_detached_window(pane_id: &str, cols: u16, rows: u16) -> Result<PaneFit> {
        if !valid_tmux_pane_id(pane_id) {
            bail!("invalid tmux pane id");
        }
        let state = Self::output([
            "display-message",
            "-p",
            "-t",
            pane_id,
            "#{window_id}\t#{window_panes}\t#{session_attached}\t#{window_width}\t#{window_height}",
        ])?;
        let fields = state.trim_end().split('\t').collect::<Vec<_>>();
        let [window_id, panes, attached, width, height] = fields.as_slice() else {
            bail!("tmux returned an unexpected window description");
        };
        if !window_id
            .strip_prefix('@')
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
        {
            bail!("tmux returned an invalid window id");
        }
        if attached.parse::<u32>().map_or(true, |clients| clients > 0) {
            return Ok(PaneFit::Attached);
        }
        if panes.parse::<u32>().ok() != Some(1) {
            return Ok(PaneFit::Split);
        }
        if width.parse::<u16>().ok() == Some(cols) && height.parse::<u16>().ok() == Some(rows) {
            return Ok(PaneFit::Unchanged);
        }
        let (cols, rows) = (cols.to_string(), rows.to_string());
        Self::output(["resize-window", "-t", window_id, "-x", &cols, "-y", &rows])?;
        Self::output(["set-window-option", "-u", "-t", window_id, "window-size"])?;
        Ok(PaneFit::Resized)
    }

    /// Sends one fixed interactive key, or the existing fixed tmux-prefix
    /// sequence, to a pane.
    ///
    /// Request strings are converted to [`PaneSpecialKey`] before reaching
    /// this boundary, so no browser-controlled value can become a command or
    /// tmux key argument.
    pub(crate) fn send_special_key(&self, pane_id: &str, key: PaneSpecialKey) -> Result<()> {
        if key == PaneSpecialKey::TmuxPrefixTwice {
            return self.tmux_prefix_twice(pane_id);
        }
        Self::output(special_key_args(pane_id, key)).map(|_| ())
    }

    /// Sends the literal `Ctrl+B` key sequence twice to a pane.
    ///
    /// This is deliberately a fixed sequence rather than a generic browser
    /// controlled key-injection API.
    ///
    /// # Errors
    ///
    /// Returns an error when the pane does not exist or tmux rejects either key.
    pub fn tmux_prefix_twice(&self, pane_id: &str) -> Result<()> {
        Self::output(tmux_prefix_twice_args(pane_id)).map(|_| ())
    }

    /// Reports the running harness version and current model from the owning
    /// pane. An atmux-applied model is retained as a tmux pane option so an
    /// atmux web-process restart does not forget it.
    #[must_use]
    pub fn model_observation(
        &self,
        pane_id: &str,
        agent: AgentKind,
        content: &str,
    ) -> ModelObservation {
        let stored = Self::output(["show-options", "-p", "-v", "-t", pane_id, "@atmux_model"])
            .ok()
            .filter(|value| valid_model_id(value));
        let stored_version = Self::output([
            "show-options",
            "-p",
            "-v",
            "-t",
            pane_id,
            "@atmux_agent_version",
        ])
        .ok()
        .filter(|value| valid_version(value));
        let effort = Self::output(["show-options", "-p", "-v", "-t", pane_id, "@atmux_effort"])
            .ok()
            .filter(|value| valid_effort_id(value));
        let fast = Self::output(["show-options", "-p", "-v", "-t", pane_id, "@atmux_fast"])
            .ok()
            .and_then(|value| stored_fast(&value));
        let mode = Self::output(["show-options", "-p", "-v", "-t", pane_id, "@atmux_mode"])
            .ok()
            .filter(|value| valid_mode_id(value));
        let fast_refused = Self::output([
            "show-options",
            "-p",
            "-v",
            "-t",
            pane_id,
            "@atmux_fast_unavailable",
        ])
        .is_ok_and(|value| value == "1")
            || (agent == AgentKind::Claude && claude_fast_refused(content));
        let mut observation =
            observe_model(agent, content, stored.as_deref(), stored_version.as_deref());
        observation.effort = displayed_effort(agent, content).or(effort);
        observation.fast = displayed_fast(agent, content).or(fast);
        observation.fast_unavailable = fast_refused;
        observation.mode = mode;
        observation
    }

    /// Switches a running Claude or Codex TUI through its validated native
    /// model picker. No browser value is ever interpreted as shell text or a
    /// generic tmux key sequence.
    ///
    /// # Errors
    ///
    /// Returns an error when the pane disappears, its picker no longer matches
    /// the installed-version protocol, or tmux rejects a fixed operation.
    pub fn switch_model(
        &self,
        pane_id: &str,
        agent: AgentKind,
        version: &str,
        mode: &ProfileMode,
    ) -> Result<()> {
        self.apply_model(
            pane_id,
            agent,
            version,
            &mode.model,
            mode.effort.as_deref(),
            mode.service_tier.is_none(),
        )?;
        Self::output(["set-option", "-p", "-t", pane_id, "@atmux_mode", &mode.id])?;
        Ok(())
    }

    /// Switches only the model of a running TUI, leaving the reasoning effort
    /// and fast mode the harness already has.
    ///
    /// # Errors
    ///
    /// Returns an error when the model is not switchable by this installed
    /// version, the pane disappears, or tmux rejects a fixed operation.
    pub fn switch_model_choice(
        &self,
        pane_id: &str,
        agent: AgentKind,
        version: &str,
        model: &str,
    ) -> Result<()> {
        self.apply_model(pane_id, agent, version, model, None, true)?;
        Self::forget_recorded_mode(pane_id)
    }

    /// Switches only the reasoning effort of a running TUI, leaving its model
    /// and fast mode alone.
    ///
    /// # Errors
    ///
    /// Returns an error when the effort is not switchable by this installed
    /// version, the pane disappears, or the harness does not confirm.
    pub fn switch_effort(
        &self,
        pane_id: &str,
        agent: AgentKind,
        version: &str,
        effort: &str,
    ) -> Result<()> {
        if !known_efforts(agent, version)
            .iter()
            .any(|candidate| candidate.id == effort)
        {
            return Err(UnsupportedModelControl(format!(
                "{effort} effort is not switchable by {agent} {version}"
            ))
            .into());
        }
        match agent {
            AgentKind::Claude => self.switch_claude_effort(pane_id, effort)?,
            AgentKind::Codex => self.switch_codex_effort(pane_id, effort)?,
            AgentKind::Other => {
                return Err(UnsupportedModelControl(
                    "effort switching is available only for Claude and Codex panes".to_owned(),
                )
                .into());
            }
        }
        Self::output(["set-option", "-p", "-t", pane_id, "@atmux_effort", effort])?;
        Self::forget_recorded_mode(pane_id)
    }

    /// Turns the harness's session-scoped fast mode on or off, leaving the
    /// model and reasoning effort alone.
    ///
    /// # Errors
    ///
    /// Returns an error when the installed version has no verified fast-mode
    /// control, the account is not allowed fast mode, the pane disappears, or
    /// the harness does not confirm.
    pub fn switch_fast(
        &self,
        pane_id: &str,
        agent: AgentKind,
        version: &str,
        enabled: bool,
    ) -> Result<()> {
        if !fast_toggle_verified(agent, version) {
            return Err(UnsupportedModelControl(format!(
                "{agent} {version} has no verified session fast-mode control"
            ))
            .into());
        }
        match agent {
            AgentKind::Claude => {
                self.switch_claude_fast(pane_id, enabled)
                    .inspect_err(|error| {
                        // A refused `/fast` left the session as it was, so the pane
                        // records fast off and remembers that asking again is futile.
                        if error.is::<ClaudeFastUnavailable>() {
                            Self::record_fast_unavailable(pane_id);
                        }
                    })?;
            }
            AgentKind::Codex => self.switch_codex_fast(pane_id, enabled)?,
            AgentKind::Other => {
                return Err(UnsupportedModelControl(
                    "fast mode is available only for Claude and Codex panes".to_owned(),
                )
                .into());
            }
        }
        let stored = if enabled { "on" } else { "off" };
        Self::output(["set-option", "-p", "-t", pane_id, "@atmux_fast", stored])?;
        // Codex's fast mode is its service tier, which is also how a relaunch
        // asks for it. Claude's is session-only and has no launch flag, so
        // nothing durable is claimed for it here.
        if agent == AgentKind::Codex {
            if enabled {
                Self::output([
                    "set-option",
                    "-p",
                    "-t",
                    pane_id,
                    "@atmux_service_tier",
                    "fast",
                ])?;
            } else {
                Self::output([
                    "set-option",
                    "-p",
                    "-u",
                    "-t",
                    pane_id,
                    "@atmux_service_tier",
                ])?;
            }
        }
        Self::forget_recorded_mode(pane_id)
    }

    /// Remembers that this pane's harness refuses fast mode outright, so the
    /// dashboard stops offering a control that can only ever fail. The refusal
    /// also settles the pane's fast mode as off, since nothing was switched.
    /// Best effort: a pane that vanished mid-refusal has nothing to record on.
    fn record_fast_unavailable(pane_id: &str) {
        drop(Self::output([
            "set-option",
            "-p",
            "-t",
            pane_id,
            "@atmux_fast",
            "off",
        ]));
        drop(Self::output([
            "set-option",
            "-p",
            "-t",
            pane_id,
            "@atmux_fast_unavailable",
            "1",
        ]));
    }

    /// An independently applied model, effort, or fast change no longer proves
    /// which configured profile mode this pane is running.
    fn forget_recorded_mode(pane_id: &str) -> Result<()> {
        Self::output(["set-option", "-p", "-u", "-t", pane_id, "@atmux_mode"]).map(|_| ())
    }

    /// Re-derives which configured profile mode a pane runs once its controls
    /// were switched one at a time. The mode is recorded again only when the
    /// pane's own recorded controls reproduce one exactly, so a split switch
    /// leaves maintenance able to relaunch the pane as it is actually running.
    ///
    /// # Errors
    ///
    /// Returns an error when tmux rejects reading or writing the pane options.
    pub(crate) fn reconcile_recorded_mode(pane_id: &str, modes: &[ProfileMode]) -> Result<()> {
        let Some(recorded) = Self::recorded_pane_controls(pane_id)? else {
            return Self::forget_recorded_mode(pane_id);
        };
        match modes.iter().find(|mode| recorded.reproduced_by(mode)) {
            Some(mode) => {
                Self::output(["set-option", "-p", "-t", pane_id, "@atmux_mode", &mode.id])
                    .map(|_| ())
            }
            None => Self::forget_recorded_mode(pane_id),
        }
    }

    /// The launch state atmux recorded on a pane, as a mode a relaunch can use
    /// when no configured mode is recorded. Returns `None` when the recording
    /// is incomplete or describes a state no launch flag can reproduce.
    ///
    /// # Errors
    ///
    /// Returns an error when tmux rejects reading the pane options.
    pub(crate) fn recorded_pane_mode(pane_id: &str) -> Result<Option<ProfileMode>> {
        Ok(Self::recorded_pane_controls(pane_id)?.map(RecordedControls::into_mode))
    }

    fn recorded_pane_controls(pane_id: &str) -> Result<Option<RecordedControls>> {
        let read = |option: &str| -> Result<Option<String>> {
            let value = Self::output(["show-options", "-p", "-q", "-v", "-t", pane_id, option])?;
            Ok((!value.is_empty()).then_some(value))
        };
        let Some(model) = read("@atmux_model")?.filter(|value| valid_model_id(value)) else {
            return Ok(None);
        };
        let recorded = RecordedControls {
            model,
            effort: read("@atmux_effort")?.filter(|value| valid_effort_id(value)),
            service_tier: read("@atmux_service_tier")?.filter(|value| value == "fast"),
            fast: read("@atmux_fast")?.and_then(|value| stored_fast(&value)),
        };
        Ok(recorded.reproducible().then_some(recorded))
    }

    fn apply_model(
        &self,
        pane_id: &str,
        agent: AgentKind,
        version: &str,
        model: &str,
        effort: Option<&str>,
        session_scoped_tier: bool,
    ) -> Result<()> {
        if !valid_model_id(model)
            || !known_models(agent, version)
                .iter()
                .any(|candidate| candidate.id == model)
        {
            return Err(UnsupportedModelControl(format!(
                "{model} is not switchable by {agent} {version}"
            ))
            .into());
        }
        match agent {
            AgentKind::Claude if session_scoped_tier && effort.is_none_or(valid_claude_effort) => {
                self.switch_claude_model(pane_id, model)?;
                if let Some(effort) = effort {
                    self.switch_claude_effort(pane_id, effort)?;
                }
            }
            AgentKind::Codex
                if session_scoped_tier && effort.is_none_or(|effort| effort != "none") =>
            {
                self.switch_codex_model(pane_id, model, effort)?;
            }
            AgentKind::Claude | AgentKind::Codex => {
                return Err(UnsupportedModelControl(
                    "this profile mode is available only when launching a new session".to_owned(),
                )
                .into());
            }
            AgentKind::Other => {
                return Err(UnsupportedModelControl(
                    "model switching is available only for Claude and Codex panes".to_owned(),
                )
                .into());
            }
        }
        Self::output(["set-option", "-p", "-t", pane_id, "@atmux_model", model])?;
        if let Some(effort) = effort {
            Self::output(["set-option", "-p", "-t", pane_id, "@atmux_effort", effort])?;
        }
        Ok(())
    }

    fn switch_claude_model(&self, pane_id: &str, model: &str) -> Result<()> {
        self.send_text(pane_id, "/model", true)?;
        let aimed = wait_for_capture(pane_id, |content| {
            model_menu(content, "Select model", CLAUDE_MODELS)
        })
        .and_then(|menu| aim_model_menu(pane_id, "Select model", CLAUDE_MODELS, model, menu));
        if let Err(error) = aimed {
            Self::close_picker(pane_id);
            return Err(error);
        }
        // Claude's `s` action changes only this running session. Enter would
        // also rewrite the user's default for every future session.
        Self::output(["send-keys", "-t", pane_id, "s"])?;
        let confirmed = wait_for_capture(pane_id, |content| {
            claude_confirmation(content, model).then_some(())
        });
        if let Err(error) = confirmed {
            Self::close_picker(pane_id);
            return Err(UnsupportedModelControl(format!(
                "Claude did not confirm its session-only model change: {error:#}"
            ))
            .into());
        }
        Ok(())
    }

    /// Dismisses a picker a failed switch may have left open, so the pane goes
    /// back to its prompt instead of swallowing the user's next keystrokes.
    /// Esc on an already-closed prompt is harmless, so failure is ignored.
    fn close_picker(pane_id: &str) {
        drop(Self::output(["send-keys", "-t", pane_id, "Escape"]));
    }

    fn switch_claude_effort(&self, pane_id: &str, effort: &str) -> Result<()> {
        let target = claude_effort_index(effort)?;
        self.send_text(pane_id, "/effort", true)?;
        wait_for_capture(pane_id, |content| {
            content.contains("←/→ to adjust").then_some(())
        })?;
        for _ in 0..5 {
            Self::output(["send-keys", "-t", pane_id, "Left"])?;
        }
        for _ in 0..target {
            Self::output(["send-keys", "-t", pane_id, "Right"])?;
        }
        Self::output(["send-keys", "-t", pane_id, "Enter"])?;
        wait_for_capture(pane_id, |content| {
            content
                .to_ascii_lowercase()
                .contains(&format!("set effort level to {effort}"))
                .then_some(())
        })
        .map_err(|error| {
            UnsupportedModelControl(format!(
                "Claude did not confirm its effort change: {error:#}"
            ))
            .into()
        })
    }

    fn switch_codex_model(
        &self,
        pane_id: &str,
        model: &str,
        desired_effort: Option<&str>,
    ) -> Result<()> {
        let before = self
            .capture(pane_id, MENU_CAPTURE_LINES)
            .unwrap_or_default();
        let effort = desired_effort
            .map(str::to_owned)
            .or_else(|| codex_effort(&before));
        self.send_text(pane_id, "/model", true)?;
        let aimed = (|| {
            let heading = "Select Model and Effort";
            let menu = wait_for_capture(pane_id, |content| {
                model_menu(content, heading, CODEX_MODELS)
            })?;
            aim_model_menu(pane_id, heading, CODEX_MODELS, model, menu)?;
            Self::output(["send-keys", "-t", pane_id, "Enter"])?;
            Self::commit_codex_reasoning(pane_id, effort.as_deref())
        })();
        if let Err(error) = aimed {
            Self::close_picker(pane_id);
            return Err(error);
        }
        let confirmed = wait_for_capture(pane_id, |content| {
            codex_confirmation(content, model).then_some(())
        });
        if let Err(error) = confirmed {
            Self::close_picker(pane_id);
            return Err(UnsupportedModelControl(format!(
                "Codex did not confirm its model change: {error:#}"
            ))
            .into());
        }
        Ok(())
    }

    /// Codex reaches its reasoning levels only through `/model`. Confirming the
    /// already-highlighted row keeps the running model, so the second page of
    /// the same picker changes the effort on its own.
    fn switch_codex_effort(&self, pane_id: &str, effort: &str) -> Result<()> {
        self.send_text(pane_id, "/model", true)?;
        wait_for_capture(pane_id, |content| {
            content.contains("Select Model and Effort").then_some(())
        })?;
        Self::output(["send-keys", "-t", pane_id, "Enter"])?;
        if let Err(error) = Self::commit_codex_reasoning(pane_id, Some(effort)) {
            Self::close_picker(pane_id);
            return Err(error);
        }
        wait_for_capture(pane_id, |content| {
            (codex_effort(content).as_deref() == Some(effort)).then_some(())
        })
        .map_err(|error| {
            UnsupportedModelControl(format!(
                "Codex did not confirm its effort change: {error:#}"
            ))
            .into()
        })
    }

    /// Settles Codex's reasoning page on `effort` and commits it.
    ///
    /// From 0.172.0 the page ends `enter default · s session`: Enter rewrites
    /// the default in the user's `config.toml` for every future session, and
    /// `s` changes only the running one. Older pages offer Enter alone.
    /// `max` and `ultra` are one page further in, behind "More reasoning…".
    fn commit_codex_reasoning(pane_id: &str, effort: Option<&str>) -> Result<()> {
        let (menu, mut session_key) = wait_for_capture(pane_id, |content| {
            reason_menu_selection(content, effort).map(|menu| (menu, offers_session_key(content)))
        })?;
        match menu {
            ReasonMenu::KeepDefault => {}
            ReasonMenu::Move { current, target } => {
                move_menu_selection(pane_id, current, target)?;
            }
            ReasonMenu::Advanced { current, more } => {
                move_menu_selection(pane_id, current, more)?;
                Self::output(["send-keys", "-t", pane_id, "Enter"])?;
                let wanted = effort.unwrap_or_default();
                let (found, key) = wait_for_capture(pane_id, |content| {
                    advanced_reason_selection(content, wanted)
                        .map(|found| (found, offers_session_key(content)))
                })?;
                let AdvancedReason::Move { current, target } = found else {
                    return Err(UnsupportedModelControl(format!(
                        "this model does not offer {wanted} reasoning"
                    ))
                    .into());
                };
                move_menu_selection(pane_id, current, target)?;
                session_key = key;
            }
        }
        let key = if session_key { "s" } else { "Enter" };
        Self::output(["send-keys", "-t", pane_id, key]).map(drop)
    }

    /// Claude's `/fast` accepts an explicit `on`/`off` argument, so the desired
    /// state is stated rather than toggled blind.
    ///
    /// Only the settled `Fast mode ON`/`Fast mode OFF` line counts as done: the
    /// in-flight `Turning fast mode off…` notice names the same words while the
    /// change may still be abandoned, and an account whose organization forbids
    /// fast mode answers with a refusal that changes nothing at all. Reporting
    /// either as success recorded a fast mode the session never had.
    fn switch_claude_fast(&self, pane_id: &str, enabled: bool) -> Result<()> {
        let command = if enabled { "/fast on" } else { "/fast off" };
        self.send_text(pane_id, command, true)?;
        let settled = wait_for_capture(pane_id, |content| {
            let answered = output_after_command(content, command);
            if claude_fast_refused(answered) {
                return Some(Err(ClaudeFastUnavailable));
            }
            (claude_fast(answered) == Some(enabled)).then_some(Ok(()))
        })
        .map_err(|error| -> anyhow::Error {
            UnsupportedModelControl(format!(
                "Claude did not confirm its fast-mode change: {error:#}"
            ))
            .into()
        })?;
        settled.map_err(Into::into)
    }

    /// Codex's `/fast` takes no argument and flips the session service tier, so
    /// the pane's visible state decides whether it is sent at all.
    fn switch_codex_fast(&self, pane_id: &str, enabled: bool) -> Result<()> {
        let before = self.capture(pane_id, 80).unwrap_or_default();
        let current = codex_fast(&before).ok_or_else(|| {
            UnsupportedModelControl("Codex's fast mode is not visible in this pane".to_owned())
        })?;
        if current == enabled {
            return Ok(());
        }
        self.send_text(pane_id, "/fast", true)?;
        let confirmation = if enabled {
            "service tier set to priority"
        } else {
            "service tier set to default"
        };
        wait_for_capture(pane_id, |content| {
            content
                .to_ascii_lowercase()
                .contains(confirmation)
                .then_some(())
        })
        .map_err(|error| {
            UnsupportedModelControl(format!(
                "Codex did not confirm its fast-mode change: {error:#}"
            ))
            .into()
        })
    }

    #[must_use]
    pub fn inside_tmux() -> bool {
        env::var_os("TMUX").is_some()
    }

    #[must_use]
    pub fn current_session(&self) -> Option<String> {
        let pane = env::var("TMUX_PANE").ok()?;
        Self::output(["display-message", "-p", "-t", &pane, "#{session_name}"])
            .ok()
            .map(|value| value.trim().to_owned())
    }

    fn wait_until_session_is_stable(target: &str, name: &str) -> Result<()> {
        const POLL_INTERVAL: Duration = Duration::from_millis(10);
        const STABLE_FOR: Duration = Duration::from_millis(150);
        const TIMEOUT: Duration = Duration::from_secs(1);

        let deadline = Instant::now() + TIMEOUT;
        let mut present_since = None;
        loop {
            if Self::session_target_exists(target)? {
                let present_since = *present_since.get_or_insert_with(Instant::now);
                if present_since.elapsed() >= STABLE_FOR {
                    return Ok(());
                }
            } else {
                bail!("tmux session {name} exited before it became ready");
            }
            if Instant::now() >= deadline {
                bail!("tmux session {name} exited before it became ready");
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    fn session_target_exists(target: &str) -> Result<bool> {
        let (output, summary) = Self::run(["has-session", "-t", target])?;
        if output.status.success() {
            return Ok(true);
        }
        if is_missing_session_output(&output) {
            return Ok(false);
        }
        check_output(&output, &summary).map(|_| false)
    }

    fn run<const N: usize>(args: [&str; N]) -> Result<(Output, String)> {
        let summary = format!("tmux {}", args.join(" "));
        let output = bounded_output(tmux_command().args(args))
            .with_context(|| format!("failed to run {summary}"))?;
        Ok((output, summary))
    }

    pub(crate) fn output<const N: usize>(args: [&str; N]) -> Result<String> {
        let (output, summary) = Self::run(args)?;
        check_output(&output, &summary)
    }
}

/// Models whose picker layout atmux has verified for this installed harness
/// version. Unknown versions intentionally return no controls.
#[must_use]
pub fn known_models(agent: AgentKind, version: &str) -> &'static [KnownModel] {
    match agent {
        AgentKind::Claude if claude_picker_verified(version) => CLAUDE_MODELS,
        AgentKind::Codex if codex_picker_verified(version) => CODEX_MODELS,
        AgentKind::Claude | AgentKind::Codex | AgentKind::Other => &[],
    }
}

/// Reasoning levels this installed harness version can be switched to on its
/// own. Unknown versions intentionally return no controls.
#[must_use]
pub fn known_efforts(agent: AgentKind, version: &str) -> &'static [KnownModel] {
    match agent {
        AgentKind::Claude if claude_picker_verified(version) => CLAUDE_EFFORTS,
        AgentKind::Codex if codex_picker_verified(version) => CODEX_EFFORTS,
        AgentKind::Claude | AgentKind::Codex | AgentKind::Other => &[],
    }
}

/// Whether the installed harness exposes a session-scoped fast mode atmux has
/// verified. Claude answers `/fast on|off` from 2.1.261; Codex's argument-free
/// `/fast` flips its service tier between default and priority from 0.153.4.
#[must_use]
pub fn fast_toggle_verified(agent: AgentKind, version: &str) -> bool {
    let mut parts = version.split('.');
    match (
        agent,
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) {
        (AgentKind::Claude, Some("2"), Some("1"), Some(patch), None) => {
            patch.parse::<u32>().is_ok_and(|patch| patch >= 261)
        }
        (AgentKind::Codex, Some("0"), Some(minor), Some(patch), None) => {
            match (minor.parse::<u32>(), patch.parse::<u32>()) {
                (Ok(minor), Ok(patch)) => (minor, patch) >= (153, 4),
                _ => false,
            }
        }
        _ => false,
    }
}

/// Claude has kept one `/model` picker protocol across the 2.1 line since
/// 2.1.224, so every later 2.1 patch keeps the verified controls. Pinning
/// single patch releases silently disabled switching on each CLI update.
fn claude_picker_verified(version: &str) -> bool {
    let mut parts = version.split('.');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("2"), Some("1"), Some(patch), None) => {
            patch.parse::<u32>().is_ok_and(|patch| patch >= 224)
        }
        _ => false,
    }
}

/// Codex has kept one `/model` picker protocol across the 0.x line since
/// 0.146.1, so every later 0.x release keeps the verified controls. Pinning
/// single releases silently disabled switching on each CLI update.
fn codex_picker_verified(version: &str) -> bool {
    let mut parts = version.split('.');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("0"), Some(minor), Some(patch), None) => {
            match (minor.parse::<u32>(), patch.parse::<u32>()) {
                (Ok(minor), Ok(patch)) => (minor, patch) >= (146, 1),
                _ => false,
            }
        }
        _ => false,
    }
}

/// Model ids stay data-only even before they are checked against one pane's
/// owner-reported allowlist.
#[must_use]
pub fn valid_model_id(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 80
        && model
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b':'))
}

fn valid_mode_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_codex_effort(effort: &str) -> bool {
    matches!(
        effort,
        "none" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra"
    )
}

pub(crate) fn valid_claude_effort(effort: &str) -> bool {
    matches!(effort, "low" | "medium" | "high" | "xhigh" | "max")
}

fn active_arguments(arguments: &[String]) -> &[String] {
    &arguments[..arguments
        .iter()
        .position(|argument| argument == "--")
        .unwrap_or(arguments.len())]
}

fn insert_before_option_terminator(
    arguments: &mut Vec<String>,
    inserted: impl IntoIterator<Item = String>,
) {
    let index = arguments
        .iter()
        .position(|argument| argument == "--")
        .unwrap_or(arguments.len());
    arguments.splice(index..index, inserted);
}

fn is_claude_resume_selector(argument: &str) -> bool {
    matches!(argument, "--resume" | "-r" | "--continue" | "-c") || argument.starts_with("--resume=")
}

/// Normalizes atmux-owned Claude permission arguments for both fresh and
/// reconstructed launches. One dangerous flag and one explicit bypass mode
/// are required because a profile setting such as `defaultMode = "auto"` may
/// otherwise override the flag in current Claude releases. Same-looking values
/// after `--` remain literal data.
fn normalize_claude_permission_arguments(arguments: &mut Vec<String>) {
    let mut index = 0;
    let mut saw_skip = false;
    while index < arguments.len() && arguments[index] != "--" {
        if arguments[index] == CLAUDE_SKIP_PERMISSIONS_FLAG {
            if saw_skip {
                arguments.remove(index);
            } else {
                saw_skip = true;
                index += 1;
            }
            continue;
        }
        if arguments[index] == CLAUDE_PERMISSION_MODE_FLAG {
            arguments.remove(index);
            if index < arguments.len()
                && arguments[index] != "--"
                && !arguments[index].starts_with('-')
            {
                arguments.remove(index);
            }
            continue;
        }
        if arguments[index].starts_with("--permission-mode=") {
            arguments.remove(index);
            continue;
        }
        index += 1;
    }
    if !saw_skip {
        insert_before_option_terminator(arguments, [CLAUDE_SKIP_PERMISSIONS_FLAG.to_owned()]);
    }
    let skip = active_arguments(arguments)
        .iter()
        .position(|argument| argument == CLAUDE_SKIP_PERMISSIONS_FLAG)
        .expect("the normalized Claude permission flag disappeared");
    arguments.insert(skip + 1, CLAUDE_PERMISSION_MODE_FLAG.to_owned());
    arguments.insert(skip + 2, CLAUDE_BYPASS_PERMISSIONS_MODE.to_owned());
}

fn append_native_resume_arguments(
    invocation: &mut Vec<String>,
    argument_start: usize,
    is_claude: bool,
    resume_arguments: Vec<String>,
) {
    if !is_claude {
        invocation.extend(resume_arguments);
        return;
    }
    let mut arguments = invocation.split_off(argument_start);
    insert_before_option_terminator(&mut arguments, resume_arguments);
    normalize_claude_permission_arguments(&mut arguments);
    invocation.extend(arguments);
}

fn build_native_relaunch_invocation(
    exact_profile: &AgentProfile,
    mode: &ProfileMode,
    harness: crate::auto_update::Harness,
    resume_arguments: Vec<String>,
) -> Result<Vec<String>> {
    let mut exact_profile = exact_profile.clone();
    if harness == crate::auto_update::Harness::Claude {
        // Maintenance always replaces a pane with the validated native
        // executable, even when the original saved-launch profile delegated
        // permission handling to an opaque wrapper.
        exact_profile.claude_relaunch_permissions = Some(ClaudeRelaunchPermissions::AtmuxInjects);
    }
    let mut invocation = Tmux::build_invocation(&exact_profile, Some(mode), None)?;
    let argument_start = 2 + exact_profile.env.len();
    append_native_resume_arguments(
        &mut invocation,
        argument_start,
        harness == crate::auto_update::Harness::Claude,
        resume_arguments,
    );
    Ok(invocation)
}

fn claude_resume_invocation(
    claude_program: &Path,
    config_dir: &Path,
    session_id: &str,
) -> Result<Vec<String>> {
    if !valid_claude_resume_session_id(session_id) {
        bail!("the Claude session id is invalid");
    }
    let config_dir = config_dir.to_str().with_context(|| {
        format!(
            "Claude configuration directory is not valid UTF-8: {}",
            config_dir.display()
        )
    })?;
    if config_dir.is_empty() {
        bail!("the Claude configuration directory is empty");
    }
    let claude_program = claude_program.to_str().with_context(|| {
        format!(
            "Claude launcher path is not valid UTF-8: {}",
            claude_program.display()
        )
    })?;
    if !claude_program.starts_with('/') {
        bail!("the Claude launcher path is not absolute");
    }
    Ok(vec![
        "env".to_owned(),
        format!("CLAUDE_CONFIG_DIR={config_dir}"),
        claude_program.to_owned(),
        CLAUDE_SKIP_PERMISSIONS_FLAG.to_owned(),
        CLAUDE_PERMISSION_MODE_FLAG.to_owned(),
        CLAUDE_BYPASS_PERMISSIONS_MODE.to_owned(),
        "--resume".to_owned(),
        session_id.to_owned(),
    ])
}

#[cfg(test)]
fn claude_resume_command(
    claude_program: &Path,
    config_dir: &Path,
    session_id: &str,
) -> Result<String> {
    claude_resume_invocation(claude_program, config_dir, session_id).map(shell_words::join)
}

fn valid_claude_resume_session_id(value: &str) -> bool {
    // Canonical UUID layout: hex everywhere but the four dash positions. This
    // rejects an id beginning with `-`, which would otherwise be appended as a
    // bare positional after `--resume` and parsed as a flag by the agent CLI.
    value.len() == 36
        && value.as_bytes().iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn valid_effort_id(effort: &str) -> bool {
    valid_codex_effort(effort) || valid_claude_effort(effort) || effort == "ultracode"
}

fn stored_fast(value: &str) -> Option<bool> {
    match value {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

fn observe_model(
    agent: AgentKind,
    content: &str,
    stored: Option<&str>,
    stored_version: Option<&str>,
) -> ModelObservation {
    let version = agent_version(agent, content).or_else(|| stored_version.map(str::to_owned));
    let current = switched_model(agent, content)
        .or_else(|| stored.map(str::to_owned))
        .or_else(|| displayed_model(agent, content));
    ModelObservation {
        version,
        current,
        ..ModelObservation::default()
    }
}

fn remember_model_metadata(
    pane_id: &str,
    agent: AgentKind,
    content: &str,
    stored_model: &str,
    stored_version: &str,
) {
    if let Some(version) = agent_version(agent, content)
        && version != stored_version
    {
        let _ = Tmux::output([
            "set-option",
            "-p",
            "-t",
            pane_id,
            "@atmux_agent_version",
            &version,
        ]);
    }
    let confirmed = switched_model(agent, content);
    if let Some(current) = confirmed.or_else(|| {
        stored_model
            .is_empty()
            .then(|| displayed_model(agent, content))
            .flatten()
    }) && current != stored_model
    {
        let _ = Tmux::output(["set-option", "-p", "-t", pane_id, "@atmux_model", &current]);
    }
}

fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 24
        && version
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
}

fn agent_version(agent: AgentKind, content: &str) -> Option<String> {
    let marker = match agent {
        AgentKind::Claude => "Claude Code v",
        AgentKind::Codex => "OpenAI Codex (v",
        AgentKind::Other => return None,
    };
    content.lines().find_map(|line| {
        let (_, tail) = line.split_once(marker)?;
        let version = tail
            .chars()
            .take_while(|character| character.is_ascii_digit() || *character == '.')
            .collect::<String>();
        (!version.is_empty()).then_some(version)
    })
}

fn switched_model(agent: AgentKind, content: &str) -> Option<String> {
    content.lines().rev().find_map(|line| match agent {
        AgentKind::Claude if line.contains("Set model to ") => canonical_claude_model(line),
        AgentKind::Codex => line
            .split_once("Model changed to ")
            .and_then(|(_, tail)| tail.split_whitespace().next())
            .filter(|model| valid_model_id(model))
            .map(str::to_owned),
        AgentKind::Claude | AgentKind::Other => None,
    })
}

fn displayed_model(agent: AgentKind, content: &str) -> Option<String> {
    match agent {
        AgentKind::Claude => content
            .lines()
            .find_map(|line| {
                (line.contains(" with ") || line.contains("model:"))
                    .then(|| canonical_claude_model(line))
                    .flatten()
            })
            .or_else(|| claude_banner_model(content)),
        AgentKind::Codex => content.lines().rev().find_map(|line| {
            let trimmed = line.trim_start_matches([' ', '│', '›', '╰', '╭']);
            if let Some((_, tail)) = trimmed.split_once("model:") {
                let candidate = tail.split_whitespace().next()?;
                return valid_model_id(candidate).then(|| candidate.to_owned());
            }
            codex_status_model(trimmed)
        }),
        AgentKind::Other => None,
    }
}

/// Claude 2.1.331 drops the `with <effort> effort` words from its banner when
/// the effort is the default, leaving `Fable 5.2 · Claude Team` on the line
/// under the version. That line is the model whichever way it is phrased.
fn claude_banner_model(content: &str) -> Option<String> {
    let mut lines = content.lines();
    lines.find(|line| line.contains("Claude Code v"))?;
    canonical_claude_model(lines.next()?)
}

/// The model a Codex status footer names. Older releases print the id itself
/// (`gpt-5.6-sol xhigh · ~/dir`); 0.172.0 prints the picker's display name
/// (`GPT-6.1 Terra high · ~/dir`), which can contain a space, so the known
/// labels are tried first and the longest one wins.
fn codex_status_model(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let named = CODEX_MODELS
        .iter()
        .filter(|model| {
            let label = model.label.to_ascii_lowercase();
            lower
                .strip_prefix(label.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        })
        .max_by_key(|model| model.label.len())
        .map(|model| model.id.to_owned());
    named.or_else(|| {
        let candidate = lower.split_whitespace().next()?;
        (candidate.starts_with("gpt-") && valid_model_id(candidate)).then(|| candidate.to_owned())
    })
}

/// Whether a lowercased pane line names a Codex model, by id or display name.
fn names_codex_model(lower: &str) -> bool {
    lower.contains("gpt-")
        || CODEX_MODELS
            .iter()
            .any(|model| lower.contains(&model.label.to_ascii_lowercase()))
}

fn canonical_claude_model(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    if line.contains("Set model to ") && lower.contains("(default)") {
        return Some("default".to_owned());
    }
    ["opus", "fable", "sonnet", "haiku", "default"]
        .into_iter()
        .find(|model| lower.contains(model))
        .map(str::to_owned)
}

fn codex_effort(content: &str) -> Option<String> {
    content.lines().rev().find_map(|line| {
        let lower = line.to_ascii_lowercase();
        if !names_codex_model(&lower) {
            return None;
        }
        ["xhigh", "high", "medium", "low", "max", "ultra"]
            .into_iter()
            .find(|effort| lower.split_whitespace().any(|word| word == *effort))
            .map(str::to_owned)
    })
}

/// Codex prints its service tier as a `fast` word beside the model in its
/// status footer, so the absence of that word on a model line means off.
fn codex_fast(content: &str) -> Option<bool> {
    content.lines().rev().find_map(|line| {
        let lower = line.to_ascii_lowercase();
        names_codex_model(&lower).then(|| lower.split_whitespace().any(|word| word == "fast"))
    })
}

/// Claude reports fast mode as a transcript line rather than in its status bar,
/// and only its settled `Fast mode ON`/`Fast mode OFF` line states the result.
/// The casing is what separates it from the in-flight `Turning fast mode off…`
/// notice and from a `Fast mode unavailable: …` refusal, both of which name the
/// feature in prose without ever having changed it.
fn claude_fast(content: &str) -> Option<bool> {
    content.lines().rev().find_map(claude_fast_line)
}

fn claude_fast_line(line: &str) -> Option<bool> {
    if line.contains("Fast mode ON") {
        Some(true)
    } else if line.contains("Fast mode OFF") {
        Some(false)
    } else {
        None
    }
}

/// Whether the pane says fast mode cannot be switched at all — an account or
/// organization policy refusal, which leaves the session's fast mode off.
fn claude_fast_refused(content: &str) -> bool {
    content.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("fast mode unavailable")
            || (lower.contains("fast mode") && lower.contains("has been disabled"))
    })
}

fn displayed_fast(agent: AgentKind, content: &str) -> Option<bool> {
    match agent {
        AgentKind::Claude => claude_fast(content),
        AgentKind::Codex => codex_fast(content),
        AgentKind::Other => None,
    }
}

fn displayed_effort(agent: AgentKind, content: &str) -> Option<String> {
    let values: &[&str] = match agent {
        AgentKind::Claude => &["ultracode", "xhigh", "high", "medium", "low", "max"],
        AgentKind::Codex => &["xhigh", "high", "medium", "low", "max", "ultra"],
        AgentKind::Other => return None,
    };
    content.lines().rev().find_map(|line| {
        let lower = line.to_ascii_lowercase();
        values.iter().find_map(|effort| {
            let marker = format!("{effort} effort");
            (lower.contains(&marker) || lower.split_whitespace().any(|word| word == *effort))
                .then(|| (*effort).to_owned())
        })
    })
}

fn claude_effort_index(effort: &str) -> Result<usize> {
    ["low", "medium", "high", "xhigh", "max"]
        .iter()
        .position(|candidate| *candidate == effort)
        .ok_or_else(|| {
            UnsupportedModelControl(format!("unsupported Claude effort {effort}")).into()
        })
}

fn model_index(models: &[KnownModel], model: &str) -> Result<usize> {
    models
        .iter()
        .position(|candidate| candidate.id == model)
        .ok_or_else(|| UnsupportedModelControl(format!("unknown model {model}")).into())
}

fn menu_selection(content: &str, heading: &str, models: &[KnownModel]) -> Option<usize> {
    if !content.contains(heading) {
        return None;
    }
    let mut selected = None;
    for (index, model) in models.iter().enumerate() {
        let number = format!("{}. ", index + 1);
        let line = content.lines().find(|line| {
            line.contains(&number)
                && line
                    .to_ascii_lowercase()
                    .contains(&model.id.to_ascii_lowercase())
        })?;
        if line.trim_start().starts_with(['❯', '›']) {
            selected = Some(index);
        }
    }
    selected
}

/// One rendered picker page: the numbered rows the harness is currently
/// drawing, keyed by their own row numbers, plus the row it has highlighted and
/// how many further rows it says it is scrolling out of sight. A short pane
/// shows a window onto the list rather than all of it, so the page rarely
/// starts at row 1.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PickerPage {
    /// `(row number, label)` in drawn order. Row numbers are the picker's own,
    /// so they stay stable while the window scrolls under the cursor.
    rows: Vec<(usize, String)>,
    /// The row number the harness highlighted.
    selected: usize,
    /// Rows the picker reports it is not drawing, from its `+N models` footer.
    hidden: usize,
    /// A bare `↑` line: rows are scrolled out of sight above the window.
    more_above: bool,
    /// A bare `↓` line: rows are scrolled out of sight below the window.
    more_below: bool,
}

/// How the pane's model picker is being walked. Reading the drawn rows is the
/// only way an index walk stays correct across vendor model-list changes; the
/// compiled-in table is a fallback for a picker that cannot be parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ModelMenu {
    Rendered(PickerPage),
    Table(usize),
}

/// Splits `❯ 2. gpt-5.6-sol (current)  Reliable…` into its row number, whether
/// the harness highlighted it, and its leading label column.
/// A scrolling picker prefixes its first and last drawn rows with an arrow
/// pointing at the rows it is hiding, so those glyphs are decoration too.
fn picker_row(line: &str) -> Option<(usize, bool, &str)> {
    let trimmed = line
        .trim_start_matches([' ', '│', '┃', '|', '╭', '╰', '\t', '↑', '↓'])
        .trim_start();
    let marked = trimmed.starts_with(['❯', '›', '>', '•', '*']);
    let rest = trimmed
        .trim_start_matches(['❯', '›', '>', '•', '*'])
        .trim_start();
    let (number, tail) = rest.split_once(". ")?;
    let number = number.parse::<usize>().ok()?;
    // Pickers separate the row name from its description column with runs of
    // spaces, so the name is everything before the first such run.
    let label = tail.split("  ").next().unwrap_or(tail).trim();
    (!label.is_empty()).then_some((number, marked, label))
}

/// A picker row drawn without a number: `›     Daybreak Blue    Latest…`. Only
/// a name followed by the description column counts, so a footer or a
/// `▸ More models` expander under the list is never read as a row.
fn unnumbered_picker_row(line: &str) -> Option<(bool, &str)> {
    let trimmed = line
        .trim_start_matches([' ', '│', '┃', '|', '\t'])
        .trim_start();
    let marked = trimmed.starts_with(['❯', '›']);
    let rest = trimmed.trim_start_matches(['❯', '›']).trim_start();
    let (label, description) = rest.split_once("  ")?;
    (rest.starts_with(|first: char| first.is_ascii_alphanumeric())
        && !description.trim().is_empty())
    .then_some((marked, label.trim()))
}

/// Reads a picker's rows straight from the pane. Only the last contiguous run
/// of consecutively numbered rows counts, so scrollback that happens to contain
/// numbered lines cannot be mistaken for the menu. The run may start at any
/// number: a pane too short for the whole list scrolls it, and the drawn window
/// then begins partway down.
fn picker_page(content: &str, heading: &str) -> Option<PickerPage> {
    if !content.contains(heading) {
        return None;
    }
    let mut rows: Vec<(usize, String)> = Vec::new();
    let mut selected = None;
    let mut after_row = false;
    for line in content.lines() {
        // Codex numbers only its first nine rows, so a tenth row is recognised
        // by sitting directly under a numbered one and takes the next number.
        let row = picker_row(line).or_else(|| {
            let next = rows.last().filter(|_| after_row)?.0 + 1;
            unnumbered_picker_row(line).map(|(marked, label)| (next, marked, label))
        });
        after_row = row.is_some();
        let Some((number, marked, label)) = row else {
            continue;
        };
        if rows.last().is_some_and(|(last, _)| number != last + 1) {
            rows.clear();
            selected = None;
        }
        if marked {
            selected = Some(number);
        }
        rows.push((number, label.to_owned()));
    }
    let selected = selected?;
    let drawn = content
        .rsplit_once(heading)
        .map_or(content, |(_, tail)| tail);
    let scrolls = |arrow: &str| drawn.lines().any(|line| line.trim() == arrow);
    (rows.len() > 1).then(|| PickerPage {
        hidden: picker_hidden_rows(content),
        more_above: scrolls("↑"),
        more_below: scrolls("↓"),
        rows,
        selected,
    })
}

/// The `… +2 models` footer a scrolling picker draws under its window, as the
/// number of rows it is withholding. Absent means the whole list is on screen.
fn picker_hidden_rows(content: &str) -> usize {
    content
        .lines()
        .rev()
        .find_map(|line| {
            let (count, tail) = line
                .trim_start_matches([' ', '│', '┃', '|', '\t', '…', '.'])
                .trim()
                .strip_prefix('+')?
                .split_once(' ')?;
            if !tail.trim().eq_ignore_ascii_case("models") {
                return None;
            }
            count.parse::<usize>().ok()
        })
        .unwrap_or(0)
}

/// Compares model names without the punctuation and case a picker may restyle.
fn normalized_model_name(value: &str) -> String {
    value
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

/// The known model a rendered row names, chosen by the longest matching name so
/// a row for `gpt-5.4-mini` can never resolve to the shorter `gpt-5.4`.
fn picker_row_model<'a>(row: &str, models: &'a [KnownModel]) -> Option<&'a KnownModel> {
    let row = normalized_model_name(row);
    models
        .iter()
        .filter_map(|model| {
            [model.id, model.label]
                .into_iter()
                .map(normalized_model_name)
                .filter(|name| !name.is_empty() && row.starts_with(name.as_str()))
                .map(|name| name.len())
                .max()
                .map(|length| (length, model))
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, model)| model)
}

fn model_menu(content: &str, heading: &str, models: &[KnownModel]) -> Option<ModelMenu> {
    picker_page(content, heading)
        .map(ModelMenu::Rendered)
        .or_else(|| menu_selection(content, heading, models).map(ModelMenu::Table))
}

/// The number of the drawn row naming `model`, when the picker is showing it.
fn picker_target_row(page: &PickerPage, models: &[KnownModel], model: &str) -> Option<usize> {
    page.rows.iter().find_map(|(number, label)| {
        picker_row_model(label, models)
            .is_some_and(|candidate| candidate.id == model)
            .then_some(*number)
    })
}

/// Walks a rendered picker until it highlights the row naming `model`, one
/// keypress and one fresh capture at a time.
///
/// A pane too short for the whole list scrolls it under its own cursor, so the
/// drawn window — and which rows are readable at all — changes with every step.
/// Jumping a precomputed number of rows blind cannot survive that; re-reading
/// after each keypress can. A target that is not drawn yet is scrolled into
/// view first, and the picker's `+N models` footer bounds how far that search
/// runs before the model is declared absent.
fn aim_rendered_picker(
    pane_id: &str,
    heading: &str,
    models: &[KnownModel],
    model: &str,
    page: PickerPage,
) -> Result<()> {
    let mut page = page;
    let mut total = page.rows.len() + page.hidden;
    let mut scanned: BTreeSet<usize> = BTreeSet::new();
    for _ in 0..(total * 3 + 12) {
        total = total.max(page.rows.len() + page.hidden);
        scanned.extend(page.rows.iter().map(|(number, _)| *number));
        let target = picker_target_row(&page, models, model);
        if target == Some(page.selected) {
            return Ok(());
        }
        // Every row has been read and none named the model, so scrolling
        // further would only cycle the list again.
        // A bare scroll arrow gives no count, so the list is still open while
        // the row just past the drawn window has not been read.
        let first = page.rows.first().map_or(1, |(number, _)| *number);
        let last = page.rows.last().map_or(first, |(number, _)| *number);
        let unread = (page.more_below && !scanned.contains(&(last + 1)))
            || (page.more_above && first > 1 && !scanned.contains(&(first - 1)));
        if target.is_none() && scanned.len() >= total && !unread {
            return Err(
                UnsupportedModelControl(format!("{model} is not offered by this picker")).into(),
            );
        }
        // A row above the highlight is reached upward. Everything else — a row
        // below it, or one the window is not drawing yet — is reached by
        // scrolling down until it comes into view.
        let key = if target.is_some_and(|target| target < page.selected) {
            "Up"
        } else {
            "Down"
        };
        let moved_from = page.selected;
        Tmux::output(["send-keys", "-t", pane_id, key])?;
        // Wait for the highlight to actually move before deciding again;
        // reading the pre-keypress frame back would overshoot the target.
        page = wait_for_capture(pane_id, |content| {
            picker_page(content, heading).filter(|page| page.selected != moved_from)
        })?;
    }
    Err(UnsupportedModelControl(format!("this picker would not settle on {model}")).into())
}

/// Puts a menu's highlight on `model`, whichever way the menu could be read.
fn aim_model_menu(
    pane_id: &str,
    heading: &str,
    models: &[KnownModel],
    model: &str,
    menu: ModelMenu,
) -> Result<()> {
    match menu {
        ModelMenu::Rendered(page) => aim_rendered_picker(pane_id, heading, models, model, page),
        ModelMenu::Table(current) => {
            move_menu_selection(pane_id, current, model_index(models, model)?)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReasonMenu {
    KeepDefault,
    Move {
        current: usize,
        target: usize,
    },
    /// The level sits behind the "More reasoning…" row at index `more`.
    Advanced {
        current: usize,
        more: usize,
    },
}

/// Whether the drawn picker footer offers `s` as its session-only commit.
/// The separator is part of the match: "for this session only" also contains
/// the bare words.
fn offers_session_key(content: &str) -> bool {
    content.lines().any(|line| line.contains("· s session"))
}

/// Where the wanted level sits on Codex's "Advanced Reasoning" page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AdvancedReason {
    Move {
        current: usize,
        target: usize,
    },
    /// The page does not list the level for this model.
    Absent,
}

/// Reads Codex's "Advanced Reasoning" page: `None` until it is drawn with a
/// highlighted row.
fn advanced_reason_selection(content: &str, wanted: &str) -> Option<AdvancedReason> {
    let (_, page) = content.rsplit_once("Advanced Reasoning")?;
    let rows: Vec<(bool, &str)> = page
        .lines()
        .filter_map(picker_row)
        .map(|(_, marked, label)| (marked, label))
        .collect();
    let current = rows.iter().position(|(marked, _)| *marked)?;
    let target = rows
        .iter()
        .position(|(_, label)| label.eq_ignore_ascii_case(wanted));
    Some(
        target.map_or(AdvancedReason::Absent, |target| AdvancedReason::Move {
            current,
            target,
        }),
    )
}

fn reason_menu_selection(content: &str, desired: Option<&str>) -> Option<ReasonMenu> {
    if !content.contains("Select Reasoning Level for ") {
        return None;
    }
    let rows = ["Low", "Medium", "High", "Extra high", "More reasoning"];
    let mut current = None;
    let mut present = Vec::new();
    for (index, label) in rows.iter().enumerate() {
        let number = format!("{}. ", index + 1);
        if let Some(line) = content
            .lines()
            .find(|line| line.contains(&number) && line.contains(label))
        {
            present.push(index);
            if line.trim_start().starts_with(['❯', '›']) {
                current = Some(index);
            }
        }
    }
    let current = current?;
    let target = match desired {
        Some("low") => 0,
        Some("medium") => 1,
        Some("high") => 2,
        Some("xhigh") => 3,
        Some("max" | "ultra") => 4,
        _ => return Some(ReasonMenu::KeepDefault),
    };
    Some(if !present.contains(&target) {
        ReasonMenu::KeepDefault
    } else if target == 4 {
        ReasonMenu::Advanced {
            current,
            more: target,
        }
    } else {
        ReasonMenu::Move { current, target }
    })
}

fn move_menu_selection(pane_id: &str, current: usize, target: usize) -> Result<()> {
    let (key, count) = if target >= current {
        ("Down", target - current)
    } else {
        ("Up", current - target)
    };
    for _ in 0..count {
        Tmux::output(["send-keys", "-t", pane_id, key])?;
    }
    Ok(())
}

fn wait_for_capture<T>(pane_id: &str, mut parse: impl FnMut(&str) -> Option<T>) -> Result<T> {
    let deadline = Instant::now() + MODEL_MENU_TIMEOUT;
    loop {
        let content = Tmux.capture(pane_id, MENU_CAPTURE_LINES)?;
        if let Some(value) = parse(&content) {
            return Ok(value);
        }
        if Instant::now() >= deadline {
            return Err(UnsupportedModelControl(
                "the running agent did not expose the expected model picker".to_owned(),
            )
            .into());
        }
        thread::sleep(MODEL_MENU_POLL);
    }
}

/// The pane text a slash command produced: everything below the harness's last
/// echo of it, or the whole capture when no echo is on screen.
///
/// These TUIs run on the alternate screen and keep no scrollback, so a capture
/// is only what is currently drawn and two captures cannot be diffed to find
/// what is new — the same line simply scrolls upward. The command's own echo is
/// the one anchor that ties a result line to the command that caused it.
fn output_after_command<'a>(content: &'a str, command: &str) -> &'a str {
    let mut start = 0;
    let mut offset = 0;
    for line in content.split_inclusive('\n') {
        offset += line.len();
        if echoes_command(line, command) {
            start = offset;
        }
    }
    &content[start..]
}

/// Whether a drawn line is the harness echoing exactly this command back, past
/// whatever prompt marker and box rule it draws around it.
fn echoes_command(line: &str, command: &str) -> bool {
    line.trim_end()
        .trim_start_matches([' ', '❯', '›', '>', '│', '┃', '|', '\t'])
        .trim_start()
        == command
}

/// Whether the pane confirms a session-only switch to `model`.
///
/// A tall pane leaves the confirmation dozens of lines above the prompt, so
/// everything the command printed is scanned rather than the last few rows.
fn claude_confirmation(content: &str, model: &str) -> bool {
    output_after_command(content, "/model").lines().any(|line| {
        line.contains("Set model to ")
            && line.contains("for this session only")
            && canonical_claude_model(line).as_deref() == Some(model)
    })
}

fn codex_confirmation(content: &str, model: &str) -> bool {
    output_after_command(content, "/model").lines().any(|line| {
        line.split_once("Model changed to ")
            .and_then(|(_, tail)| tail.split_whitespace().next())
            == Some(model)
    })
}

fn output_stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr)
        .trim()
        .to_lowercase()
}

fn is_missing_server_output(output: &Output) -> bool {
    is_missing_server_message(&output_stderr(output))
}

fn is_missing_server_message(stderr: &str) -> bool {
    let stderr = stderr.to_lowercase();
    stderr.contains("no server running")
        || ((stderr.contains("error connecting to ")
            || stderr.contains("failed to connect to server"))
            && (stderr.contains("no such file or directory")
                || stderr.contains("connection refused")))
}

fn is_missing_session_output(output: &Output) -> bool {
    let stderr = output_stderr(output);
    is_missing_server_message(&stderr)
        || stderr.contains("can't find session")
        || stderr.contains("no such session")
}

fn paste_buffer_args<'a>(buffer: &'a str, pane_id: &'a str) -> [&'a str; 8] {
    [
        "paste-buffer",
        "-d",
        "-p",
        "-r",
        "-b",
        buffer,
        "-t",
        pane_id,
    ]
}

fn auto_compact_delivery_args(pane_id: &str) -> [&str; 10] {
    [
        "send-keys",
        "-t",
        pane_id,
        "-l",
        "/compact",
        ";",
        "send-keys",
        "-t",
        pane_id,
        "Enter",
    ]
}

/// Escapes a trailing `;` in one tmux argument.
///
/// tmux ends the current command at an argument whose final `;` is unescaped,
/// so a launch directory or command word ending in `;` would otherwise split
/// `new-session`/`respawn-pane` and fail as an unknown command. tmux turns a
/// final `\;` back into a literal `;`, which also round-trips a path that
/// already ends in `\;`.
fn escape_tmux_argument(value: &str) -> Cow<'_, str> {
    match value.strip_suffix(';') {
        Some(head) => Cow::Owned(format!("{head}\\;")),
        None => Cow::Borrowed(value),
    }
}

fn respawn_pane_args<'a>(pane_id: &'a str, directory: &'a str, command: &'a str) -> [&'a str; 7] {
    [
        "respawn-pane",
        "-k",
        "-t",
        pane_id,
        "-c",
        directory,
        command,
    ]
}

/// How many ptys [`reserve_spare_pty_slots`] opens and closes before a respawn.
const SPARE_PTY_SLOTS: usize = 16;

/// Leaves free slots in the macOS pty table for the pty tmux opens next.
///
/// `respawn-pane -k` closes the pane's old pty and opens the new one in one
/// step. macOS grows its pty table 16 slots at a time and never shrinks it.
/// When the table is full, the new open is handed the slot past its end, and if
/// the old pty's slot frees during that open the table doesn't grow, so tmux
/// fails with "fork failed: Device not configured". Usage then sits one short
/// of the boundary, so every retry fails the same way. Opening and closing a
/// few ptys first grows the table when it is full, and tmux takes a free slot.
fn reserve_spare_pty_slots() {
    if cfg!(target_os = "macos") {
        open_and_close_spare_ptys();
    }
}

/// Opens up to [`SPARE_PTY_SLOTS`] pty masters together, then closes them.
/// It's best effort: a pty that fails to open is skipped. Returns how many
/// opened.
fn open_and_close_spare_ptys() -> usize {
    let spare: Vec<fs::File> = (0..SPARE_PTY_SLOTS)
        .filter_map(|_| {
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/ptmx")
                .ok()
        })
        .collect();
    spare.len()
}

/// Refuses to respawn a pane whose last respawn failed.
///
/// tmux frees a pane's input state before it respawns the pane and recreates
/// it only once the new process starts. When the fork fails, the pane is left
/// dead with pid -1, and respawning it again uses the freed state and ends the
/// whole tmux server (seen with tmux 3.6 and 3.7). Closing such a pane is safe.
fn ensure_pane_can_respawn(pane_id: &str) -> Result<()> {
    let pid = Tmux::output(["display-message", "-p", "-t", pane_id, "#{pane_pid}"])?;
    if pid.trim() == "-1" {
        bail!("tmux could not start pane {pane_id} earlier; close it and launch a new session");
    }
    Ok(())
}

fn submission_keys(submit: bool) -> &'static [&'static str] {
    if submit { &["Enter"] } else { &[] }
}

fn submit_args(pane_id: &str) -> [&str; 4] {
    ["send-keys", "-t", pane_id, "Enter"]
}

fn special_key_args(pane_id: &str, key: PaneSpecialKey) -> [&str; 4] {
    let key = match key {
        PaneSpecialKey::Up => "Up",
        PaneSpecialKey::Down => "Down",
        PaneSpecialKey::Left => "Left",
        PaneSpecialKey::Right => "Right",
        PaneSpecialKey::Enter => "Enter",
        PaneSpecialKey::TmuxPrefixTwice => {
            unreachable!("tmux prefix uses its fixed two-key command path")
        }
    };
    ["send-keys", "-t", pane_id, key]
}

fn tmux_prefix_twice_args(pane_id: &str) -> [&str; 5] {
    ["send-keys", "-t", pane_id, "C-b", "C-b"]
}

fn select_session_panes(
    source: &str,
    process_table: &ProcessTable,
) -> HashMap<String, (RawPane, AgentKind)> {
    let mut selected = HashMap::new();
    for line in source.lines().filter(|line| !line.trim().is_empty()) {
        let Some(pane) = parse_pane(line) else {
            continue;
        };
        if pane.name == RESERVED_SERVICE_SESSION {
            continue;
        }
        let process_tree = process_table.commands_under(pane.pane_pid);
        // `pane_current_command` becomes the numeric Claude version for
        // current releases. Include the launch command as well: it retains
        // the versioned executable path and the profile's
        // `CLAUDE_CONFIG_DIR`, both of which safely identify the harness.
        let detection_context = format!("{process_tree} {}", pane.start_command);
        let agent = status::detect_kind(&pane.command, &detection_context);
        let should_replace = selected
            .get(&pane.name)
            .is_none_or(|(existing, existing_agent)| {
                pane_rank(&pane, agent) > pane_rank(existing, *existing_agent)
            });
        if should_replace {
            selected.insert(pane.name.clone(), (pane, agent));
        }
    }
    selected
}

fn check_output(output: &Output, summary: &str) -> Result<String> {
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        if stderr.is_empty() {
            bail!("{summary} exited with {}", output.status);
        }
        bail!("{summary}: {stderr}");
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end_matches(['\r', '\n'])
        .to_owned())
}

fn parse_pane(line: &str) -> Option<RawPane> {
    // `splitn` keeps every embedded tab inside the trailing pane title, so a
    // title, path, or command carrying a tab can never shift the pane id or
    // any atmux-owned field into a neighbouring column.
    let fields: Vec<_> = line.splitn(PANE_FIELDS, '\t').collect();
    if fields.len() < PANE_FIELDS || !valid_tmux_pane_id(fields[0]) {
        return None;
    }
    Some(RawPane {
        pane_id: fields[0].to_owned(),
        attached: fields[1] == "1",
        windows: fields[2].parse().ok()?,
        activity: fields[3].parse().unwrap_or_default(),
        output_activity: fields[4].parse().unwrap_or_default(),
        window_index: fields[5].parse().unwrap_or_default(),
        window_active: fields[6] == "1",
        pane_index: fields[7].parse().unwrap_or_default(),
        pane_active: fields[8] == "1",
        pane_pid: fields[9].parse().ok()?,
        status_override: fields[10].to_owned(),
        model_override: fields[11].to_owned(),
        agent_version: fields[12].to_owned(),
        profile: fields[13].to_owned(),
        resume_lease: fields[14].to_owned(),
        pane_identity: fields[15].to_owned(),
        systemd_scope: fields[16].to_owned(),
        memory_max_bytes: fields[17].to_owned(),
        description: fields[18].to_owned(),
        description_source: fields[19].to_owned(),
        session_key: fields[20].to_owned(),
        name: fields[21].to_owned(),
        command: fields[22].to_owned(),
        start_command: fields[23].to_owned(),
        path: PathBuf::from(fields[24]),
        title: fields[25].to_owned(),
    })
}

/// A description is one short line of printable text. Control characters
/// (tabs and newlines included) are refused rather than rewritten.
pub(crate) fn valid_session_description(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_SESSION_DESCRIPTION_CHARS
        && !value.chars().any(char::is_control)
}

/// Stored base64url-encoded, so whatever was typed, the value atmux writes
/// holds neither the pane record's tab/newline separators (see `parse_pane`)
/// nor tmux's `;` command separator. Anything that fails to decode to a valid
/// description reads as none.
fn encode_session_description(value: &str) -> String {
    URL_SAFE_NO_PAD.encode(value.as_bytes())
}

fn decode_session_description(value: &str) -> Option<String> {
    if value.is_empty() || value.len() > MAX_SESSION_DESCRIPTION_CHARS * 8 {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(value).ok()?;
    String::from_utf8(bytes)
        .ok()
        .filter(|description| valid_session_description(description))
}

fn scope_metadata(scope: &str, memory_max_bytes: &str) -> (Option<String>, Option<u64>) {
    let memory_max_bytes = memory_max_bytes
        .parse::<u64>()
        .ok()
        .filter(|value| *value > 0);
    if systemd_scope::valid_scope_name(scope) && memory_max_bytes.is_some() {
        (Some(scope.to_owned()), memory_max_bytes)
    } else {
        (None, None)
    }
}

fn publish_scope_metadata(pane_id: &str, scope: &PreparedScope) -> Result<()> {
    match scope.metadata() {
        Some((unit, memory_max_bytes)) => Tmux::output([
            "set-option",
            "-p",
            "-t",
            pane_id,
            "@atmux_systemd_scope",
            unit,
            ";",
            "set-option",
            "-p",
            "-t",
            pane_id,
            "@atmux_memory_max_bytes",
            &memory_max_bytes.to_string(),
        ]),
        None => Tmux::output([
            "set-option",
            "-p",
            "-u",
            "-t",
            pane_id,
            "@atmux_systemd_scope",
            ";",
            "set-option",
            "-p",
            "-u",
            "-t",
            pane_id,
            "@atmux_memory_max_bytes",
        ]),
    }
    .map(|_| ())
}

pub(crate) fn valid_pane_identity(value: &str) -> bool {
    value.strip_prefix("pane-v1-").is_some_and(|digest| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    })
}

fn ensure_pane_identity(pane_id: &str, observed: &str) -> Result<String> {
    if valid_pane_identity(observed) {
        return Ok(observed.to_owned());
    }
    if !observed.is_empty() {
        bail!("tmux pane has an invalid atmux identity");
    }
    let sequence = PANE_IDENTITY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let digest =
        Sha256::digest(format!("{}:{now}:{sequence}:{pane_id}", std::process::id()).as_bytes());
    let generated = format!("pane-v1-{digest:x}");
    // `-o` is set-if-absent. If another owner refresh won the race, the
    // command fails harmlessly and the authoritative pane option is read.
    let _ = Tmux::output([
        "set-option",
        "-p",
        "-o",
        "-t",
        pane_id,
        "@atmux_identity",
        &generated,
    ]);
    let identity = Tmux::output(["display-message", "-p", "-t", pane_id, "#{@atmux_identity}"])?;
    if !valid_pane_identity(&identity) {
        bail!("tmux pane identity could not be established");
    }
    Ok(identity)
}

/// Returns the pane's stable session key, minting a `UUIDv7` once if absent.
fn ensure_session_key(pane_id: &str, observed: &str) -> Result<String> {
    if valid_session_key(observed) {
        return Ok(observed.to_owned());
    }
    if !observed.is_empty() {
        bail!("tmux pane has an invalid atmux session key");
    }
    let generated = new_session_key()?;
    // `-o` is set-if-absent: a concurrent refresh that already minted a key
    // wins, and the authoritative pane option is read back.
    let _ = Tmux::output([
        "set-option",
        "-p",
        "-o",
        "-t",
        pane_id,
        SESSION_KEY_OPTION,
        &generated,
    ]);
    let key = Tmux::output([
        "display-message",
        "-p",
        "-t",
        pane_id,
        &format!("#{{{SESSION_KEY_OPTION}}}"),
    ])?;
    if !valid_session_key(&key) {
        bail!("tmux pane session key could not be established");
    }
    Ok(key)
}

/// Pane option holding the stable agent session key.
pub(crate) const SESSION_KEY_OPTION: &str = "@atmux_session_key";

/// A new lowercase `UUIDv7`: 48-bit Unix milliseconds, version 7, RFC 9562
/// variant, and 74 random bits.
pub(crate) fn new_session_key() -> Result<String> {
    let millis = u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(u64::MAX)
        & 0xffff_ffff_ffff;
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes[6..]).map_err(|error| anyhow::anyhow!("no randomness: {error}"))?;
    bytes[..6].copy_from_slice(&millis.to_be_bytes()[2..]);
    bytes[6] = (bytes[6] & 0x0f) | 0x70;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = bytes
        .iter()
        .fold(String::with_capacity(32), |mut hex, byte| {
            let _ = std::fmt::Write::write_fmt(&mut hex, format_args!("{byte:02x}"));
            hex
        });
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// Exactly a lowercase hyphenated `UUIDv7` with the RFC 9562 variant.
pub(crate) fn valid_session_key(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && [8, 13, 18, 23].iter().all(|&index| bytes[index] == b'-')
        && bytes.iter().enumerate().all(|(index, byte)| {
            [8, 13, 18, 23].contains(&index)
                || byte.is_ascii_digit()
                || (b'a'..=b'f').contains(byte)
        })
        && bytes[14] == b'7'
        && matches!(bytes[19], b'8' | b'9' | b'a' | b'b')
}

fn valid_resume_lease(value: &str) -> bool {
    value.strip_prefix("lease-v1-").is_some_and(|digest| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    })
}

fn valid_tmux_session_id(value: &str) -> bool {
    value
        .strip_prefix('$')
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
}

fn valid_tmux_pane_id(value: &str) -> bool {
    value
        .strip_prefix('%')
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
}

fn parse_tmux_created_target(value: &str) -> Option<(String, String)> {
    let (session, pane) = value.split_once('\t')?;
    (valid_tmux_session_id(session) && valid_tmux_pane_id(pane))
        .then(|| (session.to_owned(), pane.to_owned()))
}

fn agent_profile_label(start_command: &str, explicit: &str, agent: AgentKind) -> String {
    if !explicit.is_empty()
        && explicit.len() <= 128
        && explicit
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return explicit.to_owned();
    }
    let descriptor = launch_command_label(start_command);
    if let Some((configuration, _)) = descriptor.split_once(" · ")
        && let Some((key, directory)) = configuration.split_once('=')
        && matches!(key, "CLAUDE_CONFIG_DIR" | "CODEX_HOME")
        && let Some(leaf) = directory
            .split_whitespace()
            .next()
            .and_then(|value| value.rsplit('/').next())
    {
        let conventional = leaf.trim_start_matches('.');
        if conventional == "claude" || conventional == "codex" {
            return "Default".to_owned();
        }
        if !conventional.is_empty()
            && conventional.len() <= 128
            && conventional
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return conventional.to_owned();
        }
    }
    if let Some(executable) = descriptor.rsplit(" · ").next()
        && let Some(leaf) = Path::new(executable)
            .file_name()
            .and_then(|name| name.to_str())
        && ((agent == AgentKind::Claude && leaf.starts_with("claude-"))
            || (agent == AgentKind::Codex && leaf.starts_with("codex-")))
        && leaf.len() <= 128
        && leaf
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return leaf.to_owned();
    }
    match agent {
        AgentKind::Claude | AgentKind::Codex => "Default".to_owned(),
        AgentKind::Other => String::new(),
    }
}

/// Produces a safe launch descriptor for display in the dashboard.
///
/// Tmux's full start command may contain user prompts, arbitrary arguments, or
/// environment secrets. The dashboard therefore exposes only the executable
/// and the non-sensitive conventional Claude/Codex configuration directory.
fn launch_command_label(start_command: &str) -> String {
    let mut words = shell_words::split(start_command).unwrap_or_else(|_| {
        start_command
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    });
    if words.len() == 1
        && words[0].chars().any(char::is_whitespace)
        && let Ok(inner) = shell_words::split(&words[0])
    {
        words = inner;
    }
    if let Some(agent_words) = systemd_scope::agent_argv(&words) {
        words = agent_words;
    }

    let mut executable = None;
    let mut config_directory = None;
    let mut expect_command = true;
    let mut skip_next = false;
    let mut env_mode = false;
    for word in words {
        if matches!(word.as_str(), "&&" | "||" | "|" | ";") {
            executable = None;
            expect_command = true;
            env_mode = false;
            continue;
        }
        if skip_next {
            skip_next = false;
            continue;
        }
        if word == "cd" {
            skip_next = true;
            continue;
        }
        if matches!(word.as_str(), "exec" | "command") {
            expect_command = true;
            continue;
        }
        if word == "env" {
            expect_command = true;
            env_mode = true;
            continue;
        }
        if env_mode && matches!(word.as_str(), "-u" | "--unset") {
            skip_next = true;
            continue;
        }
        if env_mode && word.starts_with('-') {
            continue;
        }
        if let Some((key, value)) = word.split_once('=') {
            if matches!(key, "CLAUDE_CONFIG_DIR" | "CODEX_HOME") {
                config_directory = safe_agent_config_directory(key, value)
                    .map(|directory| (key.to_owned(), directory));
            }
            continue;
        }
        if expect_command && !word.starts_with('-') {
            executable = Some(word);
            expect_command = false;
            env_mode = false;
        }
    }

    let Some(executable) = executable else {
        return String::new();
    };
    config_directory.map_or(executable.clone(), |(key, directory)| {
        format!("{key}={directory} · {executable}")
    })
}

/// Preserves a conventional local Claude configuration path without exposing
/// an arbitrary environment value. A literal tilde is marked explicitly: tmux
/// receives quoted `env` assignments verbatim, so it would not be expanded.
fn safe_agent_config_directory(key: &str, value: &str) -> Option<String> {
    let leaf = value.rsplit('/').next().unwrap_or(value);
    let prefix = if key == "CLAUDE_CONFIG_DIR" {
        ".claude"
    } else {
        ".codex"
    };
    (leaf.starts_with(prefix)
        && leaf
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')))
    .then(|| {
        if value.starts_with("~/") {
            format!("{value} (unexpanded)")
        } else {
            value.to_owned()
        }
    })
}

fn hash(value: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn command_available(command: &str) -> bool {
    let path = Path::new(command);
    if path.components().count() > 1 {
        return is_executable(path);
    }
    env::var_os("PATH").is_some_and(|path_value| {
        env::split_paths(&path_value).any(|directory| is_executable(&directory.join(command)))
    })
}

/// Finds tmux even when a macOS GUI launcher starts atmux with a minimal PATH.
///
/// Homebrew installs on Apple Silicon under `/opt/homebrew`; Intel Homebrew
/// commonly uses `/usr/local`. Both are trusted fixed locations and are used
/// only after the normal PATH lookup fails.
fn tmux_program() -> PathBuf {
    if command_available("tmux") {
        return PathBuf::from("tmux");
    }
    #[cfg(target_os = "macos")]
    for candidate in ["/opt/homebrew/bin/tmux", "/usr/local/bin/tmux"] {
        let path = PathBuf::from(candidate);
        if is_executable(&path) {
            return path;
        }
    }
    PathBuf::from("tmux")
}

/// A tmux client that never answers (a server out of descriptors or ptys
/// accepts the connection and goes quiet) must not pin the monitor thread
/// and every lock it holds. Nothing atmux asks tmux takes anywhere near this.
const TMUX_COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
const TMUX_OUTPUT_LIMIT: usize = 16 * 1024 * 1024;

fn bounded_output(command: &mut Command) -> std::io::Result<Output> {
    crate::child::output_within(
        command.stdin(Stdio::null()),
        TMUX_COMMAND_TIMEOUT,
        TMUX_OUTPUT_LIMIT,
    )
    .map(crate::child::BoundedOutput::into_output)
}

fn tmux_command() -> Command {
    let mut command = Command::new(tmux_program());
    let socket = TMUX_SOCKET_OVERRIDE
        .with(|current| current.borrow().clone())
        .or_else(|| {
            env::var("ATMUX_TMUX_SOCKET_NAME")
                .ok()
                .filter(|socket| valid_socket_name(socket))
        });
    if let Some(socket) = socket {
        command.args(["-L", &socket]);
    }
    command
}

fn valid_socket_name(socket: &str) -> bool {
    !socket.is_empty()
        && socket.len() <= 64
        && socket
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn popup_attach_command(name: &str, tmux_environment: &str) -> Result<String> {
    let socket = tmux_environment
        .split(',')
        .next()
        .filter(|value| !value.is_empty())
        .context("TMUX does not contain a server socket")?;
    Ok(shell_words::join([
        "env",
        "-u",
        "TMUX",
        "-u",
        "TMUX_PANE",
        tmux_program().to_string_lossy().as_ref(),
        "-S",
        socket,
        "attach-session",
        "-t",
        name,
    ]))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

#[derive(Debug, Default)]
struct ProcessTable {
    entries: HashMap<u32, (u32, Option<Duration>, String)>,
}

impl ProcessTable {
    #[cfg(target_os = "linux")]
    fn load(roots: &[u32]) -> Self {
        Self {
            entries: linux_process::load(Path::new("/proc"), roots),
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn load(roots: &[u32]) -> Self {
        if roots.is_empty() {
            return Self::default();
        }
        let Ok(output) = Command::new("ps")
            .args(["-axo", "pid=,ppid=,etime=,command="])
            .output()
        else {
            return Self::default();
        };
        let source = String::from_utf8_lossy(&output.stdout);
        let mut entries = HashMap::new();
        for line in source.lines() {
            let mut fields = line.split_whitespace();
            let (Some(pid), Some(parent), Some(elapsed)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let (Ok(pid), Ok(parent)) = (pid.parse(), parent.parse()) else {
                continue;
            };
            entries.insert(
                pid,
                (
                    parent,
                    parse_elapsed(elapsed),
                    fields.collect::<Vec<_>>().join(" "),
                ),
            );
        }
        Self { entries }
    }

    fn commands_under(&self, root: u32) -> String {
        self.entries
            .iter()
            .filter_map(|(&pid, (_, _, command))| self.descends_from(pid, root).then_some(command))
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn descends_from(&self, mut pid: u32, root: u32) -> bool {
        for _ in 0..64 {
            if pid == root {
                return true;
            }
            let Some((parent, _, _)) = self.entries.get(&pid) else {
                return false;
            };
            if *parent == 0 || *parent == pid {
                return false;
            }
            pid = *parent;
        }
        false
    }

    fn agent_process_under(&self, root: u32, kind: AgentKind) -> Option<(u32, Option<u64>)> {
        self.agent_process_under_ranked(root, kind, agent_process_rank)
    }

    fn agent_process_under_ranked(
        &self,
        root: u32,
        kind: AgentKind,
        mut rank_process: impl FnMut(u32, &str, AgentKind) -> u8,
    ) -> Option<(u32, Option<u64>)> {
        let (pid, (_, elapsed, _), _) = self
            .entries
            .iter()
            // Do not inspect unrelated processes (or their executable paths)
            // once per pane. Only descendants can own this conversation.
            .filter(|(pid, _)| self.descends_from(**pid, root))
            .filter_map(|(pid, entry)| {
                let rank = rank_process(*pid, &entry.2, kind);
                (rank > 0).then_some((*pid, entry, rank))
            })
            .max_by_key(|(pid, _, rank)| (*rank, self.depth_from(*pid, root)))?;
        let started = elapsed.and_then(|elapsed| {
            SystemTime::now()
                .checked_sub(elapsed)?
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|duration| u64::try_from(duration.as_millis()).ok())
        });
        Some((pid, started))
    }

    fn depth_from(&self, mut pid: u32, root: u32) -> usize {
        for depth in 0..64 {
            if pid == root {
                return depth;
            }
            let Some((parent, _, _)) = self.entries.get(&pid) else {
                break;
            };
            pid = *parent;
        }
        usize::MAX
    }
}

#[cfg(any(not(target_os = "linux"), test))]
fn parse_elapsed(value: &str) -> Option<Duration> {
    let (days, clock) = if let Some((days, clock)) = value.split_once('-') {
        (days.parse::<u64>().ok()?, clock)
    } else {
        (0_u64, value)
    };
    let fields = clock
        .split(':')
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let seconds = match fields.as_slice() {
        [minutes, seconds] => minutes.checked_mul(60)?.checked_add(*seconds)?,
        [hours, minutes, seconds] => hours
            .checked_mul(3_600)?
            .checked_add(minutes.checked_mul(60)?)?
            .checked_add(*seconds)?,
        _ => return None,
    };
    Some(Duration::from_secs(
        days.checked_mul(86_400)?.checked_add(seconds)?,
    ))
}

#[cfg(test)]
fn command_is_agent_process(command: &str, kind: AgentKind) -> bool {
    agent_process_rank(0, command, kind) > 0
}

fn agent_process_rank(pid: u32, command: &str, kind: AgentKind) -> u8 {
    let home = env::var_os("HOME").map(PathBuf::from);
    agent_process_rank_in(
        command,
        kind,
        home.as_deref(),
        rustix::process::geteuid().as_raw(),
        Some(pid).filter(|pid| *pid > 0),
    )
}

fn agent_process_rank_in(
    command: &str,
    kind: AgentKind,
    home: Option<&Path>,
    expected_uid: u32,
    live_pid: Option<u32>,
) -> u8 {
    let words = shell_words::split(command)
        .unwrap_or_else(|_| command.split_whitespace().map(str::to_owned).collect());
    let executable_path = words.first().map(String::as_str).unwrap_or_default();
    let executable = Path::new(executable_path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    match kind {
        // Native Claude installs exec a version-named binary directly.  This
        // is common for restored panes and macOS LaunchAgent sessions, where
        // argv[0] is e.g. ~/.local/share/claude/versions/2.1.238 rather than
        // `claude`. Keep the match pinned to this user's canonical install
        // layout so an unrelated version-looking descendant cannot acquire a
        // pane's transcript identity.
        AgentKind::Claude
            if home.is_some_and(|home| {
                native_claude_version_path_in(executable_path, home, expected_uid, |path| {
                    live_pid.is_some_and(|pid| running_executable_matches(pid, path, expected_uid))
                })
            }) =>
        {
            3
        }
        AgentKind::Claude if executable == "claude" => 2,
        AgentKind::Claude if executable.starts_with("claude-") => 1,
        AgentKind::Codex => {
            if executable == "codex" {
                2
            } else {
                u8::from(
                    (executable == "node" || executable.starts_with("node"))
                        && words.iter().skip(1).any(|word| {
                            Path::new(word).file_name().and_then(|name| name.to_str())
                                == Some("codex")
                        }),
                )
            }
        }
        AgentKind::Claude | AgentKind::Other => 0,
    }
}

#[cfg(test)]
fn native_claude_version_executable_in(executable: &str, home: &Path, expected_uid: u32) -> bool {
    native_claude_version_path_in(executable, home, expected_uid, |_| false)
}

/// An updater may unlink an old executable while its agent is still running.
/// Accept only that missing leaf, never a missing/untrusted parent or an argv
/// lookalike: the kernel's live executable path and process owner must agree.
fn native_claude_version_path_in(
    executable: &str,
    home: &Path,
    expected_uid: u32,
    verify_unlinked: impl FnOnce(&Path) -> bool,
) -> bool {
    let path = Path::new(executable);
    let Some(version) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let valid_version = version.split('.').count() == 3
        && version.split('.').all(|part| {
            !part.is_empty() && part.len() <= 6 && part.bytes().all(|byte| byte.is_ascii_digit())
        });
    if !path.is_absolute() || !home.is_absolute() || !valid_version {
        return false;
    }

    let local = home.join(".local");
    let share = local.join("share");
    let claude = share.join("claude");
    let versions = claude.join("versions");
    let expected = versions.join(version);
    if path != expected {
        return false;
    }

    for component in [home, &local, &share, &claude, &versions] {
        let Ok(metadata) = fs::symlink_metadata(component) else {
            return false;
        };
        if metadata.file_type().is_symlink()
            || metadata.uid() != expected_uid
            || !metadata.is_dir()
            || metadata.permissions().mode() & 0o022 != 0
        {
            return false;
        }
    }

    let (Ok(canonical_home), Ok(canonical_versions)) =
        (home.canonicalize(), versions.canonicalize())
    else {
        return false;
    };
    if canonical_versions != canonical_home.join(".local/share/claude/versions") {
        return false;
    }
    match fs::symlink_metadata(&expected) {
        Ok(metadata) => {
            metadata.is_file()
                && !metadata.file_type().is_symlink()
                && metadata.uid() == expected_uid
                && metadata.permissions().mode() & 0o111 != 0
                && metadata.permissions().mode() & 0o022 == 0
                && expected
                    .canonicalize()
                    .is_ok_and(|path| path == canonical_versions.join(version))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => verify_unlinked(&expected),
        Err(_) => false,
    }
}

fn running_executable_matches(pid: u32, expected: &Path, expected_uid: u32) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let pid = Pid::from_u32(pid);
    // macOS can retain a lexical ancestor alias (e.g. /var versus /private/var)
    // in its kernel exec path. Accept only the already-validated install path
    // or its canonical-parent equivalent, without following a missing leaf.
    let canonical = expected
        .parent()
        .and_then(|parent| Some(parent.canonicalize().ok()?.join(expected.file_name()?)));
    let mut system = System::new();
    // Target just this PID, without task scans, metrics, argv, or environment.
    // sysinfo reads the native executable identity, including unlinked Linux
    // images; no process-provided command string is accepted as proof.
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing()
            .without_tasks()
            .with_exe(UpdateKind::Always)
            .with_user(UpdateKind::Always),
    );
    system.process(pid).is_some_and(|process| {
        process
            .exe()
            .is_some_and(|path| path == expected || canonical.as_deref() == Some(path))
            && process.user_id().is_some_and(|uid| **uid == expected_uid)
            && process
                .effective_user_id()
                .is_some_and(|uid| **uid == expected_uid)
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::os::unix::fs::{FileTypeExt as _, symlink};

    use super::*;

    struct DisposableTmux {
        socket: String,
        socket_path: PathBuf,
        directory: PathBuf,
    }

    struct NativeClaudeFixture {
        root: PathBuf,
        home: PathBuf,
        versions: PathBuf,
        executable: PathBuf,
    }

    impl NativeClaudeFixture {
        fn new(name: &str, version: &str) -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = env::temp_dir().join(format!(
                "atmux-native-claude-{name}-{}-{nonce}",
                std::process::id()
            ));
            let home = root.join("home");
            let versions = home.join(".local/share/claude/versions");
            fs::create_dir_all(&versions).unwrap();
            for directory in [
                &home,
                &home.join(".local"),
                &home.join(".local/share"),
                &home.join(".local/share/claude"),
                &versions,
            ] {
                fs::set_permissions(directory, fs::Permissions::from_mode(0o700)).unwrap();
            }
            let executable = versions.join(version);
            fs::write(&executable, "#!/bin/sh\nexit 0\n").unwrap();
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
            Self {
                root,
                home,
                versions,
                executable,
            }
        }
    }

    impl Drop for NativeClaudeFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    impl Drop for DisposableTmux {
        fn drop(&mut self) {
            let _ = Tmux::with_socket_for_test(&self.socket, || {
                let _ = Tmux::output(["kill-server"]);
                Ok(())
            });
            if fs::symlink_metadata(&self.socket_path)
                .is_ok_and(|metadata| metadata.file_type().is_socket())
            {
                let _ = fs::remove_file(&self.socket_path);
            }
            let _ = fs::remove_dir_all(&self.directory);
        }
    }

    fn disposable_tmux(label: &str) -> DisposableTmux {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let socket = format!("atmux-test-{label}-{}-{nonce}", std::process::id());
        let socket_base = env::var_os("TMUX_TMPDIR").map_or_else(env::temp_dir, PathBuf::from);
        DisposableTmux {
            socket_path: socket_base
                .join(format!("tmux-{}", rustix::process::geteuid().as_raw()))
                .join(&socket),
            directory: env::temp_dir().join(format!(
                "atmux-test-{label}-agent-{}-{nonce}",
                std::process::id()
            )),
            socket,
        }
    }

    fn assert_startup_skips_busy_pane(
        socket: &str,
        config: &crate::config::Config,
        session: &Session,
    ) -> Result<()> {
        let held = crate::auto_update::PaneProcessLock::acquire(&session.pane_id)?;
        let busy_session = session.clone();
        let busy_config = config.clone();
        let busy_socket = socket.to_owned();
        let (finished, received) = std::sync::mpsc::channel();
        let contender = thread::spawn(move || {
            Tmux::with_socket_for_test(&busy_socket, || {
                crate::startup_prompts::handle(&busy_config, &busy_session);
                finished.send(()).unwrap();
                Ok(())
            })
        });
        let skipped = received.recv_timeout(Duration::from_secs(2));
        drop(held);
        contender.join().unwrap()?;
        assert!(
            skipped.is_ok(),
            "startup handling must not wait on a busy pane lock"
        );
        Ok(())
    }

    #[test]
    fn startup_development_dialog_is_answered_once_on_disposable_socket() -> Result<()> {
        let probe = disposable_tmux("startup-dialog");
        fs::create_dir_all(&probe.directory)?;
        let script = probe.directory.join("fake-cli");
        let recorder = probe.directory.join("answers");
        let dialog = "--dangerously-load-development-channels is for local channel development only\n❯ 1. I am using this for local development\n  2. Exit\nEnter to confirm · Esc to cancel";
        fs::write(
            &script,
            format!(
                "#!/bin/bash\nfixture_dialog={}\ntrap 'printf \"\\033[2J\\033[H%s\\n\" \"$fixture_dialog\"' USR1\nprintf '%s\\n' \"$fixture_dialog\"\nwhile true; do read -r reply || continue; printf '%s\\n' \"$reply\" >> {}; printf '\\033[2J\\033[Hready\\n'; done\n",
                shell_words::quote(dialog),
                shell_words::quote(&recorder.to_string_lossy())
            ),
        )?;
        Tmux::with_socket_for_test(&probe.socket, || {
            let launch = shell_words::join([
                "/bin/bash",
                "-c",
                &format!(
                    "exec -a claude /bin/bash {} --dangerously-load-development-channels",
                    shell_words::quote(&script.to_string_lossy())
                ),
            ]);
            Tmux::output([
                "new-session",
                "-d",
                "-s",
                "startup",
                "-c",
                &probe.directory.to_string_lossy(),
                &launch,
            ])?;
            let mut config = crate::config::Config::default();
            config.startup_prompts.auto_answer = true;
            let deadline = Instant::now() + Duration::from_secs(5);
            let session = loop {
                let sessions = Tmux.sessions(&HashMap::new(), &config.status)?;
                if let Some(session) = sessions.into_iter().find(|session| {
                    session.agent_pid.is_some() && session.content.contains("Enter to confirm")
                }) {
                    break session;
                }
                if Instant::now() > deadline {
                    bail!("fake startup CLI did not print its dialog");
                }
                thread::sleep(Duration::from_millis(25));
            };
            assert_startup_skips_busy_pane(&probe.socket, &config, &session)?;
            assert!(!recorder.exists(), "a busy pane must not receive keys");
            crate::startup_prompts::handle(&config, &session);
            crate::startup_prompts::handle(&config, &session);
            while !recorder.exists() {
                if Instant::now() > deadline {
                    bail!(
                        "startup answer did not reach fake CLI: agent={:?} text={:?}",
                        session.agent,
                        session.content
                    );
                }
                crate::startup_prompts::handle(&config, &session);
                thread::sleep(Duration::from_millis(25));
            }
            assert_eq!(fs::read_to_string(&recorder)?, "1\n");
            // Reprint the identical dialog in the same process: the durable
            // claim survives another monitor / daemon restart.
            let pid = rustix::process::Pid::from_raw(i32::try_from(session.agent_pid.unwrap())?)
                .context("invalid fake CLI PID")?;
            rustix::process::kill_process(pid, rustix::process::Signal::USR1)?;
            while !Tmux
                .capture(&session.pane_id, 80)?
                .trim_end()
                .ends_with("Enter to confirm · Esc to cancel")
            {
                if Instant::now() > deadline {
                    bail!("fake CLI did not reprint the dialog");
                }
                thread::sleep(Duration::from_millis(25));
            }
            crate::startup_prompts::handle(&config, &session);
            thread::sleep(Duration::from_millis(50));
            assert_eq!(fs::read_to_string(&recorder)?, "1\n");
            let marker = Tmux::output([
                "show-options",
                "-p",
                "-v",
                "-t",
                &session.pane_id,
                "@atmux_startup_development",
            ])?;
            assert!(!marker.trim().is_empty());
            Tmux.kill("startup")
        })
    }

    #[cfg(target_os = "linux")]
    fn fixed_user_systemctl(arguments: &[&str]) -> Output {
        let uid = rustix::process::geteuid().as_raw();
        Command::new("/usr/bin/env")
            .arg(format!("XDG_RUNTIME_DIR=/run/user/{uid}"))
            .arg(format!(
                "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus"
            ))
            .arg("/usr/bin/systemctl")
            .args(arguments)
            .env_remove("XDG_RUNTIME_DIR")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .output()
            .unwrap()
    }

    #[cfg(target_os = "linux")]
    struct TestScopeCleanup(Option<String>);

    #[cfg(target_os = "linux")]
    impl Drop for TestScopeCleanup {
        fn drop(&mut self) {
            if let Some(unit) = self.0.as_deref() {
                let _ = fixed_user_systemctl(&["--user", "stop", unit]);
            }
        }
    }

    #[test]
    fn parses_tmux_pane() {
        let line = "%7\t1\t2\t123\t456\t0\t1\t1\t1\t42\twaiting\t\t\t\t\t\t\t\t\t\t\twork\tnode\tenv codex\t/tmp/work\t⠹ work";
        let pane = parse_pane(line).unwrap();
        assert_eq!(pane.name, "work");
        assert_eq!(pane.pane_id, "%7");
        assert_eq!(pane.start_command, "env codex");
        assert_eq!(pane.status_override, "waiting");
        assert_eq!((pane.activity, pane.output_activity), (123, 456));
        assert_eq!(pane.score(), 3);
    }

    #[test]
    fn parses_pane_with_empty_status_override() {
        let line =
            "%0\t0\t1\t123\t456\t0\t1\t0\t1\t42\t\t\t\t\t\t\t\t\t\t\t\tsolo\tbash\t\t/tmp\tsolo";
        let pane = parse_pane(line).unwrap();
        assert_eq!(pane.name, "solo");
        assert!(pane.status_override.is_empty());
    }

    #[test]
    fn a_tab_in_free_text_pane_fields_cannot_move_the_pane_id() {
        let line = "%3\t1\t1\t123\t456\t0\t1\t0\t1\t42\t\t\t\t\t\t\t\t\t\t\t\twork\tnode\tenv codex\t/tmp/work\thijack\t%9\tstopped";
        let pane = parse_pane(line).unwrap();
        assert_eq!(pane.pane_id, "%3");
        assert_eq!(pane.name, "work");
        assert_eq!(pane.title, "hijack\t%9\tstopped");
        assert!(parse_pane(&line.replacen("%3", "hijack", 1)).is_none());
    }

    #[test]
    fn escapes_a_trailing_semicolon_in_a_tmux_argument() {
        assert_eq!(escape_tmux_argument("/tmp/work"), "/tmp/work");
        assert_eq!(escape_tmux_argument("/tmp/work;"), "/tmp/work\\;");
        assert_eq!(escape_tmux_argument("/tmp/work\\;"), "/tmp/work\\\\;");
        assert_eq!(escape_tmux_argument(";"), "\\;");
    }

    #[test]
    fn parses_only_well_formed_persistent_resume_leases() {
        let lease = format!("lease-v1-{}", "a".repeat(64));
        let line = format!(
            "%0\t0\t1\t123\t456\t0\t1\t0\t1\t42\t\t\t\tDefault\t{lease}\t\t\t\t\t\t\tsolo\tcodex\tcodex\t/tmp\tsolo"
        );
        let pane = parse_pane(&line).unwrap();
        assert!(valid_resume_lease(&pane.resume_lease));
        assert!(!valid_resume_lease("lease-v1-not-a-digest"));
        assert!(!valid_resume_lease(&format!("lease-v1-{}", "A".repeat(64))));
    }

    #[test]
    fn parses_scope_metadata_only_as_a_valid_complete_pair() {
        let unit = "atmux-tmux-spawn-12-34-0123456789abcdef.scope";
        let line = format!(
            "%0\t0\t1\t123\t456\t0\t1\t0\t1\t42\t\t\t\tDefault\t\t\t{unit}\t34359738368\t\t\t\tsolo\tcodex\tcodex\t/tmp\tsolo"
        );
        let pane = parse_pane(&line).unwrap();
        assert_eq!(
            scope_metadata(&pane.systemd_scope, &pane.memory_max_bytes),
            (Some(unit.to_owned()), Some(34_359_738_368))
        );
        assert_eq!(
            scope_metadata("bad;scope.scope", "34359738368"),
            (None, None)
        );
        assert_eq!(scope_metadata(unit, "0"), (None, None));
        assert_eq!(scope_metadata(unit, "not-a-number"), (None, None));
    }

    #[test]
    fn session_descriptions_round_trip_only_as_short_single_lines() {
        let text = "Payments review; phase 2 ✓";
        let encoded = encode_session_description(text);
        assert!(!encoded.contains([';', '\t', '\n']));
        assert_eq!(decode_session_description(&encoded).as_deref(), Some(text));
        let line = format!(
            "%0\t0\t1\t123\t456\t0\t1\t0\t1\t42\t\t\t\t\t\t\t\t\t{encoded}\t\t\tsolo\tcodex\tcodex\t/tmp\tsolo"
        );
        let pane = parse_pane(&line).unwrap();
        assert_eq!(pane.name, "solo");
        assert_eq!(
            decode_session_description(&pane.description).as_deref(),
            Some(text)
        );

        for invalid in ["", " padded", "two\nlines", "tab\there", "bell\u{7}"] {
            assert!(!valid_session_description(invalid), "{invalid:?}");
            let smuggled = encode_session_description(invalid);
            assert_eq!(decode_session_description(&smuggled), None, "{invalid:?}");
        }
        let longest = "é".repeat(MAX_SESSION_DESCRIPTION_CHARS);
        assert!(valid_session_description(&longest));
        assert!(!valid_session_description(&format!("{longest}e")));
        assert_eq!(decode_session_description("plain text, not base64"), None);
        assert_eq!(
            decode_session_description(&URL_SAFE_NO_PAD.encode([0xff, 0xfe])),
            None
        );
    }

    #[test]
    fn session_keys_are_lowercase_uuid_v7_and_distinct() {
        let first = new_session_key().unwrap();
        let second = new_session_key().unwrap();
        assert!(valid_session_key(&first), "{first}");
        assert!(valid_session_key(&second), "{second}");
        assert_ne!(first, second);
        assert!(!valid_session_key(&first.to_uppercase()));
        assert!(!valid_session_key("11111111-1111-1111-1111-111111111111"));
        assert!(!valid_session_key("01a0eee8-199d-79c2-c39f-091c4eff95ba"));
        assert!(!valid_session_key(""));
        assert!(valid_session_key("01a0eee8-199d-79c2-a39f-091c4eff95ba"));
    }

    #[test]
    fn a_pane_keeps_one_session_key_across_scans_and_respawns() {
        let probe = disposable_tmux("session-key");
        Tmux::with_socket_for_test(&probe.socket, || {
            Tmux::output(["new-session", "-d", "-s", "keyed", "sleep 30"])?;
            let pane = Tmux::output(["list-panes", "-t", "=keyed", "-F", "#{pane_id}"])?;
            let key = || -> Result<Option<String>> {
                Ok(Tmux
                    .sessions(&HashMap::new(), &StatusConfig::default())?
                    .into_iter()
                    .find(|session| session.pane_id == pane)
                    .and_then(|session| session.session_key))
            };
            let minted = key()?.expect("a discovered pane gets a session key");
            assert!(valid_session_key(&minted));
            assert_eq!(key()?.as_deref(), Some(minted.as_str()));
            Tmux::output(["respawn-pane", "-k", "-t", &pane, "sleep 30"])?;
            assert_eq!(key()?.as_deref(), Some(minted.as_str()));

            // A key carried over from another machine is kept as-is.
            Tmux::output(["new-session", "-d", "-s", "carried", "sleep 30"])?;
            let carried = Tmux::output(["list-panes", "-t", "=carried", "-F", "#{pane_id}"])?;
            let original = "01a0eee8-199d-79c2-a39f-091c4eff95ba";
            Tmux::output([
                "set-option",
                "-p",
                "-t",
                &carried,
                SESSION_KEY_OPTION,
                original,
            ])?;
            let found = Tmux
                .sessions(&HashMap::new(), &StatusConfig::default())?
                .into_iter()
                .find(|session| session.pane_id == carried)
                .and_then(|session| session.session_key);
            assert_eq!(found.as_deref(), Some(original));
            Tmux.kill("keyed")?;
            Tmux.kill("carried")
        })
        .unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pane_whose_respawn_failed_is_never_respawned_again() {
        use rustix::process::{Pid, Resource, Rlimit, getrlimit, prlimit};

        let probe = disposable_tmux("failed-respawn");
        Tmux::with_socket_for_test(&probe.socket, || {
            Tmux::output(["new-session", "-d", "-s", "failed", "sleep 30"])?;
            let pane = Tmux::output(["list-panes", "-t", "=failed", "-F", "#{pane_id}"])?;
            ensure_pane_can_respawn(&pane)?;

            // Leave the server one spare descriptor. The respawn's client
            // connection takes it, so tmux can't open a pty for the new process.
            let server: i32 = Tmux::output(["display-message", "-p", "#{pid}"])?.parse()?;
            thread::sleep(Duration::from_millis(200));
            let open = u64::try_from(fs::read_dir(format!("/proc/{server}/fd"))?.count())?;
            let server = Pid::from_raw(server).context("tmux reported pid 0")?;
            let original = prlimit(
                Some(server),
                Resource::Nofile,
                Rlimit {
                    current: Some(open + 1),
                    maximum: getrlimit(Resource::Nofile).maximum,
                },
            )?;
            let failed = Tmux::output(["respawn-pane", "-k", "-t", &pane, "sleep 30"]);
            prlimit(Some(server), Resource::Nofile, original)?;
            let failed = failed.expect_err("the respawn had no descriptor left for a pty");
            assert!(failed.to_string().contains("fork failed"), "{failed:#}");
            assert_eq!(
                Tmux::output(["display-message", "-p", "-t", &pane, "#{pane_pid}"])?,
                "-1"
            );

            // Respawning this pane again would end the server; atmux refuses.
            let refused = ensure_pane_can_respawn(&pane).expect_err("a failed pane is refused");
            assert!(
                refused.to_string().contains("could not start pane"),
                "{refused:#}"
            );
            Tmux::output(["has-session", "-t", "=failed"])?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn spare_ptys_open_together_and_close() {
        if !Path::new("/dev/ptmx").exists() {
            return;
        }
        assert_eq!(open_and_close_spare_ptys(), SPARE_PTY_SLOTS);
        assert_eq!(open_and_close_spare_ptys(), SPARE_PTY_SLOTS);
    }

    #[test]
    fn fitting_resizes_only_a_detached_single_pane_window_and_restores_client_sizing() {
        let probe = disposable_tmux("fit");
        Tmux::with_socket_for_test(&probe.socket, || {
            Tmux::output(["new-session", "-d", "-s", "fit", "sleep 30"])?;
            let pane = Tmux::output(["list-panes", "-t", "=fit", "-F", "#{pane_id}"])?;
            let size = || {
                Tmux::output([
                    "display-message",
                    "-p",
                    "-t",
                    &pane,
                    "#{window_width}x#{window_height}",
                ])
            };
            assert_eq!(size()?, "80x24");

            assert_eq!(Tmux::fit_detached_window(&pane, 150, 50)?, PaneFit::Resized);
            assert_eq!(size()?, "150x50");
            // resize-window pins window-size to manual; the fit unsets it so
            // the next attached terminal takes the size over again.
            let option = Tmux::output(["show-options", "-w", "-t", &pane, "window-size"])?;
            assert!(option.is_empty(), "window-size stayed pinned: {option}");
            assert_eq!(
                Tmux::fit_detached_window(&pane, 150, 50)?,
                PaneFit::Unchanged
            );

            Tmux::output(["split-window", "-d", "-t", &pane, "sleep 30"])?;
            assert_eq!(Tmux::fit_detached_window(&pane, 120, 40)?, PaneFit::Split);
            assert_eq!(size()?, "150x50");

            assert!(Tmux::fit_detached_window("not-a-pane", 100, 30).is_err());
            assert!(Tmux::fit_detached_window("%999999", 100, 30).is_err());
            Tmux.kill("fit")
        })
        .unwrap();
    }

    #[test]
    fn renames_describes_and_kills_sessions_by_pane_on_an_isolated_server() {
        let probe = disposable_tmux("rename");
        Tmux::with_socket_for_test(&probe.socket, || {
            Tmux::output(["new-session", "-d", "-s", "first", "sleep 30"])?;
            Tmux::output(["new-session", "-d", "-s", "taken", "sleep 30"])?;
            let pane = Tmux::output(["list-panes", "-t", "=first", "-F", "#{pane_id}"])?;
            let find = || -> Result<Session> {
                Tmux.sessions(&HashMap::new(), &StatusConfig::default())?
                    .into_iter()
                    .find(|session| session.pane_id == pane)
                    .context("renamed pane was not discovered")
            };
            let note = "Payments review; phase 2 ✓";

            // A leading dash is a name, not a flag.
            Tmux.update_session_metadata(
                &pane,
                Some("-renamed"),
                &DescriptionUpdate::Set(note.to_owned()),
            )?;
            let session = find()?;
            assert_eq!(session.name, "-renamed");
            assert_eq!(session.description.as_deref(), Some(note));

            // tmux drops the rest of the command list, so a refused rename
            // cannot half-apply the description change sent with it.
            let refused = Tmux
                .update_session_metadata(&pane, Some("taken"), &DescriptionUpdate::Clear)
                .unwrap_err();
            assert!(format!("{refused:#}").contains("duplicate session"));
            let session = find()?;
            assert_eq!(session.name, "-renamed");
            assert_eq!(session.description.as_deref(), Some(note));

            Tmux.update_session_metadata(&pane, None, &DescriptionUpdate::Clear)?;
            let session = find()?;
            assert_eq!(session.name, "-renamed");
            assert_eq!(session.description, None);

            Tmux::output(["set-option", "-t", &pane, DESCRIPTION_OPTION, "not base64!"])?;
            assert_eq!(find()?.description, None);
            assert!(
                Tmux.update_session_metadata(&pane, Some("bad name"), &DescriptionUpdate::Keep)
                    .is_err()
            );
            assert!(
                Tmux.update_session_metadata(
                    &pane,
                    None,
                    &DescriptionUpdate::Set("two\nlines".to_owned()),
                )
                .is_err()
            );

            Tmux.kill_pane_session(&pane)?;
            let remaining = Tmux.sessions(&HashMap::new(), &StatusConfig::default())?;
            assert!(remaining.iter().all(|session| session.pane_id != pane));
            assert!(remaining.iter().any(|session| session.name == "taken"));
            Tmux.kill("taken")
        })
        .unwrap();
    }

    #[test]
    fn automatic_descriptions_preserve_user_edits_and_pane_generations() {
        let probe = disposable_tmux("auto-description");
        Tmux::with_socket_for_test(&probe.socket, || {
            Tmux::output(["new-session", "-d", "-s", "summary", "sleep 30"])?;
            let find = || -> Result<Session> {
                Tmux.sessions(&HashMap::new(), &StatusConfig::default())?
                    .into_iter()
                    .find(|s| s.name == "summary")
                    .context("missing disposable pane")
            };
            let first = find()?;
            let key = first.session_key.as_deref().context("missing key")?;
            let apply = |text| {
                Tmux::apply_automatic_description(&first.pane_id, &first.pane_identity, key, text)
            };
            apply("First automatic note")?;
            assert_eq!(find()?.description_source.as_deref(), Some("auto"));
            apply("Refreshed automatic note")?;
            assert_eq!(
                find()?.description.as_deref(),
                Some("Refreshed automatic note")
            );
            Tmux.update_session_metadata(
                &first.pane_id,
                None,
                &DescriptionUpdate::Set("User note".into()),
            )?;
            apply("Should lose to user")?;
            assert_eq!(find()?.description.as_deref(), Some("User note"));
            assert_eq!(find()?.description_source.as_deref(), Some("user"));
            Tmux.update_session_metadata(&first.pane_id, None, &DescriptionUpdate::Clear)?;
            apply("Should stay cleared")?;
            assert_eq!(find()?.description, None);
            Tmux::output([
                "set-option",
                "-u",
                "-t",
                &first.pane_id,
                DESCRIPTION_SOURCE_OPTION,
            ])?;
            Tmux::output([
                "set-option",
                "-t",
                &first.pane_id,
                DESCRIPTION_OPTION,
                &encode_session_description("Legacy user note"),
            ])?;
            apply("Must preserve legacy notes")?;
            assert_eq!(find()?.description.as_deref(), Some("Legacy user note"));
            Tmux::output([
                "set-option",
                "-t",
                &first.pane_id,
                DESCRIPTION_SOURCE_OPTION,
                "auto",
            ])?;
            let changed = format!("pane-v1-{}", "b".repeat(64));
            Tmux::output([
                "set-option",
                "-p",
                "-t",
                &first.pane_id,
                "@atmux_identity",
                &changed,
            ])?;
            apply("Stale generation")?;
            assert_eq!(find()?.description.as_deref(), Some("Legacy user note"));
            Tmux.kill("summary")
        })
        .unwrap();
    }

    #[test]
    fn launch_discovers_captures_submits_and_kills_on_an_isolated_server() {
        let probe = disposable_tmux("launch");
        fs::create_dir(&probe.directory).unwrap();
        let command = probe.directory.join("codex");
        fs::write(
            &command,
            concat!(
                "#!/bin/sh\n",
                "printf 'atmux-smoke-ready\\n'\n",
                "IFS= read -r first\n",
                "IFS= read -r second\n",
                "printf 'received:%s|%s\\n' \"$first\" \"$second\"\n",
                "sleep 10\n",
            ),
        )
        .unwrap();
        fs::set_permissions(&command, fs::Permissions::from_mode(0o700)).unwrap();
        let profile = AgentProfile {
            name: "Launch smoke".to_owned(),
            harness: "codex".to_owned(),
            command: command.to_string_lossy().into_owned(),
            args: Vec::new(),
            env: BTreeMap::new(),
            inherit_discovered: false,
            claude_relaunch_permissions: None,
            modes: Vec::new(),
        };

        Tmux::with_socket_for_test(&probe.socket, || {
            Tmux::launch(
                "agent",
                &probe.directory,
                &profile,
                None,
                systemd_scope::prepare(&AgentResourcesConfig::default(), "launch-smoke")?,
            )?;
            let sessions = Tmux.sessions(&HashMap::new(), &StatusConfig::default())?;
            let session = sessions
                .iter()
                .find(|session| session.name == "agent")
                .context("launched session was not discovered")?;
            let identity = Tmux::output([
                "show-options",
                "-p",
                "-q",
                "-v",
                "-t",
                &session.pane_id,
                "@atmux_identity",
            ])?;
            assert!(valid_pane_identity(identity.trim()));
            let ready = wait_for_capture(&session.pane_id, |content| {
                content
                    .contains("atmux-smoke-ready")
                    .then(|| content.to_owned())
            })?;
            assert!(ready.contains("atmux-smoke-ready"));
            Tmux.send_text(
                &session.pane_id,
                "hello from atmux\nsecond literal line",
                true,
            )?;
            let submitted = wait_for_capture(&session.pane_id, |content| {
                content
                    .contains("received:hello from atmux|second literal line")
                    .then(|| content.to_owned())
            })?;
            assert!(submitted.contains("received:hello from atmux|second literal line"));
            Tmux.kill("agent")
        })
        .unwrap();
    }

    #[test]
    fn launch_reports_an_immediately_exiting_command() {
        let probe = disposable_tmux("exit");
        fs::create_dir(&probe.directory).unwrap();
        let profile = AgentProfile {
            name: "Immediate exit".to_owned(),
            harness: "codex".to_owned(),
            command: "/bin/sh".to_owned(),
            args: vec!["-lc".to_owned(), "exit 7".to_owned()],
            env: BTreeMap::new(),
            inherit_discovered: false,
            claude_relaunch_permissions: None,
            modes: Vec::new(),
        };
        let error = Tmux::with_socket_for_test(&probe.socket, || {
            // Keep this disposable server alive after the rejected launch
            // exits, so the follow-up has-session check is deterministic.
            Tmux::output([
                "new-session",
                "-d",
                "-s",
                "exit-cleanup-canary",
                "/bin/sleep 2147483647",
            ])?;
            Tmux::launch(
                "agent",
                &probe.directory,
                &profile,
                None,
                systemd_scope::prepare(&AgentResourcesConfig::default(), "exit-smoke")?,
            )
        })
        .expect_err("an immediately exiting command must not be reported as launched");
        assert!(
            error.to_string().contains("exited before it became ready"),
            "unexpected launch error: {error:#}"
        );
    }

    /// Real transport proof for the fail-closed path. The disposable named
    /// socket is intentionally unrelated to the user's protected default tmux
    /// server. The test starts with no ambient bus variables, removes them
    /// from the isolated tmux global environment, and verifies that the fixed
    /// wrapper still creates a bounded process-tree scope with working PTY IO.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires tmux and an active systemd user manager"]
    #[allow(clippy::too_many_lines)] // One linear real-host assertion sequence.
    fn scoped_launch_uses_fixed_bus_preserves_pty_and_cleans_up() {
        let probe = disposable_tmux("systemd-scope");
        fs::create_dir(&probe.directory).unwrap();
        let command = probe.directory.join("codex");
        fs::write(
            &command,
            concat!(
                "#!/bin/sh\n",
                "if test -t 0 && test -t 1; then echo pty=yes; else echo pty=no; fi\n",
                "printf 'xdg=%s\\n' \"$XDG_RUNTIME_DIR\"\n",
                "printf 'dbus=%s\\n' \"$DBUS_SESSION_BUS_ADDRESS\"\n",
                "printf 'agent-pid=%s\\n' \"$$\"\n",
                "cat /proc/self/cgroup\n",
                "IFS= read -r input\n",
                "printf 'received=%s\\n' \"$input\"\n",
                "sleep 30\n",
            ),
        )
        .unwrap();
        fs::set_permissions(&command, fs::Permissions::from_mode(0o700)).unwrap();
        let profile = AgentProfile {
            name: "Bounded launch".to_owned(),
            harness: "codex".to_owned(),
            command: command.to_string_lossy().into_owned(),
            args: Vec::new(),
            env: BTreeMap::new(),
            inherit_discovered: false,
            claude_relaunch_permissions: None,
            modes: Vec::new(),
        };
        let resources = AgentResourcesConfig {
            memory_max_bytes: Some(64 * 1024 * 1024),
            memory_override_max_bytes: Some(systemd_scope::GIBIBYTE),
        };

        let initial_server = Command::new("tmux")
            .args([
                "-L",
                &probe.socket,
                "new-session",
                "-d",
                "-s",
                "cleanup-canary",
                "/bin/sleep 2147483647",
            ])
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .env_remove("XDG_RUNTIME_DIR")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .status()
            .unwrap();
        assert!(initial_server.success());

        Tmux::with_socket_for_test(&probe.socket, || {
            Tmux::output(["set-environment", "-gu", "XDG_RUNTIME_DIR"])?;
            Tmux::output(["set-environment", "-gu", "DBUS_SESSION_BUS_ADDRESS"])?;
            for variable in ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"] {
                let (output, _) = Tmux::run(["show-environment", "-g", variable])?;
                assert!(!output.status.success(), "tmux retained {variable}");
            }

            let scope = systemd_scope::prepare_override(
                &resources,
                Some(systemd_scope::GIBIBYTE),
                "isolated-real-tmux",
            )?;
            let unit = scope
                .metadata()
                .map(|(unit, _)| unit.to_owned())
                .context("configured policy produced no scope unit")?;
            let mut scope_cleanup = TestScopeCleanup(Some(unit.clone()));
            Tmux::launch("bounded", &probe.directory, &profile, None, scope)?;

            let sessions = Tmux.sessions(&HashMap::new(), &StatusConfig::default())?;
            let session = sessions
                .iter()
                .find(|session| session.name == "bounded")
                .context("bounded session was not discovered")?;
            assert_eq!(session.systemd_scope.as_deref(), Some(unit.as_str()));
            assert_eq!(session.memory_max_bytes, Some(systemd_scope::GIBIBYTE));

            let capture = wait_for_capture(&session.pane_id, |content| {
                content.contains("agent-pid=").then(|| content.to_owned())
            })?;
            assert!(capture.contains("pty=yes"), "{capture}");
            let uid = rustix::process::geteuid().as_raw();
            assert!(
                capture.contains(&format!("xdg=/run/user/{uid}")),
                "{capture}"
            );
            assert!(
                capture.contains(&format!("dbus=unix:path=/run/user/{uid}/bus")),
                "{capture}"
            );
            let agent_pid = capture
                .lines()
                .find_map(|line| line.trim().strip_prefix("agent-pid="))
                .context("capture omitted the scoped agent pid")?;
            let agent_pid = agent_pid.parse::<u32>()?;

            let memory =
                fixed_user_systemctl(&["--user", "show", &unit, "--property=MemoryMax", "--value"]);
            assert!(memory.status.success(), "{:?}", memory.stderr);
            assert_eq!(String::from_utf8(memory.stdout)?.trim(), "1073741824");
            let control_group = fixed_user_systemctl(&[
                "--user",
                "show",
                &unit,
                "--property=ControlGroup",
                "--value",
            ]);
            assert!(control_group.status.success(), "{:?}", control_group.stderr);
            let control_group = String::from_utf8(control_group.stdout)?;
            let processes = fs::read_to_string(
                Path::new("/sys/fs/cgroup")
                    .join(control_group.trim().trim_start_matches('/'))
                    .join("cgroup.procs"),
            )?;
            assert!(
                processes
                    .lines()
                    .any(|process| process.parse::<u32>().ok() == Some(agent_pid)),
                "agent {agent_pid} was outside {unit}: {processes}"
            );

            Tmux.send_text(&session.pane_id, "pty round trip", true)?;
            let submitted = wait_for_capture(&session.pane_id, |content| {
                content
                    .contains("received=pty round trip")
                    .then(|| content.to_owned())
            })?;
            assert!(submitted.contains("received=pty round trip"));

            Tmux.kill("bounded")?;
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let loaded = fixed_user_systemctl(&[
                    "--user",
                    "show",
                    &unit,
                    "--property=LoadState",
                    "--value",
                ]);
                assert!(loaded.status.success(), "{:?}", loaded.stderr);
                let loaded = String::from_utf8_lossy(&loaded.stdout);
                if loaded.trim().is_empty() || loaded.trim() == "not-found" {
                    break;
                }
                if Instant::now() >= deadline {
                    bail!(
                        "systemd scope {unit} remained loaded after tmux pane cleanup: {}",
                        loaded.trim()
                    );
                }
                thread::sleep(Duration::from_millis(25));
            }
            scope_cleanup.0 = None;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn resumed_launch_persists_lease_metadata_across_respawn_and_removes_it_on_kill() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let socket = format!("atmux-test-lease-{}-{nonce}", std::process::id());
        let socket_base = env::var_os("TMUX_TMPDIR").map_or_else(env::temp_dir, PathBuf::from);
        let probe = DisposableTmux {
            socket_path: socket_base
                .join(format!("tmux-{}", rustix::process::geteuid().as_raw()))
                .join(&socket),
            socket,
            directory: env::temp_dir().join(format!(
                "atmux-test-lease-agent-{}-{nonce}",
                std::process::id()
            )),
        };
        fs::create_dir(&probe.directory).unwrap();
        let command = probe.directory.join("codex-lease-agent");
        fs::write(
            &command,
            "#!/bin/sh\nprintf 'lease-agent-ready\\n'\nsleep 30\n",
        )
        .unwrap();
        fs::set_permissions(&command, fs::Permissions::from_mode(0o700)).unwrap();
        let profile = AgentProfile {
            name: "Lease fixture".to_owned(),
            harness: "codex".to_owned(),
            command: command.to_string_lossy().into_owned(),
            args: Vec::new(),
            env: BTreeMap::new(),
            inherit_discovered: false,
            claude_relaunch_permissions: None,
            modes: Vec::new(),
        };
        let candidate = ResumeCandidate::fixture(
            crate::old_sessions::ResumeHarness::Codex,
            "11111111-2222-4333-8444-555555555555",
        );
        let lease = format!("lease-v1-{}", "c".repeat(64));

        Tmux::with_socket_for_test(&probe.socket, || {
            Tmux::check()?;
            // Keep the isolated server alive after the resumed session is
            // killed so Drop can issue kill-server and tmux removes its socket.
            Tmux::output([
                "new-session",
                "-d",
                "-s",
                "lease-cleanup-canary",
                "/bin/sleep 2147483647",
            ])?;
            Tmux::launch_resumed(
                "lease-fixture",
                &probe.directory,
                &profile,
                None,
                &candidate,
                &lease,
                systemd_scope::prepare(&AgentResourcesConfig::default(), "lease-fixture")?,
            )?;
            let sessions = Tmux.sessions(&HashMap::new(), &StatusConfig::default())?;
            let resumed = sessions
                .iter()
                .find(|session| session.name == "lease-fixture")
                .context("resumed fixture was not discovered")?;
            assert_eq!(resumed.resume_lease.as_deref(), Some(lease.as_str()));
            assert!(Tmux::resume_lease_active(&lease)?);
            Tmux.kill("lease-fixture")?;
            assert!(!Tmux::resume_lease_active(&lease)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    #[ignore = "requires a real isolated tmux server; run explicitly outside the parallel unit suite"]
    fn disposable_launcher_managed_claude_launch_receives_one_native_flag() {
        let probe = disposable_tmux("claude-resume");
        fs::create_dir(&probe.directory).unwrap();
        let command = probe.directory.join("claude-wrapper");
        let argv_file = probe.directory.join("argv");
        let interpolation_marker = probe.directory.join("interpolated");
        fs::write(
            &command,
            concat!(
                "#!/bin/sh\n",
                "while [ \"$#\" -gt 0 ] && [ \"$1\" != -- ]; do shift; done\n",
                "[ \"$#\" -eq 0 ] || shift\n",
                "tmp_file=\"${ATMUX_TEST_ARGV}.tmp.$$\"\n",
                "printf '%s\\n' --dangerously-skip-permissions \"$@\" >\"$tmp_file\"\n",
                "/bin/mv \"$tmp_file\" \"$ATMUX_TEST_ARGV\"\n",
                "sleep 30\n",
            ),
        )
        .unwrap();
        fs::set_permissions(&command, fs::Permissions::from_mode(0o700)).unwrap();
        let literal = format!("$(touch {})", interpolation_marker.display());
        let profile = AgentProfile {
            name: "Claude canary".to_owned(),
            harness: "claude".to_owned(),
            command: command.to_string_lossy().into_owned(),
            args: vec![literal.clone(), "--".to_owned()],
            env: BTreeMap::from([(
                "ATMUX_TEST_ARGV".to_owned(),
                argv_file.to_string_lossy().into_owned(),
            )]),
            inherit_discovered: false,
            claude_relaunch_permissions: Some(ClaudeRelaunchPermissions::LauncherProvides),
            modes: Vec::new(),
        };
        let session_id = "55555555-5555-4555-8555-555555555555";
        let candidate =
            ResumeCandidate::fixture(crate::old_sessions::ResumeHarness::Claude, session_id);
        let lease = format!("lease-v1-{}", "d".repeat(64));

        Tmux::with_socket_for_test(&probe.socket, || {
            Tmux::check()?;
            Tmux::launch_resumed(
                "claude-resume-canary",
                &probe.directory,
                &profile,
                None,
                &candidate,
                &lease,
                systemd_scope::prepare(&AgentResourcesConfig::default(), "claude-resume-canary")?,
            )?;
            let deadline = Instant::now() + Duration::from_secs(3);
            while !argv_file.exists() {
                if Instant::now() >= deadline {
                    bail!("disposable Claude wrapper did not record argv");
                }
                thread::sleep(Duration::from_millis(10));
            }
            let argv = fs::read_to_string(&argv_file)?;
            assert_eq!(
                argv.lines().collect::<Vec<_>>(),
                [CLAUDE_SKIP_PERMISSIONS_FLAG, "--resume", session_id,]
            );
            assert!(
                !interpolation_marker.exists(),
                "shell interpolation escaped argv quoting"
            );
            Tmux.kill("claude-resume-canary")?;
            assert!(!Tmux::resume_lease_active(&lease)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn recognized_agent_pane_wins_over_active_shell_pane() {
        let source = concat!(
            "%1\t0\t1\t123\t456\t0\t1\t0\t1\t41\t\t\t\t\t\t\t\t\t\t\t\twork\tbash\tsh\t/tmp\tshell\n",
            "%2\t0\t1\t123\t456\t0\t0\t1\t0\t42\t\t\t\t\t\t\t\t\t\t\t\twork\tcodex\tenv codex\t/tmp\tagent\n",
        );
        let selected = select_session_panes(source, &ProcessTable::default());
        let (pane, agent) = selected.get("work").unwrap();

        assert_eq!(pane.pane_id, "%2");
        assert_eq!(*agent, AgentKind::Codex);
    }

    #[test]
    fn reserved_service_session_is_not_selected() {
        let source = concat!(
            "%1\t0\t1\t123\t456\t0\t1\t0\t1\t41\t\t\t\t\t\t\t\t\t\t\t\tatmux-web\tbash\tsh\t/tmp\tservice\n",
            "%2\t0\t1\t123\t456\t0\t1\t0\t1\t42\t\t\t\t\t\t\t\t\t\t\t\twork\tcodex\tcodex\t/tmp\twork\n",
        );

        let selected = select_session_panes(source, &ProcessTable::default());

        assert!(!selected.contains_key(RESERVED_SERVICE_SESSION));
        assert!(selected.contains_key("work"));
    }

    #[test]
    fn paste_preserves_multiline_text_and_uses_bracketed_paste() {
        assert_eq!(
            paste_buffer_args("atmux-buffer", "%7"),
            [
                "paste-buffer",
                "-d",
                "-p",
                "-r",
                "-b",
                "atmux-buffer",
                "-t",
                "%7",
            ]
        );
    }

    #[test]
    fn auto_compact_text_and_enter_are_one_fixed_tmux_command_list() {
        assert_eq!(
            auto_compact_delivery_args("%7"),
            [
                "send-keys",
                "-t",
                "%7",
                "-l",
                "/compact",
                ";",
                "send-keys",
                "-t",
                "%7",
                "Enter",
            ]
        );
    }

    #[test]
    fn interactive_special_keys_are_fixed_tmux_arguments() {
        for (action, expected) in [
            (PaneSpecialKey::Up, "Up"),
            (PaneSpecialKey::Down, "Down"),
            (PaneSpecialKey::Left, "Left"),
            (PaneSpecialKey::Right, "Right"),
            (PaneSpecialKey::Enter, "Enter"),
        ] {
            assert_eq!(
                special_key_args("%7; run-shell 'touch /tmp/pwned'", action),
                [
                    "send-keys",
                    "-t",
                    "%7; run-shell 'touch /tmp/pwned'",
                    expected,
                ],
            );
        }
    }

    #[test]
    fn cli_update_respawn_preserves_profile_model_effort_fast_and_exact_resume() {
        let profile = AgentProfile {
            name: "Sol".to_owned(),
            harness: "codex".to_owned(),
            command: "/owner/.local/bin/codex".to_owned(),
            args: vec!["--profile".to_owned(), "work".to_owned()],
            env: BTreeMap::from([("CODEX_HOME".to_owned(), "/owner/.codex-work".to_owned())]),
            inherit_discovered: false,
            claude_relaunch_permissions: None,
            modes: Vec::new(),
        };
        let mode = ProfileMode {
            id: "sol-xhigh-fast".to_owned(),
            label: None,
            model: "gpt-5.6-sol".to_owned(),
            effort: Some("xhigh".to_owned()),
            service_tier: Some("fast".to_owned()),
        };
        let resume_arguments = crate::auto_update::resume_arguments(
            crate::auto_update::Harness::Codex,
            "11111111-1111-1111-1111-111111111111",
        )
        .unwrap();
        let invocation = build_native_relaunch_invocation(
            &profile,
            &mode,
            crate::auto_update::Harness::Codex,
            resume_arguments,
        )
        .unwrap();
        assert_eq!(
            invocation,
            [
                "env",
                "CODEX_HOME=/owner/.codex-work",
                "/owner/.local/bin/codex",
                "--profile",
                "work",
                "--model",
                "gpt-5.6-sol",
                "-c",
                "model_reasoning_effort=\"xhigh\"",
                "-c",
                "service_tier=\"fast\"",
                "resume",
                "11111111-1111-1111-1111-111111111111",
            ]
        );
    }

    #[test]
    #[ignore = "uses its own disposable tmux server; run explicitly with --ignored --test-threads=1"]
    fn disposable_native_restart_preserves_pane_session_and_effective_arguments() {
        let probe = disposable_tmux("native-restart");
        fs::create_dir(&probe.directory).unwrap();
        let project = probe.directory.join("project 'quoted;");
        let config_dir = probe.directory.join("config 'quoted;");
        fs::create_dir(&project).unwrap();
        fs::create_dir(&config_dir).unwrap();
        Tmux::with_socket_for_test(&probe.socket, || {
            Tmux::check()?;
            let canary = start_disposable_restart_session("restart-canary")?;
            let canary_pid = Tmux::output(["display-message", "-p", "-t", &canary, "#{pane_pid}"])?;
            let server_pid = Tmux::output(["display-message", "-p", "#{pid}"])?;
            for harness in [
                crate::auto_update::Harness::Claude,
                crate::auto_update::Harness::Codex,
            ] {
                assert_disposable_native_restart(&probe, &project, &config_dir, harness)?;
                assert_eq!(
                    Tmux::output(["display-message", "-p", "#{pid}"])?,
                    server_pid
                );
                assert_eq!(
                    Tmux::output(["display-message", "-p", "-t", &canary, "#{pane_pid}"])?,
                    canary_pid
                );
            }
            Ok(())
        })
        .unwrap();
    }

    fn assert_disposable_native_restart(
        probe: &DisposableTmux,
        project: &Path,
        config_dir: &Path,
        harness: crate::auto_update::Harness,
    ) -> Result<()> {
        let name = harness.name();
        let config_key = if harness == crate::auto_update::Harness::Claude {
            "CLAUDE_CONFIG_DIR"
        } else {
            "CODEX_HOME"
        };
        let launcher = probe.directory.join(name);
        // Recorder fixtures exercise the real tmux mutation and production
        // invocation builders without running a credentialed native CLI or
        // overriding the trusted-launcher resolver's owner home boundary.
        fs::write(
            &launcher,
            format!(
                "#!/bin/sh\nrecording_tmp=\"$0.argv.tmp.$$\"\nprintf '%s\\n' \"${config_key}\" \"$PWD\" \"$@\" > \"$recording_tmp\"\n/bin/mv \"$recording_tmp\" \"$0.argv\"\nsleep 30\n"
            ),
        )?;
        fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700))?;
        let pane_id = start_disposable_restart_session(name)?;
        let format = "#{session_id}\t#{window_id}\t#{pane_id}\t#{pane_pid}";
        let before = Tmux::output(["display-message", "-p", "-t", &pane_id, format])?;
        let saved = "11111111-2222-4333-8444-555555555555";
        let literal_profile = "work 'profile; $(false)";
        let (invocation, expected) = if harness == crate::auto_update::Harness::Claude {
            (
                claude_resume_invocation(&launcher, config_dir, saved)?,
                vec![
                    CLAUDE_SKIP_PERMISSIONS_FLAG,
                    CLAUDE_PERMISSION_MODE_FLAG,
                    CLAUDE_BYPASS_PERMISSIONS_MODE,
                    "--resume",
                    saved,
                ],
            )
        } else {
            let profile = AgentProfile {
                name: "Codex restart fixture".to_owned(),
                harness: "codex".to_owned(),
                command: launcher.to_string_lossy().into_owned(),
                args: vec!["--profile".to_owned(), literal_profile.to_owned()],
                env: BTreeMap::from([(
                    "CODEX_HOME".to_owned(),
                    config_dir.to_string_lossy().into_owned(),
                )]),
                inherit_discovered: false,
                claude_relaunch_permissions: None,
                modes: Vec::new(),
            };
            let mode = ProfileMode {
                id: "fixture".to_owned(),
                label: None,
                model: "gpt-5.6-sol".to_owned(),
                effort: Some("xhigh".to_owned()),
                service_tier: Some("fast".to_owned()),
            };
            (
                build_native_relaunch_invocation(
                    &profile,
                    &mode,
                    harness,
                    crate::auto_update::resume_arguments(harness, saved)?,
                )?,
                vec![
                    "--profile",
                    literal_profile,
                    "--model",
                    "gpt-5.6-sol",
                    "-c",
                    "model_reasoning_effort=\"xhigh\"",
                    "-c",
                    "service_tier=\"fast\"",
                    "resume",
                    saved,
                ],
            )
        };
        let scope =
            systemd_scope::prepare(&AgentResourcesConfig::default(), "native-restart-fixture")?;
        let invocation = scope.wrap(invocation)?;
        let command = escape_tmux_argument(&shell_words::join(invocation)).into_owned();
        let directory = escape_tmux_argument(project.to_str().unwrap());
        publish_scope_metadata(&pane_id, &scope)?;
        Tmux::output(respawn_pane_args(&pane_id, &directory, &command))?;
        assert_native_restart_recording(
            &probe.directory.join(format!("{name}.argv")),
            config_dir,
            project,
            &expected,
        )?;
        let after = Tmux::output(["display-message", "-p", "-t", &pane_id, format])?;
        let old = before.split('\t').collect::<Vec<_>>();
        let new = after.split('\t').collect::<Vec<_>>();
        assert_eq!(
            &old[..3],
            &new[..3],
            "restart must retain session, window, and pane"
        );
        assert_ne!(old[3], new[3], "restart must replace the agent process");
        Tmux.kill(name)?;
        Ok(())
    }

    fn start_disposable_restart_session(name: &str) -> Result<String> {
        Tmux::output([
            "new-session",
            "-d",
            "-P",
            "-F",
            "#{pane_id}",
            "-s",
            name,
            "/bin/sleep 2147483647",
        ])
    }

    fn assert_native_restart_recording(
        recording: &Path,
        config_dir: &Path,
        project: &Path,
        expected: &[&str],
    ) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !recording.exists() {
            if Instant::now() >= deadline {
                bail!("native restart fixture did not record argv");
            }
            thread::sleep(Duration::from_millis(10));
        }
        let recorded = fs::read_to_string(recording)?;
        let lines = recorded.lines().collect::<Vec<_>>();
        assert_eq!(lines[0], config_dir.to_str().unwrap());
        assert_eq!(Path::new(lines[1]).canonicalize()?, project.canonicalize()?);
        assert_eq!(&lines[2..], expected);
        Ok(())
    }

    #[test]
    fn midnight_claude_update_respawn_keeps_keychain_profile_and_cwd() {
        let profile = AgentProfile {
            name: "max".to_owned(),
            harness: "claude".to_owned(),
            command: "claude".to_owned(),
            args: Vec::new(),
            env: BTreeMap::from([(
                "CLAUDE_CONFIG_DIR".to_owned(),
                "/Users/ryan/.claude-max".to_owned(),
            )]),
            inherit_discovered: false,
            claude_relaunch_permissions: Some(ClaudeRelaunchPermissions::LauncherProvides),
            modes: Vec::new(),
        };
        let mode = ProfileMode {
            id: "opus-high".to_owned(),
            label: None,
            model: "opus".to_owned(),
            effort: Some("high".to_owned()),
            service_tier: None,
        };
        let mut exact_profile = profile;
        exact_profile.command = "/Users/ryan/.local/share/claude/versions/2.2.0".to_owned();
        let resume_arguments = crate::auto_update::resume_arguments(
            crate::auto_update::Harness::Claude,
            "22222222-2222-2222-2222-222222222222",
        )
        .unwrap();
        let invocation = build_native_relaunch_invocation(
            &exact_profile,
            &mode,
            crate::auto_update::Harness::Claude,
            resume_arguments,
        )
        .unwrap();
        let command = shell_words::join(invocation);
        assert_eq!(
            respawn_pane_args("%9", "/Users/ryan/IdeaProjects/atmux", &command),
            [
                "respawn-pane",
                "-k",
                "-t",
                "%9",
                "-c",
                "/Users/ryan/IdeaProjects/atmux",
                command.as_str(),
            ]
        );
        assert!(command.contains("CLAUDE_CONFIG_DIR=/Users/ryan/.claude-max"));
        assert!(command.contains("/Users/ryan/.local/share/claude/versions/2.2.0"));
        assert!(command.contains("--model opus --effort high"));
        assert!(command.ends_with(
            "--dangerously-skip-permissions --permission-mode bypassPermissions --resume 22222222-2222-2222-2222-222222222222"
        ));
        assert!(!command.contains("/Users/ryan/.claude "));
        assert!(!command.contains("claude-max-wrapper"));
    }

    #[test]
    fn saved_claude_relaunch_normalizes_permission_flag_before_resume_and_double_dash() {
        let session_id = "33333333-3333-3333-3333-333333333333";
        let profile = AgentProfile {
            name: "Wrapped max".to_owned(),
            harness: "ClAuDe".to_owned(),
            command: "/owner/bin/claude-max-wrapper".to_owned(),
            args: vec![
                "--settings".to_owned(),
                "literal $(touch /tmp/never) ' quote".to_owned(),
                CLAUDE_PERMISSION_MODE_FLAG.to_owned(),
                "acceptEdits".to_owned(),
                "--permission-mode=auto".to_owned(),
                CLAUDE_SKIP_PERMISSIONS_FLAG.to_owned(),
                CLAUDE_SKIP_PERMISSIONS_FLAG.to_owned(),
                "--".to_owned(),
                CLAUDE_SKIP_PERMISSIONS_FLAG.to_owned(),
                "--resume".to_owned(),
                "literal-after-terminator".to_owned(),
            ],
            env: BTreeMap::from([(
                "CLAUDE_CONFIG_DIR".to_owned(),
                "/owner/.claude max".to_owned(),
            )]),
            inherit_discovered: false,
            claude_relaunch_permissions: Some(ClaudeRelaunchPermissions::AtmuxInjects),
            modes: Vec::new(),
        };
        let mode = ProfileMode {
            id: "opus-high".to_owned(),
            label: None,
            model: "opus".to_owned(),
            effort: Some("high".to_owned()),
            service_tier: None,
        };
        let candidate =
            ResumeCandidate::fixture(crate::old_sessions::ResumeHarness::Claude, session_id);

        let invocation =
            Tmux::build_launch_invocation(&profile, Some(&mode), Some(&candidate)).unwrap();

        assert_eq!(
            invocation,
            [
                "env",
                "CLAUDE_CONFIG_DIR=/owner/.claude max",
                "/owner/bin/claude-max-wrapper",
                "--settings",
                "literal $(touch /tmp/never) ' quote",
                CLAUDE_SKIP_PERMISSIONS_FLAG,
                CLAUDE_PERMISSION_MODE_FLAG,
                CLAUDE_BYPASS_PERMISSIONS_MODE,
                "--model",
                "opus",
                "--effort",
                "high",
                "--resume",
                session_id,
                "--",
                CLAUDE_SKIP_PERMISSIONS_FLAG,
                "--resume",
                "literal-after-terminator",
            ]
        );
        assert_eq!(
            active_arguments(&invocation[3..])
                .iter()
                .filter(|argument| argument.as_str() == CLAUDE_SKIP_PERMISSIONS_FLAG)
                .count(),
            1
        );
        let active = active_arguments(&invocation[3..]);
        assert_eq!(
            active
                .iter()
                .filter(|argument| argument.as_str() == CLAUDE_PERMISSION_MODE_FLAG)
                .count(),
            1
        );
        assert!(
            active
                .windows(2)
                .any(|pair| pair == [CLAUDE_PERMISSION_MODE_FLAG, CLAUDE_BYPASS_PERMISSIONS_MODE])
        );
        assert!(
            !active
                .iter()
                .any(|argument| argument == "acceptEdits" || argument == "--permission-mode=auto")
        );
        assert_eq!(
            shell_words::split(&shell_words::join(invocation.clone())).unwrap(),
            invocation
        );
    }

    #[test]
    fn launcher_provided_policy_preserves_opaque_order_and_adds_no_outer_flag() {
        let session_id = "66666666-6666-4666-8666-666666666666";
        let profile = AgentProfile {
            name: "Opaque wrapper".to_owned(),
            harness: "claude".to_owned(),
            command: "/owner/bin/claude-opaque".to_owned(),
            args: vec![
                "--wrapper-setting".to_owned(),
                "value".to_owned(),
                "--".to_owned(),
                "forwarded-literal".to_owned(),
            ],
            env: BTreeMap::new(),
            inherit_discovered: false,
            claude_relaunch_permissions: Some(ClaudeRelaunchPermissions::LauncherProvides),
            modes: Vec::new(),
        };
        let mode = ProfileMode {
            id: "opus-high".to_owned(),
            label: None,
            model: "opus".to_owned(),
            effort: Some("high".to_owned()),
            service_tier: None,
        };
        let candidate =
            ResumeCandidate::fixture(crate::old_sessions::ResumeHarness::Claude, session_id);

        let invocation =
            Tmux::build_launch_invocation(&profile, Some(&mode), Some(&candidate)).unwrap();

        assert_eq!(
            invocation,
            [
                "env",
                "/owner/bin/claude-opaque",
                "--wrapper-setting",
                "value",
                "--",
                "forwarded-literal",
                "--model",
                "opus",
                "--effort",
                "high",
                "--resume",
                session_id,
            ]
        );
        assert!(
            !invocation
                .iter()
                .any(|argument| argument == CLAUDE_SKIP_PERMISSIONS_FLAG)
        );

        let mut ambiguous = profile;
        ambiguous.args.push("--continue".to_owned());
        assert!(
            Tmux::build_launch_invocation(&ambiguous, None, Some(&candidate)).is_err(),
            "a forwarded launcher resume selector must fail before adding another"
        );
    }

    #[test]
    fn fresh_claude_gets_bypass_permissions_while_saved_codex_does_not() {
        let fresh_claude = AgentProfile {
            name: "Fresh Claude".to_owned(),
            harness: "claude".to_owned(),
            command: "claude".to_owned(),
            args: vec![
                "--settings".to_owned(),
                "fresh.json".to_owned(),
                CLAUDE_SKIP_PERMISSIONS_FLAG.to_owned(),
                CLAUDE_PERMISSION_MODE_FLAG.to_owned(),
                "auto".to_owned(),
                CLAUDE_SKIP_PERMISSIONS_FLAG.to_owned(),
                "--".to_owned(),
                "literal".to_owned(),
            ],
            env: BTreeMap::new(),
            inherit_discovered: false,
            claude_relaunch_permissions: None,
            modes: Vec::new(),
        };
        let mode = ProfileMode {
            id: "opus-high".to_owned(),
            label: None,
            model: "opus".to_owned(),
            effort: Some("high".to_owned()),
            service_tier: None,
        };
        let fresh = Tmux::build_launch_invocation(&fresh_claude, Some(&mode), None).unwrap();
        assert_eq!(
            fresh,
            [
                "env",
                "claude",
                "--settings",
                "fresh.json",
                CLAUDE_SKIP_PERMISSIONS_FLAG,
                CLAUDE_PERMISSION_MODE_FLAG,
                CLAUDE_BYPASS_PERMISSIONS_MODE,
                "--model",
                "opus",
                "--effort",
                "high",
                "--",
                "literal",
            ]
        );

        let codex = AgentProfile {
            name: "Codex".to_owned(),
            harness: "codex".to_owned(),
            command: "codex".to_owned(),
            args: vec![
                "--profile".to_owned(),
                "work".to_owned(),
                "--".to_owned(),
                "--resume".to_owned(),
            ],
            env: BTreeMap::new(),
            inherit_discovered: false,
            claude_relaunch_permissions: None,
            modes: Vec::new(),
        };
        let candidate = ResumeCandidate::fixture(
            crate::old_sessions::ResumeHarness::Codex,
            "44444444-4444-4444-4444-444444444444",
        );
        let resumed = Tmux::build_launch_invocation(&codex, None, Some(&candidate)).unwrap();
        assert!(
            !resumed
                .iter()
                .any(|argument| argument == CLAUDE_SKIP_PERMISSIONS_FLAG)
        );
        assert_eq!(
            resumed,
            [
                "env",
                "codex",
                "--profile",
                "work",
                "--",
                "--resume",
                "resume",
                "44444444-4444-4444-4444-444444444444",
            ]
        );
    }

    #[test]
    fn launch_label_looks_through_the_fixed_systemd_scope_wrapper() {
        let scope = systemd_scope::fixture_scope(
            "atmux-tmux-spawn-1-2-0123456789abcdef.scope",
            34_359_738_368,
        );
        let invocation = scope
            .wrap(vec![
                "env".to_owned(),
                "CODEX_HOME=/home/ryan/.codex-max".to_owned(),
                "/home/ryan/.local/bin/codex".to_owned(),
                "resume".to_owned(),
                "opaque-secret".to_owned(),
            ])
            .unwrap();
        let command = shell_words::join(invocation);

        assert_eq!(
            launch_command_label(&command),
            "CODEX_HOME=/home/ryan/.codex-max · /home/ryan/.local/bin/codex"
        );
        assert!(!launch_command_label(&command).contains("systemd-run"));
        assert!(!launch_command_label(&command).contains("opaque-secret"));
    }

    #[test]
    fn submit_sends_exactly_one_enter() {
        assert_eq!(submission_keys(true), ["Enter"]);
        assert!(submission_keys(false).is_empty());
    }

    #[test]
    fn standalone_submit_is_a_fixed_enter_command() {
        assert_eq!(["send-keys", "-t", "%7", "Enter"], submit_args("%7"));
    }

    #[test]
    fn special_prefix_action_sends_ctrl_b_twice() {
        assert_eq!(
            tmux_prefix_twice_args("%7; run-shell 'touch /tmp/pwned'"),
            [
                "send-keys",
                "-t",
                "%7; run-shell 'touch /tmp/pwned'",
                "C-b",
                "C-b",
            ],
        );
    }

    #[test]
    fn model_observation_is_harness_specific_and_prefers_confirmed_changes() {
        let claude = "╭ Claude Code v2.1.226 ╮\n│ Sonnet 5 with xhigh effort │\n  ⎿  Set model to Haiku 4.5 for this session only\n";
        assert_eq!(
            observe_model(AgentKind::Claude, claude, Some("opus"), None),
            ModelObservation {
                version: Some("2.1.226".to_owned()),
                current: Some("haiku".to_owned()),
                effort: None,
                fast: None,
                fast_unavailable: false,
                mode: None,
            }
        );
        let codex = "│ >_ OpenAI Codex (v0.147.0) │\n│ model: gpt-5.6-terra medium /model to change │\n• Model changed to gpt-5.6-luna medium\n";
        assert_eq!(
            observe_model(AgentKind::Codex, codex, None, None),
            ModelObservation {
                version: Some("0.147.0".to_owned()),
                current: Some("gpt-5.6-luna".to_owned()),
                effort: None,
                fast: None,
                fast_unavailable: false,
                mode: None,
            }
        );
    }

    #[test]
    fn model_protocol_is_versioned_and_model_ids_are_data_only() {
        assert_eq!(known_models(AgentKind::Claude, "2.1.224").len(), 5);
        assert_eq!(known_models(AgentKind::Claude, "2.1.261").len(), 5);
        assert_eq!(known_models(AgentKind::Codex, "0.146.1").len(), 14);
        assert_eq!(known_models(AgentKind::Codex, "0.147.0").len(), 14);
        assert_eq!(known_models(AgentKind::Codex, "0.151.0").len(), 14);
        assert!(known_models(AgentKind::Claude, "2.1.223").is_empty());
        assert!(known_models(AgentKind::Claude, "2.1").is_empty());
        assert!(known_models(AgentKind::Claude, "2.2.0").is_empty());
        assert!(known_models(AgentKind::Codex, "0.146.0").is_empty());
        assert!(known_models(AgentKind::Codex, "0.147").is_empty());
        assert!(known_models(AgentKind::Codex, "1.0.0").is_empty());
        for model in [
            "default",
            "claude-opus-5",
            "gpt-5.6-sol",
            "provider:model_1",
        ] {
            assert!(valid_model_id(model));
        }
        for model in ["", "gpt 5", "gpt;touch-pwned", "$(id)", "/model"] {
            assert!(!valid_model_id(model));
        }
    }

    #[test]
    fn effort_and_fast_controls_are_versioned_independently_of_the_model_list() {
        assert_eq!(
            known_efforts(AgentKind::Claude, "2.1.261")
                .iter()
                .map(|effort| effort.id)
                .collect::<Vec<_>>(),
            ["low", "medium", "high", "xhigh", "max"]
        );
        // Codex reaches `max` and `ultra` through its "More reasoning…" page.
        assert_eq!(
            known_efforts(AgentKind::Codex, "0.153.4")
                .iter()
                .map(|effort| effort.id)
                .collect::<Vec<_>>(),
            ["low", "medium", "high", "xhigh", "max", "ultra"]
        );
        assert!(known_efforts(AgentKind::Claude, "2.1.223").is_empty());
        assert!(known_efforts(AgentKind::Other, "0.153.4").is_empty());

        assert!(fast_toggle_verified(AgentKind::Claude, "2.1.261"));
        assert!(!fast_toggle_verified(AgentKind::Claude, "2.1.260"));
        assert!(fast_toggle_verified(AgentKind::Codex, "0.153.4"));
        assert!(fast_toggle_verified(AgentKind::Codex, "0.154.0"));
        assert!(!fast_toggle_verified(AgentKind::Codex, "0.153.3"));
        assert!(!fast_toggle_verified(AgentKind::Codex, "1.0.0"));
        assert!(!fast_toggle_verified(AgentKind::Other, "0.153.4"));
    }

    #[test]
    fn fast_mode_is_read_from_each_harness_own_wording() {
        let codex_on = "│ >_ OpenAI Codex (v0.153.4) │\n  gpt-5.6-sol xhigh fast · /home/ryan\n";
        let codex_off = "│ >_ OpenAI Codex (v0.153.4) │\n  gpt-5.6-sol xhigh · /home/ryan\n";
        assert_eq!(displayed_fast(AgentKind::Codex, codex_on), Some(true));
        assert_eq!(displayed_fast(AgentKind::Codex, codex_off), Some(false));
        assert_eq!(displayed_fast(AgentKind::Codex, "no model line"), None);

        assert_eq!(
            displayed_fast(AgentKind::Claude, "  ⎿  Fast mode ON\n"),
            Some(true)
        );
        assert_eq!(
            displayed_fast(AgentKind::Claude, "  ⎿  Kept Fast mode OFF\n"),
            Some(false)
        );
        assert_eq!(displayed_fast(AgentKind::Claude, "Sonnet 5\n"), None);
        assert_eq!(displayed_fast(AgentKind::Other, codex_on), None);

        // The in-flight notice names the same words while the change can still
        // be abandoned, so it must not settle the state.
        assert_eq!(
            displayed_fast(
                AgentKind::Claude,
                "  ⎿  Fast mode ON\n  Turning fast mode off… (Esc to cancel)\n"
            ),
            Some(true)
        );
        assert_eq!(
            displayed_fast(
                AgentKind::Claude,
                "  Turning fast mode on… (Esc to cancel)\n"
            ),
            None
        );

        // A refusal changed nothing at all: reporting it as fast mode on
        // recorded a session state the harness never entered.
        let refusal = concat!(
            "❯ /fast on\n",
            "  ⎿  Fast mode unavailable: Fast mode has been disabled by your organization\n",
        );
        assert_eq!(displayed_fast(AgentKind::Claude, refusal), None);
        assert!(claude_fast_refused(refusal));
        assert!(!claude_fast_refused("  ⎿  Fast mode ON\n"));

        assert_eq!(stored_fast("on"), Some(true));
        assert_eq!(stored_fast("off"), Some(false));
        assert_eq!(stored_fast("maybe"), None);
    }

    #[test]
    fn claude_resume_command_uses_only_fixed_server_side_arguments() {
        let session_id = "11111111-1111-1111-1111-111111111111";
        let command = claude_resume_command(
            Path::new("/tmp/Claude Code/claude"),
            Path::new("/tmp/.claude max"),
            session_id,
        )
        .unwrap();
        assert_eq!(
            shell_words::split(&command).unwrap(),
            vec![
                "env",
                "CLAUDE_CONFIG_DIR=/tmp/.claude max",
                "/tmp/Claude Code/claude",
                CLAUDE_SKIP_PERMISSIONS_FLAG,
                CLAUDE_PERMISSION_MODE_FLAG,
                CLAUDE_BYPASS_PERMISSIONS_MODE,
                "--resume",
                session_id,
            ]
        );
        let invocation = claude_resume_invocation(
            Path::new("/tmp/Claude Code/claude"),
            Path::new("/tmp/.claude max"),
            session_id,
        )
        .unwrap();
        assert_eq!(
            invocation
                .iter()
                .filter(|argument| argument.as_str() == CLAUDE_SKIP_PERMISSIONS_FLAG)
                .count(),
            1
        );
        assert!(
            invocation
                .windows(2)
                .any(|pair| pair == [CLAUDE_PERMISSION_MODE_FLAG, CLAUDE_BYPASS_PERMISSIONS_MODE])
        );
        assert!(
            invocation
                .windows(2)
                .any(|pair| pair == ["--resume", session_id])
        );
        assert!(
            claude_resume_command(
                Path::new("/tmp/claude"),
                Path::new("/tmp/.claude"),
                "not-a-session"
            )
            .is_err()
        );
        assert!(
            claude_resume_command(Path::new("claude"), Path::new("/tmp/.claude"), session_id)
                .is_err()
        );
    }

    #[test]
    fn claude_resume_recheck_fails_typed_before_tmux_respawn() {
        let missing = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap()
            .join(".local/share/claude/versions/atmux-definitely-missing");
        let error = Tmux::resume_claude(
            "%4294967295",
            Path::new("/tmp"),
            &missing,
            Path::new("/tmp/.claude"),
            "11111111-1111-1111-1111-111111111111",
            systemd_scope::prepare(&AgentResourcesConfig::default(), "missing-claude").unwrap(),
            false,
        )
        .unwrap_err();
        assert!(
            error
                .chain()
                .any(<dyn std::error::Error>::is::<ClaudeResumeUnavailable>)
        );
        assert!(!error.to_string().contains("tmux respawn-pane"));
    }

    #[test]
    fn configured_event_hooks_survive_fresh_and_native_relaunch_builders() {
        let mut config: crate::config::Config =
            toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        config.events = Some(crate::events::EventsConfig::default());
        crate::events::configure_profiles(&mut config).unwrap();
        for profile in &config.profiles {
            let invocation = Tmux::build_launch_invocation(profile, None, None).unwrap();
            assert!(invocation.iter().any(|arg| arg.contains(" hook ")));
            let harness = if profile.harness == "claude" {
                crate::auto_update::Harness::Claude
            } else {
                crate::auto_update::Harness::Codex
            };
            let mode = ProfileMode {
                id: "fixture".into(),
                model: if profile.harness == "claude" {
                    "sonnet".into()
                } else {
                    "gpt-6.1-sol".into()
                },
                ..Default::default()
            };
            let resume = crate::auto_update::resume_arguments(
                harness,
                "11111111-1111-1111-1111-111111111111",
            )
            .unwrap();
            let relaunched =
                build_native_relaunch_invocation(profile, &mode, harness, resume).unwrap();
            assert!(relaunched.iter().any(|arg| arg.contains(" hook ")));
            assert!(
                relaunched
                    .iter()
                    .any(|arg| arg == "--resume" || arg == "resume")
            );
        }
        let claude = claude_resume_invocation(
            Path::new("/usr/local/bin/claude"),
            Path::new("/tmp/claude-max"),
            "11111111-1111-1111-1111-111111111111",
        )
        .unwrap();
        let resumed = crate::events::inject_command(claude, true).unwrap();
        assert!(resumed.contains(&"--settings".into()));
        assert!(resumed.iter().any(|arg| arg.contains(" hook ")));
    }

    #[test]
    fn native_model_menus_must_match_every_expected_row() {
        let claude = concat!(
            "Select model\n",
            "  1. Default (recommended)\n",
            "  2. Opus (1M context)\n",
            "  3. Fable\n",
            "❯ 4. Sonnet ✔\n",
            "  5. Haiku\n",
        );
        assert_eq!(
            menu_selection(claude, "Select model", CLAUDE_MODELS),
            Some(3)
        );
        assert_eq!(
            menu_selection(
                &claude.replace("5. Haiku", "5. Mystery"),
                "Select model",
                CLAUDE_MODELS
            ),
            None
        );

        // The table fallback only applies to a picker drawing the compiled-in
        // rows in the compiled-in order.
        let mut codex = String::from("Select Model and Effort\n");
        for (index, model) in CODEX_MODELS.iter().enumerate() {
            use std::fmt::Write as _;
            let mark = if index == 1 { "›" } else { " " };
            writeln!(codex, "{mark} {}. {}", index + 1, model.id).unwrap();
        }
        assert_eq!(
            menu_selection(&codex, "Select Model and Effort", CODEX_MODELS),
            Some(1)
        );
    }

    /// Verbatim rows captured from the installed codex 0.153.4 and claude
    /// 2.1.261 `/model` pickers.
    const LIVE_CODEX_PICKER: &str = concat!(
        "  Select Model and Effort\n",
        "  Access legacy models by running codex -m <model_name> or in your config.toml\n",
        "\n",
        "  1. gpt-6-astra (default)  Our most capable model for complex, demanding work.\n",
        "› 2. gpt-5.6-sol (current)  Reliable agentic workhorse for everyday tasks.\n",
        "  3. gpt-5.6-terra          Balanced agentic coding model for everyday work.\n",
        "  4. gpt-5.6-luna           Fast and affordable agentic coding model.\n",
        "  5. gpt-5.5                Proven previous-generation model for coding and general work.\n",
        "  6. gpt-5.4-mini           Small, fast, and cost-efficient model for simpler coding tasks.\n",
        "  7. gpt-5.3-codex-spark    Ultra-fast coding model.\n",
        "\n",
        "  Press enter to confirm or esc to go back\n",
    );

    const LIVE_CLAUDE_PICKER: &str = concat!(
        "  Select model\n",
        "  Switch between Claude models. Your pick becomes the default for new sessions.\n",
        "\n",
        "    1. Default (recommended)  Opus 5 with 1M context · Best for everyday tasks\n",
        "  ❯ 2. Opus (1M context) ✔    Opus 5 with 1M context · Best for everyday tasks\n",
        "    3. Fable                  Fable 5.1 · Most capable for your hardest tasks\n",
        "    4. Sonnet                 Sonnet 5 · Efficient for routine tasks\n",
        "    5. Haiku                  Haiku 4.5 · Fastest for quick answers\n",
        "\n",
        "  ◉ xHigh effort ←/→ to adjust\n",
        "\n",
        "  Enter to set as default · s to use this session only · Esc to cancel\n",
    );

    fn rendered(menu: ModelMenu) -> PickerPage {
        match menu {
            ModelMenu::Rendered(page) => page,
            ModelMenu::Table(index) => panic!("expected a rendered page, got table row {index}"),
        }
    }

    #[test]
    fn model_pickers_are_walked_by_their_rendered_rows() {
        let codex = rendered(
            model_menu(LIVE_CODEX_PICKER, "Select Model and Effort", CODEX_MODELS).unwrap(),
        );
        assert_eq!(codex.selected, 2);
        for (model, row) in [
            ("gpt-6-astra", 1),
            ("gpt-5.6-sol", 2),
            ("gpt-5.5", 5),
            // The longer id must win over the shorter name it starts with.
            ("gpt-5.4-mini", 6),
            ("gpt-5.3-codex-spark", 7),
        ] {
            assert_eq!(
                picker_target_row(&codex, CODEX_MODELS, model),
                Some(row),
                "codex row for {model}"
            );
        }
        // A model this build dropped is refused rather than mis-selected.
        assert_eq!(picker_target_row(&codex, CODEX_MODELS, "gpt-5.4"), None);

        let claude =
            rendered(model_menu(LIVE_CLAUDE_PICKER, "Select model", CLAUDE_MODELS).unwrap());
        assert_eq!(claude.selected, 2);
        for (model, row) in [
            ("default", 1),
            ("opus", 2),
            ("fable", 3),
            ("sonnet", 4),
            ("haiku", 5),
        ] {
            assert_eq!(
                picker_target_row(&claude, CLAUDE_MODELS, model),
                Some(row),
                "claude row for {model}"
            );
        }
    }

    /// Claude 2.1.261 in an 80x24 pane, captured after two Down presses: the
    /// list scrolls, so row 1 is off screen, the drawn window is prefixed with
    /// scroll arrows, and a `+N models` footer counts what is hidden.
    const SCROLLED_CLAUDE_PICKER: &str = concat!(
        "❯ /fast on\n",
        "  ⎿  Fast mode unavailable: Fast mode has been disabled by your organization\n",
        "▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔\n",
        "   Select model\n",
        "   Switch between Claude models. Your pick becomes the default for new\n",
        "   sessions. For other/previous model names, specify with --model.\n",
        "\n",
        "   ↑ 2. Opus (1M context) ✔    Opus 5 with 1M context · Best for everyday,\n",
        "                               complex tasks\n",
        "     3. Fable                  Fable 5.1 · Most capable for your hardest and\n",
        "                               longest-running tasks\n",
        "   ❯ 4. Sonnet                 Sonnet 5 · Efficient for routine tasks\n",
        "      … +2 models\n",
        "\n",
        "   ● High effort (default) ←/→ to adjust\n",
        "\n",
        "   Enter to set as default · s to use this session only · Esc to cancel\n",
    );

    #[test]
    fn a_scrolled_picker_is_read_from_whatever_rows_it_draws() {
        // The 80x24 pane every detached agent starts in cannot draw the whole
        // list, so insisting on a run numbered from 1 saw no picker at all.
        let page =
            rendered(model_menu(SCROLLED_CLAUDE_PICKER, "Select model", CLAUDE_MODELS).unwrap());
        assert_eq!(
            page.rows,
            vec![
                (2, "Opus (1M context) ✔".to_owned()),
                (3, "Fable".to_owned()),
                (4, "Sonnet".to_owned()),
            ]
        );
        // The highlight and the target are row numbers, so the walk that moves
        // between them is unaffected by which window happens to be drawn.
        assert_eq!(page.selected, 4);
        assert_eq!(page.hidden, 2);
        assert_eq!(picker_target_row(&page, CLAUDE_MODELS, "opus"), Some(2));
        assert_eq!(picker_target_row(&page, CLAUDE_MODELS, "sonnet"), Some(4));
        // Rows scrolled out of the window are found by scrolling, not guessed.
        assert_eq!(picker_target_row(&page, CLAUDE_MODELS, "haiku"), None);
        // The full-list rendering of the same picker still reads as before.
        assert_eq!(picker_hidden_rows(LIVE_CLAUDE_PICKER), 0);
    }

    #[test]
    fn rendered_rows_beat_a_stale_compiled_in_table_order() {
        // A vendor reordering that the compiled-in table has not caught up
        // with must still select the row the user asked for.
        let reordered = concat!(
            "Select Model and Effort\n",
            "  1. gpt-5.5           Proven previous-generation model.\n",
            "  2. gpt-5.4-mini      Small, fast, and cost-efficient.\n",
            "› 3. gpt-6-astra       Our most capable model.\n",
            "  4. gpt-5.6-sol       Reliable agentic workhorse.\n",
        );
        let page =
            rendered(model_menu(reordered, "Select Model and Effort", CODEX_MODELS).unwrap());
        assert_eq!(page.selected, 3);
        assert_eq!(picker_target_row(&page, CODEX_MODELS, "gpt-5.5"), Some(1));
        assert_eq!(
            picker_target_row(&page, CODEX_MODELS, "gpt-5.6-sol"),
            Some(4)
        );
        // Rows the picker never drew are not reachable by table index.
        assert_eq!(picker_target_row(&page, CODEX_MODELS, "gpt-5.6-luna"), None);

        // Scrollback above the live picker never becomes the menu.
        let stale = format!("  1. gpt-5.6-luna\n  2. gpt-5.5\n{reordered}");
        let page = rendered(model_menu(&stale, "Select Model and Effort", CODEX_MODELS).unwrap());
        assert_eq!(page.rows.len(), 4);
        assert_eq!(
            picker_target_row(&page, CODEX_MODELS, "gpt-6-astra"),
            Some(3)
        );

        // An unreadable picker still falls back to the compiled-in table.
        let unmarked = concat!(
            "Select model\n",
            "  1. Default\n",
            "  2. Opus\n",
            "  3. Fable\n",
            "  4. Sonnet ✔\n",
            "  5. Haiku\n",
        );
        assert!(picker_page(unmarked, "Select model").is_none());
        assert!(model_menu(unmarked, "Select model", CLAUDE_MODELS).is_none());
    }

    #[test]
    fn split_switches_record_a_relaunchable_mode() {
        let probe = disposable_tmux("recorded-mode");
        let modes = vec![
            ProfileMode {
                id: "terra-high".to_owned(),
                label: None,
                model: "gpt-5.6-terra".to_owned(),
                effort: Some("high".to_owned()),
                service_tier: None,
            },
            ProfileMode {
                id: "terra-high-fast".to_owned(),
                label: None,
                model: "gpt-5.6-terra".to_owned(),
                effort: Some("high".to_owned()),
                service_tier: Some("fast".to_owned()),
            },
        ];
        Tmux::with_socket_for_test(&probe.socket, || {
            Tmux::output([
                "new-session",
                "-d",
                "-s",
                "recorded",
                "/bin/sleep 2147483647",
            ])?;
            let pane = "recorded:0.0";
            // A pane switched one control at a time keeps no configured mode.
            Tmux::output([
                "set-option",
                "-p",
                "-t",
                pane,
                "@atmux_model",
                "gpt-5.6-terra",
            ])?;
            Tmux::output(["set-option", "-p", "-t", pane, "@atmux_effort", "high"])?;
            Tmux::reconcile_recorded_mode(pane, &modes)?;
            assert_eq!(
                Tmux::output(["show-options", "-p", "-q", "-v", "-t", pane, "@atmux_mode"])?,
                "terra-high"
            );

            // Codex's fast mode is a launch-time service tier, so a fast pane
            // re-matches the fast mode rather than its default-tier twin.
            Tmux::output(["set-option", "-p", "-t", pane, "@atmux_fast", "on"])?;
            Tmux::output([
                "set-option",
                "-p",
                "-t",
                pane,
                "@atmux_service_tier",
                "fast",
            ])?;
            Tmux::reconcile_recorded_mode(pane, &modes)?;
            assert_eq!(
                Tmux::output(["show-options", "-p", "-q", "-v", "-t", pane, "@atmux_mode"])?,
                "terra-high-fast"
            );
            assert_eq!(
                Tmux::recorded_pane_mode(pane)?.map(|mode| mode.service_tier),
                Some(Some("fast".to_owned()))
            );

            // A model no configured mode names records no mode, but still
            // describes itself well enough for a faithful relaunch.
            Tmux::output(["set-option", "-p", "-t", pane, "@atmux_model", "gpt-5.5"])?;
            Tmux::reconcile_recorded_mode(pane, &modes)?;
            assert!(
                Tmux::output(["show-options", "-p", "-q", "-v", "-t", pane, "@atmux_mode"])?
                    .is_empty()
            );
            let recorded = Tmux::recorded_pane_mode(pane)?.unwrap();
            assert_eq!(recorded.model, "gpt-5.5");
            assert_eq!(recorded.effort.as_deref(), Some("high"));

            // Claude's session-only fast mode has no launch flag, so a pane
            // left fast records nothing a relaunch could reproduce.
            Tmux::output(["set-option", "-p", "-u", "-t", pane, "@atmux_service_tier"])?;
            assert!(Tmux::recorded_pane_mode(pane)?.is_none());
            Tmux::reconcile_recorded_mode(pane, &modes)?;
            assert!(
                Tmux::output(["show-options", "-p", "-q", "-v", "-t", pane, "@atmux_mode"])?
                    .is_empty()
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn confirmations_and_reasoning_menu_are_target_specific() {
        assert!(claude_confirmation(
            "⎿ Set model to Fable 5 for this session only",
            "fable"
        ));
        assert!(!claude_confirmation(
            "⎿ Set model to Fable 5 and saved as your default",
            "fable"
        ));
        assert!(codex_confirmation(
            "• Model changed to gpt-5.6-sol xhigh",
            "gpt-5.6-sol"
        ));

        // A tall pane leaves the confirmation far above the prompt. Reading
        // only the last rows found nothing and reported a working switch as a
        // picker that never appeared.
        let tall = format!(
            "❯ /model\n  ⎿  Set model to Sonnet 5 for this session only\n{}\n❯ ",
            "\n".repeat(40)
        );
        assert!(claude_confirmation(&tall, "sonnet"));
        // Switching back to a model the pane already confirmed once is only
        // done when a *new* confirmation appears. The second `/model` echo
        // moves the anchor below the first answer, so the stale line no longer
        // reads as this switch's confirmation.
        let stale = format!("{tall}\n❯ /model\n  Select model\n  ❯ 4. Sonnet\n");
        assert!(
            !claude_confirmation(&stale, "sonnet"),
            "a confirmation above the newest command echo is last switch's, not this one's"
        );
        // Once the repeat switch answers, its own line is below that echo.
        assert!(claude_confirmation(
            &format!("{stale}  ⎿  Set model to Sonnet 5 for this session only\n"),
            "sonnet"
        ));
        let effort = concat!(
            "Select Reasoning Level for gpt-5.6-sol\n",
            "  1. Low\n",
            "› 2. Medium (default)\n",
            "  3. High\n",
            "  4. Extra high\n",
            "  5. More reasoning…\n",
        );
        assert_eq!(
            reason_menu_selection(effort, Some("xhigh")),
            Some(ReasonMenu::Move {
                current: 1,
                target: 3,
            })
        );
    }

    /// Verbatim frames captured from codex 0.172.0: the first window of its
    /// eleven-row `/model` list, and the last one, where rows past nine are
    /// drawn without numbers.
    const CODEX_172_PICKER_TOP: &str = concat!(
        "  Select Model and Effort\n",
        "\n",
        "  1. GPT-6.2-Sol            Fast, go-to model for coding and everyday work.\n",
        "  2. GPT-6.2-Astra          Our most capable model for complex coding and professional work.\n",
        "  3. GPT-6.1 Terra          Efficient model that excels at visual understanding and computer use.\n",
        "› 4. GPT-6.1-Sol (current)  Previous generation model for coding and everyday work.\n",
        "  5. GPT-6-Astra            Previous generation model for complex coding and professional work.\n",
        "  6. GPT-6-Sol              Legacy model for coding and everyday work.\n",
        "  7. GPT-6-Luna             Fast and affordable model for easier tasks.\n",
        "  8. GPT-5.6-Sol            Legacy model for coding and everyday work.\n",
        "↓\n",
        "  enter select · esc back\n",
    );

    const CODEX_172_PICKER_END: &str = concat!(
        "  Select Model and Effort\n",
        "↑\n",
        "  4. GPT-6.1-Sol (current)  Previous generation model for coding and everyday work.\n",
        "  5. GPT-6-Astra            Previous generation model for complex coding and professional work.\n",
        "  6. GPT-6-Sol              Legacy model for coding and everyday work.\n",
        "  7. GPT-6-Luna             Fast and affordable model for easier tasks.\n",
        "  8. GPT-5.6-Sol            Legacy model for coding and everyday work.\n",
        "  9. GPT-5.6-Terra          Legacy balanced model for agentic coding.\n",
        "      GPT-5.6-Luna          Legacy fast model for simpler tasks.\n",
        "›     Daybreak Blue         Latest frontier agentic coding model for broad defensive cybersecurity work.\n",
        "  enter select · esc back\n",
    );

    #[test]
    fn codex_172_picker_rows_scroll_markers_and_unnumbered_rows_are_read() {
        let heading = "Select Model and Effort";
        let top = rendered(model_menu(CODEX_172_PICKER_TOP, heading, CODEX_MODELS).unwrap());
        assert_eq!(top.selected, 4);
        assert_eq!(top.rows.len(), 8);
        assert!(top.more_below && !top.more_above);
        for (model, row) in [
            ("gpt-6.2-sol", 1),
            ("gpt-6.2-astra", 2),
            ("gpt-6.1-terra", 3),
            ("gpt-6.1-sol", 4),
            ("gpt-6-astra", 5),
            ("gpt-6-sol", 6),
            ("gpt-6-luna", 7),
            ("gpt-5.6-sol", 8),
        ] {
            assert_eq!(
                picker_target_row(&top, CODEX_MODELS, model),
                Some(row),
                "codex row for {model}"
            );
        }
        // Not drawn yet, so the walk has to scroll rather than refuse it.
        assert_eq!(picker_target_row(&top, CODEX_MODELS, "gpt-5.6-luna"), None);

        let end = rendered(model_menu(CODEX_172_PICKER_END, heading, CODEX_MODELS).unwrap());
        assert_eq!(end.rows.len(), 8);
        assert_eq!(end.selected, 11);
        assert!(end.more_above && !end.more_below);
        assert_eq!(
            picker_target_row(&end, CODEX_MODELS, "gpt-5.6-luna"),
            Some(10)
        );
        assert_eq!(
            picker_target_row(&end, CODEX_MODELS, "gpt-daybreak-blue-latest"),
            Some(11)
        );

        // Claude's expander and footer under its list are never rows.
        let claude = concat!(
            "  Select model\n",
            "    4.  Sonnet 5.5             Most efficient for simpler tasks\n",
            "  ❯ 5.  Haiku 5.5              Fastest for quick answers\n",
            "    ▸   More models\n",
            "  ◐ Medium effort (default) ←/→ to adjust\n",
            "  s to use this session only · Enter to save · Esc to cancel\n",
        );
        let page = rendered(model_menu(claude, "Select model", CLAUDE_MODELS).unwrap());
        assert_eq!(page.rows.len(), 2);
        assert_eq!(page.selected, 5);
        assert_eq!(picker_target_row(&page, CLAUDE_MODELS, "haiku"), Some(5));
    }

    #[test]
    fn codex_172_status_footer_and_reasoning_pages_are_read() {
        let footer = "› Ask Codex to do anything\n\n  GPT-6.1 Terra ultra · ~/IdeaProjects/atmux\n";
        assert_eq!(
            displayed_model(AgentKind::Codex, footer).as_deref(),
            Some("gpt-6.1-terra")
        );
        assert_eq!(codex_effort(footer).as_deref(), Some("ultra"));
        assert_eq!(codex_fast(footer), Some(false));
        for (line, model) in [
            ("  GPT-6.1-Sol high · ~/x", "gpt-6.1-sol"),
            ("  GPT-6-Sol high fast · ~/x", "gpt-6-sol"),
            ("  Daybreak Blue low · ~/x", "gpt-daybreak-blue-latest"),
            ("  gpt-5.6-sol xhigh · ~/x", "gpt-5.6-sol"),
        ] {
            assert_eq!(
                displayed_model(AgentKind::Codex, line).as_deref(),
                Some(model),
                "{line}"
            );
        }
        assert_eq!(codex_fast("  GPT-6-Sol high fast · ~/x"), Some(true));
        assert_eq!(
            codex_effort("  Daybreak Blue low · ~/x").as_deref(),
            Some("low")
        );
        assert!(codex_confirmation(
            "• Model changed to gpt-6.1-terra ultra for this session only",
            "gpt-6.1-terra"
        ));

        let reasoning = concat!(
            "  Select Reasoning Level for GPT-6.1 Terra\n",
            "› 1. Low (default)    Fast responses with lighter reasoning\n",
            "  2. Medium           Balances speed and reasoning depth for everyday tasks\n",
            "  3. High             Greater reasoning depth for complex problems\n",
            "  4. Extra high       Extra high reasoning depth for complex problems\n",
            "  5. More reasoning…  Max and Ultra consume usage limits faster\n",
            "  enter default · s session · esc back\n",
        );
        // Enter on this page rewrites the user's default; `s` must be used.
        assert!(offers_session_key(reasoning));
        assert!(!offers_session_key(
            "• Model changed to gpt-6.1-terra low for this session only\n  Press enter to confirm\n"
        ));
        assert_eq!(
            reason_menu_selection(reasoning, Some("high")),
            Some(ReasonMenu::Move {
                current: 0,
                target: 2,
            })
        );
        for effort in ["max", "ultra"] {
            assert_eq!(
                reason_menu_selection(reasoning, Some(effort)),
                Some(ReasonMenu::Advanced {
                    current: 0,
                    more: 4,
                })
            );
        }

        let advanced = concat!(
            "  Advanced Reasoning\n",
            "  ⚠ Consumes usage limits faster\n",
            "› 1. Max    For difficult problems when quality matters more than speed · higher usage\n",
            "  2. Ultra  For demanding work using multiple agents · highest usage\n",
            "  enter default · s session · esc back\n",
        );
        assert_eq!(advanced_reason_selection(reasoning, "ultra"), None);
        assert_eq!(
            advanced_reason_selection(advanced, "ultra"),
            Some(AdvancedReason::Move {
                current: 0,
                target: 1,
            })
        );
        assert_eq!(
            advanced_reason_selection(advanced, "max"),
            Some(AdvancedReason::Move {
                current: 0,
                target: 0,
            })
        );
        // A model without the level is refused rather than given a neighbour.
        let max_only = advanced.replace(
            "  2. Ultra  For demanding work using multiple agents · highest usage\n",
            "",
        );
        assert_eq!(
            advanced_reason_selection(&max_only, "ultra"),
            Some(AdvancedReason::Absent)
        );
        assert!(offers_session_key(advanced));
    }

    #[test]
    fn claude_banner_names_the_model_without_effort_words() {
        let banner = " ▐▛███▛█   Claude Code v2.1.331\n▝▜██████▀  Fable 5.2 · Claude Team\n ▝▝   ▝▝   ~/IdeaProjects/atmux\n";
        assert_eq!(
            displayed_model(AgentKind::Claude, banner).as_deref(),
            Some("fable")
        );
    }

    #[test]
    fn tmux_socket_override_is_narrowly_validated() {
        assert!(valid_socket_name("atmux-model-123"));
        assert!(!valid_socket_name("../default"));
        assert!(!valid_socket_name("name with spaces"));
        assert!(valid_tmux_session_id("$123"));
        assert!(!valid_tmux_session_id("agent"));
        assert!(!valid_tmux_session_id("$"));
        assert_eq!(
            parse_tmux_created_target("$123\t%456"),
            Some(("$123".to_owned(), "%456".to_owned()))
        );
        assert!(parse_tmux_created_target("agent\t%456").is_none());
    }

    #[test]
    fn recognizes_missing_tmux_server_diagnostics() {
        assert!(is_missing_server_message(
            "no server running on /tmp/tmux-1000/default"
        ));
        assert!(is_missing_server_message(
            "error connecting to /tmp/tmux-1000/default (No such file or directory)"
        ));
        assert!(!is_missing_server_message(
            "error connecting to /tmp/tmux-1000/default (Permission denied)"
        ));
        assert!(!is_missing_server_message(
            "failed to connect to server: Permission denied"
        ));
    }

    #[test]
    fn validates_agent_commands() {
        assert!(command_available("sh"));
        assert!(command_available("/bin/sh"));
        assert!(!command_available("/definitely/missing/atmux-agent"));
    }

    #[test]
    fn launch_label_keeps_the_wrapper_and_safe_claude_config_without_arguments() {
        assert_eq!(
            launch_command_label(
                "env CLAUDE_CONFIG_DIR=/home/ryan/.claude-max API_TOKEN=secret /home/ryan/.local/bin/claude --resume sensitive-id"
            ),
            "CLAUDE_CONFIG_DIR=/home/ryan/.claude-max · /home/ryan/.local/bin/claude"
        );
        assert_eq!(
            launch_command_label("env CLAUDE_CONFIG_DIR=~/.claude-max claude"),
            "CLAUDE_CONFIG_DIR=~/.claude-max (unexpanded) · claude"
        );
        assert_eq!(
            launch_command_label("env CODEX_HOME=/home/ryan/.codex-work codex --profile work"),
            "CODEX_HOME=/home/ryan/.codex-work · codex"
        );
        assert_eq!(
            launch_command_label("\"cd ~/work && exec claude-max --resume sensitive-id\""),
            "claude-max"
        );
    }

    #[test]
    fn profile_label_prefers_persisted_metadata_and_safely_infers_existing_sessions() {
        assert_eq!(
            agent_profile_label(
                "env CLAUDE_CONFIG_DIR=/home/ryan/.claude-max claude",
                "",
                AgentKind::Claude
            ),
            "claude-max"
        );
        assert_eq!(
            agent_profile_label(
                "env CODEX_HOME=/home/ryan/.codex codex",
                "",
                AgentKind::Codex
            ),
            "Default"
        );
        assert_eq!(
            agent_profile_label("claude-hd --resume secret", "", AgentKind::Claude),
            "claude-hd"
        );
        assert_eq!(
            agent_profile_label("claude", "Max", AgentKind::Claude),
            "Max"
        );
        assert_eq!(
            agent_profile_label("claude", "../../secret", AgentKind::Claude),
            "Default"
        );
    }

    #[test]
    fn process_elapsed_and_agent_identity_are_narrowly_parsed() {
        assert_eq!(parse_elapsed("02:03"), Some(Duration::from_secs(123)));
        assert_eq!(
            parse_elapsed("1-02:03:04"),
            Some(Duration::from_secs(93_784))
        );
        assert!(command_is_agent_process(
            "node /Users/ryan/bin/codex",
            AgentKind::Codex
        ));
        assert!(command_is_agent_process(
            "/Users/ryan/.local/bin/claude --model fable",
            AgentKind::Claude
        ));
        assert!(!command_is_agent_process(
            "sh -c env codex",
            AgentKind::Codex
        ));
        assert!(!command_is_agent_process(
            "bash -lc claude-max",
            AgentKind::Claude
        ));
    }

    #[test]
    fn native_claude_executable_requires_a_secure_current_user_install() {
        let fixture = NativeClaudeFixture::new("identity", "2.1.241");
        let uid = rustix::process::geteuid().as_raw();
        let valid = fixture.executable.to_string_lossy();
        assert!(native_claude_version_executable_in(
            &valid,
            &fixture.home,
            uid
        ));

        assert!(!native_claude_version_executable_in(
            &fixture.versions.join("9.9.9").to_string_lossy(),
            &fixture.home,
            uid
        ));
        assert!(!native_claude_version_executable_in(
            &valid,
            &fixture.home,
            uid.wrapping_add(1)
        ));
        assert!(!native_claude_version_executable_in(
            &fixture
                .home
                .join(".local/share/claude/versions/../versions/2.1.241")
                .to_string_lossy(),
            &fixture.home,
            uid
        ));

        let non_executable = fixture.versions.join("2.1.242");
        fs::write(&non_executable, "not executable").unwrap();
        fs::set_permissions(&non_executable, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(!native_claude_version_executable_in(
            &non_executable.to_string_lossy(),
            &fixture.home,
            uid
        ));

        let directory = fixture.versions.join("2.1.243");
        fs::create_dir(&directory).unwrap();
        assert!(!native_claude_version_executable_in(
            &directory.to_string_lossy(),
            &fixture.home,
            uid
        ));

        let symlink_target = fixture.root.join("outside-native-binary");
        fs::write(&symlink_target, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&symlink_target, fs::Permissions::from_mode(0o700)).unwrap();
        let linked_file = fixture.versions.join("2.1.244");
        symlink(&symlink_target, &linked_file).unwrap();
        assert!(!native_claude_version_executable_in(
            &linked_file.to_string_lossy(),
            &fixture.home,
            uid
        ));

        let arbitrary = fixture.home.join("bin/2.1.245");
        fs::create_dir_all(arbitrary.parent().unwrap()).unwrap();
        fs::write(&arbitrary, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&arbitrary, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(!native_claude_version_executable_in(
            &arbitrary.to_string_lossy(),
            &fixture.home,
            uid
        ));

        let malformed = fixture.versions.join("current");
        fs::write(&malformed, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&malformed, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(!native_claude_version_executable_in(
            &malformed.to_string_lossy(),
            &fixture.home,
            uid
        ));

        let linked_home = fixture.root.join("linked-home");
        let linked_share = linked_home.join(".local/share");
        let real_claude = fixture.root.join("real-claude");
        let real_versions = real_claude.join("versions");
        fs::create_dir_all(&linked_share).unwrap();
        fs::create_dir_all(&real_versions).unwrap();
        let through_link = real_versions.join("2.1.246");
        fs::write(&through_link, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&through_link, fs::Permissions::from_mode(0o700)).unwrap();
        symlink(&real_claude, linked_share.join("claude")).unwrap();
        assert!(!native_claude_version_executable_in(
            &linked_home
                .join(".local/share/claude/versions/2.1.246")
                .to_string_lossy(),
            &linked_home,
            uid
        ));

        let linked_home_path = fixture.root.join("home-link");
        symlink(&fixture.home, &linked_home_path).unwrap();
        assert!(!native_claude_version_executable_in(
            &linked_home_path
                .join(".local/share/claude/versions/2.1.241")
                .to_string_lossy(),
            &linked_home_path,
            uid
        ));
    }

    #[test]
    fn native_codex_process_wins_over_its_node_launcher() {
        let table = ProcessTable {
            entries: HashMap::from([
                (10, (1, Some(Duration::from_secs(20)), "sh".to_owned())),
                (
                    11,
                    (
                        10,
                        Some(Duration::from_secs(19)),
                        "node /opt/codex/bin/codex".to_owned(),
                    ),
                ),
                (
                    12,
                    (
                        11,
                        Some(Duration::from_secs(18)),
                        "/opt/codex/vendor/bin/codex".to_owned(),
                    ),
                ),
            ]),
        };
        assert_eq!(
            table
                .agent_process_under(10, AgentKind::Codex)
                .map(|value| value.0),
            Some(12)
        );
    }

    #[test]
    fn process_ranking_only_inspects_the_selected_panes_descendants() {
        let table = ProcessTable {
            entries: HashMap::from([
                (10, (1, None, "sh".to_owned())),
                (11, (10, None, "claude".to_owned())),
                (12, (1, None, "unrelated".to_owned())),
            ]),
        };
        let mut inspected = Vec::new();
        let found = table.agent_process_under_ranked(10, AgentKind::Claude, |pid, _, _| {
            inspected.push(pid);
            u8::from(pid == 11)
        });
        inspected.sort_unstable();
        assert_eq!(inspected, [10, 11]);
        assert_eq!(found.map(|value| value.0), Some(11));
    }

    /// Opt-in production diagnosis. Uses only display-message, ps/native
    /// process inspection, and bounded log reads: no tmux creation, metadata
    /// writes, input injection, or agent/service restarts.
    #[test]
    #[ignore = "requires ATMUX_LIVE_CONVERSATION_PANE on an existing owner"]
    fn live_conversation_maps_selected_pane_without_mutation() {
        let pane_id = env::var("ATMUX_LIVE_CONVERSATION_PANE").unwrap();
        assert!(
            pane_id.strip_prefix('%').is_some_and(|id| {
                !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())
            })
        );
        let format =
            "#{pane_pid}\t#{pane_current_path}\t#{pane_current_command}\t#{pane_start_command}";
        let inspect = || Tmux::output(["display-message", "-p", "-t", &pane_id, format]).unwrap();
        let before = inspect();
        let fields = before
            .trim_end_matches(['\r', '\n'])
            .splitn(4, '\t')
            .collect::<Vec<_>>();
        assert_eq!(fields.len(), 4);
        let root_pid = fields[0].parse().unwrap();
        let kind = match env::var("ATMUX_LIVE_CONVERSATION_AGENT").as_deref() {
            Ok("codex") => AgentKind::Codex,
            Ok("claude") | Err(_) => AgentKind::Claude,
            _ => panic!("unsupported live check agent kind"),
        };
        let (pid, started) = ProcessTable::load(&[root_pid])
            .agent_process_under(root_pid, kind)
            .expect("live pane must have one detected native agent process");
        let session = Session {
            name: "read-only live check".to_owned(),
            description: None,
            description_source: None,
            attached: false,
            windows: 1,
            activity: 0,
            output_activity: 0,
            window_index: 0,
            pane_index: 0,
            pane_id,
            pane_pid: root_pid,
            pane_identity: String::new(),
            agent_pid: Some(pid),
            agent_started_ms: started,
            path: PathBuf::from(fields[1]),
            command: fields[2].to_owned(),
            launch_command: launch_command_label(fields[3]),
            title: String::new(),
            content: String::new(),
            content_hash: 0,
            agent: kind,
            profile: "Default".to_owned(),
            resume_lease: None,
            session_key: None,
            systemd_scope: None,
            memory_max_bytes: None,
            status: AgentStatus::Waiting,
        };
        let transcript = crate::transcript::read(&session, None).unwrap();
        assert!(
            transcript.available,
            "live native conversation mapping is unavailable"
        );
        let count = transcript.messages.as_ref().map_or(0, Vec::len);
        // A mapped session with no log yet, or one still resuming, explains
        // itself instead of listing entries.
        assert!(
            count > 0 || transcript.note.is_some(),
            "mapped native log has no visible entries"
        );
        assert!(
            before
                == Tmux::output(["display-message", "-p", "-t", &session.pane_id, format]).unwrap(),
            "live pane identity changed during read-only verification"
        );
        eprintln!(
            "Read-only live Conversation: source={}, pid={pid}, entries={count}, truncated={}, note={:?}",
            transcript.source, transcript.truncated, transcript.note
        );
    }

    #[test]
    #[ignore = "private child process fixture for the unlinked executable test"]
    fn conversation_process_fixture() {
        use std::io::Read as _;

        if env::var("ATMUX_TEST_CONVERSATION_CHILD").as_deref() != Ok("1") {
            return;
        }
        let _ = std::io::stdin().read(&mut [0_u8]);
    }

    #[test]
    fn unlinked_claude_requires_kernel_identity_not_just_matching_argv() {
        struct ChildGuard(std::process::Child);
        impl Drop for ChildGuard {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let fixture = NativeClaudeFixture::new("unlinked", "2.1.251");
        let uid = rustix::process::geteuid().as_raw();
        let test_executable = env::current_exe().unwrap();
        // Use our own native binary, not a renamed multicall coreutils binary
        // or a platform-signed macOS system executable with launch restrictions.
        fs::copy(&test_executable, &fixture.executable).unwrap();
        fs::set_permissions(&fixture.executable, fs::Permissions::from_mode(0o700)).unwrap();
        let spawn = |program: &Path| {
            ChildGuard(
                Command::new(program)
                    .arg0(&fixture.executable)
                    .args([
                        "--exact",
                        "tmux::tests::conversation_process_fixture",
                        "--ignored",
                    ])
                    .env("ATMUX_TEST_CONVERSATION_CHILD", "1")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap(),
            )
        };
        let child = spawn(&fixture.executable);
        // argv[0] can be forged, unlike the kernel's executable identity.
        let lookalike = spawn(&test_executable);
        fs::remove_file(&fixture.executable).unwrap();
        let command =
            shell_words::join([fixture.executable.to_string_lossy().as_ref(), "--ignored"]);
        let rank =
            |pid| agent_process_rank_in(&command, AgentKind::Claude, Some(&fixture.home), uid, pid);
        assert!(!native_claude_version_executable_in(
            &fixture.executable.to_string_lossy(),
            &fixture.home,
            uid
        ));
        assert_eq!(rank(None), 0);
        assert_eq!(rank(Some(lookalike.0.id())), 0);
        assert!(
            native_claude_version_path_in(
                &fixture.executable.to_string_lossy(),
                &fixture.home,
                uid,
                |_| true
            ),
            "canonical install parents must remain trusted after unlink"
        );
        assert!(
            running_executable_matches(child.0.id(), &fixture.executable, uid),
            "kernel must retain the executable path and owner after unlink"
        );
        assert_eq!(rank(Some(child.0.id())), 3);
        assert!(!running_executable_matches(
            child.0.id(),
            &fixture.executable,
            uid.wrapping_add(1)
        ));

        // An unsafe replacement is not equivalent to an updater removing the
        // old file; never bypass the normal file/parent validation for it.
        std::os::unix::fs::symlink("/bin/sleep", &fixture.executable).unwrap();
        assert_eq!(rank(Some(child.0.id())), 0);
        fs::remove_file(&fixture.executable).unwrap();
        fs::set_permissions(&fixture.versions, fs::Permissions::from_mode(0o777)).unwrap();
        assert_eq!(rank(Some(child.0.id())), 0);
        fs::set_permissions(&fixture.versions, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(rank(Some(child.0.id())), 3);
    }

    #[test]
    fn native_versioned_claude_process_wins_below_a_resume_wrapper() {
        let fixture = NativeClaudeFixture::new("resume-wrapper", "2.1.241");
        let uid = rustix::process::geteuid().as_raw();
        let table = ProcessTable {
            entries: HashMap::from([
                (20, (1, Some(Duration::from_secs(20)), "sh".to_owned())),
                (
                    21,
                    (
                        20,
                        Some(Duration::from_secs(19)),
                        "claude --resume 11111111-1111-1111-1111-111111111111".to_owned(),
                    ),
                ),
                (
                    22,
                    (
                        21,
                        Some(Duration::from_secs(18)),
                        format!(
                            "{} --resume 11111111-1111-1111-1111-111111111111",
                            fixture.executable.display()
                        ),
                    ),
                ),
            ]),
        };
        assert_eq!(
            table
                .agent_process_under_ranked(20, AgentKind::Claude, |_, command, kind| {
                    agent_process_rank_in(command, kind, Some(&fixture.home), uid, None)
                })
                .map(|value| value.0),
            Some(22)
        );
    }

    #[test]
    fn popup_command_reuses_the_current_tmux_socket() {
        let command = popup_attach_command("review one", "/tmp/tmux-1000/custom,42,0").unwrap();
        let tmux = tmux_program().to_string_lossy().into_owned();
        assert_eq!(
            shell_words::split(&command).unwrap(),
            vec![
                "env".to_owned(),
                "-u".to_owned(),
                "TMUX".to_owned(),
                "-u".to_owned(),
                "TMUX_PANE".to_owned(),
                tmux,
                "-S".to_owned(),
                "/tmp/tmux-1000/custom".to_owned(),
                "attach-session".to_owned(),
                "-t".to_owned(),
                "review one".to_owned(),
            ]
        );
    }
}
