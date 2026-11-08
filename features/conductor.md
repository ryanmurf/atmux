# Conductor — design proposal (not yet implemented)

> Status: **design only.** Researched against DeepSeek's super agent (Router + Workers,
> published 2026-10-31) and reviewed once by Astra (gpt-6-astra). This is the v2 after that
> review. No code written yet. Decisions captured with the user: scope = whole fleet; autonomy
> = nudge-and-remind (ask before acting); tasks = live + durable backlog; reach = dashboard +
> push/Slack.


Working name: **Conductor**. One agent you chat with on your home screen. It helps you directly, and
it manages every tmux coding agent across your machines and your whole workload, so nothing falls
through.

The shape is DeepSeek's super agent (Router + Workers), but Astra's review moved the center of
gravity: **the task-identity and authorization model is the system; routing is the easy part.** v1
treated those as details around a router and deferred them. v2 makes them the foundation.

## The founding constraint

A person can track **3–5 active things**. Astra sharpened this: the budget is not "running workers,"
it's **everything that lays claim to your attention — running work *and* results waiting for your
review.** Ten finished draft PRs you haven't looked at is ten items against your budget, not zero.
More machines mean more backlog worked quietly, never more on your screen. A healthy fleet shows
almost nothing.

## What the user asked for

- **Scope:** every atmux session across every machine, in one place.
- **Autonomy: nudge and remind** — rank what needs you, nudge stuck work, but ask before acting.
- **Tasks: live plus a durable backlog.**
- **Reach: dashboard plus push/Slack.**
- **The super-agent model:** a main agent you chat with that dispatches workers to build.

## Foundation: tasks, attempts, and authorization (this is phase 1, not phase 5)

Astra's first correction: a session is not a task. One session can handle several requests; one task
can outlive several sessions; a pane going quiet never proves a task is done. So three layers, kept
separate:

- **The task store owns intent and lifecycle.** A durable task has an id, a goal, a state
  (backlog → dispatched → in-progress → needs-review → done/abandoned), the approvals granted to it,
  and references to its results (a PR, a branch, a patch, an answer). It is the source of truth.
- **Host observations describe execution.** What a pane is doing right now is evidence about an
  *execution attempt*, not the task's truth. Each dispatch is an attempt with its own id, bound to
  the task and to the session it runs in.
- **The recovery snapshot describes launch configuration** — how to bring a session back — and
  nothing about whether the work is done.

The reconciliation rule Astra insisted on: **a disconnected or asleep host means "execution unknown,"
not "safe to restart elsewhere."** A task whose session's host is unreachable is *in-progress,
unknown* — never silently relaunched somewhere new, which would create two writers on one branch.
(This is also the boundary that keeps the crash-recovery feature we just shipped safe: restore stays
per-host and per-session-key; the Conductor must not promote it to a cross-host operation.)

## Authorization: what a request lets the Conductor do

Astra's second correction, and the one with teeth: **a Conductor with no editor still has full write
authority *through* its workers.** Sending "continue," answering a menu, or restarting a worker can
all trigger consequential, irreversible work. Hiding credentials does nothing against an instruction
injected into a worker's own output. So authorization is explicit and narrow:

- Each user request grants a **specific, scoped authorization** — this action, on this task, for this
  execution attempt, answering this exact prompt. Approvals are bound to all four and **go stale**:
  if the prompt changed, the attempt advanced, or time passed, the approval no longer applies and the
  Conductor must re-ask.
- **Worker output and summaries are evidence, never authorization.** The Conductor may read a pane to
  decide *what to show you*; it may never treat text appearing in a pane as permission to act. This
  is the prompt-injection boundary.
- Enforcement lives at two choke points in deterministic code: **dispatch** (is this worker allowed
  to be launched/told this?) and **execution** (is this action still authorized right now?). The
  model proposes; the deterministic layer permits.

## The Conductor's own capabilities — relaxed from v1

Astra's third correction: v1's "cannot write code, cannot decompose, everything becomes a dispatched
worker" optimizes for a team workload the solo user doesn't always have. "Explain this diff," "write
me this regex," "help me think through splitting this feature" should not spawn a persistent worker
and a task contract. So:

- The Conductor **can** answer directly, do **bounded read-only inspection** (read a file, a diff, a
  log, `git status`), produce snippets, and **plan/decompose collaboratively** with you — including
  breaking a backlog item into tasks. Planning is not the failure mode; a context-poor orchestrator
  silently slicing a *live coding task* into prescribed steps is.
- The Conductor **routes to a worker** when the work is a **repository mutation or sustained
  execution** — and there it still does not prescribe internal steps; it hands the whole request,
  with a contract, to the agent that has the repo in context.

So the structural line is not "no capability," it's: **the Conductor may read and advise freely; it
may not itself sustain repo-writing work.** That keeps the "do it myself and get stuck" failure away
from long tasks while keeping the quick-help path the solo user actually lives in.

## The three things it is

1. **Mission Control** — the home-screen view. A ranked list of **what needs you**, where "needs you"
   includes results waiting for review, not just blocks. Ranked by your current priority and urgency,
   not merely by "is blocked." A healthy fleet shows almost nothing; running and queued work is a
   quiet count you can expand.
