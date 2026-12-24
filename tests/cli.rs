//! The program from the outside, with the real tables.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn linuxfit(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_linuxfit")).args(args).output().unwrap()
}

fn list(name: &str) -> String {
    format!("{}/tests/lists/{name}.json", env!("CARGO_MANIFEST_DIR"))
}

fn from_stdin(bytes: &[u8], args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_linuxfit"))
        .args(["--from", "-"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    child.wait_with_output().unwrap()
}

/// A folder of its own for each test, gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("linuxfit-test-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Folder(path)
    }

    fn file(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_string()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn an_old_pc_needs_a_step_for_its_wifi_and_its_raid() {
    let out = linuxfit(&["--from", &list("old-pc")]);
    let page = text(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{page}");
    assert!(page.contains("Yes, with some work"), "{page}");
    assert!(page.contains("broadcom-sta-dkms"), "{page}");
    assert!(page.contains("AHCI"), "{page}");
    assert!(!page.contains('\u{1b}'), "no colours into a pipe");
}

#[test]
fn the_answer_for_programs_says_the_same() {
    let out = linuxfit(&["--from", &list("new-laptop"), "--json"]);
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    let parts = answer["parts"].as_array().unwrap();
    let wifi = parts.iter().find(|p| p["kind"] == "Wi-Fi").unwrap();
    assert_eq!(wifi["ids"][0], "14c3:7902");
    assert_eq!(wifi["systems"]["fedora"]["verdict"], "ready");
    assert_eq!(wifi["systems"]["debian"]["verdict"], "missing");
}

#[test]
fn a_page_needs_nothing_from_elsewhere_and_never_replaces_a_file() {
    let folder = Folder::new("page");
    let file = folder.file("result.html");
    let args = ["--from", &list("gaming-pc"), "--html", &file];
    assert_eq!(linuxfit(&args).status.code(), Some(1));
    let page = fs::read_to_string(&file).unwrap();
    for other in ["<script", "src=", "@import", "url("] {
        assert!(!page.contains(other), "{other}");
    }
    let again = linuxfit(&args);
    assert_eq!(again.status.code(), Some(2));
    assert!(text(&again.stderr).contains("is there already"));
    assert_eq!(fs::read_to_string(&file).unwrap(), page);
}

#[test]
fn names_of_parts_cannot_become_part_of_the_page() {
    let folder = Folder::new("names");
    let file = folder.file("result.html");
    let bad = r#"[{"Name":"<img src=x onerror=alert(1)>\"'","PNPClass":"Net",
        "HardwareID":["PCI\\VEN_10EC&DEV_8168&SUBSYS_00000000&CC_020000"],"CompatibleID":null}]"#;
    from_stdin(bad.as_bytes(), &["--html", &file]);
    let page = fs::read_to_string(&file).unwrap();
    assert!(page.contains("&lt;img") && !page.contains("<img"), "{page}");
}

#[test]
fn what_cannot_be_read_is_an_error_in_plain_words() {
    let whole = fs::read(list("old-pc")).unwrap();
    for (bytes, reason) in [
        (&b""[..], "empty"),
        (&b"hello"[..], "no part in this list"),
        (&b"{\"linuxfit\": 2}"[..], "newer version"),
        (&whole[..whole.len() / 2], "not whole"),
        (&[0xff, 0xfe, 0x00][..], ""),
    ] {
        let out = from_stdin(bytes, &[]);
        assert_eq!(out.status.code(), Some(2));
        let error = text(&out.stderr);
        assert!(error.starts_with("linuxfit: ") && error.contains(reason), "{error}");
    }
    assert_eq!(linuxfit(&["--from", "no such file"]).status.code(), Some(2));
}

#[test]
fn names_from_linux_are_read_too() {
    let out = from_stdin(b"pci:v00008086d00002723sv00008086sd00000084bc02sc80i00\n", &["--json"]);
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["parts"][0]["kind"], "Wi-Fi");
    assert_eq!(answer["parts"][0]["systems"]["mint"]["driver"], "iwlwifi");
    assert_eq!(out.status.code(), Some(0));
}

/// Whatever this computer is, its saved list gives the same parts.
#[test]
fn a_saved_list_gives_the_same_answer() {
    let folder = Folder::new("save");
    let file = folder.file("parts.json");
    let here = linuxfit(&["--json"]);
    if here.status.code() == Some(2) {
        // A container without devices says so, and that is an answer as well.
        assert!(text(&here.stderr).starts_with("linuxfit: "));
        return;
    }
    assert!(linuxfit(&["--save", &file]).status.success());
    let there = linuxfit(&["--from", &file, "--json"]);
    let read = |out: &Output| serde_json::from_slice::<Value>(&out.stdout).unwrap()["parts"].clone();
    assert_eq!(read(&here), read(&there));
}

#[test]
fn the_systems_have_their_kernels() {
    let out = text(&linuxfit(&["--systems"]).stdout);
    assert_eq!(out.lines().filter(|l| l.contains("kernel ")).count(), 4, "{out}");
}
