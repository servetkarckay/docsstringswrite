//! Insertion logic: place the generated doc block above the item's
//! attribute lines, preserving indentation from the declaration line.

use anyhow::{bail, Result};
use crate::parse::Item;
use std::path::Path;

pub fn insert_into(
    path: &Path,
    content: &str,
    items: &[Item],
    docs: &[String],
    only_name: Option<&str>,
) -> Result<String> {
    let mut selected: Vec<(usize, &Item, &String)> = Vec::new();
    for (item, doc) in items.iter().zip(docs.iter()) {
        if item.documented {
            continue;
        }
        if let Some(name) = only_name {
            if item.name != name {
                continue;
            }
        }
        selected.push((item.doc_insert_line as usize, item, doc));
    }
    if selected.is_empty() {
        bail!("no undocumented matching items to document");
    }
    selected.sort_by_key(|(line, _, _)| *line);
    let mut out_lines: Vec<String> = content.lines().map(str::to_string).collect();
    // Insert bottom-up so earlier indices stay valid.
    for (line_idx, item, doc) in selected.iter().rev() {
        let indent = out_lines
            .get(item.line as usize)
            .map(|l| l.len() - l.trim_start().len())
            .unwrap_or(0);
        let pad = " ".repeat(indent);
        let indented: String = doc
            .lines()
            .map(|l| {
                if l.is_empty() {
                    format!("{}///", pad)
                } else {
                    format!("{}{}", pad, l)
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        out_lines.insert(*line_idx, indented);
    }
    let mut out = out_lines.join("\n");
    if content.ends_with('\n') && !out.ends_with('\n') {
        out.push('\n');
    }
    let _ = path;
    Ok(out)
}
