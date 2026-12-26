#!/usr/bin/env python3
"""sqlc JSON process plugin that generates statically typed sqlx 0.9 + gotel Rust code."""

from __future__ import annotations

import base64
import json
import re
import shutil
import subprocess
import sys
from collections import defaultdict
from pathlib import Path
from typing import Any


RUST_KEYWORDS = {
    "as",
    "break",
    "const",
    "continue",
    "crate",
    "else",
    "enum",
    "extern",
    "false",
    "fn",
    "for",
    "if",
    "impl",
    "in",
    "let",
    "loop",
    "match",
    "mod",
    "move",
    "mut",
    "pub",
    "ref",
    "return",
    "self",
    "Self",
    "static",
    "struct",
    "super",
    "trait",
    "true",
    "type",
    "unsafe",
    "use",
    "where",
    "while",
    "async",
    "await",
    "dyn",
    "abstract",
    "become",
    "box",
    "do",
    "final",
    "macro",
    "override",
    "priv",
    "typeof",
    "unsized",
    "virtual",
    "yield",
    "try",
}


def snake(name: str) -> str:
    s1 = re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", name)
    s2 = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1_\2", s1)
    s = re.sub(r"[^a-zA-Z0-9]+", "_", s2).strip("_").lower()
    if not s:
        s = "col"
    if s[0].isdigit():
        s = f"col_{s}"
    if s in RUST_KEYWORDS:
        return f"r#{s}"
    return s


def pascal(name: str) -> str:
    parts = re.split(r"[^a-zA-Z0-9]+", name)
    out = "".join(p[:1].upper() + p[1:] for p in parts if p)
    if not out:
        return "Value"
    if out[0].isdigit():
        out = f"T{out}"
    return out


def screaming_snake(name: str) -> str:
    return snake(name).removeprefix("r#").upper()


def rust_string_literal(value: str) -> str:
    return json.dumps(value)


def collect_enums(catalog: dict[str, Any]) -> dict[str, dict[str, Any]]:
    enums: dict[str, dict[str, Any]] = {}
    for schema in catalog.get("schemas", []):
        if schema.get("name") in ("pg_catalog", "information_schema"):
            continue
        for enum in schema.get("enums", []):
            enums[enum["name"]] = {
                "schema": schema.get("name", ""),
                "name": enum["name"],
                "rust_name": pascal(enum["name"]),
                "vals": enum.get("vals", []),
            }
    return enums


def map_base_type(type_name: str, enums: dict[str, dict[str, Any]]) -> tuple[str, str]:
    """Return (owned_type, param_type) for a PostgreSQL type name."""
    t = type_name.lower().removeprefix("pg_catalog.")
    if t in enums:
        r = f"super::types::{enums[t]['rust_name']}"
        return r, r
    mapping: dict[str, tuple[str, str]] = {
        "bool": ("bool", "bool"),
        "boolean": ("bool", "bool"),
        "int2": ("i16", "i16"),
        "smallint": ("i16", "i16"),
        "smallserial": ("i16", "i16"),
        "int4": ("i32", "i32"),
        "int": ("i32", "i32"),
        "integer": ("i32", "i32"),
        "serial": ("i32", "i32"),
        "int8": ("i64", "i64"),
        "bigint": ("i64", "i64"),
        "bigserial": ("i64", "i64"),
        "float4": ("f32", "f32"),
        "real": ("f32", "f32"),
        "float8": ("f64", "f64"),
        "double precision": ("f64", "f64"),
        "text": ("String", "&'q str"),
        "varchar": ("String", "&'q str"),
        "character varying": ("String", "&'q str"),
        "bpchar": ("String", "&'q str"),
        "char": ("String", "&'q str"),
        "character": ("String", "&'q str"),
        "name": ("String", "&'q str"),
        "citext": ("String", "&'q str"),
        "bytea": ("Vec<u8>", "&'q [u8]"),
        "uuid": ("uuid::Uuid", "uuid::Uuid"),
        "json": (
            "sqlx::types::Json<serde_json::Value>",
            "sqlx::types::Json<&'q serde_json::Value>",
        ),
        "jsonb": (
            "sqlx::types::Json<serde_json::Value>",
            "sqlx::types::Json<&'q serde_json::Value>",
        ),
        "any": ("String", "&'q str"),
    }
    return mapping.get(t, ("String", "&'q str"))


def col_type_info(col: dict[str, Any], enums: dict[str, dict[str, Any]]) -> tuple[str, str, bool]:
    tinfo = col.get("type") or {}
    tname = tinfo.get("name", "text")
    owned, param = map_base_type(tname, enums)
    is_array = bool(col.get("is_array") or col.get("array_dims"))
    if is_array:
        owned = f"Vec<{owned}>"
        param = f"&'q [{map_base_type(tname, enums)[0]}]"
    not_null = bool(col.get("not_null"))
    if not not_null:
        owned = f"Option<{owned}>"
        param = f"Option<{param}>"
    return owned, param, not_null


