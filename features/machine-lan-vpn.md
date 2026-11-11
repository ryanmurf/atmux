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
mutations, insecure/malformed/duplicate configuration, and the rendered policy. Deployment and
live evidence will be recorded after rollout. This record remains active until review gates pass.
