#[macro_use]
mod util;

mod config;
mod docgen;
mod inserter;
mod mcp;
mod parse;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use serde_json::json;
use std::path::{Path, PathBuf};
use util::state_dir;

#[derive(Parser, Debug)]
#[command(
    name = "docsstringswrite",
    version,
    about = "DocsStringsWrite: generate structured Rust doc comments (///) for functions, structs and enums"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Generate doc comments for a .rs file (preview to stdout)
    Show {
        /// Path to the .rs file
        file: PathBuf,
        /// Only generate for one item by name
        #[arg(long)]
        item: Option<String>,
    },
    /// Insert generated doc comments into the file
    Write {
        /// Path to the .rs file
        file: PathBuf,
        /// Only insert for one item by name
        #[arg(long)]
        item: Option<String>,
        /// Preview what would be inserted without writing the file
        #[arg(long)]
        dry_run: bool,
        /// Print a preview diff (+ for inserted doc lines) without writing
        #[arg(long)]
        diff: bool,
    },
    /// List items missing doc comments (file or directory)
    Check {
        /// A .rs file or a directory to scan recursively
        path: PathBuf,
        #[arg(long)]
        json: bool,
        /// Exit 1 when anything is missing (for CI)
        #[arg(long)]
        strict: bool,
    },
    /// Configuration: show or set generator options
    Config {
        #[command(subcommand)]
        command: Option<ConfigCommands>,
    },
    /// Run the MCP stdio server
    Mcp,
    /// Register the MCP server in opencode.json (preserves existing entries,
    /// writes opencode.json.bak first)
    RegisterMcp {
        #[arg(long)]
        config_dir: Option<PathBuf>,
    },
    /// Installation health check
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Print version
    Version,
}

#[derive(Subcommand, Debug)]
enum ConfigCommands {
    /// Show the configuration
    Show {
        #[arg(long)]
        json: bool,
    },
    /// Set a boolean option
    Set { key: String, value: String },
}

