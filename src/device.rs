//! A part of the computer, as Windows or Linux names it, with its Linux names.

use serde::{Deserialize, Serialize};

/// One entry of the device list, in the words of Windows. The field names are
/// those of `Win32_PnPEntity`, so that its output can be read as it is.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Entry {
    #[serde(deserialize_with = "text")]
    pub name: String,
    #[serde(rename = "PNPClass", deserialize_with = "text")]
    pub class: String,
    #[serde(rename = "HardwareID", deserialize_with = "list")]
    pub hardware: Vec<String>,
    #[serde(rename = "CompatibleID", deserialize_with = "list")]
    pub compatible: Vec<String>,
}

fn text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

/// PowerShell writes nothing as `null`, and one item sometimes without a list.
fn list<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Any {
        None,
        One(String),
        Many(Vec<String>),
    }
    Ok(match Any::deserialize(d)? {
        Any::None => Vec::new(),
        Any::One(one) => vec![one],
        Any::Many(many) => many,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Graphics,
    Wifi,
    Network,
    Disk,
    Sound,
    Bluetooth,
    Touchpad,
    Camera,
    Fingerprint,
    CardReader,
    Printer,
    Input,
    Usb,
    Other,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Graphics => "Graphics",
            Self::Wifi => "Wi-Fi",
            Self::Network => "Network",
            Self::Disk => "Disk",
            Self::Sound => "Sound",
            Self::Bluetooth => "Bluetooth",
            Self::Touchpad => "Touchpad",
            Self::Camera => "Camera",
            Self::Fingerprint => "Fingerprint",
            Self::CardReader => "Card reader",
            Self::Printer => "Printer",
            Self::Input => "Keyboard, mouse",
            Self::Usb => "USB ports",
            Self::Other => "Other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Id {
    Pci {
        vendor: u16,
        device: u16,
        class: u32,
    },
    /// The class is that of the interface, or of a device that has only one.
    Usb {
        vendor: u16,
        product: u16,
        class: [u8; 3],
    },
    Acpi,
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pci { vendor, device, .. } => write!(f, "{vendor:04x}:{device:04x}"),
            Self::Usb { vendor, product, .. } => write!(f, "USB {vendor:04x}:{product:04x}"),
            Self::Acpi => write!(f, "ACPI"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    pub kind: Kind,
    pub id: Id,
    /// What Linux would call it (its "modalias"). More than one when Windows
    /// does not tell enough to be sure.
    pub linux: Vec<String>,
}

/// The value after `key` in "PCI\VEN_8086&DEV_2723".
fn field<'a>(id: &'a str, key: &str) -> Option<&'a str> {
    id.split(['\\', '&']).find_map(|part| part.strip_prefix(key))
}

fn hex(text: Option<&str>, length: usize) -> Option<u32> {
    let text = text?;
    (text.len() == length && text.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(text, 16).ok())
        .flatten()
}

impl Device {
    /// `None` for what is not a part of its own: hubs, buses, software devices.
    pub fn from_windows(entry: &Entry) -> Option<Self> {
        let ids = || entry.hardware.iter().chain(&entry.compatible).map(|id| id.to_ascii_uppercase());
        let bus = |start: &str| ids().any(|id| id.starts_with(start));
        if bus("PCI\\VEN_") {
            Self::pci(entry, &ids().collect::<Vec<_>>())
        } else if bus("USB\\VID_") {
            Self::usb(entry, &ids().collect::<Vec<_>>())
        } else if bus("ACPI\\") {
            Self::acpi(entry, &ids().collect::<Vec<_>>())
        } else {
            None
        }
    }

    fn pci(entry: &Entry, ids: &[String]) -> Option<Self> {
        let find = |key: &str, length| {
            ids.iter().filter(|id| id.starts_with("PCI\\")).find_map(|id| hex(field(id, key), length))
        };
        let (vendor, device) = (find("VEN_", 4)?, find("DEV_", 4)?);
        // SUBSYS is the part first, then its maker.
        let subsystem = find("SUBSYS_", 8).unwrap_or(0);
        let class = find("CC_", 6).or_else(|| find("CC_", 4).map(|c| c << 8))?;
        let id = Id::Pci { vendor: vendor as u16, device: device as u16, class };
        Some(Self {
            name: clean(&entry.name),
            kind: pci_kind(class, &entry.class),
            id,
            linux: vec![format!(
                "pci:v{vendor:08X}d{device:08X}sv{:08X}sd{:08X}bc{:02X}sc{:02X}i{:02X}",
                subsystem & 0xffff,
                subsystem >> 16,
                class >> 16,
                class >> 8 & 0xff,
                class & 0xff
            )],
        })
    }

