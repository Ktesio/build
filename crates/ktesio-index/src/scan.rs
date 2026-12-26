//! Lightweight pure-Rust structural scanners for polyglot languages and
//! structured config/docs (zero C tree-sitter grammars, O(n) single-pass).

use std::collections::HashSet;

use crate::extract::{DOC_MAX, FileInfo, SIG_MAX, Sym, clip, first_sentence};
use crate::lang::ScanLang;

pub(crate) fn scan(lang: ScanLang, src: &str) -> FileInfo {
    let mut info = FileInfo {
        lang: lang.name(),
        lines: src.lines().count() as u32,
        ..Default::default()
    };
    match lang {
        ScanLang::C | ScanLang::Cpp => scan_c_cpp(lang, src, &mut info),
        ScanLang::Swift => scan_swift(src, &mut info),
        ScanLang::Ruby => scan_ruby(src, &mut info),
        ScanLang::Php => scan_php(src, &mut info),
        ScanLang::Dart => scan_dart(src, &mut info),
        ScanLang::Sql => scan_sql(src, &mut info),
        ScanLang::Shell => scan_shell(src, &mut info),
        ScanLang::Hcl => scan_hcl(src, &mut info),
        ScanLang::Elixir => scan_elixir(src, &mut info),
        ScanLang::Zig => scan_zig(src, &mut info),
        ScanLang::Protobuf => scan_protobuf(src, &mut info),
        ScanLang::Graphql => scan_graphql(src, &mut info),
        ScanLang::Yaml => scan_yaml(src, &mut info),
        ScanLang::Toml => scan_toml(src, &mut info),
        ScanLang::Markdown => scan_markdown(src, &mut info),
        ScanLang::Css => scan_css(src, &mut info),
    }
    info.imports.sort_unstable();
    info.imports.dedup();
    info
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn take_ident(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    if b.is_empty() || !is_ident_start(b[0]) {
        return None;
    }
    let mut i = 1;
    while i < b.len() && is_ident_cont(b[i]) {
        i += 1;
    }
    Some(&s[..i])
}

fn take_qualified_ident<'a>(s: &'a str, sep: &str) -> Option<&'a str> {
    let mut end = take_ident(s)?.len();
    while let Some(rest) = s[end..].strip_prefix(sep) {
        let Some(next) = take_ident(rest) else {
            break;
        };
        end += sep.len() + next.len();
    }
    Some(&s[..end])
}

fn quoted_str(s: &str) -> Option<&str> {
    let t = s.trim_start();
    let q = t.bytes().next()?;
    if q != b'"' && q != b'\'' {
        return None;
    }
    let rest = &t[1..];
    let end = rest.find(q as char)?;
    Some(&rest[..end])
}

fn clean_doc_lines(lines: &[String]) -> String {
    let joined = lines
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    first_sentence(&joined, DOC_MAX)
}

fn strip_slash_doc(line: &str) -> Option<&str> {
    let t = line.trim_start();
    if let Some(r) = t.strip_prefix("///") {
        Some(r.trim())
    } else if let Some(r) = t.strip_prefix("//!") {
        Some(r.trim())
    } else if let Some(r) = t.strip_prefix("//") {
        Some(r.trim())
    } else {
        None
    }
}

fn is_noise_comment(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.starts_with("spdx-") || l.starts_with("copyright") || l.starts_with("license")
}

fn flush_doc(pending: &mut Vec<String>) -> String {
    if pending.is_empty() {
        return String::new();
    }
    let d = clean_doc_lines(pending);
    pending.clear();
    d
}

fn brace_delta(line: &str) -> i32 {
    let mut d = 0i32;
    let mut in_str: Option<u8> = None;
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = in_str {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                in_str = None;
            }
        } else {
            if c == b'/' && b.get(i + 1) == Some(&b'/') {
                break;
            }
            if c == b'"' || c == b'\'' {
                in_str = Some(c);
            } else if c == b'{' {
                d += 1;
            } else if c == b'}' {
                d -= 1;
            }
        }
        i += 1;
    }
    d
}

fn push_sym(
    info: &mut FileInfo,
    name: String,
    kind: &str,
    sig: &str,
    line: usize,
    exported: bool,
    doc: String,
) {
    let sig_trimmed = sig
        .split_once('{')
        .map_or(sig, |(a, _)| a)
        .trim()
        .trim_end_matches(';');
    info.syms.push(Sym {
        name,
        kind: kind.to_string(),
        sig: clip(sig_trimmed, SIG_MAX),
        line: line as u32 + 1,
        exported,
        doc,
    });
}

fn collect_block_comment(lines: &[&str], idx: &mut usize, out: &mut Vec<String>) -> bool {
    let t = lines[*idx].trim_start();
    if !t.starts_with("/*") {
        return false;
    }
    loop {
        let cur = lines[*idx].trim();
        let inner = cur
            .trim_start_matches("/**")
            .trim_start_matches("/*")
            .trim_end_matches("*/")
            .trim_start_matches('*')
            .trim();
        if !inner.is_empty() && !is_noise_comment(inner) {
            out.push(inner.to_string());
        }
        if cur.contains("*/") || *idx + 1 >= lines.len() {
            break;
        }
        *idx += 1;
    }
    true
}