def has_comment_flag(query: dict[str, Any], flag: str) -> bool:
    for comment in query.get("comments") or []:
        if flag in comment.lower():
            return True
    return False


def nullable_columns(query: dict[str, Any]) -> set[str]:
    result: set[str] = set()
    for comment in query.get("comments") or []:
        m = re.search(r"nullable:\s*([a-zA-Z0-9_,\s]+)", comment, re.IGNORECASE)
        if m:
            for item in m.group(1).split(","):
                item = item.strip()
                if item:
                    result.add(item.lower())
    return result


def generate_types_rs(enums: dict[str, dict[str, Any]]) -> str:
    lines = ["// Code generated by sqlc + tools/sqlc-gen-rust.py. DO NOT EDIT.", ""]
    if not enums:
        lines.append("// No PostgreSQL enum types defined in schema.")
        lines.append("")
        return "\n".join(lines)
    for enum in sorted(enums.values(), key=lambda e: e["rust_name"]):
        lines.append("#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]")
        lines.append(f'#[sqlx(type_name = "{enum["name"]}")]')
        lines.append(f"pub enum {enum['rust_name']} {{")
        for val in enum["vals"]:
            lines.append(f'    #[sqlx(rename = "{val}")]')
            lines.append(f"    {pascal(val)},")
        lines.append("}")
        lines.append("")
    return "\n".join(lines)


def generate_mod_rs(modules: list[str], prefix: str, namespace: str) -> str:
    lines = [
        "// Code generated by sqlc + tools/sqlc-gen-rust.py. DO NOT EDIT.",
        "#![allow(dead_code, unused_imports)]",
        "",
        "use std::future::Future;",
        "use std::sync::OnceLock;",
        "",
        "use gotel::{opentelemetry::Context, sequel::Dialect, tracers::sqlx09::Tracer};",
        "use sqlx::{SqlSafeStr, SqlStr};",
        "",
        "pub mod types;",
    ]
    for mod in sorted(modules):
        lines.append(f"pub mod {mod};")
    lines.extend(
        [
            "",
            "static TRACER: OnceLock<Tracer> = OnceLock::new();",
            "",
            "pub(crate) async fn execute_named<T, F>(",
            "    name: &'static str,",
            "    sql: &'static str,",
            "    bind_count: usize,",
            "    driver: impl FnOnce(SqlStr) -> F,",
            ") -> sqlx::Result<T>",
            "where",
            "    F: Future<Output = sqlx::Result<T>>,",
            "{",
            "    if let Some(app) = gotel::process::application() {",
            "        let tracer = TRACER.get_or_init(|| {",
            f"            Tracer::new(app, {rust_string_literal(prefix)}, Dialect::PostgreSql, {rust_string_literal(namespace)})",
            '                .expect("static database naming")',
            "        });",
            "        let context = Context::current();",
            "        tracer.query(&context, name, sql, bind_count, driver).await",
            "    } else {",
            "        driver(sql.into_sql_str()).await",
            "    }",
            "}",
            "",
        ]
    )
    return "\n".join(lines)


