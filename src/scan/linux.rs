//! The kernel itself writes the name of every part in /sys.

use std::fs;
use std::path::Path;

use crate::input::Saved;
use crate::judge::Computer;

pub fn scan() -> Result<Saved, String> {
    let mut modaliases = Vec::new();
    for bus in ["pci", "usb", "acpi"] {
        // A computer without one of these is not a mistake.
        let Ok(devices) = fs::read_dir(format!("/sys/bus/{bus}/devices")) else {
            continue;
        };
        for device in devices.flatten() {
            if let Ok(alias) = fs::read_to_string(device.path().join("modalias")) {
                modaliases.push(alias.trim().to_string());
            }
        }
    }
    modaliases.sort();
    modaliases.dedup();
    if modaliases.is_empty() {
        return Err(
            "There are no parts in /sys. In a container or WSL the real computer cannot be seen.".into()
        );
    }
    Ok(Saved { linuxfit: 1, computer: computer(), devices: Vec::new(), modaliases })
}

fn computer() -> Computer {
    let value = |file: &str, key: &str| -> Option<String> {
        let text = fs::read_to_string(file).ok()?;
        let line = text.lines().find(|l| l.starts_with(key))?;
        Some(line.split_once(':')?.1.trim().to_string())
    };
    let uefi = Path::new("/sys/firmware/efi").exists();
    let secure = fs::read("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c").ok();
    Computer {
        processor: value("/proc/cpuinfo", "model name"),
        architecture: Some(std::env::consts::ARCH.into()),
        memory_mb: value("/proc/meminfo", "MemTotal")
            .and_then(|m| m.split(' ').next()?.parse::<u64>().ok())
            .map(|k| k / 1024),
        free_disk_gb: None,
        uefi: Some(uefi),
        // Four bytes of attributes, then the value.
        secure_boot: if uefi { secure.and_then(|b| b.get(4).map(|v| *v == 1)) } else { Some(false) },
    }
}
