use super::*;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

pub(crate) struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("atmux-events-{}", tmux::new_session_key().unwrap()));
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn event() -> AgentEvent {
    let mut event = AgentEvent::node_started("tron").unwrap();
    event.pane = "tron~%7".into();
    event.event_type = "agent.needs_input".into();
    event.reason = Some("permission".into());
    event
}

fn pane_session() -> Session {
    Session {
        name: "fake".into(),
        description: None,
        description_source: None,
        attached: false,
        windows: 1,
        activity: 0,
        output_activity: 0,
        window_index: 0,
        pane_index: 0,
        pane_id: "%7".into(),
        pane_pid: 123,
        pane_identity: "pane-v1-fake".into(),
        agent_pid: Some(123),
        agent_started_ms: None,
        path: PathBuf::from("/nonexistent/atmux-events-fixture"),
        command: "claude".into(),
        launch_command: String::new(),
        title: String::new(),
        content: "❯ ".into(),
        content_hash: 0,
        agent: AgentKind::Claude,
        profile: "fixture".into(),
        resume_lease: None,
        session_key: Some(tmux::new_session_key().unwrap()),
        systemd_scope: None,
        memory_max_bytes: None,
        status: crate::status::AgentStatus::Waiting,
    }
}

#[tokio::test]
async fn close_and_archive_deduplicate_by_generation_across_timestamps_and_restart() {
    let temp = Temp::new();
    let directory = temp.0.join("events");
    let log = EventLog::open(directory.clone(), EventsConfig::default()).unwrap();
    let base = event();
    for (instance, pid) in [
        ("pane-v1-original", 123),
        ("pane-v1-restored", 123),
        ("pane-v1-restored", 124),
    ] {
        for (kind, field) in [
            ("session.closed", "closed_ms"),
            ("session.archived", "archived_ms"),
        ] {
            for at in [100, 200] {
                let mut transition = base.clone();
                transition.id = tmux::new_session_key().unwrap();
                transition.event_type = kind.into();
                transition.reason = None;
                transition.instance_id = instance.into();
                transition.detail = json!({field:at,"agent_pid":pid});
                log.append(transition).unwrap();
            }
        }
    }
    assert_eq!(
        log.read(&EventQuery::default()).await.unwrap().events.len(),
        6
    );
    drop(log);
    let log = EventLog::open(directory, EventsConfig::default()).unwrap();
    for (kind, field) in [
        ("session.closed", "closed_ms"),
        ("session.archived", "archived_ms"),
    ] {
        let mut replay = base.clone();
        replay.id = tmux::new_session_key().unwrap();
        replay.event_type = kind.into();
        replay.reason = None;
        replay.instance_id = "pane-v1-restored".into();
        replay.detail = json!({field:300,"agent_pid":124});
        log.append(replay).unwrap();
    }
    assert_eq!(
        log.read(&EventQuery::default()).await.unwrap().events.len(),
        6
    );
}

#[tokio::test]
async fn late_native_exit_uses_last_known_pid_for_registry_deduplication() {
    let temp = Temp::new();
    let service = EventService::open(
        EventsConfig {
            directory: Some(temp.0.join("events")),
            ..Default::default()
        },
        "tron".into(),
        false,
    )
    .unwrap();
    let mut session = pane_session();
    service.observe(std::slice::from_ref(&session));
    let registry_exit = AgentEvent::from_session("tron", &session, "agent.exited", None).unwrap();
    session.agent_pid = None;
    let hook = hooks::HookDelivery {
        harness: "claude".into(),
        pane: session.pane_id.clone(),
        parent_pid: 1,
        event: None,
        payload: json!({"hook_event_name":"SessionEnd"}),
    };
    service.ingest_hook(&session, &hook).unwrap();
    service.emit(registry_exit).unwrap();
    service.observe(&[]);
    let events = service
        .owner
        .read(&EventQuery {
            types: Some("agent.exited".into()),
            ..Default::default()
        })
        .await
        .unwrap()
        .events;
    assert_eq!(events.len(), 1, "{events:#?}");
    assert_eq!(events[0].event.detail["agent_pid"], 123);
}

#[tokio::test]
async fn native_and_status_signals_deduplicate_across_multiple_claude_turns() {
    let temp = Temp::new();
    let service = EventService::open(
        EventsConfig {
            directory: Some(temp.0.join("events")),
            ..EventsConfig::default()
        },
        "tron".into(),
        false,
    )
    .unwrap();
    let mut session = pane_session();
    service.observe(std::slice::from_ref(&session));
    session.status = crate::status::AgentStatus::Working;
    service.observe(std::slice::from_ref(&session));
    session.status = crate::status::AgentStatus::Waiting;
    service.observe(std::slice::from_ref(&session));
    let count = service
        .owner
        .read(&EventQuery::default())
        .await
        .unwrap()
        .events
        .len();
    let mut hook = hooks::HookDelivery {
        harness: "claude".into(),
        pane: session.pane_id.clone(),
        parent_pid: 1,
        event: None,
        payload: json!({"hook_event_name":"Stop"}),
    };
    service.ingest_hook(&session, &hook).unwrap();
    service.ingest_hook(&session, &hook).unwrap();
    assert_eq!(
        service
            .owner
            .read(&EventQuery::default())
            .await
            .unwrap()
            .events
            .len(),
        count
    );
    for _ in 0..2 {
        hook.payload = json!({"hook_event_name":"UserPromptSubmit","prompt":"secret"});
        service.ingest_hook(&session, &hook).unwrap();
        hook.payload = json!({"hook_event_name":"Stop"});
        service.ingest_hook(&session, &hook).unwrap();
    }
    let snapshot = service.owner.read(&EventQuery::default()).await.unwrap();
    assert_eq!(
        snapshot
            .events
            .iter()
            .filter(|v| v.event.event_type == "agent.turn_completed")
            .count(),
        3
    );
    assert_eq!(
        snapshot
            .events
            .iter()
            .filter(|v| v.event.event_type == "agent.working")
            .count(),
        3
    );
    assert_eq!(
        snapshot
            .events
            .iter()
            .filter(|v| v.event.event_type == "agent.started")
            .count(),
        1
    );
    hook.payload =
        json!({"hook_event_name":"Notification","notification_type":"permission_prompt"});
    service.ingest_hook(&session, &hook).unwrap();
    let cursor = service
        .owner
        .read(&EventQuery::default())
        .await
        .unwrap()
        .next;
    session.status = crate::status::AgentStatus::Working;
    service.observe(std::slice::from_ref(&session));
    session.status = crate::status::AgentStatus::Waiting;
    service.observe(std::slice::from_ref(&session));
    assert!(
        service
            .owner
            .read(&EventQuery {
                after: Some(cursor),
                ..EventQuery::default()
            })
            .await
            .unwrap()
            .events
            .is_empty()
    );
}