fn scan_c_cpp(lang: ScanLang, src: &str, info: &mut FileInfo) {
    let lines: Vec<&str> = src.lines().collect();
    let mut doc: Vec<String> = Vec::new();
    let mut file_doc_done = false;
    let mut depth = 0i32;
    let mut scope_stack: Vec<(String, i32, bool)> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.is_empty() {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            i += 1;
            continue;
        }
        if collect_block_comment(&lines, &mut i, &mut doc) {
            i += 1;
            continue;
        }
        if let Some(c) = strip_slash_doc(t) {
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            i += 1;
            continue;
        }
        file_doc_done = true;

        if let Some(inc) = t.strip_prefix("#include") {
            let inc = inc.trim();
            if let Some(p) = inc.strip_prefix('"').and_then(|r| r.split_once('"')) {
                info.imports.push(p.0.to_string());
            } else if let Some(p) = inc.strip_prefix('<').and_then(|r| r.split_once('>')) {
                info.imports.push(p.0.to_string());
            }
            doc.clear();
            i += 1;
            continue;
        }
        if let Some(def) = t.strip_prefix("#define") {
            if let Some(name) = take_ident(def.trim_start()) {
                let d = flush_doc(&mut doc);
                push_sym(info, name.to_string(), "macro", t, i, true, d);
            }
            i += 1;
            continue;
        }
        if t.starts_with('#') {
            doc.clear();
            i += 1;
            continue;
        }
        if lang == ScanLang::Cpp {
            if t == "private:" || t == "protected:" {
                if let Some(last) = scope_stack.last_mut() {
                    last.2 = false;
                }
                i += 1;
                continue;
            } else if t == "public:" {
                if let Some(last) = scope_stack.last_mut() {
                    last.2 = true;
                }
                i += 1;
                continue;
            }
        }

        let clean = t
            .trim_start_matches("template")
            .trim_start_matches("export ")
            .trim_start_matches("extern \"C\" ")
            .trim_start_matches("static ")
            .trim_start_matches("inline ")
            .trim_start_matches("virtual ")
            .trim_start_matches("constexpr ")
            .trim_start_matches("consteval ")
            .trim_start_matches("explicit ");
        let is_static = t.starts_with("static ") || t.contains(" static ");
        let in_vis = scope_stack.last().is_none_or(|s| s.2);
        let exported = !is_static && in_vis;

        let mut matched = false;
        for (kw, kind) in [
            ("struct ", "struct"),
            ("class ", "class"),
            ("enum class ", "enum"),
            ("enum struct ", "enum"),
            ("enum ", "enum"),
            ("union ", "struct"),
            ("namespace ", "module"),
        ] {
            if let Some(rest) = clean.strip_prefix(kw) {
                if let Some(name) = take_ident(rest.trim_start())
                    && !t.ends_with(';')
                {
                    let full = qualify(&scope_stack, name, "::");
                    let d = flush_doc(&mut doc);
                    push_sym(info, full.clone(), kind, t, i, exported, d);
                    if kind == "class" || kind == "struct" || kind == "module" {
                        let default_pub = kind != "class";
                        scope_stack.push((full, depth + 1, default_pub));
                    }
                    matched = true;
                }
                break;
            }
        }
        if !matched && let Some(rest) = clean.strip_prefix("using ") {
            if let Some(name) = take_ident(rest.trim_start())
                && rest[name.len()..].trim_start().starts_with('=')
            {
                let d = flush_doc(&mut doc);
                push_sym(
                    info,
                    qualify(&scope_stack, name, "::"),
                    "type",
                    t,
                    i,
                    exported,
                    d,
                );
                matched = true;
            }
        }
        if !matched && let Some(rest) = clean.strip_prefix("typedef ") {
            if let Some(semi) = rest.strip_suffix(';') {
                if let Some(name) = semi.split_whitespace().last().and_then(take_ident) {
                    let d = flush_doc(&mut doc);
                    push_sym(info, name.to_string(), "type", t, i, exported, d);
                    matched = true;
                }
            }
        }
        if !matched && (depth == 0 || !scope_stack.is_empty()) {
            if let Some(fn_name) = c_function_name(clean) {
                let d = flush_doc(&mut doc);
                let full = if fn_name.contains("::") {
                    fn_name.to_string()
                } else {
                    qualify(&scope_stack, fn_name, "::")
                };
                let kind = if scope_stack.is_empty() && !fn_name.contains("::") {
                    "function"
                } else {
                    "method"
                };
                push_sym(info, full, kind, t, i, exported, d);
            }
        }
        doc.clear();
        depth += brace_delta(line);
        while scope_stack.last().is_some_and(|s| depth < s.1) {
            scope_stack.pop();
        }
        i += 1;
    }
}

fn c_function_name(line: &str) -> Option<&str> {
    let paren = line.find('(')?;
    let before = line[..paren].trim_end();
    if before.is_empty() {
        return None;
    }
    let after = &line[paren..];
    if !after.contains(')') {
        // Multi-line signature: still accept if looks like decl, not control flow
    }
    let last_tok = before
        .rsplit(|c: char| c.is_whitespace() || c == '*' || c == '&')
        .next()?;
    let last_tok = last_tok.trim_start_matches('~');
    if matches!(
        last_tok,
        "if" | "for" | "while" | "switch" | "catch" | "return" | "sizeof" | "else" | "do"
    ) {
        return None;
    }
    if take_qualified_ident(last_tok, "::") != Some(last_tok) {
        return None;
    }
    // Must have either a return type token before it, or a brace/semicolon/override/const ending.
    let has_prefix = before.len() > last_tok.len();
    let looks_decl = line.ends_with('{')
        || (line.ends_with('}') && after.contains('{'))
        || line.ends_with(')')
        || line.ends_with("const")
        || line.ends_with("override")
        || line.ends_with("noexcept")
        || line.ends_with(';');
    (has_prefix && looks_decl && !before.contains('=')).then_some(last_tok)
}

fn qualify(stack: &[(String, i32, bool)], name: &str, sep: &str) -> String {
    match stack.last() {
        Some((owner, _, _)) => format!("{owner}{sep}{name}"),
        None => name.to_string(),
    }
}

