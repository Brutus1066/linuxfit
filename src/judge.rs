//! What each system would do with each part, and why.

use crate::device::{Device, Id, Kind};
use crate::tables::{Mask, Match, Tables};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// The driver comes with the system.
    Ready,
    /// The tables cannot tell; the note says why.
    Check,
    /// It needs something that the note names.
    Step,
    /// No driver takes it.
    Missing,
}

impl Verdict {
    pub fn word(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Check => "try it",
            Self::Step => "one step",
            Self::Missing => "no driver",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Check => "check",
            Self::Step => "step",
            Self::Missing => "missing",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub verdict: Verdict,
    /// The kernel module or package.
    pub driver: Option<String>,
    pub note: Option<String>,
}

impl Finding {
    fn new(verdict: Verdict, driver: Option<&str>, note: impl Into<String>) -> Self {
        let note = note.into();
        Self { verdict, driver: driver.map(str::to_string), note: (!note.is_empty()).then_some(note) }
    }
}

pub struct Part {
    pub kind: Kind,
    pub name: String,
    /// The same number twice is one device with two functions.
    pub ids: Vec<Id>,
    /// One for each system.
    pub findings: Vec<Finding>,
}

/// These drivers ask for a file that only a few devices need, or none.
const WORKS_WITHOUT_FIRMWARE: [&str; 5] = ["xhci_pci_renesas", "ast", "snd_emu10k1", "bttv", "bt878"];

/// Broadcom Wi-Fi chips that the free driver `brcmsmac` is for, whose firmware
/// all four systems include. https://wiki.debian.org/brcm80211
const BRCMSMAC: [u16; 4] = [0x0576, 0x4353, 0x4357, 0x4727];

/// Those that only Broadcom's own driver `wl` is for, as in broadcom-sta.ids of
/// Debian. For its other chips that need a package, b43 with its firmware is better.
const BROADCOM_WL: [u16; 9] = [0x4313, 0x432a, 0x432b, 0x432d, 0x4358, 0x4359, 0x4365, 0x43a0, 0x43b1];

pub fn parts(tables: &Tables, devices: &[Device]) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    for device in devices {
        let matches = tables.drivers_for(&device.linux);
        let kind = kind(tables, device, &matches);
        let findings: Vec<Finding> =
            (0..tables.systems.len()).map(|system| judge(tables, device, kind, &matches, system)).collect();
        // Two functions of one device are one part, as good as the better of them.
        if let Some(part) = parts
            .iter_mut()
            .find(|p| p.kind == kind && device.id != Id::Acpi && p.ids.iter().any(|id| same(*id, device.id)))
        {
            for (known, new) in part.findings.iter_mut().zip(findings) {
                if new.verdict < known.verdict {
                    *known = new;
                }
            }
            continue;
        }
        // Bridges, timers and sensors by the dozen: Linux needs no driver for most.
        if kind == Kind::Other && !worth_naming(device, &findings) {
            continue;
        }
        let name = name(tables, device, &matches);
        match parts.iter_mut().find(|p| p.kind == kind && p.name == name && p.findings == findings) {
            Some(part) => part.ids.push(device.id),
            None => parts.push(Part { kind, name, ids: vec![device.id], findings }),
        }
    }
    shared_chip(&mut parts);
    parts.sort_by_key(|p| p.kind);
    parts
}

fn same(a: Id, b: Id) -> bool {
    match (a, b) {
        (Id::Pci { vendor: a, device: b, .. }, Id::Pci { vendor: c, device: d, .. })
        | (Id::Usb { vendor: a, product: b, .. }, Id::Usb { vendor: c, product: d, .. }) => (a, b) == (c, d),
        _ => false,
    }
}