#[test]
fn startup_and_permission_dialog_reasons_are_stable() {
    for content in [
        "Claude Code development channels\n❯ 1. Continue\n  2. Exit\nEnter to confirm",
        "Do you trust the files in this folder?\n❯ 1. Yes, I trust this folder\nEnter to confirm",
    ] {
        assert!(crate::status::startup_prompt(AgentKind::Claude, content));
        assert_eq!(
            crate::status::input_reason(AgentKind::Claude, content),
            Some("startup_prompt")
        );
        assert_eq!(
            crate::status::classify(
                AgentKind::Claude,
                content,
                "",
                "",
                true,
                &crate::config::StatusConfig::default()
            ),
            crate::status::AgentStatus::Waiting
        );
    }
    assert_eq!(
        crate::status::input_reason(AgentKind::Codex, "Allow this command?\nYes, allow"),
        Some("permission")
    );
    assert_eq!(
        crate::status::input_reason(AgentKind::Codex, "Implement this plan?"),
        Some("plan_approval")
    );
    assert!(!crate::status::startup_prompt(
        AgentKind::Claude,
        "Do you trust the files in this folder?\nPreviously approved\n❯ "
    ));
    assert_eq!(
        crate::status::input_reason(AgentKind::Claude, "Allow this command\nCompleted\n❯ "),
        None
    );
}

#[test]
fn native_question_hooks_and_answers_have_no_message_body() {
    for (harness, tool, reason) in [
        ("claude", "AskUserQuestion", "question"),
        ("claude", "ExitPlanMode", "plan_approval"),
        ("codex", "request_user_input", "question"),
        ("codex", "request_user_input_async", "question"),
    ] {
        let mut delivery = hooks::HookDelivery {
            harness: harness.into(),
            pane: "%7".into(),
            parent_pid: 1,
            event: None,
            payload: json!({"hook_event_name":"PreToolUse", "tool_name":tool, "tool_input":{"questions":[{"question":"secret question"}], "plan":"secret plan"}}),
        };
        let mut mapped = event();
        assert!(hooks::map_hook(&mut mapped, &delivery));
        assert_eq!(mapped.reason.as_deref(), Some(reason));
        assert!(
            !String::from_utf8(mapped.bounded_json().unwrap())
                .unwrap()
                .contains("secret")
        );
        delivery.payload["hook_event_name"] = json!("PostToolUse");
        assert!(hooks::map_hook(&mut mapped, &delivery));
        assert_eq!(mapped.event_type, "agent.working");
        assert!(mapped.reason.is_none());
    }
}

#[test]
fn envelope_requires_uuidv7_known_types_reasons_and_size() {
    let good = event();
    assert!(good.validate().is_ok());
    let mut bad = good.clone();
    bad.id = "INVALID".into();
    assert!(bad.validate().is_err());
    bad = good.clone();
    bad.event_type = "agent.unknown".into();
    assert!(bad.validate().is_err());
    bad = good.clone();
    bad.reason = Some("unknown".into());
    assert!(bad.validate().is_err());
    bad = good.clone();
    bad.time = "2026-09-30T12:00:00-06:00".into();
    assert!(bad.validate().is_err());
    bad = good.clone();
    bad.summary = Some("x".repeat(2049));
    assert!(bad.validate().is_err());
    bad = good.clone();
    bad.summary = Some("two\nlines".into());
    assert!(bad.validate().is_err());
    bad = good.clone();
    bad.detail = json!({"digest":"x".repeat(MAX_EVENT_BYTES)});
    assert!(bad.bounded_json().is_err());
    bad = good;
    bad.project.remote = Some("https://token@github.com/org/repo?token=x".into());
    assert!(bad.validate().is_err());
}

#[test]
fn remote_urls_strip_credentials_queries_and_fragments() {
    for (raw, clean) in [
        (
            "https://me:secret@github.com/org/repo.git?token=secret#private",
            "https://github.com/org/repo.git",
        ),
        (
            "git@github.com:org/repo.git",
            "ssh://github.com/org/repo.git",
        ),
        (
            "ssh://git:password@example.com/repo",
            "ssh://example.com/repo",
        ),
    ] {
        assert_eq!(credential_free_remote(raw).as_deref(), Some(clean));
    }
    assert!(credential_free_remote("file:///tmp/repo").is_none());
    assert!(credential_free_remote("https://host/\nsecret").is_none());
}

