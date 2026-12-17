//! Rust item parser: recovers functions, structs and enums with enough
//! structure (visibility, unsafe/extern/async, generics, parameters, fields,
//! variants) to generate doc comments. Line-based with a quote/comment-aware
//! brace tracker; deterministic, no external crates.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub ty: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub ty: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Variant {
    pub name: String,
    pub fields: Vec<Field>,
    pub kind: String, // unit | tuple | struct
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub kind: String, // fn | struct | enum
    pub name: String,
    pub line: u32,          // first declaration line (1-based)
    pub doc_insert_line: u32, // 0-based line index where the doc block goes
    pub documented: bool,
    pub is_pub: bool,
    pub is_unsafe: bool,
    pub is_extern: bool,
    pub is_async: bool,
    pub generics: String,
    pub params: Vec<Param>,
    pub return_type: String,
    pub fields: Vec<Field>,
    pub variants: Vec<Variant>,
    /// Trait method signatures (name + signature text), for traits.
    pub methods: Vec<(String, String)>,
}

/// Strip line/block comments while keeping strings intact; returns the
/// logical content of a line for signature assembly.
pub struct ScanState {
    pub in_block: bool,
}

pub fn strip_noise_line(line: &str, state: &mut ScanState) -> String {
    let mut out = String::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let mut in_string: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        let n = chars.get(i + 1).copied();
        if state.in_block {
            if c == '*' && n == Some('/') {
                state.in_block = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if let Some(q) = in_string {
            if c == '\\' {
                out.push(c);
                if let Some(n2) = n {
                    out.push(n2);
                    i += 1;
                }
                i += 1;
                continue;
            }
            if c == q {
                in_string = None;
            }
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && n == Some('/') {
            break;
        }
        if c == '/' && n == Some('*') {
            state.in_block = true;
            i += 2;
            continue;
        }
        if c == '"' || c == '\'' {
            in_string = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn is_attr_or_doc(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("#[") || t.starts_with("#![") || t.starts_with("///") || t.starts_with("//!")
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

pub fn parse(content: &str) -> Vec<Item> {
    // Preferred path: real AST via syn (exact handling of multi-line
    // signatures, where clauses, nested generics, impl blocks, macro
    // attributes and restricted visibility). Falls back to the line-based
    // parser when the file cannot be parsed as valid Rust.
    if let Ok(file) = syn::parse_file(content) {
        return parse_syn(&file);
    }
    parse_lines(content)
}

fn parse_lines(content: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut scan = ScanState { in_block: false };
    // Raw lines for attribute/doc detection, stripped lines for declaration
    // matching (comment content must not disappear from raw checks).
    let raw_lines: Vec<String> = content.lines().map(str::to_string).collect();
    let mut lines: Vec<String> = Vec::with_capacity(raw_lines.len());
    for raw in &raw_lines {
        lines.push(strip_noise_line(raw, &mut scan));
    }
    let mut i = 0usize;
    while i < lines.len() {
        let logical = &raw_lines[i];
        let t = lines[i].trim_start();
        if is_attr_or_doc(logical) || is_blank(logical) {
            i += 1;
            continue;
        }
        // Candidate declaration: after optional modifiers.
        let mut w = t;
        let mut is_pub = false;
        let mut is_unsafe = false;
        let mut is_extern = false;
        let mut is_async = false;
        loop {
            if let Some(rest) = strip_word(w, "pub") {
                is_pub = true;
                w = rest;
                // pub(...) visibility qualifier
                if w.trim_start().starts_with('(') {
                    if let Some(close) = find_matching_paren(w.trim_start()) {
                        w = &w[close + 1..];
                    }
                }
                continue;
            }
            if let Some(rest) = strip_word(w, "async") {
                is_async = true;
                w = rest;
                continue;
            }
            if let Some(rest) = strip_word(w, "unsafe") {
                is_unsafe = true;
                w = rest;
                continue;
            }
            if let Some(rest) = strip_word(w, "extern") {
                is_extern = true;
                w = rest;
                // extern "C" / extern "abi"
                let after = w.trim_start();
                if after.starts_with('"') {
                    if let Some(end) = after[1..].find('"') {
                        w = &after[end + 2..];
                    }
                }
                continue;
            }
            break;
        }
        let kind = if starts_word(w, "fn") {
            "fn"
        } else if starts_word(w, "struct") {
            "struct"
        } else if starts_word(w, "enum") {
            "enum"
        } else if starts_word(w, "trait") {
            "trait"
        } else if starts_word(w, "union") {
            "union"
        } else {
            i += 1;
            continue;
        };
        // Attribute lines may sit between modifiers and the item only in
        // exotic code; treat current line as the declaration line.
        let name = after_word(w, kind)
            .and_then(|rest| {
                rest.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .next()
                    .map(str::to_string)
            })
            .unwrap_or_default();
        if name.is_empty() {
            i += 1;
            continue;
        }
        // Collect the full signature: from the declaration line to the line
        // containing the body-opening '{' (or ';' for declarations).
        let mut sig = String::new();
        let mut open_idx: Option<usize> = None;
        let mut j = i;
        let mut depth: i64 = 0;
        let mut saw_open = false;
        while j < lines.len() {
            let l = &lines[j];
            sig.push_str(l.trim());
            sig.push(' ');
            let d = brace_delta(l);
            if !saw_open {
                if l.contains('{') {
                    saw_open = true;
                    open_idx = Some(j);
                    depth = d;
                    // If the braces on this line already closed (one-liner),
                    // treat as complete.
                    if depth <= 0 && l.contains('}') {
                        break;
                    }
                } else if l.trim_end().ends_with(';') {
                    break;
                }
            } else {
                depth += d;
                if depth <= 0 {
                    break;
                }
            }
            j += 1;
        }
        let _ = open_idx;
        // Backtrack over preceding attribute lines for insertion point.
        let mut insert_idx = i;
        while insert_idx > 0 {
            let prev = &raw_lines[insert_idx - 1];
            if is_attr_or_doc(prev) || is_blank(prev) {
                insert_idx -= 1;
            } else {
                break;
            }
        }
        // Skip leading blank lines right above the attributes.
        while insert_idx > 0 && is_blank(&lines[insert_idx - 1]) {
            insert_idx -= 1;
        }
        let documented = if insert_idx < i {
            // Documentation exists if any line above is a /// doc line.
            (insert_idx..i).any(|k| raw_lines[k].trim_start().starts_with("///"))
        } else {
            false
        };
        let item = match kind {
            "fn" => build_fn(
                &name,
                sig.trim(),
                i as u32 + 1,
                insert_idx as u32,
                documented,
                is_pub,
                is_unsafe,
                is_extern,
                is_async,
            ),
            "struct" => build_struct(&name, sig.trim(), i as u32 + 1, insert_idx as u32, documented, is_pub),
            "union" => build_union(&name, sig.trim(), i as u32 + 1, insert_idx as u32, documented, is_pub),
            "trait" => build_trait(&name, sig.trim(), i as u32 + 1, insert_idx as u32, documented, is_pub),
            _ => build_enum(&name, sig.trim(), i as u32 + 1, insert_idx as u32, documented, is_pub),
        };
        items.push(item);
        i = j + 1;
    }
    items
}


// ---------------------------------------------------------------------------
// syn (AST) based parsing
// ---------------------------------------------------------------------------

use quote::ToTokens;
use syn::spanned::Spanned;

/// Collapse the extra spaces that `TokenStream::to_string()` inserts around
/// punctuation so rendered types look hand-written: `HashMap < String, u32 >`
/// becomes `HashMap<String, u32>`.
fn clean_tokens(raw: &str) -> String {
    let mut out = raw.trim().to_string();
    for _ in 0..4 {
        out = out
            .replace(" <", "<")
            .replace("< ", "<")
            .replace(" >", ">")
            .replace(" ;", ";")
            .replace(" (", "(")
            .replace("( ", "(")
            .replace(" )", ")")
            .replace(" ,", ",")
            .replace(" :: ", "::")
            .replace(" :", ":")
            .replace("& ", "&");
    }
    fix_commas(&out)
}

/// Ensure a single space after every comma: `T,()` becomes `T, ()`.
fn fix_commas(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    let chars: Vec<char> = raw.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if *c == ',' {
            out.push(',');
            if chars.get(i + 1).is_some_and(|n| *n != ' ') {
                out.push(' ');
            }
        } else {
            out.push(*c);
        }
    }
    out
}

fn tokens_str<T: quote::ToTokens>(t: &T) -> String {
    clean_tokens(&t.to_token_stream().to_string())
}

fn vis_public(vis: &syn::Visibility) -> bool {
    matches!(vis, syn::Visibility::Public(_))
}

fn attrs_documented(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident("doc"))
}

/// Items that should never be reported or documented: `#[doc(hidden)]`
/// (intentionally invisible to rustdoc) and `#[cfg(test)]` items (test-only).
fn skip_item(attrs: &[syn::Attribute]) -> bool {
    for attr in attrs {
        let text = attr.to_token_stream().to_string();
        if attr.path().is_ident("doc") && text.contains("hidden") {
            return true;
        }
        if attr.path().is_ident("cfg") && text.contains("test") {
            return true;
        }
    }
    false
}

/// 0-based line index where the doc block is inserted: above the item's
/// first attribute when it has any, otherwise above the declaration line.
fn insert_line<T: syn::spanned::Spanned + quote::ToTokens>(attrs: &[syn::Attribute], item: &T) -> u32 {
    let item_line = item.span().start().line as u32;
    let attr_line = attrs
        .iter()
        .filter_map(|a| {
            let line = a.span().start().line;
            (line > 0).then_some(line as u32)
        })
        .min();
    let decl_line = attr_line.unwrap_or(item_line).max(1);
    decl_line - 1
}

/// Render a canonical one-line signature: `fn name<T>(&self, x: T) -> R`.
fn fn_sig_text(sig: &syn::Signature) -> String {
    let mut out = String::from("fn ");
    out.push_str(&sig.ident.to_string());
    let generics: Vec<String> = sig
        .generics
        .params
        .iter()
        .map(|g| tokens_str(g))
        .collect();
    if !generics.is_empty() {
        out.push('<');
        out.push_str(&generics.join(", "));
        out.push('>');
    }
    out.push('(');
    let params: Vec<String> = sig.inputs.iter().map(|a| tokens_str(a)).collect();
    out.push_str(&params.join(", "));
    if sig.variadic.is_some() {
        if !params.is_empty() {
            out.push_str(", ");
        }
        out.push_str("...");
    }
    out.push(')');
    if let syn::ReturnType::Type(_, ty) = &sig.output {
        out.push_str(" -> ");
        out.push_str(&tokens_str(ty.as_ref()));
    }
    out
}

fn tokens_str_in<T: quote::ToTokens>(t: &T) -> String {
    clean_tokens(&t.to_token_stream().to_string())
}

fn push_fn(
    out: &mut Vec<Item>,
    attrs: &[syn::Attribute],
    sig: &syn::Signature,
    is_pub: bool,
    is_extern: bool,
) {
    if skip_item(attrs) {
        return;
    }
    let params: Vec<Param> = sig
        .inputs
        .iter()
        .filter_map(|arg| match arg {
            // Self receivers are skipped; docgen lists named parameters only.
            syn::FnArg::Receiver(_) => None,
            syn::FnArg::Typed(pat) => Some(Param {
                name: tokens_str(&pat.pat),
                ty: tokens_str(&pat.ty),
            }),
        })
        .map(|p| Param {
            name: p
                .name
                .trim_start_matches("mut ")
                .trim_start_matches('&')
                .trim()
                .to_string(),
            ty: p.ty,
        })
        .filter(|p| !p.name.is_empty())
        .collect();
    let return_type = match &sig.output {
        syn::ReturnType::Default => String::new(),
        syn::ReturnType::Type(_, ty) => tokens_str(ty.as_ref()),
    };
    out.push(Item {
        kind: "fn".to_string(),
        name: sig.ident.to_string(),
        line: sig.span().start().line as u32,
        doc_insert_line: insert_line(attrs, sig),
        documented: attrs_documented(attrs),
        is_pub,
        is_unsafe: matches!(sig.safety, syn::Safety::Unsafe(_)),
        is_extern,
        is_async: sig.asyncness.is_some(),
        generics: {
            let parts: Vec<String> = sig.generics.params.iter().map(tokens_str_in).collect();
            if parts.is_empty() {
                String::new()
            } else {
                format!("<{}>", parts.join(", "))
            }
        },
        params,
        return_type,
        fields: Vec::new(),
        variants: Vec::new(),
        methods: Vec::new(),
    });
}

fn base_item(kind: &str, name: &str, attrs: &[syn::Attribute], item_span: proc_macro2::Span, insert: u32, is_pub: bool) -> Item {
    Item {
        kind: kind.to_string(),
        name: name.to_string(),
        line: item_span.start().line as u32,
        doc_insert_line: insert,
        documented: attrs_documented(attrs),
        is_pub,
        is_unsafe: false,
        is_extern: false,
        is_async: false,
        generics: String::new(),
        params: Vec::new(),
        return_type: String::new(),
        fields: Vec::new(),
        variants: Vec::new(),
        methods: Vec::new(),
    }
}

fn fields_of(fields: &syn::Fields) -> Vec<Field> {
    match fields {
        syn::Fields::Named(named) => named
            .named
            .iter()
            .map(|f| Field {
                name: f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default(),
                ty: tokens_str(&f.ty),
            })
            .collect(),
        syn::Fields::Unnamed(unnamed) => unnamed
            .unnamed
            .iter()
            .map(|f| Field {
                name: String::new(),
                ty: tokens_str(&f.ty),
            })
            .collect(),
        syn::Fields::Unit => Vec::new(),
    }
}

fn parse_syn(file: &syn::File) -> Vec<Item> {
    let mut out = Vec::new();
    walk(&file.items, &mut out);
    out
}

fn walk(items: &[syn::Item], out: &mut Vec<Item>) {
    for item in items {
        match item {
            syn::Item::Fn(f) => {
                push_fn(out, &f.attrs, &f.sig, vis_public(&f.vis), f.sig.abi.is_some());
            }
            syn::Item::Struct(s) => {
                if skip_item(&s.attrs) {
                    continue;
                }
                let mut base = base_item("struct", &s.ident.to_string(), &s.attrs, s.span(), insert_line(&s.attrs, s), vis_public(&s.vis));
                base.fields = match s.fields {
                    // Tuple structs have no named fields to document; only
                    // named-field structs get a `# Fields` section.
                    syn::Fields::Named(_) => fields_of(&s.fields),
                    _ => Vec::new(),
                };
                base.generics = {
                    let parts: Vec<String> = s.generics.params.iter().map(tokens_str_in).collect();
                    if parts.is_empty() {
                        String::new()
                    } else {
                        format!("<{}>", parts.join(", "))
                    }
                };
                out.push(base);
            }
            syn::Item::Enum(e) => {
                if skip_item(&e.attrs) {
                    continue;
                }
                let mut base = base_item("enum", &e.ident.to_string(), &e.attrs, e.span(), insert_line(&e.attrs, e), vis_public(&e.vis));
                base.generics = {
                    let parts: Vec<String> = e.generics.params.iter().map(tokens_str_in).collect();
                    if parts.is_empty() {
                        String::new()
                    } else {
                        format!("<{}>", parts.join(", "))
                    }
                };
                base.variants = e
                    .variants
                    .iter()
                    .map(|v| {
                        let kind = match v.fields {
                            syn::Fields::Named(_) => "struct",
                            syn::Fields::Unnamed(_) => "tuple",
                            syn::Fields::Unit => "unit",
                        };
                        Variant {
                            name: v.ident.to_string(),
                            fields: fields_of(&v.fields),
                            kind: kind.to_string(),
                        }
                    })
                    .collect();
                out.push(base);
            }
            syn::Item::Union(u) => {
                if skip_item(&u.attrs) {
                    continue;
                }
                let mut base = base_item("union", &u.ident.to_string(), &u.attrs, u.span(), insert_line(&u.attrs, u), vis_public(&u.vis));
                base.fields = fields_of(&syn::Fields::Named(u.fields.clone()));
                out.push(base);
            }
            syn::Item::Trait(t) => {
                if skip_item(&t.attrs) {
                    continue;
                }
                let mut base = base_item("trait", &t.ident.to_string(), &t.attrs, t.span(), insert_line(&t.attrs, t), vis_public(&t.vis));
                base.methods = t
                    .items
                    .iter()
                    .filter_map(|ti| match ti {
                        syn::TraitItem::Fn(tf) => {
                            if skip_item(&tf.attrs) {
                                return None;
                            }
                            Some((tf.sig.ident.to_string(), fn_sig_text(&tf.sig)))
                        }
                        _ => None,
                    })
                    .collect();
                out.push(base);
            }
            syn::Item::Type(ty) => {
                if skip_item(&ty.attrs) {
                    continue;
                }
                let mut base = base_item("type", &ty.ident.to_string(), &ty.attrs, ty.span(), insert_line(&ty.attrs, ty), vis_public(&ty.vis));
                base.return_type = tokens_str(&ty.ty);
                out.push(base);
            }
            syn::Item::Impl(imp) => {
                // Methods in `impl Foo` / `impl Trait for Foo` blocks are
                // documented: they are the API surface of the type. Trait-impl
                // methods count as public even without a visibility qualifier.
                let trait_impl = imp.trait_.is_some();
                for member in &imp.items {
                    if let syn::ImplItem::Fn(m) = member {
                        push_fn(
                            out,
                            &m.attrs,
                            &m.sig,
                            trait_impl || vis_public(&m.vis),
                            false,
                        );
                    }
                }
            }
            syn::Item::ForeignMod(fm) => {
                for fi in &fm.items {
                    if let syn::ForeignItem::Fn(f) = fi {
                        push_fn(out, &f.attrs, &f.sig, vis_public(&f.vis), true);
                    }
                }
            }
            syn::Item::Mod(m) => {
                if skip_item(&m.attrs) {
                    continue;
                }
                if let Some((_, inner)) = &m.content {
                    walk(inner, out);
                }
            }
            _ => {
                // Macros, use statements, consts, statics: not documented.
            }
        }
    }
}

fn brace_delta(line: &str) -> i64 {
    let mut depth: i64 = 0;
    let mut in_string: Option<char> = None;
    let mut in_block = false;
    let chars: Vec<char> = line.chars().collect();
    let mut idx = 0;
    while idx < chars.len() {
        let c = chars[idx];
        let n = chars.get(idx + 1).copied();
        if in_block {
            if c == '*' && n == Some('/') {
                in_block = false;
                idx += 2;
                continue;
            }
            idx += 1;
            continue;
        }
        if let Some(q) = in_string {
            if c == '\\' {
                idx += 2;
                continue;
            }
            if c == q {
                in_string = None;
            }
            idx += 1;
            continue;
        }
        if c == '/' && n == Some('/') {
            break;
        }
        if c == '/' && n == Some('*') {
            in_block = true;
            idx += 2;
            continue;
        }
        if c == '"' || c == '\'' {
            in_string = Some(c);
            idx += 1;
            continue;
        }
        if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
        }
        idx += 1;
    }
    depth
}

fn strip_word<'a>(s: &'a str, word: &str) -> Option<&'a str> {
    let rest = s.trim_start();
    let stripped = rest.strip_prefix(word)?;
    let next = stripped.strip_prefix([' ', '\t']).unwrap_or(stripped);
    // A real word boundary: next char is space, '(' or '<' or start.
    if stripped.is_empty()
        || stripped.starts_with(' ')
        || stripped.starts_with('(')
        || stripped.starts_with('<')
        || next.starts_with([' ', '(', '<'])
    {
        Some(next)
    } else {
        None
    }
}

fn starts_word(s: &str, word: &str) -> bool {
    strip_word(s, word).is_some()
}

fn after_word<'a>(s: &'a str, word: &str) -> Option<&'a str> {
    strip_word(s, word)
}

