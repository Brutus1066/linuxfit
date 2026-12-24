//! Reads a list of parts that was made somewhere else: by `linuxfit --save`, by
//! one line of PowerShell, or from `/sys` on Linux.

use serde::{Deserialize, Serialize};

use crate::device::{Device, Entry};
use crate::judge::Computer;

/// What `--save` writes. It holds the names and model numbers of the parts, and
/// no serial numbers, computer name or user name.
#[derive(Serialize, Deserialize)]
pub struct Saved {
    /// The version of this form.
    pub linuxfit: u32,
    #[serde(default)]
    pub computer: Computer,
    #[serde(default)]
    pub devices: Vec<Entry>,
    /// Names in the way of Linux, when it was made there.
    #[serde(default)]
    pub modaliases: Vec<String>,
}

pub struct List {
    pub computer: Computer,
    pub devices: Vec<Device>,
}

impl Saved {
    pub fn list(self) -> List {
        let windows = self.devices.iter().filter_map(Device::from_windows);
        let linux = self.modaliases.iter().filter_map(|a| Device::from_linux(a));
        List { computer: self.computer, devices: windows.chain(linux).collect() }
    }
}

pub fn read(text: &str) -> Result<List, String> {
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err("The list is empty.".into());
    }
    let saved = match text.as_bytes()[0] {
        b'{' if text.contains("\"linuxfit\"") => {
            let saved: Saved = serde_json::from_str(text).map_err(cut_off)?;
            if saved.linuxfit != 1 {
                return Err("The list was made by a newer version of linuxfit.".into());
            }
            saved
        }
        b'[' => from_entries(serde_json::from_str(text).map_err(cut_off)?),
        b'{' => from_entries(vec![serde_json::from_str(text).map_err(cut_off)?]),
        _ => Saved {
            linuxfit: 1,
            computer: Computer::default(),
            devices: Vec::new(),
            modaliases: text.lines().map(str::to_string).collect(),
        },
    };
    let list = saved.list();
    if list.devices.is_empty() {
        return Err("There is no part in this list that linuxfit knows how to read.".into());
    }
    Ok(list)
}

fn from_entries(devices: Vec<Entry>) -> Saved {
    Saved { linuxfit: 1, computer: Computer::default(), devices, modaliases: Vec::new() }
}

fn cut_off(e: serde_json::Error) -> String {
    if e.is_eof() {
        "The list is not whole. Copy all of it, from the first bracket to the last.".into()
    } else {
        format!("The list was not understood: {e}")
    }
}

/// The text of a file. PowerShell 5 writes UTF-16 with `>`.
pub fn decode(bytes: &[u8]) -> Result<String, String> {
    let wide = |of: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| of(*c)).collect();
        String::from_utf16(&units).map_err(|e| e.to_string())
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => String::from_utf8(bytes.to_vec()).map_err(|_| "The file is not text.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIFI: &str = r#"{"Name":null,"PNPClass":"Net","HardwareID":["PCI\\VEN_8086&DEV_2723&SUBSYS_00848086&REV_1A","PCI\\VEN_8086&DEV_2723&CC_028000"],"CompatibleID":null}"#;

    #[test]
    fn what_powershell_writes() {
        assert_eq!(read(&format!("\u{feff}[{WIFI}, {WIFI}]\r\n")).unwrap().devices.len(), 2);
        assert_eq!(read(WIFI).unwrap().devices.len(), 1);
        // One hardware ID may come without its list.
        let one = r#"[{"Name":"x","PNPClass":"Net","HardwareID":"PCI\\VEN_8086&DEV_2723&CC_028000"}]"#;
        assert_eq!(read(one).unwrap().devices.len(), 1);
    }

    #[test]
    fn what_linux_writes() {
        let text = "pci:v00008086d00002723sv00008086sd00000084bc02sc80i00\nacpi:PNP0C02:\n";
        assert_eq!(read(text).unwrap().devices.len(), 1);
    }

    #[test]
    fn mistakes_are_explained() {
        let said = |text: &str| read(text).err().unwrap();
        assert_eq!(said(" \n"), "The list is empty.");
        assert!(said(&WIFI[..60]).starts_with("The list is not whole"));
        assert!(said(&format!("[{WIFI},")).starts_with("The list is not whole"));
        assert!(said("[1]").starts_with("The list was not understood"));
        assert!(said("hello").starts_with("There is no part"));
        assert!(said("[]").starts_with("There is no part"));
        assert!(said(r#"{"linuxfit":2}"#).contains("newer version"));
    }

    #[test]
    fn files_of_powershell_5() {
        let wide: Vec<u8> =
            [0xfeff].into_iter().chain("[é]".encode_utf16()).flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&wide).unwrap(), "[é]");
        assert_eq!(decode("[é]".as_bytes()).unwrap(), "[é]");
        assert!(decode(&[0x80, 0x81]).is_err());
    }
}
