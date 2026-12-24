//! The rules, tried on a small table whose content is known.

use crate::device::{Device, Entry, Kind};
use crate::judge::Verdict::{self, Check, Missing, Ready, Step};
use crate::judge::{self, Computer, Part};
use crate::tables::Tables;

/// Two systems, "Old" (bit 1) and "New" (bit 2).
const TABLE: &str = "linuxfit 1
D 2027-01-01
S mint|Old 1|6.0.0-1|4|8|20|https://a|https://b
S fedora|New 2|7.0.0-1|0|0|0||https://c
M nvme|0|0||NVM Express block driver
A pci:v*d*sv*sd*bc01sc08i02*|3
M ahci|0|0||SATA
A pci:v00008086d00002822sv*sd*bc*sc*i*|3
M vmd|0|0||
A pci:v00008086d0000A77Fsv*sd*bc*sc*i*|3
M mt7921e|0|0|wireless|MediaTek Wi-Fi
A pci:v000014C3d00007902sv*sd*bc*sc*i*|2
M carl9170|0|0|wireless|
A usb:v0CF3p9170d*dc*dsc*dp*ic*isc*ip*in*|3
W carl9170-1.fw|1
M r8712u|0|1||
A usb:v0BDAp8171d*dc*dsc*dp*ic*isc*ip*in*|3
M rare_net|2|0||
A pci:v0000AAAAd00000001sv*sd*bc*sc*i*|2
M bcma|0|0||
A pci:v000014E4d000043A0sv*sd*bc*sc*i*|3
A pci:v000014E4d00004727sv*sd*bc*sc*i*|3
M btusb|0|0||
A usb:v*p*d*dc*dsc*dp*icE0isc01ip01in*|3
M snd_usb_audio|0|0||
A usb:v*p*d*dc*dsc*dp*ic01isc01ip*in*|3
M usbhid|0|0||
A usb:v*p*d*dc*dsc*dp*ic03isc*ip*in*|3
M usblp|0|0||
A usb:v*p*d*dc*dsc*dp*ic07isc01ip*in*|3
M amdgpu|0|0||
A pci:v00001002d*sv*sd*bc03sc00i00*|3
A pci:v00001002d00001681sv*sd*bc*sc*i*|3
M nouveau|0|0||
A pci:v000010DEd*sv*sd*bc03sc*i*|3
M intel_ipu6|0|0||
A pci:v00008086d0000A75Dsv*sd*bc*sc*i*|2
M rtsx_usb|0|0||
A usb:v0BDAp0129d*dc*dsc*dp*ic*isc*ip*in*|3
G amdgpu|11.5.3|2
G nouveau|gb202|2
G nouveau|gp104|3
N 0|nvidia-driver|1c03 9998
N 1|akmod-nvidia|2c02
F 27C6:5110|goodix|2
U 27C6:0000|3
U 0BDA:0129|3
P 1002:1902|Krackan2 [Radeon 820M]
P 1002:ffff|Something New [Radeon]
P 10de:2c02|GB203 [GeForce RTX 5080]
P 10de:1c03|GP106 [GeForce GTX 1060]
P 10de:1180|GK104 [GeForce GTX 680]
P 10de:9998|GB205 [Tomorrow]
";

fn pci(vendor: &str, device: &str, class: &str) -> Entry {
    let id = format!(r"PCI\VEN_{vendor}&DEV_{device}");
    Entry {
        name: "a part".into(),
        hardware: vec![format!("{id}&SUBSYS_00000000&REV_00"), format!("{id}&CC_{class}")],
        ..Entry::default()
    }
}

fn usb(id: (&str, &str), class: [&str; 3], windows: &str, interface: Option<&str>) -> Entry {
    let end = interface.map(|i| format!("&MI_{i}")).unwrap_or_default();
    Entry {
        name: "a part".into(),
        class: windows.into(),
        hardware: vec![format!(r"USB\VID_{}&PID_{}&REV_0001{end}", id.0, id.1)],
        compatible: vec![format!(r"USB\Class_{}&SubClass_{}&Prot_{}", class[0], class[1], class[2])],
    }
}

fn parts(entries: &[Entry]) -> Vec<Part> {
    let table = Tables::read(TABLE).unwrap();
    judge::parts(&table, &entries.iter().filter_map(Device::from_windows).collect::<Vec<_>>())
}

