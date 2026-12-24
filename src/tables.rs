//! What each Linux system has drivers for. Made by `maker/` from the packages
//! on the installer images; this only reads the result.

use std::collections::HashMap;
use std::io::Read;

use crate::alias;

/// One bit for each system, in the order of [`Tables::systems`].
pub type Mask = u8;

pub struct System {
    pub id: String,
    pub name: String,
    pub kernel: String,
    /// GB of memory: the smallest, and enough to be comfortable. 0 when not published.
    pub memory: (u32, u32),
    /// GB of disk space. 0 when not published.
    pub disk: u32,
    /// Where those figures are from.
    pub needs: String,
    pub site: String,
}

#[derive(Default)]
pub struct Driver {
    pub name: String,
    pub about: String,
    /// The part of the kernel it is in: "wireless", "net", "sound" and so on, or empty.
    pub place: String,
    /// In a package that is not installed at first.
    pub extra: Mask,
    /// Marked by the kernel itself as not finished.
    pub staging: Mask,
    /// None of its firmware is there; the name of one of the files.
    pub no_firmware: Vec<(String, Mask)>,
}

struct Pattern {
    text: String,
    driver: usize,
    mask: Mask,
}

/// One driver that takes the device.
pub struct Match<'a> {
    pub driver: &'a Driver,
    pub mask: Mask,
    /// Names this device, and not only its kind.
    pub exact: bool,
}

pub struct Tables {
    pub made: String,
    pub systems: Vec<System>,
    drivers: Vec<Driver>,
    /// By the start of the pattern: bus and maker, or only the bus for patterns for any maker.
    patterns: HashMap<String, Vec<Pattern>>,
    chips: Vec<(String, String, Mask)>,
    nvidia: Vec<(usize, String, Vec<u16>)>,
    fingerprint: HashMap<String, Vec<(String, Mask)>>,
    no_fingerprint: HashMap<String, Mask>,
    cards: HashMap<String, String>,
}

/// Bus and maker of a pattern or device.
fn shelf(text: &str) -> &str {
    let length = match text.get(..4) {
        Some("pci:") => 13,
        Some("usb:") => 9,
        _ => return "acpi",
    };
    match text.get(..length) {
        Some(start) if !start.contains(['*', '[', '?']) => start,
        _ => &text[..4],
    }
}

impl Tables {
    /// The tables inside the program.
    pub fn built_in() -> Self {
        let packed: &[u8] = include_bytes!("../tables/linux.txt.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(packed)
            .read_to_string(&mut text)
            .map_err(|e| e.to_string())
            .and_then(|_| Self::read(&text))
            .expect("the tables in the program are checked by its tests")
    }

    pub fn read(text: &str) -> Result<Self, String> {
        let mut lines = text.lines();
        if lines.next() != Some("linuxfit 1") {
            return Err("not a table of linuxfit".into());
        }
        let mut t = Self {
            made: String::new(),
            systems: Vec::new(),
            drivers: Vec::new(),
            patterns: HashMap::new(),
            chips: Vec::new(),
            nvidia: Vec::new(),
            fingerprint: HashMap::new(),
            no_fingerprint: HashMap::new(),
            cards: HashMap::new(),
        };
        for (number, line) in lines.enumerate() {
            t.line(line).ok_or_else(|| format!("line {} was not understood: {line}", number + 2))?;
        }
        if t.systems.is_empty() || t.systems.len() > Mask::BITS as usize || t.drivers.is_empty() {
            return Err("the table is not whole".into());
        }
        Ok(t)
    }

    fn line(&mut self, line: &str) -> Option<()> {
        let mask = |text: &str| Mask::from_str_radix(text, 16).ok();
        let (kind, rest) = line.split_once(' ')?;
        let field: Vec<&str> = rest.split('|').collect();
        match (kind, field.as_slice()) {
            ("D", [date]) => self.made = date.to_string(),
            ("S", [id, name, kernel, least, good, disk, needs, site]) => self.systems.push(System {
                id: id.to_string(),
                name: name.to_string(),
                kernel: kernel.to_string(),
                memory: (least.parse().ok()?, good.parse().ok()?),
                disk: disk.parse().ok()?,
                needs: needs.to_string(),
                site: site.to_string(),
            }),
            ("M", [name, extra, staging, place, about]) => self.drivers.push(Driver {
                name: name.to_string(),
                about: about.to_string(),
                place: place.to_string(),
                extra: mask(extra)?,
                staging: mask(staging)?,
                no_firmware: Vec::new(),
            }),
            ("A", [text, systems]) => {
                let pattern = Pattern {
                    text: text.to_string(),
                    driver: self.drivers.len().checked_sub(1)?,
                    mask: mask(systems)?,
                };
                self.patterns.entry(shelf(text).to_string()).or_default().push(pattern);
            }
            ("W", [file, systems]) => {
                self.drivers.last_mut()?.no_firmware.push((file.to_string(), mask(systems)?));
            }
            ("G", [driver, chip, systems]) => {
                self.chips.push((driver.to_string(), chip.to_string(), mask(systems)?));
            }
            ("N", [system, package, cards]) => {
                let cards =
                    cards.split(' ').map(|c| u16::from_str_radix(c, 16).ok()).collect::<Option<_>>()?;
                self.nvidia.push((system.parse().ok()?, package.to_string(), cards));
            }
            ("F", [id, driver, systems]) => {
                self.fingerprint
                    .entry(id.to_string())
                    .or_default()
                    .push((driver.to_string(), mask(systems)?));
            }
            ("U", [id, systems]) => {
                self.no_fingerprint.insert(id.to_string(), mask(systems)?);
            }
            ("P", [id, name]) => {
                self.cards.insert(id.to_string(), name.to_string());
            }
            _ => return None,
        }
        Some(())
    }

    /// The drivers that take a device with one of these names.
    pub fn drivers_for(&self, names: &[String]) -> Vec<Match<'_>> {
        let mut found: Vec<(usize, Mask, bool)> = Vec::new();
        for name in names {
            let shelves = match shelf(name) {
                "acpi" => vec!["acpi"],
                own => vec![own, &name[..4]],
            };
            for pattern in shelves.iter().filter_map(|s| self.patterns.get(*s)).flatten() {
                if alias::fits(&pattern.text, name) {
                    let exact = alias::names_the_device(&pattern.text);
                    match found.iter_mut().find(|f| f.0 == pattern.driver && f.2 == exact) {
                        Some(f) => f.1 |= pattern.mask,
                        None => found.push((pattern.driver, pattern.mask, exact)),
                    }
                }
            }
        }
        // Those that name the device come first.
        found.sort_by_key(|f| (!f.2, f.0));
        found
            .into_iter()
            .map(|(driver, mask, exact)| Match { driver: &self.drivers[driver], mask, exact })
            .collect()
    }