fn find_matching_paren(s: &str) -> Option<usize> {
    let chars: Vec<char> = s.chars().collect();
    let mut depth = 0;
    let mut k = 0usize;
    while k < chars.len() {
        match chars[k] {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            '"' | '\'' => {
                // Skip a string/char literal wholesale.
                let q = chars[k];
                k += 1;
                while k < chars.len() {
                    if chars[k] == '\\' {
                        k += 2;
                        continue;
                    }
                    if chars[k] == q {
                        break;
                    }
                    k += 1;
                }
            }
            _ => {}
        }
        k += 1;
    }
    None
}

/// Split "a: u32, b: &str" into (name, type) pairs.
fn parse_params(body: &str) -> Vec<Param> {
    let mut out = Vec::new();
    let mut depth: i64 = 0;
    let mut current = String::new();
    for c in body.chars() {
        match c {
            '<' | '(' | '[' => {
                depth += 1;
                current.push(c);
            }
            '>' | ')' | ']' => {
                depth -= 1;
                current.push(c);
            }
            ',' if depth == 0 => {
                push_param(&current, &mut out);
                current.clear();
            }
            _ => current.push(c),
        }
    }
    push_param(&current, &mut out);
    out
}

fn push_param(part: &str, out: &mut Vec<Param>) {
    let t = part.trim();
    if t.is_empty() || t == "self" || t == "&self" || t == "&mut self" || t == "mut self" {
        return;
    }
    if let Some((name, ty)) = t.rsplit_once(':') {
        let name = name.trim().trim_start_matches("mut").trim().to_string();
        if name.is_empty() {
            return;
        }
        out.push(Param {
            name,
            ty: ty.trim().to_string(),
        });
    }
}

