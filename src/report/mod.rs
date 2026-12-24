//! The result, ready to be shown.

use crate::input::List;
use crate::judge::{self, Computer, Finding, Part, Summary, Verdict};
use crate::tables::Tables;

pub mod html;
pub mod json;
#[cfg(feature = "program")]
pub mod text;

pub struct Report<'a> {
    pub tables: &'a Tables,
    pub computer: Computer,
    pub parts: Vec<Part>,
    /// The best fit first.
    pub summary: Vec<Summary>,
}

impl<'a> Report<'a> {
    pub fn new(tables: &'a Tables, list: &List) -> Self {
        let parts = judge::parts(tables, &list.devices);
        let summary = judge::summary(tables, &parts, &list.computer);
        Self { tables, computer: list.computer.clone(), parts, summary }
    }

    pub fn system(&self, index: usize) -> &str {
        &self.tables.systems[index].name
    }

    /// "Linux Mint 27, Ubuntu 26.04"
    pub fn systems(&self, indexes: &[usize]) -> String {
        indexes.iter().map(|i| self.system(*i)).collect::<Vec<_>>().join(", ")
    }

    /// Computers with other processors need other installers, with other drivers.
    pub fn other_processor(&self) -> Option<&str> {
        self.computer.architecture.as_deref().filter(|a| *a != "x86_64")
    }

    /// One sentence that answers the question.
    pub fn answer(&self) -> String {
        if let Some(other) = self.other_processor() {
            return format!(
                "This computer has another kind of processor ({other}). These tables are for x86_64 and say nothing about it."
            );
        }
        let best = &self.summary[0];
        let tied: Vec<usize> =
            self.summary.iter().filter(|s| judge::tie(s, best)).map(|s| s.system).collect();
        let which = if tied.len() == self.summary.len() {
            "They all do equally well here".to_string()
        } else if let [some @ .., last] = tied.as_slice()
            && !some.is_empty()
        {
            format!("{} and {} do best here", self.systems(some), self.system(*last))
        } else {
            format!("{} fits best", self.system(best.system))
        };
        match best.verdict {
            Verdict::Ready => format!("Yes. {which}: a driver for every part."),
            Verdict::Check => format!("Very likely. {which}, with something to try first."),
            Verdict::Step => format!("Yes, with some work. {which}."),
            Verdict::Missing if !best.blocked => format!("Yes, nearly everything. {which}; {}.", best.line),
            Verdict::Missing => format!("Partly. {which}, but it has {}.", best.line),
        }
    }

    /// "AMD Ryzen 7, 16 GB of memory, UEFI, Secure Boot on"
    pub fn computer_line(&self) -> Option<String> {
        let c = &self.computer;
        let mut says: Vec<String> = c.processor.iter().cloned().collect();
        if let Some(memory) = c.memory_mb {
            says.push(format!("{} GB of memory", (memory + 512) / 1024));
        }
        match c.uefi {
            Some(true) => says.push("UEFI".into()),
            Some(false) => says.push("old BIOS start".into()),
            None => {}
        }
        if let (Some(true), Some(on)) = (c.uefi, c.secure_boot) {
            says.push(format!("Secure Boot {}", if on { "on" } else { "off" }));
        }
        (!says.is_empty()).then(|| says.join(", "))
    }

    /// The name, and how many there are when it is more than one.
    pub fn name(&self, part: &Part) -> String {
        match part.ids.len() {
            1 => part.name.clone(),
            many => format!("{} ({many}×)", part.name),
        }
    }

    /// "8086:2723, 8086:272b"
    pub fn ids(&self, part: &Part) -> String {
        part.ids.iter().map(|id| id.to_string()).collect::<Vec<_>>().join(", ")
    }

    /// Each note once, with the systems it is about; no systems when it is about all.
    pub fn notes<'p>(&self, part: &'p Part) -> Vec<(Vec<usize>, &'p str)> {
        let mut notes: Vec<(Vec<usize>, &str)> = Vec::new();
        for (system, note) in
            part.findings.iter().enumerate().filter_map(|(i, f)| Some((i, f.note.as_deref()?)))
        {
            match notes.iter_mut().find(|(_, n)| *n == note) {
                Some((systems, _)) => systems.push(system),
                None => notes.push((vec![system], note)),
            }
        }
        for (systems, _) in &mut notes {
            if systems.len() == part.findings.len() {
                systems.clear();
            }
        }
        notes
    }

    /// The driver, when all systems use the same one.
    pub fn driver<'p>(&self, part: &'p Part) -> Option<&'p str> {
        let mut drivers = part
            .findings
            .iter()
            .filter(|f| f.verdict == Verdict::Ready)
            .filter_map(|f: &Finding| f.driver.as_deref());
        let first = drivers.next()?;
        drivers.all(|d| d == first).then_some(first)
    }

    /// What to do before installing, for this computer.
    pub fn advice(&self) -> Vec<String> {
        let mut advice = vec![
            "Try it before you install: start the system from a USB stick. Nothing on your disk changes, and Wi-Fi, sound and sleep show at once whether they work.".to_string(),
            "Copy your files to another disk first. Installing can erase everything on this one.".to_string(),
        ];
        advice.push(
            "If Windows encrypts the disk (BitLocker or device encryption), write down the recovery key from account.microsoft.com/devices/recoverykey before you change anything in the BIOS."
                .to_string(),
        );
        let nvidia = self.parts.iter().any(|p| {
            p.findings.iter().any(|f| f.note.as_deref().is_some_and(|n| n.contains("NVIDIA's own")))
        });
        if nvidia && self.computer.secure_boot != Some(false) {
            advice.push(
                "With Secure Boot on, NVIDIA's own driver only starts after you accept its key. Debian and Fedora leave that to you; Ubuntu and Mint help with it."
                    .to_string(),
            );
        }
        if let Some(memory) = self.computer.memory_mb
            && memory < 3500
        {
            advice.push(
                "With this little memory, take a light desktop: Linux Mint Xfce, or Debian with LXQt."
                    .to_string(),
            );
        }
        if let Some(free) = self.computer.free_disk_gb
            && free < 30
        {
            advice.push(format!("Only {free} GB are free on the disk of Windows. To keep Windows next to Linux you need about 30 GB."));
        }
        advice
    }
}
