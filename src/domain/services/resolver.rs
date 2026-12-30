//! Smart reference resolver: full UUID, unambiguous 8+ char prefix, task_key, slug, or name.

use serde_json::Value;
use uuid::Uuid;

use crate::core::error::CliError;

/// Check whether `raw` is a canonical UUID string and return hyphenated lowercase.
pub fn parse_uuid(raw: &str) -> Option<String> {
    Uuid::parse_str(raw.trim())
        .ok()
        .map(|u| u.hyphenated().to_string())
}

/// Resolve a named container/entity (workspace, project, list, role, goal, cycle, milestone, tag, flag, view)
/// by exact UUID, unambiguous UUID prefix (>= 4 chars), exact slug, exact name (case-insensitive), or unique substring.
pub fn resolve_named_entity(
    kind: &str,
    query: &str,
    candidates: &[Value],
    name_field: &str,
) -> Result<String, CliError> {
    let q = query.trim();
    if q.is_empty() {
        return Err(CliError::usage(
            "invalid_reference",
            format!("{kind} reference cannot be empty."),
        ));
    }
    if let Some(uuid) = parse_uuid(q) {
        if candidates.is_empty() {
            return Ok(uuid);
        }
        if let Some(found) = candidates.iter().find(|c| {
            c.get("id")
                .and_then(Value::as_str)
                .and_then(parse_uuid)
                .as_deref()
                == Some(uuid.as_str())
        }) {
            return Ok(found["id"].as_str().unwrap_or(&uuid).to_owned());
        }
        return Ok(uuid);
    }

    let q_lower = q.to_ascii_lowercase();
    let q_compact = q_lower.replace('-', "");

    // 1. Exact slug or exact name match (case-insensitive)
    let exact: Vec<&Value> = candidates
        .iter()
        .filter(|c| {
            let slug_match = c
                .get("slug")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case(q));
            let name_match = c
                .get(name_field)
                .and_then(Value::as_str)
                .is_some_and(|n| n.eq_ignore_ascii_case(q));
            let key_match = c
                .get("task_key")
                .and_then(Value::as_str)
                .is_some_and(|k| k.eq_ignore_ascii_case(q));
            slug_match || name_match || key_match
        })
        .collect();
    if exact.len() == 1
        && let Some(id) = exact[0].get("id").and_then(Value::as_str)
    {
        return Ok(id.to_owned());
    }
    if exact.len() > 1 {
        return Err(ambiguous_error(kind, q, &exact, name_field));
    }

    // 2. Unambiguous UUID prefix (>= 4 hex chars)
    if q_compact.len() >= 4 && q_compact.bytes().all(|b| b.is_ascii_hexdigit()) {
        let prefix: Vec<&Value> = candidates
            .iter()
            .filter(|c| {
                c.get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.to_ascii_lowercase().replace('-', "").starts_with(&q_compact))
            })
            .collect();
        if prefix.len() == 1
            && let Some(id) = prefix[0].get("id").and_then(Value::as_str)
        {
            return Ok(id.to_owned());
        }
        if prefix.len() > 1 {
            return Err(ambiguous_error(kind, q, &prefix, name_field));
        }
    }

    Err(CliError::not_found(
        format!("{kind}_not_found"),
        format!("No {kind} matched '{q}'."),
    ))
}

fn ambiguous_error(kind: &str, query: &str, matches: &[&Value], name_field: &str) -> CliError {
    let preview: Vec<String> = matches
        .iter()
        .take(5)
        .map(|m| {
            let id = m.get("id").and_then(Value::as_str).unwrap_or("");
            let short: String = id.chars().take(8).collect();
            let label = m
                .get("task_key")
                .and_then(Value::as_str)
                .or_else(|| m.get(name_field).and_then(Value::as_str))
                .or_else(|| m.get("title").and_then(Value::as_str))
                .unwrap_or("unnamed");
            format!("{short} ({label})")
        })
        .collect();
    CliError::not_found(
        format!("ambiguous_{kind}_reference"),
        format!(
            "Multiple {kind} items matched '{query}': {}. Use a longer UUID prefix or full ID.",
            preview.join(", ")
        ),
    )
}