#[test]
fn native_hook_fixtures_map_without_leaking_message_or_tool_bodies() {
    for (harness, payload, kind, reason) in [
        (
            "claude",
            include_str!("../../tests/fixtures/agent-events/claude-notification.json"),
            "agent.needs_input",
            Some("permission"),
        ),
        (
            "codex",
            include_str!("../../tests/fixtures/agent-events/codex-permission.json"),
            "agent.needs_input",
            Some("permission"),
        ),
        (
            "codex",
            include_str!("../../tests/fixtures/agent-events/codex-stop.json"),
            "agent.turn_completed",
            None,
        ),
    ] {
        let delivery = hooks::HookDelivery {
            harness: harness.into(),
            pane: "%7".into(),
            parent_pid: 123,
            event: None,
            payload: serde_json::from_str(payload).unwrap(),
        };
        let mut event = event();
        assert!(hooks::map_hook(&mut event, &delivery));
        assert_eq!(event.event_type, kind);
        assert_eq!(event.reason.as_deref(), reason);
        assert_eq!(event.harness, harness);
        let serialized = String::from_utf8(event.bounded_json().unwrap()).unwrap();
        assert!(!serialized.contains("Raw"));
        assert!(!serialized.contains("secret-token"));
        assert!(!serialized.contains("transcript_path"));
    }
}

#[test]
fn all_supported_hook_mappings_and_ignored_notifications() {
    for harness in ["claude", "codex"] {
        for (name, kind, reason) in [
            ("SessionStart", "agent.started", Some("launch")),
            ("SessionEnd", "agent.exited", None),
            ("UserPromptSubmit", "agent.working", None),
            ("PreCompact", "agent.compacted", None),
        ] {
            let delivery = hooks::HookDelivery {
                harness: harness.into(),
                pane: "%7".into(),
                parent_pid: 123,
                event: None,
                payload: json!({"hook_event_name":name,"trigger":"auto","prompt":"secret"}),
            };
            let mut event = event();
            assert!(hooks::map_hook(&mut event, &delivery));
            assert_eq!(event.event_type, kind);
            assert_eq!(event.reason.as_deref(), reason);
            event.validate().unwrap();
        }
    }
    let mut delivery = hooks::HookDelivery {
        harness: "claude".into(),
        pane: "%7".into(),
        parent_pid: 1,
        event: None,
        payload: json!({"hook_event_name":"Notification", "notification_type":"idle_prompt"}),
    };
    let mut e = event();
    assert!(hooks::map_hook(&mut e, &delivery));
    assert_eq!(e.reason.as_deref(), Some("idle_prompt"));
    delivery.payload["notification_type"] = json!("auth_success");
    assert!(!hooks::map_hook(&mut e, &delivery));
    delivery.harness = "codex".into();
    assert!(!hooks::map_hook(&mut e, &delivery));
}

#[test]
fn injection_is_valid_process_scoped_json_and_toml_and_optional() {
    let binary = std::path::Path::new("/tmp/atmux with spaces");
    let claude = hooks::injection_args("claude", binary).unwrap();
    let settings: Value = serde_json::from_str(&claude[1]).unwrap();
    assert!(settings["hooks"]["Notification"].is_array());
    assert_eq!(settings.as_object().unwrap().len(), 1);
    let codex = hooks::injection_args("codex", binary).unwrap();
    for override_value in codex.windows(2).filter(|v| v[0] == "-c").map(|v| &v[1]) {
        let config: toml::Value = toml::from_str(override_value).unwrap();
        assert!(config.is_table());
    }
    assert!(codex.iter().any(|v| v == "--dangerously-bypass-hook-trust"));
    assert!(!codex.iter().any(|v| v.contains("Notification")));
    let original = vec![
        "env".into(),
        "CLAUDE_CONFIG_DIR=/tmp/store".into(),
        "/tmp/claude-max".into(),
        "--resume".into(),
        "id".into(),
    ];
    assert_eq!(inject_command(original.clone(), false).unwrap(), original);
    let injected = inject_command(original, true).unwrap();
    assert_eq!(injected[3], "--settings");
    assert!(injected.contains(&"--resume".into()));
    assert_eq!(inject_command(injected.clone(), true).unwrap(), injected);
    let mut config: crate::config::Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
    let original = config.profiles.clone();
    configure_profiles(&mut config).unwrap();
    assert_eq!(config.profiles, original);
    config.events = Some(EventsConfig::default());
    configure_profiles(&mut config).unwrap();
    let first = config.profiles.clone();
    configure_profiles(&mut config).unwrap();
    assert_eq!(config.profiles, first);
}

#[tokio::test]
async fn spool_paging_filtered_cursors_and_long_poll_do_not_lose_wakeups() {
    let temp = Temp::new();
    let log = Arc::new(EventLog::open(temp.0.join("log"), EventsConfig::default()).unwrap());
    let a = event();
    log.append(a.clone()).unwrap();
    log.append(a.clone()).unwrap();
    let page = log.read(&EventQuery::default()).await.unwrap();
    assert_eq!(page.events.len(), 1);
    assert!(!page.reset);
    let cursor = page.next;
    let reader = log.clone();
    let after = cursor.clone();
    let wait = tokio::spawn(async move {
        reader
            .read(&EventQuery {
                after: Some(after),
                wait: Some(2),
                ..EventQuery::default()
            })
            .await
            .unwrap()
    });
    tokio::time::sleep(Duration::from_millis(20)).await;
    log.append(event()).unwrap();
    assert_eq!(wait.await.unwrap().events.len(), 1);
    let filtered = log
        .read(&EventQuery {
            after: Some(cursor),
            types: Some("agent.working".into()),
            ..EventQuery::default()
        })
        .await
        .unwrap();
    assert!(filtered.events.is_empty());
    assert!(filtered.next.ends_with(":2"));
    assert!(
        log.read(&EventQuery {
            after: Some("bad".into()),
            ..EventQuery::default()
        })
        .await
        .is_err()
    );
    assert!(
        log.read(&EventQuery {
            wait: Some(31),
            ..EventQuery::default()
        })
        .await
        .is_err()
    );
    assert!(
        log.read(&EventQuery {
            limit: Some(101),
            ..EventQuery::default()
        })
        .await
        .is_err()
    );
    let future = log
        .read(&EventQuery {
            after: Some(format!("{}:999", filtered.epoch)),
            ..EventQuery::default()
        })
        .await
        .unwrap();
    assert!(future.reset);
}