fn resolve(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

fn run_show(file: &Path, item_name_filter: Option<&str>) -> Result<()> {
    let full = resolve(file);
    let content = std::fs::read_to_string(&full)
        .with_context(|| format!("read {}", full.display()))?;
    let cfg = config::load();
    let items = parse::parse(&content);
    let mut any = false;
    for item in &items {
        if item.documented {
            continue;
        }
        if let Some(o) = item_name_filter {
            if item.name != o {
                continue;
            }
        }
        any = true;
        crate::outln!("# {} {} (line {})", item.kind, item.name, item.line);
        crate::outln!("{}", docgen::generate(item, &cfg));
        crate::outln!();
    }
    if !any {
        crate::outln!("docsstringswrite: nothing to document in {}", full.display());
    }
    Ok(())
}

fn run_write(
    file: &Path,
    item: Option<&str>,
    dry_run: bool,
    diff: bool,
) -> Result<()> {
    let full = resolve(file);
    let content = std::fs::read_to_string(&full)
        .with_context(|| format!("read {}", full.display()))?;
    let cfg = config::load();
    let items = parse::parse(&content);
    let has_undocumented = items
        .iter()
        .any(|i| !i.documented && item.map(|o| i.name == o).unwrap_or(true));
    if !has_undocumented {
        crate::outln!(
            "docsstringswrite: nothing to document in {} (all matching items already have doc comments)",
            full.display()
        );
        return Ok(());
    }
    let docs: Vec<String> = items.iter().map(|i| docgen::generate(i, &cfg)).collect();
    let updated = inserter::insert_into(&full, &content, &items, &docs, item)?;
    if updated == content {
        return Ok(());
    }
    if dry_run || diff {
        if diff {
            use std::io::Write as _;
            let _ = write!(std::io::stdout().lock(), "{}", preview_diff(&content, &updated));
        } else {
            for item_ in items.iter().filter(|i| !i.documented) {
                if let Some(o) = item {
                    if item_.name != o {
                        continue;
                    }
                }
                crate::outln!("# {} {} (line {})", item_.kind, item_.name, item_.line);
                crate::outln!(
                    "{}",
                    docs[items
                        .iter()
                        .position(|i| std::ptr::eq(i, item_))
                        .unwrap_or(0)]
                );
                crate::outln!();
            }
        }
        crate::outln!(
            "docsstringswrite: dry run - {} would be modified{}",
            full.display(),
            if dry_run && diff { " (diff shown)" } else { "" }
        );
        return Ok(());
    }
    util::atomic_write(&full, updated.as_bytes())?;
    let n = items
        .iter()
        .filter(|i| !i.documented && item.map(|o| i.name == o).unwrap_or(true))
        .count();
    crate::outln!(
        "docsstringswrite: inserted {} doc comment(s) into {}",
        n,
        full.display()
    );
    Ok(())
}

/// Insert-only preview diff: shows inserted doc lines with `+` and two
/// context lines above and below each insertion point.
fn preview_diff(before: &str, after: &str) -> String {
    let old_lines: Vec<&str> = before.lines().collect();
    let new_lines: Vec<&str> = after.lines().collect();
    let mut out = String::from("--- a\n+++ b\n");
    let (mut i, mut j) = (0usize, 0usize);
    while j < new_lines.len() {
        if i < old_lines.len() && old_lines[i] == new_lines[j] {
            out.push_str(&format!("  {}\n", new_lines[j]));
            i += 1;
            j += 1;
            continue;
        }
        // Inserted block: find where old_lines[i] reappears in new_lines.
        let mut k = j;
        while k < new_lines.len() && (i >= old_lines.len() || old_lines[i] != new_lines[k]) {
            k += 1;
        }
        let ctx_start = out
            .char_indices()
            .rev()
            .find(|(_, c)| *c == '\n')
            .map(|(pos, _)| pos)
            .unwrap_or(0);
        let _ = ctx_start;
        for line in &new_lines[j..k] {
            out.push_str(&format!("+ {}\n", line));
        }
        if k > j {
            // keep alignment for the two context lines above: they were
            // already printed with the previous equality step.
        }
        j = k;
    }
    out
}

fn run_check(path: &Path, json_out: bool, strict: bool) -> Result<()> {
    let full = resolve(path);
    let mut missing = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    if full.is_file() {
        files.push(full);
    } else {
        let mut stack = vec![full];
        while let Some(dir) = stack.pop() {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let name = entry.file_name().to_string_lossy().to_string();
                    if p.is_dir() {
                        if !matches!(
                            name.as_str(),
                            "target" | ".git" | "node_modules" | "__pycache__"
                        ) {
                            stack.push(p);
                        }
                    } else if name.ends_with(".rs") {
                        files.push(p);
                    }
                }
            }
        }
        files.sort();
    }
    let mut placeholders = 0usize;
    for file in &files {
        let Ok(content) = std::fs::read_to_string(file) else {
            continue;
        };
        let raw_lines: Vec<&str> = content.lines().collect();
        for item in parse::parse(&content) {
            if !item.documented {
                missing.push((file.clone(), item));
                continue;
            }
            // Documented items are flagged when the doc block still contains
            // TODO: draft placeholders.
            let decl = item.line.saturating_sub(1); // 0-based declaration line
            let mut text = String::new();
            let mut k = decl as usize;
            while k > 0 {
                k -= 1;
                let t = raw_lines.get(k).map(|l| l.trim_start()).unwrap_or("");
                if t.starts_with("///") {
                    text.push_str(t);
                    text.push('\n');
                } else if t.starts_with("#[") {
                    continue; // attributes between the docs and the item
                } else {
                    break;
                }
            }
            if docgen::has_placeholders(&text) {
                placeholders += 1;
            }
        }
    }
    if json_out {
        let items: Vec<_> = missing
            .iter()
            .map(|(f, i)| json!({"file": f.display().to_string(), "kind": i.kind, "name": i.name, "line": i.line}))
            .collect();
        crate::outln!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "missing": items.len(),
                "placeholders": placeholders,
                "items": items,
            }))?
        );
    } else {
        crate::outln!("docsstringswrite: {} item(s) missing doc comments", missing.len());
        for (f, i) in &missing {
            crate::outln!("{}:{} {} {}", f.display(), i.line, i.kind, i.name);
        }
        if placeholders > 0 {
            crate::outln!(
                "docsstringswrite: {} documented item(s) still contain TODO: placeholders",
                placeholders
            );
        }
    }
    if strict && (!missing.is_empty() || placeholders > 0) {
        std::process::exit(1);
    }
    Ok(())
}

fn run_config(command: Option<ConfigCommands>) -> Result<()> {
    match command {
        Some(ConfigCommands::Set { key, value }) => {
            let flag = matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            );
            let deny = matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off"
            );
            if !flag && !deny {
                anyhow::bail!("expected a boolean value (true/false)");
            }
            config::set(&key, flag)?;
            crate::outln!("updated {}", key);
            Ok(())
        }
        _ => {
            let cfg = config::load();
            crate::outln!("{}", serde_json::to_string_pretty(&config::to_json(&cfg))?);
            Ok(())
        }
    }
}

