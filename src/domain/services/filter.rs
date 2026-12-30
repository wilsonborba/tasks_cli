//! Client-side structured static task filtering matching the Tasks multi-platform app.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, Local, NaiveDate};
use serde_json::Value;

#[derive(Debug, Clone, Default)]
pub struct TaskStaticFilter {
    pub statuses: Vec<String>,
    pub priority: Option<i64>,
    pub important_only: bool,
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
    pub standalone_only: bool,
    pub list_id: Option<String>,
    pub parent_id: Option<String>,
    pub include_subtasks: bool,
    pub due_filter: Option<String>,
    pub search: Option<String>,
    pub role_task_ids: Option<HashSet<String>>,
    pub goal_task_ids: Option<HashSet<String>>,
    pub tag_task_ids: Option<HashSet<String>>,
    pub sort: Option<String>,
}

pub fn apply_task_filters(mut tasks: Vec<Value>, filter: &TaskStaticFilter) -> Vec<Value> {
    let today = Local::now().date_naive();

    tasks.retain(|task| {
        if !filter.include_subtasks
            && filter.parent_id.is_none()
            && task.get("parent_task_id").and_then(Value::as_str).is_some()
        {
            return false;
        }
        if let Some(parent_id) = &filter.parent_id
            && task.get("parent_task_id").and_then(Value::as_str) != Some(parent_id.as_str())
        {
            return false;
        }
        if !filter.statuses.is_empty() {
            let st = task
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            if !filter.statuses.iter().any(|s| s.eq_ignore_ascii_case(&st)) {
                return false;
            }
        }
        if let Some(prio) = filter.priority
            && task.get("priority").and_then(Value::as_i64) != Some(prio)
        {
            return false;
        }
        if filter.important_only && task.get("is_important").and_then(Value::as_bool) != Some(true)
        {
            return false;
        }
        if let Some(ws_id) = &filter.workspace_id
            && task.get("workspace_id").and_then(Value::as_str) != Some(ws_id.as_str())
        {
            return false;
        }
        if filter.standalone_only && task.get("project_id").and_then(Value::as_str).is_some() {
            return false;
        }
        if let Some(proj_id) = &filter.project_id
            && task.get("project_id").and_then(Value::as_str) != Some(proj_id.as_str())
        {
            return false;
        }
        if let Some(list_id) = &filter.list_id
            && task.get("list_id").and_then(Value::as_str) != Some(list_id.as_str())
        {
            return false;
        }
        if let Some(due_expr) = &filter.due_filter
            && !matches_due(task, due_expr, today)
        {
            return false;
        }
        if let Some(q) = &filter.search {
            let needle = q.trim().to_ascii_lowercase();
            if !needle.is_empty() {
                let title = task
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let key = task
                    .get("task_key")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let id = task
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !title.contains(&needle) && !key.contains(&needle) && !id.starts_with(&needle) {
                    return false;
                }
            }
        }
        if let Some(allowed) = &filter.role_task_ids {
            let id = task.get("id").and_then(Value::as_str).unwrap_or("");
            if !allowed.contains(id) {
                return false;
            }
        }
        if let Some(allowed) = &filter.goal_task_ids {
            let id = task.get("id").and_then(Value::as_str).unwrap_or("");
            if !allowed.contains(id) {
                return false;
            }
        }
        if let Some(allowed) = &filter.tag_task_ids {
            let id = task.get("id").and_then(Value::as_str).unwrap_or("");
            if !allowed.contains(id) {
                return false;
            }
        }
        true
    });

    if let Some(sort_key) = filter.sort.as_deref() {
        match sort_key.to_ascii_lowercase().as_str() {
            "due" | "due_date" => tasks.sort_by(|a, b| {
                let da = a.get("due_date").and_then(Value::as_str).unwrap_or("9999-99-99");
                let db = b.get("due_date").and_then(Value::as_str).unwrap_or("9999-99-99");
                da.cmp(db)
            }),
            "priority" => tasks.sort_by(|a, b| {
                let pa = a.get("priority").and_then(Value::as_i64).unwrap_or(99);
                let pb = b.get("priority").and_then(Value::as_i64).unwrap_or(99);
                pa.cmp(&pb)
            }),
            "updated" | "updated_at" => tasks.sort_by(|a, b| {
                let ua = a.get("updated_at").and_then(Value::as_str).unwrap_or("");
                let ub = b.get("updated_at").and_then(Value::as_str).unwrap_or("");
                ub.cmp(ua)
            }),
            "position" => tasks.sort_by(|a, b| {
                let pa = a.get("position").and_then(Value::as_i64).unwrap_or(0);
                let pb = b.get("position").and_then(Value::as_i64).unwrap_or(0);
                pa.cmp(&pb)
            }),
            _ => {}
        }
    }

    tasks
}

