//! Makes tables/linux.txt.gz: which devices each Linux system has a driver for.
//!
//! Everything comes from the packages those systems install, at the versions on
//! their current installer image. Nothing is written by hand except the list of
//! systems below and what they say they need in memory and disk space.
//!
//!     cargo run --release --manifest-path maker/Cargo.toml -- <download folder> <output>

mod fetch;
mod kernel;
mod pack;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;

use anyhow::{Context, Result, bail};

use fetch::Fetch;
use kernel::Modules;

const UBUNTU: &str = "https://archive.ubuntu.com/ubuntu";
const DEBIAN: &str = "https://deb.debian.org/debian";
const FEDORA: &str = "https://dl.fedoraproject.org/pub/fedora/linux/releases/45";
const MINT_ISO: &str = "https://mirrors.edge.kernel.org/linuxmint/stable/27/linuxmint-27-cinnamon-64bit.iso";
const UBUNTU_LIST: &str = "https://releases.ubuntu.com/26.04/ubuntu-26.04.1-desktop-amd64.manifest";
const DEBIAN_LIST: &str = "https://cdimage.debian.org/debian-cd/current-live/amd64/iso-hybrid/debian-live-13.8.0-amd64-gnome.iso.packages";
const PCI_IDS: &str = "https://raw.githubusercontent.com/pciutils/pciids/master/pci.ids";

struct System {
    id: &'static str,
    name: &'static str,
    /// Memory (smallest, comfortable) and disk space in GB, from `needs`.
    memory: (u32, u32),
    disk: u32,
    needs: &'static str,
    site: &'static str,
    kernel: String,
    modules: Modules,
    firmware: BTreeSet<String>,
    /// NVIDIA's own driver: the package, and the cards it is for.
    nvidia: Vec<(String, BTreeSet<u16>)>,
    fingerprint: Fingerprint,
}

