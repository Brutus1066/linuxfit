//! For the terminal.

use std::io::{self, Write};

use anstyle::{AnsiColor, Style};

use super::Report;
use crate::judge::{Part, Verdict};

const BOLD: Style = Style::new().bold();
const DIM: Style = Style::new().dimmed();

fn colour(verdict: Verdict) -> Style {
    let colour = match verdict {
        Verdict::Ready => AnsiColor::Green,
        Verdict::Check => AnsiColor::Cyan,
        Verdict::Step => AnsiColor::Yellow,
        Verdict::Missing => AnsiColor::Red,
    };
    colour.on_default()
}

/// Exactly `width` wide, cut when it is longer. Characters count as one each,
/// which is right for the names that makers give their parts.
fn fixed(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        format!("{text:width$}")
    } else {
        text.chars().take(width - 1).chain(['…']).collect()
    }
}

/// The number stays when the name is cut.
fn named(part: &Part, width: usize) -> String {
    let count = match part.ids.len() {
        1 => String::new(),
        many => format!(" ({many}×)"),
    };
    let room = width - count.chars().count();
    fixed(&(fixed(&part.name, room.min(part.name.chars().count())) + &count), width)
}

fn wrapped(out: &mut dyn Write, text: &str, indent: usize, width: usize) -> io::Result<()> {
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty()
            && line.chars().count() + 1 + word.chars().count() > width.saturating_sub(indent).max(20)
        {
            writeln!(out, "{:indent$}{line}", "")?;
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    writeln!(out, "{:indent$}{line}", "")
}

/// The first word of its name, or two when that is "Linux".
fn short(name: &str) -> &str {
    name.trim_start_matches("Linux ").split(' ').next().unwrap_or(name)
}

pub fn write(out: &mut dyn Write, report: &Report, width: usize) -> io::Result<()> {
    writeln!(out)?;
    write!(out, "{BOLD}")?;
    wrapped(out, &report.answer(), 0, width)?;
    write!(out, "{BOLD:#}")?;
    if let Some(line) = report.computer_line() {
        writeln!(out, "{DIM}{line}{DIM:#}")?;
    }
    if report.other_processor().is_some() {
        return Ok(());
    }
    writeln!(out)?;
    for s in &report.summary {
        let c = colour(s.verdict);
        writeln!(out, "  {BOLD}{}{BOLD:#}  {c}{}{c:#}", fixed(report.system(s.system), 14), s.line)?;
    }

    let systems = &report.tables.systems;
    let columns = systems.len() * 11;
    let name = width.saturating_sub(columns + 18).clamp(16, 44);
    writeln!(out)?;
    write!(out, "{DIM}{}", fixed("", 16 + name + 2))?;
    for system in systems {
        write!(out, "{}", fixed(short(&system.name), 11))?;
    }
    writeln!(out, "{DIM:#}")?;
    let mut last = None;
    for part in &report.parts {
        let kind = if last == Some(part.kind) { "" } else { part.kind.title() };
        last = Some(part.kind);
        write!(out, "{}{}  ", fixed(kind, 16), named(part, name))?;
        for finding in &part.findings {
            let c = colour(finding.verdict);
            write!(out, "{c}{}{c:#}", fixed(finding.verdict.word(), 11))?;
        }
        writeln!(out)?;
    }

    let mut first = true;
    for part in &report.parts {
        let notes = report.notes(part);
        if notes.is_empty() {
            continue;
        }
        if std::mem::take(&mut first) {
            writeln!(out, "\n{BOLD}What to know{BOLD:#}")?;
        }
        writeln!(out, "\n  {}: {} {DIM}{}{DIM:#}", part.kind.title(), report.name(part), report.ids(part))?;
        for (about, note) in notes {
            let who = if about.is_empty() { String::new() } else { format!("{}: ", report.systems(&about)) };
            wrapped(out, &format!("{who}{note}"), 4, width)?;
        }
    }

    writeln!(out, "\n{BOLD}Before you start{BOLD:#}\n")?;
    for line in report.advice() {
        write!(out, "  - ")?;
        let mut text = Vec::new();
        wrapped(&mut text, &line, 4, width)?;
        out.write_all(text.get(4..).unwrap_or_default())?;
    }
    writeln!(
        out,
        "\n{DIM}Compared with the driver tables of these systems of {}. Nothing was sent anywhere.{DIM:#}",
        report.tables.made
    )
}
