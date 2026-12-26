use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=migrations");
    println!("cargo:rerun-if-changed=queries");

    let queries_dir = PathBuf::from("queries");
    let mut entries = BTreeMap::<String, String>::new();

    if let Ok(read_dir) = fs::read_dir(&queries_dir) {
        let mut paths: Vec<_> = read_dir
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("sql"))
            .collect();
        paths.sort();

        for path in paths {
            let content = fs::read_to_string(&path).expect("read query sql file");
            let mut current_name: Option<String> = None;
            let mut current_sql = String::new();

            for line in content.lines() {
                if let Some(rest) = line.strip_prefix("--!") {
                    if let Some(name) = current_name.take() {
                        let sql = current_sql.trim().trim_end_matches(';').trim().to_owned();
                        if !sql.is_empty() {
                            entries.insert(name, sql);
                        }
                        current_sql.clear();
                    }
                    let name = rest
                        .split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .to_owned();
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
                let sql = current_sql.trim().trim_end_matches(';').trim().to_owned();
                if !sql.is_empty() {
                    entries.insert(name, sql);
                }
            }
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
