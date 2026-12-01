//! Compiles Castrel's own icons into a GResource bundle, and the translations in `po/` into a
//! table the app looks strings up in (`i18n.rs`).

use std::fmt::Write as _;
use std::path::Path;

/// The text of a quoted `.po` string, escapes resolved.
fn unquote(line: &str) -> Option<String> {
    let inner = line.trim().strip_prefix('"')?.strip_suffix('"')?;
    let mut text = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            text.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => text.push('\n'),
            Some('t') => text.push('\t'),
            Some(other) => text.push(other),
            None => {}
        }
    }
    Some(text)
}

/// `(msgid, msgstr)` pairs of a `.po` file, the header (empty msgid) first; strings may continue
/// on following quoted lines.
fn parse_po(text: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let (mut id, mut value, mut in_value) = (None::<String>, String::new(), false);
    let flush = |entries: &mut Vec<(String, String)>, id: &mut Option<String>, value: &mut String| {
        if let Some(id) = id.take() {
            entries.push((id, std::mem::take(value)));
        }
    };
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("msgid ") {
            flush(&mut entries, &mut id, &mut value);
            id = unquote(rest);
            in_value = false;
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            value = unquote(rest).unwrap_or_default();
            in_value = true;
        } else if line.starts_with('"') {
            let more = unquote(line).unwrap_or_default();
            match (&mut id, in_value) {
                (_, true) => value.push_str(&more),
                (Some(id), false) => id.push_str(&more),
                _ => {}
            }
        }
    }
    flush(&mut entries, &mut id, &mut value);
    entries
}

fn compile_translations() {
    println!("cargo::rerun-if-changed=po");
    let mut files: Vec<_> = std::fs::read_dir("po")
        .map(|dir| {
            dir.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "po")).collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut out = String::from("pub static CATALOGS: &[Catalog] = &[\n");
    for path in files {
        let code = path.file_stem().and_then(|s| s.to_str()).expect("po file name").to_owned();
        let text = std::fs::read_to_string(&path).expect("read po file");
        let mut entries = parse_po(&text);
        let header = entries.iter().find(|(id, _)| id.is_empty()).map(|(_, v)| v.clone()).unwrap_or_default();
        let name = header.lines().find_map(|l| l.strip_prefix("X-Language-Name: ")).unwrap_or(&code).to_owned();
        entries.retain(|(id, value)| !id.is_empty() && !value.is_empty());
        entries.sort();
        entries.dedup_by(|a, b| a.0 == b.0);
        writeln!(out, "    Catalog {{ code: {code:?}, name: {name:?}, entries: &[").unwrap();
        for (id, value) in entries {
            writeln!(out, "        ({id:?}, {value:?}),").unwrap();
        }
        writeln!(out, "    ] }},").unwrap();
    }
    out.push_str("];\n");
    let dest = Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("catalogs.rs");
    std::fs::write(dest, out).expect("write catalogs.rs");
}

fn main() {
    glib_build_tools::compile_resources(&["assets"], "assets/castrel.gresource.xml", "castrel.gresource");
    compile_translations();
}