#[derive(Default)]
struct Fingerprint {
    supported: BTreeSet<(String, String)>,
    unsupported: BTreeSet<String>,
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(folder), Some(output)) = (args.next(), args.next()) else {
        bail!("usage: maker <download folder> <output>");
    };
    let fetch = Fetch::new(folder.into())?;

    let ubuntu_index =
        index(&fetch, UBUNTU, &["resolute-updates", "resolute"], &["main", "restricted", "universe"])?;
    let debian_index =
        index(&fetch, DEBIAN, &["trixie"], &["main", "contrib", "non-free", "non-free-firmware"])?;

    // Drivers from NVIDIA, as the packages name the cards they are for.
    let ubuntu_nvidia = |package: &str| -> Result<BTreeSet<u16>> {
        let entry = ubuntu_index.get(package).with_context(|| format!("no {package}"))?;
        cards(
            entry.get("Modaliases").with_context(|| format!("{package} names no cards"))?,
            "pci:v000010DEd0000",
        )
    };
    let detect = package(&fetch, DEBIAN, &debian_index, "nvidia-detect")?;
    let detect = pack::files(&detect, |p| p.ends_with(".ids"))?;
    let debian_nvidia = |list: &str| -> Result<BTreeSet<u16>> {
        let (_, text) = detect
            .iter()
            .find(|(path, _)| path.ends_with(&format!("/{list}.ids")))
            .with_context(|| format!("nvidia-detect has no {list}.ids"))?;
        cards(&String::from_utf8_lossy(text).to_uppercase(), "10DE")
    };

    let mut systems = Vec::new();
    let mint_list = String::from_utf8(pack::iso_file(&fetch, MINT_ISO, "casper/filesystem.manifest")?)?;
    for (id, name, list, memory, disk, needs, site) in [
        (
            "mint",
            "Linux Mint 27",
            mint_list,
            (2, 4),
            20,
            "https://www.linuxmint.com/faq.php",
            "https://www.linuxmint.com/",
        ),
        (
            "ubuntu",
            "Ubuntu 26.04",
            fetch.text(UBUNTU_LIST)?,
            (6, 6),
            25,
            "https://documentation.ubuntu.com/release-notes/26.04/",
            "https://ubuntu.com/download/desktop",
        ),
    ] {
        eprintln!("{name}");
        let installed = installed(&list);
        let (kernel, version) = kernel_of(&installed, "-generic")?;
        let mut modules = Modules::new();
        // The version on the image is often older than the newest in the index, so by name.
        let url = format!("{UBUNTU}/pool/main/l/linux/linux-modules-{kernel}_{version}_amd64.deb");
        kernel::read(&fetch.get(&url, None)?, false, &mut modules)?;
        let mut firmware = BTreeSet::new();
        for part in ["resolute", "resolute-updates"] {
            firmware_files(
                &fetch.text(&format!("{UBUNTU}/dists/{part}/Contents-amd64.gz"))?,
                &installed,
                &mut firmware,
            );
        }
        let mut nvidia = Vec::new();
        for package in
            ["nvidia-driver-595-open", "nvidia-driver-595", "nvidia-driver-620-open", "nvidia-driver-580"]
        {
            nvidia.push((package.to_string(), ubuntu_nvidia(package)?));
        }
        let print = package(&fetch, UBUNTU, &ubuntu_index, "libfprint-2-2")?;
        systems.push(System {
            id,
            name,
            memory,
            disk,
            needs,
            site,
            kernel,
            modules,
            firmware,
            nvidia,
            fingerprint: fingerprint(&print)?,
        });
    }

    eprintln!("Debian 13");
    let list = installed(&fetch.text(DEBIAN_LIST)?);
    let (kernel, version) = kernel_of(&list, "-amd64")?;
    let image = format!("linux-image-{kernel}");
    let entry = debian_index.get(&image).with_context(|| format!("no {image}"))?;
    if entry.get("Version") != Some(&version) {
        bail!("Debian's image has {version}, its index {:?}", entry.get("Version"));
    }
    let mut modules = Modules::new();
    kernel::read(&package(&fetch, DEBIAN, &debian_index, &image)?, false, &mut modules)?;
    kernel::fill_built_in(&mut modules, &systems[0].modules);
    let mut firmware = BTreeSet::new();
    for part in [
        "main/Contents-all.gz",
        "main/Contents-amd64.gz",
        "non-free-firmware/Contents-all.gz",
        "non-free-firmware/Contents-amd64.gz",
    ] {
        firmware_files(&fetch.text(&format!("{DEBIAN}/dists/trixie/{part}"))?, &list, &mut firmware);
    }
    systems.push(System {
        id: "debian",
        name: "Debian 13",
        memory: (1, 2),
        disk: 10,
        needs: "https://www.debian.org/releases/trixie/amd64/ch03s04.en.html",
        site: "https://www.debian.org/distrib/",
        kernel,
        modules,
        firmware,
        nvidia: vec![
            ("nvidia-driver".into(), debian_nvidia("nvidia")?),
            ("nvidia-tesla-535-driver".into(), debian_nvidia("nvidia-tesla-535")?),
        ],
        fingerprint: fingerprint(&package(&fetch, DEBIAN, &debian_index, "libfprint-2-2")?)?,
    });

    eprintln!("Fedora 45");
    let base = format!("{FEDORA}/Everything/x86_64/os");
    let repomd = fetch.text(&format!("{base}/repodata/repomd.xml"))?;
    let part = |name: &str| -> Result<String> {
        let path = repomd
            .split('"')
            .find(|s| s.starts_with("repodata/") && s.ends_with(name))
            .with_context(|| format!("Fedora has no {name}"))?;
        fetch.text(&format!("{base}/{path}"))
    };
    let primary = part("-primary.xml.zst")?;
    let packages = fedora_packages(&primary);
    let mut modules = Modules::new();
    let mut kernel = String::new();
    for (name, extra) in [
        ("kernel-core", false),
        ("kernel-modules-core", false),
        ("kernel-modules", false),
        ("kernel-modules-extra", true),
    ] {
        let (version, path, sha) = packages.get(name).with_context(|| format!("Fedora has no {name}"))?;
        kernel::read(&fetch.get(&format!("{base}/{path}"), Some(sha))?, extra, &mut modules)?;
        kernel = format!("{version}.x86_64");
    }
    let wanted = fedora_wanted(&part("-comps-Everything.x86_64.xml.zst")?, &primary);
    eprintln!("  firmware: {wanted:?}");
    let (_, path, sha) = packages.get("libfprint").context("Fedora has no libfprint")?;
    let print = fetch.get(&format!("{base}/{path}"), Some(sha))?;
    systems.push(System {
        id: "fedora",
        name: "Fedora 45",
        memory: (0, 0),
        disk: 0,
        needs: "",
        site: "https://fedoraproject.org/workstation/",
        kernel,
        modules,
        firmware: fedora_firmware(&part("-filelists.xml.zst")?, &wanted),
        // From RPM Fusion, whose packages have these versions but name no cards.
        nvidia: vec![
            ("akmod-nvidia".into(), ubuntu_nvidia("nvidia-driver-620-open")?),
            ("akmod-nvidia-580xx".into(), ubuntu_nvidia("nvidia-driver-580")?),
            ("akmod-nvidia-470xx".into(), debian_nvidia("nvidia-tesla-470")?),
            ("akmod-nvidia-390xx".into(), debian_nvidia("nvidia-legacy-390xx")?),
        ],
        fingerprint: fingerprint(&print)?,
    });

    let text = tables(&systems, &fetch.text(PCI_IDS)?)?;
    let file = fs::File::create(&output)?;
    let mut gz = flate2::GzBuilder::new().mtime(0).write(file, flate2::Compression::best());
    gz.write_all(text.as_bytes())?;
    gz.finish()?.sync_all()?;
    eprintln!("{output}: {} bytes, {} unpacked", fs::metadata(&output)?.len(), text.len());
    Ok(())
}