/// The kind, now that it is known which drivers there are for it.
fn kind(tables: &Tables, device: &Device, matches: &[Match]) -> Kind {
    let mut exact = matches.iter().filter(|m| m.exact).map(|m| m.driver);
    if let Some(kind) = exact.find_map(|driver| match driver.name.as_str() {
        name if name.starts_with("intel_ipu") => Some(Kind::Camera),
        name if name.starts_with("rtsx_") => Some(Kind::CardReader),
        // Makers put "network" on Wi-Fi, and nothing at all on many USB sticks.
        _ => match (driver.place.as_str(), device.kind) {
            ("wireless", Kind::Network | Kind::Other) => Some(Kind::Wifi),
            ("net", Kind::Other) => Some(Kind::Network),
            ("bluetooth", Kind::Other) => Some(Kind::Bluetooth),
            ("sound", Kind::Other) if matches!(device.id, Id::Usb { .. }) => Some(Kind::Sound),
            _ => None,
        },
    }) {
        return kind;
    }
    match device.id {
        // Its list of readers that do not work also has devices that are none.
        Id::Usb { vendor, product, .. }
            if device.kind == Kind::Other
                && matches.is_empty()
                && tables.is_fingerprint(&format!("{vendor:04X}:{product:04X}")) =>
        {
            Kind::Fingerprint
        }
        _ => device.kind,
    }
}

fn worth_naming(device: &Device, findings: &[Finding]) -> bool {
    // Something plugged in that no system knows is worth a line; a part of the board is not.
    matches!(device.id, Id::Usb { class: [0xff, ..], .. })
        && findings.iter().any(|f| f.verdict != Verdict::Ready)
}

fn name(tables: &Tables, device: &Device, matches: &[Match]) -> String {
    let card = match device.id {
        Id::Pci { vendor, device: id, .. } if device.kind == Kind::Graphics => tables.card(vendor, id),
        _ => None,
    };
    // "Microsoft Basic Display Adapter" is what Windows says when it has no driver.
    let vague = device.name.is_empty() || device.name.starts_with("Microsoft Basic");
    match (vague, card) {
        (false, _) => device.name.clone(),
        (true, Some(card)) => model(card).to_string(),
        (true, None) => matches
            .iter()
            .find(|m| m.exact && !m.driver.about.is_empty())
            .map(|m| m.driver.about.clone())
            .unwrap_or_else(|| "Unknown part".into()),
    }
}

/// "GeForce RTX 5080" of "GB203 [GeForce RTX 5080]".
fn model(card: &str) -> &str {
    card.split_once('[').map_or(card, |(_, m)| m.trim_end_matches(']'))
}

fn judge(tables: &Tables, device: &Device, kind: Kind, matches: &[Match], system: usize) -> Finding {
    let bit: Mask = 1 << system;
    let here: Vec<&Match> = matches.iter().filter(|m| m.mask & bit != 0).collect();
    match (kind, device.id) {
        (Kind::Graphics, Id::Pci { vendor: 0x10de, device, .. }) => {
            return nvidia(tables, device, &here, system);
        }
        (Kind::Graphics, Id::Pci { vendor: 0x1002, device, .. }) => {
            return amd(tables, device, &here, system);
        }
        (Kind::Fingerprint, Id::Usb { vendor, product, .. }) => {
            return fingerprint(tables, vendor, product, system);
        }
        (Kind::Printer, Id::Usb { class, .. }) => return printer(class[2]),
        (Kind::Camera, Id::Pci { vendor: 0x8086, .. }) => return processor_camera(&here),
        (Kind::Disk, Id::Pci { vendor: 0x8086, class, .. }) if class >> 8 == 0x0104 => {
            return intel_raid(&here);
        }
        (Kind::Wifi | Kind::Network, Id::Pci { vendor: 0x14e4 | 0x14a4, device, .. })
            if (!here.is_empty() || BROADCOM_WL.contains(&device))
                && here.iter().all(|m| ["bcma", "ssb"].contains(&m.driver.name.as_str())) =>
        {
            return broadcom(tables, device, system);
        }
        _ => {}
    }

    // The best driver is one that names the device, is installed, and has its firmware.
    let trouble = |m: &Match| (missing_firmware(m, bit).is_some(), m.driver.extra & bit != 0, !m.exact);
    let Some(best) = here.iter().min_by_key(|m| trouble(m)) else {
        return no_driver(kind);
    };
    let driver = Some(best.driver.name.as_str());
    let name = &tables.systems[system].name;
    if let Some(file) = missing_firmware(best, bit) {
        return Finding::new(
            Verdict::Step,
            driver,
            format!("The driver is there, but {name} does not include the firmware file it needs ({file})."),
        );
    }
    if best.driver.extra & bit != 0 {
        return Finding::new(
            Verdict::Step,
            driver,
            "Install the package kernel-modules-extra, which has the driver.",
        );
    }
    if kind == Kind::Other {
        return Finding::new(Verdict::Ready, driver, "");
    }
    if best.driver.staging & bit != 0 {
        return Finding::new(
            Verdict::Ready,
            driver,
            "The kernel marks this driver as not finished, so expect less from it.",
        );
    }
    Finding::new(Verdict::Ready, driver, "")
}

