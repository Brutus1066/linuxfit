//! Looks at this computer. Reads only; needs no administrator rights.

use crate::input::Saved;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

pub fn this_computer() -> Result<Saved, String> {
    #[cfg(windows)]
    return windows::scan();
    #[cfg(target_os = "linux")]
    return linux::scan();
    #[cfg(not(any(windows, target_os = "linux")))]
    Err("linuxfit can look at computers with Windows or Linux. Here it only reads a list: --from FILE."
        .into())
}