    fn usb(entry: &Entry, ids: &[String]) -> Option<Self> {
        let find = |key: &str, length| ids.iter().find_map(|id| hex(field(id, key), length));
        let (vendor, product) = (find("VID_", 4)?, find("PID_", 4)?);
        // A device with several functions: each of them has an entry of its own.
        if ids.iter().any(|id| id.contains("DEVCLASS_") || id.ends_with("_HUB")) {
            return None;
        }
        let release = ids.iter().find_map(|id| field(id, "REV_")).filter(|r| r.len() == 4).unwrap_or("0000");
        let class = [find("CLASS_", 2)?, find("SUBCLASS_", 2)?, find("PROT_", 2)?].map(|c| c as u8);
        let [c, s, p] = class;
        let interface = find("MI_", 2);
        let number = interface.unwrap_or(0);
        let name = |[dc, ds, dp]: [u8; 3]| {
            format!(
                "usb:v{vendor:04X}p{product:04X}d{release}dc{dc:02X}dsc{ds:02X}dp{dp:02X}ic{c:02X}isc{s:02X}ip{p:02X}in{number:02X}"
            )
        };
        let mut linux = vec![name([0; 3])];
        linux.extend(control(class, &linux[0]));
        if interface.is_none() {
            // Windows gives one class, which is that of the device or of its interface.
            linux.push(name(class));
        }
        Some(Self {
            name: clean(&entry.name),
            kind: usb_kind(class, &entry.class, &entry.name),
            id: Id::Usb { vendor: vendor as u16, product: product as u16, class },
            linux,
        })
    }

    fn acpi(entry: &Entry, ids: &[String]) -> Option<Self> {
        let mut names: Vec<String> = Vec::new();
        for id in ids {
            let name = match (field(id, "VEN_"), field(id, "DEV_")) {
                (Some(vendor), Some(device)) => format!("{vendor}{device}"),
                _ => id.rsplit(['\\', '*']).next().unwrap_or(id).to_string(),
            };
            if (7..=8).contains(&name.len()) && !names.contains(&name) {
                names.push(name);
            }
        }
        // Of these there are dozens in every computer. Only what a person touches counts.
        let touch = names.iter().any(|n| n == "PNP0C50" || n == "ACPI0C50");
        let mouse = entry.class.eq_ignore_ascii_case("Mouse");
        let keyboard = entry.class.eq_ignore_ascii_case("Keyboard");
        if !(touch || mouse || keyboard) {
            return None;
        }
        Some(Self {
            name: clean(&entry.name),
            kind: if keyboard { Kind::Input } else { Kind::Touchpad },
            id: Id::Acpi,
            linux: vec![format!("acpi:{}:", names.join(":"))],
        })
    }

    /// From a line of `/sys/bus/*/devices/*/modalias`.
    pub fn from_linux(alias: &str) -> Option<Self> {
        let alias = alias.trim();
        // "v00008086d00002723..." read by the lengths of its fields.
        let number = |after: &str, at: usize, length: usize| hex(after.get(at..at + length), length);
        if let Some(a) = alias.strip_prefix("pci:v") {
            let (vendor, device) = (number(a, 0, 8)?, number(a, 9, 8)?);
            let class = a.split_once("bc").map(|(_, c)| c)?;
            let class = number(class, 0, 2)? << 16 | number(class, 4, 2)? << 8 | number(class, 7, 2)?;
            return Some(Self {
                name: String::new(),
                kind: pci_kind(class, ""),
                id: Id::Pci { vendor: vendor as u16, device: device as u16, class },
                linux: vec![alias.to_string()],
            });
        }
        if let Some(a) = alias.strip_prefix("usb:v") {
            let (vendor, product) = (number(a, 0, 4)?, number(a, 5, 4)?);
            let (_, class) = a.split_once("ic")?;
            let class = [number(class, 0, 2)?, number(class, 5, 2)?, number(class, 9, 2)?].map(|c| c as u8);
            if class[0] == 9 {
                return None;
            }
            return Some(Self {
                name: String::new(),
                kind: usb_kind(class, "", ""),
                id: Id::Usb { vendor: vendor as u16, product: product as u16, class },
                linux: [alias.to_string()].into_iter().chain(control(class, alias)).collect(),
            });
        }
        (alias.starts_with("acpi:") && alias.contains(":PNP0C50:")).then(|| Self {
            name: String::new(),
            kind: Kind::Touchpad,
            id: Id::Acpi,
            linux: vec![alias.to_string()],
        })
    }