fn missing_firmware<'a>(m: &Match<'a>, bit: Mask) -> Option<&'a str> {
    if WORKS_WITHOUT_FIRMWARE.contains(&m.driver.name.as_str()) {
        return None;
    }
    m.driver.no_firmware.iter().find(|(_, mask)| mask & bit != 0).map(|(file, _)| file.as_str())
}

/// Printing goes through CUPS and not through the kernel.
fn printer(protocol: u8) -> Finding {
    if protocol == 4 {
        return Finding::new(
            Verdict::Ready,
            Some("ipp-usb"),
            "Prints without a driver of its own (IPP over USB).",
        );
    }
    Finding::new(
        Verdict::Check,
        None,
        "Look the model up at openprinting.org/printers. Most work; some need the maker's driver.",
    )
}

fn no_driver(kind: Kind) -> Finding {
    match kind {
        Kind::Other => Finding::new(
            Verdict::Check,
            None,
            "No driver in Linux itself. Some devices like this one are used by a program instead.",
        ),
        Kind::Wifi => Finding::new(
            Verdict::Missing,
            None,
            "No driver for this chip. A USB Wi-Fi stick, a cable or a phone (USB tethering) can stand in.",
        ),
        _ => Finding::new(Verdict::Missing, None, "No driver takes this part."),
    }
}

/// nouveau says it takes every NVIDIA card. Which chips it really knows is in
/// the firmware it asks for; those before 2014 need none.
fn nvidia(tables: &Tables, card: u16, here: &[&Match], system: usize) -> Finding {
    let chip = tables
        .card(0x10de, card)
        .and_then(|c| c.split_whitespace().next())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bit: Mask = 1 << system;
    let free = here.iter().any(|m| m.driver.name == "nouveau") && {
        let signed = ["gm2", "gp", "gv", "tu", "ga", "ad", "gh", "gb"].iter().any(|s| chip.starts_with(s));
        let family = |known: &str| known.get(..4) == chip.get(..4);
        !chip.is_empty() && (!signed || tables.chips_of("nouveau", bit).any(family))
    };
    let from = match tables.systems[system].id.as_str() {
        "fedora" => " from RPM Fusion",
        "mint" => " in the Driver Manager",
        "ubuntu" => " in Additional Drivers",
        _ => "",
    };
    match (tables.nvidia_driver(system, card), free) {
        (Some(package), true) => Finding::new(
            Verdict::Ready,
            Some("nouveau"),
            format!(
                "Works at once with the free driver nouveau. For games and full speed, install NVIDIA's own: {package}{from}."
            ),
        ),
        (Some(package), false) => Finding::new(
            Verdict::Step,
            Some(package),
            format!(
                "The free driver does not know this chip, so the screen is basic until you install NVIDIA's own: {package}{from}."
            ),
        ),
        (None, true) => Finding::new(
            Verdict::Ready,
            Some("nouveau"),
            "Runs on the free driver nouveau. There is no driver from NVIDIA for it here, so games will be slow.",
        ),
        (None, false) => Finding::new(
            Verdict::Missing,
            None,
            "Neither the free driver nor NVIDIA's own in this system knows this chip. You would get a basic screen.",
        ),
    }
}

