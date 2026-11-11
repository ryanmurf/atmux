# Per-computer thermal maps

Status: implemented in the shared worktree, focused tests and read-only R440 hardware check passed
2026-11-09. Service rollout, native macOS verification and independent reviews remain pending.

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

The feature remains active under the gates in [README.md](README.md); live services still run
their previous versions.