#[tokio::test]
async fn spool_tail_starts_at_recent_filtered_events_then_follows_without_gaps() {
    let temp = Temp::new();
    let log = EventLog::open(temp.0.join("log"), EventsConfig::default()).unwrap();
    let mut wanted = Vec::new();
    for index in 0..250 {
        let mut item = event();
        if index % 2 == 0 {
            wanted.push(item.id.clone());
        } else {
            item.event_type = "agent.working".into();
            item.reason = None;
        }
        log.append(item).unwrap();
    }
    let query = EventQuery {
        tail: true,
        limit: Some(3),
        types: Some("agent.needs_input".into()),
        wait: Some(25),
        ..EventQuery::default()
    };
    let page = tokio::time::timeout(Duration::from_secs(1), log.read(&query))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        page.events.iter().map(|v| &v.event.id).collect::<Vec<_>>(),
        wanted[wanted.len() - 3..].iter().collect::<Vec<_>>()
    );
    assert!(
        page.next.ends_with(":250"),
        "cursor includes later unmatched events"
    );
    assert!(!page.reset);
    let mut new_ids = Vec::new();
    for _ in 0..5 {
        let item = event();
        new_ids.push(item.id.clone());
        log.append(item).unwrap();
    }
    let next = log
        .read(&EventQuery {
            after: Some(page.next),
            ..query.clone()
        })
        .await
        .unwrap();
    assert_eq!(
        next.events.iter().map(|v| &v.event.id).collect::<Vec<_>>(),
        new_ids[..3].iter().collect::<Vec<_>>()
    );
    let last = log
        .read(&EventQuery {
            after: Some(next.next),
            ..query.clone()
        })
        .await
        .unwrap();
    assert_eq!(
        last.events.iter().map(|v| &v.event.id).collect::<Vec<_>>(),
        new_ids[3..].iter().collect::<Vec<_>>()
    );
    let reset = log
        .read(&EventQuery {
            after: Some("00000000-0000-7000-8000-000000000000:1".into()),
            ..query
        })
        .await
        .unwrap();
    assert!(reset.reset);
    assert_eq!(
        reset.events.iter().map(|v| &v.event.id).collect::<Vec<_>>(),
        new_ids[2..].iter().collect::<Vec<_>>()
    );
    assert!(reset.next.ends_with(":255"));
    // Audit/federation readers keep the default oldest-first contract.
    let audit = log
        .read(&EventQuery {
            limit: Some(1),
            ..EventQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(audit.events[0].event.id, wanted[0]);
}

#[tokio::test]
async fn spool_tail_empty_snapshot_returns_immediately_and_respects_byte_limit() {
    let temp = Temp::new();
    let log = EventLog::open(temp.0.join("log"), EventsConfig::default()).unwrap();
    let query = EventQuery {
        tail: true,
        wait: Some(25),
        limit: Some(100),
        ..EventQuery::default()
    };
    let empty = tokio::time::timeout(Duration::from_secs(1), log.read(&query))
        .await
        .unwrap()
        .unwrap();
    assert!(empty.events.is_empty());
    for _ in 0..20 {
        let mut item = event();
        item.detail = json!({"text": "x".repeat(48 * 1024)});
        log.append(item).unwrap();
    }
    let page = log.read(&query).await.unwrap();
    assert!(serde_json::to_vec(&page).unwrap().len() <= MAX_PAGE_BYTES);
    assert!(page.events.len() < 20);
    assert_eq!(page.events.last().unwrap().seq, 20);
    assert!(page.next.ends_with(":20"));
    let filtered = tokio::time::timeout(
        Duration::from_secs(1),
        log.read(&EventQuery {
            types: Some("agent.exited".into()),
            ..query
        }),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(filtered.events.is_empty());
    assert_eq!(filtered.next, page.next);
}

#[tokio::test]
async fn spool_restarts_rotation_retention_reset_and_partial_tail_recovery() {
    use std::io::Write as _;
    let temp = Temp::new();
    let path = temp.0.join("log");
    let config = EventsConfig {
        max_bytes: 256 * 1024,
        segment_bytes: 72 * 1024,
        retention_seconds: 1,
        ..EventsConfig::default()
    };
    let log = EventLog::open(path.clone(), config.clone()).unwrap();
    let mut first = None;
    for _ in 0..15 {
        let mut event = event();
        event.detail = json!({"digest":"x".repeat(48 * 1024)});
        log.append(event).unwrap();
        if first.is_none() {
            first = Some(log.read(&EventQuery::default()).await.unwrap().next);
        }
    }
    let old = first.unwrap();
    let page = log
        .read(&EventQuery {
            after: Some(old),
            ..EventQuery::default()
        })
        .await
        .unwrap();
    assert!(page.reset);
    assert!(page.events.len() <= 5);
    let size: u64 = fs::read_dir(&path)
        .unwrap()
        .map(|v| v.unwrap().metadata().unwrap().len())
        .sum();
    assert!(size < config.max_bytes + 8192);
    let cursor = page.next.clone();
    drop(log);
    let mut paths: Vec<_> = fs::read_dir(&path)
        .unwrap()
        .map(|v| v.unwrap().path())
        .filter(|v| v.extension().is_some_and(|v| v == "jsonl"))
        .collect();
    paths.sort();
    fs::OpenOptions::new()
        .append(true)
        .open(paths.last().unwrap())
        .unwrap()
        .write_all(b"{\"seq\":")
        .unwrap();
    let log = EventLog::open(path.clone(), config.clone()).unwrap();
    assert!(
        log.read(&EventQuery {
            after: Some(cursor.clone()),
            ..EventQuery::default()
        })
        .await
        .unwrap()
        .events
        .is_empty()
    );
    log.append(event()).unwrap();
    drop(log);
    for path in paths {
        if path.exists() {
            fs::File::open(path)
                .unwrap()
                .set_modified(std::time::SystemTime::now() - Duration::from_secs(5))
                .unwrap();
        }
    }
    let log = EventLog::open(path.clone(), config.clone()).unwrap();
    assert!(
        log.read(&EventQuery {
            after: Some(cursor),
            ..EventQuery::default()
        })
        .await
        .unwrap()
        .reset
    );
    let epoch = log.read(&EventQuery::default()).await.unwrap().epoch;
    drop(log);
    fs::remove_dir_all(&path).unwrap();
    let log = EventLog::open(path, config).unwrap();
    let reset = log
        .read(&EventQuery {
            after: Some(format!("{epoch}:0")),
            ..EventQuery::default()
        })
        .await
        .unwrap();
    assert!(reset.reset);
    assert_ne!(reset.epoch, epoch);
}

#[tokio::test]
async fn federation_checkpoints_survive_restart_and_replay_is_deduplicated() {
    let temp = Temp::new();
    let config = EventsConfig {
        directory: Some(temp.0.join("home")),
        ..EventsConfig::default()
    };
    let service = EventService::open(config.clone(), "home".into(), true).unwrap();
    let epoch = tmux::new_session_key().unwrap();
    let mut remote = event();
    remote.machine = "remote".into();
    remote.pane = "remote~%8".into();
    let page = EventPage {
        epoch: epoch.clone(),
        next: format!("{epoch}:1"),
        reset: false,
        events: vec![StoredEvent {
            seq: 1,
            event: remote,
        }],
    };
    service.import_page("remote", &page).unwrap();
    service.import_page("remote", &page).unwrap();
    assert_eq!(
        service
            .fleet
            .read(&EventQuery::default())
            .await
            .unwrap()
            .events
            .len(),
        1
    );
    drop(service);
    let service = EventService::open(config, "home".into(), true).unwrap();
    service.import_page("remote", &page).unwrap();
    assert_eq!(
        service
            .fleet
            .read(&EventQuery::default())
            .await
            .unwrap()
            .events
            .len(),
        1
    );
    assert!(service.import_page("imposter", &page).is_err());
}

#[derive(Default)]
struct FakeProducer {
    values: Mutex<Vec<Publication>>,
    fail: std::sync::atomic::AtomicBool,
    // Records the broker's receipt but returns an ambiguous failure once.
    fail_after: std::sync::atomic::AtomicUsize,
    fail_topic: Mutex<Option<String>>,
}
type Publication = (String, Vec<u8>, Vec<u8>);
impl sink::Producer for FakeProducer {
    fn publish<'a>(
        &'a self,
        topic: &'a str,
        key: &'a [u8],
        value: &'a [u8],
    ) -> sink::PublishFuture<'a> {
        Box::pin(async move {
            if self.fail.load(std::sync::atomic::Ordering::Relaxed)
                || self.fail_topic.lock().unwrap().as_deref() == Some(topic)
            {
                anyhow::bail!("fake offline");
            }
            let mut values = self.values.lock().unwrap();
            values.push((topic.into(), key.to_vec(), value.to_vec()));
            if self.fail_after.load(std::sync::atomic::Ordering::Relaxed) == values.len() {
                anyhow::bail!("fake ambiguous acknowledgement");
            }
            Ok(())
        })
    }
}
#[tokio::test]
async fn sink_retries_without_advancing_and_wraps_the_verified_platform_contract() {
    let temp = Temp::new();
    let log = EventLog::open(temp.0.join("log"), EventsConfig::default()).unwrap();
    let event = event();
    let key = event.session_key.clone();
    log.append(event).unwrap();
    let producer = FakeProducer::default();
    let config = RedpandaConfig::default();
    producer
        .fail
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(
        sink::publish_page(&log, &config, &producer, None)
            .await
            .is_err()
    );
    producer
        .fail
        .store(false, std::sync::atomic::Ordering::Relaxed);
    let next = sink::publish_page(&log, &config, &producer, None)
        .await
        .unwrap();
    sink::publish_page(&log, &config, &producer, Some(next))
        .await
        .unwrap();
    let values = producer.values.lock().unwrap();
    assert_eq!(values.len(), 1);
    assert_eq!(values[0].0, "atmux.agent.events.v1");
    assert_eq!(values[0].1, key.as_bytes());
    let value: Value = serde_json::from_slice(&values[0].2).unwrap();
    assert_eq!(value["envelopeVersion"], 2);
    assert_eq!(value["securityContext"]["platform"], "SYSTEM");
    assert_eq!(value["securityContext"]["tenantId"], config.tenant_id);
    assert_eq!(value["eventPayload"]["tenantId"], config.tenant_id);
    assert_eq!(value["eventPayload"]["schema"], SCHEMA);
    assert!(value["securityContext"]["token"].is_null());
}