/// amdgpu also takes every card, and finds out later whether it knows the chip.
fn amd(tables: &Tables, card: u16, here: &[&Match], system: usize) -> Finding {
    if let Some(m) = here.iter().find(|m| m.exact && ["amdgpu", "radeon"].contains(&m.driver.name.as_str())) {
        return Finding::new(Verdict::Ready, Some(&m.driver.name), "");
    }
    let chip = tables.card(0x1002, card).unwrap_or("");
    let chip = chip.split('[').next().unwrap_or(chip).trim();
    let bit: Mask = 1 << system;
    match amd_graphics_version(chip) {
        Some(versions) if tables.chips_of("amdgpu", bit).any(|known| versions.contains(&known)) => {
            Finding::new(Verdict::Ready, Some("amdgpu"), "")
        }
        Some(_) => Finding::new(
            Verdict::Missing,
            None,
            "This chip is newer than the system's driver. You would get a basic screen.",
        ),
        None => Finding::new(
            Verdict::Check,
            Some("amdgpu"),
            "The driver takes all AMD cards, but the tables do not say whether it knows this chip.",
        ),
    }
}

/// The graphics version of each AMD chip that the driver does not name itself.
/// From Documentation/gpu/amdgpu in the kernel, tables of cards and processors.
fn amd_graphics_version(chip: &str) -> Option<&'static [&'static str]> {
    Some(match chip {
        "Raphael" | "Granite Ridge" => &["10.3.6"],
        "Mendocino" => &["10.3.7"],
        "Navi 31" => &["11.0.0"],
        "Navi 32" => &["11.0.3"],
        "Navi 33" => &["11.0.2"],
        "Phoenix" | "Phoenix1" | "Phoenix2" | "HawkPoint1" | "HawkPoint2" => &["11.0.1", "11.0.4"],
        "Strix" => &["11.5.0"],
        "Strix Halo" => &["11.5.1"],
        "Krackan" => &["11.5.2"],
        "Krackan2" => &["11.5.3"],
        "Navi 44" => &["12.0.0"],
        "Navi 48" => &["12.0.1"],
        _ => return None,
    })
}

fn fingerprint(tables: &Tables, vendor: u16, product: u16, system: usize) -> Finding {
    let (systems, driver) = tables.fingerprint(&format!("{vendor:04X}:{product:04X}"));
    if systems & (1 << system) != 0 {
        Finding::new(Verdict::Ready, driver, "")
    } else {
        Finding::new(
            Verdict::Missing,
            None,
            "Not on the list of readers that Linux can use (libfprint). You log in with a password.",
        )
    }
}

/// Cameras without a chip of their own, in many laptops since 2021.
fn processor_camera(here: &[&Match]) -> Finding {
    match here.first() {
        Some(m) => Finding::new(
            Verdict::Check,
            Some(&m.driver.name),
            "This camera is wired straight to the processor. Linux has the first half of the driver; whether the picture arrives depends on the camera itself.",
        ),
        None => Finding::new(
            Verdict::Missing,
            None,
            "This camera is wired straight to the processor, and this system cannot read it yet.",
        ),
    }
}

fn intel_raid(here: &[&Match]) -> Finding {
    match here.iter().find(|m| m.driver.name == "vmd") {
        Some(_) => Finding::new(
            Verdict::Ready,
            Some("vmd"),
            "If the installer shows no disk, turn VMD or RST off in the BIOS. Prepare Windows for it first, or it will not start.",
        ),
        None => Finding::new(
            Verdict::Step,
            here.first().map(|m| m.driver.name.as_str()),
            "The disk is in Intel RST (RAID) mode and the installer may not see it. Change it to AHCI in the BIOS. Prepare Windows for it first, or it will not start.",
        ),
    }
}

/// The chip is behind a bus of Broadcom's own, so the first driver is only for that.
fn broadcom(tables: &Tables, device: u16, system: usize) -> Finding {
    if BRCMSMAC.contains(&device) {
        return Finding::new(Verdict::Ready, Some("brcmsmac"), "");
    }
    let what = match tables.systems[system].id.as_str() {
        "fedora" => "akmod-wl from RPM Fusion",
        "debian" if !BROADCOM_WL.contains(&device) => "firmware-b43-installer",
        _ => "broadcom-sta-dkms",
    };
    Finding::new(
        Verdict::Step,
        None,
        format!(
            "This Broadcom chip needs a package that is not on the installer: {what}. Have a cable or a phone (USB tethering) ready to fetch it."
        ),
    )
}