fn scan_swift(src: &str, info: &mut FileInfo) {
    let lines: Vec<&str> = src.lines().collect();
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    let mut depth = 0i32;
    let mut scopes: Vec<(String, i32, bool)> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.is_empty() {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            i += 1;
            continue;
        }
        if collect_block_comment(&lines, &mut i, &mut doc) {
            i += 1;
            continue;
        }
        if let Some(c) = strip_slash_doc(t) {
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            i += 1;
            continue;
        }
        if t.starts_with('@') && !t.contains(' ') {
            i += 1;
            continue;
        }
        file_doc_done = true;

        if let Some(rest) = t.strip_prefix("import ") {
            if let Some(m) = rest.split_whitespace().last() {
                info.imports.push(m.to_string());
            }
            doc.clear();
            i += 1;
            continue;
        }

        let exported = !t.contains("private ") && !t.contains("fileprivate ");
        let mut s = t;
        for m in [
            "@objc ",
            "@MainActor ",
            "@discardableResult ",
            "public ",
            "open ",
            "internal ",
            "private ",
            "fileprivate ",
            "final ",
            "static ",
            "class ",
            "override ",
            "mutating ",
            "nonmutating ",
            "indirect ",
            "async ",
        ] {
            while let Some(r) = s.strip_prefix(m) {
                if m == "class " && !r.starts_with("func ") && !r.starts_with("var ") {
                    break;
                }
                s = r.trim_start();
            }
        }
        for (kw, kind, opens) in [
            ("class ", "class", true),
            ("struct ", "struct", true),
            ("enum ", "enum", true),
            ("protocol ", "interface", true),
            ("actor ", "class", true),
            ("extension ", "class", true),
            ("typealias ", "type", false),
            ("func ", "function", false),
        ] {
            if let Some(rest) = s.strip_prefix(kw) {
                if let Some(name) = take_ident(rest.trim_start()) {
                    let full = qualify(&scopes, name, ".");
                    let k = if kind == "function" && !scopes.is_empty() {
                        "method"
                    } else {
                        kind
                    };
                    let d = flush_doc(&mut doc);
                    push_sym(info, full.clone(), k, t, i, exported, d);
                    if opens {
                        scopes.push((full, depth + 1, exported));
                    }
                }
                break;
            }
        }
        if s.starts_with("init(") || s.starts_with("init?(") || s.starts_with("init!(") {
            let full = qualify(&scopes, "init", ".");
            let d = flush_doc(&mut doc);
            push_sym(info, full, "method", t, i, exported, d);
        }
        doc.clear();
        depth += brace_delta(line);
        while scopes.last().is_some_and(|sc| depth < sc.1) {
            scopes.pop();
        }
        i += 1;
    }
}

fn scan_ruby(src: &str, info: &mut FileInfo) {
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    let mut scopes: Vec<(String, i32, bool)> = Vec::new(); // (name, indent, pub)
    for (i, line) in src.lines().enumerate() {
        let indent = (line.len() - line.trim_start().len()) as i32;
        let t = line.trim();
        if t.is_empty() {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            continue;
        }
        if let Some(c) = t.strip_prefix('#') {
            let c = c.trim();
            if !c.is_empty()
                && !t.starts_with("#!")
                && !t.starts_with("# frozen_string")
                && !is_noise_comment(c)
            {
                doc.push(c.to_string());
            }
            continue;
        }
        file_doc_done = true;

        if t == "end" {
            if scopes.last().is_some_and(|s| indent <= s.1) {
                scopes.pop();
            }
            doc.clear();
            continue;
        }
        if t == "private" || t == "protected" {
            if let Some(s) = scopes.last_mut() {
                s.2 = false;
            }
            doc.clear();
            continue;
        }
        if t == "public" {
            if let Some(s) = scopes.last_mut() {
                s.2 = true;
            }
            doc.clear();
            continue;
        }
        for kw in ["require_relative ", "require ", "load "] {
            if let Some(rest) = t.strip_prefix(kw) {
                if let Some(p) = quoted_str(rest) {
                    let imp = if kw.starts_with("require_relative") && !p.starts_with('.') {
                        format!("./{p}")
                    } else {
                        p.to_string()
                    };
                    info.imports.push(imp);
                }
                doc.clear();
            }
        }
        let exported = scopes.last().is_none_or(|s| s.2);
        if let Some(rest) = t.strip_prefix("module ") {
            if let Some(name) = take_qualified_ident(rest.trim_start(), "::") {
                let full = qualify(&scopes, name, "::");
                let d = flush_doc(&mut doc);
                push_sym(info, full.clone(), "module", t, i, true, d);
                scopes.push((full, indent, true));
            }
        } else if let Some(rest) = t.strip_prefix("class ") {
            if let Some(name) = take_qualified_ident(rest.trim_start(), "::") {
                let full = qualify(&scopes, name, "::");
                let d = flush_doc(&mut doc);
                push_sym(info, full.clone(), "class", t, i, true, d);
                scopes.push((full, indent, true));
            }
        } else if let Some(rest) = t.strip_prefix("def ") {
            let r = rest.trim_start();
            let raw = r.strip_prefix("self.").unwrap_or(r);
            if let Some(name) = take_ident(raw) {
                let full = qualify(&scopes, name, ".");
                let kind = if scopes.is_empty() {
                    "function"
                } else {
                    "method"
                };
                let d = flush_doc(&mut doc);
                push_sym(info, full, kind, t, i, exported, d);
            }
        } else if let Some((lhs, _)) = t.split_once('=')
            && !t.contains("==")
        {
            let lhs = lhs.trim();
            if lhs
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                && lhs.len() >= 2
                && lhs.as_bytes()[0].is_ascii_uppercase()
            {
                let d = flush_doc(&mut doc);
                push_sym(info, qualify(&scopes, lhs, "::"), "const", t, i, true, d);
            }
        }
        doc.clear();
    }
}