fn remote_summary() -> crate::control::SessionSummary {
    serde_json::from_value(json!({
        "id":"remote~%7", "machine":"remote", "pane_id":"%7", "instance_id":"pane-v1-fixture",
        "session_key":tmux::new_session_key().unwrap(), "name":"fixture", "status":"working",
        "agent":"codex", "profile":"fixture", "attached":false, "activity":0,
        "path":"/fixture/project", "title":"", "command":"codex", "windows":1,
        "window_index":0, "pane_index":0, "content_hash":"fixture"
    }))
    .unwrap()
}

#[tokio::test]
async fn coordinator_summary_events_are_durable_deduplicated_and_never_owner_events() {
    let temp = Temp::new();
    let settings = EventsConfig {
        directory: Some(temp.0.join("events")),
        inject_hooks: false,
        redpanda: Some(RedpandaConfig::default()),
        ..EventsConfig::default()
    };
    let mut config = crate::config::Config {
        events: Some(settings.clone()),
        ..crate::config::Config::default()
    };
    config.node.coordinator_only = true;
    let control = crate::control::test_control_with_config(&["remote"], config);
    let session = remote_summary();
    let detail = json!({"title":"Durable summaries", "description":"Keep context",
        "digest":"Completed event integration. Validate publication next.", "digest_version":3});
    control.summary_updated_hook(&session, detail.clone());
    let page = control
        .agent_events(EventQuery::default(), false)
        .await
        .unwrap();
    assert_eq!(page.events.len(), 1);
    let event = page.events[0].event.clone();
    assert_eq!(event.event_type, "agent.summary_updated");
    assert_eq!(event.detail, detail);
    assert_eq!(event.machine, session.machine);
    assert_eq!(
        event.session_key,
        session.session_key.as_ref().unwrap().as_str()
    );
    assert_eq!(event.pane, session.id);
    assert_eq!(event.instance_id, session.instance_id);
    assert!(control.emit_agent_event(event.clone()).is_err());
    control.append_fleet_agent_event(event.clone()).unwrap();
    let mut invalid = event;
    invalid.pane = "imposter~%7".into();
    assert!(control.append_fleet_agent_event(invalid).is_err());
    assert!(
        control
            .agent_events(EventQuery::default(), true)
            .await
            .unwrap()
            .events
            .is_empty()
    );
    drop(control);
    let service = EventService::open(settings.clone(), "local".into(), true).unwrap();
    assert_eq!(
        service
            .fleet
            .read(&EventQuery::default())
            .await
            .unwrap()
            .events
            .len(),
        1
    );
    let producer = FakeProducer::default();
    service.publish_pending(&producer).await.unwrap();
    drop(service);
    let service = EventService::open(settings, "local".into(), true).unwrap();
    service.publish_pending(&producer).await.unwrap();
    let values = producer.values.lock().unwrap();
    assert_eq!(values.len(), 1);
    let published: Value = serde_json::from_slice(&values[0].2).unwrap();
    assert_eq!(published["eventPayload"]["detail"], detail);
    assert_eq!(values[0].1, session.session_key.unwrap().as_bytes());

    let owner = EventService::open(
        EventsConfig {
            directory: Some(temp.0.join("owner-only")),
            ..EventsConfig::default()
        },
        "local".into(),
        false,
    )
    .unwrap();
    let foreign = AgentEvent::from_summary(&remote_summary(), "session.closed", None).unwrap();
    assert!(owner.append_fleet(foreign.clone()).is_err());
    assert!(owner.emit(foreign).is_err());
    assert!(
        owner
            .enqueue_publication("entity-change", b"key", b"value")
            .is_err()
    );
}