type Index = BTreeMap<String, BTreeMap<String, String>>;

/// The package lists of a Debian-like archive. The first one that has a package wins.
fn index(fetch: &Fetch, base: &str, suites: &[&str], parts: &[&str]) -> Result<Index> {
    let mut out = Index::new();
    for suite in suites {
        for part in parts {
            let text = fetch.text(&format!("{base}/dists/{suite}/{part}/binary-amd64/Packages.xz"))?;
            for entry in text.split("\n\n") {
                let fields: BTreeMap<String, String> = entry
                    .lines()
                    .filter(|l| !l.starts_with(' '))
                    .filter_map(|l| l.split_once(": "))
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect();
                if let Some(name) = fields.get("Package") {
                    out.entry(name.clone()).or_insert(fields);
                }
            }
        }
    }
    Ok(out)
}

fn package(fetch: &Fetch, base: &str, index: &Index, name: &str) -> Result<Vec<u8>> {
    let entry = index.get(name).with_context(|| format!("no package {name}"))?;
    let (path, sha) =
        (entry.get("Filename").context("no file name")?, entry.get("SHA256").context("no checksum")?);
    fetch.get(&format!("{base}/{path}"), Some(sha))
}

/// Package and version, from the list that comes with an installer image.
fn installed(list: &str) -> BTreeMap<String, String> {
    list.lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(name, version)| {
            (name.split(':').next().unwrap_or(name).to_string(), version.trim().to_string())
        })
        .collect()
}

fn kernel_of(installed: &BTreeMap<String, String>, end: &str) -> Result<(String, String)> {
    let mut found = installed.iter().filter_map(|(name, version)| {
        let kernel = name.strip_prefix("linux-image-")?;
        (kernel.starts_with(|c: char| c.is_ascii_digit()) && kernel.ends_with(end))
            .then(|| (kernel.to_string(), version.clone()))
    });
    let one = found.next().context("no kernel on the image")?;
    if found.next().is_some() {
        bail!("more than one kernel on the image");
    }
    Ok(one)
}

