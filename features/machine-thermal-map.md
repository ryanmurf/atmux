# Per-computer thermal maps

Status: deployed to the coordinator, R440 and Midnight 2026-11-11; Linux/macOS live checks passed.
Independent reviews remain pending, so this record stays active.

## Chassis probes follow-up (2026-11-15)

Ryan's screenshot exposed a collection gap: hwmon has no inlet/exhaust temperature on R440.
Confirmed with a live, local read of `ipmitool -I open sdr type Temperature`: inlet 23°C (73.4°F),
exhaust 39°C (102.2°F), plus two BMC processor sensors; disabled GPU probe is not a reading.
This was absent from the original collector, rather than lost by the saved map.

Added opt-in `[ipmi]` collection with stable BMC sensor numbers, independent thirty-second
background reads, a four-second helper bound (three-second privileged timeout), and a ninety-second
expiry. The tmux refresh path never waits for the BMC. No remote iDRAC credentials or management
writes. R440 keeps `NoNewPrivileges=true`: a fixed root oneshot/timer publishes temperature SDRs
to a read-only cache and the unprivileged atmux collector reads only fresh cache contents. Suggested maps place inlet at the front and exhaust at the rear; existing maps preserve
operator edits until explicitly updated. Setup and the optional direct-collector sudoers rule are in `docs/new-machine.md`.
Verification and deployment evidence will be recorded after the focused checks.

Follow-up deployed 2026-11-15: R440 now reports 47 probes, with Inlet and Exhaust added as two
new map components (six total), preserving the existing four groups and probe aliases. Eight
additional NVMe/BMC probes remain visible as unassigned. Live browser checks confirmed both
chassis markers in Fahrenheit, 47 reporting probes, and zero page errors; one live reading was
75.2°F inlet / 102.2°F exhaust. Values remain live rather than hard-coded.

Collector core is source `c20b29d` (artifact hash in `machine-kubernetes.md`); fixed root/cache
helpers and units are committed in `8368fb0`. Installed helper/unit hashes match source.
`systemd-analyze verify`, successful live root reads and a simulated expired-cache read passed.
Both root reader and existing atmux service retain `NoNewPrivileges=true`; timer is enabled at
boot. Root-owned cache directory/file are0755/0644, helpers0755; the owner receives temperature
text only. R440's minute sample remained26.64MiB RSS, zero memory/descriptor growth,86 FDs.

## Request and behavior

Give R440 a visual temperature screen with labeled probe locations. Bundle probes in the same
component into an average, with click-to-expand individual readings. Allow a custom layout for
each computer.

Select a computer and open **Temperatures**, then **Customize layout**. The editor supports a
layout name, rack/R440/tower schematic, component names, individual probe aliases and assignments,
and marker positions. Drag a marker, use arrow keys, click a location after selecting a component,
or enter X/Y percentages. Save stores this computer's layout on its owning node; every browser
and coordinator reads the same document. Switching computers preserves unsaved drafts for this
browser session. Explicit reload/cancel can discard those drafts.

Each component reports its average, maximum, reporting/configured probe count and missing count.
Temperature display defaults to Fahrenheit. The global °F/°C selector in the app header and thermal
toolbar applies to every machine, GPU, aggregate, individual reading and tooltip. The preference
persists in this browser and synchronizes across its open tabs; telemetry and alarm comparisons
retain their original Celsius values.
Missing probes retain their saved assignments, are shown as unavailable, and never become zeroes
in an average. New/unassigned probes stay visible below the map. Live snapshots preserve focused
markers, expanded components and editor inputs. Offline machines show their last readings with
an explicit offline label. Critical/high highlighting follows each probe's reported critical
threshold (high within 10°C of critical); no threshold means no inferred alarm.

