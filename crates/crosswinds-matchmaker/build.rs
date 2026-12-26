use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

fn strip_line_comment(line: &str) -> &str {
    let mut in_single_quote = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' => {
                if in_single_quote && bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                in_single_quote = !in_single_quote;
            }
            b'-' if !in_single_quote && bytes.get(i + 1) == Some(&b'-') => {
                return &line[..i];
            }
            _ => {}
        }
        i += 1;
    }
    line
}

fn finalize_sql(raw: &str) -> String {
    let stripped: Vec<&str> = raw.lines().map(strip_line_comment).collect();
    stripped
        .join("\n")
        .trim()
        .trim_end_matches(';')
        .trim()
        .to_owned()
}

fn insert_query(
    entries: &mut BTreeMap<String, String>,
    name: String,
    raw_sql: &str,
    path: &PathBuf,
) {
    let sql = finalize_sql(raw_sql);
    if sql.is_empty() {
        return;
    }
    if entries.insert(name.clone(), sql).is_some() {
        panic!(
            "Duplicate SQL query name `{name}` found while reading {}",
            path.display()
        );
    }
}

fn parse_query_name(rest: &str) -> String {
    rest.split(|c: char| c.is_whitespace() || c == '(')
        .find(|part| !part.is_empty())
        .unwrap_or_default()
        .to_owned()
}

fn main() {
    println!("cargo:rerun-if-changed=queries");

    let queries_dir = PathBuf::from("queries");
    let mut entries = BTreeMap::<String, String>::new();

    let read_dir = fs::read_dir(&queries_dir).unwrap_or_else(|err| {
        panic!(
            "Failed to read queries directory {}: {err}",
            queries_dir.display()
        )
    });
    let mut paths: Vec<_> = read_dir
        .map(|entry| {
            entry
                .unwrap_or_else(|err| {
                    panic!("Failed to read entry in {}: {err}", queries_dir.display())
                })
                .path()
        })
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("sql"))
        .collect();
    paths.sort();

    for path in paths {
        let content = fs::read_to_string(&path).unwrap_or_else(|err| {
            panic!("Failed to read query sql file {}: {err}", path.display())
        });
        let mut current_name: Option<String> = None;
        let mut current_sql = String::new();

        for line in content.lines() {
            if let Some(rest) = line.strip_prefix("--!") {
                if let Some(name) = current_name.take() {
                    insert_query(&mut entries, name, &current_sql, &path);
                    current_sql.clear();
                }
                let name = parse_query_name(rest);
                if !name.is_empty() {
                    current_name = Some(name);
                }
            } else if current_name.is_some() {
                if !current_sql.is_empty() {
                    current_sql.push('\n');
                }
                current_sql.push_str(line);
            }
        }
        if let Some(name) = current_name.take() {
            insert_query(&mut entries, name, &current_sql, &path);
        }
    }

    let mut out = String::from("pub fn lookup(name: &str) -> &'static str {\n    match name {\n");
    for (name, sql) in entries {
        let _ = writeln!(out, "        {name:?} => {sql:?},");
    }
    out.push_str("        _ => \"\",\n    }\n}\n");

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("query_sql.rs"), out).expect("write query_sql.rs");
}
