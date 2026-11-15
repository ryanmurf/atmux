//! Optional BMC temperature reads. A slow or unavailable BMC never blocks the
//! fast tmux loop; one worker refreshes the cached readings every thirty seconds.
use std::{
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use super::TemperatureReading;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct IpmiConfig {
    pub enabled: bool,
    pub executable: String,
    /// Use one exact sudoers command rather than granting device-wide access.
    pub sudo: bool,
}

impl Default for IpmiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            executable: "/usr/bin/ipmitool".into(),
            sudo: true,
        }
    }
}

impl IpmiConfig {
    /// # Errors
    /// Rejects anything other than one absolute executable path.
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            std::path::Path::new(&self.executable).is_absolute()
                && self.executable.len() <= 1024
                && !self.executable.contains('\0'),
            "ipmi.executable must be one absolute executable path"
        );
        Ok(())
    }
}

#[derive(Debug, Default)]
struct State {
    started: Option<Instant>,
    succeeded: Option<Instant>,
    running: bool,
    readings: Vec<TemperatureReading>,
}

#[derive(Debug, Default)]
pub(super) struct IpmiSampler {
    state: Arc<Mutex<State>>,
}

impl IpmiSampler {
    pub(super) fn sample(&self, config: &IpmiConfig) -> Vec<TemperatureReading> {
        if !config.enabled {
            return Vec::new();
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !state.running
            && state
                .started
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(30))
        {
            state.running = true;
            state.started = Some(Instant::now());
            let shared = Arc::clone(&self.state);
            let config = config.clone();
            std::thread::spawn(move || {
                let mut command = if config.sudo {
                    let mut command = Command::new("/usr/bin/sudo");
                    command.args([
                        "-n",
                        "/usr/bin/timeout",
                        "--signal=KILL",
                        "3s",
                        &config.executable,
                    ]);
                    command
                } else {
                    Command::new(&config.executable)
                };
                command
                    .args(["-I", "open", "sdr", "type", "Temperature"])
                    .stdin(Stdio::null());
                let output =
                    crate::child::output_within(&mut command, Duration::from_secs(4), 64 * 1024);
                let mut state = shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                state.running = false;
                if let Ok(output) = output
                    && output.status.success()
                    && !output.truncated
                {
                    state.readings = parse(&String::from_utf8_lossy(&output.stdout));
                    state.succeeded = Some(Instant::now());
                }
            });
        }
        if state
            .succeeded
            .is_some_and(|at| at.elapsed() < Duration::from_secs(90))
        {
            state.readings.clone()
        } else {
            Vec::new()
        }
    }
}

fn parse(text: &str) -> Vec<TemperatureReading> {
    text.lines()
        .take(256)
        .filter_map(|line| {
            let fields = line.split('|').map(str::trim).collect::<Vec<_>>();
            if fields.len() != 5 || !matches!(fields[2], "ok" | "nc" | "cr" | "nr") {
                return None;
            }
            let id = fields[1].strip_suffix('h')?;
            if id.len() > 4 || id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let celsius = fields[4]
                .strip_suffix("degrees C")?
                .trim()
                .parse::<f32>()
                .ok()?;
            if !celsius.is_finite() || !(-100.0..=200.0).contains(&celsius) {
                return None;
            }
            let component = match fields[0].to_ascii_lowercase().as_str() {
                "inlet temp" | "inlet temperature" => "Inlet",
                "exhaust temp" | "exhaust temperature" => "Exhaust",
                _ => "BMC",
            };
            Some(TemperatureReading {
                id: format!("ipmi:{}", id.to_ascii_lowercase()),
                component: component.into(),
                label: if component == "BMC" {
                    format!("{} ({})", fields[0], fields[3])
                } else {
                    fields[0].into()
                },
                celsius,
                critical_celsius: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_chassis_sensor_ids_and_skips_unavailable_readings() {
        let data = "Temp | 01h | ok | 3.1 | 43 degrees C\nTemp | 02h | ok | 3.2 | 43 degrees C\nInlet Temp | 05h | ok | 7.1 | 23 degrees C\nExhaust Temp | 06h | ok | 7.1 | 39 degrees C\nGPU3 Temp | 62h | ns | 7.1 | Disabled\nBad | 07h | ok | 7.1 | NaN degrees C";
        let probes = parse(data);
        assert_eq!(probes.len(), 4);
        assert_eq!(probes[2].id, "ipmi:05");
        assert_eq!(probes[2].component, "Inlet");
        assert_eq!(probes[3].component, "Exhaust");
        assert_eq!(probes[2].celsius.to_bits(), 23_f32.to_bits());
        assert!(probes.iter().all(|p| p.critical_celsius.is_none()));
        assert_ne!(probes[0].id, probes[1].id);
    }

    #[test]
    fn disabled_collector_does_no_work_and_expired_readings_disappear() {
        let sampler = IpmiSampler::default();
        assert!(sampler.sample(&IpmiConfig::default()).is_empty());
        assert!(sampler.state.lock().unwrap().started.is_none());
        let mut state = sampler.state.lock().unwrap();
        state.started = Some(Instant::now());
        state.succeeded = Instant::now().checked_sub(Duration::from_secs(91));
        state.readings = parse("Inlet Temp | 05h | ok | 7.1 | 23 degrees C");
        drop(state);
        assert!(
            sampler
                .sample(&IpmiConfig {
                    enabled: true,
                    ..IpmiConfig::default()
                })
                .is_empty()
        );
    }
}
