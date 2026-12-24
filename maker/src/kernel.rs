//! What the kernel modules say about themselves: the devices they are for, the
//! firmware files they ask for, and the modules they need.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use object::{Object, ObjectSection};
use rayon::prelude::*;

use crate::pack;

#[derive(Default, Clone)]
pub struct Module {
    pub aliases: BTreeSet<String>,
    pub firmware: BTreeSet<String>,
    pub depends: BTreeSet<String>,
    pub about: String,
    pub staging: bool,
    /// Where its source is: "wireless", "net", "media" and so on. Empty when built in.
    pub place: &'static str,
    /// Part of the kernel itself.
    pub built_in: bool,
    /// In a package that is not installed at first.
    pub extra: bool,
}

pub type Modules = BTreeMap<String, Module>;

impl Module {
    fn add(&mut self, key: &str, value: &str) {
        match key {
            "alias" if value.contains(':') => {
                self.aliases.insert(value.to_string());
            }
            // The rules for radio use in each country. Wi-Fi works without the file too.
            "firmware" if value.starts_with("regulatory.db") => {}
            "firmware" => {
                self.firmware.insert(value.to_string());
            }
            "depends" => self.depends.extend(value.split(',').filter(|d| !d.is_empty()).map(plain)),
            "description" if self.about.is_empty() => {
                self.about = value.replace(['\n', '\r', '|'], " ").trim().to_string();
            }
            _ => {}
        }
    }
}

/// Older kernels do not say which devices the drivers inside them are for. For
/// those, take it from `newer`, the closest kernel that does.
pub fn fill_built_in(modules: &mut Modules, newer: &Modules) {
    if modules.values().any(|m| m.built_in && m.aliases.iter().any(|a| a.starts_with("pci:"))) {
        return;
    }
    for (name, module) in modules.iter_mut().filter(|(_, m)| m.built_in) {
        if let Some(from) = newer.get(name) {
            module.aliases.extend(from.aliases.iter().cloned());
        }
    }
}

fn plain(name: &str) -> String {
    name.replace('-', "_")
}

pub fn read(package: &[u8], extra: bool, into: &mut Modules) -> Result<()> {
    let module = |path: &str| {
        path.contains("lib/modules/")
            && [".ko", ".ko.xz", ".ko.zst", ".ko.gz", "/modules.builtin.modinfo"]
                .iter()
                .any(|e| path.ends_with(e))
    };
    let read: Vec<Modules> = pack::files(package, module)?
        .par_iter()
        .map(|(path, bytes)| one(path, bytes, extra).with_context(|| path.clone()))
        .collect::<Result<_>>()?;
    for modules in read {
        into.extend(modules);
    }
    Ok(())
}

fn one(path: &str, bytes: &[u8], extra: bool) -> Result<Modules> {
    let file = path.rsplit('/').next().unwrap_or(path);
    let mut out = Modules::new();
    if file == "modules.builtin.modinfo" {
        for (key, value) in bytes.split(|b| *b == 0).filter_map(pair) {
            if let Some((module, key)) = key.split_once('.') {
                let module = out.entry(plain(module)).or_default();
                module.built_in = true;
                module.add(key, &value);
            }
        }
        return Ok(out);
    }
    let elf = pack::unpack(bytes)?;
    let elf = object::File::parse(elf.as_slice())?;
    let mut module =
        Module { extra, staging: path.contains("/staging/"), place: place(path), ..Module::default() };
    let info = elf.section_by_name(".modinfo").context("no .modinfo")?.data()?;
    for (key, value) in info.split(|b| *b == 0).filter_map(pair) {
        module.add(&key, &value);
    }
    out.insert(plain(file.split(".ko").next().unwrap_or(file)), module);
    Ok(out)
}

fn place(path: &str) -> &'static str {
    [
        ("/drivers/net/wireless/", "wireless"),
        ("/drivers/net/", "net"),
        ("/drivers/bluetooth/", "bluetooth"),
        ("/drivers/media/", "media"),
        ("/sound/", "sound"),
        ("/drivers/input/", "input"),
        ("/drivers/hid/", "input"),
    ]
    .iter()
    .find(|(part, _)| path.contains(part))
    .map_or("", |(_, place)| place)
}

fn pair(bytes: &[u8]) -> Option<(String, String)> {
    let text = String::from_utf8_lossy(bytes);
    text.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))
}

/// Everything `name` needs, itself first.
pub fn with_needed(modules: &Modules, name: &str) -> Vec<String> {
    let mut all = vec![name.to_string()];
    let mut at = 0;
    while at < all.len() {
        for need in
            modules.get(&all[at]).map(|m| m.depends.iter().cloned().collect::<Vec<_>>()).unwrap_or_default()
        {
            if !all.contains(&need) {
                all.push(need);
            }
        }
        at += 1;
    }
    all
}
