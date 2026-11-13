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

Changes under validation:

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

Before/after evidence and profiling artifacts are in
`/mnt/data/herodevs-agents/atmux-overhead-20261113/` on Tron. Active until
platform/live verification and independent review gates pass.
