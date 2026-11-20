import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";

const { createChoicePresentation, createRequestRecovery } = createRequire(import.meta.url)("./app.js");
const session = (choice = null, generation = "a") => ({ id: "tron~%1", machine: "tron", instance_id: `pane-v1-${generation.repeat(64)}`, choice });
const menu = { id: "a".repeat(16), prompt: "Which fruit?", selected: 0, options: [{ label: "Apple" }, { label: "Pear" }] };
function clock() {
  let time = 0, key = 0;
  const timers = new Map();
  return {
    now: () => time,
    setTimer: (fn, delay) => { timers.set(++key, { fn, at: time + delay }); return key; },
    clearTimer: (id) => timers.delete(id),
    advance: (ms) => { time += ms; },
    fire: () => { for (const [id, timer] of [...timers]) if (timer.at <= time) { timers.delete(id); timer.fn(); } },
    timers,
  };
}

test("brief missing menu captures retain presentation, but repeated misses do not extend grace", () => {
  const time = clock(); let changes = 0;
  const tracker = createChoicePresentation({ ...time, onChange: () => changes++ });
  const update = (value) => tracker.update(new Map([[value.id, value]]));
  update(session(menu));
  const original = tracker.read(session(menu)).view;
  update(session());
  assert.equal(tracker.read(session()).pending, true);
  assert.equal(tracker.read(session()).view, original);
  time.advance(1000); update(session());
  time.advance(1000); time.fire();
  assert.equal(tracker.read(session()), null);
  assert.equal(changes, 1);
  assert.equal(time.timers.size, 0);
});

test("menu recovery cancels expiry; pane replacement and removal clear retained menus immediately", () => {
  const time = clock();
  const tracker = createChoicePresentation({ ...time, onChange: () => {} });
  const update = (value) => tracker.update(new Map([[value.id, value]]));
  update(session(menu)); update(session()); time.advance(1000); update(session(menu));
  time.advance(3000); time.fire();
  assert.equal(tracker.read(session(menu)).pending, false);
  assert.equal(time.timers.size, 0);
  update(session(null, "b"));
  assert.equal(tracker.read(session(null, "b")), null);
  update(session(menu)); tracker.update(new Map());
  assert.equal(tracker.read(session(menu)), null);
});

test("late mobile timers cannot keep a missing menu visible", () => {
  const time = clock();
  const tracker = createChoicePresentation({ ...time, onChange: () => {} });
  tracker.update(new Map([[session().id, session(menu)]]));
  tracker.update(new Map([[session().id, session()]]));
  time.advance(20_000);
  assert.equal(tracker.read(session()), null);
});

test("deadline unlocks a stranded delivery even when fetch ignores abort; never retries it", async () => {
  const time = clock(), recovery = createRequestRecovery(time);
  let signal, calls = 0, release;
  const delivery = recovery.run((value) => { signal = value; calls++; return new Promise((resolve) => { release = resolve; }); });
  const rejected = assert.rejects(delivery, (error) => error.deliveryUnconfirmed && /Check the conversation/.test(error.message));
  await Promise.resolve();
  time.advance(30_001); recovery.resume();
  await rejected;
  assert.equal(signal.aborted, true);
  assert.equal(calls, 1);
  release("late acknowledgement");
  assert.equal(await recovery.run(async () => "next send"), "next send");
  assert.equal(time.timers.size, 0);
});

test("normal deadline fires, successful requests clean up, HTTP failures stay explicit", async () => {
  const time = clock(), recovery = createRequestRecovery(time);
  const stuck = recovery.run(() => new Promise(() => {}));
  const rejected = assert.rejects(stuck, (error) => error.deliveryUnconfirmed === true);
  time.advance(30_000); time.fire(); await rejected;
  assert.equal(await recovery.run(async () => 42), 42);
  assert.equal(time.timers.size, 0);
  const conflict = Object.assign(new Error("menu changed"), { status: 409 });
  await assert.rejects(recovery.run(async () => { throw conflict; }), (error) => error === conflict && !error.deliveryUnconfirmed);
  await assert.rejects(recovery.run(async () => { throw new TypeError("Failed to fetch"); }), (error) => error.deliveryUnconfirmed);
});