fn build_fn(
    name: &str,
    sig: &str,
    line: u32,
    insert: u32,
    documented: bool,
    is_pub: bool,
    is_unsafe: bool,
    is_extern: bool,
    _is_async: bool,
) -> Item {
    // Extract generics: fn name<T, U>(...)
    let generics = extract_generics(sig);
    // Extract parameter body between the outermost parens of the params.
    let params = extract_params(sig);
    let return_type = extract_return(sig);
    Item {
        kind: "fn".to_string(),
        name: name.to_string(),
        line,
        doc_insert_line: insert,
        documented,
        is_pub,
        is_unsafe,
        is_extern,
        is_async: _is_async,
        generics,
        params,
        return_type,
        fields: Vec::new(),
        variants: Vec::new(),
        methods: Vec::new(),
    }
}

fn extract_generics(sig: &str) -> String {
    // From "fn name<...>(" capture the <...> right after the name.
    let name_start = sig.find("fn ").map(|p| p + 3).unwrap_or(0);
    let after_name = &sig[name_start..];
    let paren = after_name.find('(').unwrap_or(after_name.len());
    let head = &after_name[..paren];
    if let Some(start) = head.find('<') {
        let end = head.rfind('>').map(|e| e + 1).unwrap_or(head.len());
        return head[start..end].to_string();
    }
    String::new()
}

