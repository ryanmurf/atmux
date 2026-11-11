# Machines on LAN or VPN

Requested 2026-11-11 while bringing Midnight online at its tunnel address `10.5.5.3`.

One machine can configure `url` plus up to three `fallback_urls`. Each address is validated under
the same HTTPS/mTLS policy. Connections remember the working address, periodically retry the
primary (60 seconds), and report the selected authority in machine details. Failover happens
before sending an HTTP request; a mutation is never replayed after a response error or loss.
The Host header, path prefix and TLS identity always match the actual selected endpoint.

Wildcard remote listeners check for newly connected interfaces every five seconds and add TLS
listeners without replacing the existing sockets or tmux server. Plain HTTP remains loopback
only. `[web].allowed_hosts` and `allowed_origins` can explicitly permit a stable VPN authority
even when its interface is absent at service startup; CLI allowlists are merged with these.

The Helm machine field `fallbackAddresses` renders the owner URLs and narrow /32 network-policy
egress rules together. Invalid and duplicate addresses are rejected at render time. Midnight's
certificate must cover both `192.168.0.127` and `10.5.5.3`.

Tests exercise endpoint failover, correct authority/path, primary recovery, non-replayed rejected
mutations, insecure/malformed/duplicate configuration, and the rendered policy: 15 remote unit
tests, 52 web unit tests, nine fallback-related tests and the Helm render security suite passed;
all-target/all-feature clippy is clean on Linux.

Deployed 2026-11-11 in Helm revision 52 (source `41a2497`, including transport commit `80bf1d3`).
Midnight is online through `10.5.5.3:7345` with 12 agents, while the configured primary remains
`192.168.0.127:7345`. Its certificate covers both IPs and its configured Host/Origin allowlists
predeclare both addresses for interfaces that appear after startup. The real VPN path and mTLS /
bearer enforcement were verified; physical return to the home LAN was not simulated. Automated
tests exercise recovery back to the primary address.

The service was rebuilt natively on Midnight and restarted through
`launchctl kickstart -k gui/501/dev.herodevs.atmux-web`. Its existing server PID, socket inode,
all 13 tmux sessions and Claude profiles were verified unchanged. No tmux server/socket was
created or replaced, and no router settings were changed. Deployment evidence and rollback
records are in [machine-thermal-map.md](machine-thermal-map.md). This record remains active
until independent review gates pass.
