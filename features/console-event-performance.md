# Console event startup performance

Investigated 2026-11-12 after the web console felt slow. A fresh live browser
downloaded retained fleet events at roughly ten requests per second, including
large event bodies the status badges never use. A repeated 15-second sample
made 101 requests and transferred 13,406,243 bytes. Server CPU/memory and LAN
response times were normal; the initial overview was live in 128 ms locally.

The browser now filters the eight lifecycle/status event types it uses and
requests `tail=true`. On an initial or expired cursor the event API returns
the newest matching bounded page, in chronological order, with a cursor at
the current log head. Further reads follow that cursor normally and long-poll
for changes. The default history/federation contract stays oldest-first.
The event count and 512 KiB response limits apply to tail pages too.

Validation passed: all 25 event unit tests, the real-route startup/long-poll
integration test, 218 JS/thermal-browser tests, the two navigation browser
tests, all-target/all-feature clippy, formatting, and whitespace checks.

Deployed source `0257fd91007daa4a0c400b68a7e4243adde2c502` as Helm revision 53.
The live container digest is
`sha256:91811edc77c80dc335ea6f4520fe53de3badc77219d94c82e4a99f8c4fe45b52`;
all three containers are ready. Existing release values were compared and
only the application image changed. All five machine owners are online,
including Midnight through its preferred LAN address with 13 agents.

The same fresh-browser 15-second sample dropped from 101 event requests /
13,406,243 bytes to one request / 59,825 bytes (99.55% less event traffic).
Initial overview readiness was 125 ms before and 108 ms after on the local
test path; neither sample recorded a browser long task. This verifies removal
of the startup traffic burst, not a reproduction of every possible slow UI.
R440's 37-probe/four-component thermal map, Fahrenheit default, and unit switch
passed again against the live console on desktop and mobile. Anonymous public
access still redirects to authentication. Owner services and tmux were not
restarted for this coordinator-only deployment.

Before/after measurements, saved Helm values/manifests, source revision, image
reference and the measurement script are under
`/mnt/data/herodevs-agents/atmux-performance-20261112/` on Tron. This record
remains active pending the independent review gates in README.md.