    pub fn is_touch_screen(&self) -> bool {
        self.name.to_ascii_lowercase().contains("touch screen")
    }
}

/// Sound and video come as a control part and streams. A list may name only a
/// stream, but the drivers ask for the control part, which is always there.
fn control([class, sub, _]: [u8; 3], alias: &str) -> Option<String> {
    (matches!(class, 0x01 | 0x0e) && sub != 1).then(|| alias.replace(&format!("isc{sub:02X}"), "isc01"))
}

/// One line, without the padding that makers put in names.
fn clean(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn pci_kind(class: u32, windows: &str) -> Kind {
    match (class >> 16, class >> 8 & 0xff) {
        (0x03, _) => Kind::Graphics,
        (0x02, 0x80) | (0x0d, 0x20 | 0x21) => Kind::Wifi,
        (0x02, _) => Kind::Network,
        (0x01, _) => Kind::Disk,
        (0x04, 0x01 | 0x03) => Kind::Sound,
        (0x0c, 0x03) => Kind::Usb,
        (0x0d, 0x11) => Kind::Bluetooth,
        (0x08, 0x05) => Kind::CardReader,
        // A part that Windows files by what it does, whatever it calls itself.
        _ => match windows.to_ascii_lowercase().as_str() {
            "net" => Kind::Network,
            "bluetooth" => Kind::Bluetooth,
            "camera" | "image" => Kind::Camera,
            "mtd" | "sdhost" => Kind::CardReader,
            _ => Kind::Other,
        },
    }
}

fn usb_kind(class: [u8; 3], windows: &str, name: &str) -> Kind {
    let windows = windows.to_ascii_lowercase();
    match (class[0], windows.as_str()) {
        (_, "biometric") => Kind::Fingerprint,
        (0xe0, _) if class[1] == 1 => Kind::Bluetooth,
        (_, "bluetooth") => Kind::Bluetooth,
        (0x01, _) => Kind::Sound,
        (0x03, _) => Kind::Input,
        (0x07, _) => Kind::Printer,
        (0x08, _) => Kind::Disk,
        (0x0e, _) | (_, "camera" | "image") => Kind::Camera,
        (_, "net") => {
            let name = name.to_ascii_lowercase();
            let radio = ["wi-fi", "wifi", "wireless", "wlan", "802.11"].iter().any(|w| name.contains(w));
            if radio { Kind::Wifi } else { Kind::Network }
        }
        (0x02, _) => Kind::Network,
        _ => Kind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(class: &str, hardware: &[&str], compatible: &[&str]) -> Entry {
        Entry {
            name: "Some  part ".into(),
            class: class.into(),
            hardware: hardware.iter().map(|s| s.to_string()).collect(),
            compatible: compatible.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn a_pci_part() {
        let d = Device::from_windows(&entry(
            "Net",
            &[
                r"PCI\VEN_8086&DEV_2723&SUBSYS_00848086&REV_1A",
                r"PCI\VEN_8086&DEV_2723&CC_028000",
                r"PCI\VEN_8086&DEV_2723&CC_0280",
            ],
            &[],
        ))
        .unwrap();
        assert_eq!(d.linux, ["pci:v00008086d00002723sv00008086sd00000084bc02sc80i00"]);
        assert_eq!((d.kind, d.name.as_str()), (Kind::Wifi, "Some part"));
    }

    #[test]
    fn some_controllers_put_another_name_first() {
        let d = Device::from_windows(&entry(
            "USB",
            &[
                r"PCI\USB4_MS_CM",
                r"PCI\VEN_1022&DEV_1668&SUBSYS_16681022&REV_00",
                r"PCI\VEN_1022&DEV_1668&CC_0C0340",
            ],
            &[r"PCI\CC_0C0340&DT_0"],
        ))
        .unwrap();
        assert_eq!(d.id, Id::Pci { vendor: 0x1022, device: 0x1668, class: 0x0c0340 });
    }

    #[test]
    fn a_usb_part_with_one_function_is_tried_both_ways() {
        let d = Device::from_windows(&entry(
            "Bluetooth",
            &[r"USB\VID_8087&PID_0029&REV_0001", r"USB\VID_8087&PID_0029"],
            &[r"USB\COMPAT_VID_8087&Class_E0&SubClass_01&Prot_01", r"USB\Class_E0&SubClass_01&Prot_01"],
        ))
        .unwrap();
        assert_eq!(d.kind, Kind::Bluetooth);
        assert_eq!(
            d.linux,
            [
                "usb:v8087p0029d0001dc00dsc00dp00icE0isc01ip01in00",
                "usb:v8087p0029d0001dcE0dsc01dp01icE0isc01ip01in00"
            ]
        );
    }

    #[test]
    fn one_function_of_many() {
        let d = Device::from_windows(&entry(
            "Camera",
            &[r"USB\VID_04F2&PID_B6D9&REV_1234&MI_02", r"USB\VID_04F2&PID_B6D9&MI_02"],
            &[r"USB\Class_0e&SubClass_01&Prot_00"],
        ))
        .unwrap();
        assert_eq!(d.linux, ["usb:v04F2pB6D9d1234dc00dsc00dp00ic0Eisc01ip00in02"]);
        // The device around the functions, and hubs, are not parts of their own.
        for (hardware, compatible) in [
            (r"USB\VID_04F2&PID_B6D9&REV_1234", r"USB\DevClass_00&SubClass_00&Prot_00"),
            (r"USB\VID_0BDA&PID_0411&REV_0002", r"USB\USB30_HUB"),
        ] {
            assert!(Device::from_windows(&entry("USB", &[hardware], &[compatible])).is_none());
        }
    }

    #[test]
    fn a_touchpad() {
        let d = Device::from_windows(&entry(
            "HIDClass",
            &[r"ACPI\VEN_ELAN&DEV_0676", r"ACPI\ELAN0676", "*ELAN0676"],
            &[r"ACPI\PNP0C50", "PNP0C50"],
        ))
        .unwrap();
        assert_eq!((d.kind, d.linux[0].as_str()), (Kind::Touchpad, "acpi:ELAN0676:PNP0C50:"));
        assert!(Device::from_windows(&entry("System", &[r"ACPI\VEN_PNP&DEV_0C02"], &[])).is_none());
    }

    #[test]
    fn linux_names_give_the_same() {
        let d = Device::from_linux("pci:v00008086d00002723sv00008086sd00000084bc02sc80i00\n").unwrap();
        assert_eq!(d.id, Id::Pci { vendor: 0x8086, device: 0x2723, class: 0x028000 });
        assert_eq!(d.kind, Kind::Wifi);
        let d = Device::from_linux("usb:v8087p0029d0001dcE0dsc01dp01icE0isc01ip01in00").unwrap();
        assert_eq!(d.id, Id::Usb { vendor: 0x8087, product: 0x0029, class: [0xe0, 1, 1] });
        for odd in [
            "",
            "pci:v",
            "pci:v0000",
            "usb:vXXXXpYYYY",
            "pci:v00008086d00002723bc0",
            "usb:v8087p0029icé",
            "of:Nfoo",
        ] {
            assert!(Device::from_linux(odd).is_none(), "{odd}");
        }
    }

    #[test]
    fn what_is_not_there_is_not_invented() {
        for ids in [
            &[r"PCI\VEN_8086"][..],
            &[r"PCI\VEN_8086&DEV_27"],
            &[r"USB\VID_12&PID_0029"],
            &[r"ROOT\SYSTEM"],
            &[],
        ] {
            assert!(Device::from_windows(&entry("Net", ids, &[])).is_none(), "{ids:?}");
        }
    }
}
