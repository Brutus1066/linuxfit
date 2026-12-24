//! For other programs.

use serde_json::{Value, json};

use super::Report;

pub fn write(report: &Report) -> Value {
    let systems = &report.tables.systems;
    json!({
        "linuxfit": 1,
        "tables": report.tables.made,
        "computer": report.computer,
        "answer": report.answer(),
        "systems": report.summary.iter().map(|s| {
            let system = &systems[s.system];
            json!({
                "id": system.id,
                "name": system.name,
                "kernel": system.kernel,
                "verdict": s.verdict.id(),
                "summary": s.line,
            })
        }).collect::<Vec<_>>(),
        "parts": report.parts.iter().map(|part| json!({
            "kind": part.kind.title(),
            "name": part.name,
            "ids": part.ids.iter().map(|id| id.to_string()).collect::<Vec<_>>(),
            "systems": part.findings.iter().zip(systems).map(|(f, system)| (system.id.clone(), json!({
                "verdict": f.verdict.id(),
                "driver": f.driver,
                "note": f.note,
            }))).collect::<serde_json::Map<_, _>>(),
        })).collect::<Vec<_>>(),
    })
}
