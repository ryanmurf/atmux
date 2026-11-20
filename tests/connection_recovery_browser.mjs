import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

async function until(predicate, label) {
  const deadline = Date.now() + 10_000;
  while (Date.now() < deadline) {
    if (await predicate()) return;
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  throw new Error(`Timed out: ${label}`);
}

test("mobile restores Send and streams without reload; transient menu loss keeps answer drafts", { timeout: 60_000 }, async () => {
  const profile = await mkdtemp(join(process.env.ATMUX_BROWSER_TMPDIR || tmpdir(), "atmux-connection-browser-"));
  const files = new Map(await Promise.all(["index.html", "app.js", "app.css", "thermal.js", "work.js", "kubernetes.js", "kubernetes.css"].map(async (name) => [name, await readFile(new URL(`../web/${name}`, import.meta.url))])));
  const menu = { id: "a".repeat(16), prompt: "Which fruit?", selected: 0, hint: "Esc to cancel", options: [{ label: "Apple", number: 1 }, { label: "Pear", number: 2 }, { label: "Type something", number: 3, text_entry: true }] };
  const session = { id: "fixture~%1", machine: "fixture", name: "fixture-agent", agent: "claude", status: "waiting", instance_id: `pane-v1-${"a".repeat(64)}`, path: "/fixture", choice: menu };
  const machine = { id: "fixture", kind: "local", label: "Fixture", online: true };
  let revision = 1, connections = 0, hold = false;
  const streams = new Set(), deliveries = [], held = [];
  const snapshot = () => ({ revision, sessions: [session], machines: [machine], health: null });
  const broadcast = () => { revision++; for (const response of streams) response.write(`event: sessions.snapshot\ndata: ${JSON.stringify(snapshot())}\n\n`); };
  const server = createServer(async (request, response) => {
    const path = new URL(request.url, "http://fixture").pathname;
    const json = (value) => response.writeHead(200, { "Content-Type": "application/json" }).end(JSON.stringify(value));
    if (path === "/api/v1/events") {
      connections++; streams.add(response); request.on("close", () => streams.delete(response));
      response.writeHead(200, { "Content-Type": "text/event-stream" });
      response.write(`event: sessions.snapshot\ndata: ${JSON.stringify(snapshot())}\n\n`); return;
    }
    if (path.endsWith("/events")) {
      response.writeHead(200, { "Content-Type": "text/event-stream" });
      response.write('event: pane.snapshot\ndata: {"revision":1,"content":"❯","content_hash":"a"}\n\n'); return;
    }
    if (request.method === "POST" && /\/(messages|image-messages|choice)$/.test(path)) {
      let body = ""; for await (const chunk of request) body += chunk;
      deliveries.push({ path, body: JSON.parse(body) });
      if (hold) { held.push(response); return; }
      response.writeHead(204).end(); return;
    }
    if (path === "/api/v1/sessions") return json(snapshot());
    if (path.endsWith("/transcript")) return json({ available: false, source: "claude", messages: [] });
    if (path.endsWith("/models")) return json({ harness: "claude", models: [], model_options: [], effort_options: [] });
    if (path.startsWith("/api/")) return json([]);
    const name = path === "/" ? "index.html" : path.slice(1);
    if (files.has(name)) {
      response.writeHead(200, { "Content-Type": name.endsWith("js") ? "text/javascript" : name.endsWith("css") ? "text/css" : "text/html" }).end(files.get(name)); return;
    }
    response.writeHead(404).end();
  });
  server.listen(0, "127.0.0.1"); await once(server, "listening");
  const chrome = spawn(process.env.CHROME_BIN || "google-chrome", ["--headless=new", "--no-sandbox", "--disable-dev-shm-usage", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
  let output = "", socket;
  chrome.stderr.on("data", (chunk) => { output += chunk; });
  try {
    await until(() => /DevTools listening on/.test(output), "Chrome");
    const endpoint = /DevTools listening on (ws:\/\/\S+)/.exec(output)[1];
    const target = await fetch(`http://${new URL(endpoint).host}/json/new?about:blank`, { method: "PUT" }).then((r) => r.json());
    socket = new WebSocket(target.webSocketDebuggerUrl); await once(socket, "open");
    const pending = new Map(); let id = 0;
    socket.addEventListener("message", ({ data }) => {
      const value = JSON.parse(data), request = pending.get(value.id);
      if (!request) return;
      pending.delete(value.id); clearTimeout(request.timer);
      if (value.error) request.reject(new Error(value.error.message)); else request.resolve(value.result);
    });
    const send = (method, params = {}) => new Promise((resolve, reject) => {
      const key = ++id, timer = setTimeout(() => { pending.delete(key); reject(new Error(`CDP timeout: ${method}`)); }, 10_000);
      pending.set(key, { resolve, reject, timer }); socket.send(JSON.stringify({ id: key, method, params }));
    });
    const evaluate = async (expression) => {
      const result = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
      if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails));
      return result.result.value;
    };
    await send("Page.enable");
    await send("Page.addScriptToEvaluateOnNewDocument", { source: "window.__clockOffset=0;const actualNow=Date.now;Date.now=()=>actualNow()+window.__clockOffset;window.__pageErrors=[];window.addEventListener('error',e=>window.__pageErrors.push(e.message));" });
    await send("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 1, mobile: true });
    await send("Page.navigate", { url: `http://127.0.0.1:${server.address().port}/?session=${encodeURIComponent(session.id)}` });
    await until(() => evaluate("!document.getElementById('choice-card').hidden"), "menu visible");
    await evaluate("document.querySelectorAll('.choice-option')[2].click();window.__answer=document.querySelector('.choice-text input');window.__option=document.querySelector('.choice-option');window.__answer.value='Banana';window.__answer.dispatchEvent(new Event('input'));window.__answer.focus()");
    session.choice = null; broadcast();
    await until(() => evaluate("document.querySelector('.choice-option').disabled"), "menu pending");
    assert.deepEqual(await evaluate("[document.getElementById('choice-card').hidden,document.querySelector('.choice-text input')===window.__answer,window.__answer.value,document.activeElement===window.__answer]"), [false, true, "Banana", true]);
    session.choice = menu; broadcast();
    await until(() => evaluate("!document.querySelector('.choice-option').disabled"), "menu recovered");
    assert.equal(await evaluate("document.querySelector('.choice-option')===window.__option && document.querySelector('.choice-text input')===window.__answer"), true);
    session.choice = null; broadcast();
    await until(() => evaluate("document.getElementById('choice-card').hidden"), "closed menu removed");

    hold = true;
    await evaluate("document.getElementById('message').value='uncertain send';document.getElementById('message').dispatchEvent(new Event('input'));document.getElementById('send').click()");
    await until(() => deliveries.length === 1, "held send");
    assert.equal(await evaluate("document.getElementById('send').disabled"), true);
    const beforeRestore = connections;
    await evaluate("window.__clockOffset+=31000;window.dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true}))");
    await until(() => evaluate("!document.getElementById('send').disabled && !document.getElementById('composer-status').hidden"), "Send recovers");
    await until(() => connections > beforeRestore, "restored overview reconnects");
    assert.equal(deliveries.length, 1, "uncertain delivery is never retried");
    assert.equal(await evaluate("document.getElementById('message').value"), "uncertain send");
    assert.match(await evaluate("document.getElementById('composer-status').textContent"), /could not be confirmed/);
    assert.equal(await evaluate("document.getElementById('composer-status').getBoundingClientRect().bottom<=document.getElementById('message').getBoundingClientRect().top"), true, "delivery warning stays above the field so Send remains adjacent to it");
    await evaluate("document.getElementById('message').value='newer draft';document.getElementById('message').dispatchEvent(new Event('input'))");
    for (const response of held.splice(0)) response.writeHead(204).end();
    await new Promise((resolve) => setTimeout(resolve, 100));
    assert.equal(await evaluate("document.getElementById('message').value"), "newer draft", "late success cannot clear a newer draft");
    hold = false;
    await evaluate("document.getElementById('send').click()");
    await until(() => deliveries.length === 2, "next send works");
    await until(() => evaluate("!document.getElementById('send').disabled && document.getElementById('message').value===''") , "acknowledged send clears");

    machine.online = false; broadcast();
    await until(() => evaluate("document.getElementById('message').disabled"), "stale offline state");
    machine.online = true;
    const beforeOnline = connections;
    await evaluate("window.dispatchEvent(new Event('online'))");
    await until(() => connections > beforeOnline, "network event reconnects");
    await until(() => evaluate("!document.getElementById('message').disabled && !document.getElementById('send').disabled"), "fresh owner state restores controls");

    hold = true;
    await evaluate(`{
      const file=new File([new Uint8Array([137,80,78,71,13,10,26,10])],'probe.png',{type:'image/png'});
      const event=new Event('paste',{bubbles:true,cancelable:true});
      Object.defineProperty(event,'clipboardData',{value:{files:[file]}});
      document.getElementById('message').dispatchEvent(event);
      document.getElementById('send').click();
    }`);
    await until(() => deliveries.length === 3, "held image send");
    await evaluate("window.__clockOffset+=31000;window.dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true}))");
    await until(() => evaluate("!document.getElementById('send').disabled"), "image send unlocks");
    assert.equal(await evaluate("document.querySelectorAll('.attachment-preview').length"), 1, "uncertain image remains attached");
    assert.equal(deliveries.length, 3);
    await evaluate("document.getElementById('attachment-clear').click()");

    session.choice = menu; broadcast();
    await until(() => evaluate("!document.getElementById('choice-card').hidden"), "menu returns");
    hold = true;
    await evaluate("document.querySelector('.choice-option').click()");
    await until(() => deliveries.length === 4, "held menu answer");
    await evaluate("window.__clockOffset+=31000;window.dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true}))");
    await until(() => evaluate("!document.querySelector('.choice-option').disabled && /could not be confirmed/.test(document.getElementById('choice-status').textContent)"), "menu answer unlocks");
    assert.equal(deliveries.length, 4);
    session.instance_id = `pane-v1-${"b".repeat(64)}`; session.choice = null; broadcast();
    await until(() => evaluate("document.getElementById('choice-card').hidden"), "pane replacement clears menu");
    assert.deepEqual(await evaluate("window.__pageErrors"), []);
  } finally {
    socket?.close();
    if (chrome.exitCode === null && chrome.signalCode === null) {
      const exited = once(chrome, "exit"), force = setTimeout(() => chrome.kill("SIGKILL"), 3000);
      chrome.kill("SIGTERM"); await exited; clearTimeout(force);
    }
    for (const response of streams) response.end();
    for (const response of held) response.end();
    server.closeAllConnections(); await new Promise((resolve) => server.close(resolve));
    await rm(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  }
});