fn scan_php(src: &str, info: &mut FileInfo) {
    let lines: Vec<&str> = src.lines().collect();
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    let mut depth = 0i32;
    let mut scopes: Vec<(String, i32, bool)> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.is_empty() || t == "<?php" || t == "?>" {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            i += 1;
            continue;
        }
        if collect_block_comment(&lines, &mut i, &mut doc) {
            i += 1;
            continue;
        }
        if let Some(c) = strip_slash_doc(t).or_else(|| {
            (!t.starts_with("#["))
                .then(|| t.strip_prefix('#').map(str::trim))
                .flatten()
        }) {
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            i += 1;
            continue;
        }
        if t.starts_with("#[") {
            i += 1;
            continue;
        }
        file_doc_done = true;

        if let Some(rest) = t.strip_prefix("use ")
            && depth == 0
        {
            let body = rest.trim().trim_end_matches(';');
            if let Some((prefix, group)) = body.split_once('{') {
                let prefix = prefix.trim();
                for item in group.trim_end_matches('}').split(',') {
                    let it = item.split(" as ").next().unwrap_or(item).trim();
                    if !it.is_empty() {
                        info.imports.push(format!("{prefix}{it}"));
                    }
                }
            } else if let Some(path) = body.split(" as ").next() {
                info.imports.push(path.trim().to_string());
            }
            doc.clear();
            i += 1;
            continue;
        }
        for kw in ["require_once", "require", "include_once", "include"] {
            if let Some(rest) = t.strip_prefix(kw) {
                if let Some(p) = quoted_str(rest.trim_start_matches('(')) {
                    info.imports.push(p.to_string());
                }
            }
        }
        let exported = !t.starts_with("private ") && !t.contains(" private ");
        let mut s = t;
        for m in [
            "public ",
            "protected ",
            "private ",
            "static ",
            "final ",
            "abstract ",
            "readonly ",
        ] {
            while let Some(r) = s.strip_prefix(m) {
                s = r.trim_start();
            }
        }
        for (kw, kind, opens) in [
            ("namespace ", "module", false),
            ("class ", "class", true),
            ("interface ", "interface", true),
            ("trait ", "trait", true),
            ("enum ", "enum", true),
            ("function ", "function", false),
            ("const ", "const", false),
        ] {
            if let Some(rest) = s.strip_prefix(kw) {
                let name = if kw == "namespace " {
                    rest.trim().trim_end_matches([';', '{']).trim()
                } else {
                    take_ident(rest.trim_start().trim_start_matches('&')).unwrap_or("")
                };
                if !name.is_empty() {
                    let full = if kw == "namespace " {
                        name.to_string()
                    } else {
                        qualify(&scopes, name, ".")
                    };
                    let k = if kind == "function" && !scopes.is_empty() {
                        "method"
                    } else {
                        kind
                    };
                    let d = flush_doc(&mut doc);
                    push_sym(info, full.clone(), k, t, i, exported, d);
                    if opens {
                        scopes.push((full, depth + 1, true));
                    }
                }
                break;
            }
        }
        doc.clear();
        depth += brace_delta(line);
        while scopes.last().is_some_and(|sc| depth < sc.1) {
            scopes.pop();
        }
        i += 1;
    }
}

fn scan_dart(src: &str, info: &mut FileInfo) {
    let lines: Vec<&str> = src.lines().collect();
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    let mut depth = 0i32;
    let mut scopes: Vec<(String, i32, bool)> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.is_empty() {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            i += 1;
            continue;
        }
        if collect_block_comment(&lines, &mut i, &mut doc) {
            i += 1;
            continue;
        }
        if let Some(c) = strip_slash_doc(t) {
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            i += 1;
            continue;
        }
        if t.starts_with('@') {
            i += 1;
            continue;
        }
        file_doc_done = true;
        for kw in ["import ", "export ", "part "] {
            if let Some(rest) = t.strip_prefix(kw) {
                if let Some(p) = quoted_str(rest) {
                    if !p.starts_with("dart:") {
                        info.imports.push(p.to_string());
                    }
                }
                doc.clear();
            }
        }
        let mut s = t;
        for m in [
            "abstract ",
            "sealed ",
            "base ",
            "interface ",
            "final ",
            "static ",
            "external ",
        ] {
            while let Some(r) = s.strip_prefix(m) {
                s = r.trim_start();
            }
        }
        let mut matched = false;
        for (kw, kind, opens) in [
            ("class ", "class", true),
            ("mixin ", "trait", true),
            ("extension ", "class", true),
            ("enum ", "enum", true),
            ("typedef ", "type", false),
        ] {
            if let Some(rest) = s.strip_prefix(kw) {
                if let Some(name) = take_ident(rest.trim_start()) {
                    let exported = !name.starts_with('_');
                    let d = flush_doc(&mut doc);
                    push_sym(info, name.to_string(), kind, t, i, exported, d);
                    if opens {
                        scopes.push((name.to_string(), depth + 1, exported));
                    }
                    matched = true;
                }
                break;
            }
        }
        if !matched && (depth == 0 || !scopes.is_empty()) {
            if let Some(fn_name) = c_function_name(s) {
                let exported = !fn_name.starts_with('_');
                let full = qualify(&scopes, fn_name, ".");
                let kind = if scopes.is_empty() {
                    "function"
                } else {
                    "method"
                };
                let d = flush_doc(&mut doc);
                push_sym(info, full, kind, t, i, exported, d);
            }
        }
        doc.clear();
        depth += brace_delta(line);
        while scopes.last().is_some_and(|sc| depth < sc.1) {
            scopes.pop();
        }
        i += 1;
    }
}

fn scan_sql(src: &str, info: &mut FileInfo) {
    let lines: Vec<&str> = src.lines().collect();
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        if t.is_empty() {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            i += 1;
            continue;
        }
        if collect_block_comment(&lines, &mut i, &mut doc) {
            i += 1;
            continue;
        }
        if let Some(c) = t.strip_prefix("--") {
            let c = c.trim();
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            i += 1;
            continue;
        }
        file_doc_done = true;

        if let Some(rest) = t.strip_prefix("\\ir ").or_else(|| t.strip_prefix("\\i ")) {
            let p = rest.trim().trim_matches(['\'', '"', ';']);
            if !p.is_empty() {
                info.imports.push(p.to_string());
            }
            doc.clear();
            i += 1;
            continue;
        }
        let up = t.to_ascii_uppercase();
        if up.starts_with("SOURCE ") {
            let p = t[7..].trim().trim_matches(['\'', '"', ';']);
            if !p.is_empty() {
                info.imports.push(p.to_string());
            }
        } else if up.starts_with("CREATE ") {
            let words: Vec<&str> = t.split_whitespace().collect();
            let mut k = 1;
            if words.get(k).is_some_and(|w| w.eq_ignore_ascii_case("OR"))
                && words
                    .get(k + 1)
                    .is_some_and(|w| w.eq_ignore_ascii_case("REPLACE"))
            {
                k += 2;
            }
            while words.get(k).is_some_and(|w| {
                w.eq_ignore_ascii_case("TEMP")
                    || w.eq_ignore_ascii_case("TEMPORARY")
                    || w.eq_ignore_ascii_case("UNLOGGED")
                    || w.eq_ignore_ascii_case("MATERIALIZED")
                    || w.eq_ignore_ascii_case("UNIQUE")
            }) {
                k += 1;
            }
            if let Some(&obj_kw) = words.get(k) {
                let kind = match obj_kw.to_ascii_uppercase().as_str() {
                    "TABLE" => Some("table"),
                    "VIEW" => Some("view"),
                    "FUNCTION" => Some("function"),
                    "PROCEDURE" => Some("function"),
                    "TRIGGER" => Some("trigger"),
                    "TYPE" | "DOMAIN" => Some("type"),
                    "INDEX" => Some("index"),
                    "SCHEMA" => Some("module"),
                    "SEQUENCE" => Some("const"),
                    _ => None,
                };
                if let Some(kind) = kind {
                    k += 1;
                    if words
                        .get(k)
                        .is_some_and(|w| w.eq_ignore_ascii_case("CONCURRENTLY"))
                    {
                        k += 1;
                    }
                    if words.get(k).is_some_and(|w| w.eq_ignore_ascii_case("IF"))
                        && words
                            .get(k + 1)
                            .is_some_and(|w| w.eq_ignore_ascii_case("NOT"))
                        && words
                            .get(k + 2)
                            .is_some_and(|w| w.eq_ignore_ascii_case("EXISTS"))
                    {
                        k += 3;
                    }
                    if let Some(&raw_name) = words.get(k) {
                        let name = raw_name
                            .split('(')
                            .next()
                            .unwrap_or(raw_name)
                            .trim_matches(['"', '`', '[', ']', ';']);
                        if !name.is_empty() {
                            let d = flush_doc(&mut doc);
                            push_sym(info, name.to_string(), kind, t, i, true, d);
                        }
                    }
                }
            }
        }
        doc.clear();
        i += 1;
    }
}

