//! Read-only hardware check. It neither opens tmux nor starts/stops a service.
#![cfg(target_os = "linux")]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};

use atmux::metrics::{HardwareSampler, MachineMetrics};

#[test]
#[ignore = "requires a Linux host with physical hwmon temperature probes"]
fn live_hwmon_preserves_every_probe_and_wire_identity() {
    let mut expected = 0;
    for device in fs::read_dir("/sys/class/hwmon")
        .unwrap()
        .filter_map(Result::ok)
    {
        let path = device.path();
        for input in fs::read_dir(&path).unwrap().filter_map(Result::ok) {
            let name = input.file_name().to_string_lossy().into_owned();
            let Some(stem) = name
                .strip_suffix("_input")
                .filter(|name| name.starts_with("temp"))
            else {
                continue;
            };
            let value = fs::read_to_string(input.path())
                .ok()
                .and_then(|value| value.trim().parse::<f32>().ok());
            let faulty = fs::read_to_string(path.join(format!("{stem}_fault")))
                .is_ok_and(|fault| fault.trim() != "0");
            if value.is_some_and(|value| {
                value.is_finite() && (-273_150.0..=1_000_000.0).contains(&value)
            }) && !faulty
            {
                expected += 1;
            }
        }
    }
    assert!(expected > 0, "this check requires hardware probes");
    let metrics = HardwareSampler::default().sample();
    assert_eq!(metrics.temperatures.len(), expected.min(256));
    let ids = metrics
        .temperatures
        .iter()
        .map(|probe| &probe.id)
        .collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), metrics.temperatures.len());
    assert!(
        ids.iter()
            .all(|id| id.starts_with("hwmon:") && !id.contains("/hwmon"))
    );
    let wire = serde_json::to_vec(&metrics).unwrap();
    let decoded: MachineMetrics = serde_json::from_slice(&wire).unwrap();
    assert_eq!(decoded.temperatures, metrics.temperatures);
    let mut components = BTreeMap::new();
    for probe in &metrics.temperatures {
        *components.entry(&probe.component).or_insert(0) += 1;
    }
    println!(
        "{} probes with unique persistent identities: {components:?}",
        metrics.temperatures.len()
    );
}
