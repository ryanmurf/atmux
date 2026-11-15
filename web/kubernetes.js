"use strict";

(function (root) {
  const REFRESH_MS = 15_000;
  const cpu = (value) => Number.isFinite(value) ? `${value < 10 ? value.toFixed(1) : Math.round(value)}m` : "—";
  const memory = (value) => Number.isFinite(value) ? value >= 1024 ** 3 ? `${(value / 1024 ** 3).toFixed(1)} GiB` : `${Math.round(value / 1024 ** 2)} MiB` : "—";
  const finished = (pod) => pod.phase === "Succeeded" || pod.phase === "Failed";
  function age(value, now = Date.now()) {
    const parsed = Date.parse(value);
    if (!Number.isFinite(parsed)) return "—";
    const seconds = Math.max(0, Math.floor((now - parsed) / 1000));
    return seconds < 60 ? `${seconds}s` : seconds < 3600 ? `${Math.floor(seconds / 60)}m` : seconds < 86400 ? `${Math.floor(seconds / 3600)}h` : `${Math.floor(seconds / 86400)}d`;
  }
  function namespaces(pods) {
    const groups = new Map();
    for (const pod of pods) {
      const group = groups.get(pod.namespace) || { name: pod.namespace, total: 0, healthy: 0, issues: 0 };
      group.total++; group.healthy += Number(Boolean(pod.healthy)); group.issues += Number(!pod.healthy);
      groups.set(group.name, group);
    }
    return [...groups.values()].sort((a, b) => b.issues - a.issues || a.name.localeCompare(b.name));
  }
  function filterPods(pods, namespace = "", search = "", issuesOnly = false) {
    const query = search.trim().toLowerCase();
    return pods.filter((pod) => (!namespace || pod.namespace === namespace)
      && (!issuesOnly || !pod.healthy)
      && (!query || `${pod.name} ${pod.namespace} ${pod.owner || ""} ${pod.status}`.toLowerCase().includes(query)))
      .sort((a, b) => Number(a.healthy) - Number(b.healthy) || b.restarts - a.restarts || a.namespace.localeCompare(b.namespace) || a.name.localeCompare(b.name));
  }

  function create(host, request) {
    const node = (tag, className = "", text = "") => {
      const element = document.createElement(tag); element.className = className; element.textContent = text; return element;
    };
    const button = (label, action, className = "subtle") => {
      const element = node("button", className, label); element.type = "button"; element.addEventListener("click", action); return element;
    };
    let machine = null, data = null, timer = null, controller = null, sequence = 0;
    let logController = null, logSequence = 0, selectedUid = null, inspectorUid = null, namespace = "", search = "", issuesOnly = false;
    let loading = false, failure = "", includeFinished = false;
    const rows = new Map();
    const header = node("header", "kube-header");
    const heading = node("div");
    const title = node("h2", "", "Kubernetes");
    const scope = node("p", "meta"); heading.append(title, scope);
    const timing = node("span", "meta kube-timing");
    const refresh = button("Refresh", () => void load());
    header.append(heading, timing, refresh);
    const notice = node("p", "kube-notice"); notice.setAttribute("role", "status"); notice.hidden = true;
    const health = button("", () => { issuesOnly = !issuesOnly; paint(); }, "kube-health");
    const workspace = node("div", "kube-workspace");
    const rail = node("nav", "kube-namespaces"); rail.setAttribute("aria-label", "Kubernetes namespaces");
    const mobile = node("select", "kube-namespace-select"); mobile.setAttribute("aria-label", "Kubernetes namespace");
    mobile.addEventListener("change", () => { namespace = mobile.value; paint(); });
    const content = node("div", "kube-content");
    const tools = node("div", "kube-tools");
    const searchInput = node("input"); searchInput.type = "search"; searchInput.placeholder = "Find a pod, controller, or status…";
    searchInput.setAttribute("aria-label", "Search Kubernetes pods"); searchInput.maxLength = 256;
    searchInput.addEventListener("input", () => { search = searchInput.value; paintPods(); });
    const count = node("span", "meta"); count.setAttribute("role", "status");
    const finishedLabel = node("label", "kube-finished");
    const finishedInput = node("input"); finishedInput.type = "checkbox";
    finishedInput.addEventListener("change", () => { includeFinished = finishedInput.checked; paint(); });
    finishedLabel.append(finishedInput, document.createTextNode("Include finished pods"));
    tools.append(searchInput, finishedLabel, count);
    const scroll = node("div", "kube-table-scroll");
    const table = node("table", "kube-pods"); table.setAttribute("aria-label", "Pods assigned to this node");
    const head = node("thead"), headRow = node("tr");
    for (const label of ["Pod", "Status", "Ready", "Restarts", "CPU", "Memory", "Age"]) { const th = node("th", "", label); th.scope = "col"; headRow.append(th); }
    head.append(headRow); const body = node("tbody"); table.append(head, body); scroll.append(table);
    const empty = node("p", "kube-empty"); empty.hidden = true;
    const inspector = node("section", "kube-detail"); inspector.hidden = true; inspector.setAttribute("aria-label", "Pod details");
    const inspectorRow = node("tr", "kube-inspector-row"), inspectorCell = node("td"); inspectorCell.colSpan = 7;
    inspectorCell.append(inspector); inspectorRow.append(inspectorCell);
    content.append(tools, scroll, empty); workspace.append(rail, content);
    host.replaceChildren(header, notice, health, mobile, workspace);

    function clearTimer() { clearTimeout(timer); timer = null; }
    function cancelLogs() { logSequence++; logController?.abort(); logController = null; }
    function show(next) {
      if (next?.id === machine?.id && next?.online === machine?.online) { machine = next; return; }
      const changed = next?.id !== machine?.id;
      machine = next; sequence++; controller?.abort(); controller = null; clearTimer(); cancelLogs(); loading = false;
      if (changed) {
        data = null; failure = ""; selectedUid = null; inspectorUid = null; namespace = ""; search = ""; issuesOnly = false; includeFinished = false; finishedInput.checked = false;
        searchInput.value = ""; rows.clear(); body.replaceChildren(); inspector.replaceChildren(); inspector.hidden = true;
      }
      if (!machine) return;
      paint();
      if (machine.online !== false && !document.hidden) void load();
    }
    async function load() {
      if (!machine || machine.online === false || document.hidden || loading) return;
      clearTimer(); loading = true; refresh.disabled = true;
      const id = machine.id, ticket = ++sequence;
      controller = new AbortController();
      try {
        const snapshot = await request(`/api/v1/machines/${encodeURIComponent(id)}/kubernetes`, { signal: controller.signal });
        if (ticket !== sequence || machine?.id !== id) return;
        data = snapshot; failure = ""; paint();
      } catch (error) {
        if (ticket !== sequence || error.name === "AbortError") return;
        failure = error.status === 404 ? "This machine needs an atmux update to show Kubernetes workloads." : "Could not refresh Kubernetes. Last available readings are shown below.";
        paint();
      } finally {
        if (ticket === sequence) {
          loading = false; refresh.disabled = machine?.online === false;
          if (machine && machine.online !== false && !document.hidden) timer = setTimeout(() => void load(), REFRESH_MS);
        }
      }
    }
    function paint() {
      if (!machine) return;
      scope.textContent = `Workloads on ${data?.node || machine.label || machine.id}`;
      refresh.disabled = loading || machine.online === false;
      const stale = machine.online === false || data?.stale || Boolean(failure);
      timing.textContent = data?.observed_at_ms ? `${stale ? "Last received" : "Updated"} ${new Date(data.observed_at_ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" })}` : "Waiting for readings";
      notice.textContent = machine.online === false ? "This machine is offline. Showing its last available Kubernetes readings." : failure || data?.note || "";
      notice.dataset.stale = String(stale); notice.hidden = !notice.textContent;
      if (data && !data.enabled) { notice.textContent = "Kubernetes inspection is not enabled on this computer."; notice.hidden = false; }
      if (data?.truncated) { notice.textContent += " This is a partial pod list; totals cover only the displayed sample."; notice.hidden = false; }
      const allPods = data?.pods || [], pods = allPods.filter((p) => includeFinished || !finished(p));
      const groups = namespaces(pods), issues = pods.filter((p) => !p.healthy && !finished(p)).length;
      const active = allPods.filter((p) => !finished(p)).length;
      const failed = allPods.filter((p) => p.phase === "Failed").length;
      health.textContent = data?.observed_at_ms ? `${issues ? `${issues} pod${issues === 1 ? " needs" : "s need"} attention` : "No active workload issues"}${stale ? " in last readings" : ""} · ${active} active pods · ${groups.length} namespaces${includeFinished && failed ? ` · ${failed} finished with failures` : ""}` : "Loading Kubernetes workloads…";
      if (data?.enabled === false) health.textContent = "Kubernetes unavailable";
      health.dataset.level = issues ? "warning" : "normal"; health.setAttribute("aria-pressed", String(issuesOnly));
      health.title = "Show only pods that need attention"; health.disabled = !data?.observed_at_ms;
      if (namespace && !groups.some((g) => g.name === namespace)) namespace = "";
      const focused = document.activeElement?.dataset.kubeNamespace;
      const all = { name: "", total: pods.length, healthy: pods.length - issues, issues };
      rail.replaceChildren(node("h3", "", "Namespaces")); mobile.replaceChildren();
      for (const group of [all, ...groups]) {
        const label = group.name || "All namespaces";
        const item = button("", () => { namespace = group.name; paint(); }, "kube-namespace");
        item.dataset.kubeNamespace = group.name; item.setAttribute("aria-pressed", String(namespace === group.name));
        const name = node("span", "kube-namespace-name", label), tally = node("span", "kube-namespace-count", `${group.healthy}/${group.total}`);
        tally.title = "Healthy or completed pods / all pods";
        const strip = node("span", "kube-readiness"); const fill = node("span"); fill.style.width = `${group.total ? 100 * group.healthy / group.total : 0}%`; strip.append(fill);
        item.append(name, tally, strip); rail.append(item);
        const option = node("option", "", `${label} (${group.total})`); option.value = group.name; mobile.append(option);
      }
      mobile.value = namespace;
      if (focused !== undefined) [...rail.querySelectorAll("button")].find((b) => b.dataset.kubeNamespace === focused)?.focus();
      paintPods();
    }
    function paintPods() {
      const pods = filterPods((data?.pods || []).filter((p) => (includeFinished || !finished(p)) && (!issuesOnly || !finished(p))), namespace, search, issuesOnly);
      count.textContent = `${pods.length} pod${pods.length === 1 ? "" : "s"}${issuesOnly ? " needing attention" : ""}`;
      const shown = new Set(pods.map((pod) => pod.uid));
      for (const [uid, row] of rows) if (!shown.has(uid)) { row.tr.remove(); rows.delete(uid); }
      let cursor = body.firstChild;
      if (cursor === inspectorRow) cursor = cursor.nextSibling;
      for (const pod of pods) {
        let row = rows.get(pod.uid);
        if (!row) {
          const tr = node("tr"), cells = Array.from({ length: 7 }, () => node("td")); tr.append(...cells);
          const open = button(pod.name, () => { selectedUid = selectedUid === pod.uid ? null : pod.uid; paintPods(); }, "kube-pod-name");
          const secondary = node("small", "kube-pod-secondary"); cells[0].append(open, secondary);
          row = { tr, cells, open, secondary }; rows.set(pod.uid, row);
        }
        row.open.textContent = pod.name; row.open.setAttribute("aria-expanded", String(selectedUid === pod.uid));
        row.open.setAttribute("aria-controls", "kubernetes-pod-detail");
        row.secondary.textContent = [pod.namespace, pod.owner].filter(Boolean).join(" · ");
        row.tr.dataset.issue = String(!pod.healthy); row.tr.dataset.selected = String(selectedUid === pod.uid);
        [pod.status, `${pod.ready}/${pod.total}`, String(pod.restarts), cpu(pod.cpu_millicores), memory(pod.memory_bytes), age(pod.created_at)].forEach((value, index) => { row.cells[index + 1].textContent = value; });
        if (row.tr !== cursor) body.insertBefore(row.tr, cursor); cursor = row.tr.nextSibling;
        if (cursor === inspectorRow) cursor = cursor.nextSibling;
      }
      scroll.hidden = !pods.length; empty.hidden = Boolean(pods.length);
      empty.textContent = !data?.observed_at_ms ? "Workload readings will appear here when this machine responds." : namespace || search || issuesOnly ? "No pods match these filters." : "No pods are assigned to this node. Unscheduled pods and pods on other nodes are outside this computer view.";
      const selected = shown.has(selectedUid) ? data?.pods?.find((p) => p.uid === selectedUid) : null;
      paintInspector(selected);
      if (selected) {
        const selectedRow = rows.get(selected.uid).tr;
        if (inspectorRow.previousSibling !== selectedRow) selectedRow.after(inspectorRow);
      } else inspectorRow.remove();
    }
    let containerViews = new Map(), inspectorTitle, inspectorMeta, inspectorMessage;
    function paintInspector(pod) {
      inspector.id = "kubernetes-pod-detail";
      if (!pod) { inspector.hidden = true; inspectorUid = null; cancelLogs(); return; }
      inspector.hidden = false;
      if (inspectorUid !== pod.uid) {
        cancelLogs(); inspectorUid = pod.uid; containerViews = new Map();
        const detailHead = node("div", "kube-detail-head"); inspectorTitle = node("h3");
        detailHead.append(inspectorTitle, button("Close details", () => { selectedUid = null; paintPods(); rows.get(pod.uid)?.open.focus(); }));
        inspectorMeta = node("p", "meta"); inspectorMessage = node("p", "kube-reason");
        const containers = node("div", "kube-containers");
        for (const container of pod.containers) {
          const card = node("section", "kube-container");
          const label = node("h4", "", `${container.name}${container.init ? " (init)" : ""}`);
          const image = node("p", "kube-image"), stats = node("p", "kube-container-stats"), budget = node("p", "meta"), reason = node("p", "kube-reason");
          const logStatus = node("span", "meta"); logStatus.setAttribute("role", "status");
          const logOutput = node("pre", "kube-logs"); logOutput.hidden = true; logOutput.tabIndex = 0;
          logOutput.setAttribute("aria-label", `Recent logs for ${container.name}`);
          const logs = button("Recent logs", () => void readLogs(pod, container, logs, logStatus, logOutput));
          const actions = node("div", "kube-log-actions"); actions.append(logs, logStatus);
          card.append(label, image, stats, budget, reason, actions, logOutput); containers.append(card);
          containerViews.set(container.name, { image, stats, budget, reason, logs });
        }
        inspector.replaceChildren(detailHead, inspectorMeta, inspectorMessage, containers);
      }
      inspectorTitle.textContent = pod.name;
      inspectorMeta.textContent = `${pod.namespace} · ${pod.owner || "Standalone pod"} · ${pod.status}`;
      inspectorMessage.textContent = pod.message || ""; inspectorMessage.hidden = !pod.message;
      for (const container of pod.containers) {
        const view = containerViews.get(container.name); if (!view) continue;
        view.image.textContent = container.image;
        view.stats.textContent = `${container.status} · ${container.restarts} restarts · CPU ${cpu(container.cpu_millicores)} · Memory ${memory(container.memory_bytes)}`;
        view.budget.textContent = `Requests: ${cpu(container.request_cpu_millicores)} CPU / ${memory(container.request_memory_bytes)} memory. Limits: ${cpu(container.limit_cpu_millicores)} CPU / ${memory(container.limit_memory_bytes)} memory.`;
        view.reason.textContent = container.message || ""; view.reason.hidden = !container.message;
        view.logs.disabled = machine?.online === false || Boolean(data?.stale);
      }
    }
    async function readLogs(pod, container, trigger, status, output) {
      cancelLogs(); const ticket = ++logSequence, id = machine?.id;
      logController = new AbortController();
      trigger.disabled = true; status.textContent = "Loading recent logs…";
      try {
        const query = new URLSearchParams({ namespace: pod.namespace, pod: pod.name, container: container.name, uid: pod.uid });
        const result = await request(`/api/v1/machines/${encodeURIComponent(id)}/kubernetes/logs?${query}`, { signal: logController.signal });
        if (ticket !== logSequence || machine?.id !== id || selectedUid !== pod.uid) return;
        output.textContent = result.text || "No log lines available."; output.hidden = false;
        status.textContent = result.truncated ? "Latest 100 lines · limited to 32 KiB" : "Latest 100 lines";
        trigger.textContent = "Reload logs";
      } catch (error) {
        if (ticket !== logSequence || error.name === "AbortError") return;
        status.textContent = error.status === 409 ? "This pod changed. Refresh the workload list." : "Logs unavailable. Check this container and its log permissions.";
      } finally { if (ticket === logSequence) trigger.disabled = false; }
    }
    document.addEventListener("visibilitychange", () => {
      clearTimer();
      if (document.hidden) { sequence++; controller?.abort(); cancelLogs(); loading = false; }
      else if (machine) void load();
    });
    return { show };
  }
  const api = { create, namespaces, filterPods, cpu, memory, age, finished };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  root.AtmuxKubernetes = api;
})(globalThis);