/// Lines of "usr/lib/firmware/x.bin.zst  section/package,section/other".
fn firmware_files(contents: &str, installed: &BTreeMap<String, String>, into: &mut BTreeSet<String>) {
    for line in contents.lines() {
        let Some((path, packages)) = line.rsplit_once(char::is_whitespace) else { continue };
        if let Some(file) = firmware_name(path.trim_end())
            && packages.split(',').any(|p| installed.contains_key(p.rsplit('/').next().unwrap_or(p)))
        {
            into.insert(file);
        }
    }
}

fn firmware_name(path: &str) -> Option<String> {
    let file = path.trim_start_matches('/');
    let file = file.strip_prefix("usr/").unwrap_or(file).strip_prefix("lib/firmware/")?;
    let file = file.strip_prefix("updates/").unwrap_or(file);
    Some([".zst", ".xz"].iter().find_map(|e| file.strip_suffix(e)).unwrap_or(file).to_string())
}

/// The four digits after each `before`.
fn cards(text: &str, before: &str) -> Result<BTreeSet<u16>> {
    let cards: BTreeSet<u16> =
        text.split(before).skip(1).filter_map(|rest| u16::from_str_radix(rest.get(..4)?, 16).ok()).collect();
    if cards.is_empty() {
        bail!("no cards named after {before}");
    }
    Ok(cards)
}

fn fingerprint(package: &[u8]) -> Result<Fingerprint> {
    let files = pack::files(package, |p| p.ends_with("libfprint-2.hwdb"))?;
    let (_, text) = files.first().context("libfprint has no list of devices")?;
    let mut out = Fingerprint::default();
    let mut driver = None;
    for line in String::from_utf8_lossy(text).lines() {
        if let Some(name) = line.strip_prefix("# Supported by libfprint driver ") {
            driver = Some(name.to_string());
        } else if line.starts_with("# Known unsupported") {
            driver = None;
        } else if let Some(id) = line.strip_prefix("usb:v") {
            let id = format!("{}:{}", id.get(..4).context("bad line")?, id.get(5..9).context("bad line")?);
            match &driver {
                Some(driver) => drop(out.supported.insert((id, driver.clone()))),
                None => drop(out.unsupported.insert(id)),
            }
        }
    }
    if out.supported.is_empty() || out.unsupported.is_empty() {
        bail!("libfprint's list was not understood");
    }
    Ok(out)
}

fn attribute<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let start = xml.find(&format!("{name}=\""))? + name.len() + 2;
    xml[start..].split('"').next()
}

/// Name to (version-release, path, checksum), for 64-bit packages.
fn fedora_packages(primary: &str) -> BTreeMap<String, (String, String, String)> {
    let mut out = BTreeMap::new();
    for entry in primary.split("<package ").skip(1) {
        let inside =
            |tag: &str| Some(entry.split_once(&format!("<{tag}>"))?.1.split('<').next()?.to_string());
        if inside("arch").as_deref() != Some("x86_64") {
            continue;
        }
        let version = entry.split_once("<version ").map(|(_, v)| v);
        let location = entry.split_once("<location ").map(|(_, v)| v);
        let sha = entry.split_once("<checksum type=\"sha256\"").and_then(|(_, v)| v.split(['>', '<']).nth(1));
        if let (Some(name), Some(v), Some(l), Some(sha)) = (inside("name"), version, location, sha)
            && let (Some(ver), Some(rel), Some(path)) =
                (attribute(v, "ver"), attribute(v, "rel"), attribute(l, "href"))
        {
            out.insert(name, (format!("{ver}-{rel}"), path.to_string(), sha.to_string()));
        }
    }
    out
}

