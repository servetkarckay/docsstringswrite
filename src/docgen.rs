//! Doc-comment generation: structured `///` blocks per item kind, following
//! the rustdoc conventions (Arguments/Returns/Fields/Variants/Safety/Errors/
//! Examples). Deterministic; descriptions are placeholders for the author.

use crate::config::Config;
use crate::parse::Item;

fn block(lines: Vec<String>) -> String {
    lines
        .into_iter()
        .map(|l| {
            if l.is_empty() {
                "///".to_string()
            } else {
                format!("/// {}", l)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn generate(item: &Item, config: &Config) -> String {
    match item.kind.as_str() {
        "fn" => generate_fn(item, config),
        "struct" => generate_struct(item, config),
        "enum" => generate_enum(item, config),
        "trait" => generate_trait(item, config),
        "union" => generate_union(item, config),
        "type" => generate_type_alias(item),
        _ => String::new(),
    }
}

/// True when a doc block still contains `TODO:` draft placeholders.
pub fn has_placeholders(doc: &str) -> bool {
    doc.contains("TODO:")
}

/// Type aliases get a summary line plus the aliased type; there are no
/// sections to fill in.
fn generate_type_alias(item: &Item) -> String {
    let mut lines = vec![format!(
        "TODO: Describe the `{}{}` type alias.",
        item.name, item.generics
    )];
    if !item.return_type.is_empty() {
        lines.push(String::new());
        lines.push(format!("- Alias for: `{}`", item.return_type));
    }
    block(lines)
}

fn examples_allowed(item: &Item, config: &Config) -> bool {
    if !config.include_examples {
        return false;
    }
    if config.examples_only_public_or_extern && !(item.is_pub || item.is_extern) {
        return false;
    }
    true
}

fn generate_fn(item: &Item, config: &Config) -> String {
    let mut lines = vec![format!("TODO: Describe the {}function.", {
        if item.is_unsafe {
            "unsafe "
        } else if item.is_extern {
            "extern "
        } else if item.is_async {
            "async "
        } else {
            ""
        }
    })];
    lines.push(String::new());
    if !item.params.is_empty() {
        lines.push("# Arguments".to_string());
        lines.push(String::new());
        for p in &item.params {
            lines.push(format!("- `{}` (`{}`) - TODO: describe this parameter.", p.name, p.ty));
        }
        lines.push(String::new());
    }
    if !item.return_type.is_empty() && item.return_type != "()" {
        lines.push("# Returns".to_string());
        lines.push(String::new());
        lines.push(format!("- `{}` - TODO: describe the return value.", item.return_type));
        lines.push(String::new());
    }
    if item.return_type.contains("Result") {
        lines.push("# Errors".to_string());
        lines.push(String::new());
        lines.push("- TODO: describe when this function returns an error.".to_string());
        lines.push(String::new());
    }
    if item.is_unsafe {
        lines.push("# Safety".to_string());
        lines.push(String::new());
        lines.push("- **The caller must ensure that:**".to_string());
        lines.push("- Any internal state or memory accessed by this function is in a valid state.".to_string());
        lines.push("- Preconditions specific to this function's logic are satisfied.".to_string());
        lines.push("- This function is only called in the correct program state to avoid UB.".to_string());
        if config.include_safety_details {
            lines.push("- **This function is `unsafe` because:**".to_string());
            lines.push("- TODO: describe the unsafe behavior.".to_string());
        }
        lines.push(String::new());
    }
    if examples_allowed(item, config) {
        let tag = if item.is_unsafe { "no_run" } else { "" };
        lines.push("# Examples".to_string());
        lines.push(String::new());
        lines.push(format!("```{}", tag));
        if !item.generics.is_empty() {
            lines.push("use crate::...;".to_string());
        } else {
            lines.push("use crate::...;".to_string());
        }
        lines.push(String::new());
        if item.is_unsafe {
            lines.push("// SAFETY: The caller guarantees all invariants are met.".to_string());
            lines.push("unsafe {".to_string());
            lines.push(format!("let _ = {}();", item.name));
            lines.push("}".to_string());
        } else {
            lines.push(format!("let _ = {}();", item.name));
        }
        lines.push("```".to_string());
    }
    block(lines)
}

fn generate_struct(item: &Item, config: &Config) -> String {
    let mut lines = vec!["TODO: Describe this struct.".to_string(), String::new()];
    if !item.fields.is_empty() {
        lines.push("# Fields".to_string());
        lines.push(String::new());
        for f in &item.fields {
            lines.push(format!("- `{}` (`{}`) - Describe this field.", f.name, f.ty));
        }
        lines.push(String::new());
    }
    if examples_allowed(item, config) {
        lines.push("# Examples".to_string());
        lines.push(String::new());
        lines.push("```".to_string());
        lines.push("use crate::...;".to_string());
        lines.push(String::new());
        if !item.fields.is_empty() {
            lines.push(format!("let s = {} {{", item.name));
            for f in &item.fields {
                lines.push(format!("    {}: value,", f.name));
            }
            lines.push("};".to_string());
        } else {
            lines.push(format!("let s = {};", item.name));
        }
        lines.push("```".to_string());
    }
    block(lines)
}

fn generate_trait(item: &Item, config: &Config) -> String {
    let mut lines = vec!["TODO: Describe this trait.".to_string(), String::new()];
    if !item.methods.is_empty() {
        lines.push("# Required methods".to_string());
        lines.push(String::new());
        for (mname, msig) in &item.methods {
            lines.push(format!("- `{}` - TODO: describe this method.", mname));
            lines.push(String::new());
            lines.push(format!("```"));
            lines.push(format!("{};", msig));
            lines.push("```".to_string());
            lines.push(String::new());
        }
    }
    if examples_allowed(item, config) {
        lines.push("# Examples".to_string());
        lines.push(String::new());
        lines.push("```".to_string());
        lines.push("use crate::...;".to_string());
        lines.push(String::new());
        lines.push(format!("struct ImplType;"));
        lines.push(String::new());
        lines.push(format!("impl {} for ImplType {{", item.name));
        for (_mname, msig) in &item.methods {
            // Strip a leading visibility or self from the signature when
            // rendering the impl placeholder.
            let mut body = msig.trim().to_string();
            for prefix in ["pub ", "pub(crate) ", "async ", "unsafe "] {
                if let Some(rest) = body.strip_prefix(prefix) {
                    body = rest.trim_start().to_string();
                }
            }
            let head = body.split('{').next().unwrap_or(&body).trim().to_string();
            lines.push(format!("    {} {{", head));
            lines.push("        todo!()".to_string());
            lines.push("    }".to_string());
        }
        lines.push("}".to_string());
        lines.push("```".to_string());
    }
    block(lines)
}

fn generate_union(item: &Item, config: &Config) -> String {
    let mut lines = vec!["TODO: Describe this union.".to_string(), String::new()];
    if !item.fields.is_empty() {
        lines.push("# Fields".to_string());
        lines.push(String::new());
        for f in &item.fields {
            lines.push(format!("- `{}` (`{}`) - Describe this field.", f.name, f.ty));
        }
        lines.push(String::new());
    }
    lines.push("# Safety".to_string());
    lines.push(String::new());
    lines.push("- Reading any field of a union is `unsafe`: the compiler cannot".to_string());
    lines.push("  verify which variant was last written, so reading the wrong".to_string());
    lines.push("  field may produce invalid values or UB.".to_string());
    lines.push("- Only read a field after writing it, and only if the field's".to_string());
    lines.push("  type is `Copy` or moved out with `ManuallyDrop`.".to_string());
    if config.include_safety_details {
        lines.push("- TODO: describe the byte-layout invariant this union encodes.".to_string());
    }
    lines.push(String::new());
    if examples_allowed(item, config) && !item.fields.is_empty() {
        let first = &item.fields[0];
        let all_copy = item.fields.iter().all(|f| f.ty.contains("u32") || f.ty.contains("[u8;"));
        lines.push("# Examples".to_string());
        lines.push(String::new());
        lines.push("```no_run".to_string());
        lines.push("use crate::...;".to_string());
        lines.push(String::new());
        if all_copy {
            lines.push(format!("let mut p = {} {{ raw: 0 }};", item.name));
            lines.push(format!("p.raw = 0x41;"));
            lines.push(format!("// SAFETY: `raw` was written last; both fields are Copy."));
            lines.push(format!("let _ = unsafe {{ p.bytes }};"));
        } else {
            lines.push(format!("let mut p = {} {{ /* ... */ }};", item.name));
            lines.push(format!("// SAFETY: describe why reading the field is valid here."));
            lines.push(format!("let _ = unsafe {{ p.{} }};", first.name));
        }
        lines.push("```".to_string());
    }
    block(lines)
}

fn generate_enum(item: &Item, config: &Config) -> String {
    let mut lines = vec!["TODO: Describe this enum.".to_string(), String::new()];
    if !item.variants.is_empty() {
        lines.push("# Variants".to_string());
        lines.push(String::new());
        for v in &item.variants {
            if v.kind == "unit" {
                lines.push(format!("- `{}` - TODO: describe this variant.", v.name));
            } else if v.kind == "tuple" {
                let tys: Vec<String> = v.fields.iter().map(|f| format!("`{}`", f.ty)).collect();
                lines.push(format!(
                    "- `{}` ({}) - TODO: describe this variant.",
                    v.name,
                    tys.join(", ")
                ));
            } else {
                lines.push(format!("- `{}` - TODO: describe this variant.", v.name));
                for f in &v.fields {
                    lines.push(format!("  - `{}` (`{}`) - TODO: describe this field.", f.name, f.ty));
                }
            }
        }
        lines.push(String::new());
    }
    if examples_allowed(item, config) && !item.variants.is_empty() {
        lines.push("# Examples".to_string());
        lines.push(String::new());
        lines.push("```".to_string());
        lines.push("use crate::...;".to_string());
        lines.push(String::new());
        let first = &item.variants[0].name;
        lines.push(format!("let value = {}::{};", item.name, first));
        lines.push(String::new());
        lines.push(format!("match value {{"));
        for v in &item.variants {
            let pat = if v.kind == "unit" {
                format!("{}::{}", item.name, v.name)
            } else {
                format!("{}::{}(_)", item.name, v.name)
            };
            lines.push(format!("    {} => handle_variant,", pat));
        }
        lines.push("}".to_string());
        lines.push("```".to_string());
    }
    block(lines)
}
