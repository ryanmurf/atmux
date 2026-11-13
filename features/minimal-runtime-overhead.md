# Minimize atmux runtime overhead

Requested 2026-11-12. Measured 60-second owner/coordinator samples, including
reaped helper CPU on Linux. CPU percentages below mean a share of one core,
not of the whole machine. RSS was steady over the sample.

| Service | CPU before | RSS before | Open descriptors before |
| --- | ---: | ---: | ---: |
| Tron owner | 29.78% | 123.78 MiB | 1,666 |
| Max owner | 12.96% | 117.11 MiB | 599 |
| R440 owner (no sessions) | 12.42% | 21.39 MiB | 737 |
| Clue owner (no sessions) | 1.03% | 28.44 MiB | 335 |
| Midnight owner | 7.26% own CPU, helpers excluded | 71.12 MiB | 54 |
| Kubernetes coordinator | 1.60% | 41.83 MiB | 41 |

Profiling found the host-wide `ps` command in the fast session scan dominating
Tron's helper CPU. Most of its descriptors were sysinfo's retained `/proc`
files (1,628), not network sockets. Max's large cgroup memory charge was
mostly reclaimable file cache; process RSS was about 117 MiB.

Changes deployed:

- Linux inspects only current tmux pane process trees through procfs, including
  children forked by worker threads. Reads/process/task counts are bounded;
  ancestry is checked afresh, without caching process identities.
- Hardware/temperature snapshots update at most every five seconds, separate
  from the unchanged fast terminal scan. Linux hwmon readings avoid a redundant
  sysinfo temperature scan. GPU and top-process collectors retain their slower
  existing cadence.
- sysinfo retains at most 64 process descriptors. The async runtime uses two
  workers rather than one per logical CPU; blocking work still has its pool.
- macOS process creation stamps use targeted native sysinfo inspection rather
  than spawning `ps` for each PID. Fresh creation stamps still guard mutations.

Deployed source `205bf56ee2260867bba48f7732716e3d16f1f0e7` on all five owners
and the Kubernetes coordinator (Helm revision 54). Native macOS and ARM builds
succeeded. The pinned coordinator digest was verified as
`sha256:eb7f6249df5ff750cf5b753aecb62a86a73a9ae7934eac5ce1f4177a177e31c9`;
all three containers are ready and only the image changed in release values.

After startup caches warmed, another 60-second live sample measured:

| Service | CPU after, one core | RSS after | Descriptors | RSS change in sample |
| --- | ---: | ---: | ---: | ---: |
| Tron owner | 14.95% including helpers | 106.16 MiB | 113 to 113 | 0 MiB |
| Max owner | 9.43% including helpers | 92.88 MiB | 110 to 110 | -0.50 MiB |
| R440 owner | 6.52% including helpers | 21.08 MiB | 86 to 86 | 0 MiB |
| Clue owner | 0.90% including helpers | 23.69 MiB | 92 to 92 | +0.12 MiB |
| Midnight owner | 6.87% own CPU, helpers excluded | 68.19 MiB | 48 to 58 | +0.08 MiB |
| Coordinator | 0.87% | 48.12 MiB | 39 | +0.25 MiB |

These are live workload samples, not a controlled workload benchmark or a
long-duration leak proof. Linux owners consume roughly 0.10–0.47% of their
machines' total logical CPU capacity. Remaining helper work is predominantly
tmux capture/metadata and hardware queries. Physical owner writes are about
0–15 KiB/s of metadata; there is no renewed bulk live-transcript archive churn.
Tron's retained procfs descriptors were independently counted at exactly 64.

A live browser viewing a Midnight agent for 30 seconds retained 3.08 MiB of
JavaScript heap after GC (+0.07 MiB), with stable DOM node count and no event
API errors. R440 showed all 43 probes, four mapped components, Fahrenheit,
and Live status. All original owner session/generation identities survived
the restarts. Midnight retained server PID 3185, socket inode 309218798, all
existing sessions and its exact configuration; only its Aqua LaunchAgent was
used to restart the web pane. Anonymous public access still redirects to auth.

Validation: 93 focused Linux tests pass (five explicit opt-in tests remain
ignored); hook/federation integration suites pass 20 tests; Linux clippy on
all targets/features is clean. One existing executable-unlink fixture hit
ETXTBSY in the parallel run, then the complete focused suite passed serially.
The native process-creation stamp test passed on Linux and macOS, and the
hardware-cache test passed natively on both. All three procfs process-tree
tests passed on ARM, including a child forked by a worker thread.

Before/after measurements, profile data, rollback values, build/test logs,
image reference and audit scripts are in
`/mnt/data/herodevs-agents/atmux-overhead-20261113/` on Tron. Each owner has
`atmux.rollback-pre-overhead-20261113` beside its installed binary. This record
remains active until the independent review gates pass.
