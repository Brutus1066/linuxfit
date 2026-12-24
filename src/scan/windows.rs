//! Asks the device manager of Windows (cfgmgr32) for the parts that are there.

#![allow(unsafe_code)]

use std::ptr;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation as cm;
use windows_sys::Win32::Devices::Properties::{DEVPROP_TYPE_STRING, DEVPROP_TYPE_STRING_LIST};
use windows_sys::Win32::Foundation::{DEVPROPKEY, ERROR_SUCCESS};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_sys::Win32::System::SystemInformation::{
    FirmwareTypeBios, FirmwareTypeUefi, GetFirmwareType, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};

use crate::device::Entry;
use crate::input::Saved;
use crate::judge::Computer;

/// The properties of a device from devpkey.h, all in the same set but the name.
const fn key(number: u32) -> DEVPROPKEY {
    let fmtid = windows_sys::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0);
    DEVPROPKEY { fmtid, pid: number }
}
const DESCRIPTION: DEVPROPKEY = key(2);
const HARDWARE_IDS: DEVPROPKEY = key(3);
const COMPATIBLE_IDS: DEVPROPKEY = key(4);
const CLASS: DEVPROPKEY = key(9);
const FRIENDLY_NAME: DEVPROPKEY = key(14);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Strings that end with a zero, as many as there are.
fn strings(units: &[u16]) -> Vec<String> {
    units.split(|u| *u == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

pub fn scan() -> Result<Saved, String> {
    let devices: Vec<Entry> = present()?.iter().filter_map(|id| entry(id)).collect();
    if devices.is_empty() {
        return Err("Windows gave no devices.".into());
    }
    Ok(Saved { linuxfit: 1, computer: computer(), devices, modaliases: Vec::new() })
}

/// The names under which Windows keeps the devices that are there now.
fn present() -> Result<Vec<String>, String> {
    let flags = cm::CM_GETIDLIST_FILTER_PRESENT;
    // A device may be plugged in between the two calls, so it is tried again.
    for _ in 0..5 {
        let mut length = 0u32;
        // SAFETY: `length` is a valid place for the answer; no filter is given.
        let code = unsafe { cm::CM_Get_Device_ID_List_SizeW(&mut length, ptr::null(), flags) };
        if code != cm::CR_SUCCESS {
            return Err(format!("Windows would not list its devices (code {code})."));
        }
        let mut list = vec![0u16; length as usize + 512];
        // SAFETY: the buffer is as long as the length that is passed with it.
        let code =
            unsafe { cm::CM_Get_Device_ID_ListW(ptr::null(), list.as_mut_ptr(), list.len() as u32, flags) };
        match code {
            cm::CR_SUCCESS => return Ok(strings(&list)),
            cm::CR_BUFFER_SMALL => {}
            _ => return Err(format!("Windows would not list its devices (code {code}).")),
        }
    }
    Err("The devices of this computer kept changing. Try again.".into())
}

fn entry(id: &str) -> Option<Entry> {
    // Only these buses have parts with numbers that Linux uses too.
    if !["PCI\\", "USB\\", "ACPI\\"].iter().any(|b| id.to_ascii_uppercase().starts_with(b)) {
        return None;
    }
    let mut node = 0u32;
    // SAFETY: `node` is a valid place for the answer, and the name ends with a zero.
    let code = unsafe { cm::CM_Locate_DevNodeW(&mut node, wide(id).as_ptr(), cm::CM_LOCATE_DEVNODE_NORMAL) };
    if code != cm::CR_SUCCESS {
        return None;
    }
    let one = |key| property(node, key).into_iter().next();
    let class = one(CLASS).unwrap_or_default();
    // A phone on a cable is no part of the computer, and its name is often a person's.
    if class == "WPD" {
        return None;
    }
    Some(Entry {
        name: one(FRIENDLY_NAME).or_else(|| one(DESCRIPTION)).unwrap_or_default(),
        class,
        hardware: property(node, HARDWARE_IDS),
        compatible: property(node, COMPATIBLE_IDS),
    })
}

/// A text or a list of texts; empty when the device does not have it.
fn property(node: u32, key: DEVPROPKEY) -> Vec<String> {
    let mut kind = 0;
    let mut bytes = 0u32;
    // SAFETY: with no buffer and a size of 0, only the size that is needed is written.
    let code = unsafe { cm::CM_Get_DevNode_PropertyW(node, &key, &mut kind, ptr::null_mut(), &mut bytes, 0) };
    if code != cm::CR_BUFFER_SMALL || bytes == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0u16; (bytes as usize).div_ceil(2)];
    // SAFETY: the buffer has at least `bytes` bytes.
    let code = unsafe {
        cm::CM_Get_DevNode_PropertyW(node, &key, &mut kind, buffer.as_mut_ptr().cast(), &mut bytes, 0)
    };
    if code != cm::CR_SUCCESS || ![DEVPROP_TYPE_STRING, DEVPROP_TYPE_STRING_LIST].contains(&kind) {
        return Vec::new();
    }
    strings(&buffer)
}

fn computer() -> Computer {
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the structure knows its own size, as the call asks.
    let memory =
        (unsafe { GlobalMemoryStatusEx(&mut memory) } != 0).then_some(memory.ullTotalPhys / 1024 / 1024);
    let mut firmware = 0;
    // SAFETY: a valid place for the answer.
    let known = unsafe { GetFirmwareType(&mut firmware) } != 0;
    let mut free = 0u64;
    let drive = wide(&format!("{}\\", std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())));
    // SAFETY: the path ends with a zero; the places that are not wanted may be null.
    let has_free =
        unsafe { GetDiskFreeSpaceExW(drive.as_ptr(), &mut free, ptr::null_mut(), ptr::null_mut()) } != 0;
    let environment = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    let architecture =
        text(environment, "PROCESSOR_ARCHITECTURE").map(|a| match a.to_ascii_uppercase().as_str() {
            "AMD64" => "x86_64".to_string(),
            "ARM64" => "aarch64".to_string(),
            other => other.to_ascii_lowercase(),
        });
    Computer {
        processor: text(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString"),
        architecture,
        memory_mb: memory,
        free_disk_gb: has_free.then_some(free / 1_000_000_000),
        uefi: (known && [FirmwareTypeUefi, FirmwareTypeBios].contains(&firmware))
            .then_some(firmware == FirmwareTypeUefi),
        secure_boot: number(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State", "UEFISecureBootEnabled")
            .map(|v| v == 1),
    }
}

fn text(path: &str, name: &str) -> Option<String> {
    let mut buffer = [0u16; 256];
    let mut bytes = size_of_val(&buffer) as u32;
    // SAFETY: the size of the buffer is passed with it; the names end with a zero.
    let code = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(path).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    (code == ERROR_SUCCESS)
        .then(|| strings(&buffer).into_iter().next())
        .flatten()
        .map(|s| s.trim().to_string())
}

fn number(path: &str, name: &str) -> Option<u32> {
    let mut value = 0u32;
    let mut bytes = 4u32;
    // SAFETY: only a DWORD is accepted, and there is room for one.
    let code = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(path).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&raw mut value).cast(),
            &mut bytes,
        )
    };
    (code == ERROR_SUCCESS).then_some(value)
}
