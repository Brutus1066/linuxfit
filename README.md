# linuxfit

Will Linux work on this PC? Find out from Windows, before you download anything.

![linuxfit on a new laptop: Fedora has a driver for its Wi-Fi, the other systems do not](https://raw.githubusercontent.com/Brutus1066/linuxfit/main/docs/linuxfit.png)

*A made-up laptop with real part numbers, from [`tests/lists`](tests/lists/).*

"Does Linux support my Wi-Fi?" is usually answered by a forum post from 2019. `linuxfit` answers it from the source: it takes the model numbers of the parts in your PC and looks them up in the driver tables inside Linux Mint, Ubuntu, Debian and Fedora. You see which system fits best, which part would not work, and what to do about it.

It changes nothing on your PC, needs no administrator rights and sends nothing anywhere.

**No download needed:** [kindware.dev/linuxfit](https://kindware.dev/linuxfit/) does the same in your browser.

## Install

On Windows, download `linuxfit-…-windows-x64.zip` from the [latest release](https://github.com/Brutus1066/linuxfit/releases/latest), unpack it and double-click `linuxfit.exe`. The result opens as a page. Or in PowerShell:

```powershell
irm https://raw.githubusercontent.com/Brutus1066/linuxfit/main/install.ps1 | iex
```

On Linux, for the next system you want to try:

```sh
curl -fsSL https://raw.githubusercontent.com/Brutus1066/linuxfit/main/install.sh | sh
```

Both check the download's SHA-256. With Rust 1.89 or newer, `cargo install linuxfit --locked` works too.

## Usage

```sh
linuxfit                      # this computer
linuxfit --html result.html   # the same as a page, to print or to send to someone
linuxfit --json               # for scripts
linuxfit --save parts.json    # only the list of parts
linuxfit --from parts.json    # a list from another computer
linuxfit --systems            # which systems and kernels the tables are from
```

`--save` and `--from` help you help someone else: they send you the list, you read the answer. The list has the names and model numbers of the parts, and no serial numbers, computer name or user name.

The exit code is 0 when a system has a driver for everything, 1 when every system needs something, and 2 when it did not work.

## What the words mean

| | |
|---|---|
| **ready** | The system has a driver for this part, and the firmware it needs. |
| **try it** | It depends on something that a model number does not show, such as the printer's model or the sensor behind a laptop camera. |
| **one step** | It works after one thing you do: a package to install or a setting in the BIOS. The page names it. |
| **no driver** | Nothing in this system takes this part. |

## Where the answers come from

Every Linux driver carries a list of the devices it is for. [`maker/`](maker/) reads those lists out of the packages that each system installs, at the versions on its current installer image, and packs them into one table of 150 KB inside the program:

| System | Kernel |
|---|---|
| Linux Mint 27 | 7.0.0-48 |
| Ubuntu 26.04.1 | 7.0.0-30 |
| Debian 13.8 | 6.12.117 |
| Fedora 45 | 7.2.11 |

It also takes along which firmware files each system ships, which cards NVIDIA's own driver supports, which AMD graphics each kernel knows, and which fingerprint readers work. A monthly job checks whether one of these systems has a newer installer than the tables.

## How right is it?

- **The tables:** for Debian's kernel, all 18,932 device patterns are the same as those that Linux's own tool `depmod` finds.
- **The answers:** compared with the reports of 2,160 real computers in the [linuxhw](https://github.com/linuxhw) collection, picked at random after the rules were final. `linuxfit` said "no driver" for a part that did have one on just one of them: the sound chip of a Mac, whose driver is not part of Linux.

That checks one direction. Whether a part that is **ready** also works well, no table can tell:

- A driver is not a promise that everything works: sleep, a fourth speaker or a function key can still fail. Start the system from a USB stick before you install it. Nothing on your disk changes, and it shows the rest.
- Parts that are switched off or not plugged in are not seen.
- It knows PCs with an Intel or AMD processor. It says so on others.
- The tables are of the installer. Later updates bring newer drivers, so a "no driver" can become a "ready".
- For Fedora, the firmware comes from the package groups of a normal Workstation installation, not from the image itself.

An answer that was wrong for your PC is worth [an issue](https://github.com/Brutus1066/linuxfit/issues), with the output of `linuxfit --save`.

## Sources

The names of parts come from the [PCI ID database](https://pci-ids.ucw.cz/) (BSD 3-Clause, see [THIRD-PARTY.md](THIRD-PARTY.md)), the device lists from the Linux kernel packages of each system, the fingerprint readers from [libfprint](https://fprint.freedesktop.org/). The memory and disk figures are those that Linux Mint, Ubuntu and Debian give.

`linuxfit` is not connected to any of these projects.

## Licence

MIT or Apache-2.0, as you like. Use it, change it, share it.
