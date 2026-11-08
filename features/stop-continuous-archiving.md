# Stop re-archiving live sessions

Status: implemented on `dashboard-improvements-20260907`; verification and rollout pending.

## Why

The two atmux web instances on Tron were writing ~770 GB/day to the root SSD (measured 2026-11-07:
93.5 TB written in 1,947 power-on hours). Almost all of it was the owner re-archiving each running
session's full transcript every 30 s, whether or not anything had changed — and because
`create_bundle` wrote and `fsync`'d the whole tar.gz to a temp file *before* hashing it to name it,
the bytes hit flash even when the result was byte-identical to the existing bundle.

The agents already keep the durable record themselves: Claude and Codex write their own transcripts to
disk as they run (`~/.claude-*/projects/…`, `~/.codex/sessions/…`), and `atmux recovery restore`
resumes from those via the stable native id the crash-recovery snapshot records. Re-copying that
content to the coordinator every 30 s added no recovery value on the common path.

## What changed

- **Live sessions are no longer re-archived mid-run.** The single `checkpoint_live` call in the owner
  monitor loop is gone (`control.rs`), and the function with it (`registry.rs`). The owner still
  captures one final bundle **when a session closes** — that path already existed in `observe_owner`'s
  close handling — so finished conversations are still archived once. A cross-machine move still
  captures **on demand** through `resume_anywhere`. Nothing else re-reads or re-writes a live
  session's tree on a timer.
- **The recovery snapshot is throttled and deduplicated** (`control.rs`). It was rebuilt and rewritten
  every 750 ms scan with no change check; now it rebuilds at most every 10 s and writes only when the
  restore-relevant content actually changed. That also removes the per-scan native-id resolution the
  build did for every session.
- **`last_active_ms` is quantized to the observation interval** (`registry.rs`). An actively working
  agent changes its captured content every scan, which bumped this timestamp and rewrote+`fsync`'d the
  session's registry record every 750 ms. Bucketing the timestamp lets the record settle and commit at
  the heartbeat cadence (~30 s) instead, so a busy fleet no longer fsyncs dozens of records per
  second.

## What this costs

- You can no longer view or resume a node's sessions **while that node is offline** — its transcripts
  are on that node and come back with it. Live viewing while the node is online is unaffected (it reads
  the native transcript directly / proxies to the owner).
- The coordinator's central copy of a conversation is now as of the session's **last close**, not
  within 30 s of the present. A hard crash loses the in-progress tail from the *central* copy; the
  node's own transcript still has it.
- `last_active_ms` on the dashboard is accurate to the observation interval, not the second.

## Expected effect

Removes essentially all of the ~770 GB/day bundle volume (the dominant source), plus the per-scan
registry fsync storm and the per-scan snapshot churn. Captures still happen on close and on an
explicit move.

## Follow-ups (not in this change)

- A first-class "move agent to another machine" dashboard action over the existing `resume_anywhere`
  capture (captures from the current, post-compact transcript).
- Delete the bundle stores that accumulated under each node's and the coordinator's data dir.

## Gate

- [ ] `cargo fmt`, zero-warning clippy, `cargo check --locked`.
- [ ] `recovery_snapshot` tests pass (throttle reset between successive writes in the unit tests).
- [ ] Dev-socket check on Tron: a session's bundle store stops growing; the snapshot still updates on
      change and restore still resumes.
- [ ] Fleet rollout + bundle-store cleanup.