fn scan_shell(src: &str, info: &mut FileInfo) {
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    for (i, line) in src.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            continue;
        }
        if t.starts_with("#!") {
            continue;
        }
        if let Some(c) = t.strip_prefix('#') {
            let c = c.trim();
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            continue;
        }
        file_doc_done = true;

        if let Some(rest) = t.strip_prefix("source ").or_else(|| t.strip_prefix(". ")) {
            let raw = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(['"', '\'', ';']);
            let norm = raw
                .replace("$SCRIPT_DIR/", "./")
                .replace("${SCRIPT_DIR}/", "./")
                .replace("$(dirname \"$0\")/", "./");
            if !norm.is_empty() && !norm.starts_with('$') {
                info.imports.push(norm);
            }
            doc.clear();
            continue;
        }
        if let Some(rest) = t.strip_prefix("function ") {
            if let Some(name) = take_ident(rest.trim_start()) {
                let d = flush_doc(&mut doc);
                push_sym(
                    info,
                    name.to_string(),
                    "function",
                    t,
                    i,
                    !name.starts_with('_'),
                    d,
                );
            }
        } else if let Some(name) = take_ident(t)
            && t[name.len()..].trim_start().starts_with("()")
        {
            let d = flush_doc(&mut doc);
            push_sym(
                info,
                name.to_string(),
                "function",
                t,
                i,
                !name.starts_with('_'),
                d,
            );
        } else if let Some(rest) = t
            .strip_prefix("export ")
            .or_else(|| t.strip_prefix("readonly "))
        {
            if let Some(name) = take_ident(rest.trim_start())
                && rest[name.len()..].trim_start().starts_with('=')
            {
                let d = flush_doc(&mut doc);
                push_sym(
                    info,
                    name.to_string(),
                    "const",
                    t,
                    i,
                    !name.starts_with('_'),
                    d,
                );
            }
        }
        doc.clear();
    }
}

fn scan_hcl(src: &str, info: &mut FileInfo) {
    let lines: Vec<&str> = src.lines().collect();
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    let mut in_module = false;
    let mut in_locals = false;
    let mut depth = 0i32;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.is_empty() {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            i += 1;
            continue;
        }
        if collect_block_comment(&lines, &mut i, &mut doc) {
            i += 1;
            continue;
        }
        if let Some(c) = strip_slash_doc(t).or_else(|| t.strip_prefix('#').map(str::trim)) {
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            i += 1;
            continue;
        }
        file_doc_done = true;

        if depth == 0 {
            in_module = false;
            in_locals = false;
            if let Some(rest) = t.strip_prefix("resource ") {
                let labels = quoted_pair(rest);
                if let Some((ty, nm)) = labels {
                    let d = flush_doc(&mut doc);
                    push_sym(info, format!("{ty}.{nm}"), "resource", t, i, true, d);
                }
            } else if let Some(rest) = t.strip_prefix("data ") {
                if let Some((ty, nm)) = quoted_pair(rest) {
                    let d = flush_doc(&mut doc);
                    push_sym(info, format!("data.{ty}.{nm}"), "data", t, i, true, d);
                }
            } else if let Some(rest) = t.strip_prefix("module ") {
                if let Some(nm) = quoted_str(rest) {
                    let d = flush_doc(&mut doc);
                    push_sym(info, nm.to_string(), "module", t, i, true, d);
                    in_module = true;
                }
            } else if let Some(rest) = t.strip_prefix("variable ") {
                if let Some(nm) = quoted_str(rest) {
                    let d = flush_doc(&mut doc);
                    push_sym(info, nm.to_string(), "variable", t, i, true, d);
                }
            } else if let Some(rest) = t.strip_prefix("output ") {
                if let Some(nm) = quoted_str(rest) {
                    let d = flush_doc(&mut doc);
                    push_sym(info, nm.to_string(), "output", t, i, true, d);
                }
            } else if let Some(rest) = t.strip_prefix("provider ") {
                if let Some(nm) = quoted_str(rest) {
                    let d = flush_doc(&mut doc);
                    push_sym(info, nm.to_string(), "provider", t, i, true, d);
                }
            } else if t.starts_with("locals") && t.contains('{') {
                in_locals = true;
            }
        } else if in_module && t.starts_with("source") {
            if let Some((_, rhs)) = t.split_once('=')
                && let Some(src_path) = quoted_str(rhs)
            {
                if src_path.starts_with('.') {
                    info.imports.push(src_path.to_string());
                }
            }
        } else if in_locals && depth == 1 {
            if let Some((lhs, _)) = t.split_once('=')
                && let Some(nm) = take_ident(lhs.trim())
            {
                let d = flush_doc(&mut doc);
                push_sym(info, format!("local.{nm}"), "const", t, i, false, d);
            }
        }
        doc.clear();
        depth += brace_delta(line);
        if depth <= 0 {
            depth = 0;
            in_module = false;
            in_locals = false;
        }
        i += 1;
    }
}