#[tokio::test]
async fn summary_search_enqueue_survives_restart_and_ambiguous_ack_in_snapshot_order() {
    let temp = Temp::new();
    let settings = EventsConfig {
        directory: Some(temp.0.join("events")),
        redpanda: Some(RedpandaConfig::default()),
        ..EventsConfig::default()
    };
    let mut config = crate::config::Config {
        events: Some(settings.clone()),
        ..crate::config::Config::default()
    };
    config.node.coordinator_only = true;
    let control = crate::control::test_control_with_config(&[], config);
    let publications: Vec<_> = [
        include_str!("../../tests/fixtures/atmux-search/session-created.json"),
        include_str!("../../tests/fixtures/atmux-search/session-updated.json"),
        include_str!("../../tests/fixtures/atmux-search/session-archived.json"),
    ]
    .into_iter()
    .map(|fixture| {
        let envelope: crate::session_search::SearchEnvelope =
            serde_json::from_str(fixture).unwrap();
        crate::session_search::SearchPublication {
            topic: crate::session_search::SEARCH_TOPIC,
            key: envelope.event_payload.entity_id.clone(),
            envelope,
        }
    })
    .collect();
    for publication in &publications {
        control.summary_search_document_hook(publication).unwrap();
    }
    drop(control);
    let producer = FakeProducer::default();
    producer
        .fail_after
        .store(2, std::sync::atomic::Ordering::Relaxed);
    let service = EventService::open(settings.clone(), "local".into(), true).unwrap();
    assert!(service.publish_pending(&producer).await.is_err());
    assert_eq!(producer.values.lock().unwrap().len(), 2);
    drop(service);
    let service = EventService::open(settings.clone(), "local".into(), true).unwrap();
    service.publish_pending(&producer).await.unwrap();
    drop(service);
    let service = EventService::open(settings, "local".into(), true).unwrap();
    service.publish_pending(&producer).await.unwrap();
    let values = producer.values.lock().unwrap();
    let expected = [0, 1, 1, 2].map(|i| {
        (
            "entity-change".to_owned(),
            publications[i].key.as_bytes().to_vec(),
            publications[i].value().unwrap(),
        )
    });
    assert_eq!(*values, expected);
}