def generate_query_file(queries: list[dict[str, Any]], enums: dict[str, dict[str, Any]]) -> str:
    lines = [
        "// Code generated by sqlc + tools/sqlc-gen-rust.py. DO NOT EDIT.",
        "#![allow(dead_code, unused_imports, clippy::too_many_arguments)]",
        "",
        "use sqlx::PgExecutor;",
        "",
    ]
    for query in queries:
        name = query["name"]
        fn_name = snake(name)
        const_base = screaming_snake(name)
        sql_text = query["text"]
        cmd = query.get("cmd", ":exec")
        params = query.get("params") or []
        columns = query.get("columns") or []
        is_optional = has_comment_flag(query, "optional")
        forced_null = nullable_columns(query)

        # Deduplicate column names if needed
        col_names_seen: dict[str, int] = {}
        col_defs: list[tuple[str, str, str]] = []
        for idx, col in enumerate(columns):
            raw_name = col.get("name") or f"col_{idx + 1}"
            fname = snake(raw_name)
            count = col_names_seen.get(fname, 0)
            col_names_seen[fname] = count + 1
            if count > 0:
                fname = f"{fname.removeprefix('r#')}_{count + 1}"
            owned, _, _ = col_type_info(col, enums)
            if raw_name.lower() in forced_null and not owned.startswith("Option<"):
                owned = f"Option<{owned}>"
            col_defs.append((fname, owned, raw_name))

        # Parameter definitions
        param_defs: list[tuple[str, str]] = []
        for p in params:
            num = p.get("number", len(param_defs) + 1)
            col = p.get("column") or {}
            raw_name = col.get("name") or f"p{num}"
            pname = snake(raw_name)
            _, ptype, _ = col_type_info(col, enums)
            param_defs.append((pname, ptype))

        lines.append(f"pub const {const_base}_NAME: &str = {rust_string_literal(name)};")
        lines.append(f"pub const {const_base}_SQL: &str = {rust_string_literal(sql_text)};")
        lines.append("")

        scalar = len(col_defs) == 1
        row_type = col_defs[0][1] if scalar else f"{name}Row"
        if cmd in (":one", ":many") and not scalar:
            lines.append("#[derive(Debug, Clone, sqlx::FromRow)]")
            lines.append(f"pub struct {row_type} {{")
            for fname, owned, _ in col_defs:
                lines.append(f"    pub {fname}: {owned},")
            lines.append("}")
            lines.append("")

        # Return type
        if cmd == ":exec":
            ret_type = "sqlx::Result<()>"
        elif cmd == ":execrows":
            ret_type = "sqlx::Result<u64>"
        elif cmd == ":execresult":
            ret_type = "sqlx::Result<sqlx::postgres::PgQueryResult>"
        elif cmd == ":one":
            ret_type = (
                f"sqlx::Result<Option<{row_type}>>" if is_optional else f"sqlx::Result<{row_type}>"
            )
        elif cmd == ":many":
            ret_type = f"sqlx::Result<Vec<{row_type}>>"
        else:
            ret_type = "sqlx::Result<()>"

        needs_q = any("'q" in ptype for _, ptype in param_defs)
        generics = "<'e, 'q, E>" if needs_q else "<'e, E>"
        args_str = ", ".join(f"{pname}: {ptype}" for pname, ptype in param_defs)
        sig_args = f"executor: E, {args_str}" if args_str else "executor: E"
        lines.append(f"pub async fn {fn_name}{generics}({sig_args}) -> {ret_type}")
        lines.append("where")
        lines.append("    E: PgExecutor<'e>,")
        lines.append("{")
        lines.append(
            f"    super::execute_named({const_base}_NAME, {const_base}_SQL, {len(param_defs)}, |sql| async move {{"
        )

        if cmd in (":exec", ":execrows", ":execresult"):
            builder = "sqlx::query(sql)"
        elif scalar:
            builder = f"sqlx::query_scalar::<_, {row_type}>(sql)"
        else:
            builder = f"sqlx::query_as::<_, {row_type}>(sql)"

        binds = "".join(f".bind({pname})" for pname, _ in param_defs)
        if cmd == ":exec":
            lines.append(f"        {builder}{binds}.execute(executor).await.map(|_| ())")
        elif cmd == ":execrows":
            lines.append(
                f"        {builder}{binds}.execute(executor).await.map(|r| r.rows_affected())"
            )
        elif cmd == ":execresult":
            lines.append(f"        {builder}{binds}.execute(executor).await")
        elif cmd == ":one":
            fetch = "fetch_optional" if is_optional else "fetch_one"
            lines.append(f"        {builder}{binds}.{fetch}(executor).await")
        elif cmd == ":many":
            lines.append(f"        {builder}{binds}.fetch_all(executor).await")
        lines.append("    }).await")
        lines.append("}")
        lines.append("")

    return "\n".join(lines)


def maybe_rustfmt(content: str, enabled: bool) -> str:
    if not enabled or not shutil.which("rustfmt"):
        return content
    res = subprocess.run(
        ["rustfmt", "--edition", "2024"],
        input=content,
        text=True,
        capture_output=True,
    )
    if res.returncode == 0:
        return res.stdout
    return content


def main() -> int:
    raw = sys.stdin.buffer.read()
    req = json.loads(raw)

    opts_raw = req.get("plugin_options", "")
    if isinstance(opts_raw, str) and opts_raw:
        try:
            opts = json.loads(base64.b64decode(opts_raw).decode("utf-8"))
        except Exception:
            opts = json.loads(opts_raw)
    elif isinstance(opts_raw, dict):
        opts = opts_raw
    else:
        opts = {}

    namespace = opts.get("namespace", "campaign")
    prefix = opts.get("prefix", "postgresql")
    use_rustfmt = bool(opts.get("rustfmt", True))

    enums = collect_enums(req.get("catalog") or {})
    by_file: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for query in req.get("queries") or []:
        fname = Path(query.get("filename", "queries.sql")).stem
        by_file[snake(fname).removeprefix("r#")].append(query)

    out_files: list[dict[str, str]] = []

    def add_file(name: str, text: str) -> None:
        formatted = maybe_rustfmt(text, use_rustfmt)
        out_files.append(
            {
                "name": name,
                "contents": base64.b64encode(formatted.encode("utf-8")).decode("ascii"),
            }
        )

    add_file("types.rs", generate_types_rs(enums))
    add_file("mod.rs", generate_mod_rs(list(by_file.keys()), prefix, namespace))
    for mod, queries in sorted(by_file.items()):
        add_file(f"{mod}.rs", generate_query_file(queries, enums))

    sys.stdout.write(json.dumps({"files": out_files}))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