fn quoted_pair(s: &str) -> Option<(&str, &str)> {
    let a = quoted_str(s)?;
    let after_a = s.find(a)? + a.len() + 1;
    let b = quoted_str(s.get(after_a..)?)?;
    Some((a, b))
}

fn scan_elixir(src: &str, info: &mut FileInfo) {
    let lines: Vec<&str> = src.lines().collect();
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    let mut modules: Vec<(String, usize)> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let indent = line.len() - line.trim_start().len();
        let t = line.trim();
        if t.is_empty() {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            }
            i += 1;
            continue;
        }
        if let Some(c) = t.strip_prefix('#') {
            let c = c.trim();
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            i += 1;
            continue;
        }
        if let Some(rest) = t
            .strip_prefix("@moduledoc ")
            .or_else(|| t.strip_prefix("@doc "))
        {
            let is_mod = t.starts_with("@moduledoc ");
            let mut extracted = Vec::new();
            if rest.trim() == "\"\"\"" {
                i += 1;
                while i < lines.len() && lines[i].trim() != "\"\"\"" {
                    let l = lines[i].trim();
                    if !l.is_empty() {
                        extracted.push(l.to_string());
                    }
                    i += 1;
                }
            } else if let Some(q) = quoted_str(rest) {
                extracted.push(q.to_string());
            }
            if is_mod && info.doc.is_empty() && !extracted.is_empty() {
                info.doc = clean_doc_lines(&extracted);
                file_doc_done = true;
            } else {
                doc.extend(extracted);
            }
            i += 1;
            continue;
        }
        file_doc_done = true;
        if t == "end" {
            if modules.last().is_some_and(|m| indent <= m.1) {
                modules.pop();
            }
            doc.clear();
            i += 1;
            continue;
        }
        for kw in ["alias ", "import ", "use ", "require "] {
            if let Some(rest) = t.strip_prefix(kw) {
                let body = rest.split(',').next().unwrap_or(rest).trim();
                if let Some((prefix, group)) = body.split_once(".{") {
                    for part in group.trim_end_matches('}').split(',') {
                        let p = part.trim();
                        if !p.is_empty() {
                            info.imports.push(format!("{prefix}.{p}"));
                        }
                    }
                } else if let Some(m) = take_qualified_ident(body, ".") {
                    info.imports.push(m.to_string());
                }
            }
        }
        let owner = modules.last().map(|(m, _)| m.as_str());
        let qual = |n: &str| match owner {
            Some(m) => format!("{m}.{n}"),
            None => n.to_string(),
        };
        if let Some(rest) = t
            .strip_prefix("defmodule ")
            .or_else(|| t.strip_prefix("defprotocol "))
        {
            let kind = if t.starts_with("defprotocol") {
                "interface"
            } else {
                "module"
            };
            if let Some(name) = take_qualified_ident(rest.trim_start(), ".") {
                let d = flush_doc(&mut doc);
                push_sym(info, name.to_string(), kind, t, i, true, d);
                modules.push((name.to_string(), indent));
            }
        } else if let Some(rest) = t.strip_prefix("defimpl ") {
            if let Some(name) = take_qualified_ident(rest.trim_start(), ".") {
                let d = flush_doc(&mut doc);
                push_sym(info, name.to_string(), "class", t, i, true, d);
                modules.push((name.to_string(), indent));
            }
        } else {
            for (kw, kind, exp) in [
                ("defp ", "function", false),
                ("defmacrop ", "macro", false),
                ("defmacro ", "macro", true),
                ("defguardp ", "macro", false),
                ("defguard ", "macro", true),
                ("def ", "function", true),
            ] {
                if let Some(rest) = t.strip_prefix(kw) {
                    if let Some(name) = take_ident(rest.trim_start()) {
                        let d = flush_doc(&mut doc);
                        push_sym(info, qual(name), kind, t, i, exp, d);
                    }
                    break;
                }
            }
            if t.starts_with("defstruct ") {
                let d = flush_doc(&mut doc);
                push_sym(info, qual("struct"), "struct", t, i, true, d);
            }
        }
        doc.clear();
        i += 1;
    }
}

fn scan_zig(src: &str, info: &mut FileInfo) {
    let mut doc = Vec::new();
    let mut file_doc = Vec::new();
    for (i, line) in src.lines().enumerate() {
        let t = line.trim();
        if let Some(c) = t.strip_prefix("//!") {
            let c = c.trim();
            if !c.is_empty() && !is_noise_comment(c) {
                file_doc.push(c.to_string());
            }
            continue;
        }
        if let Some(c) = t.strip_prefix("///") {
            let c = c.trim();
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            continue;
        }
        // Extract @import("...") anywhere on line.
        let mut rest = t;
        while let Some(pos) = rest.find("@import(") {
            rest = &rest[pos + 8..];
            if let Some(p) = quoted_str(rest) {
                if !matches!(p, "std" | "builtin" | "root") {
                    info.imports.push(p.to_string());
                }
            }
        }
        let exported = t.starts_with("pub ");
        let s = t
            .strip_prefix("pub ")
            .unwrap_or(t)
            .trim_start_matches("export ")
            .trim_start_matches("extern ")
            .trim_start_matches("inline ");
        if let Some(r) = s.strip_prefix("fn ") {
            if let Some(name) = take_ident(r.trim_start()) {
                let d = flush_doc(&mut doc);
                push_sym(info, name.to_string(), "function", t, i, exported, d);
            }
        } else if let Some(r) = s.strip_prefix("const ").or_else(|| s.strip_prefix("var ")) {
            if let Some(name) = take_ident(r.trim_start())
                && let Some((_, rhs)) = r.split_once('=')
            {
                let rhs = rhs.trim();
                let kind = if rhs.contains("struct") {
                    "struct"
                } else if rhs.contains("enum") {
                    "enum"
                } else if rhs.contains("union") || rhs.contains("opaque") || rhs.contains("error{")
                {
                    "type"
                } else {
                    "const"
                };
                if exported || kind != "const" {
                    let d = flush_doc(&mut doc);
                    push_sym(info, name.to_string(), kind, t, i, exported, d);
                }
            }
        }
        if !t.is_empty() {
            doc.clear();
        }
    }
    if !file_doc.is_empty() {
        info.doc = clean_doc_lines(&file_doc);
    }
}

