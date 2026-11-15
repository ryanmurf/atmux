# Kubernetes on the computer view

Status: deployed on Tron, R440, Clue and the coordinator 2026-11-15; independent reviews pending.
User requested design guidance and repository changes 2026-11-15.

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

2026-11-15: 224 focused existing/new JS and browser checks passed; 15 focused Rust checks passed
including cancellation, readiness gates, evictions, native sidecar usage and replacement during
log reads; formatting and all-target/all-feature clippy passed. Existing federation integration
suite: 15 passed. One explicit live read-only Kubernetes test passed (normally ignored).
Explicit read-only live test on Tron: 396 pods, optional metrics present, 319,109-byte projection,
558ms initial scan and an identical cached timestamp on the second read. R440 has a separate
Kubernetes cluster and 43 pods; its metrics API is absent, so values remain unavailable there.
Desktop/mobile screenshots reviewed under `/mnt/data/herodevs-agents/atmux-kubernetes-20261115/`.

## Deployment and live evidence

- Core source `c20b29d9957b52103651873e2f000a7c7fad1e37`, deployed to the three owners.
  Tron/R440 amd64 SHA-256: `171d53c0a42ea659236ba525930847e45505bce1c75f14ab53e2811d8383514b`.
  Clue native ARM SHA-256: `6f4ffbad1248600c6302f5a6ae514416c3cb2af8dc0521fa868da34aa08906fe`.
  Its native all-feature release build passed in 10m45s. The installed executable is outside
  the temporary build directory; only that build's target output was removed afterward.
- Shared UI source `d48c4af33892`, with finished pod history separated from current health.
  Coordinator Helm revision 56, pod `atmux-web-76dd457c5d-tgtcr`, 3/3 Ready, verified imageID
  `sha256:4476abf4237d622e39b356ef08e5d52c6962cedcfe53b25564cbdc6835c0c724`.
  Full image: `localhost:32000/atmux:d48c4af33892@sha256:4476abf4237d622e39b356ef08e5d52c6962cedcfe53b25564cbdc6835c0c724`.
  Each Helm render and live values comparison changed only the image; authentication, routing,
  sidecars, allowlist and machine LAN/VPN configuration were preserved.
- Live desktop/mobile browser checks through the running coordinator passed, with zero page
  errors. At the check: Tron 82 active pods / 14 namespaces; R440 35 / 9; Clue 23 / 5.
  Retained NodeShutdown/failed/completed pods are available through Include finished pods;
  Tron's 257 historical failures do not inflate its current incident count.
- Real bounded log reads passed through the coordinator for Tron and directly on native ARM
  Clue (fresh identity guards included). R440 has no metrics API: status remains current and
  CPU/memory stay visibly unavailable. No metrics server or workload was installed/modified.
- All pre-deployment agent identities were preserved: Tron 11, R440 0, Clue 1. Tron's default
  tmux server remained PID128327 and Clue's PID1036275; all their session IDs were preserved.
  Only the web pane/processes restarted. Midnight and Max were not restarted.
- R440's old user manager lacks its later-added MicroK8s group. Each owner uses the native
  kubectl executable with its existing readable kubeconfig, preserving the user session and
  credentials. No kube credentials enter the browser or coordinator's workload response.
- 60-second resource samples: R440 26.64MiB RSS (zero growth), descriptors86 throughout,
  7.231% of one core including reaped helpers (~0.113% of64 logical CPUs). Clue 28.57MiB RSS
  (+1.13MiB during warmup), descriptors92 throughout, 2.733% of one core including reaped
  helpers (~0.683% of4 logical CPUs), with one existing agent and live page checks.
- Missing bearer credentials still receive401 on owner APIs; anonymous public access still
  redirects302. Rollback binaries/config backups are retained beside owners or in the audit.

Audit logs, source/build hashes, values/manifests, projected live snapshots and screenshots:
`/mnt/data/herodevs-agents/atmux-kubernetes-20261115/`. Independent reviews remain pending;
keep this record active under the feature workflow.