/// The firmware packages that a normal installation gets: those of its package
/// groups, and those that they require or recommend.
fn fedora_wanted(comps: &str, primary: &str) -> BTreeSet<String> {
    let mut wanted = fedora_groups(comps);
    let mut brings: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for entry in primary.split("<package ").skip(1) {
        let Some(name) = entry.split_once("<name>").and_then(|(_, n)| n.split('<').next()) else { continue };
        if !name.contains("firmware") {
            continue;
        }
        for kind in ["requires", "recommends"] {
            if let Some((_, rest)) = entry.split_once(&format!("<rpm:{kind}>")) {
                let list = rest.split(&format!("</rpm:{kind}>")).next().unwrap_or("");
                brings
                    .entry(name)
                    .or_default()
                    .extend(list.split(['"', ' ', '(', ')']).filter(|w| w.ends_with("-firmware")));
            }
        }
    }
    loop {
        let more: Vec<String> = wanted
            .iter()
            .filter_map(|w| brings.get(w.as_str()))
            .flatten()
            .filter(|b| !wanted.contains(**b))
            .map(|b| b.to_string())
            .collect();
        if more.is_empty() {
            return wanted;
        }
        wanted.extend(more);
    }
}

fn fedora_groups(comps: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::from(["linux-firmware".to_string()]);
    for group in comps.split("<group>").skip(1) {
        if ["core", "hardware-support", "workstation-product", "base-x", "multimedia"]
            .iter()
            .any(|id| group.contains(&format!("<id>{id}</id>")))
        {
            out.extend(
                group
                    .split("<packagereq")
                    .skip(1)
                    .filter(|p| !p.starts_with(" type=\"optional\""))
                    .filter_map(|p| p.split(['>', '<']).nth(1))
                    .filter(|p| p.contains("firmware"))
                    .map(str::to_string),
            );
        }
    }
    out
}

fn fedora_firmware(lists: &str, wanted: &BTreeSet<String>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for entry in lists.split("<package ").skip(1) {
        if attribute(entry, "name").is_some_and(|n| wanted.contains(n)) {
            out.extend(
                entry.split("<file").skip(1).filter_map(|f| firmware_name(f.split(['>', '<']).nth(1)?)),
            );
        }
    }
    out
}

/// `*` only, which is all that firmware names use.
fn shipped(name: &str, files: &BTreeSet<String>) -> bool {
    match name.split_once('*') {
        None => files.contains(name),
        Some((start, _)) => {
            files.range(start.to_string()..).take_while(|f| f.starts_with(start)).next().is_some()
        }
    }
}

