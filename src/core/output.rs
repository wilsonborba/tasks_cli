//! Output formatting: TTY tables, strict JSON/JSONL, field projection, and secret redaction.

use std::io::{self, IsTerminal, Write};

use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Text,
    Json,
    Jsonl,
}

impl OutputFormat {
    pub fn resolve(json: bool, jsonl: bool, env_format: Option<&str>) -> Self {
        if jsonl {
            return Self::Jsonl;
        }
        if json {
            return Self::Json;
        }
        if let Some(raw) = env_format {
            match raw.trim().to_ascii_lowercase().as_str() {
                "json" => return Self::Json,
                "jsonl" | "ndjson" => return Self::Jsonl,
                _ => {}
            }
        }
        Self::Text
    }

    pub fn is_machine(self) -> bool {
        matches!(self, Self::Json | Self::Jsonl)
    }
}

pub fn stdout_is_tty() -> bool {
    io::stdout().is_terminal()
}

pub fn stdin_is_tty() -> bool {
    io::stdin().is_terminal()
}

/// Project a JSON object or array of JSON objects to only the requested fields.
pub fn project_fields(value: Value, fields: Option<&[String]>) -> Value {
    let Some(fields) = fields.filter(|f| !f.is_empty()) else {
        return value;
    };
    match value {
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| project_object(item, fields))
                .collect(),
        ),
        Value::Object(mut map) => {
            if let Some(Value::Array(items)) = map.remove("items") {
                let projected: Vec<Value> = items
                    .into_iter()
                    .map(|item| project_object(item, fields))
                    .collect();
                map.insert("items".to_owned(), Value::Array(projected));
                Value::Object(map)
            } else {
                project_object(Value::Object(map), fields)
            }
        }
        other => other,
    }
}

fn project_object(value: Value, fields: &[String]) -> Value {
    let Value::Object(map) = value else {
        return value;
    };
    let mut out = Map::new();
    for field in fields {
        let key = field.trim();
        if key.is_empty() {
            continue;
        }
        if let Some(val) = map.get(key) {
            out.insert(key.to_owned(), val.clone());
        } else if key == "key"
            && let Some(val) = map.get("task_key")
        {
            out.insert("task_key".to_owned(), val.clone());
        } else if key == "due"
            && let Some(val) = map.get("due_date")
        {
            out.insert("due_date".to_owned(), val.clone());
        } else if key == "short_id"
            && let Some(Value::String(id)) = map.get("id")
        {
            out.insert("short_id".to_owned(), Value::String(short_id(id)));
        }
    }
    Value::Object(out)
}

pub fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

pub fn write_machine_output<W: Write>(
    writer: &mut W,
    format: OutputFormat,
    data: Value,
    fields: Option<&[String]>,
) -> io::Result<()> {
    let projected = project_fields(data, fields);
    match format {
        OutputFormat::Jsonl => match projected {
            Value::Array(items) => {
                for item in items {
                    writeln!(writer, "{}", serde_json::to_string(&item).unwrap_or_default())?;
                }
                Ok(())
            }
            Value::Object(mut map) => {
                if let Some(Value::Array(items)) = map.remove("items") {
                    for item in items {
                        writeln!(writer, "{}", serde_json::to_string(&item).unwrap_or_default())?;
                    }
                    Ok(())
                } else {
                    writeln!(
                        writer,
                        "{}",
                        serde_json::to_string(&Value::Object(map)).unwrap_or_default()
                    )
                }
            }
            other => writeln!(writer, "{}", serde_json::to_string(&other).unwrap_or_default()),
        },
        OutputFormat::Json => {
            let envelope = json!({ "ok": true, "data": projected });
            writeln!(
                writer,
                "{}",
                serde_json::to_string_pretty(&envelope).unwrap_or_default()
            )
        }
        OutputFormat::Text => Ok(()),
    }
}

/// Format an ASCII-aligned plain table without ANSI escape codes.
pub fn format_table(headers: &[&str], rows: &[Vec<String>]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let cols = headers.len();
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (i, cell) in row.iter().take(cols).enumerate() {
            let len = cell.chars().count();
            if len > widths[i] {
                widths[i] = len;
            }
        }
    }
    let mut out = String::new();
    for (i, header) in headers.iter().enumerate() {
        if i > 0 {
            out.push_str("  ");
        }
        if i + 1 == cols {
            out.push_str(header);
        } else {
            out.push_str(&pad_right(header, widths[i]));
        }
    }
    out.push('\n');
    for (i, width) in widths.iter().enumerate() {
        if i > 0 {
            out.push_str("  ");
        }
        for _ in 0..*width {
            out.push('-');
        }
    }
    out.push('\n');
    for row in rows {
        for (i, cell) in row.iter().take(cols).enumerate() {
            if i > 0 {
                out.push_str("  ");
            }
            if i + 1 == cols {
                out.push_str(cell);
            } else {
                out.push_str(&pad_right(cell, widths[i]));
            }
        }
        out.push('\n');
    }
    out
}

pub fn truncate(text: &str, max_chars: usize) -> String {
    let clean: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
        .collect();
    let count = clean.chars().count();
    if count <= max_chars || max_chars <= 3 {
        return clean;
    }
    let mut s: String = clean.chars().take(max_chars - 3).collect();
    s.push_str("...");
    s
}

fn pad_right(s: &str, width: usize) -> String {
    let len = s.chars().count();
    if len >= width {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len() + (width - len));
    out.push_str(s);
    for _ in 0..(width - len) {
        out.push(' ');
    }
    out
}
