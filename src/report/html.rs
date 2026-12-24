//! A page that needs nothing else: no script, no font, no picture from elsewhere.

use std::fmt::Write;

use super::Report;
use crate::judge::Verdict;

/// Names of parts come from the computer, so nothing in them may act as HTML.
fn safe(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn mark(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Ready => "✓",
        Verdict::Check => "?",
        Verdict::Step => "+",
        Verdict::Missing => "✗",
    }
}

fn cell(verdict: Verdict) -> String {
    format!(
        r#"<span class="lf-v lf-{}"><b aria-hidden="true">{}</b> {}</span>"#,
        verdict.id(),
        mark(verdict),
        verdict.word()
    )
}

/// The result alone, for a page that has its own looks.
pub fn fragment(report: &Report) -> String {
    let mut h = String::new();
    // Writing into a String cannot fail.
    let _ = body(report, &mut h);
    h
}

fn body(report: &Report, h: &mut String) -> std::fmt::Result {
    writeln!(h, r#"<p class="lf-answer">{}</p>"#, safe(&report.answer()))?;
    if let Some(line) = report.computer_line() {
        writeln!(h, r#"<p class="lf-pc">{}</p>"#, safe(&line))?;
    }
    if report.other_processor().is_some() {
        return Ok(());
    }

    writeln!(h, r#"<ol class="lf-systems">"#)?;
    for s in &report.summary {
        let system = &report.tables.systems[s.system];
        let mut needs = format!("Linux {}", system.kernel.split(['-', '+']).next().unwrap_or(""));
        if system.memory.0 > 0 {
            write!(needs, " · asks for {} GB of memory and {} GB of disk", system.memory.0, system.disk)?;
        }
        writeln!(
            h,
            r#"<li><a href="{}">{}</a><p class="lf-{}">{}</p><small>{}</small></li>"#,
            safe(&system.site),
            safe(&system.name),
            s.verdict.id(),
            safe(&sentence(&s.line)),
            safe(&needs)
        )?;
    }
    writeln!(h, "</ol>")?;

    writeln!(
        h,
        r#"<div class="lf-scroll" tabindex="0" role="region" aria-label="Every part"><table class="lf-parts"><thead><tr><th scope="col">Part</th>"#
    )?;
    for system in &report.tables.systems {
        writeln!(h, r#"<th scope="col">{}</th>"#, safe(&system.name))?;
    }
    writeln!(h, "</tr></thead><tbody>")?;
    for part in &report.parts {
        let driver = report.driver(part).map(|d| format!(" · {}", safe(d))).unwrap_or_default();
        write!(
            h,
            r#"<tr><th scope="row"><small>{}</small>{}<small><code>{}</code>{driver}</small></th>"#,
            part.kind.title(),
            safe(&report.name(part)),
            report.ids(part)
        )?;
        for finding in &part.findings {
            write!(h, "<td>{}</td>", cell(finding.verdict))?;
        }
        writeln!(h, "</tr>")?;
        let notes = report.notes(part);
        if !notes.is_empty() {
            write!(h, r#"<tr class="lf-notes"><td colspan="{}">"#, part.findings.len() + 1)?;
            for (systems, note) in notes {
                let who = if systems.is_empty() {
                    String::new()
                } else {
                    format!("<b>{}:</b> ", safe(&report.systems(&systems)))
                };
                write!(h, "<p>{who}{}</p>", safe(note))?;
            }
            writeln!(h, "</td></tr>")?;
        }
    }
    writeln!(h, "</tbody></table></div>")?;

    writeln!(h, r#"<h2>Before you start</h2><ul class="lf-advice">"#)?;
    for line in report.advice() {
        writeln!(h, "<li>{}</li>", safe(&line))?;
    }
    writeln!(h, "</ul>")?;
    writeln!(
        h,
        r#"<p class="lf-small">Compared with the driver tables of these systems of {}. A driver in the table is not a promise that every feature works; the USB stick shows that.</p>"#,
        safe(&report.tables.made)
    )
}

fn sentence(text: &str) -> String {
    let mut c = text.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() + "."
}

/// A whole page, as `--html` writes it.
pub fn page(report: &Report) -> String {
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>Will Linux work on this PC?</title>
<style>
{}</style>
</head>
<body>
<main>
<h1>Will Linux work on this PC?</h1>
{}<footer>Made by <a href="https://kindware.dev/linuxfit/">linuxfit {}</a>. This page was made on this computer and nothing was sent anywhere.</footer>
</main>
</body>
</html>
"#,
        include_str!("page.css"),
        fragment(report),
        env!("CARGO_PKG_VERSION")
    )
}
