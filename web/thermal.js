"use strict";

// Independent of the session renderer: live snapshots update readings without
// replacing the focused marker, expanded probe lists or an in-progress editor.
(function (root) {
  const copy = (value) => JSON.parse(JSON.stringify(value));
  const clamp = (value) => Math.max(5, Math.min(95, value));
  const UNIT_STORAGE_KEY = "atmux.temperature-unit.v1";
  let temperatureUnit = "f";
  try { if (root.localStorage?.getItem(UNIT_STORAGE_KEY) === "c") temperatureUnit = "c"; } catch (_) { /* Keep the default in private browsing. */ }
  const getTemperatureUnit = () => temperatureUnit;
  function formatTemperature(value, unit = temperatureUnit) {
    if (!Number.isFinite(value)) return "Unavailable";
    const display = unit === "c" ? value : value * 9 / 5 + 32;
    return `${display.toFixed(1).replace(/\.0$/, "")}°${unit === "c" ? "C" : "F"}`;
  }
  function setTemperatureUnit(value) {
    temperatureUnit = value === "c" ? "c" : "f";
    try { root.localStorage?.setItem(UNIT_STORAGE_KEY, temperatureUnit); } catch (_) { /* Keep the preference in memory. */ }
    root.dispatchEvent?.(new Event("atmux-temperature-unit"));
  }
  root.addEventListener?.("storage", (event) => {
    if (event.key !== UNIT_STORAGE_KEY) return;
    temperatureUnit = event.newValue === "c" ? "c" : "f";
    root.dispatchEvent(new Event("atmux-temperature-unit"));
  });
  const degrees = formatTemperature;

  function readings(temperatures) {
    const counts = new Map();
    return (Array.isArray(temperatures) ? temperatures : []).filter((probe) => Number.isFinite(probe?.celsius)).map((probe) => {
      const label = String(probe.label || "Sensor");
      const occurrence = counts.get(label) || 0;
      counts.set(label, occurrence + 1);
      return { ...probe, label, id: probe.id || `label:${label}${occurrence ? `:${occurrence}` : ""}` };
    });
  }

  function level(probe) {
    if (!Number.isFinite(probe?.celsius)) return "unavailable";
    if (!Number.isFinite(probe.critical_celsius)) return "unknown";
    if (probe.celsius >= probe.critical_celsius) return "critical";
    return probe.celsius >= probe.critical_celsius - 10 ? "high" : "normal";
  }

  function groupStats(group, temperatures) {
    const current = new Map(readings(temperatures).map((probe) => [probe.id, probe]));
    const probes = group.sensors.map((binding) => {
      const probe = current.get(binding.id);
      return { ...probe, id: binding.id, label: binding.label || probe?.label || binding.id, source: probe?.label || binding.id };
    });
    const available = probes.filter((probe) => Number.isFinite(probe.celsius));
    const severity = ["unavailable", "unknown", "normal", "high", "critical"];
    return {
      probes, count: available.length, missing: probes.length - available.length,
      average: available.length ? available.reduce((sum, probe) => sum + probe.celsius, 0) / available.length : null,
      hottest: available.length ? Math.max(...available.map((probe) => probe.celsius)) : null,
      level: available.reduce((result, probe) => severity.indexOf(level(probe)) > severity.indexOf(result) ? level(probe) : result, "unavailable"),
    };
  }

  function suggestedLayout(machine) {
    const r440 = /r440/i.test(`${machine.id} ${machine.label}`);
    const layout = { version: 1, title: r440 ? "PowerEdge R440" : machine.label || machine.id, chassis: r440 ? "r440" : "rack", groups: [] };
    // Approximate top view, front at top. Coordinates remain operator editable.
    const placements = new Map([
      ["CPU 1", [64, 52]], ["CPU 2", [28, 52]],
      ["Chipset", [30, 74]], ["Network adapters", [65, 84]],
      ["Inlet", [50, 10]], ["Exhaust", [50, 94]],
    ]);
    const components = new Map();
    for (const probe of readings(machine.metrics?.temperatures)) {
      // Legacy owners do not identify which socket owns a core. Keep those
      // probes unassigned instead of inventing a physical location.
      if (!probe.component || !placements.has(probe.component)) continue;
      let group = components.get(probe.component);
      if (!group) {
        const [x, y] = placements.get(probe.component);
        group = { id: `component-${components.size + 1}`, label: probe.component, x, y, sensors: [] };
        components.set(probe.component, group);
        layout.groups.push(group);
      }
      group.sensors.push({ id: probe.id, label: "" });
    }
    return layout;
  }

  function unassigned(layout, temperatures) {
    const assigned = new Set(layout.groups.flatMap((group) => group.sensors.map((probe) => probe.id)));
    return readings(temperatures).filter((probe) => !assigned.has(probe.id));
  }

  function create(rootNode, request) {
    const node = (tag, className = "", text = null) => {
      const element = document.createElement(tag);
      element.className = className;
      if (text !== null) element.textContent = text;
      return element;
    };
    const button = (label, action, className = "subtle") => {
      const element = node("button", className, label);
      element.type = "button";
      element.addEventListener("click", action);
      return element;
    };
    const field = (label, input) => {
      const wrapper = node("label", "thermal-field");
      wrapper.append(node("span", "", label), input);
      return wrapper;
    };
    const input = (value, label, onInput, type = "text") => {
      const element = node("input");
      element.type = type;
      element.value = value;
      element.setAttribute("aria-label", label);
      if (type === "number") { element.min = "5"; element.max = "95"; element.step = "1"; element.required = true; }
      else element.maxLength = 160;
      element.addEventListener("input", () => onInput(element.value));
      return element;
    };

    let machine = null;
    let generation = 0;
    let documentState = null;
    let layout = null;
    let draft = null;
    let busy = false;
    let selectedGroup = null;
    let mapSignature = "";
    const expanded = new Set();
    const markers = new Map();
    const cards = new Map();
    const drafts = new Map();

    const toolbar = node("header", "thermal-toolbar");
    const heading = node("div");
    const title = node("h2");
    const subtitle = node("p", "meta", "Live probes · click a component to expand its readings");
    heading.append(title, subtitle);
    const actions = node("div", "thermal-actions");
    const units = node("select", "temperature-unit-control");
    units.setAttribute("aria-label", "Temperature unit for all machines");
    units.title = "All machines · saved in this browser";
    for (const [value, label] of [["f", "°F"], ["c", "°C"]]) {
      const option = node("option", "", label); option.value = value; units.append(option);
    }
    units.value = getTemperatureUnit();
    units.addEventListener("change", () => setTemperatureUnit(units.value));
    root.addEventListener?.("atmux-temperature-unit", () => { units.value = getTemperatureUnit(); paint(); });
    const edit = button("Customize layout", beginEdit);
    const reload = button("Reload layout", () => { if (!draft || window.confirm("Discard your unsaved thermal layout changes?")) void load(); });
    actions.append(units, reload, edit);
    toolbar.append(heading, actions);
    const status = node("p", "thermal-status");
    status.setAttribute("role", "status");
    const summary = node("div", "thermal-summary");
    const content = node("div", "thermal-content");
    const mapPanel = node("section", "thermal-map-panel");
    const map = node("div", "thermal-map");
    map.setAttribute("aria-label", "Server thermal map, top view");
    const mapNote = node("p", "thermal-map-note", "Schematic · front at top · positions are approximate and editable");
    mapPanel.append(map, mapNote);
    const components = node("section", "thermal-components");
    components.setAttribute("aria-label", "Component temperatures");
    content.append(mapPanel, components);
    const loose = node("section", "thermal-unassigned");
    const editor = node("form", "thermal-editor");
    editor.hidden = true;
    rootNode.replaceChildren(toolbar, status, summary, content, loose, editor);

    function message(text, error = false) {
      status.textContent = text;
      status.dataset.error = String(error);
      status.hidden = !text;
    }

    async function load() {
      const token = ++generation;
      const id = machine.id;
      documentState = null;
      draft = null;
      busy = true;
      layout = suggestedLayout(machine);
      expanded.clear();
      mapSignature = "";
      editor.hidden = true;
      message("Loading this computer’s layout…");
      paint();
      try {
        const result = await request(`/api/v1/machines/${encodeURIComponent(id)}/thermal-layout`);
        if (token !== generation) return;
        documentState = result;
        layout = result.layout || suggestedLayout(machine);
        message(result.layout ? "" : "Suggested layout · customize and save it for this computer.");
      } catch (error) {
        if (token !== generation) return;
        message(`${error.status === 404 ? "This node needs an atmux update to save thermal layouts." : `Could not load the thermal layout: ${error.message}`} Showing a suggested map.`, true);
      } finally {
        if (token === generation) { busy = false; paint(); }
      }
    }

    function schematic(chassis) {
      const background = node("div", "thermal-chassis");
      background.setAttribute("aria-hidden", "true");
      for (const [name, label] of [
        ["front", "FRONT / DRIVE BAYS"], ["fans", "FANS  ↓  AIRFLOW"],
        ["cpu1", "CPU 1"], ["cpu2", "CPU 2"], ["memory1", "DIMMs"], ["memory2", "DIMMs"],
        ["pcie", "PCIe / I/O"], ["power", "PSU"], ["rear", "REAR / EXHAUST"],
      ]) background.append(node("span", `thermal-part thermal-part-${name}`, label));
      background.dataset.chassis = chassis;
      return background;
    }

    function toggle(groupId) {
      if (busy) return;
      if (draft) { selectedGroup = groupId; paint(); return; }
      if (expanded.has(groupId)) expanded.delete(groupId); else expanded.add(groupId);
      paint();
    }

    function buildMap(active) {
      const signature = JSON.stringify([machine.id, Boolean(draft), active.chassis, active.groups.map((group) => group.id)]);
      if (signature === mapSignature) return;
      mapSignature = signature;
      markers.clear(); cards.clear();
      map.replaceChildren(schematic(active.chassis));
      components.replaceChildren();
      for (const group of active.groups) {
        const marker = button("", () => toggle(group.id), "thermal-marker");
        marker.dataset.groupId = group.id;
        marker.setAttribute("aria-controls", `thermal-probes-${group.id}`);
        const label = node("span", "thermal-marker-label");
        const value = node("strong", "thermal-marker-value");
        marker.append(label, value);
        if (draft) {
          marker.addEventListener("keydown", (event) => {
            if (busy) return;
            const delta = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[event.key];
            if (!delta) return;
            event.preventDefault();
            group.x = clamp(group.x + delta[0]); group.y = clamp(group.y + delta[1]);
            syncPositionFields(group); paint();
          });
          marker.addEventListener("pointerdown", (event) => {
            if (busy) return;
            selectedGroup = group.id;
            marker.setPointerCapture(event.pointerId);
          });
          marker.addEventListener("pointermove", (event) => {
            if (!marker.hasPointerCapture(event.pointerId) || !event.buttons) return;
            place(group, event.clientX, event.clientY);
          });
          marker.addEventListener("pointerup", (event) => {
            if (marker.hasPointerCapture(event.pointerId)) marker.releasePointerCapture(event.pointerId);
          });
        }
        map.append(marker);
        markers.set(group.id, { marker, label, value });
        const card = node("article", "thermal-component");
        card.dataset.groupId = group.id;
        const control = button("", () => toggle(group.id), "thermal-component-toggle");
        const name = node("strong");
        const average = node("span", "thermal-average");
        const hint = node("span", "thermal-component-hint");
        control.append(name, average, hint);
        const probes = node("ul", "thermal-probes");
        probes.id = `thermal-probes-${group.id}`;
        control.setAttribute("aria-controls", probes.id);
        card.append(control, probes); components.append(card);
        cards.set(group.id, { card, control, name, average, hint, probes });
      }
    }

    function paint() {
      if (!machine || !layout) return;
      const active = draft || layout;
      const temperatures = machine.metrics?.temperatures;
      const current = readings(temperatures);
      title.textContent = `${active.title} · Temperatures`;
      edit.hidden = Boolean(draft); edit.disabled = busy || !documentState || machine.online === false;
      reload.disabled = busy;
      rootNode.dataset.offline = String(machine.online === false);
      const hottest = current.reduce((result, probe) => !result || probe.celsius > result.celsius ? probe : result, null);
      summary.replaceChildren(
        node("span", "", `${current.length} reporting probes`),
        node("span", "", `${active.groups.length} mapped components`),
        node("span", "", hottest ? `Hottest ${degrees(hottest.celsius)} · ${hottest.component || hottest.label}` : "No temperature probes reported"),
      );
      subtitle.textContent = machine.online === false
        ? "Offline · last reported readings, not live"
        : "Live probes · click a component to expand its readings";
      buildMap(active);
      for (const group of active.groups) {
        const stats = groupStats(group, temperatures);
        const { marker, label, value } = markers.get(group.id);
        marker.style.left = `${group.x}%`; marker.style.top = `${group.y}%`;
        marker.dataset.level = stats.level;
        marker.classList.toggle("selected", draft ? selectedGroup === group.id : expanded.has(group.id));
        marker.setAttribute("aria-expanded", String(expanded.has(group.id)));
        const selected = draft ? "Select to position" : expanded.has(group.id) ? "Collapse probes" : "Expand probes";
        marker.setAttribute("aria-label", `${group.label}, average ${degrees(stats.average)}, hottest ${degrees(stats.hottest)}, ${selected}`);
        label.textContent = group.label; value.textContent = degrees(stats.average);
        const card = cards.get(group.id);
        card.card.dataset.level = stats.level;
        card.name.textContent = group.label;
        card.average.textContent = `${degrees(stats.average)}${stats.count > 1 ? " avg" : ""}`;
        card.hint.textContent = `${stats.count}/${group.sensors.length} probes · max ${degrees(stats.hottest)}${stats.missing ? ` · ${stats.missing} missing` : ""} · ${expanded.has(group.id) ? "−" : "+"}`;
        card.control.setAttribute("aria-expanded", String(expanded.has(group.id)));
        card.probes.hidden = !expanded.has(group.id);
        card.probes.replaceChildren(...stats.probes.map(probeRow));
      }
      const unmapped = unassigned(active, temperatures);
      loose.hidden = !unmapped.length;
      if (unmapped.length) {
        const list = node("ul", "thermal-probes");
        list.append(...unmapped.map(probeRow));
        loose.replaceChildren(node("h3", "", `Unassigned probes (${unmapped.length})`),
          node("p", "meta", "These probes are still reported. Use Customize layout to label them and assign a location."), list);
      }
      map.classList.toggle("editing", Boolean(draft));
      mapNote.textContent = draft
        ? "Select a marker, then click its location. Drag or use arrow keys; coordinates are also editable below."
        : "Schematic · front at top · positions are approximate and editable";
      for (const element of editor.elements) element.disabled = busy || element.dataset.unassigned === "true" || element.dataset.limit === "true";
    }

    function probeRow(probe) {
      const row = node("li");
      row.dataset.sensorId = probe.id;
      row.dataset.level = level(probe);
      const label = node("span", "thermal-probe-label", probe.label);
      label.title = `${probe.source || probe.label}\n${probe.id}${Number.isFinite(probe.critical_celsius) ? `\nCritical: ${degrees(probe.critical_celsius)}` : "\nNo hardware threshold reported"}`;
      row.append(label, node("strong", "", degrees(probe.celsius)));
      return row;
    }

    function syncPositionFields(group) {
      const row = [...editor.querySelectorAll("[data-position-group]")].find((item) => item.dataset.positionGroup === group.id);
      if (!row) return;
      row.querySelector("[data-axis=x]").value = group.x;
      row.querySelector("[data-axis=y]").value = group.y;
    }

    function place(group, x, y) {
      const bounds = map.getBoundingClientRect();
      group.x = Math.round(clamp((x - bounds.left) / bounds.width * 100));
      group.y = Math.round(clamp((y - bounds.top) / bounds.height * 100));
      syncPositionFields(group); paint();
    }
    map.addEventListener("click", (event) => {
      if (!draft || busy || event.target.closest(".thermal-marker")) return;
      const group = draft.groups.find((item) => item.id === selectedGroup);
      if (group) place(group, event.clientX, event.clientY);
    });

    function beginEdit() {
      if (!documentState || busy) return;
      draft = copy(layout);
      selectedGroup = draft.groups[0]?.id || null;
      message("Editing this computer’s layout. Save to share the changes with your other browsers.");
      buildEditor(); paint();
    }

    function buildEditor() {
      editor.hidden = false;
      const head = node("div", "thermal-editor-head");
      head.append(node("h3", "", "Customize this computer"));
      const save = node("button", "primary", "Save layout"); save.type = "submit";
      const cancel = button("Cancel", () => { draft = null; editor.hidden = true; message(""); paint(); });
      const controls = node("div", "thermal-actions"); controls.append(cancel, save); head.append(controls);
      const general = node("div", "thermal-editor-general");
      const titleInput = input(draft.title, "Layout title", (value) => { draft.title = value; paint(); }); titleInput.required = true;
      const chassis = node("select"); chassis.setAttribute("aria-label", "Chassis drawing");
      for (const [value, label] of [["rack", "Generic rack server"], ["r440", "Dell PowerEdge R440"], ["tower", "Tower / workstation"]]) {
        const option = node("option", "", label); option.value = value; chassis.append(option);
      }
      chassis.value = draft.chassis;
      chassis.addEventListener("change", () => { draft.chassis = chassis.value; paint(); });
      general.append(field("Layout name", titleInput), field("Drawing", chassis));
      const groupRows = node("div", "thermal-group-editor");
      for (const group of draft.groups) {
        const row = node("div", "thermal-group-row"); row.dataset.positionGroup = group.id;
        const name = input(group.label, "Component name", (value) => { group.label = value; paint(); }); name.required = true;
        const x = input(group.x, `${group.label} X position`, (value) => { group.x = Number(value); paint(); }, "number"); x.dataset.axis = "x";
        const y = input(group.y, `${group.label} Y position`, (value) => { group.y = Number(value); paint(); }, "number"); y.dataset.axis = "y";
        row.append(field("Component", name), field("X %", x), field("Y %", y),
          button("Position", () => { selectedGroup = group.id; paint(); map.scrollIntoView({ block: "nearest" }); }),
          button("Remove", () => { draft.groups = draft.groups.filter((item) => item.id !== group.id); buildEditor(); paint(); }));
        groupRows.append(row);
      }
      const add = button("+ Add component", () => {
        if (draft.groups.length >= 32) return;
        const group = { id: `component-${crypto.randomUUID()}`, label: "New component", x: 50, y: 50, sensors: [] };
        draft.groups.push(group); selectedGroup = group.id; buildEditor(); paint();
      });
      add.dataset.limit = String(draft.groups.length >= 32);
      const sensorRows = node("div", "thermal-sensor-editor");
      const allProbes = new Map(readings(machine.metrics?.temperatures).map((probe) => [probe.id, probe]));
      for (const group of draft.groups) for (const binding of group.sensors) {
        if (!allProbes.has(binding.id)) allProbes.set(binding.id, { id: binding.id, label: binding.label || binding.id });
      }
      const sources = [...allProbes.values()].sort((a, b) => (a.component || "").localeCompare(b.component || "") || a.label.localeCompare(b.label, undefined, { numeric: true }) || a.id.localeCompare(b.id));
      for (const probe of sources) {
        let owner = draft.groups.find((group) => group.sensors.some((binding) => binding.id === probe.id));
        let binding = owner?.sensors.find((item) => item.id === probe.id);
        const row = node("div", "thermal-sensor-row"); row.dataset.sensorId = probe.id;
        const source = node("div", "thermal-sensor-source");
        source.append(node("strong", "", `${probe.component ? `${probe.component} · ` : ""}${probe.label}`), node("small", "", probe.id));
        const alias = input(binding?.label || "", "Probe label", (value) => { if (binding) binding.label = value; paint(); });
        alias.placeholder = "Original probe name";
        alias.disabled = !binding;
        alias.dataset.unassigned = String(!binding);
        const groupSelect = node("select"); groupSelect.setAttribute("aria-label", "Probe component");
        const empty = node("option", "", "Unassigned"); empty.value = ""; groupSelect.append(empty);
        for (const group of draft.groups) { const option = node("option", "", group.label); option.value = group.id; groupSelect.append(option); }
        groupSelect.value = owner?.id || "";
        groupSelect.addEventListener("change", () => {
          for (const group of draft.groups) group.sensors = group.sensors.filter((item) => item.id !== probe.id);
          owner = draft.groups.find((group) => group.id === groupSelect.value);
          if (owner) { binding = { id: probe.id, label: alias.value }; owner.sensors.push(binding); }
          else binding = null;
          alias.dataset.unassigned = String(!binding);
          alias.disabled = !binding; paint();
        });
        row.append(source, field("Label", alias), field("Component", groupSelect)); sensorRows.append(row);
      }
      editor.replaceChildren(head, general, node("h4", "", "Components and positions"), groupRows, add,
        node("h4", "", "Probe labels and assignments"), sensorRows);
    }

    editor.addEventListener("submit", async (event) => {
      event.preventDefault();
      if (!draft || busy || !editor.reportValidity()) return;
      const savedDraft = copy(draft);
      const submittedDraft = draft;
      const savedId = machine.id;
      const ownsView = () => machine?.id === savedId && draft === submittedDraft;
      busy = true; paint(); message("Saving layout…");
      try {
        const result = await request(`/api/v1/machines/${encodeURIComponent(savedId)}/thermal-layout`, {
          method: "POST", body: JSON.stringify({ expected_revision: documentState.revision, layout: savedDraft }),
        });
        // A save belongs to the submitted computer even if the user navigated
        // elsewhere while its owner was responding. Returning later reads the
        // saved document rather than reviving a stale draft/revision.
        if (!ownsView()) {
          if (drafts.get(savedId)?.draft === submittedDraft) drafts.delete(savedId);
          return;
        }
        busy = false;
        documentState = result; layout = result.layout; draft = null; editor.hidden = true;
        message("Layout saved for this computer."); paint();
      } catch (error) {
        const problem = error.status === 409
          ? "Another browser changed this layout. Your edits are still here; reload to get the saved version."
          : `Could not save: ${error.message}. Your edits are still here.`;
        if (!ownsView()) {
          const pending = drafts.get(savedId);
          if (pending?.draft === submittedDraft) { pending.busy = false; pending.error = problem; }
          return;
        }
        busy = false; message(problem, true); paint();
      }
    });

    return {
      update(nextMachine) {
        const changed = machine?.id !== nextMachine.id;
        if (changed && machine && draft) {
          drafts.set(machine.id, { documentState, layout, draft, selectedGroup, busy });
        }
        machine = nextMachine;
        if (changed && drafts.has(machine.id)) {
          ++generation;
          const restored = drafts.get(machine.id);
          ({ documentState, layout, draft, selectedGroup, busy } = restored);
          drafts.delete(machine.id);
          expanded.clear();
          mapSignature = "";
          message(restored.error || (busy ? "Saving layout…" : "Your unsaved layout changes are still here."), Boolean(restored.error));
          buildEditor(); paint();
        } else if (changed) void load(); else paint();
      },
    };
  }

  const api = { readings, groupStats, suggestedLayout, unassigned, level, create, formatTemperature, getTemperatureUnit, setTemperatureUnit };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else root.AtmuxThermal = api;
})(typeof window === "undefined" ? globalThis : window);
