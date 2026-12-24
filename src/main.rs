//! The command line of linuxfit.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use linuxfit::input::{self, List};
use linuxfit::judge::Verdict;
use linuxfit::report::{Report, html, json, text};
use linuxfit::scan;
use linuxfit::tables::Tables;

/// Will Linux work on this PC?
///
/// Compares the parts of this computer with the driver tables inside Linux Mint,
/// Ubuntu, Debian and Fedora. It changes nothing, needs no administrator rights
/// and sends nothing anywhere.
#[derive(Parser)]
#[command(
    version,
    after_help = "Exit code: 0 a system has everything, 1 every system needs something, 2 it did not work."
)]
struct Args {
    /// Write the result as a web page
    #[arg(long, value_name = "FILE")]
    html: Option<PathBuf>,

    /// Show the result as JSON
    #[arg(long, conflicts_with = "html")]
    json: bool,

    /// Read the parts from a list instead of this computer ("-" for standard input)
    #[arg(long, value_name = "FILE")]
    from: Option<PathBuf>,

    /// Only write the list of parts, to check it on another computer
    #[arg(long, value_name = "FILE", conflicts_with_all = ["html", "json", "from"])]
    save: Option<PathBuf>,

    /// Show which systems the tables are from
    #[arg(long, conflicts_with_all = ["html", "json", "from", "save"])]
    systems: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    // Started with a double click there is no terminal to read, so a page is better.
    let clicked = std::env::args_os().len() == 1 && started_with_a_click();
    match run(&args, clicked) {
        Ok(code) => code,
        Err(e) => {
            anstream::eprintln!("linuxfit: {e}");
            if clicked {
                wait();
            }
            ExitCode::from(2)
        }
    }
}

fn run(args: &Args, clicked: bool) -> Result<ExitCode, String> {
    let tables = Tables::built_in();
    if args.systems {
        println!("Tables of {}", tables.made);
        for s in &tables.systems {
            println!("{:14}  kernel {}", s.name, s.kernel);
        }
        return Ok(ExitCode::SUCCESS);
    }
    if let Some(file) = &args.save {
        let saved = scan::this_computer()?;
        let mut text = serde_json::to_string_pretty(&saved).map_err(|e| e.to_string())?;
        text.push('\n');
        create(file, &text)?;
        println!(
            "Wrote {}. It holds the names and model numbers of the parts, no serial numbers.",
            file.display()
        );
        return Ok(ExitCode::SUCCESS);
    }

    let list: List = match &args.from {
        Some(file) => input::read(&open(file)?)?,
        None => scan::this_computer()?.list(),
    };
    let report = Report::new(&tables, &list);
    let code = if report.other_processor().is_some() {
        ExitCode::from(2)
    } else {
        ExitCode::from(u8::from(report.summary.iter().all(|s| s.verdict != Verdict::Ready)))
    };

    if let Some(file) = &args.html {
        create(file, &html::page(&report))?;
        println!("Wrote {}", file.display());
        return Ok(code);
    }
    if args.json {
        let text = serde_json::to_string_pretty(&json::write(&report)).map_err(|e| e.to_string())?;
        finish(writeln!(io::stdout(), "{text}"))?;
        return Ok(code);
    }
    finish(text::write(&mut anstream::stdout().lock(), &report, width()))?;
    if clicked {
        let file = page_of_its_own(&html::page(&report))?;
        println!("\nThe same as a page: {}", file.display());
        show(&file);
        wait();
    }
    Ok(code)
}

/// `linuxfit | head` closes the pipe early, which is no mistake.
fn finish(result: io::Result<()>) -> Result<(), String> {
    match result {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(e.to_string()),
        _ => Ok(()),
    }
}

fn open(file: &Path) -> Result<String, String> {
    let mut bytes = Vec::new();
    if file == Path::new("-") {
        io::stdin().read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    } else {
        bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    input::decode(&bytes)
}

/// Never over a file that is there already.
fn create(file: &Path, text: &str) -> Result<(), String> {
    fs::File::create_new(file).and_then(|mut f| f.write_all(text.as_bytes())).map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => {
            format!("{} is there already. Choose another name.", file.display())
        }
        _ => format!("{}: {e}", file.display()),
    })
}

fn page_of_its_own(page: &str) -> Result<PathBuf, String> {
    let folder = std::env::temp_dir();
    for number in 1..1000 {
        let file = folder.join(format!("linuxfit-{number}.html"));
        if !file.exists() {
            return create(&file, page).map(|()| file);
        }
    }
    Err(format!("{} is full of old pages of linuxfit. Delete them.", folder.display()))
}

fn wait() {
    println!("\nPress Enter to close this window.");
    let _ = io::stdin().read_line(&mut String::new());
}

fn width() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|c| c.parse().ok())
        .or_else(console_width)
        .unwrap_or(100)
        .clamp(60, 120)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn started_with_a_click() -> bool {
    use windows_sys::Win32::System::Console::GetConsoleProcessList;
    let mut list = [0u32; 2];
    // SAFETY: the length of the list is passed with it.
    // Alone in its console: Windows opened the window for this program.
    unsafe { GetConsoleProcessList(list.as_mut_ptr(), list.len() as u32) == 1 }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn console_width() -> Option<usize> {
    use windows_sys::Win32::System::Console::{
        CONSOLE_SCREEN_BUFFER_INFO, GetConsoleScreenBufferInfo, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: a valid place for the answer; a handle that is no console gives an error.
    let known = unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE), &mut info) } != 0;
    known.then(|| (info.srWindow.Right - info.srWindow.Left) as usize)
}

/// Opens the page in the browser. The path is ours and holds nothing to run.
#[cfg(windows)]
fn show(file: &Path) {
    let _ = std::process::Command::new("explorer.exe").arg(file).spawn();
}

#[cfg(not(windows))]
fn started_with_a_click() -> bool {
    false
}

#[cfg(not(windows))]
fn console_width() -> Option<usize> {
    None
}

#[cfg(not(windows))]
fn show(_file: &Path) {}
