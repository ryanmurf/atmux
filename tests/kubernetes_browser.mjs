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

test("Kubernetes page filters namespaces, preserves inspector/logs and stops hidden polling", { timeout: 60_000 }, async () => {
  const profile = await mkdtemp(join(process.env.ATMUX_BROWSER_TMPDIR || tmpdir(), "atmux-kubernetes-browser-"));
  const files = new Map(await Promise.all(["index.html", "app.css", "app.js", "thermal.js", "work.js", "kubernetes.js", "kubernetes.css"].map(async (name) => [name, await readFile(new URL(`../web/${name}`, import.meta.url))])));
  const streams = new Set(), calls = [], logCalls = [];
  const machines = [
    { id:"tron",label:"Tron",kind:"remote",online:true,sessions:0,kubernetes:true,metrics:{} },
    { id:"max",label:"Max",kind:"remote",online:true,sessions:0,kubernetes:true,metrics:{} },
    { id:"r440",label:"R440",kind:"remote",online:true,sessions:0,metrics:{} },
  ];
  const container = { name:"api",image:"registry.example/api:v2",status:"CrashLoopBackOff",restarts:4,init:false,ready:false,cpu_millicores:100,memory_bytes:134217728,request_cpu_millicores:250,request_memory_bytes:268435456,limit_cpu_millicores:1000,limit_memory_bytes:536870912 };
  const pod = { uid:"pod-1",namespace:"apps",name:"api-7df689-abc",owner:"ReplicaSet / api-7df689",phase:"Running",status:"CrashLoopBackOff",healthy:false,ready:0,total:1,restarts:4,created_at:"2026-11-15T10:00:00Z",message:"Back-off restarting container",cpu_millicores:100,memory_bytes:134217728,containers:[container] };
  const data = { enabled:true,node:"tron",observed_at_ms:Date.now(),stale:false,note:null,metrics_available:true,truncated:false,pods:[pod,{...pod,uid:"pod-2",namespace:"kube-system",name:"dns-abc",owner:"ReplicaSet / dns",healthy:true,status:"Running",ready:1,restarts:0},{...pod,uid:"pod-3",name:"worker-complete",phase:"Succeeded",healthy:true,status:"Completed",restarts:0,cpu_millicores:null,memory_bytes:null}] };
  let revision=1, fail=false;
  const broadcast=()=>{revision++;for(const response of streams) response.write(`event: sessions.snapshot\ndata: ${JSON.stringify({revision,sessions:[],machines,health:null})}\n\n`);};
  const server=createServer((request,response)=>{
    const url=new URL(request.url,"http://fixture"), path=url.pathname;
    const json=(code,value)=>response.writeHead(code,{"Content-Type":"application/json"}).end(JSON.stringify(value));
    if(path==="/" || files.has(path.slice(1))) {
      const file=path==="/"?"index.html":path.slice(1);response.writeHead(200,{"Content-Type":file.endsWith(".js")?"text/javascript":file.endsWith(".css")?"text/css":"text/html"}).end(files.get(file));return;
    }
    if(path==="/api/v1/events") {response.writeHead(200,{"Content-Type":"text/event-stream"});streams.add(response);request.on("close",()=>streams.delete(response));response.write(`event: sessions.snapshot\ndata: ${JSON.stringify({revision,sessions:[],machines,health:null})}\n\n`);return;}
    if(path==="/api/v1/sessions") return json(200,{revision,sessions:[],machines,health:null});
    if(path.endsWith("/kubernetes/logs")){logCalls.push(request.url);return json(200,{text:"<script>window.hostileLog=true</script>\nservice starting",truncated:false});}
    if(path.endsWith("/kubernetes")){calls.push(path);return json(fail?503:200,fail?{error:"unavailable"}:{...data,node:path.includes("/max/")?"max":"tron"});}
    if(path==="/api/v1/fleet/update") return json(200,[]);
    if(path==="/api/v1/fleet/quick-resume") return json(200,[]);
    if(path.endsWith("/restart")) return json(200,{available:false});
    return json(404,{error:"fixture route not found"});
  });
  server.listen(0,"127.0.0.1");await once(server,"listening");
  const chrome=spawn(process.env.CHROME_BIN||"/opt/google/chrome/chrome",["--headless=new","--no-sandbox","--disable-dev-shm-usage","--remote-debugging-port=0",`--user-data-dir=${profile}`,"about:blank"],{stdio:["ignore","ignore","pipe"]});
  let output="", endpoint;
  chrome.stderr.on("data",chunk=>{output+=chunk;endpoint=/DevTools listening on (ws:\/\/\S+)/.exec(output)?.[1];});
  let cdp;
  try {
    await until(()=>endpoint,"Chrome debugger");cdp=await connect(endpoint);
    await cdp.send("Page.enable");
    await cdp.send("Page.addScriptToEvaluateOnNewDocument",{source:"const realTimeout=window.setTimeout;window.setTimeout=(fn,ms,...args)=>realTimeout(fn,ms===15000?180:ms,...args);"});
    await cdp.send("Emulation.setDeviceMetricsOverride",{width:1440,height:1100,deviceScaleFactor:1,mobile:false});
    await cdp.send("Page.navigate",{url:`http://127.0.0.1:${server.address().port}/?machine=tron`});
    await until(()=>cdp.evaluate("document.getElementById('overview-status').textContent==='Live'"),"live console");
    assert.equal(calls.length,0,"no Kubernetes calls before opening its tab");
    await cdp.evaluate("document.getElementById('machine-kubernetes-tab').click()");
    await until(()=>cdp.evaluate("document.querySelectorAll('.kube-pods tbody tr:not(.kube-inspector-row)').length===2"),"active pod rows");
    await cdp.evaluate("document.querySelector('.kube-finished input').click()");
    assert.equal(await cdp.evaluate("document.querySelectorAll('.kube-pods tbody tr:not(.kube-inspector-row)').length"),3);
    await cdp.evaluate("document.querySelector('.kube-finished input').click()");
    assert.equal(await cdp.evaluate("document.querySelector('.kube-pod-name').textContent"),pod.name);
    await cdp.evaluate("[...document.querySelectorAll('.kube-namespace')].find(b=>b.dataset.kubeNamespace==='apps').click()");
    assert.equal(await cdp.evaluate("document.querySelectorAll('.kube-pods tbody tr:not(.kube-inspector-row)').length"),1);
    await cdp.evaluate("document.querySelector('.kube-pod-name').click()");
    await until(()=>cdp.evaluate("!document.querySelector('.kube-detail').hidden"),"pod inspector");
    await cdp.evaluate("document.querySelector('.kube-log-actions button').click()");
    await until(()=>cdp.evaluate("!document.querySelector('.kube-logs').hidden"),"recent logs");
    assert.equal(logCalls.length,1);assert.match(logCalls[0],/uid=pod-1/);
    assert.equal(await cdp.evaluate("window.hostileLog===undefined && document.querySelector('.kube-logs').textContent.includes('<script>')"),true);
    await cdp.evaluate("document.querySelector('.kube-tools input').focus();window.savedSearch=document.activeElement;window.savedLog=document.querySelector('.kube-logs')");
    data.pods[0].cpu_millicores=333;
    await until(()=>cdp.evaluate("document.querySelector('.kube-pods tbody tr td:nth-child(5)').textContent==='333m'"),"refreshed metrics");
    assert.equal(await cdp.evaluate("document.activeElement===window.savedSearch && document.querySelector('.kube-logs')===window.savedLog"),true);
    const screenshotDir=process.env.ATMUX_BROWSER_SCREENSHOTS;
    if(screenshotDir) {const shot=await cdp.send("Page.captureScreenshot",{format:"png"});await writeFile(join(screenshotDir,"kubernetes-desktop.png"),Buffer.from(shot.data,"base64"));}
    await cdp.send("Emulation.setDeviceMetricsOverride",{width:390,height:844,deviceScaleFactor:1,mobile:true});
    assert.equal(await cdp.evaluate("document.documentElement.scrollWidth<=390 && getComputedStyle(document.querySelector('.kube-namespace-select')).display!=='none'"),true);
    if(screenshotDir) {const shot=await cdp.send("Page.captureScreenshot",{format:"png"});await writeFile(join(screenshotDir,"kubernetes-mobile.png"),Buffer.from(shot.data,"base64"));}
    fail=true;
    await until(()=>cdp.evaluate("document.querySelector('.kube-notice').textContent.includes('Could not refresh')"),"stale notice");
    assert.equal(await cdp.evaluate("document.querySelectorAll('.kube-pods tbody tr:not(.kube-inspector-row)').length"),1);
    fail=false;
    await cdp.evaluate("Object.defineProperty(document,'hidden',{configurable:true,value:true});document.dispatchEvent(new Event('visibilitychange'))");
    const hiddenCalls=calls.length;await new Promise(resolve=>setTimeout(resolve,500));assert.equal(calls.length,hiddenCalls,"hidden tab must not poll");
    await cdp.evaluate("Object.defineProperty(document,'hidden',{configurable:true,value:false});document.dispatchEvent(new Event('visibilitychange'))");
    await until(()=>calls.length>hiddenCalls,"resume visible polling");
    await cdp.evaluate("document.querySelector('[data-machine-id=r440][data-machine-action=details]').click()");
    assert.equal(await cdp.evaluate("document.getElementById('machine-kubernetes-tab').hidden"),true);
    const closedCalls=calls.length;await new Promise(resolve=>setTimeout(resolve,500));assert.equal(calls.length,closedCalls,"leaving machine must stop polling");
    await cdp.evaluate("document.querySelector('[data-machine-id=max][data-machine-action=details]').click();document.getElementById('machine-kubernetes-tab').click()");
    await until(()=>cdp.evaluate("document.querySelector('.kube-header p').textContent==='Workloads on max'"),"other machine scope");
    machines[1].online=false;broadcast();
    await until(()=>cdp.evaluate("document.querySelector('.kube-notice').textContent.includes('offline')"),"offline notice");
    const offlineCalls=calls.length;await new Promise(resolve=>setTimeout(resolve,500));assert.equal(calls.length,offlineCalls,"offline node must not poll");
  } finally {
    cdp?.socket.close();const exited=once(chrome,"exit");chrome.kill();await exited;for(const response of streams) response.end();server.closeAllConnections();await new Promise(resolve=>server.close(resolve));await rm(profile,{recursive:true,force:true,maxRetries:5,retryDelay:100});
  }
});