type Expected<'a> = (Verdict, Option<&'a str>);

#[track_caller]
fn expect(entry: Entry, kind: Kind, old: Expected, new: Expected) {
    let parts = parts(&[entry]);
    let [part] = parts.as_slice() else { panic!("{} parts", parts.len()) };
    assert_eq!(part.kind, kind);
    let got: Vec<_> = part.findings.iter().map(|f| (f.verdict, f.driver.as_deref())).collect();
    assert_eq!(got, [old, new], "{:?}", part.findings);
}

#[test]
fn a_driver_in_one_system_only() {
    expect(pci("14C3", "7902", "028000"), Kind::Wifi, (Missing, None), (Ready, Some("mt7921e")));
}

#[test]
fn a_driver_without_its_firmware_or_not_installed() {
    // That this is Wi-Fi is known from its driver, whatever Windows calls it.
    let stick = usb(("0CF3", "9170"), ["ff", "ff", "ff"], "Net", None);
    expect(stick, Kind::Wifi, (Step, Some("carl9170")), (Ready, Some("carl9170")));
    expect(pci("AAAA", "0001", "020000"), Kind::Network, (Missing, None), (Step, Some("rare_net")));
}

#[test]
fn an_unfinished_driver_says_so() {
    let parts = parts(&[usb(("0BDA", "8171"), ["ff", "ff", "ff"], "Net", None)]);
    assert!(parts[0].findings[0].note.as_deref().unwrap().contains("not finished"));
    assert_eq!(parts[0].findings[1].note, None);
}

#[test]
fn amd_cards() {
    // Named by the driver; known by its version; newer than anything known.
    let ready = (Ready, Some("amdgpu"));
    expect(pci("1002", "1681", "030000"), Kind::Graphics, ready, ready);
    expect(pci("1002", "1902", "030000"), Kind::Graphics, (Missing, None), ready);
    expect(pci("1002", "FFFF", "030000"), Kind::Graphics, (Check, Some("amdgpu")), (Check, Some("amdgpu")));
}

#[test]
fn nvidia_cards() {
    let ready = (Ready, Some("nouveau"));
    // Before 2014, every nouveau knows them.
    expect(pci("10DE", "1180", "030000"), Kind::Graphics, ready, ready);
    // Known by its family, GP10x.
    expect(pci("10DE", "1C03", "030000"), Kind::Graphics, ready, ready);
    // GB20x is only in the new one. The old one has NVIDIA's driver for one of the two.
    expect(pci("10DE", "2C02", "030000"), Kind::Graphics, (Missing, None), ready);
    expect(pci("10DE", "9998", "030000"), Kind::Graphics, (Step, Some("nvidia-driver")), ready);
    // A chip that is in no table is not promised to work.
    expect(pci("10DE", "8888", "030000"), Kind::Graphics, (Missing, None), (Missing, None));
}

#[test]
fn disks() {
    let same = |e, v| expect(e, Kind::Disk, v, v);
    same(pci("144D", "A80C", "010802"), (Ready, Some("nvme")));
    same(pci("8086", "2822", "010400"), (Step, Some("ahci")));
    same(pci("8086", "A77F", "010400"), (Ready, Some("vmd")));
}

#[test]
fn broadcom_is_only_half_a_driver() {
    expect(pci("14E4", "43A0", "028000"), Kind::Wifi, (Step, None), (Step, None));
    // The kernel does not name this one at all, but the package does.
    expect(pci("14E4", "4365", "028000"), Kind::Wifi, (Step, None), (Step, None));
    expect(pci("14E4", "1234", "028000"), Kind::Wifi, (Missing, None), (Missing, None));
    expect(pci("14E4", "4727", "028000"), Kind::Wifi, (Ready, Some("brcmsmac")), (Ready, Some("brcmsmac")));
}

#[test]
fn cameras_and_fingerprints() {
    expect(pci("8086", "A75D", "048000"), Kind::Camera, (Missing, None), (Check, Some("intel_ipu6")));
    let reader = |product, class| usb(("27C6", product), ["ff", "00", "00"], class, None);
    expect(reader("5110", "Biometric"), Kind::Fingerprint, (Missing, None), (Ready, Some("goodix")));
    // Known by its number even when Windows has no driver for it.
    expect(reader("0000", ""), Kind::Fingerprint, (Missing, None), (Missing, None));
}