The R440 template groups CPU 1, CPU 2, chipset and network probes. Schematic positions are
approximate and editable; no temperature readings are invented for the decorative drive, fan,
memory or power supply outlines. The hardware reference is Dell's
[R440 system board guide](https://www.dell.com/support/manuals/en-uk/poweredge-r440/per440_ism_pub/system-board-jumpers-and-connectors?guid=guid-a65bd6de-957d-4349-b7f2-c960c7a36a57&lang=en-us).
Collection covers OS-reported probes; this change does not add an iDRAC collector.

## Probe identity and persistence

R440's previous sysinfo collector collapsed identically named probes: 37 real hwmon inputs
became 20 reported temperatures. Linux now reads each hwmon input independently, identifies it by
the canonical device path and input number (without the unstable hwmon index), and carries its
component and hardware critical threshold through the bounded metrics wire format. Both sockets'
`Core 0` and both `bnxt_en temp1` probes remain distinct. A hwmon source with no usable readings
retains sysinfo's fallback, including thermal-only Linux machines; macOS retains sysinfo. Old
temperature documents remain decodable. Older owners have readable unassigned probes rather
than guessed socket locations.

`GET/POST /api/v1/machines/{id}/thermal-layout` routes through the existing authenticated API to
the owner, using existing origin checks and owner/coordinator restrictions. The fixed file is
`thermal-layout.json` beside the owner's active config. Writes validate a bounded, data-only
schema, lock across processes, compare the browser's revision, and atomically replace the file.
Stale edits receive HTTP 409 and remain in the editor. Browser requests cannot supply a file
path, executable, template URL or script.

Both the coordinator serving the UI and a remote owner must be updated to save layouts and
carry the new identities end-to-end. An owner without the layout API gets an explanatory
read-only suggested map. Layouts and unsaved drafts are separate for every machine.

## Verification

- `cargo test --lib thermal -- --nocapture`: 5 passed, including real HTTP federation to an
  owner, durable persistence, revision conflicts, validation and HTTP origin/owner restrictions.
- `cargo test --lib metrics::`: 31 passed, including equal-label sockets and hwmon renumbering.
- `node --test web/*.test.mjs tests/navigation_browser.mjs tests/thermal_browser.mjs`:
  218 passed. Thermal browser coverage includes desktop/mobile rendering, averages and maxima,
  individual critical readings, focus and expansion across live updates, drafts across computers,
  saved reloads, per-owner isolation, hostile labels, revision conflicts, new probes and offline state.
- `node --test tests/quick_talk_browser.mjs`: passed.
- `cargo clippy --all-targets -- -D warnings`: passed; formatting and whitespace checks passed.
- `tests/thermal_live.rs` built on Tron and its standalone test executable ran read-only on R440:
  **37 unique identities: CPU 1 = 17, CPU 2 = 17, chipset = 1, network adapters = 2**. The check
  also round-tripped the actual metrics wire document without dropping probe metadata. No tmux
  socket or service was started, stopped or replaced; the temporary remote executable was removed.

## Deployment (2026-11-11)

Source: `305597a` (thermal maps), `80bf1d3` (LAN/VPN fallback), `41a2497` (global Fahrenheit default).
Coordinator Helm revision **52** runs `localhost:32000/atmux:41a249760515` at registry digest
`sha256:846eee31f96b628f9c70760c9f29189881061cd9b1f2c324088d0a1cbe58258f`, verified against the
running container imageID. R440 runs the matching Linux artifact (SHA-256
`9f2241eec4216c26134cece8c1776a2120c1d8f86ab2c37f2cfca25bf621d427`). Midnight's native ARM macOS
build is `45f1b41e4f85c68754e4c381946b20a761452dacb105db4ef9022129ac3b4d22`.

R440's initial map is saved on its owner with all 37 probes: two NIC functions, 17 probes per
CPU socket and one PCH probe. Package/core/NIC names are assigned without overwriting a prior
custom layout. Real desktop/mobile browser checks through the running coordinator passed:
saved layout loaded, groups expanded, Fahrenheit was the default, switching units updated both
Overview and the map, and Midnight showed online with 12 agents. The complete focused JS/browser
set now passes **219 tests**. The owner APIs require their bearer (401 without it), VPN TLS rejects
clients without a CA-signed client certificate, and anonymous public access still redirects (302).

Live Helm values changed only the application image and Midnight's narrow VPN fallback entry.
Values, manifests, screenshots and artifact records are saved under
`/mnt/data/herodevs-agents/atmux-thermal-rollout-20261111` on Tron. Helm revision 50 is the original
rollback; revision 51 is the working thermal/VPN deployment before the Fahrenheit update. Native
owner binary backups are retained as `atmux.rollback-pre-thermal-20261111` and
`atmux.rollback-pre-fahrenheit-20261111` beside each deployed executable. Midnight was restarted
only through its Aqua LaunchAgent and retained server PID 3185, socket inode 309218798 and all
13 tmux sessions (12 agents plus its web service). Claude profiles were verified unchanged.

The feature remains active under the review gates in [README.md](README.md).
