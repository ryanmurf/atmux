import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import test from "node:test";

const require = createRequire(import.meta.url);
const {
  launchModeChoices,
  MAX_MESSAGE_BYTES,
  MAX_IMAGE_ATTACHMENTS,
  MAX_IMAGE_BYTES,
  MAX_TOTAL_IMAGE_BYTES,
  MAX_LAUNCH_DIRECTORY_CANDIDATES,
  MAX_LAUNCH_DIRECTORY_SUGGESTIONS,
  LAUNCH_DIRECTORY_SEARCH_DEBOUNCE_MS,
  MAX_FILE_REFERENCE_CHARS,
  MAX_FILE_REFERENCE_LINES,
  attachmentDeliveryTarget,
  attachmentSelectionMatches,
  agentMenuUrl,
  appRoute,
  arrayBufferToBase64,
  applyPanePatch,
  classifyOverviewUpdate,
  composerEnterAction,
  composerDraftCanClear,
  composerDraftEntries,
  composerDraftIdentity,
  composerDraftInstanceId,
  composerDraftMachine,
  composerDraftJson,
  composerDraftTombstones,
  mergeComposerDraftState,
  pruneComposerDraftEntries,
  staleComposerDraftKeys,
  sessionMatchesComposerIdentity,
  composerSubmissionCanRestore,
  composerSubmissionMatches,
  contentToLines,
  copyTextToClipboard,
  dictationDelivery,
  dictationEndAction,
  dictationErrorPolicy,
  dictationPrefix,
  dictationRestartDelay,
  duplicateLaunchSelection,
  duplicateSourceMatches,
  duplicateSourceSnapshot,
  duplicateSessionName,
  defaultMemoryLimitLabel,
  duplicateSummaryState,
  filterDirectories,
  formatMemoryLimit,
  memoryLimitChoices,
  parseMemoryLimitSelection,
  followsLiveTail,
  stickyBottomState,
  STICKY_BOTTOM_TOLERANCE,
  formatUptime,
  systemMetricRows,
  percentOf,
  formatPercent,
  formatFrequency,
  cpuTopologyText,
  loadAverageText,
  meterLevel,
  memoryBreakdownRows,
  processRows,
  temperatureRows,
  diskRows,
  formatRate,
  railWidth,
  formatRelativeTime,
  conversationSummaryLabel,
  transcriptEntryClock,
  conversationEntryTimeLabel,
  conversationSummaryKey,
  fleetUpdatePollDelay,
  recoveryMachines,
  recoveryPollDelay,
  recoveryRowState,
  updateConfirmCopy,
  machinePowerModel,
  restartConfirmCopy,
  groupSessionsByMachine,
  machineCanCheck,
  machineCanRollback,
  machineCanUpdate,
  machineUpdateInFlight,
  machineUpdatePill,
  softwareCardModel,
  updatableMachines,
  updateProgressLabel,
  updateRestartWarning,
  gpuSummary,
  gpuDetailLines,
  gpuDiagnosticLines,
  systemMetricLines,
  harnessesForProfiles,
  highlightCode,
  inlineTokens,
  isMachineControllable,
  isLaunchCapableMachine,
  isManualDirectory,
  rememberedLaunchDirectories,
  rememberLaunchDirectory,
  availableLaunchDirectories,
  launchDirectoryBrowsePath,
  validLaunchChildName,
  repositoryDestinationName,
  launchMachines,
  imageFilesFromTransfer,
  machineStatusLabel,
  agentRestartState,
  modelPickerState,
  pickerOptions,
  markdownBlocks,
  messageFitsByteLimit,
  messageHistoryDirection,
  moveMessageHistory,
  paneTypingText,
  paneSpecialKeyDelivery,
  pendingChoiceView,
  choiceAnswerRequest,
  choiceTextProblem,
  paneErrorLabel,
  paneFilesPath,
  paneGitPath,
  paneNotice,
  parseCompositeId,
  projectEntryKind,
  fileCanEdit,
  fileEditHasUnsavedWork,
  fileReaderPreferences,
  fileReaderPreferenceJson,
  loadFileReaderPreferences,
  conversationVisibilityPreferences,
  conversationVisibilityPreferenceJson,
  loadConversationVisibilityPreferences,
  saveConversationVisibilityPreferences,
  toolRunTokens,
  transcriptTokenSummary,
  conversationMetricsSummary,
  fileReferenceBlock,
  insertComposerReference,
  nextFileLineSelection,
  reconcileSavedFileDraft,
  projectFilePreview,
  projectRelativePath,
  pulseAccountId,
  pulseAccountLabel,
  pulseAccountPath,
  pulseAccounts,
  pulseAlertActionPath,
  pulseCanFollowCursor,
  pulseProfileVisibilityPath,
  pulseProfileSettingsPath,
  pulseForcePollPath,
  pulseEventsPath,
  pulseInvalidationAction,
  pulseIngestTokenPath,
  pulsePricingPath,
  pulseReconnectDelay,
  pulseRevisionId,
  pulseRefreshDelay,
  pulseRequestStillCurrent,
  pulseSubscriptionPath,
  preferredPulseAccount,
  preferredLaunchMachineId,
  remainingAttachmentsAfterDelivery,
  profilesForHarness,
  projectLabel,
  projectPreference,
  reconcileSessions,
  reduceOverview,
  reduceTranscript,
  sessionDeletePath,
  sessionFolderLabel,
  sessionMachineId,
  sessionProfileLabel,
  sourceLanguage,
  safeLinkUrl,
  savedSessionConfirmation,
  savedSessionPreview,
  selectionTouchesPane,
  transcriptAnchorMembers,
  sortSessions,
  presentSessionStatuses,
  WORKING_TO_WAITING_HOLD_MS,
  suggestedSessionName,
  transcriptItemKind,
  transcriptVisibilityKind,
  transcriptItemIsVisible,
  filterTranscriptMessages,
  normalizedToolName,
  coordinationResultSignal,
  execResultClass,
  toolResultSignal,
  collapsibleCoordinationTool,
  collapsibleToolRun,
  internalToolGroupKey,
  compactTranscriptItems,
  compactionSummaryLabel,
  rawPaneGrid,
  coordinationGroupSummary,
  toolGroupSummary,
  groupRepeatedTools,
  toolDisplayName,
  toolRunGroupSummary,
  formatTokenCount,
  linkifyTokens,
  trimmedAutolink,
  transcriptRoleLabel,
  diffLineKind,
  utf8ByteLength,
  validateImageSelection,
  validContentHash,
} = require("./app.js");

function session(id, status, name = id) {
  return { id, status, name };
}

function federated(machine, pane, status, name = pane) {
  return { id: `${machine}~${pane}`, machine, pane_id: pane, status, name };
}

function machine(id, label, online, extra = {}) {
  return { id, label, kind: id === "local" ? "local" : "remote", online, sessions: 0, ...extra };
}

test("sortSessions keeps click targets in deterministic name/id order across status changes", () => {
  const sorted = sortSessions([
    session("other", "other", "Zulu"),
    session("waiting-b", "waiting", "agent-10"),
    session("working", "working", "Zulu"),
    session("waiting-a", "waiting", "agent-2"),
    session("same-b", "waiting", "same"),
    session("same-a", "waiting", "same"),
  ]);
  assert.deepEqual(sorted.map(({ id }) => id), [
    "waiting-a",
    "waiting-b",
    "same-a",
    "same-b",
    "other",
    "working",
  ]);
  const changed = sorted.map((item) => ({ ...item, status: item.status === "working" ? "waiting" : "working" }));
  assert.deepEqual(sortSessions(changed).map(({ id }) => id), sorted.map(({ id }) => id));
});

test("status presentation shows work immediately and requires a continuous quiet hold for waiting", () => {
  const waiting = session("midnight~%5", "waiting", "planner");
  let view = presentSessionStatuses(new Map(), [waiting], 1_000);
  assert.equal(view.sessions[0].status, "waiting", "an initial waiting state is not hidden");

  view = presentSessionStatuses(view.presentations, [{ ...waiting, status: "working" }], 1_050);
  assert.equal(view.sessions[0].status, "working", "working becomes visible immediately");

  view = presentSessionStatuses(view.presentations, [waiting], 1_100);
  assert.equal(view.sessions[0].status, "working");
  assert.equal(view.nextDelay, WORKING_TO_WAITING_HOLD_MS);

  view = presentSessionStatuses(view.presentations, [waiting], 1_100 + WORKING_TO_WAITING_HOLD_MS - 1);
  assert.equal(view.sessions[0].status, "working");
  assert.equal(view.nextDelay, 1);

  view = presentSessionStatuses(view.presentations, [{ ...waiting, status: "working" }], 2_000);
  view = presentSessionStatuses(view.presentations, [waiting], 2_100);
  view = presentSessionStatuses(view.presentations, [waiting], 2_100 + WORKING_TO_WAITING_HOLD_MS);
  assert.equal(view.sessions[0].status, "waiting", "continuous quiet eventually becomes visible");
  assert.equal(view.nextDelay, null);
});

test("status presentation exposes other states immediately and prunes removed sessions", () => {
  let view = presentSessionStatuses(new Map(), [session("agent", "working")], 1_000);
  view = presentSessionStatuses(view.presentations, [session("agent", "other")], 1_001);
  assert.equal(view.sessions[0].status, "other");
  view = presentSessionStatuses(view.presentations, [], 1_002);
  assert.equal(view.presentations.size, 0);
  assert.equal(view.nextDelay, null);
});

test("reconcileSessions handles authoritative snapshots without replacing unchanged membership", () => {
  const oldA = session("a", "working");
  const updatedA = session("a", "waiting");
  const result = reconcileSessions(new Map([["a", oldA], ["stale", session("stale", "other")]]), {
    revision: 2,
    sessions: [updatedA, session("b", "working")],
  });
  assert.deepEqual([...result.keys()], ["a", "b"]);
  assert.equal(result.get("a"), updatedA);
});

test("reconcileSessions applies incremental removals and upserts", () => {
  const result = reconcileSessions(new Map([["a", session("a", "working")], ["b", session("b", "other")]]), {
    remove: ["a"],
    upsert: [session("b", "waiting"), session("c", "working")],
  });
  assert.deepEqual([...result.keys()], ["b", "c"]);
  assert.equal(result.get("b").status, "waiting");
});

test("contentToLines represents empty pane content as zero lines", () => {
  assert.deepEqual(contentToLines(""), []);
  assert.deepEqual(contentToLines(null), []);
  assert.deepEqual(contentToLines("one\ntwo"), ["one", "two"]);
});

test("live tail following requires the reader to remain at the actual tail", () => {
  const conversation = { scrollHeight: 2_000, scrollTop: 1_560, clientHeight: 400 };
  assert.equal(followsLiveTail(conversation), false);
  conversation.scrollTop = 1_584;
  assert.equal(followsLiveTail(conversation), true);
});

