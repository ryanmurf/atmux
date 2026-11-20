# Stable questions and mobile Send recovery

Status: implemented and browser-tested 2026-11-20; coordinator rollout and independent reviews pending.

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