/// Resolve effective task IDs linked to a role (including workspace/project/list/ancestor inheritance).
pub fn task_ids_matching_role(
    tasks: &[Value],
    bindings: &[Value],
    role_id: &str,
) -> HashSet<String> {
    let mut direct_tasks = HashSet::new();
    let mut direct_lists = HashSet::new();
    let mut direct_projects = HashSet::new();
    let mut direct_workspaces = HashSet::new();
    for b in bindings {
        if b.get("user_role_id").and_then(Value::as_str) != Some(role_id) {
            continue;
        }
        let target_id = b.get("target_id").and_then(Value::as_str).unwrap_or("");
        match b.get("target_type").and_then(Value::as_str).unwrap_or("") {
            "task" => {
                direct_tasks.insert(target_id.to_owned());
            }
            "list" => {
                direct_lists.insert(target_id.to_owned());
            }
            "project" => {
                direct_projects.insert(target_id.to_owned());
            }
            "workspace" => {
                direct_workspaces.insert(target_id.to_owned());
            }
            _ => {}
        }
    }
    let parent_by_id: HashMap<&str, &str> = tasks
        .iter()
        .filter_map(|t| {
            let id = t.get("id").and_then(Value::as_str)?;
            let parent = t.get("parent_task_id").and_then(Value::as_str)?;
            Some((id, parent))
        })
        .collect();

    let mut matched = HashSet::new();
    for task in tasks {
        let Some(id) = task.get("id").and_then(Value::as_str) else {
            continue;
        };
        let hit_direct = direct_tasks.contains(id)
            || task
                .get("list_id")
                .and_then(Value::as_str)
                .is_some_and(|l| direct_lists.contains(l))
            || task
                .get("project_id")
                .and_then(Value::as_str)
                .is_some_and(|p| direct_projects.contains(p))
            || task
                .get("workspace_id")
                .and_then(Value::as_str)
                .is_some_and(|w| direct_workspaces.contains(w));
        if hit_direct {
            matched.insert(id.to_owned());
            continue;
        }
        let mut cursor = parent_by_id.get(id).copied();
        let mut depth = 0;
        while let Some(pid) = cursor
            && depth < 16
        {
            if direct_tasks.contains(pid) {
                matched.insert(id.to_owned());
                break;
            }
            cursor = parent_by_id.get(pid).copied();
            depth += 1;
        }
    }
    matched
}

/// Resolve effective task IDs linked to a goal (including project/list/ancestor inheritance).
pub fn task_ids_matching_goal(tasks: &[Value], links: &[Value]) -> HashSet<String> {
    let mut direct_tasks = HashSet::new();
    let mut direct_lists = HashSet::new();
    let mut direct_projects = HashSet::new();
    for link in links {
        let target_id = link.get("target_id").and_then(Value::as_str).unwrap_or("");
        match link.get("target_type").and_then(Value::as_str).unwrap_or("") {
            "task" => {
                direct_tasks.insert(target_id.to_owned());
            }
            "list" => {
                direct_lists.insert(target_id.to_owned());
            }
            "project" => {
                direct_projects.insert(target_id.to_owned());
            }
            _ => {}
        }
    }
    let parent_by_id: HashMap<&str, &str> = tasks
        .iter()
        .filter_map(|t| {
            let id = t.get("id").and_then(Value::as_str)?;
            let parent = t.get("parent_task_id").and_then(Value::as_str)?;
            Some((id, parent))
        })
        .collect();

    let mut matched = HashSet::new();
    for task in tasks {
        let Some(id) = task.get("id").and_then(Value::as_str) else {
            continue;
        };
        let hit_direct = direct_tasks.contains(id)
            || task
                .get("list_id")
                .and_then(Value::as_str)
                .is_some_and(|l| direct_lists.contains(l))
            || task
                .get("project_id")
                .and_then(Value::as_str)
                .is_some_and(|p| direct_projects.contains(p));
        if hit_direct {
            matched.insert(id.to_owned());
            continue;
        }
        let mut cursor = parent_by_id.get(id).copied();
        let mut depth = 0;
        while let Some(pid) = cursor
            && depth < 16
        {
            if direct_tasks.contains(pid) {
                matched.insert(id.to_owned());
                break;
            }
            cursor = parent_by_id.get(pid).copied();
            depth += 1;
        }
    }
    matched
}

fn parse_task_due_date(task: &Value) -> Option<NaiveDate> {
    let raw = task
        .get("due_date")
        .and_then(Value::as_str)
        .or_else(|| task.get("next_due_at").and_then(Value::as_str))?;
    let prefix = raw.get(0..10).unwrap_or(raw);
    NaiveDate::parse_from_str(prefix, "%Y-%m-%d").ok()
}

fn matches_due(task: &Value, expr: &str, today: NaiveDate) -> bool {
    let trimmed = expr.trim().to_ascii_lowercase();
    let due = parse_task_due_date(task);
    match trimmed.as_str() {
        "none" | "unscheduled" => due.is_none(),
        "today" => due == Some(today),
        "overdue" => {
            let status = task.get("status").and_then(Value::as_str).unwrap_or("");
            due.is_some_and(|d| d < today) && !matches!(status, "completed" | "cancelled")
        }
        "week" | "this_week" => {
            let end = today + Duration::days(7);
            due.is_some_and(|d| d >= today && d <= end)
        }
        "month" | "this_month" => {
            due.is_some_and(|d| d.year() == today.year() && d.month() == today.month())
        }
        other => {
            if let Some((start_s, end_s)) = other.split_once("..") {
                let start = if start_s.trim().is_empty() {
                    None
                } else {
                    NaiveDate::parse_from_str(start_s.trim(), "%Y-%m-%d").ok()
                };
                let end = if end_s.trim().is_empty() {
                    None
                } else {
                    NaiveDate::parse_from_str(end_s.trim(), "%Y-%m-%d").ok()
                };
                let Some(d) = due else { return false };
                start.is_none_or(|s| d >= s) && end.is_none_or(|e| d <= e)
            } else if let Ok(exact) = NaiveDate::parse_from_str(other, "%Y-%m-%d") {
                due == Some(exact)
            } else {
                false
            }
        }
    }
}