fn scan_protobuf(src: &str, info: &mut FileInfo) {
    let lines: Vec<&str> = src.lines().collect();
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    let mut depth = 0i32;
    let mut scopes: Vec<(String, i32, bool)> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.is_empty() {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            i += 1;
            continue;
        }
        if collect_block_comment(&lines, &mut i, &mut doc) {
            i += 1;
            continue;
        }
        if let Some(c) = strip_slash_doc(t) {
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            i += 1;
            continue;
        }
        file_doc_done = true;

        if let Some(rest) = t.strip_prefix("import ") {
            let r = rest
                .trim_start_matches("public ")
                .trim_start_matches("weak ");
            if let Some(p) = quoted_str(r) {
                info.imports.push(p.to_string());
            }
        } else if let Some(rest) = t.strip_prefix("package ") {
            let name = rest.trim().trim_end_matches(';');
            if !name.is_empty() {
                let d = flush_doc(&mut doc);
                push_sym(info, name.to_string(), "module", t, i, true, d);
            }
        } else {
            for (kw, kind, opens) in [
                ("service ", "interface", true),
                ("message ", "struct", true),
                ("enum ", "enum", true),
                ("oneof ", "enum", true),
                ("extend ", "struct", true),
                ("rpc ", "method", false),
            ] {
                if let Some(rest) = t.strip_prefix(kw) {
                    if let Some(name) = take_ident(rest.trim_start()) {
                        let full = qualify(&scopes, name, ".");
                        let d = flush_doc(&mut doc);
                        push_sym(info, full.clone(), kind, t, i, true, d);
                        if opens {
                            scopes.push((full, depth + 1, true));
                        }
                    }
                    break;
                }
            }
        }
        doc.clear();
        depth += brace_delta(line);
        while scopes.last().is_some_and(|sc| depth < sc.1) {
            scopes.pop();
        }
        i += 1;
    }
}

fn scan_graphql(src: &str, info: &mut FileInfo) {
    let lines: Vec<&str> = src.lines().collect();
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    let mut depth = 0i32;
    let mut root_op: Option<String> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.is_empty() {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            i += 1;
            continue;
        }
        if let Some(after) = t.strip_prefix("\"\"\"") {
            if let Some(end) = after.find("\"\"\"") {
                let s = after[..end].trim();
                if !s.is_empty() {
                    doc.push(s.to_string());
                }
            } else {
                if !after.trim().is_empty() {
                    doc.push(after.trim().to_string());
                }
                i += 1;
                while i < lines.len() && !lines[i].contains("\"\"\"") {
                    let s = lines[i].trim();
                    if !s.is_empty() {
                        doc.push(s.to_string());
                    }
                    i += 1;
                }
            }
            i += 1;
            continue;
        }
        if let Some(c) = t.strip_prefix('#') {
            let c = c.trim();
            if let Some(imp) = c.strip_prefix("import ") {
                if let Some(p) = quoted_str(imp) {
                    info.imports.push(p.to_string());
                } else if let Some((_, from)) = imp.split_once(" from ")
                    && let Some(p) = quoted_str(from)
                {
                    info.imports.push(p.to_string());
                }
            } else if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            i += 1;
            continue;
        }
        file_doc_done = true;

        if depth == 0 {
            let s = t.strip_prefix("extend ").unwrap_or(t);
            for (kw, kind) in [
                ("type ", "type"),
                ("interface ", "interface"),
                ("input ", "struct"),
                ("enum ", "enum"),
                ("union ", "type"),
                ("scalar ", "type"),
                ("directive @", "macro"),
                ("fragment ", "function"),
                ("query ", "function"),
                ("mutation ", "function"),
                ("subscription ", "function"),
            ] {
                if let Some(rest) = s.strip_prefix(kw) {
                    if let Some(name) = take_ident(rest.trim_start()) {
                        let d = flush_doc(&mut doc);
                        push_sym(info, name.to_string(), kind, t, i, true, d);
                        if matches!(name, "Query" | "Mutation" | "Subscription") {
                            root_op = Some(name.to_string());
                        }
                    }
                    break;
                }
            }
        } else if depth == 1
            && let Some(op) = &root_op
            && let Some(field) = take_ident(t)
        {
            let d = flush_doc(&mut doc);
            push_sym(info, format!("{op}.{field}"), "method", t, i, true, d);
        }
        doc.clear();
        depth += brace_delta(line);
        if depth <= 0 {
            depth = 0;
            root_op = None;
        }
        i += 1;
    }
}

fn scan_yaml(src: &str, info: &mut FileInfo) {
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    let mut block_indent: Option<usize> = None;
    let mut section = String::new();
    let mut k8s_kind: Option<String> = None;
    let mut in_meta = false;

    for (i, line) in src.lines().enumerate() {
        let indent = line.len() - line.trim_start().len();
        let t = line.trim();
        if let Some(bi) = block_indent {
            if !t.is_empty() && indent <= bi {
                block_indent = None;
            } else {
                continue;
            }
        }
        if t.is_empty() || t == "---" {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            if t == "---" {
                k8s_kind = None;
                in_meta = false;
                section.clear();
            }
            continue;
        }
        if let Some(c) = t.strip_prefix('#') {
            let c = c.trim();
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            continue;
        }
        file_doc_done = true;

        if let Some((_, rhs)) = t.split_once("$ref:") {
            let raw = rhs.trim().trim_matches(['"', '\'']);
            let path = raw.split('#').next().unwrap_or("");
            if !path.is_empty() && !path.starts_with("http") {
                info.imports.push(path.to_string());
            }
        }
        if let Some((key, rhs)) = t.split_once(':') {
            let key = key.trim().trim_matches(['"', '\'']);
            let rhs = rhs.trim();
            if matches!(rhs, "|" | ">" | "|-" | ">-" | "|+" | ">+") {
                block_indent = Some(indent);
            }
            if indent == 0 {
                in_meta = key == "metadata";
                section = key.to_string();
                if key == "kind" && !rhs.is_empty() {
                    k8s_kind = Some(rhs.trim_matches(['"', '\'']).to_string());
                } else if !key.is_empty() && !key.starts_with('-') {
                    let d = flush_doc(&mut doc);
                    push_sym(info, key.to_string(), "section", t, i, true, d);
                }
            } else if indent == 2 {
                if in_meta && key == "name" && !rhs.is_empty() {
                    let nm = rhs.trim_matches(['"', '\'']);
                    let full = match &k8s_kind {
                        Some(k) => format!("{k}.{nm}"),
                        None => nm.to_string(),
                    };
                    let d = flush_doc(&mut doc);
                    push_sym(info, full, "resource", t, i, true, d);
                } else if matches!(section.as_str(), "paths" | "services" | "jobs")
                    && !key.is_empty()
                    && !key.starts_with('-')
                {
                    let d = flush_doc(&mut doc);
                    push_sym(info, format!("{section}.{key}"), "section", t, i, true, d);
                }
            } else if indent == 4 && section == "components" && !key.is_empty() {
                let d = flush_doc(&mut doc);
                push_sym(info, format!("schema.{key}"), "type", t, i, true, d);
            }
        }
        doc.clear();
    }
}