    /// The chips that a graphics driver knows on these systems.
    pub fn chips_of<'a>(&'a self, driver: &'a str, systems: Mask) -> impl Iterator<Item = &'a str> {
        self.chips
            .iter()
            .filter(move |(d, _, m)| d == driver && m & systems != 0)
            .map(|(_, chip, _)| chip.as_str())
    }

    /// The package with NVIDIA's own driver for this card.
    pub fn nvidia_driver(&self, system: usize, card: u16) -> Option<&str> {
        self.nvidia
            .iter()
            .find(|(s, _, cards)| *s == system && cards.contains(&card))
            .map(|(_, p, _)| p.as_str())
    }

    /// The fingerprint driver for `VVVV:PPPP`, and the systems that have it.
    pub fn fingerprint(&self, id: &str) -> (Mask, Option<&str>) {
        let drivers = self.fingerprint.get(id).map(Vec::as_slice).unwrap_or_default();
        (drivers.iter().fold(0, |m, d| m | d.1), drivers.first().map(|d| d.0.as_str()))
    }

    pub fn is_fingerprint(&self, id: &str) -> bool {
        self.fingerprint.contains_key(id) || self.no_fingerprint.contains_key(id)
    }

    /// "GB203 [GeForce RTX 5080]", for graphics cards of NVIDIA and AMD.
    pub fn card(&self, vendor: u16, device: u16) -> Option<&str> {
        self.cards.get(&format!("{vendor:04x}:{device:04x}")).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact(tables: &Tables, name: &str) -> Vec<(String, Mask)> {
        let found = tables.drivers_for(&[name.to_string()]);
        found.iter().filter(|m| m.exact).map(|m| (m.driver.name.clone(), m.mask)).collect()
    }

    /// Facts that stay true when the tables are made again.
    #[test]
    fn the_tables_in_the_program() {
        let t = Tables::built_in();
        assert_eq!(
            t.systems.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["mint", "ubuntu", "debian", "fedora"]
        );
        assert!(t.drivers.len() > 1500 && t.cards.len() > 2000 && t.fingerprint.len() > 150);
        // Wi-Fi 6 of Intel, and the commonest network chip there is, work everywhere.
        let wifi = "pci:v00008086d00002723sv00008086sd00000084bc02sc80i00";
        assert_eq!(exact(&t, wifi), [("iwlwifi".to_string(), 15)]);
        let network = "pci:v000010ECd00008168sv00001043sd00008677bc02sc00i00";
        assert_eq!(exact(&t, network), [("r8169".to_string(), 15)]);
        assert_eq!(t.nvidia_driver(0, 0x2c02), Some("nvidia-driver-595-open"));
        assert!(t.card(0x10de, 0x2c02).unwrap().starts_with("GB203"));
        assert!(t.is_fingerprint("27C6:5110"));
    }

    #[test]
    fn a_broken_table_is_refused() {
        for text in [
            "",
            "linuxfit 2\nD x",
            "linuxfit 1",
            "linuxfit 1\nX y",
            "linuxfit 1\nA pci:x|1",
            "linuxfit 1\nS a|b",
        ] {
            assert!(Tables::read(text).is_err(), "{text}");
        }
    }
}
