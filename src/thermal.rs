//! Owner-local, data-only thermal layouts shared by every browser/coordinator.
//! The path is fixed beside the owner's config; the API accepts no file paths.

use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    config::Config,
    control::{bad_request, conflict},
};

const MAX_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalLayout {
    pub version: u8,
    pub title: String,
    pub chassis: Chassis,
    pub groups: Vec<ThermalGroup>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Chassis {
    Rack,
    R440,
    Tower,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalGroup {
    pub id: String,
    pub label: String,
    /// Position in percent of the schematic, independent of viewport size.
    pub x: f32,
    pub y: f32,
    pub sensors: Vec<ThermalSensor>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalSensor {
    pub id: String,
    /// Empty means use the owner's current probe label.
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThermalDocument {
    pub revision: String,
    pub layout: Option<ThermalLayout>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveThermalLayout {
    pub expected_revision: String,
    pub layout: ThermalLayout,
}

impl ThermalLayout {
    /// # Errors
    /// Rejects unsupported versions, oversized/ambiguous bindings and positions
    /// outside the drawing. Missing probes are allowed so unplugging a device
    /// never erases the operator's labels.
    pub fn validate(&self) -> Result<()> {
        fn text(value: &str, max: usize, empty: bool) -> bool {
            value.len() <= max
                && (empty || !value.trim().is_empty())
                && !value.chars().any(char::is_control)
        }
        if self.version != 1 || !text(&self.title, 160, false) || self.groups.len() > 32 {
            bail!("thermal layout requires version 1, a title and at most 32 components");
        }
        let mut groups = BTreeSet::new();
        let mut sensors = BTreeSet::new();
        for group in &self.groups {
            if !text(&group.id, 64, false)
                || !groups.insert(&group.id)
                || !text(&group.label, 160, false)
                || !group.x.is_finite()
                || !group.y.is_finite()
                || !(5.0..=95.0).contains(&group.x)
                || !(5.0..=95.0).contains(&group.y)
            {
                bail!(
                    "thermal components need unique ids, labels and positions between 5 and 95 percent"
                );
            }
            for sensor in &group.sensors {
                if !text(&sensor.id, 512, false)
                    || !text(&sensor.label, 160, true)
                    || !sensors.insert(&sensor.id)
                    || sensors.len() > 256
                {
                    bail!(
                        "thermal probes need unique ids and may be assigned to only one component (256 maximum)"
                    );
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn layout_path(config: &Config) -> Result<PathBuf> {
    let config_path = config.source_path.clone().map_or_else(Config::path, Ok)?;
    Ok(config_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("thermal-layout.json"))
}

pub(crate) fn load(path: &Path) -> Result<ThermalDocument> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ThermalDocument {
                revision: "new".to_owned(),
                layout: None,
            });
        }
        Err(error) => return Err(error).context("could not read the thermal layout"),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        bail!("thermal layout is too large");
    }
    let layout: ThermalLayout =
        serde_json::from_slice(&bytes).context("could not parse the thermal layout")?;
    layout.validate()?;
    Ok(ThermalDocument {
        revision: format!("{:x}", Sha256::digest(&bytes)),
        layout: Some(layout),
    })
}

pub(crate) fn save(path: &Path, request: &SaveThermalLayout) -> Result<ThermalDocument> {
    request
        .layout
        .validate()
        .map_err(|error| bad_request(error.to_string()))?;
    let parent = path.parent().context("thermal layout has no parent")?;
    fs::create_dir_all(parent)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path.with_extension("lock"))?;
    fs2::FileExt::lock_exclusive(&lock)?;
    let previous = load(path)?;
    if previous.revision != request.expected_revision {
        return Err(conflict(
            "This thermal layout changed in another browser. Reload it before saving.",
        ));
    }
    let bytes = serde_json::to_vec_pretty(&request.layout)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(bad_request("thermal layout is too large"));
    }
    let temporary = parent.join(format!(
        ".thermal-layout-{}-{}.tmp",
        std::process::id(),
        crate::machine::now_ms()
    ));
    let result = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.context("could not save the thermal layout")?;
    Ok(ThermalDocument {
        revision: format!("{:x}", Sha256::digest(bytes)),
        layout: Some(request.layout.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> ThermalLayout {
        ThermalLayout {
            version: 1,
            title: "R440".into(),
            chassis: Chassis::R440,
            groups: vec![ThermalGroup {
                id: "cpu1".into(),
                label: "CPU 1".into(),
                x: 40.0,
                y: 50.0,
                sensors: vec![ThermalSensor {
                    id: "hwmon:coretemp.0:temp1".into(),
                    label: "Package".into(),
                }],
            }],
        }
    }

    #[test]
    fn layout_rejects_duplicate_probes_bad_positions_and_oversized_text() {
        let mut value = layout();
        value.validate().unwrap();
        let duplicate = value.groups[0].sensors[0].clone();
        value.groups[0].sensors.push(duplicate);
        assert!(value.validate().is_err());
        value = layout();
        value.groups[0].x = f32::NAN;
        assert!(value.validate().is_err());
        value.groups[0].x = 101.0;
        assert!(value.validate().is_err());
        value = layout();
        value.title = "x".repeat(161);
        assert!(value.validate().is_err());
    }

    #[test]
    fn atomic_persistence_preserves_labels_and_rejects_stale_saves() {
        let root =
            std::env::temp_dir().join(format!("atmux-thermal-store-{}", crate::machine::now_ms()));
        let path = root.join("thermal-layout.json");
        assert_eq!(load(&path).unwrap().revision, "new");
        let request = SaveThermalLayout {
            expected_revision: "new".into(),
            layout: layout(),
        };
        let written = save(&path, &request).unwrap();
        assert_eq!(load(&path).unwrap(), written);
        assert!(
            save(&path, &request)
                .unwrap_err()
                .to_string()
                .contains("another browser")
        );
        assert_eq!(load(&path).unwrap(), written);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn federation_reads_and_saves_on_owner_and_preserves_conflicts() {
        use crate::{
            config::MachineConfig,
            control::{ControlPlane, ErrorKind, error_kind, test_control_with_config},
        };
        let root =
            std::env::temp_dir().join(format!("atmux-thermal-owner-{}", crate::machine::now_ms()));
        let mut owner_config = Config {
            source_path: Some(root.join("owner/config.toml")),
            ..Config::default()
        };
        owner_config.node.id = "r440".into();
        let owner = test_control_with_config(&[], owner_config);
        let (_, shutdown) = tokio::sync::watch::channel(false);
        let router = crate::web::api_router(owner.clone(), vec![], shutdown);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let mut config = Config {
            source_path: Some(root.join("coordinator/config.toml")),
            machines: vec![MachineConfig {
                fallback_urls: Vec::new(),
                id: "r440".into(),
                label: None,
                url: format!("http://{address}"),
                token_env: None,
                token_file: None,
            }],
            ..Config::default()
        };
        config.node.coordinator_only = true;
        let coordinator: ControlPlane = test_control_with_config(&["r440"], config);
        coordinator.apply_machine_sessions("r440", vec![], None);
        let initial = coordinator.thermal_layout("r440").await.unwrap();
        assert_eq!(initial.revision, "new");
        let request = SaveThermalLayout {
            expected_revision: initial.revision,
            layout: layout(),
        };
        let saved = coordinator
            .save_thermal_layout("r440", request.clone())
            .await
            .unwrap();
        assert_eq!(owner.thermal_layout("r440").await.unwrap(), saved);
        assert_eq!(coordinator.thermal_layout("r440").await.unwrap(), saved);
        assert!(root.join("owner/thermal-layout.json").is_file());
        assert!(!root.join("coordinator/thermal-layout.json").exists());
        let conflict = coordinator
            .save_thermal_layout("r440", request)
            .await
            .unwrap_err();
        assert_eq!(error_kind(&conflict), ErrorKind::Conflict);
        server.abort();
        fs::remove_dir_all(root).unwrap();
    }
}
