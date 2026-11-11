import assert from "node:assert/strict";
import test from "node:test";
import thermal from "./thermal.js";

const probes = [
  { id: "cpu0:temp1", label: "Package id 0", component: "CPU 1", celsius: 42, critical_celsius: 96 },
  { id: "cpu0:temp2", label: "Core 0", component: "CPU 1", celsius: 30, critical_celsius: 96 },
  { id: "cpu1:temp1", label: "Package id 1", component: "CPU 2", celsius: 38, critical_celsius: 96 },
  { id: "cpu1:temp2", label: "Core 0", component: "CPU 2", celsius: 26, critical_celsius: 96 },
  { id: "nic0", label: "bnxt_en temp1", component: "Network adapters", celsius: 88, critical_celsius: 100 },
  { id: "nic1", label: "bnxt_en temp1", component: "Network adapters", celsius: 90, critical_celsius: 100 },
  { id: "other", label: "Unknown probe", celsius: 0 },
];

test("Fahrenheit is the global default and conversions retain missing and subzero values", () => {
  assert.equal(thermal.getTemperatureUnit(), "f");
  assert.equal(thermal.formatTemperature(0), "32°F");
  assert.equal(thermal.formatTemperature(100), "212°F");
  assert.equal(thermal.formatTemperature(-40), "-40°F");
  assert.equal(thermal.formatTemperature(null), "Unavailable");
  assert.equal(thermal.formatTemperature(61.5), "142.7°F");
  thermal.setTemperatureUnit("c");
  assert.equal(thermal.formatTemperature(61.5), "61.5°C");
  thermal.setTemperatureUnit("f");
});

test("R440 suggestions keep socket and NIC identities distinct and leave unknown locations unassigned", () => {
  const machine = { id: "r440", label: "Server", metrics: { temperatures: probes } };
  const layout = thermal.suggestedLayout(machine);
  assert.equal(layout.chassis, "r440");
  assert.deepEqual(layout.groups.map((group) => [group.label, group.sensors.map((probe) => probe.id)]), [
    ["CPU 1", ["cpu0:temp1", "cpu0:temp2"]],
    ["CPU 2", ["cpu1:temp1", "cpu1:temp2"]],
    ["Network adapters", ["nic0", "nic1"]],
  ]);
  assert.deepEqual(thermal.unassigned(layout, probes).map((probe) => probe.id), ["other"]);
  assert.equal(thermal.groupStats(layout.groups[0], [...probes].reverse()).average, 36);
});

test("averages exclude missing probes, retain zero and surface a critical individual probe", () => {
  const group = { sensors: [ { id: "a", label: "Exhaust" }, { id: "b", label: "" }, { id: "gone", label: "Disconnected" } ] };
  const stats = thermal.groupStats(group, [
    { id: "a", label: "Raw A", celsius: 101, critical_celsius: 100 },
    { id: "b", label: "Raw B", celsius: 0, critical_celsius: 100 },
  ]);
  assert.equal(stats.average, 50.5);
  assert.equal(stats.hottest, 101);
  assert.equal(stats.level, "critical");
  assert.equal(stats.count, 2);
  assert.equal(stats.missing, 1);
  assert.equal(stats.probes[0].label, "Exhaust");
  assert.equal(stats.probes[0].source, "Raw A");
  assert.equal(stats.probes[2].celsius, undefined);
  const missing = thermal.groupStats(group, []);
  assert.equal(missing.average, null);
  assert.equal(missing.level, "unavailable");
});

test("legacy labels remain readable without inventing socket assignments or critical thresholds", () => {
  const temperatures = [{ label: "coretemp Core 0", celsius: 88 }, { label: "Broken", celsius: NaN }];
  const layout = thermal.suggestedLayout({ id: "r440", metrics: { temperatures } });
  assert.equal(layout.groups.length, 0);
  assert.equal(thermal.unassigned(layout, temperatures).length, 1);
  assert.equal(thermal.level(temperatures[0]), "unknown");
  assert.equal(thermal.level({ celsius: 88, critical_celsius: 100 }), "normal");
  assert.equal(thermal.level({ celsius: 95, critical_celsius: 100 }), "high");
});