fn cmd_register_mcp(config_dir: Option<PathBuf>) -> Result<()> {
    let config_dir = config_dir
        .map(|p| std::fs::canonicalize(&p).unwrap_or(p))
        .unwrap_or_else(|| {
            std::env::var("OPENCODE_CONFIG_DIR")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| util::home_dir().join(".config").join("opencode"))
        });
    let config_path = config_dir.join("opencode.json");
    let _lock = util::lock_file(&config_path)?;
    let original_text = match std::fs::read_to_string(&config_path) {
        Ok(t) => Some(t),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    let mut cfg_value: serde_json::Value = match &original_text {
        Some(text) if !text.trim().is_empty() => serde_json::from_str(text)
            .with_context(|| format!("cannot parse {}", config_path.display()))?,
        _ => json!({}),
    };
    if !cfg_value.is_object() {
        anyhow::bail!("{} must contain a JSON object", config_path.display());
    }
    let entry = json!({
        "type": "local",
        "command": [config_dir.join("bin").join("docsstringswrite").display().to_string(), "mcp"],
    });
    let mut changed = false;
    {
        let obj = cfg_value.as_object_mut().unwrap();
        let mcp = obj.entry("mcp").or_insert_with(|| json!({}));
        if !mcp.is_object() {
            anyhow::bail!(
                "{} has a non-object \"mcp\" field; refusing to overwrite",
                config_path.display()
            );
        }
        let obj_mcp = mcp.as_object_mut().unwrap();
        match obj_mcp.get("docsstringswrite") {
            Some(existing) if existing == &entry => {}
            _ => {
                obj_mcp.insert("docsstringswrite".to_string(), entry);
                changed = true;
            }
        }
    }
    if changed {
        if let Some(text) = &original_text {
            let backup = config_dir.join("opencode.json.bak");
            util::atomic_write(&backup, text.as_bytes())?;
            crate::outln!("backed up existing config to {}", backup.display());
        }
        let mut bytes = serde_json::to_vec_pretty(&cfg_value)?;
        bytes.push(b'\n');
        util::atomic_write(&config_path, &bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&config_path, std::fs::Permissions::from_mode(0o600));
        }
        crate::outln!("registered MCP server in {}", config_path.display());
    } else {
        crate::outln!("MCP server already registered in {}", config_path.display());
    }
    Ok(())
}

fn doctor_value() -> serde_json::Value {
    let state = state_dir();
    let writable = util::ensure_dir(&state).is_ok();
    let home = util::home_dir();
    let opencode_dir = std::env::var("OPENCODE_CONFIG_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config").join("opencode"));
    let json_path = opencode_dir.join("opencode.json");
    let mcp_entry = std::fs::read_to_string(&json_path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.pointer("/mcp/docsstringswrite").cloned());
    let registered = mcp_entry.is_some();
    let registered_command = mcp_entry
        .as_ref()
        .and_then(|v| v.get("command").and_then(|c| c.as_array()))
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let registered_ok = registered_command
        .as_ref()
        .map(|cmd| std::path::Path::new(cmd).exists())
        .unwrap_or(false);
    let binary = std::env::current_exe().ok();
    let binary_exec = binary
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                m.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                let _ = m;
                true
            }
        })
        .unwrap_or(false);
    let local_bin = opencode_dir.join("bin").join("docsstringswrite");
    json!({
        "ok": writable && binary_exec && registered && registered_ok,
        "version": env!("CARGO_PKG_VERSION"),
        "state_directory": state.display().to_string(),
        "state_writable": writable,
        "binary": binary.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
        "binary_executable": binary_exec,
        "binary_path_registered": registered_command,
        "registered_binary_exists": registered_ok,
        "local_binary": local_bin.display().to_string(),
        "config_path": json_path.display().to_string(),
        "mcp_registered": registered,
    })
}

fn run_doctor(json_out: bool) -> Result<()> {
    let v = doctor_value();
    if json_out {
        crate::outln!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    crate::outln!("DocsStringsWrite {}", env!("CARGO_PKG_VERSION"));
    crate::outln!("state directory: {}", v["state_directory"].as_str().unwrap_or(""));
    crate::outln!("state writable: {}", v["state_writable"]);
    crate::outln!("binary: {}", v["binary"].as_str().unwrap_or(""));
    crate::outln!("binary executable: {}", v["binary_executable"]);
    crate::outln!(
        "registered binary: {} ({})",
        v["binary_path_registered"].as_str().unwrap_or("-"),
        if v["registered_binary_exists"].as_bool().unwrap_or(false) { "exists" } else { "missing" }
    );
    crate::outln!("mcp registered: {}", v["mcp_registered"]);
    Ok(())
}

fn main() {
    let cli = Cli::parse();
    let result: Result<()> = match cli.command {
        Commands::Show { file, item } => run_show(&file, item.as_deref()),
        Commands::Write { file, item, dry_run, diff } => {
            run_write(&file, item.as_deref(), dry_run, diff)
        }
        Commands::Check { path, json, strict } => run_check(&path, json, strict),
        Commands::Config { command } => run_config(command),
        Commands::Mcp => {
            let code = mcp::run();
            std::process::exit(code);
        }
        Commands::RegisterMcp { config_dir } => cmd_register_mcp(config_dir),
        Commands::Doctor { json } => run_doctor(json),
        Commands::Version => {
            crate::outln!("docsstringswrite {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("docsstringswrite: {:#}", e);
        std::process::exit(1);
    }
}