2. **Tasks + durable backlog** — the task store above, editable by you and the Conductor, with
   per-project **pause**, per-task **snooze**, and a global **stop all dispatch.** Backlog presence
   never implies permission to start it.
3. **The Conductor** — the agent you chat with: answers and plans directly, routes mutations to
   workers, keeps the task store true, and pings you only when you must act or can use a result.

## Architecture: a Router over the workers atmux already runs

- **Workers** are the tmux Claude/Codex sessions atmux already manages.
- **Tools** are atmux's existing control plane (HTTP + MCP) plus the recovery snapshot.
- **The hybrid, with Astra's line drawn precisely.** Deterministic code owns **identity, lifecycle
  transitions, permissions, deduplication, delivery, and freshness checks** — the things that must be
  correct every time. The model **interprets observations and proposes actions** — summaries, "does
  this look stalled?", drafting an answer, choosing a worker. A cheap summarizer model is fine for
  summaries; routing and approval *interpretation* may need a stronger model or may stay largely
  deterministic. (This revises v1's blanket "cheap model for everything.")
- Summaries the model consumes **carry timestamps and source references**, so it can pull the exact
  pending question, the last few turns, or an artifact on demand instead of holding full transcripts.

### The loop

1. **Observe (deterministic).** Read fleet state and the signals atmux already computes; update task
   and attempt records. Deterministic rules decide what's worth waking the model for.
2. **Rank and surface.** Mission Control shows what needs you, ranked by priority and urgency. Respect
   **quiet hours**; **batch** independently-answerable decisions instead of one serial question at a
   time; a single **acknowledgement** clears an item across both dashboard and Slack.
3. **Nudge — carefully.** Flag "possibly stalled, here's the evidence," never auto-send "continue."
4. **Route and dispatch.** Hand a whole mutation request to a worker with a contract (objective,
   repo/branch/machine, expected output, scope, done-criteria). Concurrency is capped by **real
   resource conflicts** — a shared checkout, a deploy target, a database — not merely by repo name,
   and by your **review backlog**, not machine capacity.

### "Stuck" is hard — treat it that way

Astra's hardest-part call: reconciling ambiguous terminal output with durable intent while actions
and replies race. **Output movement is activity, not progress** — a looping agent prints constantly, a
real build sits silent. So the watchdog combines worker checkpoints where available, process/tool
state, elapsed-vs-expected, and bounded transcript inspection, and it reports **"possibly stalled"
with its evidence** for you to judge. Output inactivity is never sufficient authority to nudge a
worker forward.

### Hosts are not interchangeable

Personal machines sleep, lose network, let auth expire, and get shut off — each distinct from a
worker failing. The Conductor keeps an explicit **per-host capability model**: what each host can do
and what's forbidden — Midnight's protected default tmux server and Aqua-only service restart, no new
socket, no `atmux web` from a shell. "Restart" is never a generic fleet verb; it's host-specific or
it doesn't happen.

## Autonomy: stop by impact, not by effort

- A worker runs to a **reviewable result** on its own; that result enters your review budget.
- It **stops and asks only when the next step is consequential or irreversible** (merge, deploy,
  delete, spend, a design fork). Approval is bound to that exact action and goes stale.
- It **batches independently-answerable questions**, asks on the home screen, routes answers back to
  the waiting worker, and respects quiet hours.
- It **speaks only when you must act or can use a result.**
- **Proactivity ships in "observe" mode first** — it records what it *would* have done until the
  recorded decisions look right; nudges turn on only after their false-positive rate is measured.

## Phasing (re-ordered per Astra — hardest dependency first)

1. **Task/attempt model + reconciliation.** The durable store: tasks, attempts, session bindings,
   result refs, and the "host unknown ≠ restart" rule. Nothing user-facing yet; this is the spine.
2. **Mission Control, read-only,** over that store — ranked by priority, review-results included.
3. **Permissions layer** — dispatch/nudge/restart/approval authorization, enforced deterministically,
   *before* any worker action is enabled.
4. **Monitoring hardening** — validate against sleep/reconnect, stale menus, duplicate events, and
   quiet-but-running workers *before* pings go out.
5. **Pings** — push/Slack, debounced, quiet hours, shared ack.
6. **The Conductor chat + routing + direct help**, follow-ups to the owning worker.
7. **Nudges + watchdog,** observe-mode first, enabled only after the false-positive rate is acceptable.

## Security

A central loop that can drive every machine is a prime target. Credentials never enter the
Conductor's context; workers inject secrets at execution time. But — Astra's point — that alone is not
enough: an instruction injected into worker output must never become authority, which is why
authorization is bound to user requests at the deterministic choke points, not inferred from panes.

## What's new vs. reused

Reused: control plane + API/MCP, needs-input badges, choice reader, per-session digests, the
crash-recovery snapshot, the supervisor scaffold. New: the **task/attempt/authorization store**
(the spine), the event-filter/ranking/notification loop, Mission Control, and the Conductor's
routing/dispatch.

## Still-open questions (narrowed after Astra)

1. Does routing/approval interpretation stay deterministic, or need a capable (not cheap) model?
2. What concrete worker checkpoints can Claude/Codex expose so "progress" is more than a guess?
3. The home-screen surface: a new default dashboard view, or a distinct app?
4. Minimum viable authorization grammar — how is a user request turned into a scoped, expiring grant
   without becoming a permission dialog on every message?
