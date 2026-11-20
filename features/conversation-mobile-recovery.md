# Stable questions and mobile Send recovery

Status: deployed to the shared web coordinator and browser-tested 2026-11-20; physical phone
verification and independent reviews pending.

## Request and findings

Ryan reported that the answer selection box disappears and returns, and Send sometimes only works
again after refreshing the whole page on a phone. The UI immediately hid questions when a terminal
capture did not detect a menu. Message, image, and question-answer requests had no browser deadline,
so a stranded fetch could leave their controls disabled indefinitely. Visibility changes reconnected
streams, but a restored page (`pageshow.persisted`) and network recovery (`online`) did not.
These code paths are reproduced in browser fixtures; the original phone failure was not captured.

## Behavior

- Retain a question for at most two seconds from its first missing reading. Repeated missing samples
  do not extend that deadline. Temporarily disable answer buttons while retaining the answer input,
  typed text, and focus. Return to normal as soon as the menu is detected again; discard the retained
  card when the menu stays absent, the session disappears, or the pane generation changes.
- Retention affects presentation only. Requests still use the current session/menu/generation,
  and the owner still verifies the terminal before pressing any key.
- Bound messages, images, and question answers to 30 seconds, including response-body reads.
  Abort expired requests and release UI locks even if the underlying fetch never settles. Recheck
  deadlines by wall clock on foregrounding, network recovery, or page restoration because mobile
  browsers suspend timers. Preserve drafts and image attachments when delivery is unconfirmed.
- Show a persistent per-agent message explaining uncertain delivery and asking the user to check the
  conversation before sending again. Never retry the uncertain request automatically; late responses
  cannot clear newer text. Existing explicit send and Quick Talk behavior remains in place.
- Reconnect overview and pane streams on page restoration and network recovery, keeping selection
  and drafts. No additional background polling, service, or owner-side work is introduced.

## Verification

- `node --test web/*.test.mjs tests/connection_recovery_browser.mjs tests/navigation_browser.mjs tests/mobile_viewport_browser.mjs tests/thermal_browser.mjs tests/kubernetes_browser.mjs`: 231 passed.
- `node tests/quick_talk_browser.mjs`: passed, including queued sends and draft/attachment races.
- Unit tests cover transient and sustained menu absence, expiry despite suspended timers, menu
  recovery, pane replacement/removal, request deadlines with an abort-ignoring operation, late success,
  subsequent sends, explicit HTTP conflicts, and network errors.
- Chrome at 390 × 844 exercises question-input DOM/focus retention, actual HTTP requests whose
  responses are withheld, restored-page recovery with suspended deadlines, no automatic resends,
  late acknowledgements, subsequent successful sends, stale-offline recovery on `online`, retained
  image attachments, question-answer timeouts, and pane replacement. No page errors.
- JavaScript syntax and `git diff --check` passed. No Rust source changed.

Physical iOS/Safari verification and independent reviews remain pending. This record stays active.

## Deployment

- Runtime snapshot `04be0419f63efc2587a386dc35f3d85ad327af1e` (implementation `d49468a` plus
  the mobile warning placement). The persistent warning sits above the message field to preserve
  the existing keyboard clearance for the adjacent Send row; uncertain delivery uses this notice
  without an overlapping duplicate toast. The focused recovery/viewport tests passed after this
  placement change (7 tests).
- Image `localhost:32000/atmux:04be0419f63e@sha256:3de52ed6d95d759a4b8c6be1710154a866a0c17e3e7ab1590a712b2c05a81e3b`;
  Helm revision 58, pod `atmux-web-7754654d64-69d7w`, 3/3 Ready. Verified its running image digest.
- Saved and compared live Helm values/rendered manifests; only the application image changed.
  Authentication, routing, sidecars, owner settings, and LAN/VPN endpoints were preserved. No owner
  runtime or tmux server was restarted. Rollback is Helm revision 57 (initial recovery update),
  or revision 56 for the previous web UI.
- A 390 × 844 Chrome check against the deployed coordinator used real owner inventory/streams and
  browser-local mock sends. Verified exact served JS hash, page/network reconnection, expired-send
  unlock, retained draft, no automatic retry, and a subsequent successful mock acknowledgement.
  The verification proxy refused writes to owners; no owner mutations occurred. Zero page errors.
  Screenshot reviewed. Temporary browser/proxy/port-forward processes were closed.
- Evidence: `/mnt/data/herodevs-agents/atmux-mobile-recovery-20261120/`. Anonymous public access
  still redirects to login (302). Existing browser tabs need one refresh to load the new assets.
