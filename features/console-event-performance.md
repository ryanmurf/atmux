# Console event startup performance

Investigated 2026-11-12 after the web console felt slow. A fresh live browser
downloaded retained fleet events at roughly ten requests per second, including
large event bodies the status badges never use. In 15 seconds it made more
than 100 requests and transferred about 20 MB. Server CPU/memory and LAN
response times were normal; the initial overview was live in 128 ms locally.

The browser now filters the eight lifecycle/status event types it uses and
requests `tail=true`. On an initial or expired cursor the event API returns
the newest matching bounded page, in chronological order, with a cursor at
the current log head. Further reads follow that cursor normally and long-poll
for changes. The default history/federation contract stays oldest-first.
The event count and 512 KiB response limits apply to tail pages too.

Focused coverage includes filtered tails, count/byte bounds, empty snapshots,
expired cursors, gap-free continuation, long-poll wakeups through the real API,
and actual browser query wiring and status badge behavior. Live rollout
evidence is recorded after deployment. This record remains active pending the
independent review gates in README.md.
