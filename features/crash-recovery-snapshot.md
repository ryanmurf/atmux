# Crash-recovery session snapshot

Status: implemented and verified end-to-end on `dashboard-improvements-20260907`; fleet rollout in progress.

## Why

tmux keeps its session list only in the server process's memory. A crash or reboot takes the tmux
server, every session, and every pane with it, and atmux kept no automatic record of what was
running. Recovery depended on a hand-authored `quick-resume.sh` roster — which only Tron had — or on
reading transcript mtimes by hand to work out which sessions existed, the way Midnight's outages
were restored. This feature records the live sessions on every poll so a crash can be undone in one
step.

## What changed

- **Every poll writes an inert snapshot.** The owner monitor already lists the live sessions each
  cycle; it now also writes them to `recovery/sessions.json` beside `config.toml` (atomic, mode
  `0600`). Each entry carries what restore needs: the stable `session_key`, the name, the directory,
  the agent, the profile, the running mode when atmux can confirm it, the native conversation id,
  and the memory cap. The file is data — it is never executed (`src/recovery_snapshot.rs`,
  `src/control.rs`).
- **Restore drives the same validated launch path.** `atmux recovery restore` reads the snapshot,
  lists what is already running, and relaunches only the missing sessions, resumed into their own
  conversations. It reuses the launch primitives the dashboard uses, so a profile, directory, mode,
  and native id are all revalidated owner-side. A tampered snapshot can at worst name a different
  profile or directory — every one of which is re-checked — and can never inject a command. That is
  why restore reads data here instead of regenerating an executable roster.
- **Two ways to trigger it.** The CLI is the post-crash tool: `atmux recovery restore` prints what
  it would recreate, and `--apply` recreates it. The dashboard's Quick Resume dialog now also lists
  every machine that has a snapshot and offers "Restore from snapshot" per machine, so a node that
  never had a roster script — Max, Clue, Midnight — can still be restored from the browser
  (`src/main.rs`, `src/web.rs`, `web/app.js`).

The restore is idempotent. A session already live is left untouched, and the browser's `session_key`
diff plus a cross-process resume lock mean a rerun, or the CLI racing a running web, only fills in
what is still missing.

> The snapshot records the conversation to resume into, not the work a pane was doing. A build or an
> agent job that was running inside a session when it died does not come back; restore brings the
> agent back to its conversation and you nudge it from there.

## Keeping the snapshot trustworthy

The whole feature rests on the snapshot still describing what was running when the machine comes
back. Three behaviors protect that, and the end-to-end test on Tron's dev web found the need for each
one.

- **An empty poll never overwrites a good snapshot.** After a reboot the owner's first poll finds no
  live sessions — the tmux server is still gone — and the web autostarts and polls before anyone
  clicks restore. Writing that empty list would erase the record the user is about to need, so a poll
  with nothing to record leaves the last snapshot in place. A machine that genuinely never runs an
  agent simply never writes one.
- **The best-known resume target carries forward.** Resolving a session's native conversation id and
  its running mode can fail for a single poll — the state right after a launch or resume, before the
  transcript and the model line settle. A crash landing on that poll would otherwise leave an entry
  restore cannot resume. So a fresh value always wins (a compaction fork or a model switch stays
  current), but a gap inherits the previous snapshot's value for the same session.
- **Resume tolerates a missing mode.** Resuming into a saved conversation keeps that conversation's
  own model, so an entry without a recorded mode still resumes; only a fresh launch of a profile with
  several modes needs one named.
- **The recorded profile follows the store the agent actually runs in.** A session atmux adopted
  rather than launched can wear a generic profile label whose store is not where its conversation
  lives. Recovery resolves the live conversation and its store from the session itself, then records
  the profile that owns that store, so restore resumes with the right `CLAUDE_CONFIG_DIR` or
  `CODEX_HOME` instead of a label that points nowhere.

## Boundaries

- Only Claude and Codex sessions that map to a configured profile are recorded; anything atmux could
  not relaunch is left out.
- A hard crash can lose the last turn or two an agent had not flushed. The snapshot resumes into
  whatever the native transcript last held.
- `[recovery].snapshot = false` turns the writing off; `snapshot_path` moves the file.
- The CLI opens this node's own stores, so it expects the web to be down — the usual case after a
  crash. If `atmux web` is already running, use the dashboard button instead.

## Gate

- [x] `cargo fmt`, zero-warning `clippy --all-features --all-targets`, `cargo check --locked`.
- [x] Unit tests (`recovery_snapshot`): write/load round-trip, atomic replace, `load` refuses a
      symlink or a group/world-writable file, version mismatch, and the missing/live/name-taken diff.
- [x] Control test: a resolvable session is recorded and a dry-run restore plans a fresh launch.
- [x] Control tests: an empty poll preserves the prior snapshot, and a poll that cannot resolve a
      session's native id or mode inherits the last one.
- [x] JS: a snapshot-only machine is listed and offers restore, with singular/plural and stale
      wording (157 `app.test.mjs` tests pass).
- [x] Full Rust suite on a disposable `ATMUX_TMUX_SOCKET_NAME` (855 pass; the only failures are the
      pre-existing `self_update` fixture breakage that also fails on `main`, and the known
      `summarizer`/`tmux` parallel-lock flakes that pass under `--test-threads=1`).
- [x] End-to-end on Tron's dev web: launch a Claude session, confirm the snapshot tracks it with its
      native id and mode, kill it, and restore from both the CLI and the dashboard `POST` — each
      resumed the same conversation with the right model, and a rerun was a no-op.
- [ ] Fleet rollout.