#[tokio::test]
async fn summary_attention_follows_lifecycle_events_and_ignores_other_generations() {
    let temp = Temp::new();
    let mut config = crate::config::Config {
        events: Some(EventsConfig {
            directory: Some(temp.0.join("events")),
            ..EventsConfig::default()
        }),
        ..crate::config::Config::default()
    };
    config.node.coordinator_only = true;
    let control = crate::control::test_control_with_config(&["remote"], config);
    let mut session = remote_summary();
    control.apply_machine_sessions("remote", vec![session.clone()], None);
    for reason in ["permission", "question", "startup_prompt", "plan_approval"] {
        control
            .append_fleet_agent_event(
                AgentEvent::from_summary(&session, "agent.needs_input", Some(reason)).unwrap(),
            )
            .unwrap();
        assert_eq!(
            control
                .agent_summary(&session.id)
                .unwrap()
                .needs_input_reason
                .as_deref(),
            Some(reason)
        );
    }
    control.summary_updated_hook(
        &session,
        json!({"title":"Context", "description":"", "digest":"Safe digest", "digest_version":1}),
    );
    assert_eq!(
        control
            .agent_summary(&session.id)
            .unwrap()
            .needs_input_reason
            .as_deref(),
        Some("plan_approval")
    );
    session.status = "waiting".into();
    control.apply_machine_sessions("remote", vec![session.clone()], None);
    control
        .append_fleet_agent_event(
            AgentEvent::from_summary(&session, "agent.working", None).unwrap(),
        )
        .unwrap();
    assert!(
        control
            .agent_summary(&session.id)
            .unwrap()
            .needs_input_reason
            .is_none()
    );
    let mut stale = session.clone();
    stale.instance_id = "pane-v1-old".into();
    control
        .append_fleet_agent_event(
            AgentEvent::from_summary(&stale, "agent.needs_input", Some("permission")).unwrap(),
        )
        .unwrap();
    stale = session.clone();
    stale.machine = "another".into();
    control
        .append_fleet_agent_event(
            AgentEvent::from_summary(&stale, "agent.needs_input", Some("question")).unwrap(),
        )
        .unwrap();
    assert!(
        control
            .agent_summary(&session.id)
            .unwrap()
            .needs_input_reason
            .is_none()
    );
    session.instance_id = "pane-v1-replacement".into();
    control.apply_machine_sessions("remote", vec![session.clone()], None);
    assert_eq!(
        control
            .agent_summary(&session.id)
            .unwrap()
            .needs_input_reason
            .as_deref(),
        Some("idle_prompt")
    );
}