test("streaming redraws use semantic transcript anchors and explicit reader intent", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  assert.match(source, /const sticky = stickyBottomState\(conversation, state\.transcriptFollowing, !conversation\.hidden\);\s*const shouldFollow = sticky\.follow;/s);
  assert.match(source, /article\.dataset\.transcriptId = String\(message\.id \|\| ""\)/);
  assert.match(source, /restoreTranscriptReadingAnchor\(conversation, readingAnchor, readingOffset\)/);
  assert.match(source, /details\.dataset\.transcriptMembers = JSON\.stringify/);
  assert.match(source, /node\.dataset\.transcriptId === anchor\.memberId/);
  assert.match(source, /transcriptAnchorMembers\(node\.dataset\.transcriptMembers\)\s*\.includes\(anchor\.memberId\)/s);
  assert.match(source, /state\.paneFollowing = false;/);
  assert.match(source, /state\.transcriptFollowing = false;/);
  assert.match(source, /paneReadingScrollTop: 0/);
  assert.match(source, /state\.paneReadingScrollTop = 0/);
  assert.match(source, /state\.paneExpectedScrollTop/);
  assert.match(source, /state\.transcriptExpectedScrollTop/);
  assert.match(source, /scrollMatchesExpectedPosition/);
  assert.match(source, /const revealRaw = raw && pane\.hidden/);
  assert.match(source, /if \(revealRaw\) \{\s*pane\.scrollTop = state\.paneFollowing/s);
  assert.doesNotMatch(source, /if \(raw\) \{\s*pane\.scrollTop = state\.paneFollowing/s);
  assert.match(source, /pane\.scrollTop = state\.paneFollowing\s*\? pane\.scrollHeight\s*: state\.paneReadingScrollTop;/s);
  assert.match(source, /const readingOffset = paneVisible \? pane\.scrollTop : state\.paneReadingScrollTop/);
  assert.match(source, /if \(pane\.hidden\) return;\s*state\.paneReadingScrollTop = pane\.scrollTop;/s);
  assert.match(css, /#pane \{[^}]*height: 100%;[^}]*min-height: 0;[^}]*max-height: 100%;[^}]*overflow: auto;[^}]*overscroll-behavior: contain;[^}]*overflow-anchor: none;/s);
  assert.match(css, /\.conversation \{[^}]*overscroll-behavior: contain;/s);
  assert.match(source, /const revealConversation = conversationMode && conversation\.hidden/);
  assert.match(source, /if \(revealConversation\) \{\s*if \(state\.transcriptFollowing\) scrollConversationToBottom\(\);/s);
  assert.match(source, /state\.transcriptFollowing = followsLiveTail\(conversation, STICKY_BOTTOM_TOLERANCE\)/);
  assert.match(css, /\.terminal-shell \{ position: relative;/);
  assert.match(css, /\.conversation-jump \{[^}]*position: absolute;/s);
});

test("sticky bottom keeps reader intent while the transcript has no measurable box", () => {
  const hidden = { scrollHeight: 0, scrollTop: 0, clientHeight: 0 };
  assert.deepEqual(
    stickyBottomState(hidden, true, false),
    { measurable: false, follow: true, deferBottom: true, showJump: false },
  );
  // A laid-out element inside a hidden ancestor still reports no height, so the
  // pane must defer its jump to the tail instead of silently landing at the top.
  assert.deepEqual(
    stickyBottomState(hidden, true, true),
    { measurable: false, follow: true, deferBottom: true, showJump: false },
  );
  assert.deepEqual(
    stickyBottomState(hidden, false, false),
    { measurable: false, follow: false, deferBottom: false, showJump: false },
  );
});

test("sticky bottom pins within tolerance and offers the jump pill above it", () => {
  const parked = { scrollHeight: 2_000, scrollTop: 1_580, clientHeight: 400 };
  assert.deepEqual(
    stickyBottomState(parked, true, true),
    { measurable: true, follow: true, deferBottom: false, showJump: false },
  );
  assert.equal(STICKY_BOTTOM_TOLERANCE, 24);
  const reading = { scrollHeight: 2_000, scrollTop: 1_000, clientHeight: 400 };
  assert.deepEqual(
    stickyBottomState(reading, true, true),
    { measurable: true, follow: false, deferBottom: false, showJump: true },
  );
  // Reader intent alone never drags a scrolled-back reader to the tail.
  assert.deepEqual(
    stickyBottomState(parked, false, true),
    { measurable: true, follow: false, deferBottom: false, showJump: true },
  );
});

test("tool-group anchor membership is bounded and malformed hints fail closed", () => {
  assert.deepEqual(transcriptAnchorMembers('["exec-1","exec-2"]'), ["exec-1", "exec-2"]);
  const longestRun = Array.from({ length: 240 }, (_, index) => `exec-${index}`);
  assert.deepEqual(transcriptAnchorMembers(JSON.stringify(longestRun)), longestRun);
  for (const invalid of [
    null,
    "",
    "not-json",
    '{}',
    '[]',
    '[1]',
    '[""]',
    JSON.stringify(Array.from({ length: 241 }, (_, index) => `exec-${index}`)),
    JSON.stringify(["x".repeat(513)]),
    "[" + " ".repeat(128 * 1024) + "]",
  ]) assert.deepEqual(transcriptAnchorMembers(invalid), []);
});

test("conversation visibility defaults to all and independently filters human and internal records", () => {
  const messages = [
    { id: "agent", role: "assistant", markdown: "Agent prose" },
    { id: "human", role: "user", markdown: "Human prompt" },
    { id: "tool", role: "tool", kind: "tool", tool_name: "exec" },
    { id: "system", role: "system", kind: "system", markdown: "System status" },
    { id: "status", role: "assistant", kind: "status", markdown: "Coordination status" },
  ];
  assert.deepEqual(messages.map(transcriptVisibilityKind), [
    "agent", "human", "internal", "internal", "internal",
  ]);
  assert.deepEqual(filterTranscriptMessages(messages, {}).map(({ id }) => id), [
    "agent", "human", "tool", "system", "status",
  ]);
  assert.deepEqual(
    filterTranscriptMessages(messages, { human: false, internal: true }).map(({ id }) => id),
    ["agent", "tool", "system", "status"],
  );
  assert.deepEqual(
    filterTranscriptMessages(messages, { human: true, internal: false }).map(({ id }) => id),
    ["agent", "human"],
  );
  assert.deepEqual(
    filterTranscriptMessages(messages, { human: false, internal: false }).map(({ id }) => id),
    ["agent"],
  );
  assert.equal(transcriptItemIsVisible(messages[0], { human: false, internal: false }), true);
});

test("conversation visibility preferences persist safely and reject malformed storage", () => {
  assert.deepEqual(conversationVisibilityPreferences(null), { human: true, internal: true });
  assert.deepEqual(conversationVisibilityPreferences("not-json"), { human: true, internal: true });
  assert.deepEqual(conversationVisibilityPreferences("[]"), { human: true, internal: true });
  assert.deepEqual(conversationVisibilityPreferences('{"human":false,"internal":true,"agent":false}'), {
    human: false,
    internal: true,
  });
  assert.deepEqual(conversationVisibilityPreferences({ human: "false", internal: false }), {
    human: true,
    internal: false,
  });
  assert.equal(
    conversationVisibilityPreferenceJson({ human: false, internal: false, agent: false }),
    '{"human":false,"internal":false}',
  );
  assert.deepEqual(loadConversationVisibilityPreferences(() => {
    throw new Error("storage denied");
  }), { human: true, internal: true });
  let stored = null;
  assert.equal(saveConversationVisibilityPreferences((value) => { stored = value; }, {
    human: false, internal: true,
  }), true);
  assert.equal(stored, '{"human":false,"internal":true}');
  assert.equal(saveConversationVisibilityPreferences(() => {
    throw new Error("quota exceeded");
  }, { human: false, internal: false }), false);
  assert.equal(saveConversationVisibilityPreferences(() => false, {
    human: false, internal: false,
  }), false);
});

test("browser storage access is centralized behind fail-open initialization helpers", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const calls = [...source.matchAll(/localStorage\.(getItem|setItem|removeItem|clear)\(/g)]
    .map((match) => match[1]);
  assert.deepEqual(calls, ["getItem", "setItem"]);
  assert.match(source, /const readLocalStorage = \(key\) => \{\s*try \{ return localStorage\.getItem\(key\); \} catch \{ return null; \}\s*\};/s);
  assert.match(source, /const writeLocalStorage = \(key, value\) => \{\s*try \{\s*localStorage\.setItem\(key, value\);\s*return true;\s*\} catch \{\s*return false;\s*\}\s*\};/s);
  assert.match(source, /setRailCollapsed\(state\.railCollapsed\)/);
  assert.match(source, /writeLocalStorage\("atmux\.rail-collapsed"/);
  assert.match(source, /window\.addEventListener\("pagehide", \(\) => \{ persistBoundComposerDraft\(true\); \}\)/);
  assert.match(source, /document\.addEventListener\("visibilitychange", \(\) => \{\s*if \(document\.hidden\) \{\s*persistBoundComposerDraft\(true\)/s);
});

test("composer drafts use pane generations, bounded storage, and plain hostile text", () => {
  const first = composerDraftIdentity({
    id: "midnight~%7", machine: "midnight",
    instance_id: `pane-v1-${"a".repeat(64)}`,
  });
  const replacement = composerDraftIdentity({
    id: "midnight~%7", machine: "midnight",
    instance_id: `pane-v1-${"b".repeat(64)}`,
  });
  assert.equal(first.persistent, true);
  assert.equal(first.instanceId, `pane-v1-${"a".repeat(64)}`);
  assert.equal(composerDraftInstanceId(first.key), first.instanceId);
  assert.notEqual(first.key, replacement.key);
  assert.equal(sessionMatchesComposerIdentity({
    id: "midnight~%7", machine: "midnight", instance_id: first.instanceId,
  }, first.key), true);
  assert.equal(sessionMatchesComposerIdentity({
    id: "midnight~%7", machine: "midnight", instance_id: replacement.instanceId,
  }, first.key), false);
  assert.deepEqual(composerDraftIdentity({ id: "midnight~%7", machine: "midnight" }), {
    key: "ephemeral:midnight~%7", persistent: false,
  });
  assert.equal(composerDraftMachine(first.key), "midnight");
  assert.equal(composerDraftMachine("ephemeral:midnight~%7"), null);

  const hostile = `<img src=x onerror=alert(1)>\n<script>alert("draft")</script>`;
  const drafts = new Map([[first.key, {
    text: hostile, selectionStart: 4, selectionEnd: 12, version: 9, updatedAt: 20,
  }]]);
  const encoded = composerDraftJson(drafts);
  const restored = composerDraftEntries(encoded).get(first.key);
  assert.equal(restored.text, hostile);
  assert.equal(restored.selectionStart, 4);
  assert.equal(restored.selectionEnd, 12);
  assert.equal(composerDraftCanClear(restored, { message: hostile, draftVersion: 9 }), true);
  assert.equal(composerDraftCanClear(restored, { message: hostile, draftVersion: 10 }), false);
  assert.equal(composerDraftCanClear(restored, { message: "different", draftVersion: 9 }), false);

  const oversized = JSON.stringify({
    version: 1,
    drafts: [{ key: first.key, text: "x".repeat(65_537), version: 1, updatedAt: 1 }],
  });
  assert.equal(composerDraftEntries(oversized).size, 0);
  assert.equal(composerDraftEntries("not json").size, 0);
  assert.equal(composerDraftEntries(JSON.stringify({ version: 1, drafts: [
    { key: "__proto__", text: "nope", version: 1, updatedAt: 1 },
  ] })).size, 0);

  const many = new Map(Array.from({ length: 64 }, (_, index) => [
    `pane:tron:pane-v1-${index.toString(16).padStart(64, "0")}`,
    {
      text: `${index}:${"x".repeat(32_000)}`,
      selectionStart: 0,
      selectionEnd: 0,
      version: index + 1,
      updatedAt: index + 1,
    },
  ]));
  pruneComposerDraftEntries(many);
  assert.ok(many.size < 64, "the live map must obey the same character budget as storage");
  const bounded = composerDraftJson(many);
  assert.ok(bounded.length <= 512 * 1024);
  assert.equal(composerDraftEntries(bounded).size, many.size);

  const identities = new Map(Array.from({ length: 65 }, (_, index) => [
    `pane:midnight:pane-v1-${index.toString(16).padStart(64, "0")}`,
    { text: `draft-${index}`, version: index + 1, updatedAt: index + 1 },
  ]));
  pruneComposerDraftEntries(identities);
  assert.equal(identities.size, 64);
  assert.equal(identities.has(`pane:midnight:pane-v1-${"0".repeat(64)}`), false);
  assert.equal(identities.has(`pane:midnight:pane-v1-${"40".padStart(64, "0")}`), true);

  const pinnedOldestKey = `pane:tron:pane-v1-${"f".repeat(64)}`;
  const underPressure = new Map([
    [pinnedOldestKey, { text: "failed send rollback", version: 1, updatedAt: 1 }],
    ...Array.from({ length: 64 }, (_, index) => [
      `pane:midnight:pane-v1-${(index + 500).toString(16).padStart(64, "0")}`,
      { text: `pressure-${index}`, version: index + 2, updatedAt: index + 2 },
    ]),
  ]);
  pruneComposerDraftEntries(underPressure, new Set([pinnedOldestKey]));
  assert.equal(underPressure.size, 64);
  assert.equal(underPressure.get(pinnedOldestKey)?.text, "failed send rollback");
  assert.equal(
    underPressure.has(`pane:midnight:pane-v1-${(500).toString(16).padStart(64, "0")}`),
    false,
    "the oldest unpinned entry is evicted before a failed-send rollback",
  );

  const escapedProtected = new Map(Array.from({ length: 6 }, (_, index) => [
    `pane:tron:pane-v1-${(index + 100).toString(16).padStart(64, "0")}`,
    {
      text: "\u0000".repeat(65_536),
      selectionStart: 0,
      selectionEnd: 0,
      version: index + 1,
      updatedAt: index + 1,
    },
  ]));
  const protectedKeys = new Set(escapedProtected.keys());
  const escapedJson = composerDraftJson(escapedProtected, protectedKeys);
  assert.ok(escapedJson.length <= 512 * 1024, "persistent output must honor its hard cap");
  assert.equal(escapedProtected.size, 6, "pinned rollback drafts stay available in memory");
  assert.ok(composerDraftEntries(escapedJson).size < escapedProtected.size);

  const onlineOrphan = `pane:midnight:pane-v1-${"c".repeat(64)}`;
  const offlineOrphan = `pane:clue:pane-v1-${"d".repeat(64)}`;
  const coldDrafts = new Map([
    [first.key, drafts.get(first.key)],
    [onlineOrphan, { text: "deleted while closed", version: 1, updatedAt: 1 }],
    [offlineOrphan, { text: "offline owner", version: 1, updatedAt: 1 }],
  ]);
  assert.deepEqual(staleComposerDraftKeys(coldDrafts, [{
    id: "midnight~%7", machine: "midnight", instance_id: first.key.split(":").at(-1),
  }], [
    { id: "midnight", online: true },
    { id: "clue", online: false },
  ]), [onlineOrphan]);

  const tabAKey = `pane:tron:pane-v1-${"a".repeat(64)}`;
  const tabBKey = `pane:midnight:pane-v1-${"b".repeat(64)}`;
  const tabA = new Map([[tabAKey, {
    text: "draft from tab A", selectionStart: 0, selectionEnd: 0, version: 1, updatedAt: 100,
  }]]);
  const tabBJson = composerDraftJson(new Map([[tabBKey, {
    text: "draft from tab B", selectionStart: 0, selectionEnd: 0, version: 1, updatedAt: 101,
  }]]));
  const merged = mergeComposerDraftState(tabA, new Map(), tabBJson, 1_000);
  assert.deepEqual([...merged.drafts.keys()], [tabAKey, tabBKey], "cross-tab writes merge per entry");
  const deletedAt = 200;
  merged.tombstones.set(tabAKey, { deletedAt });
  merged.drafts.delete(tabAKey);
  const deletedJson = composerDraftJson(merged.drafts, [], merged.tombstones);
  assert.equal(composerDraftTombstones(deletedJson, 1_000).get(tabAKey)?.deletedAt, deletedAt);
  assert.equal(composerDraftTombstones(deletedJson, 8 * 24 * 60 * 60 * 1_000).has(tabAKey), false);
  const staleTabWrite = composerDraftJson(new Map([
    [tabAKey, {
      text: "stale resurrection", selectionStart: 0, selectionEnd: 0, version: 1, updatedAt: 100,
    }],
    [tabBKey, merged.drafts.get(tabBKey)],
  ]));
  const reconciled = mergeComposerDraftState(
    composerDraftEntries(staleTabWrite),
    new Map(),
    deletedJson,
    1_000,
  );
  assert.equal(reconciled.drafts.has(tabAKey), false, "a stale tab cannot resurrect a cleared draft");
  assert.equal(reconciled.drafts.get(tabBKey)?.text, "draft from tab B");
});

test("conversation filtering happens before exec grouping and never counts hidden calls", () => {
  const exec = (id) => ({
    id, role: "tool", kind: "tool", tool_name: "exec", tool_output: "ok",
  });
  const messages = [
    exec("exec-1"),
    { id: "human", role: "user", markdown: "a human boundary" },
    exec("exec-2"),
    exec("exec-3"),
    { id: "agent", role: "assistant", markdown: "agent boundary" },
    exec("exec-4"),
  ];
  const withoutHuman = compactTranscriptItems(filterTranscriptMessages(messages, {
    human: false, internal: true,
  }));
  assert.deepEqual(withoutHuman.map((item) => item.kind), ["tool-group", "item", "item"]);
  assert.equal(toolGroupSummary(withoutHuman[0]), "exec ×3 · tokens —");
  assert.deepEqual(withoutHuman[0].messages.map(({ id }) => id), ["exec-1", "exec-2", "exec-3"]);
  const agentOnly = compactTranscriptItems(filterTranscriptMessages(messages, {
    human: false, internal: false,
  }));
  assert.deepEqual(agentOnly.map((item) => item.message.id), ["agent"]);
});

test("conversation filter controls are recoverable, accessible, and text-only", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const html = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  assert.match(html, /id="conversation-filters-open"[^>]*aria-haspopup="dialog"[^>]*aria-controls="conversation-filters-dialog"/);
  assert.match(html, /id="conversation-filters-dialog"[^>]*aria-labelledby="conversation-filters-title"[^>]*aria-describedby="conversation-filters-note"/);
  assert.match(html, /<input type="checkbox" checked disabled>\s*<span>Agent messages<\/span>/);
  assert.match(html, /id="conversation-show-human" type="checkbox" checked/);
  assert.match(html, /id="conversation-show-internal" type="checkbox" checked/);
  assert.match(html, /id="conversation-filters-reset"[^>]*>Show all<\/button>/);
  assert.match(source, /indicator\.textContent = hiddenCount \? `\$\{hiddenCount\} off` : "All"/);
  assert.match(source, /drawConversation\(true\)/);
  assert.match(source, /state\.pendingTranscriptFilterChange \|\|= filterChanged/);
  assert.match(source, /drawConversation\(state\.pendingTranscriptFilterChange\)/);
  assert.match(source, /filterTranscriptMessages\(sourceMessages, state\.conversationVisibility\)/);
  assert.match(source, /No agent messages to show\. Change Conversation visibility or choose Show all\./);
  assert.doesNotMatch(source.slice(
    source.indexOf("function renderConversationFilters"),
    source.indexOf("function renderViewMode"),
  ), /innerHTML/);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.conversation-filters-open \{[^}]*min-height: 44px;/s);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.conversation-filter-options input \{[^}]*width: 22px;[^}]*height: 22px;/s);
});

test("mixed coordination calls and errors collapse without crossing prose", () => {
  const tool = (id, toolName, toolOutput = null) => ({
    id, kind: "tool", role: "tool", tool_name: toolName, tool_input: `{ "id": "${id}" }`, tool_output: toolOutput,
  });
  const messages = [
    { id: "human", role: "user", markdown: "Keep this visible" },
    tool("wait-1", "collaboration.wait_agent", "timed out"),
    tool("send-1", "send_message", "delivered"),
    tool("follow-1", "functions.collaboration.followup_task", '{"status":"completed"}'),
    { id: "agent", role: "assistant", markdown: "Agent prose stays visible" },
    tool("error", "wait_agent", "Error: failed to contact agent"),
    tool("wait-2", "wait_agent"),
    tool("list-1", "list_agents", '[{"path":"/root/a","status":"waiting"}]'),
    tool("exec", "exec_command", "ok"),
    tool("wait-single", "wait_agent"),
  ];
  const compacted = compactTranscriptItems(messages);
  assert.deepEqual(compacted.map((item) => item.kind), [
    "item", "tool-group", "item", "tool-run",
  ]);
  assert.deepEqual(compacted[1].messages.map((item) => item.id), ["wait-1", "send-1", "follow-1"]);
  assert.deepEqual(compacted[3].messages.map((item) => item.id), ["error", "wait-2", "list-1", "exec", "wait-single"]);
  assert.equal(compacted[2].message.id, "agent");
  assert.match(coordinationGroupSummary(compacted[3]), /1 error/);
});

test("adjacent exec variants collapse as exec ×4 without crossing narrative or failures", () => {
  const exec = (id, name, output) => ({
    id, kind: "tool", role: "tool", tool_name: name,
    tool_input: `{ "cmd": "printf ${id}" }`, tool_output: output,
  });
  const messages = [
    { id: "human", role: "user", markdown: "Human plan stays visible" },
    exec("exec-1", "functions.exec", '{"exit_code":0,"output":"command one output"}'),
    exec("exec-2", "exec_command", "Process exited with code 0"),
    exec("exec-3", "tools/exec", "ok"),
    exec("exec-4", "functions.exec_command", '{"result":{"exit_code":0}}'),
    { id: "agent", role: "assistant", markdown: "Agent interpretation stays visible" },
    exec("exec-error", "exec", "Error: command exited with status 1"),
  ];
  const compacted = compactTranscriptItems(messages);
  assert.deepEqual(compacted.map((item) => item.kind), ["item", "tool-group", "item", "item"]);
  assert.deepEqual(compacted[1].messages.map((item) => item.id), ["exec-1", "exec-2", "exec-3", "exec-4"]);
  assert.deepEqual(compacted[1].counts, [{ name: "exec", count: 4 }]);
  assert.equal(toolGroupSummary(compacted[1]), "exec ×4 · tokens —");
  assert.equal(compacted[0].message.markdown, "Human plan stays visible");
  assert.equal(compacted[2].message.markdown, "Agent interpretation stays visible");
  assert.equal(compacted[3].message.id, "exec-error");
});

test("exec failures and unknown output fail open while safe statuses stay compatible", () => {
  const tool = (id, name, output) => ({
    id, kind: "tool", role: "tool", tool_name: name, tool_output: output,
  });
  const messages = [
    tool("timeout", "exec", "timed out"),
    tool("ok-after-timeout", "exec", "ok"),
    tool("json-error", "exec_command", '{"exit_code":1}'),
    tool("json-ok", "exec_command", '{"exit_code":0}'),
    tool("process-error", "functions.exec", "Process exited with code 1"),
    tool("tool-failure", "functions.exec", "tool-call failure"),
    tool("unknown-1", "exec", "command printed useful output"),
    tool("unknown-2", "exec", "another useful result"),
    tool("pending-1", "exec", "running"),
    tool("pending-2", "exec_command", '{"status":"running"}'),
  ];
  assert.deepEqual(messages.map(execResultClass), [
    "error", "success", "error", "success", "error", "error", null, null,
    "pending", "pending",
  ]);
  assert.equal(toolResultSignal(messages[0]), "error");
  assert.equal(toolResultSignal(messages[2]), "error");
  assert.equal(toolResultSignal(messages[4]), "error");
  assert.equal(execResultClass(tool("generic-zero", "exec", '{"code":0}')), null);
  assert.equal(execResultClass(tool("explicit-ok", "exec", '{"ok":true}')), "success");
  assert.deepEqual(messages.map(internalToolGroupKey), [
    null, "repeat:exec:success", null, "repeat:exec:success", null, null, null, null,
    "repeat:exec:pending", "repeat:exec:pending",
  ]);
  const compacted = compactTranscriptItems(messages);
  assert.deepEqual(compacted.map((item) => item.kind), ["tool-run"]);
  assert.equal(coordinationGroupSummary(compacted[0]), "exec ×10 · 4 errors · tokens —");
  assert.deepEqual(compacted[0].messages, messages);
});

test("meaningful non-exec tools never collapse even when repeated", () => {
  const calls = [
    ["patch", "apply_patch"],
    ["web", "web.run"],
    ["plan", "update_plan"],
  ].flatMap(([prefix, name]) => [1, 2].map((index) => ({
    id: `${prefix}-${index}`, kind: "tool", role: "tool", tool_name: name,
    tool_output: index === 1 ? "ok" : "completed",
  })));
  assert.ok(calls.every((item) => internalToolGroupKey(item) === null));
  // Internal grouping still declines them, so they never become an `exec ×N`
  // row; the reader-facing fold of an uninterrupted run keeps every call, in
  // order, one disclosure away.
  const compacted = compactTranscriptItems(calls);
  assert.deepEqual(compacted.map((item) => item.kind), ["tool-run"]);
  assert.deepEqual(
    compacted.flatMap((item) => item.messages.map((message) => message.id)),
    calls.map((item) => item.id),
  );
});

test("approval requests remain separate while lifecycle tools can fold together", () => {
  const tool = (id, name, output) => ({ id, kind: "tool", role: "tool", tool_name: name, tool_output: output });
  const protectedItems = [
    tool("meaningful", "wait_agent", "Agent completed the migration and verified the deployment."),
    tool("approval", "wait_agent", "Approval required before continuing"),
    tool("spawn", "spawn_agent", "queued"),
    tool("interrupt", "interrupt_agent", "ok"),
  ];
  assert.deepEqual(protectedItems.map(collapsibleCoordinationTool), [false, false, false, false]);
  assert.deepEqual(protectedItems.map((item) => coordinationResultSignal(item)), [
    "meaningful", "approval", "status", "status",
  ]);
  const items = compactTranscriptItems(protectedItems);
  assert.deepEqual(items.map((item) => item.kind), ["item", "item", "tool-run"]);
  assert.equal(items[1].message.id, "approval");
  assert.deepEqual(items[2].messages, protectedItems.slice(2));
});

test("coordination status JSON fails closed for unknown and negative states", () => {
  const tool = (id, output) => ({
    id, kind: "tool", role: "tool", tool_name: "wait_agent", tool_output: output,
  });
  const benign = [
    tool("completed", '{"status":"completed"}'),
    tool("agents", '{"agents":[{"path":"/root/a","status":"waiting"}]}'),
  ];
  assert.deepEqual(benign.map(coordinationResultSignal), ["status", "status"]);
  assert.equal(compactTranscriptItems(benign)[0].kind, "tool-group");

  const unsafe = [
    tool("cancelled", '{"status":"cancelled"}'),
    tool("forbidden", '{"state":"forbidden"}'),
    tool("unavailable", '{"status":"unavailable"}'),
    tool("not-found", '{"state":"not_found"}'),
    tool("numeric", '{"status":500}'),
    tool("boolean", '{"status":false}'),
    tool("null", '{"state":null}'),
    tool("unknown", '{"status":"paused"}'),
    tool("prose", '{"status":"the agent wrote a useful answer"}'),
  ];
  assert.deepEqual(unsafe.map(coordinationResultSignal), [
    "error", "error", "error", "error", "error", "error", "error", "meaningful", "meaningful",
  ]);
  assert.match(coordinationGroupSummary(compactTranscriptItems(unsafe)[0]), /7 errors/);
});

test("long runs stay one row while explicit lower bounds preserve every call in order", () => {
  const calls = Array.from({ length: 49 }, (_, index) => ({
    id: `wait-${index}`, kind: "tool", role: "tool", tool_name: "wait_agent",
  }));
  assert.equal(compactTranscriptItems(calls).length, 1);
  const groups = compactTranscriptItems(calls, 24);
  assert.deepEqual(groups.map((group) => group.messages.length), [24, 23, 2]);
  assert.deepEqual(groups.flatMap((group) => group.messages.map((item) => item.id)), calls.map((item) => item.id));
  assert.ok(groups.every((group) => group.messages.length >= 2 && group.messages.length <= 24));
  const oversized = Array.from({ length: 481 }, (_, index) => ({ ...calls[0], id: `bounded-${index}` }));
  const bounded = compactTranscriptItems(oversized);
  assert.deepEqual(bounded.map((group) => group.messages.length), [240, 239, 2]);
  assert.deepEqual(bounded.flatMap((group) => group.messages), oversized);
});

test("repeated default-collapsed tool calls fold into one keyed row with summed usage", () => {
  const tool = (id, name, extra = {}) => ({ id, kind: "tool", role: "tool", tool_name: name, ...extra });
  const messages = [
    { id: "human", role: "user", markdown: "Please look around" },
    tool("bash-1", "Bash", { tool_output: "ok", input_tokens: 12_000, output_tokens: 600 }),
    tool("bash-2", "Bash", { tool_output: "ok", input_tokens: 300, output_tokens: 500 }),
    tool("bash-3", "Bash", { tool_output: "ok" }),
    tool("bash-4", "Bash", { tool_output: "Error: command not found" }),
    tool("read-1", "Read", { tool_output: "contents" }),
    tool("edit-1", "mcp__files__Edit", { tool_output: "written" }),
    tool("grep-1", "Grep", { tool_output: "match" }),
  ];
  const items = compactTranscriptItems(messages);
  assert.deepEqual(items.map((item) => item.kind), ["item", "tool-run"]);
  // The key comes from the first entry so the reading anchor survives a redraw.
  assert.equal(items[1].id, "tool-group:bash-1");
  assert.deepEqual(items[1].messages, messages.slice(1));
  assert.equal(toolRunGroupSummary(items[1]), "Tools ×7 · 1 error · 12.3k in · 1.1k out");
  assert.equal(coordinationGroupSummary(items[1]), toolRunGroupSummary(items[1]));
  assert.equal(toolRunGroupSummary({ messages: messages.slice(5) }), "Tools ×3 · tokens —");
  assert.equal(toolDisplayName(messages[6]), "Edit");
  assert.deepEqual([1, 999, 1_000, 12_345, 1_500_000].map(formatTokenCount), ["1", "999", "1k", "12.3k", "1.5M"]);
  assert.equal(collapsibleToolRun({ role: "assistant", markdown: "prose" }), false);
  assert.deepEqual(groupRepeatedTools([]), []);
});

test("bare URLs linkify as checked anchors without swallowing surrounding prose", () => {
  assert.deepEqual(linkifyTokens("see https://atmux.dev/docs, then stop"), [
    { type: "text", text: "see " },
    { type: "link", text: "https://atmux.dev/docs", url: "https://atmux.dev/docs" },
    { type: "text", text: ", then stop" },
  ]);
  assert.deepEqual(linkifyTokens("(https://atmux.dev/a_(b))")[1], {
    type: "link", text: "https://atmux.dev/a_(b)", url: "https://atmux.dev/a_(b)",
  });
  assert.equal(trimmedAutolink("https://atmux.dev/x)."), "https://atmux.dev/x");
  assert.deepEqual(linkifyTokens("javascript:alert(1) and file:///etc/passwd"), [
    { type: "text", text: "javascript:alert(1) and file:///etc/passwd" },
  ]);
  assert.deepEqual(linkifyTokens("<img src=x onerror=alert(1)>"), [
    { type: "text", text: "<img src=x onerror=alert(1)>" },
  ]);
  assert.deepEqual(linkifyTokens(""), []);
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const linkify = source.slice(source.indexOf("function linkifyInto"), source.indexOf("function highlightCode"));
  assert.match(linkify, /document\.createTextNode\(token\.text\)/);
  assert.match(linkify, /anchor\.rel = "noopener noreferrer"/);
  assert.match(linkify, /anchor\.target = "_blank"/);
  assert.doesNotMatch(linkify, /innerHTML/);
});

test("subagent turns are labelled as the subagent and never as the operator", () => {
  assert.equal(transcriptRoleLabel({ role: "user" }), "You");
  assert.equal(transcriptRoleLabel({ role: "assistant" }), "Agent");
  assert.equal(transcriptRoleLabel({ role: "subagent" }), "Subagent");
  assert.equal(transcriptRoleLabel({ role: "subagent", agent_name: "Explore" }), "Subagent · Explore");
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  // Subagent prose shares the Internal visibility bucket, so it stays hideable
  // while keeping its own attribution and card styling.
  assert.equal(transcriptVisibilityKind({ role: "subagent", markdown: "report" }), "internal");
  assert.match(source, /label\.textContent = transcriptRoleLabel\(message\)/);
  assert.match(css, /\.message-card\.subagent/);
});

test("a task notification counts as a subagent turn, never as an operator prompt", () => {
  const messages = [
    { id: "p1", role: "user", markdown: "do the thing" },
    { id: "a1", role: "assistant", markdown: "on it" },
    { id: "n1", role: "subagent", agent_name: "Reply with PONG", markdown: "PONG" },
  ];
  const labels = (preferences) =>
    filterTranscriptMessages(messages, preferences).map(transcriptRoleLabel);
  assert.deepEqual(labels({ human: true, internal: true }), [
    "You",
    "Agent",
    "Subagent · Reply with PONG",
  ]);
  // Hiding Internal must hide the notification without touching the operator count.
  assert.deepEqual(labels({ human: true, internal: false }), ["You", "Agent"]);
  assert.equal(labels({ human: true, internal: true }).filter((label) => label === "You").length, 1);
});

test("tool summaries normalize namespaces and expose per-tool counts", () => {
  const messages = [
    { id: "a", kind: "tool", tool_name: "functions.collaboration.wait_agent" },
    { id: "b", kind: "tool", tool_name: "mcp__send_message", tool_output: "sent" },
    { id: "c", kind: "tool", tool_name: "wait_agent", tool_output: "ok" },
  ];
  const [group] = compactTranscriptItems(messages);
  assert.equal(normalizedToolName(messages[0]), "wait_agent");
  assert.equal(normalizedToolName(messages[1]), "send_message");
  assert.equal(toolGroupSummary(group), "3 internal calls · wait_agent ×2 · send_message ×1 · tokens —");
});

test("the screenshot's mixed result, coordination and error rows fold into one summary", () => {
  const messages = [
    ["exec", "result"], ["send_message", "sent"], ["exec", "Error: failed"],
    ["exec", "result"], ["exec", "Process exited with code 1"], ["followup_task", "A useful reply"],
  ].map(([tool_name, tool_output], id) => ({ id: String(id), kind: "tool", tool_name, tool_output, input_tokens: 100, output_tokens: 10 }));
  const [group] = compactTranscriptItems(messages);
  assert.deepEqual(group.messages, messages);
  assert.equal(coordinationGroupSummary(group), "Tools ×6 · 2 errors · 600 in · 60 out");
  assert.equal(compactTranscriptItems(messages.slice(0, 2)).length, 1);
  const pending = ["first", "second"].map((id) => ({ id, kind: "tool", tool_name: "exec", tool_output: "running" }));
  const failed = [{ ...pending[0], tool_output: "Error: failed" }, pending[1]];
  assert.equal(compactTranscriptItems(pending)[0].id, compactTranscriptItems(failed)[0].id, "result classification must not reset expansion");
});

test("eight exec errors and results from the second screenshot become one row before Agent prose", () => {
  const calls = Array.from({ length: 8 }, (_, index) => ({
    id: `example-${index}`, kind: "tool", tool_name: "exec",
    tool_output: index === 3 ? "result" : "Error: failed",
  }));
  const prose = { id: "agent", role: "assistant", markdown: "Next response" };
  const items = compactTranscriptItems([...calls, prose]);
  assert.equal(items.length, 2);
  assert.equal(coordinationGroupSummary(items[0]), "exec ×8 · 7 errors · tokens —");
  assert.deepEqual(items[0].messages, calls);
  assert.equal(items[1].message, prose);
});

test("token metrics distinguish missing, zero, partial and invalid recorded usage", () => {
  assert.equal(toolRunTokens([{}, { input_tokens: null, output_tokens: "9" }, { input_tokens: true }]), null);
  assert.equal(transcriptTokenSummary([]), "tokens —");
  assert.equal(transcriptTokenSummary([{ input_tokens: 0, output_tokens: 0 }], true), "0 in · 0 out · 0 total tokens");
  assert.equal(transcriptTokenSummary([{ input_tokens: 10, output_tokens: -1 }]), "10 in · — out");
  assert.equal(transcriptTokenSummary([{ input_tokens: NaN, output_tokens: Infinity }]), "tokens —");
  assert.equal(transcriptTokenSummary([{ input_tokens: Number.MAX_SAFE_INTEGER }, { input_tokens: 1 }]), "tokens —");
  assert.equal(conversationMetricsSummary({ available: false, messages: [{ input_tokens: 999 }] }), "");
  const transcript = { available: true, truncated: true, messages: [
    { role: "user" }, { role: "assistant", input_tokens: 1000, output_tokens: 200 },
    { kind: "tool", tool_name: "exec", tool_output: "Error: failed", input_tokens: 500, output_tokens: 50 },
  ] };
  assert.equal(conversationMetricsSummary(transcript), "Loaded totals (partial) · 2 messages · 1 tools · 1.5k in · 250 out · 1.8k total tokens · 1 errors");
});

test("coordination compaction stays inside Conversation and uses text-only DOM rendering", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const renderer = source.slice(source.indexOf("function renderToolCard"), source.indexOf("function flushPendingTranscriptRender"));
  assert.match(renderer, /compactTranscriptItems\(/);
  assert.match(renderer, /summary\.textContent = coordinationGroupSummary\(group\)/);
  assert.match(renderer, /\$\{summary\.textContent\}; \$\{group\.messages\.length\} calls and results/);
  assert.match(renderer, /linkifyInto\(pre, value\)/);
  assert.match(renderer, /state\.transcriptRequest === transcriptGeneration/);
  assert.match(renderer, /details\.isConnected/);
  assert.match(renderer, /details\.closest\("#conversation"\) === conversation/);
  assert.doesNotMatch(renderer, /innerHTML/);
  assert.doesNotMatch(source.slice(source.indexOf("function drawPane"), source.indexOf("function drawConversation")), /compactTranscriptItems\(/);
});

test("applyPanePatch returns a new line array for a matching revision", () => {
  const original = ["one", "old", "three"];
  const result = applyPanePatch(original, 4, {
    base_revision: 4,
    revision: 5,
    start_line: 1,
    delete_lines: 1,
    lines: ["new", "two"],
  });
  assert.equal(result.applied, true);
  assert.deepEqual(result.lines, ["one", "new", "two", "three"]);
  assert.deepEqual(original, ["one", "old", "three"]);
  assert.equal(result.revision, 5);
});

test("applyPanePatch rejects stale revisions and invalid ranges", () => {
  const lines = ["one"];
  assert.equal(applyPanePatch(lines, 3, {
    base_revision: 2, revision: 4, start_line: 0, delete_lines: 1, lines: [],
  }).applied, false);
  assert.equal(applyPanePatch(lines, 3, {
    base_revision: 3, revision: 4, start_line: 2, delete_lines: 0, lines: [],
  }).applied, false);
});

test("utf8ByteLength enforces the prompt cap in bytes rather than characters", () => {
  assert.equal(utf8ByteLength("hello"), 5);
  assert.equal(utf8ByteLength("🙂"), 4);
  assert.equal(utf8ByteLength("a".repeat(MAX_MESSAGE_BYTES)), MAX_MESSAGE_BYTES);
  assert.equal(messageFitsByteLimit("a".repeat(MAX_MESSAGE_BYTES)), true);
  assert.equal(messageFitsByteLimit("🙂".repeat(MAX_MESSAGE_BYTES / 4)), true);
  assert.equal(messageFitsByteLimit("🙂".repeat(MAX_MESSAGE_BYTES / 4 + 1)), false);
});

test("image selection enforces portable formats, counts, and byte limits", () => {
  const png = { name: "screen.png", type: "image/png", size: 1024 };
  const jpeg = { name: "photo.jpg", type: "image/jpeg", size: 2048 };
  assert.deepEqual(validateImageSelection([png, jpeg]).files, [png, jpeg]);
  assert.match(validateImageSelection([{ type: "image/webp", size: 20 }]).error, /PNG or JPEG/);
  assert.match(validateImageSelection([{ type: "image/png", size: MAX_IMAGE_BYTES + 1 }]).error, /4 MiB/);
  assert.match(validateImageSelection(
    Array.from({ length: MAX_IMAGE_ATTACHMENTS + 1 }, () => png),
  ).error, /at most 4/);
  assert.match(validateImageSelection([
    { type: "image/png", size: MAX_IMAGE_BYTES },
  ], [
    { file: { type: "image/jpeg", size: MAX_TOTAL_IMAGE_BYTES - MAX_IMAGE_BYTES + 1 } },
  ]).error, /12 MiB/);
});

test("image attachments retain their captured pane and encode bytes without corruption", () => {
  assert.equal(attachmentDeliveryTarget("midnight~%7", "max~%2"), "midnight~%7");
  assert.equal(attachmentDeliveryTarget(null, "max~%2"), "max~%2");
  assert.equal(attachmentDeliveryTarget(null, null), null);
  const first = `pane:midnight:pane-v1-${"a".repeat(64)}`;
  const replacement = `pane:midnight:pane-v1-${"b".repeat(64)}`;
  assert.equal(attachmentSelectionMatches("midnight~%7", first, "midnight~%7", first), true);
  assert.equal(attachmentSelectionMatches("midnight~%7", first, "max~%2", replacement), false);
  assert.equal(attachmentSelectionMatches("midnight~%7", first, "midnight~%7", replacement), false);
  assert.equal(attachmentSelectionMatches(
    "midnight~%7", "ephemeral:midnight~%7", "midnight~%7", "ephemeral:midnight~%7",
  ), false);
  assert.equal(arrayBufferToBase64(Uint8Array.from([0, 1, 2, 253, 254, 255]).buffer), "AAEC/f7/");
});

test("a completed image send removes only its immutable attachment snapshot", () => {
  const first = { file: { name: "first.png" } };
  const addedLater = { file: { name: "later.png" } };
  assert.deepEqual(remainingAttachmentsAfterDelivery([first, addedLater], [first]), [addedLater]);
  assert.deepEqual(remainingAttachmentsAfterDelivery([addedLater], [first]), [addedLater]);
});

test("clipboard images work through both files and ClipboardItem APIs", () => {
  const png = { type: "image/png", size: 10 };
  assert.deepEqual(imageFilesFromTransfer({ files: [png] }), [png]);
  assert.deepEqual(imageFilesFromTransfer({
    files: [],
    items: [{ kind: "file", type: "image/jpeg", getAsFile: () => png }],
  }), [png]);
  assert.deepEqual(imageFilesFromTransfer({
    items: [{ kind: "string", type: "text/plain", getAsFile: () => png }],
  }), []);
});

test("composer exposes paste/drop/file image attachments with compact removable previews", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const markup = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  assert.match(markup, /id="image-input"[^>]+accept="image\/png,image\/jpeg"[^>]+multiple/);
  assert.match(markup, /id="attachment-tray"/);
  assert.match(source, /addEventListener\("paste"/);
  assert.match(source, /addEventListener\("drop"/);
  assert.match(source, /attachmentDeliveryTarget\(state\.attachmentPaneId, paneId\)/);
  assert.match(source, /const attachments = messageOverride === null \? \[\.\.\.state\.attachments\] : \[\]/);
  assert.match(source, /if \(state\.composerSending\) \{\s*toast\("Wait for the current message to finish sending"\)/s);
  assert.match(source, /removeDeliveredAttachments\(attachments\)/);
  assert.match(source, /\/image-messages/);
  assert.match(css, /\.attachment-preview/);
  assert.match(css, /\.attachment-remove/);
});

test("browser branding uses the Midnight atmux logo asset", () => {
  const markup = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  assert.match(markup, /rel="icon"[^>]+href="\/atmux-logo\.jpg"/);
  assert.match(markup, /class="brand-logo"[^>]+src="\/atmux-logo\.jpg"/);
  assert.match(css, /\.brand-logo/);
  assert.match(markup, /class="brand-wordmark">atmux<\/span>/);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.brand-wordmark, \.brand small, \.counts \{ display: none; \}/s);
});

test("conversation rows stay full-width and left-anchored when the rail changes", () => {
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  assert.match(css, /\.message-card \{[^}]*width: 100%;[^}]*max-width: none;[^}]*margin: 0 0 8px;/s);
  assert.match(css, /\.message-card\.user \{[^}]*margin-inline: 0;/s);
  assert.match(css, /\.tool-card \{[^}]*width: 100%;[^}]*max-width: none;[^}]*margin: 0 0 6px;/s);
  assert.match(css, /\.conversation \{[^}]*scrollbar-gutter: stable;[^}]*overflow-anchor: none;/s);
  assert.doesNotMatch(css, /calc\(\(100% - 980px\)/);
  assert.doesNotMatch(css, /\.message-card\.user \{[^}]*max-width: 94%/s);
});

test("mobile controls stay compact and horizontally reachable so the pane gets the viewport", () => {
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  const html = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(css, /\.composer-actions \{[^}]*min-width: 0;[^}]*flex-wrap: wrap;/s);
  assert.match(css, /body \{[^}]*height: var\(--app-height, 100dvh\);/s);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.agent-view \{[^}]*grid-template-rows: auto minmax\(96px, 1fr\) auto;/s);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.agent-head \{[^}]*display: grid;[^}]*grid-template-columns: 30px minmax\(0, 1fr\) auto;/s);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.agent-head p, \.agent-meta, \.launch-command, \.model-control, \.actions \{[^}]*display: none !important;/s);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.quick-actions-open \{[^}]*display: inline-flex;/s);
  assert.match(css, /\.agent-head \.model-control, \.agent-head \.actions \{[^}]*display: none !important;/s);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.composer-actions \{[^}]*width: 100%;[^}]*flex-wrap: nowrap;[^}]*overflow-x: auto;/s);
  assert.match(css, /\.composer textarea \{[^}]*font-size: 16px;[^}]*resize: none;/s);
  assert.match(css, /html \{ overflow: hidden; overscroll-behavior: none; \}/);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*body \{[^}]*position: fixed;[^}]*height: var\(--app-height, 100dvh\);/s);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*body\.has-selection \.topbar \{ display: none; \}/s);
  assert.doesNotMatch(css, /composer-focused/);
  // #health-alert carries [hidden] whenever the fleet is healthy, and
  // `display: none` drops it out of the body grid. Without explicit rows the
  // workspace auto-flows into the second `auto` track and gets content height
  // instead of the 1fr remainder, so the landing ended partway down the screen
  // with dead background beneath it. Pin the rows.
  assert.match(css, /\.topbar \{ grid-row: 1;/);
  assert.match(css, /\.health-alert \{ grid-row: 2;/);
  assert.match(css, /\.workspace \{ grid-row: 3;/);
  // The workspace owns that 1fr row and .detail is height:100% of it, so
  // restating the whole app height on a selection just overflowed the body by
  // the health banner's height.
  assert.doesNotMatch(css, /body\.has-selection \.workspace[^{]*\{[^}]*height: var\(--app-height/s);
  // The rail is the bottom-most mobile surface under `viewport-fit=cover`.
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.rail \{[^}]*padding: 10px max\(8px, env\(safe-area-inset-right\)\) calc\(10px \+ env\(safe-area-inset-bottom\)\) max\(8px, env\(safe-area-inset-left\)\);/s);
  assert.match(html, /content="width=device-width, initial-scale=1, viewport-fit=cover, interactive-widget=resizes-content"/);
  assert.match(html, /id="quick-actions-dialog"/);
  assert.match(html, /id="quick-agent-model"/);
  assert.match(html, /id="quick-compact"/);
  assert.doesNotMatch(html, /id="compact"/);
  assert.doesNotMatch(source, /pinMobileDocument/);
  assert.doesNotMatch(source, /classList\.toggle\("composer-focused"/);
  assert.doesNotMatch(source, /messageInput\.addEventListener\("focus", syncMobileViewport/);
});

test("the mobile app box tracks the layout viewport so the iOS keyboard cannot strand it", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  // These rules are about what the code does, so the prose explaining why is
  // stripped before matching.
  const code = source.replace(/^[ \t]*\/\/.*$/gm, "");
  const sync = code.match(/function syncMobileViewport\(\) \{[\s\S]*?\n  \}/);
  assert.ok(sync, "syncMobileViewport must exist");

  // `body` is `position: fixed` on mobile, so it is laid out against the layout
  // viewport. iOS shrinks only the visual viewport for the keyboard and offsets
  // it by `visualViewport.offsetTop` to reveal the focused field, so sizing the
  // app box from `visualViewport.height` measured one viewport while WebKit
  // scrolled the other: the composer ended up pinned to the top of the screen
  // above dead space, with the transcript pushed off screen.
  assert.match(sync[0], /const height = window\.innerHeight;/);
  assert.doesNotMatch(sync[0], /visualViewport/);

  // Recovery observes a settled viewport but must not size/transform the app
  // from it. The focus/keyboard/zoom guards and event flow are exercised in
  // mobile-viewport.test.mjs.
  assert.match(code, /installMobileViewportRecovery\(\{\s*window, document, isMobile: mobileViewportActive, syncViewport: syncMobileViewport/);
  assert.doesNotMatch(code, /style\.transform/);
  assert.doesNotMatch(css, /translateY\(/);

  // The app box must still be driven by a real measurement, not left to `dvh`,
  // because Android Chrome resizes the layout viewport for its keyboard.
  assert.match(sync[0], /setProperty\("--app-height", `\$\{Math\.floor\(height\)\}px`\)/);
  assert.match(sync[0], /removeProperty\("--app-height"\)/);
  assert.match(code, /window\.addEventListener\("resize", syncMobileViewport/);
  assert.match(code, /window\.addEventListener\("orientationchange", syncMobileViewport/);

  // WebKit reveals only the focused node, so the row of send/attach controls
  // below the textarea asks to be cleared as well.
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.composer textarea \{[^}]*scroll-margin-bottom: 52px;/s);
});

/// Where the app lands on screen once the software keyboard is up.
///
/// `body` is `position: fixed`, so the app box always starts at the top of the
/// layout viewport regardless of the height script gives it, while the band the
/// user can actually see is the visual viewport: `[offsetTop, offsetTop +
/// visualHeight]`. Everything the bug is about falls out of comparing those two.
function keyboardGeometry({ visualHeight, offsetTop, appHeight, composerHeight }) {
  const bandTop = offsetTop;
  const bandBottom = offsetTop + visualHeight;
  const composerTop = appHeight - composerHeight;
  return {
    transcriptVisible: Math.max(0, Math.min(composerTop, bandBottom) - bandTop),
    composerFullyVisible: composerTop >= bandTop && appHeight <= bandBottom,
    deadSpace: Math.max(0, bandBottom - Math.max(appHeight, bandTop)),
  };
}

test("sizing the app to the visual viewport strands it above the iOS keyboard", () => {
  const LAYOUT = 844;      // iPhone layout viewport; iOS never shrinks this.
  const KEYBOARD = 336;
  const COMPOSER = 122;
  const visualHeight = LAYOUT - KEYBOARD;

  // WebKit picks its reveal offset from where the composer sits *before* script
  // reacts to the keyboard, so it scrolls against the full-height layout.
  const offsetTop = LAYOUT - visualHeight;
  assert.equal(offsetTop, KEYBOARD);

  // The reverted behaviour: --app-height = visualViewport.height. The app box
  // shrinks against the layout viewport's top edge while the visible band has
  // already moved down, so the two barely overlap.
  const shrunk = keyboardGeometry({
    visualHeight, offsetTop, appHeight: visualHeight, composerHeight: COMPOSER,
  });
  assert.equal(shrunk.deadSpace, 336);       // a blank strip as tall as the keyboard
  assert.equal(shrunk.transcriptVisible, 50); // nothing left to read

  // Measuring the layout viewport instead keeps the app box and WebKit's reveal
  // scroll in one coordinate space: the composer lands flush against the
  // keyboard and the rest of the band is transcript.
  const layout = keyboardGeometry({
    visualHeight, offsetTop, appHeight: LAYOUT, composerHeight: COMPOSER,
  });
  assert.equal(layout.deadSpace, 0);
  assert.equal(layout.transcriptVisible, visualHeight - COMPOSER);
  assert.ok(layout.composerFullyVisible);
  assert.ok(layout.transcriptVisible > shrunk.transcriptVisible * 7);
});

test("the same layout-viewport measurement holds when the keyboard resizes the layout viewport", () => {
  // Android Chrome honours interactive-widget=resizes-content: the layout
  // viewport itself shrinks and the visual viewport is never offset. So
  // window.innerHeight is the right measurement on both platforms.
  const COMPOSER = 122;
  const innerHeight = 844 - 336;
  const geometry = keyboardGeometry({
    visualHeight: innerHeight, offsetTop: 0, appHeight: innerHeight, composerHeight: COMPOSER,
  });
  assert.equal(geometry.deadSpace, 0);
  assert.ok(geometry.composerFullyVisible);
  assert.equal(geometry.transcriptVisible, innerHeight - COMPOSER);
});

test("mobile Back uses an in-app agent-menu history entry", () => {
  assert.deepEqual(appRoute("https://atmux.test/?session=tron~%25100"), {
    view: "session",
    id: "tron~%100",
  });
  assert.deepEqual(appRoute("https://atmux.test/?machine=midnight"), {
    view: "machine",
    id: "midnight",
  });
  assert.deepEqual(appRoute("https://atmux.test/?view=usage"), { view: "usage", id: null });
  assert.deepEqual(appRoute("https://atmux.test/"), { view: "menu", id: null });
  const menu = agentMenuUrl("https://atmux.test/?session=tron~%25100&pulseAccount=4");
  assert.equal(menu.pathname, "/");
  assert.equal(menu.searchParams.get("session"), null);
  assert.equal(menu.searchParams.get("pulseAccount"), "4");

  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /history\.replaceState\(appHistoryState\(\{ view: "menu"/);
  assert.match(source, /history\.pushState\(appHistoryState\(initialRoute\)/);
  assert.match(source, /window\.addEventListener\("popstate"/);
  assert.match(source, /selectSession\(route\.id, "none"\)/);
  assert.match(source, /current\.view === "menu" && route\.view !== "menu"/);
  assert.match(source, /function backToAgentMenu\(\)[\s\S]*selectSession\(null, "replace"\)/);
  assert.doesNotMatch(source.match(/function backToAgentMenu\(\)[\s\S]*?\n  \}/)?.[0] || "", /history\.back\(\)/);
  assert.match(source, /\$\("mobile-back"\)\.addEventListener\("click", backToAgentMenu\)/);
});

test("focused live panes forward only ordinary typing to the message composer", () => {
  assert.equal(paneTypingText({ key: "a" }), "a");
  assert.equal(paneTypingText({ key: "🙂" }), "🙂");
  assert.equal(paneTypingText({ key: " ", shiftKey: true }), " ");
  assert.equal(paneTypingText({ key: "Enter" }), "");
  assert.equal(paneTypingText({ key: "a", ctrlKey: true }), "");
  assert.equal(paneTypingText({ key: "a", metaKey: true }), "");
  assert.equal(paneTypingText({ key: "a", altKey: true }), "");
  assert.equal(paneTypingText({ key: "a", isComposing: true }), "");
});

test("special-key delivery binds one allowlisted action to machine and pane generation", () => {
  const instanceId = `pane-v1-${"a".repeat(64)}`;
  const session = {
    id: "midnight~%7", machine: "midnight", instance_id: instanceId,
  };
  for (const action of ["up", "down", "left", "right", "enter", "tmux_prefix_twice"]) {
    const delivery = paneSpecialKeyDelivery(session, action);
    assert.deepEqual(delivery, {
      paneId: "midnight~%7", machine: "midnight", instanceId, action,
    });
    assert.equal(Object.isFrozen(delivery), true);
  }
  assert.equal(paneSpecialKeyDelivery(session, "C-x; run-shell pwn"), null);
  assert.equal(paneSpecialKeyDelivery({ ...session, instance_id: "%7" }, "enter"), null);
  assert.equal(paneSpecialKeyDelivery({ ...session, machine: "tron" }, "enter"), null);
  assert.equal(paneSpecialKeyDelivery({ ...session, id: "midnight~%8" }, "enter")?.paneId, "midnight~%8");
});

function menuSession(choice) {
  return { id: "midnight~%7", machine: "midnight", instance_id: `pane-v1-${"a".repeat(64)}`, choice };
}
const FRUIT_MENU = {
  id: "0123456789abcdef",
  prompt: " ☐ Fruit\n\nWhich fruit should we use?",
  options: [
    { number: 1, label: "Apple", detail: "Crunchy red fruit" },
    { number: 2, label: "Banana" },
    { number: 3, label: "Type something.", text_entry: true },
  ],
  selected: 1,
  hint: "Enter to select · ↑/↓ to navigate · Esc to cancel",
};

test("an open menu becomes a card view with marks, the highlight, and text entry", () => {
  const view = pendingChoiceView(menuSession(FRUIT_MENU));
  assert.equal(view.id, FRUIT_MENU.id);
  assert.equal(view.prompt, FRUIT_MENU.prompt);
  assert.equal(view.cancellable, true);
  assert.deepEqual(view.options.map((option) => [option.mark, option.label, option.current, option.textEntry]), [
    ["1.", "Apple", false, false],
    ["2.", "Banana", true, false],
    ["3.", "Type something.", false, true],
  ]);
  assert.equal(view.options[0].detail, "Crunchy red fruit");
  const boxes = pendingChoiceView(menuSession({
    ...FRUIT_MENU,
    hint: "",
    options: [{ number: 1, label: "Red", checked: true }, { number: 2, label: "Blue", checked: false }, { label: "Next" }],
  }));
  assert.deepEqual(boxes.options.map((option) => option.mark), ["☑", "☐", ""]);
  assert.equal(boxes.cancellable, false);
});

test("a malformed menu is not drawn", () => {
  assert.equal(pendingChoiceView(menuSession(undefined)), null);
  assert.equal(pendingChoiceView(menuSession({ ...FRUIT_MENU, id: "<b>" })), null);
  assert.equal(pendingChoiceView(menuSession({ ...FRUIT_MENU, options: [FRUIT_MENU.options[0]] })), null);
  assert.equal(pendingChoiceView(menuSession({ ...FRUIT_MENU, options: [{ label: 1 }, { label: "x" }] })), null);
  assert.equal(pendingChoiceView(menuSession({ ...FRUIT_MENU, options: Array.from({ length: 25 }, () => ({ label: "x" })) })), null);
});

test("a menu answer is bound to the menu, the machine, and the pane generation", () => {
  const session = menuSession(FRUIT_MENU);
  const view = pendingChoiceView(session);
  const binding = { menu: FRUIT_MENU.id, machine: "midnight", instance_id: session.instance_id };
  assert.deepEqual(choiceAnswerRequest(session, view, 0), { paneId: "midnight~%7", body: { ...binding, option: 0 } });
  assert.deepEqual(choiceAnswerRequest(session, view, 2, "Durian"), { paneId: "midnight~%7", body: { ...binding, option: 2, text: "Durian" } });
  assert.deepEqual(choiceAnswerRequest(session, view, null), { paneId: "midnight~%7", body: binding });
  // Text only goes to the option that opens a text field, and it needs one.
  assert.equal(choiceAnswerRequest(session, view, 0, "Durian"), null);
  assert.equal(choiceAnswerRequest(session, view, 2), null);
  assert.equal(choiceAnswerRequest(session, view, null, "Durian"), null);
  assert.equal(choiceAnswerRequest(session, view, 9), null);
  assert.equal(choiceAnswerRequest({ ...session, instance_id: "%7" }, view, 0), null);
});

test("a typed menu answer stays on one bounded line", () => {
  assert.equal(choiceTextProblem("Durian"), null);
  assert.match(choiceTextProblem("  "), /Type an answer/);
  assert.match(choiceTextProblem("two\nlines"), /one line/);
  assert.match(choiceTextProblem("é".repeat(2049)), /4 KiB/);
});

test("message history moves through sent comments and restores the draft", () => {
  const history = ["first", "second"];
  assert.equal(moveMessageHistory(history, history.length, "up"), 1);
  assert.equal(moveMessageHistory(history, 1, "up"), 0);
  assert.equal(moveMessageHistory(history, 0, "up"), 0);
  assert.equal(moveMessageHistory(history, 0, "down"), 1);
  assert.equal(moveMessageHistory(history, 1, "down"), history.length);
  assert.equal(moveMessageHistory(history, history.length, "down"), null);
  assert.equal(moveMessageHistory([], 0, "up"), null);
});

test("history arrows work from single-line drafts and keep traversing recalled multiline messages", () => {
  const up = { key: "ArrowUp" };
  const down = { key: "ArrowDown" };
  assert.equal(messageHistoryDirection(up), "up");
  for (const position of [0, 4, 9]) {
    const input = { value: "one liner", selectionStart: position, selectionEnd: position };
    assert.equal(messageHistoryDirection(up, input), "up");
    assert.equal(messageHistoryDirection(down, input), "down");
  }
  const multiline = { value: "first\nmiddle\nlast", selectionStart: 8, selectionEnd: 8 };
  assert.equal(messageHistoryDirection(up, multiline), null);
  assert.equal(messageHistoryDirection(down, multiline), null);
  assert.equal(messageHistoryDirection(up, { ...multiline, selectionStart: 3, selectionEnd: 3 }), "up");
  assert.equal(messageHistoryDirection(down, { ...multiline, selectionStart: 14, selectionEnd: 14 }), "down");
  assert.equal(messageHistoryDirection(up, { ...multiline, browsing: true }), "up");
  assert.equal(messageHistoryDirection(down, { ...multiline, browsing: true }), "down");
  assert.equal(messageHistoryDirection(up, { ...multiline, fromPane: true }), "up");
});

test("history arrows do not intercept selections, modifier shortcuts, composition, or other keys", () => {
  for (const key of ["ArrowUp", "ArrowDown"]) {
    for (const modifier of ["ctrlKey", "metaKey", "altKey", "shiftKey", "isComposing"]) {
      assert.equal(messageHistoryDirection({ key, [modifier]: true }, { browsing: true }), null);
    }
    assert.equal(messageHistoryDirection({ key }, {
      value: "selected text", selectionStart: 0, selectionEnd: 8, browsing: true,
    }), null);
  }
  assert.equal(messageHistoryDirection({ key: "ArrowLeft" }), null);
  assert.equal(messageHistoryDirection({ key: "Enter" }), null);
  assert.equal(messageHistoryDirection(null), null);
});

test("live pane selections hold streaming redraws only for ranges touching the pane", () => {
  const pane = { contains: (node) => node === "pane-text" };
  assert.equal(selectionTouchesPane(pane, {
    isCollapsed: false, anchorNode: "pane-text", focusNode: "outside",
  }), true);
  assert.equal(selectionTouchesPane(pane, {
    isCollapsed: false, anchorNode: "outside", focusNode: "pane-text",
  }), true);
  assert.equal(selectionTouchesPane(pane, {
    isCollapsed: false, anchorNode: "outside", focusNode: "elsewhere",
  }), false);
  assert.equal(selectionTouchesPane(pane, {
    isCollapsed: true, anchorNode: "pane-text", focusNode: "pane-text",
  }), false);
});

test("filterDirectories narrows launch projects case-insensitively as the user types", () => {
  const directories = ["/work/atmux", "/work/mercury", "/work/Atlas"];
  assert.deepEqual(filterDirectories(directories, "at"), ["/work/atmux", "/work/Atlas"]);
  assert.deepEqual(filterDirectories(directories, "MERC"), ["/work/mercury"]);
  assert.deepEqual(filterDirectories(directories, ""), directories);
  assert.deepEqual(filterDirectories(null, "atmux"), []);
  const many = Array.from({ length: 2_000 }, (_, index) => `/work/project-${index}`);
  assert.deepEqual(
    filterDirectories(many, "", Number.MAX_SAFE_INTEGER),
    many.slice(0, MAX_LAUNCH_DIRECTORY_SUGGESTIONS),
  );
  assert.deepEqual(filterDirectories(many, "project-1999"), ["/work/project-1999"]);
  assert.deepEqual(filterDirectories(many, "project", 0), []);
  assert.equal(LAUNCH_DIRECTORY_SEARCH_DEBOUNCE_MS, 140);
});

test("launch directory candidates and rendered matches stay bounded", () => {
  const listed = Array.from(
    { length: MAX_LAUNCH_DIRECTORY_CANDIDATES + 1_000 },
    (_, index) => `/work/project-${index}`,
  );
  const available = availableLaunchDirectories(
    { id: "tron", directories: listed },
    { tron: ["/work/remembered"] },
  );
  assert.equal(available.length, MAX_LAUNCH_DIRECTORY_CANDIDATES);
  assert.equal(available[0], "/work/remembered");
  assert.equal(filterDirectories(available, "").length, MAX_LAUNCH_DIRECTORY_SUGGESTIONS);
});

test("launch dialog uses a bounded accessible Project combobox", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const markup = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  assert.doesNotMatch(markup, /launch-directory-filter/);
  assert.match(markup, /id="launch-directory" type="search" role="combobox"[^>]*aria-autocomplete="list"[^>]*aria-controls="launch-directory-suggestions"[^>]*aria-expanded="false"/);
  assert.doesNotMatch(markup, /<datalist|\slist="/);
  assert.match(markup, /id="launch-directory-suggestions"[^>]*role="listbox"[^>]*aria-label="Matching projects"/);
  assert.match(source, /setAttribute\("role", "option"\)/);
  assert.match(source, /setAttribute\("aria-activedescendant"/);
  assert.match(source, /addEventListener\("input", scheduleLaunchDirectorySearch\)/);
  assert.match(source, /\["ArrowDown", "ArrowUp"\]/);
  assert.match(source, /event\.key === "Enter"/);
  assert.match(source, /event\.key === "Escape"/);
  assert.match(source, /Math\.hypot\([^)]*\) >= 10/);
  assert.doesNotMatch(source, /pointerdown[\s\S]{0,240}selectLaunchDirectorySuggestion\(directory\)/);
  assert.match(source, /addEventListener\("mousedown", \(event\) => event\.preventDefault\(\)\)/);
  assert.match(source, /new AbortController\(\)/);
  assert.equal(isManualDirectory("/Users/ryan/work/plain"), true);
  assert.equal(isManualDirectory("~/work/plain"), true);
  assert.equal(isManualDirectory("plain/relative"), false);
  assert.match(source, /type an absolute folder within a configured project root/i);
  assert.match(markup, /id="launch-browse"[^>]*>Browse<\/button>/);
  assert.match(markup, /id="launch-browser"/);
  assert.match(markup, /id="launch-browser-new"[^>]*>New folder<\/button>/);
  assert.match(markup, /id="launch-browser-clone"[^>]*>Clone repo<\/button>/);
  assert.match(markup, /id="launch-browser-operation"[^>]*aria-labelledby=/);
  assert.match(source, /request\(endpoint\)/);
  assert.match(markup, /id="launch-sessions"/);
  assert.match(markup, /id="launch-session"/);
  assert.match(source, /\/api\/v1\/launch-sessions/);
  assert.match(source, /resume_session_id: duplicateFlow \? null : \(\$\("launch-session"\)\.value \|\| null\)/);
  assert.match(source, /\^saved-\[0-9a-f\]\{32\}\$/);
});

test("folder actions keep names component-safe and derive repository destinations", () => {
  assert.equal(validLaunchChildName("new project"), true);
  for (const invalid of ["", ".", "..", "../escape", "child/name", "child\\name", "-option", "line\nbreak"]) {
    assert.equal(validLaunchChildName(invalid), false, invalid);
  }
  assert.equal(repositoryDestinationName("https://example.test/team/atmux.git"), "atmux");
  assert.equal(repositoryDestinationName("ssh://git@example.test/team/project with spaces.git"), "project with spaces");
  assert.equal(repositoryDestinationName("git@example.test:team/repo.git"), "repo");
  assert.equal(repositoryDestinationName("https://example.test/team/-option.git"), "");
});

test("saved conversation launch requires an explicit, sanitized confirmation", () => {
  assert.equal(
    savedSessionPreview("  Continue\n\tthe\u0000 work  "),
    "Continue the work",
  );
  assert.equal(savedSessionPreview("\n\t"), "Previous conversation");
  assert.equal(savedSessionPreview("x".repeat(200)).length, 160);
  assert.equal(savedSessionConfirmation({
    machineId: "tron",
    machineLabel: "Tron",
    profileLabel: "Max",
    directory: "/workspace/exact folder",
    harness: "claude",
    preview: "Fix this\nnext",
  }), [
    "Resume this saved conversation?",
    "",
    "Machine: Tron (tron)",
    "Profile: Max",
    "Folder: /workspace/exact folder",
    "Agent: claude",
    "Preview: Fix this next",
  ].join("\n"));

  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /if \(body\.resume_session_id\) \{[\s\S]*window\.confirm\(savedSessionConfirmation/);
  assert.match(source, /if \(!confirmed\) return;[\s\S]*button\.disabled = true/);
});

test("launch folder selections are remembered per machine and safely encoded", () => {
  const parsed = rememberedLaunchDirectories(JSON.stringify({
    tron: ["/work/custom", "/work/custom", "relative", "/work/other"],
    max: ["/srv/project"],
    "bad id!": ["/secret"],
  }));
  assert.deepEqual(parsed, {
    tron: ["/work/custom", "/work/other"],
    max: ["/srv/project"],
  });
  const updated = rememberLaunchDirectory(parsed, "tron", "/work/new folder");
  assert.deepEqual(updated.tron, ["/work/new folder", "/work/custom", "/work/other"]);
  assert.deepEqual(parsed.tron, ["/work/custom", "/work/other"], "helper does not mutate stored input");
  assert.deepEqual(
    availableLaunchDirectories(
      { id: "tron", directories: ["/work/discovered", "/work/custom"] },
      updated,
    ),
    ["/work/new folder", "/work/custom", "/work/other", "/work/discovered"],
  );
  assert.equal(
    launchDirectoryBrowsePath("tron", "/work/new folder"),
    "/api/v1/launch-directories?machine=tron&path=%2Fwork%2Fnew+folder",
  );
  assert.equal(launchDirectoryBrowsePath("tron", null), "/api/v1/launch-directories?machine=tron");
  assert.equal(launchDirectoryBrowsePath("bad id!", "/work"), null);
  assert.equal(launchDirectoryBrowsePath("tron", "relative"), null);
});

test("conversation Markdown recognizes prose, tables, and expandable fenced code", () => {
  const blocks = markdownBlocks([
    "## Result",
    "",
    "| File | State |",
    "| --- | --- |",
    "| app.js | fixed |",
    "",
    "```js",
    "const answer = 42;",
    "```",
  ].join("\n"));
  assert.deepEqual(blocks.map((block) => block.type), ["heading", "table", "code"]);
  assert.equal(blocks[2].language, "js");
  assert.equal(blocks[2].text, "const answer = 42;");
});

test("conversation Markdown bounds nested blockquote parsing", () => {
  const blocks = markdownBlocks(`${"> ".repeat(32)}bounded`);
  let current = blocks[0];
  let depth = 0;
  while (current?.type === "quote") {
    depth += 1;
    current = current.children[0];
  }
  assert.equal(depth, 5);
  assert.equal(current.type, "paragraph");
});

test("an unavailable transcript clears prior messages and its validator", () => {
  const current = {
    available: true,
    source: "codex",
    messages: [{ id: "old", role: "user", markdown: "private old session" }],
    truncated: false,
    error: null,
  };
  const next = reduceTranscript(current, {
    available: false,
    source: "codex",
    content_hash: "",
    changed: false,
    truncated: false,
    messages: [],
  });
  assert.equal(next.hash, "");
  assert.equal(next.transcript.available, false);
  assert.deepEqual(next.transcript.messages, []);
});

test("an unchanged transcript preserves its prior truncation state", () => {
  const current = {
    available: true,
    source: "claude",
    messages: [{ id: "current", role: "assistant", markdown: "answer" }],
    truncated: true,
    error: null,
  };
  const next = reduceTranscript(current, {
    available: true,
    source: "claude",
    content_hash: "same",
    changed: false,
    truncated: false,
  });
  assert.equal(next.hash, "same");
  assert.equal(next.transcript.truncated, true);
  assert.deepEqual(next.transcript.messages, current.messages);
});

test("the owner's mapping note survives unavailable and unchanged reads, bounded", () => {
  const current = { available: false, source: "claude", messages: [], truncated: false, error: null, note: "" };
  const starting = reduceTranscript(current, {
    available: false, source: "claude", content_hash: "", changed: false, truncated: false, messages: [],
    note: "Claude has not finished starting.",
  });
  assert.equal(starting.transcript.note, "Claude has not finished starting.");
  const resuming = reduceTranscript(starting.transcript, {
    available: true, source: "claude", content_hash: "h", changed: true, truncated: false,
    messages: [{ id: "m", role: "assistant", kind: "message", markdown: "hi" }],
    note: "Showing the conversation it was launched to resume.",
  });
  assert.equal(resuming.transcript.note, "Showing the conversation it was launched to resume.");
  const unchanged = reduceTranscript(resuming.transcript, { available: true, source: "claude", content_hash: "h", changed: false });
  assert.equal(unchanged.transcript.note, "");
  assert.equal(reduceTranscript(current, { available: false, note: "x".repeat(5000) }).transcript.note.length, 400);
  assert.equal(reduceTranscript(current, { available: false, note: { html: "<b>" } }).transcript.note, "");
});

test("a compaction renders as one collapsed box labelled with its trigger and token counts", () => {
  assert.equal(
    compactionSummaryLabel({ kind: "compaction", markdown: "This session is being continued…", compaction: { trigger: "manual", pre_tokens: 245549, post_tokens: 11832 } }),
    "Conversation compacted \u00b7 manual \u00b7 246k \u2192 11.8k tokens \u00b7 summary",
  );
  assert.equal(compactionSummaryLabel({ kind: "compaction", markdown: "", compaction: {} }), "Conversation compacted");
  assert.equal(
    compactionSummaryLabel({ kind: "compaction", compaction: { trigger: "<script>", pre_tokens: -1, post_tokens: "9" } }),
    "Conversation compacted",
  );
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const renderer = source.slice(source.indexOf("function renderCompactionCard"), source.indexOf("function renderToolGroup"));
  assert.match(renderer, /document\.createElement\("details"\)/);
  assert.doesNotMatch(renderer, /details\.open = true/);
  assert.doesNotMatch(renderer, /innerHTML/);
  assert.match(source, /details\.tool-card\[open\], details\.compaction-card\[open\]/);
});

test("Raw pane asks its owner for a window that fits the view, within fixed bounds", () => {
  assert.deepEqual(rawPaneGrid({ width: 1200, height: 760, charWidth: 7.8, lineHeight: 18.85 }), { cols: 153, rows: 40 });
  assert.deepEqual(rawPaneGrid({ width: 300, height: 200, charWidth: 7.8, lineHeight: 18.85 }), { cols: 60, rows: 16 });
  assert.deepEqual(rawPaneGrid({ width: 9000, height: 9000, charWidth: 7.8, lineHeight: 18.85 }), { cols: 300, rows: 150 });
  assert.equal(rawPaneGrid({ width: 0, height: 700, charWidth: 7.8, lineHeight: 18 }), null);
  assert.equal(rawPaneGrid({ width: 900, height: 700, charWidth: Number.NaN, lineHeight: 18 }), null);
  assert.equal(rawPaneGrid(), null);
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const fit = source.slice(source.indexOf("async function fitRawPane"), source.indexOf("function drawPane"));
  assert.match(fit, /\/size`, \{/);
  assert.match(fit, /body: JSON\.stringify\(\{ cols: grid\.cols, rows: grid\.rows \}\)/);
  assert.match(fit, /state\.viewMode !== "raw"/);
});

test("conversation items distinguish compact tool calls from chat messages", () => {
  assert.equal(transcriptItemKind({ role: "assistant", kind: "message" }), "message");
  assert.equal(transcriptItemKind({ role: "tool", kind: "tool" }), "tool");
  assert.equal(transcriptItemKind({ role: "tool" }), "tool");
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /details\.className = "tool-card"/);
  assert.match(source, /linkifyInto\(pre, value\)/);
  assert.doesNotMatch(source, /tool_(?:input|output).*innerHTML/);
});

test("left rail controls expose encoded per-session deletion and persistent collapse", () => {
  assert.equal(sessionDeletePath("midnight~%7"), "/api/v1/sessions/midnight~%257");
  const app = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const html = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  assert.match(app, /deleteButton\.addEventListener\("click", \(\) => openKillDialog\(id\)\)/);
  assert.match(app, /state\.pendingKillId = id/);
  assert.match(app, /writeLocalStorage\("atmux\.rail-collapsed"/);
  assert.match(html, /id="rail-toggle"[^>]+aria-controls="session-rail"/);
  assert.match(css, /body\.rail-collapsed \.workspace/);
  assert.match(css, /\.session-delete/);
});

test("push-to-talk keeps the pane selected when recording began", () => {
  assert.deepEqual(dictationDelivery("midnight~%7", "please", "review this"), {
    paneId: "midnight~%7",
    message: "please review this",
  });
  assert.equal(dictationDelivery(null, "", "review this"), null);
  assert.equal(dictationDelivery("midnight~%7", "draft", "  "), null);
  assert.equal(dictationPrefix("sending now", true, "sending now", "pane:a", "pane:a"), "");
  assert.equal(dictationPrefix("new draft", true, "sending now", "pane:a", "pane:a"), "new draft");
  assert.equal(
    dictationPrefix("sending now", true, "sending now", "pane:a", "pane:b"),
    "sending now",
    "equal text in another agent is still that agent's dictation prefix",
  );
  assert.equal(composerSubmissionMatches("midnight~%7", "midnight~%7", "review this", "review this"), true);
  assert.equal(composerSubmissionMatches("midnight~%8", "midnight~%7", "review this", "review this"), false);
  assert.equal(composerSubmissionMatches("midnight~%7", "midnight~%7", "new draft", "review this"), false);
  const clearedSubmission = {
    paneId: "midnight~%7",
    message: "review this",
    clearedRevision: 4,
  };
  assert.equal(composerSubmissionCanRestore("midnight~%7", "", 4, clearedSubmission), true);
  assert.equal(composerSubmissionCanRestore("midnight~%7", "new draft", 4, clearedSubmission), false);
  assert.equal(composerSubmissionCanRestore("midnight~%7", "", 5, clearedSubmission), false);
  assert.equal(composerSubmissionCanRestore("midnight~%8", "", 4, clearedSubmission), false);
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /sendComposerMessage\(delivery\.paneId, delivery\.message, \{[\s\S]*clearOnAccept: true,[\s\S]*targetIdentityKey: identityKey/);
  assert.match(source, /restoreComposerSubmission\(composerSubmission\)/);
});

test("push-to-talk restarts recognition while held and stops cleanly on release", () => {
  assert.equal(dictationEndAction(true, false, false), "restart");
  assert.equal(dictationEndAction(false, false, false), "finish");
  assert.equal(dictationEndAction(true, true, false), "finish");
  assert.equal(dictationEndAction(true, false, true), "finish");
  assert.equal(dictationErrorPolicy("no-speech"), "retry");
  assert.equal(dictationErrorPolicy("aborted"), "normal");
  assert.equal(dictationErrorPolicy("not-allowed"), "fail");
  assert.deepEqual([0, 1, 2, 3, 99].map(dictationRestartDelay), [250, 500, 1000, 2000, 2000]);
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  assert.match(source, /recognition\.continuous = true/);
  assert.match(source, /dictationEndAction\([\s\S]*=== "restart"\)[\s\S]*scheduleRestart\(generation\)/);
  assert.match(source, /window\.addEventListener\("blur", stopTalking\)/);
  assert.match(source, /queuedComposerMessages\.push\(\{[\s\S]*options: \{[\s\S]*clearOnAccept,[\s\S]*composerSubmission,[\s\S]*targetIdentityKey,[\s\S]*fromQueue:[^}]+\}[\s\S]*resolve,[\s\S]*\}\)/);
  assert.match(source, /state\.inFlightComposerText = message;/);
  assert.match(source, /Message exceeds the 64 KiB UTF-8 limit"\);\s*if \(options\.fromQueue === true\) drainQueuedComposerMessage\(\);/s);
  assert.match(css, /#talk \{[^}]*touch-action: none;/s);
});

test("agent Markdown links allow only HTTP and HTTPS and code highlighting preserves text", () => {
  assert.equal(safeLinkUrl("javascript:alert(1)"), null);
  assert.equal(safeLinkUrl("data:text/html,bad"), null);
  assert.equal(safeLinkUrl("/api/v1/sessions"), null);
  assert.equal(safeLinkUrl("https://example.com/docs"), "https://example.com/docs");
  const source = "const value = \"<script>\"; // harmless text";
  assert.equal(highlightCode(source).map((segment) => segment.text).join(""), source);
  const tokens = inlineTokens("[unsafe](javascript:alert(1)) and **strong**");
  assert.equal(tokens[0].type, "link");
  assert.equal(tokens.at(-1).type, "strong");
});

test("Files and Git routes encode pane ids and owner-issued relative paths", () => {
  const pane = "midnight~%12/# ?";
  const path = "src/東京 #1?.ts";
  assert.equal(
    paneFilesPath(pane, path),
    `/api/v1/panes/${encodeURIComponent(pane)}/files?path=${encodeURIComponent(path)}`,
  );
  assert.equal(paneFilesPath(pane, ""), `/api/v1/panes/${encodeURIComponent(pane)}/files?path=`);
  assert.equal(paneGitPath(pane), `/api/v1/panes/${encodeURIComponent(pane)}/git`);
  assert.equal(
    paneGitPath(pane, path),
    `/api/v1/panes/${encodeURIComponent(pane)}/git?path=${encodeURIComponent(path)}`,
  );
  for (const unsafe of ["/etc/passwd", "../secret", "src/../secret", "src\\secret", "bad\0name"]) {
    assert.equal(projectRelativePath(unsafe), null);
    assert.equal(paneFilesPath(pane, unsafe), null);
    assert.equal(paneGitPath(pane, unsafe), null);
  }
});

test("project browser classifies bounded file metadata and common source languages", () => {
  assert.equal(projectEntryKind({ kind: "directory" }), "directory");
  assert.equal(projectEntryKind({ type: "dir" }), "directory");
  assert.equal(projectEntryKind({ is_dir: false }), "file");
  assert.equal(projectEntryKind({ kind: "socket" }), null);
  assert.equal(sourceLanguage("src/main.rs"), "rust");
  assert.equal(sourceLanguage("web/app.mjs"), "javascript");
  assert.equal(sourceLanguage("Dockerfile"), "dockerfile");
  assert.equal(sourceLanguage("anything", "TypeScript<script>"), "typescriptscript");
  assert.equal(diffLineKind("+safe"), "added");
  assert.equal(diffLineKind("--- a/file"), "meta");
  assert.equal(diffLineKind("@@ -1 +1 @@"), "hunk");
  assert.equal(highlightCode("const value = '<img onerror=boom>';").map((part) => part.text).join(""), "const value = '<img onerror=boom>';" );
  assert.deepEqual(projectFilePreview({
    binary: true, content: "must not render", language: "text", size: 12, truncated: false,
  }, "image.bin"), {
    path: "image.bin", content: null, binary: true, size: 12, language: "text",
    contentHash: null, lineCount: null, truncated: false,
  });
});

test("file editing requires a complete UTF-8 preview with an owner revision hash", () => {
  const hash = "a".repeat(64);
  assert.equal(validContentHash(hash), true);
  assert.equal(validContentHash("A".repeat(64)), false);
  assert.equal(validContentHash("a".repeat(63)), false);
  const editable = projectFilePreview({
    kind: "file", content: "one\ntwo", content_hash: hash, line_count: 2,
    binary: false, truncated: false, size: 7,
  }, "src/main.rs");
  assert.equal(fileCanEdit(editable), true);
  assert.equal(editable.contentHash, hash);
  assert.equal(editable.lineCount, 2);
  assert.equal(fileCanEdit({ ...editable, truncated: true }), false);
  assert.equal(fileCanEdit({ ...editable, contentHash: null }), false);
  assert.equal(fileEditHasUnsavedWork({ editing: true, file: editable, editDraft: editable.content }), false);
  assert.equal(fileEditHasUnsavedWork({ editing: true, file: editable, editDraft: `${editable.content}!` }), true);
  assert.equal(fileEditHasUnsavedWork({ editing: true, file: editable, editDraft: editable.content, conflict: true }), true);
});

test("a delayed save advances the base hash without erasing newer typing", () => {
  const saved = { path: "src/main.rs", content: "sent", contentHash: "b".repeat(64) };
  assert.deepEqual(reconcileSavedFileDraft("sent", "sent", saved), {
    file: saved, editDraft: "sent", editing: false,
  });
  assert.deepEqual(reconcileSavedFileDraft("sent", "sent\nnewer", saved), {
    file: saved, editDraft: "sent\nnewer", editing: true,
  });
});

test("line-range references are bounded, labelled, fenced, and preserve the whole composer draft", () => {
  let selection = nextFileLineSelection(null, 2);
  assert.deepEqual(selection, { anchor: 2, start: 2, end: 2 });
  selection = nextFileLineSelection(selection, 4);
  assert.deepEqual(selection, { anchor: 2, start: 2, end: 4 });
  selection = nextFileLineSelection(selection, 7);
  assert.deepEqual(selection, { anchor: 7, start: 7, end: 7 });
  selection = nextFileLineSelection(selection, 3, true);
  assert.deepEqual(selection, { anchor: 7, start: 3, end: 7 });

  const block = fileReferenceBlock("src/app.js", "javascript", "zero\none\ntwo\nthree", { start: 2, end: 3 });
  assert.equal(block, "Selected `src/app.js:2-3`:\n\n```javascript\none\ntwo\n```");
  const inserted = insertComposerReference("before after", 6, block);
  assert.equal(inserted.value, `before\n\n${block}\n\n after`);
  assert.ok(inserted.value.includes("before"));
  assert.ok(inserted.value.includes(" after"));

  const oversized = Array.from({ length: MAX_FILE_REFERENCE_LINES + 50 }, (_, index) => `${index} ${"x".repeat(MAX_FILE_REFERENCE_CHARS)}`).join("\n");
  const bounded = fileReferenceBlock("huge.txt", "text", oversized, { start: 1, end: MAX_FILE_REFERENCE_LINES + 50 });
  assert.match(bounded, /huge\.txt:1-200 of 250/);
  assert.match(bounded, /selection truncated by atmux/);
  assert.ok(bounded.length < MAX_FILE_REFERENCE_CHARS + 200);
});

test("file reader preferences default by viewport and persist only bounded choices", () => {
  assert.deepEqual(fileReaderPreferences(null, true), { wrap: true, size: "small" });
  assert.deepEqual(fileReaderPreferences(null, false), { wrap: false, size: "medium" });
  assert.deepEqual(fileReaderPreferences('{"wrap":false,"size":"large"}', true), {
    wrap: false,
    size: "large",
  });
  assert.deepEqual(fileReaderPreferences({ wrap: true, size: "huge" }, false), {
    wrap: true,
    size: "medium",
  });
  assert.deepEqual(fileReaderPreferences("not json", true), { wrap: true, size: "small" });
  assert.equal(
    fileReaderPreferenceJson({ wrap: true, size: "small", ignored: "value" }),
    '{"wrap":true,"size":"small"}',
  );
  assert.deepEqual(
    loadFileReaderPreferences(() => { throw new DOMException("denied", "SecurityError"); }, true),
    { wrap: true, size: "small" },
  );
  assert.deepEqual(
    loadFileReaderPreferences(() => '{"wrap":true,"size":"large"}', false),
    { wrap: true, size: "large" },
  );
});

test("Files and Git are accessible lazy tabs with text-only source rendering", () => {
  const html = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  for (const [id, controls] of [["conversation-view", "conversation"], ["raw-view", "pane"], ["files-view", "files-panel"], ["git-view", "git-panel"]]) {
    assert.match(html, new RegExp(`id="${id}"[^>]+role="tab"[^>]+aria-controls="${controls}"`));
  }
  assert.match(source, /if \(revealFiles\)[\s\S]+loadFilesDirectory/);
  assert.match(source, /if \(revealGit\)[\s\S]+loadGitSummary/);
  assert.match(source, /state\.filesController\?\.abort\(\)/);
  assert.match(source, /generation !== state\.filesRequest \|\| state\.selected !== paneId/);
  assert.match(source, /generation !== state\.gitRequest \|\| state\.selected !== paneId/);
  assert.match(source, /state\.projectView = null/);
  assert.match(source, /function resetProjectView\(\)[\s\S]+filesPanel\.hidden = true;[\s\S]+gitPanel\.hidden = true;/);
  assert.match(source, /function selectMachine[\s\S]+resetProjectView\(\)/);
  assert.match(source, /function selectPulse[\s\S]+resetProjectView\(\)/);
  assert.match(source, /state\.projectView\.files\.loading = false/);
  assert.match(source, /state\.projectView\.git\.diffLoading = false/);
  assert.match(source, /available: data\?\.available === true/);
  assert.match(source, /method: "PUT"[\s\S]+expected_hash: snapshot\.expectedHash/s);
  assert.match(source, /error\?\.status === 409/);
  assert.match(source, /files\.conflict \|\| !dirty/);
  assert.match(source, /if \(!files\.conflict\) files\.saveError = null/);
  assert.match(source, /reconcileSavedFileDraft\(snapshot\.content, files\.editDraft, saved\)/);
  assert.match(source, /Discard this draft and reload the latest file from disk\?/);
  assert.match(source, /function setViewMode[\s\S]+confirmDiscardFileEdit/s);
  assert.match(source, /function selectSession[\s\S]+confirmDiscardFileEdit/s);
  assert.match(source, /function selectMachine[\s\S]+confirmDiscardFileEdit/s);
  assert.match(source, /function selectPulse[\s\S]+confirmDiscardFileEdit/s);
  assert.match(source, /renderBreadcrumbs[\s\S]+confirmDiscardFileEdit\(files\)/s);
  assert.match(source, /window\.addEventListener\("beforeunload"[\s\S]+fileEditHasUnsavedWork/s);
  assert.match(source, /function connectPane\(resetProject = true\)[\s\S]+if \(resetProject\) resetProjectView\(\)/s);
  assert.match(source, /const invalidatePreview = files\.conflict \|\| files\.saving \|\| files\.reloading/);
  assert.match(source, /Back already exposed the existing Agents entry[\s\S]+history\.pushState\(appHistoryState\(appRoute\(url\)\), "", url\)/s);
  assert.match(source, /input\.focus\(\{ preventScroll: true \}\)/);
  assert.match(source, /function renderAgentBranch/);
  assert.match(source, /state\.projectView !== view \|\| view\.paneId !== paneId/);
  assert.match(source, /token\.textContent = segment\.text/);
  assert.match(source, /writeLocalStorage\([\s\S]*FILE_READER_STORAGE_KEY/);
  assert.match(source, /editor\.wrap = state\.fileReaderPreferences\.wrap \? "soft" : "off"/);
  assert.doesNotMatch(source, /\.innerHTML\s*=/);
  assert.match(css, /\.project-panel \{[^}]*min-height: 0;[^}]*overflow: hidden;[^}]*overscroll-behavior: contain;/s);
  assert.match(css, /\.code-viewer \{[^}]*overflow: auto;[^}]*overscroll-behavior: contain;[^}]*overflow-anchor: none;/s);
  assert.match(css, /\.view-switch \{[^}]*overflow-x: auto;/s);
  assert.match(css, /\.code-viewer\.file-wrap \.code-line-content \{[^}]*white-space: pre-wrap;[^}]*overflow-wrap: anywhere;/s);
  assert.match(css, /\.code-viewer\.file-wrap \.file-editor \{[^}]*white-space: pre-wrap;[^}]*overflow-x: hidden;/s);
  assert.match(css, /\.code-viewer\.file-size-small \{[^}]*--file-font-size: 10\.5px;/s);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.code-viewer\.file-size-small \{ --file-editor-font-size: 16px; \}[\s\S]*\.code-viewer\.file-size-medium \{ --file-editor-font-size: 17px; \}[\s\S]*\.code-viewer\.file-size-large \{ --file-editor-font-size: 19px; \}/s);
  assert.doesNotMatch(css, /\.file-editor[^}]*\{[^}]*transform\s*:/s);
});

test("conversation rendering never assigns agent content through innerHTML", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.doesNotMatch(source, /\.innerHTML\s*=/);
  assert.match(source, /body\.append\(markdownFragment\(message\.markdown\)\)/);
  assert.match(source, /details\.className = "code-block"/);
  assert.match(source, /details\.className = "tool-card"/);
});

test("Pulse requests require an explicit positive account and keep it in the route boundary", () => {
  assert.equal(pulseAccountId("42"), 42);
  assert.equal(pulseAccountId("0"), null);
  assert.equal(pulseAccountId("1/../2"), null);
  assert.equal(pulseAccountId(Number.MAX_SAFE_INTEGER + 1), null);
  assert.equal(
    pulseAccountPath(42, "usage", { profile: "Claude / Max", cursor: "100", limit: 100 }),
    "/api/v1/pulse/accounts/42/usage?profile=Claude+%2F+Max&cursor=100&limit=100",
  );
  assert.equal(pulseAccountPath(42, "../../sessions"), null);
  assert.equal(pulseAccountPath(42, "usage", { arbitrary_sql: "DROP", limit: 100 }), "/api/v1/pulse/accounts/42/usage?limit=100");
assert.equal(
  pulseProfileVisibilityPath(42, "../../../other account"),
  "/api/v1/pulse/accounts/42/profiles/..%2F..%2F..%2Fother%20account/visibility",
);
assert.equal(
  pulseProfileSettingsPath(42, "Claude / Max"),
  "/api/v1/pulse/accounts/42/profiles/Claude%20%2F%20Max/settings",
);
assert.equal(pulseProfileSettingsPath(0, "claude"), null);
assert.equal(pulseForcePollPath(42), "/api/v1/pulse/accounts/42/poll");
  assert.equal(pulseAlertActionPath(42, 7, "acknowledge"), "/api/v1/pulse/accounts/42/alerts/7/acknowledge");
  assert.equal(pulseAlertActionPath(42, 7, "delete"), null);
  assert.equal(pulseSubscriptionPath(42, 9), "/api/v1/pulse/accounts/42/alert-subscriptions/9");
  assert.equal(pulseIngestTokenPath(42), "/api/v1/pulse/accounts/42/ingest-tokens");
  assert.equal(pulseIngestTokenPath(42, 9), "/api/v1/pulse/accounts/42/ingest-tokens/9");
  assert.equal(pulseIngestTokenPath(42, "../9"), null);
  assert.equal(pulsePricingPath(42, "claude-3.5"), "/api/v1/pulse/accounts/42/pricing/claude-3.5");
  assert.equal(pulsePricingPath(42, "../other"), null);
});

test("Pulse refresh and pagination are bounded and stale account responses are rejected", () => {
  assert.deepEqual([0, 1, 2, 3, 20].map(pulseRefreshDelay), [60_000, 120_000, 240_000, 300_000, 300_000]);
  assert.equal(pulseCanFollowCursor("100", 1), true);
  assert.equal(pulseCanFollowCursor("400", 4), false);
  assert.equal(pulseCanFollowCursor("", 1), false);
  assert.equal(pulseRequestStillCurrent(41, 41, 8, 8), true);
  assert.equal(pulseRequestStillCurrent(41, 42, 8, 8), false);
  assert.equal(pulseRequestStillCurrent(41, 41, 8, 9), false);
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /setTimeout\(\(\) => \{ void refreshPulse\(\); \}, pulseRefreshDelay\(state\.pulseFailures\)\)/);
  assert.doesNotMatch(source, /setInterval\([^\n]*refreshPulse/);
  assert.match(source, /JSON\.stringify\(\{ profile: profile\.name \}\)/);
  assert.match(source, /Collect this account now[\s\S]*JSON\.stringify\(\{\}\)/);
});

test("Pulse invalidations are account scoped, monotonic, and reconnect safe", () => {
  assert.equal(pulseEventsPath(42), "/api/v1/pulse/accounts/42/events");
  assert.equal(pulseEventsPath("../42"), null);
  assert.equal(pulseRevisionId("18446744073709551615"), "18446744073709551615");
  assert.equal(pulseRevisionId("18446744073709551616"), null);
  assert.equal(pulseRevisionId("01"), null);
  assert.equal(pulseRevisionId("1".repeat(1000)), null);
  assert.equal(pulseInvalidationAction(null, "7", false), "refresh");
  assert.equal(pulseInvalidationAction("7", "7", false), "ignore");
  assert.equal(pulseInvalidationAction("7", "6", false), "ignore");
  assert.equal(pulseInvalidationAction("7", "11", false), "refresh");
  assert.equal(pulseInvalidationAction("11", "11", true), "refresh", "reconnect initial event is authoritative");
  assert.equal(pulseInvalidationAction("11", "x", true), "invalid");
  assert.deepEqual([0, 1, 2, 5, 50].map(pulseReconnectDelay), [1_000, 2_000, 4_000, 30_000, 30_000]);
});

test("Pulse stream lifecycle closes on account switch and while hidden", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /function stopPulseEvents\(\)[\s\S]*state\.pulseSource\?\.close\(\)[\s\S]*clearTimeout\(state\.pulseReconnectTimer\)/);
  assert.match(source, /function setPulseAccount\(value\)[\s\S]*stopPulseEvents\(\)[\s\S]*connectPulseEvents\(\)/);
  assert.match(source, /visibilitychange[\s\S]*document\.hidden[\s\S]*stopPulseEvents\(\)[\s\S]*loadPulseAccounts\(true\)/);
  assert.match(source, /source\.onerror[\s\S]*source\.close\(\)[\s\S]*pulseReconnectDelay\(state\.pulseEventFailures\)/);
  assert.match(source, /pulseInvalidationTimer[\s\S]*PULSE_INVALIDATION_DEBOUNCE_MS/);
  assert.doesNotMatch(source, /setInterval\([^\n]*connectPulseEvents/);
});

test("Pulse UI discovers accounts and opens the familiar dashboard without numeric ID entry", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const html = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  const accounts = pulseAccounts([
    { id: 4, identity: "ryanmurf@gmail.com", display_name: "Ryan" },
    { id: 7, identity: "work@example.test", display_name: null },
  ]);
  assert.deepEqual(accounts.map((account) => account.id), [4, 7]);
  assert.equal(pulseAccountLabel(accounts[0]), "Ryan");
  assert.equal(pulseAccountLabel(accounts[1]), "work@example.test");
  assert.equal(preferredPulseAccount(accounts, 7, 4), 7);
  assert.equal(preferredPulseAccount(accounts, 99, 4), 4);
  assert.equal(preferredPulseAccount(accounts, null, null), 4);
  assert.deepEqual(pulseAccounts([{ id: 4, identity: "" }]), []);
  assert.match(source, /function pulseNode[\s\S]*document\.createElement\(tag\)/);
  assert.match(source, /\$\("pulse-content"\)[\s\S]*replaceChildren|content\.replaceChildren\(renderer\(\)\)/);
  assert.doesNotMatch(source, /\.innerHTML\s*=|insertAdjacentHTML/);
  assert.match(source, /pulseRequestStillCurrent\(account, state\.pulseAccount, generation, state\.pulseGeneration\)/);
  assert.match(html, /<select id="pulse-account"[^>]+disabled>/);
  assert.doesNotMatch(html, /Account ID|inputmode="numeric"/);
  assert.match(html, /id="pulse-account-form"/);
  assert.match(html, /data-pulse-tab="dashboard"[^>]+>Dashboard</);
  assert.match(html, /id="pulse-mobile-back"/);
  assert.match(source, /request\("\/api\/v1\/pulse\/accounts"\)/);
  assert.match(source, /function renderPulseDashboard\(\)[\s\S]*renderPulseOverview\(\)[\s\S]*renderPulseReports\(\)[\s\S]*renderPulseAlerts\(\)/);
  assert.match(source, /No Pulse account is configured on this server/);
  assert.match(source, /Copy the \$\{issued\.machine\} token now\. It cannot be shown again\./);
  assert.match(source, /navigator\.clipboard\.writeText\(issued\.token\)/);
  assert.match(source, /state\.pulseIssuedToken = null/);
  assert.match(source, /item\.scope === "override"[\s\S]*pulsePricingPath\(state\.pulseAccount, rule\.key\)[\s\S]*method: "DELETE"/);
  assert.match(css, /\.pulse-view \{[^}]*min-width: 0;[^}]*overflow: auto;[^}]*contain: layout paint;/s);
  assert.match(css, /\.pulse-token-copy \{[^}]*minmax\(0, 1fr\)/s);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.pulse-view \{[^}]*width: 100%;[^}]*min-width: 0;/s);
  assert.match(css, /\.pulse-offline/);
  assert.match(source, /No visible profiles or quota snapshots are available/);
});

test("Pulse mutations capture account-scoped paths and mobile reply submit remains reachable", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  assert.match(source, /async function mutatePulse\(path[\s\S]*const account = state\.pulseAccount;[\s\S]*await request\(path, options\)/);
  assert.match(source, /replyForm\.addEventListener\("submit"/);
  assert.match(source, /pulseAlertActionPath\(state\.pulseAccount, event\.id, "reply"\)/);
  assert.match(source, /reply\.maxLength = Number\(state\.pulseData\.limits\?\.max_alert_reply_bytes\) \|\| 2_048/);
  assert.match(source, /monthly_budget_usd: budget\.value === "" \? null : Number\(budget\.value\)/);
  assert.match(source, /filter\(\(item\) => isMachineControllable\(machineOf\(item\)\)\)/);
  assert.match(source, /const needed = alertType\.value !== "auth_failure"/);
  assert.match(source, /paneOption\.disabled = !deliveryCapabilities\.pane \|\| !needed/);
  assert.match(source, /Channel delivery requires a live negotiated client capability/);
  assert.match(css, /\.pulse-alert-actions > button, \.pulse-reply-form input, \.pulse-reply-form button \{ min-height: 44px; \}/);
  assert.match(css, /@media \(max-width: 720px\)[\s\S]*\.pulse-profile-actions \{[^}]*width: 100%;[^}]*flex-direction: column;/s);
});

test("launch picker groups profiles by agent and applies project-local defaults", () => {
  const profiles = [
    { id: "profile-0", harness: "codex", name: "Default" },
    { id: "profile-1", harness: "claude", name: "Focused" },
    { id: "profile-2", harness: "claude", name: "Default" },
  ];
  assert.deepEqual(harnessesForProfiles(profiles), ["codex", "claude"]);
  assert.deepEqual(profilesForHarness(profiles, "CLAUDE").map((profile) => profile.id), ["profile-1", "profile-2"]);
  const directory = "/Users/ryan/IdeaProjects/nes-spring/spring-ws";
  const preferences = projectPreference({
    project_preferences: {
      [directory]: { session_name: "spring-ws-review", harness: "claude", profile: "Focused" },
    },
  }, directory);
  assert.equal(preferences.harness, "claude");
  assert.equal(suggestedSessionName(directory, preferences), "spring-ws-review");
  assert.equal(projectLabel(directory), "nes-spring / spring-ws");
  assert.equal(suggestedSessionName(directory), "spring-ws");
});

test("duplicate launch reuses exact owner profile and mode IDs with a fresh tmux name", () => {
  const options = {
    machines: [{
      id: "max", label: "Max", online: true, directories: ["/workspace/atmux"],
      project_preferences: {},
      profiles: [{
        id: "profile-codex-max", name: "codex-max", harness: "codex",
        modes: [
          { id: "terra-high", model: "gpt-5.6-terra", effort: "high", service_tier: null },
          { id: "sol-fast", model: "gpt-5.6-sol", effort: "xhigh", service_tier: "fast" },
        ],
      }],
    }],
  };
  const running = {
    id: "max~%7", machine: "max", name: "kernel", agent: "codex",
    profile: "codex-max", path: "/workspace/atmux",
  };
  const duplicate = duplicateLaunchSelection(options, running, {
    pane_id: "max~%7", current_mode: "sol-fast", current: "gpt-5.6-sol", effort: "xhigh",
  }, [running, { ...running, id: "max~%8", name: "kernel-copy" }]);
  assert.deepEqual(duplicate, {
    machineId: "max",
    directory: "/workspace/atmux",
    harness: "codex",
    profileId: "profile-codex-max",
    modeId: "sol-fast",
    memoryMaxBytes: null,
    name: "kernel-copy-2",
  });
  assert.equal(launchMachines({ directories: ["/one"], profiles: [] })[0].id, "local");
  assert.equal(duplicateSessionName({ ...running, name: "x".repeat(100) }, []), `${"x".repeat(95)}-copy`);
});

test("memory launch choices parse Default, presets, and bounded whole-GiB custom values", () => {
  const GiB = 1024 ** 3;
  const memory = {
    supported: true,
    default_bytes: 16 * GiB,
    override_max_bytes: 24 * GiB,
    presets_bytes: [8 * GiB, 16 * GiB, 24 * GiB, 32 * GiB, 0, "bad"],
    note: "next relaunch",
  };
  assert.deepEqual(memoryLimitChoices(memory), {
    advertised: true,
    supported: true,
    defaultBytes: 16 * GiB,
    ceiling: 24 * GiB,
    presets: [8 * GiB, 16 * GiB, 24 * GiB],
    note: "next relaunch",
  });
  assert.equal(parseMemoryLimitSelection(memory, "", ""), null);
  assert.equal(parseMemoryLimitSelection(memory, String(8 * GiB), ""), 8 * GiB);
  assert.equal(parseMemoryLimitSelection(memory, "custom", "12"), 12 * GiB);
  assert.throws(() => parseMemoryLimitSelection(memory, "custom", "1.5"), /whole number/);
  assert.throws(() => parseMemoryLimitSelection(memory, "custom", "25"), /at most 24 GiB/);
  assert.throws(() => parseMemoryLimitSelection(memory, String(20 * GiB), ""), /owner-approved/);
  assert.equal(formatMemoryLimit(16 * GiB), "16 GiB");
  assert.deepEqual(memoryLimitChoices(null), {
    advertised: false,
    supported: false,
    defaultBytes: null,
    ceiling: null,
    presets: [],
    note: "Memory limit is owner managed; this owner does not advertise override support.",
  });
  assert.equal(defaultMemoryLimitLabel(null), "Default (owner managed)");
  assert.equal(defaultMemoryLimitLabel(memory), "Default (16 GiB)");
});

test("duplicate preserves an exact owner-allowed cap and rejects stale capability", () => {
  const GiB = 1024 ** 3;
  const session = {
    id: "max~%4", machine: "max", name: "worker", agent: "codex",
    profile: "Default", path: "/workspace", memory_max_bytes: 20 * GiB,
  };
  const machine = {
    id: "max", label: "Max", online: true, directories: [session.path],
    profiles: [{ id: "profile-0", name: "Default", harness: "codex", modes: [] }],
    memory: {
      supported: true, default_bytes: 16 * GiB, override_max_bytes: 24 * GiB,
      presets_bytes: [16 * GiB, 24 * GiB],
    },
  };
  assert.equal(
    duplicateLaunchSelection({ machines: [machine] }, session, null).memoryMaxBytes,
    20 * GiB,
  );
  assert.throws(
    () => duplicateLaunchSelection({ machines: [{ ...machine, memory: null }] }, session, null),
    /no longer allowed/,
  );
  assert.throws(
    () => duplicateLaunchSelection({ machines: [{ ...machine, memory: { ...machine.memory, override_max_bytes: 18 * GiB } }] }, session, null),
    /no longer allowed/,
  );
});

test("duplicate launch refuses stale profile or ambiguous model settings", () => {
  const session = {
    id: "midnight~%5", machine: "midnight", name: "planner", agent: "claude",
    profile: "max", path: "/Users/ryan/IdeaProjects/atmux",
  };
  const machine = {
    id: "midnight", label: "Midnight", online: true, directories: [session.path],
    profiles: [{
      id: "profile-max", name: "max", harness: "claude",
      modes: [{ id: "sonnet", model: "claude-sonnet-4-6" }, { id: "opus", model: "claude-opus-5" }],
    }],
  };
  assert.throws(
    () => duplicateLaunchSelection({ machines: [machine] }, session, null),
    /exact model, effort, or fast mode/,
  );
  assert.throws(
    () => duplicateLaunchSelection({ machines: [{ ...machine, profiles: [] }] }, session, null),
    /Profile max is no longer configured/,
  );
  assert.throws(
    () => duplicateLaunchSelection({ machines: [{ ...machine, online: false }] }, session, null),
    /Midnight is offline/,
  );
  const snapshot = duplicateSourceSnapshot(session);
  assert.equal(duplicateSourceMatches(snapshot, { ...session }), true);
  for (const changed of [
    { path: "/different" },
    { machine: "max" },
    { agent: "codex" },
    { profile: "Default" },
    { id: "midnight~%6" },
  ]) {
    assert.equal(duplicateSourceMatches(snapshot, { ...session, ...changed }), false);
  }
  assert.equal(duplicateSourceMatches(snapshot, null), false);
});

test("duplicate dialog fails closed across live model, stale request, and resume boundaries", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.doesNotMatch(source, /capabilitiesRequest[\s\S]{0,300}\.catch\(/);
  assert.match(source, /const generation = \+\+state\.launchDialogGeneration/);
  assert.match(source, /generation !== state\.launchDialogGeneration/);
  assert.match(source, /state\.sessions\.get\(sourceSnapshot\.id\)/);
  assert.match(source, /duplicateSourceMatches\(sourceSnapshot, liveDuplicateSession\)/);
  assert.match(source, /if \(state\.launchFlow === "duplicate"\) \{\s*clearLaunchSessions\(\);\s*return;/s);
  assert.match(source, /resume_session_id: duplicateFlow \? null : \(\$\("launch-session"\)\.value \|\| null\)/);
  assert.match(source, /launch-dialog"\)\.addEventListener\("close"[\s\S]*invalidateLaunchDialog\(false\)/);
});

test("resume from summary is offered only for a duplicate of a readable, visible local pane", () => {
  const claude = { id: "midnight~%5", machine: "midnight", pane_id: "%5", agent: "claude" };
  const limited = ["Claude usage limit reached. Your limit will reset at 4pm."];
  assert.deepEqual(
    duplicateSummaryState(claude, limited, claude.id, "midnight"),
    { available: true, checked: true },
  );
  // A quiet pane still offers the handover; it just does not assume it.
  assert.deepEqual(
    duplicateSummaryState(claude, ["> ready"], claude.id, "midnight"),
    { available: true, checked: false },
  );
  // Another pane's visible output must never pre-check this duplicate.
  assert.deepEqual(
    duplicateSummaryState(claude, limited, "midnight~%9", "midnight"),
    { available: true, checked: false },
  );
  // A federated pane cannot be summarized within one launch request.
  assert.deepEqual(
    duplicateSummaryState(claude, limited, claude.id, "home"),
    { available: false, checked: false },
  );
  assert.deepEqual(
    duplicateSummaryState({ ...claude, agent: "other" }, limited, claude.id, "midnight"),
    { available: false, checked: false },
  );
  assert.deepEqual(duplicateSummaryState(null, limited, null), { available: false, checked: false });
  assert.equal(
    duplicateSummaryState({ ...claude, agent: "codex" }, ["error: rate limit exceeded"], claude.id, "midnight").checked,
    true,
  );
  // Real Codex 0.153.4 and Claude Code 2.1.261 exhaustion notices.
  assert.equal(
    duplicateSummaryState(
      { ...claude, agent: "codex" },
      ["■ You've hit your usage limit. Visit https://chatgpt.com/codex/settings/usage to purchase more credits."],
      claude.id,
      "midnight",
    ).checked,
    true,
  );
  assert.equal(
    duplicateSummaryState(claude, ["You've hit your limit — resets at 8pm."], claude.id, "midnight").checked,
    true,
  );

  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /summarize_pane_id: duplicateFlow && \$\("launch-summary-resume"\)\.checked/);
  assert.match(source, /state\.launchSummarySourceId = view\.available \? String\(sourceSession\.pane_id \|\| ""\) : null/);
  assert.match(source, /if \(body\.summarize_pane_id\) button\.textContent = "Summarizing previous session…"/);
  assert.match(source, /launch-machine"\)\.addEventListener\("change", \(\) => \{\s*\/\/[\s\S]*applyDuplicateSummary\(null\)/);
});

test("session labels prioritize the folder and suppress an unhelpful Default profile", () => {
  const defaultClaude = {
    agent: "claude",
    profile: "Default",
    path: "/home/ryan/Documents/properties/104-blue-mountain/solar",
  };
  assert.equal(sessionFolderLabel(defaultClaude), "104-blue-mountain / solar");
  assert.equal(sessionProfileLabel(defaultClaude), "");
  assert.equal(sessionProfileLabel({ ...defaultClaude, profile: "claude-max" }), "claude-max");
  assert.equal(sessionFolderLabel({ path: "" }), "");

  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /node\.sub\.textContent = \[folder, profile, session\.status, session\.agent\]/);
  assert.match(source, /\$\("agent-meta"\)\.textContent = \[\s*folder, profile,/);
  assert.match(source, /\$\("agent-meta"\)\.title = selected\.path/);
});

test("launch picker keeps agent and profile selectors visible for a single choice", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /launch-harness-row"\)\.hidden = harnesses\.length === 0/);
  assert.match(source, /launch-profile-row"\)\.hidden = profiles\.length === 0/);
});

test("session rendering preserves nodes and protocol faults avoid EventSource error events", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.doesNotMatch(source, /sessionList\.replaceChildren/);
  assert.match(source, /addEventListener\("protocol\.error"/);
  assert.doesNotMatch(source, /addEventListener\("error"/);
});

test("agent details expose the safe tmux launch descriptor beside the session name", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const markup = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  assert.match(source, /selected\.launch_command \|\| selected\.command/);
  assert.match(source, /tmux launch: \$\{launchCommand\}/);
  assert.match(markup, /id="agent-launch"/);
});

test("Actions groups fixed special keys and Compact outside the composer", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const markup = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  assert.match(markup, /id="tmux-prefix-twice"/);
  assert.match(markup, /id="quick-actions-open"/);
  assert.match(markup, /id="quick-duplicate"[^>]*>Duplicate agent</);
  assert.match(markup, /id="quick-compact"/);
  assert.doesNotMatch(markup, /id="compact"/);
  assert.match(source, /input-keys/);
  assert.doesNotMatch(
    source.match(/async function drainPaneSpecialKeyQueue\(\)[\s\S]*?\n  \}/)?.[0] || "",
    /special-keys/,
  );
  assert.match(source, /MAX_QUEUED_PANE_KEYS = 16/);
  assert.match(source, /MAX_PANE_KEY_STATUSES = 64/);
  assert.match(source, /\[400, 404, 422\]\.includes\(error\.status\)/);
  assert.match(source, /sendPaneSpecialKey\("tmux_prefix_twice", "Ctrl\+B twice"\)/);
  for (const action of ["up", "down", "left", "right", "enter"]) {
    assert.match(markup, new RegExp(`data-pane-key="${action}"`));
  }
  assert.match(markup, /data-pane-key="enter"[^>]*aria-label="Send blank Enter"/);
  assert.match(source, /document\.querySelectorAll\("\[data-pane-key\]"\)/);
  assert.match(source, /compactSelectedAgent/);
  assert.match(source, /text: "\/compact"/);
  assert.match(source, /duplicateLaunchSelection\([\s\S]*\[\.\.\.state\.sessions\.values\(\)\]/);
});

test("composer Send has a dedicated tap handler and stays disabled while sending or relaunching", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const markup = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  assert.match(markup, /<button id="send" class="primary" type="button">Send<\/button>/);
  assert.match(source, /\$\("send"\)\.addEventListener\("click", \(\) => \{ void sendComposerMessage\(\); \}\);/);
  assert.match(source, /\$\("send"\)\.disabled = !controllable \|\| state\.composerSending \|\| resuming\s*\|\| \(state\.attachments\.length > 0 && !attachmentsMatchCurrentSelection\(\)\);/);
  assert.match(source, /state\.composerSending = true;/);
});

test("composer Enter sends while Ctrl or Command Enter inserts a newline", () => {
  assert.equal(composerEnterAction({ key: "Enter" }), "send");
  assert.equal(composerEnterAction({ key: "Enter", ctrlKey: true }), "newline");
  assert.equal(composerEnterAction({ key: "Enter", metaKey: true }), "newline");
  assert.equal(composerEnterAction({ key: "Enter", shiftKey: true }), "newline");
  assert.equal(composerEnterAction({ key: "Enter", isComposing: true }), null);
  assert.equal(composerEnterAction({ key: "Enter", altKey: true }), null);
  assert.equal(composerEnterAction({ key: "ArrowUp" }), null);
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /action === "send"/);
  assert.match(source, /input\.setRangeText\("\\n", start, end, "end"\)/);
});

test("parseCompositeId splits machine~pane without mangling bare tmux identifiers", () => {
  assert.deepEqual(parseCompositeId("local~%3"), { machine: "local", pane: "%3" });
  assert.deepEqual(parseCompositeId("gpu-box~release-review"), { machine: "gpu-box", pane: "release-review" });
  // Bare pane ids and names round-trip untouched, so old links keep working.
  assert.deepEqual(parseCompositeId("%3"), { machine: null, pane: "%3" });
  assert.deepEqual(parseCompositeId("release-review"), { machine: null, pane: "release-review" });
  assert.deepEqual(parseCompositeId("~leading"), { machine: null, pane: "~leading" });
  assert.deepEqual(parseCompositeId("trailing~"), { machine: null, pane: "trailing~" });
  assert.deepEqual(parseCompositeId(undefined), { machine: null, pane: null });
});

test("sessionMachineId prefers the explicit field and falls back to the composite id", () => {
  assert.equal(sessionMachineId({ id: "gpu-box~%1", machine: "gpu-box" }), "gpu-box");
  assert.equal(sessionMachineId({ id: "gpu-box~%1" }), "gpu-box");
  // A pre-federation payload lands under the coordinator named by the overview.
  assert.equal(sessionMachineId({ id: "%1" }, "tron"), "tron");
  // Older callers without overview context retain their compatibility default.
  assert.equal(sessionMachineId({ id: "%1" }), "local");
});

test("preferredLaunchMachineId skips online owners that cannot actually launch", () => {
  const profile = { id: "profile-default", name: "Default", harness: "codex" };
  const machines = [
    machine("home", "Home", true, { directories: [], profiles: [] }),
    machine("midnight", "Midnight", true, { directories: ["/work/midnight"], profiles: [profile] }),
    machine("max", "Max", false, { directories: ["/work/max"], profiles: [profile] }),
  ];
  assert.equal(preferredLaunchMachineId(machines, "midnight", null), "midnight");
  assert.equal(
    preferredLaunchMachineId(machines, "home", null),
    "midnight",
    "an online but unconfigured contextual machine is not a launch target",
  );
  assert.equal(
    preferredLaunchMachineId(machines, null, { id: "midnight~%7" }),
    "midnight",
  );
  assert.equal(
    preferredLaunchMachineId(machines, null, { id: "max~%9", machine: "max" }),
    "midnight",
    "an offline contextual machine falls back to the first launch-capable target",
  );
  assert.equal(preferredLaunchMachineId(machines, null, null), "midnight");
  assert.equal(
    preferredLaunchMachineId([
      machines[0],
      machine("max", "Max", true, { directories: ["/work/max"], profiles: [profile] }),
      machine("tron", "Tron", true, { directories: ["/work/tron"], profiles: [profile] }),
    ], null, { id: "%9" }, "tron"),
    "tron",
    "a bare hydrated pane uses the overview's local owner instead of a hardcoded local id",
  );
  assert.equal(isLaunchCapableMachine(machines[0]), false);
  assert.equal(isLaunchCapableMachine(machines[1]), true);
  assert.equal(
    isLaunchCapableMachine(machine("profiles-only", "Profiles", true, { directories: [], profiles: [profile] })),
    false,
  );
  assert.equal(
    isLaunchCapableMachine(machine("folders-only", "Folders", true, { directories: ["/work"], profiles: [] })),
    false,
  );
  assert.equal(preferredLaunchMachineId([machines[0], machines[2]], null, null), null);
  assert.equal(preferredLaunchMachineId([], null, null), null);
});

test("groupSessionsByMachine keeps the server's machine order and sorts within a group", () => {
  const machines = [machine("local", "This machine", true), machine("gpu-box", "GPU box", true), machine("mini", "Mini", false)];
  const groups = groupSessionsByMachine([
    federated("gpu-box", "%2", "working", "trainer"),
    federated("local", "%9", "working", "zeta"),
    federated("gpu-box", "%1", "waiting", "evaluator"),
    federated("local", "%8", "waiting", "alpha"),
  ], machines);

  assert.deepEqual(groups.map((group) => group.machine.id), ["local", "gpu-box", "mini"]);
  // Names, rather than volatile status, define the click-target order.
  assert.deepEqual(groups[0].sessions.map((s) => s.name), ["alpha", "zeta"]);
  assert.deepEqual(groups[1].sessions.map((s) => s.name), ["evaluator", "trainer"]);
  // An offline machine still renders its (empty) group.
  assert.deepEqual(groups[2].sessions, []);
});

test("groupSessionsByMachine tolerates sessions from a machine the overview omitted", () => {
  const groups = groupSessionsByMachine([federated("ghost", "%1", "working")], [machine("local", "This machine", true)]);
  assert.deepEqual(groups.map((group) => group.machine.id), ["local", "ghost"]);
  assert.equal(groups[1].sessions.length, 1);
});

test("groupSessionsByMachine keeps a single-machine dashboard identical to before", () => {
  const sessions = [federated("local", "%2", "working", "b"), federated("local", "%1", "waiting", "a")];
  const groups = groupSessionsByMachine(sessions, [machine("local", "This machine", true)]);
  assert.equal(groups.length, 1);
  assert.deepEqual(groups[0].sessions, sortSessions(sessions));
});

test("groupSessionsByMachine assigns legacy bare panes to the overview's local owner", () => {
  const localOwner = { ...machine("tron", "Tron", true), kind: "local" };
  const groups = groupSessionsByMachine([session("%1", "waiting", "legacy")], [localOwner]);
  assert.deepEqual(groups.map((group) => group.machine.id), ["tron"]);
  assert.deepEqual(groups[0].sessions.map((item) => item.id), ["%1"]);
});

test("machineStatusLabel reports counts when online and last-seen when offline", () => {
  const now = 1_700_000_000_000;
  assert.equal(machineStatusLabel(machine("gpu-box", "GPU box", true, { sessions: 2 }), now), "2 agents");
  assert.equal(machineStatusLabel(machine("gpu-box", "GPU box", true, { sessions: 1 }), now), "1 agent");
  assert.equal(
    machineStatusLabel(machine("local", "This machine", true, { sessions: 0, health: "tmux unavailable" }), now),
    "0 agents · tmux unavailable",
  );
  assert.equal(
    machineStatusLabel(machine("mini", "Mini", false, { last_seen_ms: now - 185_000, health: "connection refused" }), now),
    "Offline · last seen 3m ago · connection refused",
  );
  // A machine that was never reachable has no last-seen time to report.
  assert.equal(machineStatusLabel(machine("mini", "Mini", false, { health: "connecting" }), now), "Offline · connecting");
  assert.equal(machineStatusLabel(null, now), "");
});

test("GPU formatting exposes every available bounded device counter without inventing zeros", () => {
  const gpu = {
    id: "0000:03:00.0",
    name: "Radeon RX 7900 XTX",
    vendor: "AMD",
    pci_bus_id: "0000:03:00.0",
    utilization_percent: 42,
    memory_used_bytes: 8 * 1024 ** 3,
    memory_total_bytes: 24 * 1024 ** 3,
    memory_shared: false,
    memory_pressure_percent: 33,
    temperature_celsius: 61.5,
    power_draw_watts: 202.4,
    power_limit_watts: 355,
    graphics_clock_mhz: 2450,
    memory_clock_mhz: 1250,
    video_clock_mhz: 930,
    fan_percent: 48,
    fan_speed_rpm: 1380,
    thermal_state: "nominal",
    performance_state: "high",
    driver_version: "amdgpu",
    runtime_version: "ROCm 7",
    compute_capability: "gfx1100",
    core_count: 96,
    unavailable: ["junction temperature"],
  };
  assert.equal(gpuSummary(gpu), "Radeon RX 7900 XTX · 42% · 8.0 GiB / 24 GiB · 142.7°F");
  assert.deepEqual(gpuDetailLines(gpu), [
    "Identity · AMD · 0000:03:00.0",
    "Memory · VRAM 8.0 GiB / 24 GiB · pressure 33%",
    "Power / thermal · power 202.4 W · limit 355 W · 142.7°F · thermal nominal",
    "Clocks · graphics 2450 MHz · memory 1250 MHz · video 930 MHz",
    "Cooling / performance · fan 48% · 1380 RPM · state high",
    "Driver / compute · driver amdgpu · runtime ROCm 7 · compute gfx1100 · 96 cores",
    "Unavailable · junction temperature",
  ]);
  assert.deepEqual(gpuDiagnosticLines([
    { source: "nvidia-smi", message: "not installed" },
    { source: "", message: "" },
  ]), ["nvidia-smi · not installed"]);
  assert.equal(gpuSummary({ name: "Apple GPU", memory_shared: true }), "Apple GPU");
  assert.deepEqual(gpuDetailLines({ name: "Apple GPU", memory_shared: true }), ["Memory · shared memory"]);
  assert.equal(gpuSummary({ name: "Intel GPU", memory_total_bytes: 8 * 1024 ** 3 }), "Intel GPU · — / 8.0 GiB");
});

test("formatRelativeTime degrades gracefully across scales and bad input", () => {
  const now = 1_700_000_000_000;
  assert.equal(formatRelativeTime(now - 5_000, now), "5s ago");
  assert.equal(formatRelativeTime(now - 90_000, now), "1m ago");
  assert.equal(formatRelativeTime(now - 7_200_000, now), "2h ago");
  assert.equal(formatRelativeTime(now - 172_800_000, now), "2d ago");
  // Clock skew must not produce a negative age.
  assert.equal(formatRelativeTime(now + 10_000, now), "0s ago");
  assert.equal(formatRelativeTime(undefined, now), "");
  assert.equal(formatRelativeTime(now, undefined), "");
});

test("the conversation summary heading says when the digest was written, never that it is refreshing", () => {
  const written = new Date(2026, 9, 11, 8, 41).getTime();
  const sameDay = new Date(2026, 9, 11, 17, 5).getTime();
  const nextWeek = new Date(2026, 9, 18, 9, 0).getTime();
  const clock = new Date(written).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const day = new Date(written).toLocaleDateString([], { month: "short", day: "numeric" });
  const summary = { digest: "Goal", digest_updated_at: written / 1000, stale: true };
  assert.equal(conversationSummaryLabel(summary, sameDay), `Summary · updated ${clock}`);
  assert.equal(conversationSummaryLabel(summary, nextWeek), `Summary · updated ${day}`);
  for (const missing of [{ digest: "Goal", stale: true }, { digest: "Goal", digest_updated_at: 0 }, { digest_updated_at: 1.5 }, null]) {
    assert.equal(conversationSummaryLabel(missing, sameDay), "Summary");
  }
});

test("conversation cards say when each entry finished and how long ago", () => {
  const called = new Date(2026, 9, 11, 8, 40, 50);
  const finished = new Date(2026, 9, 11, 8, 41, 2);
  assert.deepEqual(transcriptEntryClock({ role: "assistant", timestamp: finished.toISOString() }),
    { at: finished.getTime(), started: false });
  // A tool call finishes when its result arrives; until then it only started.
  assert.deepEqual(transcriptEntryClock({ kind: "tool", role: "tool", timestamp: called.toISOString() }),
    { at: called.getTime(), started: true });
  assert.deepEqual(transcriptEntryClock({ kind: "tool", role: "tool", timestamp: called.toISOString(), finished_at: finished.toISOString(), tool_output: "ok" }),
    { at: finished.getTime(), started: false });
  for (const missing of [{ timestamp: "one" }, { timestamp: "" }, { finished_at: 5 }, {}, null]) {
    assert.equal(transcriptEntryClock(missing), null);
  }

  const at = finished.getTime();
  const clock = finished.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const weekday = finished.toLocaleDateString([], { weekday: "short" });
  const day = finished.toLocaleDateString([], { month: "short", day: "numeric" });
  const dayWithYear = finished.toLocaleDateString([], { year: "numeric", month: "short", day: "numeric" });
  const label = (now, started = false) => conversationEntryTimeLabel({ at, started }, now);
  assert.equal(label(at + 20_000), `${clock} · just now`);
  assert.equal(label(at - 5_000), `${clock} · just now`, "clock skew never reads as the future");
  assert.equal(label(at + 5 * 60_000), `${clock} · 5m ago`);
  assert.equal(label(new Date(2026, 9, 12, 8, 0).getTime()), `${weekday} ${clock} · 23h ago`);
  assert.equal(label(new Date(2026, 9, 14, 9, 0).getTime()), `${weekday} ${clock} · 3d ago`);
  assert.equal(label(new Date(2026, 9, 25, 9, 0).getTime()), `${day} · 14d ago`);
  assert.equal(label(new Date(2027, 0, 2, 9, 0).getTime()), `${dayWithYear} · 83d ago`);
  assert.equal(label(at + 2 * 3_600_000, true), `started ${clock} · 2h ago`);
  assert.equal(conversationEntryTimeLabel(null, at), "");
  assert.equal(conversationEntryTimeLabel({ at: NaN }, at), "");
});

test("only drawn summary fields rebuild the conversation", () => {
  const base = { enabled: true, title: "Fix search", digest: "Goal", digest_updated_at: 100, stale: false, status: "working" };
  const key = conversationSummaryKey(base);
  assert.equal(conversationSummaryKey({ ...base, stale: true, status: "waiting", needs_input_reason: "idle_prompt" }), key);
  assert.notEqual(conversationSummaryKey({ ...base, digest: "Goal and tests" }), key);
  assert.notEqual(conversationSummaryKey({ ...base, title: "Fix ranking" }), key);
  assert.notEqual(conversationSummaryKey({ ...base, digest_updated_at: 200 }), key);
  assert.equal(conversationSummaryKey({ ...base, digest: "" }), "");
  assert.equal(conversationSummaryKey(null), "");
});

test("system telemetry formats compact uptime and explicit unavailable values", () => {
  assert.equal(formatUptime(183_840), "2d 3h 4m");
  assert.equal(formatUptime(183_899), "2d 3h 4m");
  assert.equal(formatUptime(3_600), "1h");
  assert.equal(formatUptime(59), "<1m");
  assert.equal(formatUptime(undefined), "Unavailable");
  assert.deepEqual(systemMetricLines({
    uptime_seconds: 183_840,
    kernel_version: "6.8.0-48-generic",
    os_version: "Linux (Ubuntu 24.04)",
  }), [
    "Uptime · 2d 3h 4m",
    "OS · Linux (Ubuntu 24.04)",
    "Kernel · 6.8.0-48-generic",
  ]);
  assert.deepEqual(systemMetricLines({}), [
    "Uptime · Unavailable",
    "OS · Unavailable",
    "Kernel · Unavailable",
  ]);
  assert.deepEqual(systemMetricRows({
    uptime_seconds: 60,
    cpu: { brand: " AMD Ryzen 9 7950X ", physical_cores: 16, logical_cores: 32, frequency_mhz: 5256 },
    process_count: 4886,
  }).slice(3), [
    ["Processor", "AMD Ryzen 9 7950X"],
    ["Cores", "16 cores · 32 threads · 5.26 GHz"],
    ["Processes", "4,886"],
  ]);
});

test("machine view helpers format CPU, load, meters, and sensors without inventing data", () => {
  assert.equal(cpuTopologyText({ physical_cores: 16, logical_cores: 16 }), "16 cores");
  assert.equal(cpuTopologyText({ logical_cores: 8, frequency_mhz: 800 }), "8 cores · 800 MHz");
  assert.equal(cpuTopologyText(null), "");
  assert.equal(formatFrequency(0), "");
  assert.equal(loadAverageText({ one: 5.541, five: 6.2, fifteen: 5.86 }), "5.54 · 6.20 · 5.86");
  assert.equal(loadAverageText({ one: 1 }), "");
  assert.equal(percentOf(1, 4), 25);
  assert.equal(percentOf(5, 4), 100);
  assert.equal(percentOf(1, 0), null);
  assert.equal(percentOf(undefined, 4), null);
  assert.equal(formatPercent(0.4), "<1%");
  assert.equal(formatPercent(0.04, 1), "<0.1%");
  assert.equal(formatPercent(0), "0%");
  assert.equal(formatPercent(Number.NaN), "—");
  assert.deepEqual([meterLevel(84), meterLevel(85), meterLevel(95), meterLevel(null)], ["normal", "high", "critical", "normal"]);
  assert.deepEqual(temperatureRows([
    { label: "edge", celsius: 43 }, { label: "Tctl", celsius: 76.8 }, { celsius: 50 }, { label: "bad", celsius: "hot" },
  ]).map((row) => `${row.label} ${row.celsius}`), ["Tctl 76.8", "Sensor 50", "edge 43"]);
});

test("memory breakdown rows keep owner order, label known kinds, and drop malformed slices", () => {
  const GiB = 1024 ** 3;
  const rows = memoryBreakdownRows({
    segments: [
      { kind: "apps", bytes: 12 * GiB },
      { kind: "wired", bytes: 41 * GiB },
      { kind: "future_kind", bytes: 1 * GiB },
      { kind: "<img>", bytes: 99 * GiB },
      { kind: "cache", bytes: -1 },
      { kind: "free", bytes: 10 * GiB },
    ],
  });
  assert.deepEqual(rows.map((row) => [row.kind, row.label]), [
    ["apps", "Apps"], ["wired", "Wired"], ["other", "future kind"], ["free", "Free"],
  ]);
  assert.equal(Math.round(rows[1].percent), 64);
  assert.match(rows[1].description, /GPU/);
  assert.deepEqual(memoryBreakdownRows({}), []);
  assert.deepEqual(memoryBreakdownRows({ segments: [{ kind: "free", bytes: 0 }] }), []);
});

test("process rows keep owner order and report each group's share of RAM", () => {
  const GiB = 1024 ** 3;
  const rows = processRows([
    { name: "llama-server", count: 1, memory_bytes: 7 * GiB, cpu_percent: 31.44 },
    { name: "claude", count: 10, memory_bytes: 4 * GiB, cpu_percent: 0.04 },
    { name: " ", count: 2, memory_bytes: GiB, cpu_percent: 1 },
    { name: "broken", count: 1, cpu_percent: 1 },
  ], 64 * GiB);
  assert.deepEqual(rows.map((row) => [row.name, row.count, row.memory, row.cpu]), [
    ["llama-server", 1, "7.0 GiB", "31.4%"],
    ["claude", 10, "4.0 GiB", "<0.1%"],
  ]);
  assert.equal(rows[0].memoryPercent, 7 / 64 * 100);
  assert.deepEqual(processRows(null, 1), []);
});

test("rail width keeps the list usable and leaves the detail pane room", () => {
  assert.equal(railWidth(null, 1440), null);
  assert.equal(railWidth("", 1440), null);
  assert.equal(railWidth("wide", 1440), null);
  assert.equal(railWidth(-20, 1440), null);
  assert.equal(railWidth("312.6", 1440), 313);
  assert.equal(railWidth(90, 1440), 180);
  // A width saved on a wide monitor shrinks to fit a laptop's window.
  assert.equal(railWidth(1200, 1280), 860);
  // A window too narrow for both keeps the list at its minimum.
  assert.equal(railWidth(400, 500), 180);
  assert.equal(railWidth(1200, Number.POSITIVE_INFINITY), 1200);
});

test("disk rows use df's percent, join the owner's names, and drop malformed volumes", () => {
  const GiB = 1024 ** 3;
  const rows = diskRows([
    { mount_point: "/", model: "Samsung SSD 9100 PRO 2TB", file_system: "ext4", device: "nvme0n1p2",
      total_bytes: 1800 * GiB, used_bytes: 1440 * GiB, available_bytes: 270 * GiB,
      read_bytes_per_second: 0, write_bytes_per_second: 12 * 1024 * 1024 },
    { mount_point: " /mnt/data ", label: "Data", model: " ", file_system: "ext4",
      total_bytes: 3700 * GiB, used_bytes: 63 * GiB, available_bytes: 3600 * GiB },
    { mount_point: "", total_bytes: 1, used_bytes: 0, available_bytes: 1 },
    { mount_point: "/zero", total_bytes: 0, used_bytes: 0, available_bytes: 0 },
    { mount_point: "/broken", total_bytes: 10, used_bytes: -1, available_bytes: 1 },
  ]);
  assert.deepEqual(rows.map((row) => [row.mount, row.detail]), [
    ["/", "Samsung SSD 9100 PRO 2TB · ext4"],
    ["/mnt/data", "Data · ext4"],
  ]);
  // Reserved blocks (total minus used minus available) don't count as free.
  assert.equal(Math.round(rows[0].percent), 84);
  assert.equal(rows[0].device, "nvme0n1p2");
  assert.deepEqual([rows[0].read, rows[0].write], [0, 12 * 1024 * 1024]);
  assert.deepEqual([rows[1].read, rows[1].write], [null, null]);
  assert.equal(formatRate(12 * 1024 * 1024), "12 MiB/s");
  assert.equal(formatRate(null), "—");
  assert.deepEqual(diskRows(undefined), []);
});

test("isMachineControllable blocks control only for a known-offline machine", () => {
  assert.equal(isMachineControllable(machine("gpu-box", "GPU box", true)), true);
  assert.equal(isMachineControllable(machine("gpu-box", "GPU box", false)), false);
  // An unknown machine stays controllable so single-machine mode is unaffected.
  assert.equal(isMachineControllable(null), true);
});

test("reconcileSessions keys federated sessions by composite id so names may collide", () => {
  const result = reconcileSessions(new Map(), {
    revision: 1,
    sessions: [federated("local", "%1", "working", "review"), federated("gpu-box", "%1", "waiting", "review")],
  });
  assert.deepEqual([...result.keys()], ["local~%1", "gpu-box~%1"]);
  assert.equal(result.get("gpu-box~%1").status, "waiting");

  const patched = reconcileSessions(result, { remove: ["local~%1"], upsert: [] });
  assert.deepEqual([...patched.keys()], ["gpu-box~%1"]);
});

test("composite ids survive URL encoding for pane routes", () => {
  assert.equal(encodeURIComponent("gpu-box~%3"), "gpu-box~%253");
  assert.equal(decodeURIComponent(encodeURIComponent("gpu-box~%3")), "gpu-box~%3");
  // The separator is unreserved, so no proxy has to decode it.
  assert.doesNotMatch(encodeURIComponent("gpu-box~%3"), /%2F/i);
});

test("offline handling is wired into the rendered dashboard", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /machine: \$\("launch-machine"\)\.value \|\| null/);
  // Controls are disabled rather than silently failing against an offline node.
  assert.match(source, /\$\(id\)\.disabled = !controllable/);
  assert.match(source, /SpeechRecognition \|\| window\.webkitSpeechRecognition/);
  assert.match(source, /addEventListener\("pointerdown"/);
  assert.match(source, /function renderMachineDetail/);
});

test("classifyOverviewUpdate accepts snapshots and only contiguous patches", () => {
  assert.equal(classifyOverviewUpdate(7, { revision: 9, sessions: [] }), "snapshot");
  assert.equal(classifyOverviewUpdate(7, { base_revision: 7, revision: 8, upsert: [] }), "patch");
  // A patch built on a revision we never saw means we missed one.
  assert.equal(classifyOverviewUpdate(7, { base_revision: 6, revision: 8, upsert: [] }), "resync");
  assert.equal(classifyOverviewUpdate(7, { base_revision: 8, revision: 9, upsert: [] }), "resync");
  // A patch with no base at all is never trusted.
  assert.equal(classifyOverviewUpdate(7, { revision: 8, upsert: [] }), "resync");
  assert.equal(classifyOverviewUpdate(0, { base_revision: 0, revision: 1, upsert: [] }), "patch");
});

test("reduceOverview applies contiguous patches and refuses to merge across a gap", () => {
  const snapshot = reduceOverview({ revision: 0, sessions: new Map() }, {
    revision: 4,
    sessions: [federated("local", "%1", "working", "alpha")],
    machines: [machine("local", "This machine", true)],
  });
  assert.equal(snapshot.resync, false);
  assert.equal(snapshot.revision, 4);
  assert.deepEqual([...snapshot.sessions.keys()], ["local~%1"]);

  const patched = reduceOverview({ revision: 4, sessions: snapshot.sessions }, {
    base_revision: 4,
    revision: 5,
    upsert: [federated("local", "%2", "waiting", "beta")],
    remove: [],
  });
  assert.equal(patched.resync, false);
  assert.equal(patched.revision, 5);
  assert.deepEqual([...patched.sessions.keys()], ["local~%1", "local~%2"]);

  // A stale-based patch leaves the client's state exactly as it was, so the
  // caller can reconnect for a fresh snapshot instead of showing a merge of two
  // different server states.
  const stale = reduceOverview({ revision: 5, sessions: patched.sessions }, {
    base_revision: 4,
    revision: 6,
    upsert: [federated("local", "%3", "working", "gamma")],
    remove: ["local~%1"],
  });
  assert.equal(stale.resync, true);
  assert.equal(stale.revision, 5);
  assert.equal(stale.sessions, patched.sessions);
  assert.deepEqual([...stale.sessions.keys()], ["local~%1", "local~%2"]);
});

test("a stale overview patch reconnects for a snapshot instead of merging", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /if \(result\.resync\) \{\s*\/\/[\s\S]*?connectOverview\(\);/);
});

test("paneNotice reports a machine outage without claiming a local tmux fault", () => {
  const now = 1_700_000_000_000;
  const offline = machine("gpu-box", "GPU box", false, { last_seen_ms: now - 5_000, health: "connection refused" });
  assert.equal(
    paneNotice(offline, null, now),
    "GPU box is offline. Offline · last seen 5s ago · connection refused",
  );
  // A healthy machine with a failing pane stream shows the stream's own reason.
  const online = machine("gpu-box", "GPU box", true, { sessions: 1 });
  assert.equal(
    paneNotice(online, { error: "machine gpu-box rejected /api/v1/panes/%4 with 500", kind: "upstream" }, now),
    "machine gpu-box rejected /api/v1/panes/%4 with 500",
  );
  assert.equal(paneNotice(online, null, now), "");
  assert.equal(paneNotice(null, null, now), "");
});

test("paneErrorLabel distinguishes an outage from an upstream or protocol fault", () => {
  assert.equal(paneErrorLabel("offline"), "Machine offline");
  assert.equal(paneErrorLabel("upstream"), "Machine unreachable");
  assert.equal(paneErrorLabel("protocol"), "Stream error");
  assert.equal(paneErrorLabel(undefined), "Stream error");
});

test("model picker reports current, unsupported, offline, and in-flight states", () => {
  const claude = { id: "midnight~%4", agent: "claude" };
  const capabilities = {
    pane_id: claude.id,
    current: "sonnet",
    model_options: [
      { id: "sonnet", label: "Sonnet", switchable: true },
      { id: "claude-opus-4-1", label: "Pinned", switchable: false },
    ],
    effort_options: [],
    fast_supported: false,
    note: null,
  };
  assert.deepEqual(modelPickerState(claude, capabilities, true, null), {
    visible: true,
    loading: false,
    current: "sonnet",
    effort: "",
    currentMode: "",
    models: capabilities.model_options,
    efforts: [],
    fast: null,
    fastSupported: false,
    disabled: false,
    effortDisabled: true,
    fastDisabled: true,
    status: "Current: sonnet",
  });
  assert.equal(modelPickerState(claude, capabilities, false, null).status, "Machine offline");
  assert.equal(modelPickerState(claude, capabilities, true, claude.id).status, "Switching…");
  assert.equal(modelPickerState(claude, null, true, null).status, "Checking models…");

  const unsupported = { ...capabilities, model_options: [], note: "codex 0.999 has an unsupported picker" };
  const view = modelPickerState({ id: claude.id, agent: "codex" }, unsupported, true, null);
  assert.equal(view.disabled, true);
  assert.match(view.status, /unsupported/);
  assert.equal(modelPickerState({ id: "%9", agent: "shell" }, null, true, null).visible, false);
});

test("model, effort, and fast are independent controls with their own gates", () => {
  const codex = { id: "midnight~%5", agent: "codex" };
  const capabilities = {
    pane_id: codex.id,
    current: "gpt-5.6-sol",
    effort: "xhigh",
    fast: true,
    fast_supported: true,
    model_options: [{ id: "gpt-5.6-sol", label: "GPT-5.6 Sol", switchable: true }],
    effort_options: [
      { id: "xhigh", label: "Extra high", switchable: true },
      { id: "max", label: "max", switchable: false },
    ],
    note: null,
  };
  const view = modelPickerState(codex, capabilities, true, null);
  assert.equal(view.disabled, false);
  assert.equal(view.effortDisabled, false);
  assert.equal(view.fastDisabled, false);
  assert.equal(view.fast, true);
  assert.equal(view.status, "Current: gpt-5.6-sol · xhigh · fast");

  // An older CLI reports no effort rows and no fast toggle, so only the model
  // picker stays live.
  const older = modelPickerState(codex, { ...capabilities, effort_options: [], fast_supported: false, fast: null }, true, null);
  assert.equal(older.disabled, false);
  assert.equal(older.effortDisabled, true);
  assert.equal(older.fastDisabled, true);
  assert.equal(older.fastSupported, false);

  // A switch already in flight freezes every control, not just the one used.
  const busy = modelPickerState(codex, capabilities, true, codex.id);
  assert.deepEqual(
    [busy.disabled, busy.effortDisabled, busy.fastDisabled],
    [true, true, true],
  );
});

test("pickerOptions surfaces an unconfigured running value without offering it", () => {
  const configured = [{ id: "high", label: "High", switchable: true }];
  assert.deepEqual(pickerOptions(configured, "high"), configured);
  assert.deepEqual(pickerOptions(configured, "medium"), [
    { id: "", label: "medium (current; not configured)", switchable: false },
    ...configured,
  ]);
  assert.deepEqual(pickerOptions(configured, ""), configured);
  assert.deepEqual(pickerOptions([], "gpt-5.6-sol"), [
    { id: "", label: "gpt-5.6-sol (current; not configured)", switchable: false },
  ]);
});

test("agent restart action is capability-gated for Claude and Codex", () => {
  const claude = { id: "tron~%7", agent: "claude" };
  const ready = {
    pane_id: claude.id,
    resume_available: true,
    restart_token: "restart-v1-" + "a".repeat(64),
    resume_note: null,
  };
  assert.deepEqual(agentRestartState(claude, ready, true, null), {
    visible: true,
    available: true,
    disabled: false,
    status: "Ready to restart this session",
  });
  const working = {
    pane_id: claude.id,
    resume_available: false,
    resume_note: "Claude is working; wait or interrupt before relaunching",
  };
  const view = agentRestartState(claude, working, true, null);
  assert.equal(view.visible, true);
  assert.equal(view.disabled, true);
  assert.match(view.status, /working/);
  assert.equal(agentRestartState(claude, ready, true, claude.id).disabled, true);
  const codex = { id: "%8", agent: "codex" };
  assert.equal(agentRestartState(codex, { ...ready, pane_id: codex.id }, true, null).visible, true);
  assert.equal(agentRestartState({ id: "%9", agent: "other" }, ready, true, null).visible, false);
});

test("model switch captures the pane id before awaiting and routes one control at a time", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const handler = source.slice(
    source.indexOf("async function switchAgentModel"),
    source.indexOf('$("message").addEventListener("paste"'),
  );
  assert.match(handler, /const paneId = state\.selected;/);
  assert.match(handler, /encodeURIComponent\(paneId\).*\/model/s);
  assert.match(handler, /JSON\.stringify\(change\)/);
  assert.doesNotMatch(handler, /state\.selected.*\/model/);
  // Each control posts only its own field so the harness keeps the rest.
  assert.match(handler, /switchAgentModel\(\{ model \}, model\)/);
  assert.match(handler, /switchAgentModel\(\{ effort \}, `\$\{effort\} effort`, warning\)/);
  assert.match(handler, /switchAgentModel\(\{ fast \}, fast \? "fast mode on" : "fast mode off"\)/);
  assert.match(source, /modelPickerState\([\s\S]*state\.modelSwitchingPaneId/);
  for (const control of ["quick-agent-model", "quick-agent-effort", "quick-agent-fast"]) {
    assert.match(source, new RegExp(`\\$\\("${control}"\\)\\.addEventListener\\("change"`));
  }
});

test("agent restart uses a confirmation and never sends browser-supplied session data", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const markup = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  const handler = source.slice(
    source.indexOf('$("resume-confirm").addEventListener'),
    source.indexOf('$("launch-open").addEventListener'),
  );
  assert.match(markup, /id="quick-resume"/);
  assert.match(markup, /id="resume-dialog"/);
  assert.match(markup, /Restart agent session/);
  assert.match(markup, /Any in-flight work is terminated/);
  assert.match(markup, /Custom launch flags that are not configured in atmux are not preserved/);
  assert.match(handler, /encodeURIComponent\(target\)\}\/restart-instance/);
  assert.match(handler, /body: JSON\.stringify\(\{ instance_id: confirmed\.instance_id, restart_token: confirmed\.restart_token \}\)/);
  assert.doesNotMatch(handler, /session_id:\s*[^,}]+/);
  assert.doesNotMatch(handler, /dangerously-skip-permissions/);
  assert.doesNotMatch(source, /CLAUDE_CONFIG_DIR/);
  assert.doesNotMatch(source, /CODEX_HOME/);
});

test("Quick Resume is offered per machine and sends no browser command or path", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const markup = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  assert.match(markup, /id="recovery-open"/);
  assert.match(markup, /id="recovery-dialog"/);
  assert.match(markup, /id="recovery-machines"/);
  assert.match(markup, /Sessions that already exist are preserved/);
  assert.match(source, /\/api\/v1\/fleet\/quick-resume/);
  assert.match(source, /\/api\/v1\/machines\/\$\{encodeURIComponent\(machineId\)\}\/quick-resume/);
  assert.match(source, /body: JSON\.stringify\(\{\}\)/);
  // No machine is special-cased any more, and nothing about a script crosses the wire.
  assert.doesNotMatch(source, /machines\/tron\/quick-resume/);
  assert.doesNotMatch(source, /resume-tron\.sh/);
  assert.doesNotMatch(source, /recovery[^\n]*(?:command|script_path|arguments):/i);
});

test("the Quick Resume dialog lists each answering machine and enables only available ones", () => {
  const entry = (id, recovery, extra = {}) => ({ id, label: id[0].toUpperCase() + id.slice(1), online: true, recovery, error: null, ...extra });
  const ready = entry("tron", { machine: "tron", available: true, phase: "idle", message: "Ready to restore this machine's saved session roster" });
  const running = entry("midnight", { machine: "midnight", available: true, phase: "running", message: "Restoring missing sessions; existing sessions are preserved" });
  const missing = entry("max", { machine: "max", available: false, phase: "unavailable", message: "Quick Resume roster script is not installed on this machine" });
  const offline = entry("clue", null, { online: false, error: "machine is offline" });
  const coordinator = entry("local", null, { error: "machine local is a coordinator-only node and has no local owner capabilities" });
  const roster = [ready, running, missing, offline, coordinator];

  assert.deepEqual(recoveryMachines(roster).map((row) => row.id), ["tron", "midnight", "max"]);
  assert.deepEqual(recoveryMachines(null), []);
  assert.equal(recoveryPollDelay(roster), 2000);
  assert.equal(recoveryPollDelay([ready, missing]), 60000);
  assert.equal(recoveryPollDelay([]), 60000);

  const readyRow = recoveryRowState(ready, false);
  assert.equal(readyRow.label, "Tron");
  assert.equal(readyRow.canStart, true);
  assert.equal(readyRow.action, "Resume missing sessions");
  assert.equal(readyRow.message, "Ready to restore this machine's saved session roster");
  assert.equal(recoveryRowState(ready, true).canStart, false, "a start in flight disables the button");
  const runningRow = recoveryRowState(running, false);
  assert.equal(runningRow.running, true);
  assert.equal(runningRow.canStart, false);
  assert.equal(runningRow.action, "Resuming\u2026");
  const missingRow = recoveryRowState(missing, false);
  assert.equal(missingRow.canStart, false);
  assert.match(missingRow.message, /not installed/);
  assert.equal(recoveryRowState(entry("clue", { available: true, phase: "idle", message: "" }, { online: false }), false).canStart, false);
  assert.equal(recoveryRowState(null, false).label, "machine");
});

test("a machine with only a crash-recovery snapshot is listed and offers restore", () => {
  const entry = (id, recovery, extra = {}) => ({ id, label: id[0].toUpperCase() + id.slice(1), online: true, recovery, error: null, ...extra });
  // Max has no roster script, but it does have a snapshot.
  const snapshotOnly = entry(
    "max",
    { machine: "max", available: false, phase: "unavailable", message: "Quick Resume roster script is not installed on this machine" },
    { snapshot: { machine: "max", available: true, session_count: 3, stale_since_boot: true } },
  );
  const rosterOnly = entry("tron", { machine: "tron", available: true, phase: "idle", message: "" });
  const neither = entry("clue", null, { online: false, error: "machine is offline" });

  assert.deepEqual(
    recoveryMachines([snapshotOnly, rosterOnly, neither]).map((row) => row.id),
    ["max", "tron"],
    "a snapshot alone is enough to list the machine",
  );

  const row = recoveryRowState(snapshotOnly, false);
  assert.equal(row.hasRoster, true);
  assert.equal(row.snapshotAvailable, true);
  assert.equal(row.canStart, false, "its roster is unavailable");
  assert.equal(row.canRestore, true, "but its snapshot can be restored");
  assert.equal(row.restoreAction, "Restore 3 sessions");
  assert.equal(row.snapshotStale, true);
  assert.equal(recoveryRowState(snapshotOnly, true).canRestore, false, "a restore in flight disables it");

  // Singular wording and the fresh-boot case.
  const one = entry("mini", null, { snapshot: { machine: "mini", available: true, session_count: 1, stale_since_boot: false } });
  const oneRow = recoveryRowState(one, false);
  assert.equal(oneRow.hasRoster, false, "no roster document at all");
  assert.equal(oneRow.restoreAction, "Restore 1 session");
  assert.equal(oneRow.canRestore, true);
});

test("pane failures use a pane-scoped surface and never the tmux health alert", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  assert.match(source, /addEventListener\("pane\.error"/);
  // setHealth renders "tmux monitor: …", so only the overview stream may call it.
  const paneHandlers = source.slice(source.indexOf("function connectPane"), source.indexOf("function drawPane"));
  assert.doesNotMatch(paneHandlers, /setHealth\(/);
  assert.match(source, /paneNotice\(machine, state\.paneError, Date\.now\(\)\)/);
});

const UPDATE_NOW = Date.parse("2026-09-06T12:00:00Z");

function updateEntry(id, label, update, extra = {}) {
  return { id, label, online: true, update, error: null, ...extra };
}

function nodeUpdate(overrides = {}) {
  return {
    enabled: true,
    version: "0.2.0",
    target: "x86_64-unknown-linux-gnu",
    mode: "self",
    latest: null,
    state: "idle",
    progress: null,
    last_checked_at: UPDATE_NOW - 1000,
    last_error: null,
    previous: null,
    ...overrides,
  };
}

function availableRelease(overrides = {}) {
  return {
    version: "0.3.0",
    tag: "v0.3.0",
    published_at: "2026-09-06T10:00:00Z",
    verified: true,
    asset: "atmux-x86_64-unknown-linux-gnu",
    ...overrides,
  };
}

test("the Software card reports every node mode without inventing an action", () => {
  const upToDate = softwareCardModel(updateEntry("tron", "Tron", nodeUpdate()), UPDATE_NOW);
  assert.equal(upToDate.version, "atmux v0.2.0 · x86_64-unknown-linux-gnu");
  assert.equal(upToDate.latest, "Up to date");
  assert.equal(upToDate.canCheck, true);
  assert.equal(upToDate.canUpdate, false);
  assert.equal(upToDate.canRollback, false);

  const available = softwareCardModel(
    updateEntry("tron", "Tron", nodeUpdate({ latest: availableRelease() })),
    UPDATE_NOW,
  );
  assert.equal(available.latest, "v0.3.0 available · verified · published 2h ago");
  assert.equal(available.canUpdate, true);

  // An unverified release is reported but never offered.
  const unverified = softwareCardModel(
    updateEntry("tron", "Tron", nodeUpdate({ latest: availableRelease({ verified: false }) })),
    UPDATE_NOW,
  );
  assert.match(unverified.latest, /unverified/);
  assert.equal(unverified.canUpdate, false);

  const container = softwareCardModel(
    updateEntry("web", "Coordinator", nodeUpdate({
      enabled: false, mode: "managed_externally", latest: availableRelease(),
    })),
    UPDATE_NOW,
  );
  assert.equal(container.latest, "Managed by container image");
  assert.equal(container.canCheck, false);
  assert.equal(container.canUpdate, false);

  const disabled = softwareCardModel(
    updateEntry("clue", "Clue", nodeUpdate({ enabled: false, mode: "disabled" })),
    UPDATE_NOW,
  );
  assert.equal(disabled.latest, "Self-update disabled on this machine");
  assert.equal(disabled.canCheck, false);

  const unreachable = softwareCardModel(
    { id: "clue", label: "Clue", online: false, update: null, error: "machine is offline" },
    UPDATE_NOW,
  );
  assert.equal(unreachable.version, "Software state unavailable");
  assert.equal(unreachable.latest, "machine is offline");
  assert.equal(unreachable.canCheck, false);
  assert.equal(unreachable.canUpdate, false);
  assert.equal(unreachable.canRollback, false);
});

test("the Software card shows progress and errors while a node is working", () => {
  const downloading = softwareCardModel(
    updateEntry("tron", "Tron", nodeUpdate({
      latest: availableRelease(),
      state: "downloading",
      progress: { downloaded: 4 * 1024 * 1024, total: 9 * 1024 * 1024 },
    })),
    UPDATE_NOW,
  );
  assert.equal(downloading.state, "Downloading… 4.0 MiB of 9.0 MiB");
  // Nothing is actionable while the node is mid-update.
  assert.equal(downloading.canCheck, false);
  assert.equal(downloading.canUpdate, false);

  const restarting = softwareCardModel(
    updateEntry("tron", "Tron", nodeUpdate({ state: "restarting" })),
    UPDATE_NOW,
  );
  assert.equal(restarting.state, "Restarting into the new version…");

  const failed = softwareCardModel(
    updateEntry("tron", "Tron", nodeUpdate({
      state: "failed",
      last_error: "release signature did not verify against the compiled-in key",
    })),
    UPDATE_NOW,
  );
  assert.equal(failed.state, "The last update attempt failed");
  assert.match(failed.error, /signature did not verify/);

  assert.equal(updateProgressLabel({ downloaded: 1024, total: null }), "1.0 KiB");
  assert.equal(updateProgressLabel(null), "");
});

test("a rollback is offered only when the node kept a previous executable", () => {
  const withPrevious = updateEntry("tron", "Tron", nodeUpdate({
    previous: { version: "0.2.0", path: "/home/ryan/.local/bin/atmux.prev" },
  }));
  assert.equal(machineCanRollback(withPrevious), true);
  assert.equal(softwareCardModel(withPrevious, UPDATE_NOW).canRollback, true);
  assert.equal(machineCanRollback(updateEntry("tron", "Tron", nodeUpdate())), false);
  // A container instance never rolls its own executable back.
  assert.equal(
    machineCanRollback(updateEntry("web", "Coordinator", nodeUpdate({
      mode: "managed_externally",
      previous: { version: "0.1.0", path: "/usr/local/bin/atmux.prev" },
    }))),
    false,
  );
});

test("the landing pill appears only for a verified installable release", () => {
  assert.equal(
    machineUpdatePill(updateEntry("tron", "Tron", nodeUpdate({ latest: availableRelease() }))),
    "↑ v0.3.0",
  );
  assert.equal(machineUpdatePill(updateEntry("tron", "Tron", nodeUpdate())), "");
  assert.equal(
    machineUpdatePill(updateEntry("tron", "Tron", nodeUpdate({
      latest: availableRelease({ verified: false }),
    }))),
    "",
  );
  assert.equal(
    machineUpdatePill(updateEntry("web", "Coordinator", nodeUpdate({
      mode: "managed_externally", latest: availableRelease(),
    }))),
    "",
  );
  assert.equal(machineUpdatePill(null), "");
  assert.equal(machineUpdatePill({ id: "clue", update: null, error: "offline" }), "");
});

test("Update all counts only the machines that can actually install", () => {
  const roster = [
    updateEntry("tron", "Tron", nodeUpdate({ latest: availableRelease() })),
    updateEntry("max", "Max", nodeUpdate({ latest: availableRelease() })),
    updateEntry("clue", "Clue", nodeUpdate()),
    updateEntry("web", "Coordinator", nodeUpdate({ mode: "managed_externally", latest: availableRelease() })),
    { id: "ghost", label: "Ghost", online: false, update: null, error: "offline" },
  ];
  assert.deepEqual(updatableMachines(roster).map((entry) => entry.id), ["tron", "max"]);
  assert.deepEqual(updatableMachines(null), []);
});

test("the Power card only offers Restart when the owning node says it can", () => {
  const idle = { machine: "tron", available: true, phase: "idle", message: "Ready to restart this machine" };
  assert.deepEqual(machinePowerModel(idle), {
    message: "Ready to restart this machine", state: "", error: null, canRestart: true,
  });
  // A click in flight, an offline machine, and a status still loading never offer the button.
  assert.equal(machinePowerModel(idle, { busy: true }).canRestart, false);
  const offline = machinePowerModel(idle, { online: false });
  assert.equal(offline.canRestart, false);
  assert.match(offline.message, /offline/);
  const loading = machinePowerModel(null);
  assert.equal(loading.canRestart, false);
  assert.match(loading.message, /Checking/);
  // The owner's own refusal is shown as text, not as a live button.
  const unavailable = machinePowerModel({
    machine: "clue", available: false, phase: "unavailable",
    message: "Restart command /usr/bin/sudo is missing or not executable on this machine",
  });
  assert.equal(unavailable.canRestart, false);
  assert.match(unavailable.message, /missing/);
  assert.equal(machinePowerModel({ error: "coordinator unreachable" }).error, "coordinator unreachable");
  // In flight: the message moves to the status line and the button waits.
  const restarting = machinePowerModel({ available: true, phase: "restarting", message: "Asking the system to restart" });
  assert.equal(restarting.state, "Asking the system to restart");
  assert.equal(restarting.message, "");
  assert.equal(restarting.canRestart, false);
  // Requested: the node accepted the reboot; another request is allowed once it is back.
  const requested = machinePowerModel({ available: true, phase: "requested", message: "Restart requested" });
  assert.equal(requested.state, "Restart requested");
  assert.equal(requested.canRestart, true);
  // Failed: the reason is an error and the button is live for a retry.
  const failed = machinePowerModel({ available: true, phase: "failed", message: "Restart command exited with status 1" });
  assert.equal(failed.error, "Restart command exited with status 1");
  assert.equal(failed.state, "");
  assert.equal(failed.canRestart, true);
});

test("restarting a machine is confirmed with its name and what stops", () => {
  const copy = restartConfirmCopy("Midnight");
  assert.equal(copy.title, "Restart Midnight?");
  assert.equal(copy.target, "Reboot Midnight now. This restarts the whole computer, not just atmux.");
  assert.match(copy.note, /Every tmux session and agent on Midnight stops/);
  assert.match(copy.note, /Quick Resume/);
  assert.equal(copy.confirm, "Restart machine");
  assert.equal(restartConfirmCopy("").title, "Restart this machine?");
});

test("rolling back is confirmed exactly like installing, because it also restarts", () => {
  const update = updateConfirmCopy("apply", ["Tron"]);
  assert.equal(update.title, "Install the new atmux?");
  assert.equal(update.target, "Install the newest verified atmux on Tron.");
  assert.equal(update.confirm, "Update");

  const rollback = updateConfirmCopy("rollback", ["Tron"]);
  assert.equal(rollback.title, "Roll back atmux?");
  assert.equal(rollback.target, "Restore the previously installed atmux on Tron.");
  assert.equal(rollback.confirm, "Roll back");
  // The restart warning is the point of the dialog and never varies by verb.
  assert.equal(rollback.note, update.note);
  assert.equal(rollback.note, "atmux restarts on Tron; agent sessions keep running in tmux.");

  const many = updateConfirmCopy("apply", ["Tron", "Max"]);
  assert.equal(many.target, "Install the newest verified atmux on 2 machines.");
  assert.equal(many.note, "atmux restarts on Tron, Max; agent sessions keep running in tmux.");
});

test("the update confirmation always names the machines and promises tmux survives", () => {
  assert.equal(
    updateRestartWarning(["Tron"]),
    "atmux restarts on Tron; agent sessions keep running in tmux.",
  );
  assert.equal(
    updateRestartWarning(["Tron", "Max"]),
    "atmux restarts on Tron, Max; agent sessions keep running in tmux.",
  );
  assert.equal(
    updateRestartWarning([]),
    "atmux restarts on this machine; agent sessions keep running in tmux.",
  );
});

test("the fleet roster is polled quickly only while a machine is mid-update", () => {
  const idle = [updateEntry("tron", "Tron", nodeUpdate({ latest: availableRelease() }))];
  assert.equal(fleetUpdatePollDelay(idle), 60000);
  assert.equal(machineUpdateInFlight(idle[0]), false);
  for (const state of ["checking", "downloading", "verifying", "applying", "restarting"]) {
    const busy = [updateEntry("tron", "Tron", nodeUpdate({ state }))];
    assert.equal(machineUpdateInFlight(busy[0]), true, state);
    assert.equal(fleetUpdatePollDelay(busy), 5000, state);
  }
  assert.equal(fleetUpdatePollDelay([updateEntry("tron", "Tron", nodeUpdate({ state: "failed" }))]), 60000);
  assert.equal(fleetUpdatePollDelay([]), 60000);
  assert.equal(machineCanCheck(updateEntry("tron", "Tron", nodeUpdate({ state: "downloading" }))), false);
});

test("the dashboard sends only fixed update verbs and never a version or URL", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const markup = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  assert.match(markup, /id="machine-software"/);
  assert.match(markup, /id="update-all-open"/);
  assert.match(markup, /id="update-dialog"/);
  assert.match(markup, /id="update-confirm"/);
  assert.match(source, /\/api\/v1\/fleet\/updates/);
  assert.match(
    source,
    /`\/api\/v1\/machines\/\$\{encodeURIComponent\(machineId\)\}\/update\/\$\{action\}`/,
  );
  // Both restarting verbs are confirmed; only a read-only check fires directly.
  assert.match(source, /if \(action === "check"\) void runMachineUpdate\(machine\.id, action\);/);
  assert.match(source, /else openUpdateConfirm\(\[machine\.id\], action\);/);
  const verbs = [...source.matchAll(/softwareButton\(machine, "([a-z]+)"/g)].map((match) => match[1]);
  assert.deepEqual(verbs.sort(), ["apply", "check", "rollback"]);
  assert.doesNotMatch(source, /update\/\$\{[^}]*version/);
});

function fakeCopyDocument(copyResult) {
  const appended = [];
  const focus = { calls: 0, focus() { this.calls += 1; } };
  const doc = {
    activeElement: focus,
    commands: [],
    body: { append: (node) => { appended.push(node); node.attached = true; } },
    createElement: (tag) => ({
      tag,
      value: "",
      style: {},
      attributes: {},
      attached: false,
      selected: false,
      setAttribute(name, value) { this.attributes[name] = value; },
      select() { this.selected = true; },
      setSelectionRange(start, end) { this.range = [start, end]; },
      remove() { this.attached = false; },
    }),
    execCommand(command) {
      this.commands.push([command, appended.at(-1)?.value]);
      return copyResult;
    },
  };
  return { doc, appended, focus };
}

test("message copy prefers the async clipboard and copies the raw text", async () => {
  const written = [];
  const { doc, appended } = fakeCopyDocument(true);
  const env = { navigator: { clipboard: { writeText: async (text) => { written.push(text); } } }, document: doc };
  assert.equal(await copyTextToClipboard("**bold** `code`\n- item", env), true);
  assert.deepEqual(written, ["**bold** `code`\n- item"]);
  assert.equal(appended.length, 0);
  assert.deepEqual(doc.commands, []);
});

test("message copy falls back to a hidden textarea on plain-HTTP origins", async () => {
  const { doc, appended, focus } = fakeCopyDocument(true);
  assert.equal(await copyTextToClipboard("hello\nworld", { navigator: {}, document: doc }), true);
  assert.deepEqual(doc.commands, [["copy", "hello\nworld"]]);
  const [area] = appended;
  assert.equal(area.tag, "textarea");
  assert.equal(area.readOnly, true);
  assert.equal(area.selected, true);
  assert.deepEqual(area.range, [0, "hello\nworld".length]);
  assert.equal(area.attached, false, "the helper textarea must not linger in the page");
  assert.equal(focus.calls, 1, "focus returns to where the reader was");
});

test("message copy falls back when the clipboard rejects and reports failure", async () => {
  const rejected = { writeText: async () => { throw new Error("denied"); } };
  const fallback = fakeCopyDocument(true);
  assert.equal(await copyTextToClipboard("x", { navigator: { clipboard: rejected }, document: fallback.doc }), true);
  assert.deepEqual(fallback.doc.commands, [["copy", "x"]]);
  const refused = fakeCopyDocument(false);
  assert.equal(await copyTextToClipboard("x", { navigator: {}, document: refused.doc }), false);
  assert.equal(refused.appended[0].attached, false);
  assert.equal(await copyTextToClipboard("x", { navigator: {} }), false);
});

test("conversation message cards carry a delegated, always-visible copy button", () => {
  const source = readFileSync(new URL("./app.js", import.meta.url), "utf8");
  const css = readFileSync(new URL("./app.css", import.meta.url), "utf8");
  const draw = source.slice(source.indexOf("function drawConversation"), source.indexOf("function flushPendingTranscriptRender"));
  assert.match(draw, /visibility !== "internal" && typeof message\.markdown === "string"/);
  assert.match(draw, /copy\.className = "message-copy"/);
  assert.match(draw, /copy\.setAttribute\("aria-label", "Copy message"\)/);
  assert.match(draw, /transcriptCopyText\.set\(copy, message\.markdown\)/);
  // Cards are replaced on each redraw, so the click is handled on the container.
  assert.match(source, /conversation\.addEventListener\("click", \(event\) => \{\s*const button = event\.target\?\.closest\?\.\("button\.message-copy"\)/);
  assert.match(source, /copyTextToClipboard\(text\)\.then/);
  assert.match(source, /button\.textContent = "Copied"/);
  assert.doesNotMatch(source, /message-copy[^\n]*addEventListener/);
  assert.match(css, /\.message-card \.message-copy \{[^}]*user-select: none;/);
  assert.doesNotMatch(css, /\.message-copy \{[^}]*(opacity: 0|display: none|visibility: hidden)/);
});

test("launch modes split into independent model, effort, and fast pickers", () => {
  const modes = [
    { id: "astra-low", label: "Astra low", model: "gpt-6.2-astra", effort: "low", service_tier: null },
    { id: "astra-ultra", label: "Astra ultra", model: "gpt-6.2-astra", effort: "ultra", service_tier: null },
    { id: "sol-high", label: "Sol high", model: "gpt-5.6-sol", effort: "high", service_tier: null },
    { id: "sol-high-fast", label: "Sol high fast", model: "gpt-5.6-sol", effort: "high", service_tier: "fast" },
    { id: "sol-xhigh", label: "Sol xhigh", model: "gpt-5.6-sol", effort: "xhigh", service_tier: null },
    { id: "luna", label: "Luna", model: "gpt-6-luna", effort: null, service_tier: null },
  ];
  const first = launchModeChoices(modes);
  assert.equal(first.modeId, "astra-low");
  assert.deepEqual(first.models, [
    { id: "gpt-6.2-astra", label: "gpt-6.2-astra" },
    { id: "gpt-5.6-sol", label: "gpt-5.6-sol" },
    { id: "gpt-6-luna", label: "Luna" },
  ]);
  assert.deepEqual(first.efforts.map((effort) => effort.id), ["low", "ultra"]);
  assert.equal(first.showEffort, true);
  assert.equal(first.showFast, true);
  assert.equal(first.fastLocked, true);

  // The observed mode of a running session restores all three pickers.
  const fast = launchModeChoices(modes, { modeId: "sol-high-fast" });
  assert.deepEqual([fast.model, fast.effort, fast.fast, fast.fastLocked], ["gpt-5.6-sol", "high", true, false]);
  assert.equal(launchModeChoices(modes, { model: "gpt-5.6-sol", effort: "high", fast: false }).modeId, "sol-high");

  // An effort the new model lacks falls back to that model's first effort.
  const switched = launchModeChoices(modes, { model: "gpt-5.6-sol", effort: "ultra", fast: true, changed: "model" });
  assert.deepEqual([switched.modeId, switched.effort, switched.fast], ["sol-high-fast", "high", true]);
  // The picker the user moved wins: an effort with no fast variant drops
  // Fast, and ticking Fast moves to an effort that comes fast.
  const xhigh = launchModeChoices(modes, { model: "gpt-5.6-sol", effort: "xhigh", fast: true, changed: "effort" });
  assert.deepEqual([xhigh.modeId, xhigh.fast, xhigh.fastLocked], ["sol-xhigh", false, false]);
  const ticked = launchModeChoices(modes, { model: "gpt-5.6-sol", effort: "xhigh", fast: true, changed: "fast" });
  assert.deepEqual([ticked.modeId, ticked.effort, ticked.fast], ["sol-high-fast", "high", true]);
  const luna = launchModeChoices(modes, { model: "gpt-6-luna", effort: "high", fast: false });
  assert.deepEqual([luna.modeId, luna.effort, luna.efforts], ["luna", "", [{ id: "", label: "Default" }]]);

  // Claude profiles list one mode per model: no effort or fast picker.
  const claude = launchModeChoices([{ id: "opus", label: "Opus", model: "opus" }, { id: "fable", label: "Fable", model: "fable" }]);
  assert.deepEqual([claude.showEffort, claude.showFast, claude.modeId], [false, false, "opus"]);

  // Modes the three pickers cannot tell apart keep the single list.
  assert.equal(launchModeChoices([...modes, { ...modes[0], id: "astra-low-2" }]), null);
  assert.equal(launchModeChoices([]), null);
});
