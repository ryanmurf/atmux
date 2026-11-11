//! Read each hwmon input independently. sysinfo keys Linux components by label,
//! merging `Core 0` from two sockets and equal labels on separate PCI functions.

#[cfg(any(target_os = "linux", test))]
use std::{fs, path::Path};

#[cfg(any(target_os = "linux", test))]
use super::{MAX_TEMPERATURES, TemperatureReading, read_bounded_file, round_one_decimal};

#[cfg(any(target_os = "linux", test))]
fn degrees(path: &Path) -> Option<f32> {
    let value = read_bounded_file(path)?.trim().parse::<f32>().ok()? / 1000.0;
    // Reject broken driver/sentinel readings, while retaining real subzero probes.
    (value.is_finite() && (-273.15..=1000.0).contains(&value)).then(|| round_one_decimal(value))
}

/// `None` means hwmon could not be read; an empty readable directory is valid.
#[cfg(any(target_os = "linux", test))]
pub(super) fn linux_temperatures(root: &Path) -> Option<Vec<TemperatureReading>> {
    let mut devices = fs::read_dir(root)
        .ok()?
        .take(128)
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"hwmon"))
        })
        .collect::<Vec<_>>();
    devices.sort();
    let mut readings = Vec::new();
    for device in devices {
        let Some(chip) = read_bounded_file(&device.join("name")) else {
            continue;
        };
        let chip = chip.trim();
        let Ok(canonical) = device.canonicalize() else {
            continue;
        };
        // /sys/devices/.../DEVICE/hwmon/hwmonN -> .../DEVICE. hwmonN changes
        // across boots; the physical device path and temp input number do not.
        let parent = canonical.parent().unwrap_or(&canonical);
        let identity = if parent.file_name().is_some_and(|name| name == "hwmon") {
            parent.parent().unwrap_or(parent)
        } else {
            parent
        };
        let identity = identity.strip_prefix("/sys/devices").unwrap_or(identity);
        let Ok(entries) = fs::read_dir(&device) else {
            continue;
        };
        let mut inputs = entries
            .take(1024)
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let number = name
                    .strip_prefix("temp")?
                    .strip_suffix("_input")?
                    .parse::<u16>()
                    .ok()?;
                Some((number, entry.path()))
            })
            .collect::<Vec<_>>();
        inputs.sort_by_key(|(number, _)| *number);
        let package = inputs.iter().find_map(|(number, _)| {
            read_bounded_file(&device.join(format!("temp{number}_label")))?
                .trim()
                .strip_prefix("Package id ")?
                .parse::<u16>()
                .ok()
        });
        let component = match chip {
            "coretemp" => package.map_or_else(
                || chip.to_owned(),
                |id| format!("CPU {}", u32::from(id) + 1),
            ),
            name if name.starts_with("pch_") => "Chipset".to_owned(),
            "bnxt_en" => "Network adapters".to_owned(),
            _ => chip.to_owned(),
        };
        for (number, input) in inputs {
            if readings.len() == MAX_TEMPERATURES {
                break;
            }
            let Some(celsius) = degrees(&input) else {
                continue;
            };
            if read_bounded_file(&device.join(format!("temp{number}_fault")))
                .is_some_and(|fault| fault.trim() != "0")
            {
                continue;
            }
            let label = read_bounded_file(&device.join(format!("temp{number}_label")))
                .map_or_else(|| format!("temp{number}"), |value| value.trim().to_owned());
            if let Some(reading) = (TemperatureReading {
                id: format!("hwmon:{}:temp{number}", identity.display()),
                component: component.clone(),
                label: format!("{chip} {label}"),
                celsius,
                critical_celsius: degrees(&device.join(format!("temp{number}_crit"))),
            })
            .sanitized()
            {
                readings.push(reading);
            }
        }
    }
    readings.sort_by(|left, right| left.id.cmp(&right.id));
    Some(readings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn same_labels_on_two_sockets_survive_and_ids_ignore_hwmon_numbers() {
        let root =
            std::env::temp_dir().join(format!("atmux-thermal-hwmon-{}", crate::machine::now_ms()));
        let class = root.join("class");
        fs::create_dir_all(&class).unwrap();
        for socket in 0..2 {
            let device = root.join(format!("devices/coretemp.{socket}/hwmon/hwmon{socket}"));
            fs::create_dir_all(&device).unwrap();
            for (name, value) in [
                ("name", "coretemp".to_owned()),
                ("temp1_label", format!("Package id {socket}")),
                ("temp1_input", "42000".to_owned()),
                ("temp2_label", "Core 0".to_owned()),
                ("temp2_input", "39000".to_owned()),
                ("temp2_crit", "100000".to_owned()),
                ("temp3_input", "NaN".to_owned()),
                ("temp4_input", "43000".to_owned()),
                ("temp4_fault", "1".to_owned()),
            ] {
                fs::write(device.join(name), value).unwrap();
            }
            symlink(device, class.join(format!("hwmon{socket}"))).unwrap();
        }
        let first = linux_temperatures(&class).unwrap();
        assert_eq!(first.len(), 4);
        assert_ne!(first[0].id, first[2].id);
        assert_eq!(first[0].component, "CPU 1");
        assert_eq!(first[2].component, "CPU 2");
        assert_eq!(first[1].critical_celsius, Some(100.0));
        let old = root.join("devices/coretemp.0/hwmon/hwmon0");
        let new = root.join("devices/coretemp.0/hwmon/hwmon9");
        fs::rename(&old, &new).unwrap();
        fs::remove_file(class.join("hwmon0")).unwrap();
        symlink(new, class.join("hwmon9")).unwrap();
        assert_eq!(first, linux_temperatures(&class).unwrap());
        fs::remove_dir_all(root).unwrap();
    }
}