fn scan_toml(src: &str, info: &mut FileInfo) {
    let mut doc = Vec::new();
    let mut file_doc_done = false;
    let mut in_table = false;
    for (i, line) in src.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() {
            if !file_doc_done && !doc.is_empty() {
                info.doc = flush_doc(&mut doc);
                file_doc_done = true;
            } else {
                doc.clear();
            }
            continue;
        }
        if let Some(c) = t.strip_prefix('#') {
            let c = c.trim();
            if !c.is_empty() && !is_noise_comment(c) {
                doc.push(c.to_string());
            }
            continue;
        }
        file_doc_done = true;
        if t.starts_with("[[") && t.ends_with("]]") {
            let name = t[2..t.len() - 2].trim();
            if !name.is_empty() {
                let d = flush_doc(&mut doc);
                push_sym(info, name.to_string(), "section", t, i, true, d);
                in_table = true;
            }
        } else if t.starts_with('[') && t.ends_with(']') {
            let name = t[1..t.len() - 1].trim();
            if !name.is_empty() {
                let d = flush_doc(&mut doc);
                push_sym(info, name.to_string(), "section", t, i, true, d);
                in_table = true;
            }
        } else if !in_table
            && let Some((lhs, _)) = t.split_once('=')
            && let Some(name) = take_ident(lhs.trim())
        {
            let d = flush_doc(&mut doc);
            push_sym(info, name.to_string(), "const", t, i, true, d);
        }
        doc.clear();
    }
}

fn scan_markdown(src: &str, info: &mut FileInfo) {
    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0;
    // Skip YAML (`---`) or TOML (`+++`) front matter and harvest `title`.
    if let Some(&first) = lines.first() {
        let delim = first.trim();
        if delim == "---" || delim == "+++" {
            i = 1;
            while i < lines.len() && lines[i].trim() != delim {
                let t = lines[i].trim();
                if let Some(v) = t
                    .strip_prefix("title:")
                    .or_else(|| t.strip_prefix("title ="))
                {
                    let title = v.trim().trim_matches(['"', '\'']);
                    if !title.is_empty() && info.doc.is_empty() {
                        info.doc = clip(title, DOC_MAX);
                    }
                }
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
        }
    }

    let mut fence: Option<&str> = None;
    let mut last_heading_idx: Option<usize> = None;
    while i < lines.len() {
        let t = lines[i].trim();
        if let Some(m) = ["```", "~~~"].into_iter().find(|m| t.starts_with(m)) {
            fence = match fence {
                None => Some(m),
                Some(open) if open == m => None,
                open => open,
            };
            i += 1;
            continue;
        }
        if fence.is_some() {
            i += 1;
            continue;
        }
        if t.starts_with('#') {
            let hashes = t.bytes().take_while(|&b| b == b'#').count();
            if (1..=4).contains(&hashes) && t.as_bytes().get(hashes) == Some(&b' ') {
                let heading = t[hashes + 1..].trim().trim_end_matches('#').trim();
                if !heading.is_empty() {
                    if info.doc.is_empty() && hashes == 1 {
                        info.doc = clip(heading, DOC_MAX);
                    }
                    push_sym(
                        info,
                        heading.to_string(),
                        "heading",
                        t,
                        i,
                        true,
                        String::new(),
                    );
                    last_heading_idx = Some(info.syms.len() - 1);
                }
            }
        } else if !t.is_empty() && !t.starts_with('>') && !t.starts_with('|') && !t.starts_with('<')
        {
            if let Some(idx) = last_heading_idx.take() {
                info.syms[idx].doc = first_sentence(t, DOC_MAX);
            } else if info.doc.is_empty() {
                info.doc = first_sentence(t, DOC_MAX);
            }
        }
        i += 1;
    }
}

fn scan_css(src: &str, info: &mut FileInfo) {
    let mut seen = HashSet::new();
    for (i, line) in src.lines().enumerate() {
        let t = line.trim_start();
        for kw in ["@import ", "@use ", "@forward "] {
            if let Some(rest) = t.strip_prefix(kw) {
                let cleaned = rest
                    .trim_start()
                    .strip_prefix("url(")
                    .unwrap_or(rest)
                    .trim_start();
                if let Some(p) = quoted_str(cleaned) {
                    if !p.starts_with("http") {
                        info.imports.push(p.to_string());
                    }
                }
            }
        }
        let name_end = |s: &str| {
            s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                .unwrap_or(s.len())
        };
        let found = if let Some(r) = t.strip_prefix("--") {
            let e = name_end(r);
            (r[e..].trim_start().starts_with(':') && e > 0).then(|| format!("--{}", &r[..e]))
        } else if let Some(r) = t.strip_prefix('$') {
            let e = name_end(r);
            (r[e..].trim_start().starts_with(':') && e > 0).then(|| format!("${}", &r[..e]))
        } else {
            None
        };
        if let Some(name) = found
            && seen.insert(name.clone())
        {
            push_sym(
                info,
                name,
                "token",
                t.trim_end_matches(';'),
                i,
                true,
                String::new(),
            );
        }
    }
}