/// Wi-Fi and Bluetooth are nearly always one chip. The Bluetooth driver takes
/// every device of its kind, so it alone would look better than it is.
fn shared_chip(parts: &mut [Part]) {
    let wifi: Vec<usize> = parts
        .iter()
        .filter(|p| p.kind == Kind::Wifi && matches!(p.ids[0], Id::Pci { .. }))
        .flat_map(|p| p.findings.iter().enumerate())
        .filter(|(_, f)| f.verdict == Verdict::Missing)
        .map(|(system, _)| system)
        .collect();
    for part in parts.iter_mut().filter(|p| p.kind == Kind::Bluetooth) {
        for (system, finding) in part.findings.iter_mut().enumerate() {
            if wifi.contains(&system) && finding.verdict == Verdict::Ready {
                finding.verdict = Verdict::Check;
                finding.note =
                    Some("Probably on the same chip as the Wi-Fi, which has no driver here.".into());
            }
        }
    }
}

/// What this computer is, as far as is known.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Computer {
    pub processor: Option<String>,
    /// "x86_64", or what else it is.
    pub architecture: Option<String>,
    pub memory_mb: Option<u64>,
    pub free_disk_gb: Option<u64>,
    pub uefi: Option<bool>,
    pub secure_boot: Option<bool>,
}

pub struct Summary {
    pub system: usize,
    /// A part has no driver that is hard to do without.
    pub blocked: bool,
    /// The least good verdict of a part that counts.
    pub verdict: Verdict,
    pub line: String,
    points: u32,
}

/// The systems, the best fit first.
pub fn summary(tables: &Tables, parts: &[Part], computer: &Computer) -> Vec<Summary> {
    let mut all: Vec<Summary> = (0..tables.systems.len())
        .map(|system| {
            let of = |verdict: Verdict| -> Vec<&'static str> {
                let mut names: Vec<_> = parts
                    .iter()
                    .filter(|p| p.findings[system].verdict == verdict)
                    .map(|p| p.kind.title())
                    .collect();
                names.dedup();
                names
            };
            let mut points: u32 =
                parts.iter().map(|p| weight(p.kind) * cost(p.findings[system].verdict)).sum();
            let mut says = Vec::new();
            for (verdict, start) in [
                (Verdict::Missing, "no driver for"),
                (Verdict::Step, "one step for"),
                (Verdict::Check, "try first"),
            ] {
                let names = of(verdict);
                if !names.is_empty() {
                    says.push(format!("{start}: {}", names.join(", ")));
                }
            }
            let mut verdict = [Verdict::Missing, Verdict::Step, Verdict::Check]
                .into_iter()
                .find(|v| !of(*v).is_empty())
                .unwrap_or(Verdict::Ready);
            // Windows keeps a part of the memory for itself, so 4 GB is counted as 3.8.
            let (least, _) = tables.systems[system].memory;
            if let Some(memory) = computer.memory_mb
                && memory + 512 < u64::from(least) * 1024
            {
                says.push(format!("asks for {least} GB of memory"));
                points += 500;
                verdict = verdict.max(Verdict::Step);
            }
            let line = if says.is_empty() { "a driver for every part".to_string() } else { says.join("; ") };
            let blocked =
                parts.iter().any(|p| weight(p.kind) >= 60 && p.findings[system].verdict == Verdict::Missing);
            Summary { system, blocked, verdict, line, points }
        })
        .collect();
    all.sort_by_key(|s| (s.points, s.system));
    all
}

/// Whether the two do equally well on this computer.
pub fn tie(a: &Summary, b: &Summary) -> bool {
    a.points == b.points
}

/// How much it hurts when this part does not work.
fn weight(kind: Kind) -> u32 {
    match kind {
        Kind::Graphics | Kind::Wifi | Kind::Network | Kind::Disk | Kind::Input | Kind::Usb => 100,
        Kind::Sound | Kind::Touchpad => 60,
        Kind::Bluetooth | Kind::Camera => 25,
        Kind::Printer | Kind::CardReader | Kind::Fingerprint => 8,
        Kind::Other => 1,
    }
}

fn cost(verdict: Verdict) -> u32 {
    match verdict {
        Verdict::Ready => 0,
        Verdict::Check => 2,
        Verdict::Step => 3,
        Verdict::Missing => 10,
    }
}