#[test]
fn a_card_reader_on_the_list_of_no_fingerprint_readers() {
    let reader = usb(("0BDA", "0129"), ["ff", "06", "50"], "", None);
    expect(reader, Kind::CardReader, (Ready, Some("rtsx_usb")), (Ready, Some("rtsx_usb")));
}

#[test]
fn a_function_without_a_driver_does_not_hide_one_that_has_it() {
    let table = Tables::read(TABLE).unwrap();
    let odd = "usb:v046Dp0825d0010dc00dsc00dp00ic01iscFFip00in01";
    let control = "usb:v046Dp0825d0010dc00dsc00dp00ic01isc01ip00in02";
    for order in [[odd, control], [control, odd]] {
        let devices: Vec<_> = order.iter().filter_map(|a| Device::from_linux(a)).collect();
        let parts = judge::parts(&table, &devices);
        assert_eq!((parts.len(), parts[0].findings[0].verdict), (1, Ready));
    }
}

#[test]
fn a_sound_bar_that_names_its_stream() {
    let bar = usb(("5943", "3130"), ["01", "02", "00"], "MEDIA", Some("00"));
    expect(bar, Kind::Sound, (Ready, Some("snd_usb_audio")), (Ready, Some("snd_usb_audio")));
}

#[test]
fn a_printer_port_is_not_a_printer_driver() {
    let printer = |protocol| usb(("04F9", "0042"), ["07", "01", protocol], "USB", None);
    expect(printer("02"), Kind::Printer, (Check, None), (Check, None));
    expect(printer("04"), Kind::Printer, (Ready, Some("ipp-usb")), (Ready, Some("ipp-usb")));
}

#[test]
fn bluetooth_goes_with_the_wifi() {
    let bluetooth = usb(("13D3", "3579"), ["e0", "01", "01"], "Bluetooth", None);
    let both = parts(&[pci("14C3", "7902", "028000"), bluetooth.clone()]);
    assert_eq!(both[1].kind, Kind::Bluetooth);
    assert_eq!((both[1].findings[0].verdict, both[1].findings[1].verdict), (Check, Ready));
    expect(bluetooth, Kind::Bluetooth, (Ready, Some("btusb")), (Ready, Some("btusb")));
}

#[test]
fn the_same_part_twice_is_one_line() {
    let key = |product| usb(("1A2C", product), ["03", "01", "01"], "HIDClass", Some("00"));
    // Two functions of one keyboard count once.
    let parts = parts(&[key("0001"), key("0001"), key("0002"), key("0002")]);
    assert_eq!(parts.iter().map(|p| p.ids.len()).collect::<Vec<_>>(), [2]);
}

#[test]
fn parts_of_the_board_are_left_out() {
    assert!(parts(&[pci("1022", "14E8", "060000")]).is_empty());
    let odd = parts(&[usb(("1234", "5678"), ["ff", "00", "00"], "USBDevice", None)]);
    assert_eq!((odd[0].kind, odd[0].findings[0].verdict), (Kind::Other, Check));
}

#[test]
fn the_best_system_comes_first() {
    let table = Tables::read(TABLE).unwrap();
    let laptop = parts(&[pci("14C3", "7902", "028000"), pci("144D", "A80C", "010802")]);
    let all = judge::summary(&table, &laptop, &Computer::default());
    assert_eq!((all[0].system, all[0].verdict, all[0].line.as_str()), (1, Ready, "a driver for every part"));
    assert_eq!((all[1].system, all[1].blocked, all[1].line.as_str()), (0, true, "no driver for: Wi-Fi"));

    // Equal parts, but the first asks for more memory than there is.
    let disk = parts(&[pci("144D", "A80C", "010802")]);
    let with =
        |memory| judge::summary(&table, &disk, &Computer { memory_mb: Some(memory), ..Computer::default() });
    let small = with(2000);
    assert_eq!((small[0].system, small[1].line.as_str()), (1, "asks for 4 GB of memory"));
    // 4 GB shows as less, because the graphics take some.
    let enough = with(3700);
    assert!(judge::tie(&enough[0], &enough[1]));
}
