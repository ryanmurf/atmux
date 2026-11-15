# Kubernetes on the computer view

Status: implementation active. User requested design guidance and repository changes 2026-11-15.

## Scope and design

Add a Kubernetes tab only to computers whose owner enables Kubernetes inspection. Focus on
namespaces, pods, readiness, restarts, container CPU/memory and failure reasons. Hardware and
node resource summaries already exist in Overview and are deliberately not repeated here.
Only pods assigned to this Kubernetes node belong on its computer page.
Active pods are shown by default. An explicit Include finished pods toggle reveals retained
completed/failed objects; historical NodeShutdown records do not count as active incidents.

Design guidance: Anthropic's frontend-design skill, installed from
https://github.com/anthropics/skills/tree/main/skills/frontend-design and read locally.
The skill is available automatically on subsequent turns; it is applied directly in this turn.

Use atmux's existing palette: background #0a1014, panel #111a20, text #edf6f7,
muted #91a5ad, accent #43d9d3, warning #f1be5b. Keep the existing system font stack;
tabular figures aid comparisons and long resource identifiers wrap rather than widen the page.
All content aligns left. The distinctive element is a narrow namespace list with small readiness
strips beside a dense pod table. The table puts failing workloads first and opens inline pod
details. On mobile the namespace list becomes a select and pod rows become stacked entries.

Initial sketch:

```text
Kubernetes                     Updated…   Refresh
Workloads on tron     2 need attention · 24 pods
-------------------------------------------------
Namespaces        | Pod / controller      State
All namespaces    | failing pod           reason
herodevs  10/12   |   containers, stats, recent logs
kube-system 12/12 | other pods…
```

Review against the brief: removed generic CPU/memory summary tiles and any second node-health
dashboard. Namespace readiness encodes actual workload distribution. No new font downloads,
decorative charts, animation or additional navigation outside the existing computer view.

## Implementation contract

- Owner-local `[kubernetes]` configuration; disabled by default. Operator selects command,
  context and node name. Credentials stay in the owner's existing Kubernetes client setup.
- Read-only `GET /api/v1/machines/{id}/kubernetes` and `/kubernetes/logs`, through normal
  authentication and owner federation. Browser cannot choose commands, contexts or API URLs.
- On-demand 15-second cache shared across browsers, including failed reads. No scans in the
  fast tmux/hardware loop. No Kubernetes work while the tab is closed.
- Pod list uses server-side `spec.nodeName` filtering and bounded reads. Project only display
  fields; never return raw specs, annotations, environment variables or credentials.
- Metrics are optional. Missing readings remain unavailable, never zero. Last successful pod
  data survives a failed refresh with an explicit stale notice.
- Recent logs are loaded only on click: 100 lines / 32 KiB, no follow stream, one owner read
  at a time. Freshly verify pod UID, current node assignment and container membership.

## Verification

Focused backend tests cover real helper execution, bounded projections without pod secrets,
server-side node filtering, cache sharing between twelve concurrent readers, failed-read caching,
optional metrics, fresh pod UID/node checks, HTTP validation and authenticated owner federation.
The browser suite covers namespace filtering, pod/container stats, escaped logs, preserved focus
and log nodes across refreshes, stale/offline state, machine switching and stopping hidden polling.

2026-11-15: 223 focused existing/new JS and browser checks passed; 14 focused Rust checks passed
including the cancellation regression; formatting and all-target/all-feature clippy passed.
Explicit read-only live test on Tron: 396 pods, optional metrics present, 319,109-byte projection,
558ms initial scan and an identical cached timestamp on the second read. R440 has a separate
Kubernetes cluster and 43 pods; its metrics API is absent, so values remain unavailable there.
Desktop/mobile screenshots reviewed under `/mnt/data/herodevs-agents/atmux-kubernetes-20261115/`.

Rollout and independent review evidence remain pending; keep this record active.
