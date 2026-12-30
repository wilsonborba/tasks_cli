//! Human-readable plain ASCII renderers (zero ANSI codes, safe for piping).

use serde_json::Value;

use crate::core::output::{format_table, short_id, truncate};

pub fn render_tasks_table(tasks: &[Value], group_by: Option<&str>) -> String {
    if tasks.is_empty() {
        return "No tasks found.\n".to_owned();
    }
    if let Some(group) = group_by {
        return render_tasks_grouped(tasks, group);
    }
    let headers = ["ID", "KEY", "STATUS", "P", "DUE", "TITLE"];
    let rows: Vec<Vec<String>> = tasks
        .iter()
        .map(|t| {
            let id = short_id(t["id"].as_str().unwrap_or(""));
            let key = t["task_key"].as_str().unwrap_or("-").to_owned();
            let status = t["status"].as_str().unwrap_or("-").to_owned();
            let prio = t["priority"]
                .as_i64()
                .map(|p| format!("P{p}"))
                .unwrap_or_else(|| "-".to_owned());
            let due = t["due_date"]
                .as_str()
                .and_then(|s| s.get(0..10))
                .unwrap_or("-")
                .to_owned();
            let sub_prefix = if t["parent_task_id"].as_str().is_some() {
                "  sub: "
            } else {
                ""
            };
            let star = if t["is_important"].as_bool() == Some(true) {
                "[*] "
            } else {
                ""
            };
            let title = format!(
                "{sub_prefix}{star}{}",
                truncate(t["title"].as_str().unwrap_or(""), 72)
            );
            vec![id, key, status, prio, due, title]
        })
        .collect();
    format!("{}\nTotal: {} task(s)\n", format_table(&headers, &rows).trim_end(), tasks.len())
}

fn render_tasks_grouped(tasks: &[Value], group_by: &str) -> String {
    let mut out = String::new();
    match group_by.to_ascii_lowercase().as_str() {
        "status" => {
            for status in ["idea", "todo", "in_progress", "completed", "cancelled"] {
                let bucket: Vec<Value> = tasks
                    .iter()
                    .filter(|t| t["status"].as_str() == Some(status))
                    .cloned()
                    .collect();
                if bucket.is_empty() {
                    continue;
                }
                out.push_str(&format!("== {status} ({}) ==\n", bucket.len()));
                out.push_str(&render_tasks_table(&bucket, None));
                out.push('\n');
            }
        }
        "priority" => {
            for prio in 1..=4 {
                let bucket: Vec<Value> = tasks
                    .iter()
                    .filter(|t| t["priority"].as_i64() == Some(prio))
                    .cloned()
                    .collect();
                if bucket.is_empty() {
                    continue;
                }
                out.push_str(&format!("== P{prio} ({}) ==\n", bucket.len()));
                out.push_str(&render_tasks_table(&bucket, None));
                out.push('\n');
            }
        }
        _ => return render_tasks_table(tasks, None),
    }
    if out.is_empty() {
        "No tasks found.\n".to_owned()
    } else {
        out
    }
}

pub fn render_task_detail(value: &Value) -> String {
    let task = value.get("task").unwrap_or(value);
    let mut lines = Vec::new();
    lines.push(format!("ID:          {}", task["id"].as_str().unwrap_or("-")));
    if let Some(key) = task["task_key"].as_str() {
        lines.push(format!("Key:         {key}"));
    }
    lines.push(format!("Title:       {}", task["title"].as_str().unwrap_or("-")));
    lines.push(format!(
        "Status:      {} (kind: {}, revision: {})",
        task["status"].as_str().unwrap_or("-"),
        task["task_kind"].as_str().unwrap_or("-"),
        task["revision"].as_i64().unwrap_or(0)
    ));
    lines.push(format!(
        "Priority:    P{} (important: {})",
        task["priority"].as_i64().unwrap_or(3),
        task["is_important"].as_bool().unwrap_or(false)
    ));
    lines.push(format!(
        "Workspace:   {}",
        task["workspace_id"].as_str().unwrap_or("-")
    ));
    if let Some(pid) = task["project_id"].as_str() {
        lines.push(format!("Project:     {pid}"));
    }
    if let Some(lid) = task["list_id"].as_str() {
        lines.push(format!("List:        {lid}"));
    }
    if let Some(parent) = task["parent_task_id"].as_str() {
        lines.push(format!("Parent Task: {parent}"));
    }
    if let Some(start) = task["start_date"].as_str() {
        lines.push(format!("Start Date:  {start}"));
    }
    if let Some(due) = task["due_date"].as_str() {
        lines.push(format!("Due Date:    {due}"));
    }
    if let Some(desc) = task["description"].as_str().filter(|s| !s.trim().is_empty()) {
        lines.push(String::new());
        lines.push("Description:".to_owned());
        lines.push(desc.to_owned());
    }
    if let Some(items) = task["checklist"].as_array().filter(|a| !a.is_empty()) {
        lines.push(String::new());
        lines.push(format!("Checklist ({}):", items.len()));
        for item in items {
            let mark = if item["completed"].as_bool() == Some(true) {
                "x"
            } else {
                " "
            };
            lines.push(format!("  [{mark}] {}", item["title"].as_str().unwrap_or("")));
        }
    }
    for (section, key, field) in [
        ("Subtasks", "subtasks", "title"),
        ("Comments", "comments", "body"),
        ("Attachments", "attachments", "filename"),
        ("Links", "links", "link_type"),
        ("Reminders", "reminders", "remind_at"),
        ("Activity", "activity", "summary"),
    ] {
        if let Some(arr) = value.get(key).and_then(Value::as_array) {
            lines.push(String::new());
            lines.push(format!("{section} ({}):", arr.len()));
            for entry in arr {
                let id = short_id(entry["id"].as_str().unwrap_or(""));
                let text = entry[field]
                    .as_str()
                    .or_else(|| entry["target_task_id"].as_str())
                    .unwrap_or("-");
                lines.push(format!("  - {id}  {}", truncate(text, 80)));
            }
        }
    }
    lines.join("\n") + "\n"
}

pub fn render_generic_table(
    items: &[Value],
    empty_msg: &str,
    columns: &[(&str, &str)],
) -> String {
    if items.is_empty() {
        return format!("{empty_msg}\n");
    }
    let headers: Vec<&str> = columns.iter().map(|(h, _)| *h).collect();
    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|item| {
            columns
                .iter()
                .map(|(_, field)| {
                    if *field == "short_id" {
                        return short_id(item["id"].as_str().unwrap_or(""));
                    }
                    match item.get(*field) {
                        Some(Value::String(s)) => truncate(s, 64),
                        Some(Value::Number(n)) => n.to_string(),
                        Some(Value::Bool(b)) => b.to_string(),
                        Some(Value::Array(a)) => format!("{} item(s)", a.len()),
                        _ => "-".to_owned(),
                    }
                })
                .collect()
        })
        .collect();
    format!(
        "{}\nTotal: {}\n",
        format_table(&headers, &rows).trim_end(),
        items.len()
    )
}

pub fn render_pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_owned()) + "\n"
}
