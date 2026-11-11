import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

async function until(predicate, label) {
  const end = Date.now() + 15_000;
  while (Date.now() < end) {
    const result = await predicate();
    if (result) return result;
    await new Promise((resolve) => setTimeout(resolve, 30));
  }
  throw new Error(`Timed out: ${label}`);
}

async function connect(endpoint) {
  const target = await fetch(`http://${new URL(endpoint).host}/json/new?about:blank`, { method: "PUT" }).then((response) => response.json());
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await once(socket, "open");
  const pending = new Map();
  let id = 0;
  socket.addEventListener("message", ({ data }) => {
    const value = JSON.parse(data);
    const request = pending.get(value.id);
    if (!request) return;
    pending.delete(value.id); clearTimeout(request.timer);
    if (value.error) request.reject(new Error(value.error.message)); else request.resolve(value.result);
  });
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const key = ++id;
    const timer = setTimeout(() => { pending.delete(key); reject(new Error(`CDP timeout ${method}`)); }, 10_000);
    pending.set(key, { resolve, reject, timer });
    socket.send(JSON.stringify({ id: key, method, params }));
  });
  const evaluate = async (expression) => {
    const result = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails));
    return result.result.value;
  };
  return { socket, send, evaluate };
}

test("thermal screen preserves probe identity, edits, expansion and focus through live updates and persists per computer", { timeout: 60_000 }, async () => {
  const profile = await mkdtemp(join(tmpdir(), "atmux-thermal-browser-"));
  const files = new Map(await Promise.all(["index.html", "app.css", "app.js", "thermal.js", "work.js"].map(async (name) => [name, await readFile(new URL(`../web/${name}`, import.meta.url))])));
  const streams = new Set();
  const saves = [];
  const layouts = new Map();
  const pendingSaves = [];
  let holdSaves = false;
  let conflict = false;
  let revision = 1;
  const temperatures = [];
  for (let socket = 0; socket < 2; socket++) {
    for (let probe = 0; probe < 17; probe++) temperatures.push({
      id: `hwmon:platform/coretemp.${socket}:temp${probe + 1}`,
      label: probe ? `coretemp Core ${probe - 1}` : `coretemp Package id ${socket}`,
      component: `CPU ${socket + 1}`, celsius: socket ? 32 : 40, critical_celsius: 96,
    });
  }
  temperatures.push({ id: "hwmon:pch:temp1", label: "pch_lewisburg temp1", component: "Chipset", celsius: 34 });
  for (let nic = 0; nic < 2; nic++) temperatures.push({ id: `hwmon:pci:5e:00.${nic}:temp1`, label: "bnxt_en temp1", component: "Network adapters", celsius: 88 + nic, critical_celsius: 100 });
  const machines = [
    { id: "r440", label: "R440", kind: "remote", online: true, sessions: 0, metrics: { temperatures } },
    { id: "other", label: "Other", kind: "remote", online: true, sessions: 0, metrics: { temperatures: [{ id: "other-probe", label: "Other sensor", celsius: 25 }] } },
  ];
  const snapshot = () => `event: sessions.snapshot\ndata: ${JSON.stringify({ revision, sessions: [], machines, health: null })}\n\n`;
  const broadcast = () => { revision++; for (const stream of streams) stream.write(snapshot()); };
  const server = createServer((request, response) => {
    const path = new URL(request.url, "http://fixture").pathname;
    const json = (code, value) => response.writeHead(code, { "Content-Type": "application/json" }).end(JSON.stringify(value));
    if (path === "/api/v1/events") {
      response.writeHead(200, { "Content-Type": "text/event-stream" });
      streams.add(response); response.write(snapshot()); request.on("close", () => streams.delete(response)); return;
    }
    const thermal = /^\/api\/v1\/machines\/([^/]+)\/thermal-layout$/.exec(path);
    if (thermal) {
      const id = thermal[1];
      if (request.method === "GET") { json(200, layouts.get(id) || { revision: "new", layout: null }); return; }
      let body = "";
      request.on("data", (chunk) => { body += chunk; });
      request.on("end", () => {
        const value = JSON.parse(body); saves.push({ id, ...value });
        if (conflict) { json(409, { error: "changed" }); return; }
        const finish = () => {
          const document = { revision: `saved-${saves.length}`, layout: value.layout };
          layouts.set(id, document); json(200, document);
        };
        if (holdSaves) pendingSaves.push(finish); else finish();
      });
      return;
    }
    if (path === "/api/v1/fleet/agent-events") { json(404, { error: "disabled" }); return; }
    const name = path === "/" ? "index.html" : path.slice(1);
    if (files.has(name)) {
      response.writeHead(200, { "Content-Type": name.endsWith(".js") ? "text/javascript" : name.endsWith(".css") ? "text/css" : "text/html" }).end(files.get(name)); return;
    }
    json(200, []);
  });
  let browser;
  let cdp;
  try {
    server.listen(0, "127.0.0.1"); await once(server, "listening");
    const url = `http://127.0.0.1:${server.address().port}/?machine=r440`;
    browser = spawn("google-chrome", ["--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
    let log = "";
    browser.stderr.setEncoding("utf8"); browser.stderr.on("data", (chunk) => { log = `${log}${chunk}`.slice(-16_384); });
    browser.on("error", (error) => { log = error.message; });
    const endpoint = await until(() => log.match(/DevTools listening on (ws:\/\/[^\s]+)/)?.[1], "browser startup");
    cdp = await connect(endpoint);
    await cdp.send("Page.enable");
    await cdp.send("Emulation.setDeviceMetricsOverride", { width: 1440, height: 1100, deviceScaleFactor: 1, mobile: false });
    await cdp.send("Page.navigate", { url });
    await until(() => cdp.evaluate("document.getElementById('overview-status').textContent === 'Live'"), "live overview");
    await cdp.evaluate("document.getElementById('machine-thermal-tab').click()");
    await until(() => cdp.evaluate("document.querySelectorAll('.thermal-marker').length === 4 && !document.querySelector('.thermal-toolbar button:last-child').disabled"), "thermal layout");
    assert.equal(await cdp.evaluate("document.querySelector('.thermal-summary').textContent.includes('37 reporting probes')"), true);
    assert.equal(await cdp.evaluate("document.querySelector('.thermal-marker-value').textContent"), "104°F");
    await cdp.evaluate("document.querySelector('.thermal-marker').click(); document.querySelector('.thermal-marker').focus(); window.thermalFocused = document.activeElement");
    assert.equal(await cdp.evaluate("document.querySelector('.thermal-component .thermal-probes').hidden"), false);
    assert.equal(await cdp.evaluate("document.querySelectorAll('.thermal-component .thermal-probes li').length"), 37);
    temperatures[0].celsius = 101;
    broadcast();
    await until(() => cdp.evaluate("document.querySelector('.thermal-marker').dataset.level === 'critical'"), "critical probe propagates");
    assert.equal(await cdp.evaluate("document.activeElement === window.thermalFocused"), true);
    assert.equal(await cdp.evaluate("document.querySelector('.thermal-component .thermal-probes').hidden"), false);
    assert.equal(await cdp.evaluate("document.querySelector('.thermal-component-hint').textContent.includes('max 213.8°F')"), true);
    await cdp.evaluate("[...document.querySelectorAll('.thermal-toolbar button')].find(b => b.textContent === 'Customize layout').click()");
    await cdp.evaluate("const input = document.querySelector('[aria-label=\"Layout title\"]'); input.value = 'R440 lab'; input.dispatchEvent(new Event('input', {bubbles:true})); input.focus(); window.thermalEditing = input");
    broadcast();
    await new Promise((resolve) => setTimeout(resolve, 100));
    assert.equal(await cdp.evaluate("document.activeElement === window.thermalEditing && document.activeElement.value === 'R440 lab'"), true);
    await cdp.evaluate("document.querySelector('[data-machine-action=details][data-machine-id=other]').click(); document.getElementById('machine-thermal-tab').click()");
    await until(() => cdp.evaluate("document.querySelector('.thermal-toolbar h2').textContent === 'Other · Temperatures'"), "other machine");
    await cdp.evaluate("document.querySelector('[data-machine-action=details][data-machine-id=r440]').click()");
    await until(() => cdp.evaluate("document.querySelector('[aria-label=\"Layout title\"]')?.value === 'R440 lab' && !document.querySelector('.thermal-editor').hidden"), "draft retained across machines");
    await cdp.evaluate("const alias = document.querySelector('.thermal-sensor-row[data-sensor-id=\"hwmon:platform/coretemp.0:temp1\"] [aria-label=\"Probe label\"]'); alias.value = '<img src=x onerror=window.thermalXss=true>'; alias.dispatchEvent(new Event('input', {bubbles:true})); document.querySelector('.thermal-marker').focus()");
    await cdp.send("Input.dispatchKeyEvent", { type: "keyDown", key: "ArrowRight", code: "ArrowRight" });
    await cdp.send("Input.dispatchKeyEvent", { type: "keyUp", key: "ArrowRight", code: "ArrowRight" });
    assert.equal(await cdp.evaluate("document.querySelector('[data-position-group] [data-axis=x]').value"), "65");
    await cdp.evaluate("document.querySelector('.thermal-editor button[type=submit]').click()");
    await until(() => cdp.evaluate("document.querySelector('.thermal-status').textContent === 'Layout saved for this computer.'"), "saved layout");
    assert.equal(saves.length, 1);
    assert.equal(saves[0].id, "r440");
    assert.equal(saves[0].expected_revision, "new");
    assert.equal(saves[0].layout.title, "R440 lab");
    assert.equal(saves[0].layout.groups[0].x, 65);
    assert.equal(saves[0].layout.groups[0].sensors[0].label, "<img src=x onerror=window.thermalXss=true>");
    assert.equal(await cdp.evaluate("Boolean(window.thermalXss) || Boolean(document.querySelector('.thermal-screen img'))"), false);
    assert.equal(layouts.has("other"), false);
    const desktop = await cdp.send("Page.captureScreenshot", { format: "png" });
    await writeFile(join(tmpdir(), "atmux-thermal-desktop.png"), Buffer.from(desktop.data, "base64"));
    await cdp.evaluate("document.getElementById('temperature-unit').value='c'; document.getElementById('temperature-unit').dispatchEvent(new Event('change'))");
    assert.equal(await cdp.evaluate("document.querySelector('.thermal-marker-value').textContent.endsWith('°C')"), true);
    // Reload proves the global unit preference persists and metadata is fetched from the owner.
    await cdp.send("Page.navigate", { url });
    await until(() => cdp.evaluate("document.getElementById('overview-status').textContent === 'Live'"), "reloaded overview");
    await cdp.evaluate("document.getElementById('machine-thermal-tab').click()");
    await until(() => cdp.evaluate("document.querySelector('.thermal-toolbar h2')?.textContent === 'R440 lab · Temperatures'"), "saved layout restored");
    assert.equal(await cdp.evaluate("document.querySelector('.thermal-marker-value').textContent.endsWith('°C') && document.getElementById('temperature-unit').value==='c'"), true);
    await cdp.evaluate("document.getElementById('temperature-unit').value='f'; document.getElementById('temperature-unit').dispatchEvent(new Event('change'))");
    assert.equal(await cdp.evaluate("document.querySelector('.thermal-marker-value').textContent.endsWith('°F')"), true);
    temperatures.push({ id: "extra", label: "New sensor", celsius: 22 }); broadcast();
    await until(() => cdp.evaluate("!document.querySelector('.thermal-unassigned').hidden"), "new unassigned sensor stays visible");
    assert.equal(await cdp.evaluate("document.querySelector('.thermal-unassigned').textContent.includes('New sensor')"), true);
    conflict = true;
    await cdp.evaluate("[...document.querySelectorAll('.thermal-toolbar button')].find(b => b.textContent === 'Customize layout').click(); const input = document.querySelector('[aria-label=\"Layout title\"]'); input.value = 'Unsaved conflict'; input.dispatchEvent(new Event('input')); document.querySelector('.thermal-editor button[type=submit]').click()");
    await until(() => cdp.evaluate("document.querySelector('.thermal-status').textContent.includes('Another browser')"), "conflict displayed");
    assert.equal(await cdp.evaluate("document.querySelector('[aria-label=\"Layout title\"]').value"), "Unsaved conflict");
    await cdp.evaluate("[...document.querySelectorAll('.thermal-editor button')].find(b => b.textContent === 'Cancel').click()");
    await cdp.send("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 1, mobile: true });
    assert.equal(await cdp.evaluate("document.documentElement.scrollWidth <= 390"), true);
    await cdp.evaluate("document.querySelector('.thermal-marker').click()");
    const mobile = await cdp.send("Page.captureScreenshot", { format: "png" });
    await writeFile(join(tmpdir(), "atmux-thermal-mobile.png"), Buffer.from(mobile.data, "base64"));
    conflict = false; holdSaves = true;
    await cdp.evaluate("[...document.querySelectorAll('.thermal-toolbar button')].find(b => b.textContent === 'Customize layout').click(); const awayInput = document.querySelector('[aria-label=\"Layout title\"]'); awayInput.value = 'R440 saved while away'; awayInput.dispatchEvent(new Event('input')); document.querySelector('.thermal-editor button[type=submit]').click()");
    await until(() => pendingSaves.length === 1, "owner holding save response");
    await cdp.evaluate("document.querySelector('[data-machine-action=details][data-machine-id=other]').click(); document.getElementById('machine-thermal-tab').click()");
    await until(() => cdp.evaluate("document.querySelector('.thermal-toolbar h2').textContent === 'Other · Temperatures'"), "leave while saving");
    pendingSaves.shift()(); holdSaves = false;
    await cdp.evaluate("new Promise(resolve => setTimeout(resolve, 100))");
    await cdp.evaluate("document.querySelector('[data-machine-action=details][data-machine-id=r440]').click()");
    await until(() => cdp.evaluate("document.querySelector('.thermal-toolbar h2').textContent === 'R440 saved while away · Temperatures' && document.querySelector('.thermal-editor').hidden"), "completed save does not revive stale draft");
    assert.equal(saves.at(-1).id, "r440");
    machines[0].online = false; broadcast();
    await until(() => cdp.evaluate("document.querySelector('.thermal-toolbar .meta').textContent.includes('Offline')"), "offline readings labelled");
    assert.equal(await cdp.evaluate("[...document.querySelectorAll('.thermal-toolbar button')].find(b => b.textContent === 'Customize layout').disabled"), true);
  } finally {
    cdp?.socket.close();
    if (browser && browser.exitCode === null) { const exited = once(browser, "exit"); browser.kill("SIGTERM"); await exited; }
    for (const response of streams) response.end();
    if (server.listening) { const closed = once(server, "close"); server.close(); server.closeAllConnections(); await closed; }
    await rm(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  }
});