#[tokio::test]
async fn outbox_bounds_reject_enqueue_without_evicting_pending_bytes() {
    let temp = Temp::new();
    let path = temp.0.join("outbox");
    let outbox = outbox::PublicationOutbox::open(path.clone(), 2000).unwrap();
    let value = vec![0_u8; 1000];
    outbox.enqueue("entity-change", b"key", &value).unwrap();
    assert!(outbox.enqueue("entity-change", b"key", &value).is_err());
    assert!(outbox.enqueue("bad/topic", b"key", b"value").is_err());
    assert!(
        outbox
            .enqueue("entity-change", &[0; 4097], b"value")
            .is_err()
    );
    assert!(
        outbox
            .enqueue("entity-change", b"key", &vec![0; 128 * 1024 + 1])
            .is_err()
    );
    assert!(outbox::PublicationOutbox::open(path.clone(), 2000).is_err());
    for entry in fs::read_dir(&path).unwrap() {
        assert_eq!(
            entry.unwrap().metadata().unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    drop(outbox);
    let outbox = outbox::PublicationOutbox::open(path, 2000).unwrap();
    let producer = FakeProducer::default();
    assert_eq!(outbox.publish_pending(&producer).await.unwrap(), 1);
    assert_eq!(producer.values.lock().unwrap()[0].2, value);
    outbox.enqueue("entity-change", b"key", b"newer").unwrap();
    assert_eq!(outbox.publish_pending(&producer).await.unwrap(), 1);
}

#[tokio::test]
async fn outbox_ack_checkpoint_prevents_old_replay_after_interrupted_cleanup() {
    let temp = Temp::new();
    let path = temp.0.join("outbox");
    let outbox = outbox::PublicationOutbox::open(path.clone(), 2000).unwrap();
    outbox.enqueue("entity-change", b"a", b"first").unwrap();
    let first = path.join("00000000000000000001.json");
    let backup = temp.0.join("backup.json");
    fs::copy(&first, &backup).unwrap();
    let producer = FakeProducer::default();
    assert_eq!(outbox.publish_pending(&producer).await.unwrap(), 1);
    outbox.enqueue("entity-change", b"a", b"second").unwrap();
    // Simulate an acknowledged file surviving an interrupted deletion.
    fs::copy(backup, first).unwrap();
    let partial = path.join("00000000000000000003.tmp");
    fs::write(&partial, "{partial").unwrap();
    fs::set_permissions(&partial, fs::Permissions::from_mode(0o600)).unwrap();
    drop(outbox);
    let outbox = outbox::PublicationOutbox::open(path, 2000).unwrap();
    assert_eq!(outbox.publish_pending(&producer).await.unwrap(), 1);
    assert_eq!(
        *producer.values.lock().unwrap(),
        vec![
            ("entity-change".into(), b"a".to_vec(), b"first".to_vec()),
            ("entity-change".into(), b"a".to_vec(), b"second".to_vec())
        ]
    );
}

#[tokio::test]
async fn sink_drains_each_stream_even_when_the_other_topic_fails() {
    let temp = Temp::new();
    let settings = EventsConfig {
        directory: Some(temp.0.join("events")),
        redpanda: Some(RedpandaConfig::default()),
        ..EventsConfig::default()
    };
    let service = EventService::open(settings, "local".into(), true).unwrap();
    service
        .append_fleet(
            AgentEvent::from_summary(&remote_summary(), "session.archived", None).unwrap(),
        )
        .unwrap();
    service
        .enqueue_publication("entity-change", b"key", b"created")
        .unwrap();
    let producer = FakeProducer::default();
    *producer.fail_topic.lock().unwrap() = Some("atmux.agent.events.v1".into());
    assert!(service.publish_pending(&producer).await.is_err());
    assert_eq!(producer.values.lock().unwrap()[0].2, b"created");
    *producer.fail_topic.lock().unwrap() = Some("entity-change".into());
    service
        .enqueue_publication("entity-change", b"key", b"archived")
        .unwrap();
    assert!(service.publish_pending(&producer).await.is_err());
    assert!(service.publish_pending(&producer).await.is_err());
    assert_eq!(producer.values.lock().unwrap().len(), 2);
    *producer.fail_topic.lock().unwrap() = None;
    service.publish_pending(&producer).await.unwrap();
    let values = producer.values.lock().unwrap();
    assert_eq!(values.len(), 3);
    assert_eq!(values[0].0, "entity-change");
    assert_eq!(values[1].0, "atmux.agent.events.v1");
    assert_eq!(values[2].0, "entity-change");
    assert_eq!(values[2].2, b"archived");
}

#[test]
fn local_summary_attention_sees_owner_events_before_federation_and_survives_restart() {
    let temp = Temp::new();
    let settings = EventsConfig {
        directory: Some(temp.0.join("events")),
        ..EventsConfig::default()
    };
    let service = EventService::open(settings.clone(), "local".into(), true).unwrap();
    let mut session = remote_summary();
    session.machine = "local".into();
    session.id = "local~%7".into();
    session.status = "waiting".into();
    service
        .emit(AgentEvent::from_summary(&session, "agent.needs_input", Some("permission")).unwrap())
        .unwrap();
    assert_eq!(
        service.needs_input_reason(&session).as_deref(),
        Some("permission")
    );
    service
        .emit(AgentEvent::from_summary(&session, "agent.working", None).unwrap())
        .unwrap();
    assert!(service.needs_input_reason(&session).is_none());
    drop(service);
    let service = EventService::open(settings, "local".into(), true).unwrap();
    assert!(service.needs_input_reason(&session).is_none());
}

#[tokio::test]
async fn discovery_federators_keep_coordinator_events_out_of_the_owner_feed() {
    let temp = Temp::new();
    let mut config = crate::config::Config {
        events: Some(EventsConfig {
            directory: Some(temp.0.join("events")),
            inject_hooks: false,
            redpanda: Some(RedpandaConfig::default()),
            ..EventsConfig::default()
        }),
        ..crate::config::Config::default()
    };
    config.discovery.enabled = true;
    configure_profiles(&mut config).unwrap();
    let control = crate::control::test_control_with_config(&[], config);
    control
        .append_fleet_agent_event(
            AgentEvent::from_summary(&remote_summary(), "session.resumed", None).unwrap(),
        )
        .unwrap();
    control
        .enqueue_publication("entity-change", b"key", b"snapshot")
        .unwrap();
    assert_eq!(
        control
            .agent_events(EventQuery::default(), false)
            .await
            .unwrap()
            .events
            .len(),
        1
    );
    assert!(
        control
            .agent_events(EventQuery::default(), true)
            .await
            .unwrap()
            .events
            .is_empty()
    );
}

#[tokio::test]
async fn startup_events_are_body_free_and_deduplicated_per_process_generation() {
    let temp = Temp::new();
    let service = EventService::open(
        EventsConfig {
            directory: Some(temp.0.join("spool")),
            ..EventsConfig::default()
        },
        "tron".into(),
        false,
    )
    .unwrap();
    let mut session = pane_session();
    session.agent_pid = Some(std::process::id());
    session.content = "unrecognized startup secret".into();
    service.startup_event(&session, None);
    service.startup_event(&session, None);
    service.startup_event(&session, Some(("@atmux_startup_codex_trust", true)));
    service.startup_event(&session, Some(("@atmux_startup_codex_trust", true)));
    let page = service.owner.read(&EventQuery::default()).await.unwrap();
    assert_eq!(page.events.len(), 2);
    assert_eq!(
        page.events[0].event.reason.as_deref(),
        Some("startup_prompt")
    );
    assert_eq!(
        page.events[1].event.event_type,
        "agent.startup_prompt_answered"
    );
    assert_eq!(page.events[1].event.detail["verified"], true);
    assert!(!serde_json::to_string(&page).unwrap().contains("secret"));
    let replay = page.events[1].event.clone();
    let mut replayed = replay;
    replayed.id = crate::tmux::new_session_key().unwrap();
    service.emit(replayed).unwrap();
    assert_eq!(
        service
            .owner
            .read(&EventQuery::default())
            .await
            .unwrap()
            .events
            .len(),
        2
    );
    session.agent_pid = Some(124);
    service.startup_event(&session, None);
    assert_eq!(
        service
            .owner
            .read(&EventQuery::default())
            .await
            .unwrap()
            .events
            .len(),
        3
    );
}