fn extract_params(sig: &str) -> Vec<Param> {
    // First '(' after the generics/name region.
    let name_start = sig.find("fn ").map(|p| p + 3).unwrap_or(0);
    let after = &sig[name_start..];
    let Some(open_rel) = after.find('(') else {
        return Vec::new();
    };
    let mut depth = 0i64;
    let chars: Vec<char> = after[open_rel..].chars().collect();
    let mut body = String::new();
    let mut end_rel = 0;
    for (k, c) in chars.iter().enumerate() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    end_rel = k;
                    break;
                }
            }
            _ => {}
        }
        if depth >= 1 && !(k == 0) {
            body.push(*c);
        }
    }
    let _ = end_rel;
    parse_params(&body)
}

fn extract_return(sig: &str) -> String {
    // After the params' closing paren, find "->" then capture the type up to
    // "where" or "{" or ";". Must skip nested types with arrows like
    // impl Fn() -> T.
    let name_start = sig.find("fn ").map(|p| p + 3).unwrap_or(0);
    let after = &sig[name_start..];
    let mut depth = 0i64;
    let mut i = 0usize;
    let chars: Vec<char> = after.chars().collect();
    while i < chars.len() {
        match chars[i] {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 && chars[i] == '{' {
            break;
        }
        i += 1;
    }
    let tail: String = chars[..i].iter().collect();
    let Some(arrow) = tail.rfind("->") else {
        return String::new();
    };
    let mut ret = tail[arrow + 2..].trim().to_string();
    // Strip a trailing where clause.
    if let Some(pos) = ret.find(" where ") {
        ret = ret[..pos].trim().to_string();
    }
    ret
}

fn build_struct(
    name: &str,
    sig: &str,
    line: u32,
    insert: u32,
    documented: bool,
    is_pub: bool,
) -> Item {
    let body = struct_body(sig);
    let fields = parse_fields(&body);
    Item {
        kind: "struct".to_string(),
        name: name.to_string(),
        line,
        doc_insert_line: insert,
        documented,
        is_pub,
        is_unsafe: false,
        is_extern: false,
        is_async: false,
        generics: extract_generics_struct(sig),
        params: Vec::new(),
        return_type: String::new(),
        fields,
        variants: Vec::new(),
        methods: Vec::new(),
    }
}

fn build_enum(
    name: &str,
    sig: &str,
    line: u32,
    insert: u32,
    documented: bool,
    is_pub: bool,
) -> Item {
    let body = struct_body(sig);
    let variants = parse_variants(&body);
    Item {
        kind: "enum".to_string(),
        name: name.to_string(),
        line,
        doc_insert_line: insert,
        documented,
        is_pub,
        is_unsafe: false,
        is_extern: false,
        is_async: false,
        generics: extract_generics_struct(sig),
        params: Vec::new(),
        return_type: String::new(),
        fields: Vec::new(),
        variants,
        methods: Vec::new(),
    }
}

fn extract_generics_struct(sig: &str) -> String {
    let kw_end = sig
        .find("struct ")
        .or_else(|| sig.find("enum "))
        .map(|p| p + 7)
        .unwrap_or(0);
    let head = &sig[kw_end..];
    if let Some(start) = head.find('<') {
        if let Some(end) = head.rfind('>') {
            return head[start..=end].to_string();
        }
    }
    String::new()
}

/// Extract the body between the first '{' after the keyword and its match.
fn struct_body(sig: &str) -> String {
    let Some(open) = sig.find('{') else {
        return String::new();
    };
    let chars: Vec<char> = sig.chars().collect();
    let mut depth = 0i64;
    let mut body = String::new();
    for (k, c) in chars[open..].iter().enumerate() {
        match c {
            '{' => {
                depth += 1;
                if depth > 1 {
                    body.push(*c);
                }
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                body.push(*c);
            }
            _ => {
                if depth >= 1 && !(k == 0 && depth == 1) {
                    body.push(*c);
                } else if depth >= 1 {
                    body.push(*c);
                }
            }
        }
    }
    body
}

fn parse_fields(body: &str) -> Vec<Field> {
    let mut out = Vec::new();
    let mut depth: i64 = 0;
    let mut current = String::new();
    for c in body.chars() {
        match c {
            '<' | '(' | '[' => {
                depth += 1;
                current.push(c);
            }
            '>' | ')' | ']' => {
                depth -= 1;
                current.push(c);
            }
            ',' if depth == 0 => {
                push_field(&current, &mut out);
                current.clear();
            }
            _ => current.push(c),
        }
    }
    push_field(&current, &mut out);
    out
}

fn push_field(part: &str, out: &mut Vec<Field>) {
    let mut t = part.trim();
    if t.is_empty() {
        return;
    }
    // Strip attributes.
    while t.starts_with("#[") {
        if let Some(end) = t.find(']') {
            t = t[end + 1..].trim();
        } else {
            return;
        }
    }
    if t.starts_with("pub(") {
        if let Some(end) = t.find(')') {
            t = t[end + 1..].trim_start();
        }
    }
    let t = t.strip_prefix("pub").map(str::trim_start).unwrap_or(t);
    if let Some((name, ty)) = t.split_once(':') {
        let name = name.trim().trim_start_matches("pub").trim().to_string();
        if !name.is_empty() {
            out.push(Field {
                name,
                ty: ty.trim().to_string(),
            });
        }
    }
}

fn parse_variants(body: &str) -> Vec<Variant> {
    let mut out: Vec<Variant> = Vec::new();
    let mut depth: i64 = 0;
    let mut current = String::new();
    for c in body.chars() {
        match c {
            '{' | '(' | '[' => {
                depth += 1;
                current.push(c);
            }
            '}' | ')' | ']' => {
                depth -= 1;
                current.push(c);
            }
            ',' if depth == 0 => {
                push_variant(&current, &mut out);
                current.clear();
            }
            _ => current.push(c),
        }
    }
    push_variant(&current, &mut out);
    out
}

fn push_variant(part: &str, out: &mut Vec<Variant>) {
    let t = part.trim();
    if t.is_empty() || t.starts_with("//") {
        return;
    }
    while t.starts_with("#[") {
        if let Some(end) = t.find(']') {
            let _ = end;
            break;
        }
    }
    let name: String = t
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if name.is_empty() {
        return;
    }
    let rest = t[name.len()..].trim();
    let (kind, fields) = if rest.starts_with('{') {
        let inner = rest
            .trim_start_matches('{')
            .trim_end_matches('}')
            .trim()
            .to_string();
        (
            "struct",
            parse_fields(&inner),
        )
    } else if rest.starts_with('(') {
        let inner = rest
            .trim_start_matches('(')
            .trim_end_matches(')')
            .trim()
            .to_string();
        let fields = if inner.is_empty() {
            Vec::new()
        } else {
            inner
                .split(',')
                .filter(|s| !s.trim().is_empty())
                .enumerate()
                .map(|(i, ty)| Field {
                    name: format!("_{}", i),
                    ty: ty.trim().to_string(),
                })
                .collect()
        };
        ("tuple", fields)
    } else {
        ("unit", Vec::new())
    };
    out.push(Variant {
        name,
        fields,
        kind: kind.to_string(),
    })
}


fn build_union(
    name: &str,
    sig: &str,
    line: u32,
    insert: u32,
    documented: bool,
    is_pub: bool,
) -> Item {
    let body = struct_body(sig);
    let fields = parse_fields(&body);
    Item {
        kind: "union".to_string(),
        name: name.to_string(),
        line,
        doc_insert_line: insert,
        documented,
        is_pub,
        is_unsafe: false,
        is_extern: false,
        is_async: false,
        generics: extract_generics_struct(sig),
        params: Vec::new(),
        return_type: String::new(),
        fields,
        variants: Vec::new(),
        methods: Vec::new(),
    }
}

/// Trait parsing: collect the trait's own signature body and each method
/// declaration inside it (fn items end with ';' in traits).
fn build_trait(
    name: &str,
    sig: &str,
    line: u32,
    insert: u32,
    documented: bool,
    is_pub: bool,
) -> Item {
    let body = struct_body(sig);
    let mut methods: Vec<(String, String)> = Vec::new();
    let mut scan = crate::parse::ScanState { in_block: false };
    let stripped: Vec<String> = body
        .lines()
        .map(|l| crate::parse::strip_noise_line(l, &mut scan))
        .collect();
    let mut i = 0usize;
    while i < stripped.len() {
        let t = stripped[i].trim_start();
        let mut w = t;
        loop {
            if let Some(rest) = strip_word(w, "unsafe") {
                w = rest;
                continue;
            }
            if let Some(rest) = strip_word(w, "async") {
                w = rest;
                continue;
            }
            break;
        }
        if let Some(rest) = strip_word(w, "fn") {
            if let Some(mname) = rest
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .map(str::to_string)
            {
                if !mname.is_empty() {
                    // Collect until the terminating ';' or '{' (default body).
                    let mut msig = String::new();
                    let mut k = i;
                    let mut ended = false;
                    'outer: while k < stripped.len() {
                        let l = stripped[k].trim();
                        msig.push_str(l);
                        msig.push(' ');
                        if l.contains(';') {
                            ended = true;
                            break 'outer;
                        }
                        if l.contains('{') {
                            // Default method body: skip its braces.
                            let mut depth = brace_delta(l);
                            if depth <= 0 {
                                ended = true;
                                break 'outer;
                            }
                            k += 1;
                            while k < stripped.len() && depth > 0 {
                                depth += brace_delta(&stripped[k]);
                                k += 1;
                            }
                            ended = true;
                            break 'outer;
                        }
                        k += 1;
                    }
                    let _ = ended;
                    let msig_text = msig
                        .trim()
                        .trim_end_matches(';')
                        .trim()
                        .strip_prefix("fn")
                        .map(|r| r.trim_start())
                        .unwrap_or_else(|| msig.trim().trim_end_matches(';').trim())
                        .to_string();
                    methods.push((mname, msig_text));
                    i = k + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    Item {
        kind: "trait".to_string(),
        name: name.to_string(),
        line,
        doc_insert_line: insert,
        documented,
        is_pub,
        is_unsafe: false,
        is_extern: false,
        is_async: false,
        generics: extract_generics_struct(sig),
        params: Vec::new(),
        return_type: String::new(),
        fields: Vec::new(),
        variants: Vec::new(),
        methods,
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_generics_where_and_multiline_signatures() {
        let src = r#"
            pub fn combine<'a, T, E>(
                left: &'a [T],
                fallback: &dyn Fn() -> T,
            ) -> Result<Vec<(String, Option<u64>)>, Box<dyn Error + Send + Sync + 'a>>
            where
                T: Clone + Send,
                E: std::error::Error,
            {
                Ok(Vec::new())
            }
        "#;
        let items = parse(src);
        assert_eq!(items.len(), 1, "{:?}", items.iter().map(|i| &i.name).collect::<Vec<_>>());
        let item = &items[0];
        assert_eq!(item.kind, "fn");
        assert!(item.is_pub);
        assert_eq!(item.return_type, "Result<Vec<(String, Option<u64>)>, Box<dyn Error + Send + Sync + 'a>>");
        let names: Vec<&str> = item.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["left", "fallback"]);
        let types: Vec<&str> = item.params.iter().map(|p| p.ty.as_str()).collect();
        assert!(types[0].starts_with("&'a [T]"), "{}", types[0]);
        assert_eq!(types[1], "&dyn Fn() -> T");
    }

    #[test]
    fn visibility_and_modifiers() {
        let src = r#"
            pub(crate) fn limited() {}
            pub(in crate::sub) fn scoped() {}
            pub async unsafe extern "C" fn loud(x: u8) -> u8 { x }
            async fn quiet() {}
        "#;
        let items = parse(src);
        let limited = items.iter().find(|i| i.name == "limited").unwrap();
        let scoped = items.iter().find(|i| i.name == "scoped").unwrap();
        let loud = items.iter().find(|i| i.name == "loud").unwrap();
        let quiet = items.iter().find(|i| i.name == "quiet").unwrap();
        assert!(!limited.is_pub, "pub(crate) is not public API");
        assert!(!scoped.is_pub);
        assert!(loud.is_pub && loud.is_unsafe && loud.is_extern && loud.is_async);
        assert!(!quiet.is_pub && quiet.is_async && !quiet.is_unsafe);
    }

    #[test]
    fn impl_blocks_tuple_structs_and_type_aliases() {
        let src = r#"
            pub struct Wrapper(String);
            pub type CacheMap = std::collections::HashMap<String, u32>;
            impl Wrapper {
                fn private_helper(&self) -> usize { self.0.len() }
                pub fn public_get(&self) -> &str { &self.0 }
            }
            impl Clone for Wrapper {
                fn clone(&self) -> Self { Wrapper(self.0.clone()) }
            }
        "#;
        let items = parse(src);
        let wrapper = items.iter().find(|i| i.name == "Wrapper" && i.kind == "struct").unwrap();
        assert!(wrapper.fields.is_empty(), "tuple struct has no named fields");
        let alias = items.iter().find(|i| i.kind == "type").unwrap();
        assert_eq!(alias.name, "CacheMap");
        assert!(alias.return_type.contains("HashMap<String, u32>"), "{}", alias.return_type);
        let private = items.iter().find(|i| i.name == "private_helper").unwrap();
        let public = items.iter().find(|i| i.name == "public_get").unwrap();
        let clone = items.iter().find(|i| i.name == "clone").unwrap();
        assert!(!private.is_pub, "inherent impl private methods are not public");
        assert!(public.is_pub);
        assert!(clone.is_pub, "trait impl methods are part of the type's API");
    }

    #[test]
    fn doc_hidden_and_cfg_test_items_are_skipped() {
        let src = r#"
            #[doc(hidden)]
            pub fn hidden() {}

            #[cfg(test)]
            mod tests {
                fn uncovered_test_helper() {}
            }

            /// Real docs.
            pub fn visible() {}
        "#;
        let items = parse(src);
        assert!(
            !items.iter().any(|i| i.name == "hidden"),
            "doc(hidden) items must be skipped"
        );
        assert!(!items.iter().any(|i| i.name == "uncovered_test_helper"));
        assert_eq!(items.len(), 1);
        assert!(items[0].documented);
    }

    #[test]
    fn attributes_and_doc_attrs_mark_documented() {
        let src = r#"
            #[doc = "Manual docs."]
            #[allow(dead_code)]
            pub fn manual() {}
        "#;
        let items = parse(src);
        assert_eq!(items.len(), 1);
        assert!(items[0].documented);
        assert!(items[0].doc_insert_line < items[0].line - 1 || items[0].line == 1);
    }

    #[test]
    fn insert_point_sits_above_attributes() {
        let src = "#[derive(Debug)]\npub struct P { pub x: u8 }\n";
        let items = parse(src);
        assert_eq!(items.len(), 1);
        // The item start line includes the attribute (line 1); the insert
        // index must point at line 0 (above the attribute).
        assert_eq!(items[0].line, 1);
        assert_eq!(items[0].doc_insert_line, 0);
    }

    #[test]
    fn examples_rule_only_public_or_extern() {
        let mut cfg = crate::config::Config::default();
        cfg.include_examples = true;
        cfg.examples_only_public_or_extern = true;
        let mut item = Item {
            kind: "fn".into(),
            name: "api".into(),
            line: 1,
            doc_insert_line: 0,
            documented: false,
            is_pub: true,
            is_unsafe: false,
            is_extern: false,
            is_async: false,
            generics: String::new(),
            params: Vec::new(),
            return_type: String::new(),
            fields: Vec::new(),
            variants: Vec::new(),
            methods: Vec::new(),
        };
        assert!(crate::docgen::generate(&item, &cfg).contains("# Examples"));
        item.is_pub = false;
        assert!(!crate::docgen::generate(&item, &cfg).contains("# Examples"));
        item.is_extern = true;
        assert!(crate::docgen::generate(&item, &cfg).contains("# Examples"));
    }

    #[test]
    fn type_alias_doc_generation() {
        let src = "pub type Result2<T> = core::result::Result<T, ()>;\n";
        let items = parse(src);
        assert_eq!(items[0].kind, "type");
        let doc = crate::docgen::generate(&items[0], &crate::config::Config::default());
        assert!(doc.contains("type alias"), "{}", doc);
        assert!(doc.contains("Alias for: `core::result::Result<T, ()>`"), "{}", doc);
    }

    #[test]
    fn placeholders_are_detectable() {
        assert!(crate::docgen::has_placeholders("/// TODO: Describe the function."));
        assert!(!crate::docgen::has_placeholders("/// Copies the buffer."));
    }

    #[test]
    fn fallback_line_parser_still_works() {
        let items = parse_lines("pub fn legacy(x: u8) -> u8 { x }");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].params[0].name, "x");
        assert_eq!(items[0].return_type, "u8");
    }
}