fn tables(systems: &[System], pci_ids: &str) -> Result<String> {
    use std::fmt::Write;
    let mut out = String::from("linuxfit 1\n");
    let today = std::process::Command::new("date").args(["-u", "+%F"]).output().context("date")?.stdout;
    writeln!(out, "D {}", String::from_utf8(today)?.trim())?;
    for s in systems {
        writeln!(
            out,
            "S {}|{}|{}|{}|{}|{}|{}|{}",
            s.id, s.name, s.kernel, s.memory.0, s.memory.1, s.disk, s.needs, s.site
        )?;
        eprintln!("{}: {} modules, {} firmware files", s.name, s.modules.len(), s.firmware.len());
        if s.modules.len() < 3000 || s.firmware.len() < 1500 {
            bail!("{} has too few to be true", s.name);
        }
    }
    let mask = |test: &dyn Fn(&System) -> bool| -> u32 {
        systems.iter().enumerate().filter(|(_, s)| test(s)).map(|(i, _)| 1 << i).sum()
    };
    let bus = |alias: &str| ["pci:", "usb:", "acpi"].iter().any(|b| alias.starts_with(b));

    let names: BTreeSet<&String> = systems.iter().flat_map(|s| s.modules.keys()).collect();
    for name in names {
        let aliases: BTreeSet<&String> = systems
            .iter()
            .filter_map(|s| s.modules.get(name))
            .flat_map(|m| &m.aliases)
            .filter(|a| bus(a))
            .collect();
        if aliases.is_empty() {
            continue;
        }
        let of = |test: &dyn Fn(&kernel::Module) -> bool| mask(&|s| s.modules.get(name).is_some_and(test));
        let about = systems
            .iter()
            .filter_map(|s| s.modules.get(name))
            .map(|m| m.about.as_str())
            .max_by_key(|a| a.len());
        let place = systems.iter().filter_map(|s| s.modules.get(name)).map(|m| m.place).max().unwrap_or("");
        let (extra, staging) = (of(&|m| m.extra), of(&|m| m.staging));
        writeln!(out, "M {name}|{extra:x}|{staging:x}|{place}|{}", about.unwrap_or(""))?;
        for alias in aliases {
            writeln!(out, "A {alias}|{:x}", of(&|m| m.aliases.contains(alias)))?;
        }
        // The driver is there, but none of the firmware files it can use.
        let mut missing: BTreeMap<String, u32> = BTreeMap::new();
        for (i, s) in systems.iter().enumerate() {
            for part in kernel::with_needed(&s.modules, name) {
                if let Some(m) = s.modules.get(&part)
                    && let Some(first) = m.firmware.first()
                    && !m.firmware.iter().any(|f| shipped(f, &s.firmware))
                {
                    *missing.entry(first.clone()).or_default() |= 1 << i;
                    break;
                }
            }
        }
        for (file, mask) in missing {
            writeln!(out, "W {file}|{mask:x}")?;
        }
    }

    // Two drivers claim every graphics card of a maker. Which chips they really
    // know is in the names of the firmware they ask for.
    let mut chips: BTreeMap<(&str, String), u32> = BTreeMap::new();
    for (i, s) in systems.iter().enumerate() {
        for (driver, start) in [("amdgpu", "amdgpu/gc_"), ("nouveau", "nvidia/")] {
            let module = s.modules.get(driver).with_context(|| format!("{} has no {driver}", s.name))?;
            for file in module.firmware.iter().filter(|f| shipped(f, &s.firmware)) {
                let Some(rest) = file.strip_prefix(start) else { continue };
                let chip = match driver {
                    "nouveau" => rest.split('/').next().unwrap_or(rest).to_string(),
                    _ => rest.split('_').take(3).collect::<Vec<_>>().join("."),
                };
                *chips.entry((driver, chip)).or_default() |= 1 << i;
            }
        }
    }
    for ((driver, chip), mask) in chips {
        writeln!(out, "G {driver}|{chip}|{mask:x}")?;
    }

    for (i, s) in systems.iter().enumerate() {
        for (package, cards) in &s.nvidia {
            let cards: Vec<String> = cards.iter().map(|c| format!("{c:04x}")).collect();
            writeln!(out, "N {i}|{package}|{}", cards.join(" "))?;
        }
    }

    let prints: BTreeSet<_> = systems.iter().flat_map(|s| &s.fingerprint.supported).collect();
    for (id, driver) in prints {
        writeln!(
            out,
            "F {id}|{driver}|{:x}",
            mask(&|s| s.fingerprint.supported.contains(&(id.clone(), driver.clone())))
        )?;
    }
    let bad: BTreeSet<_> = systems.iter().flat_map(|s| &s.fingerprint.unsupported).collect();
    for id in bad {
        writeln!(out, "U {id}|{:x}", mask(&|s| s.fingerprint.unsupported.contains(id)))?;
    }

    // The chip on each graphics card, from the PCI ID project.
    let mut vendor = "";
    for line in pci_ids.lines().filter(|l| !l.starts_with('#') && !l.starts_with("\t\t")) {
        match line.strip_prefix('\t') {
            None => vendor = line.get(..4).unwrap_or(""),
            Some(device) if vendor == "10de" || vendor == "1002" => {
                let (id, name) = device.split_at(4);
                let name = name.trim();
                if name.contains('[') || vendor == "1002" {
                    writeln!(out, "P {vendor}:{id}|{}", name.replace('|', "/"))?;
                }
            }
            Some(_) => {}
        }
    }
    Ok(out)
}
