//! Core command handlers: auth, config, doctor, update, tasks, batch, comments, links,
//! assignees, attachments, schedules, reminders, and public sharing.

use std::{
    fs,
    io::{self, BufRead, Read, Write},
    path::Path,
    process::Command,
};

use serde_json::{Map, Value, json};

use crate::{
    core::{error::CliError, output::short_id, settings},
    dal::{
        local::config_store,
        remote::{
            login_context,
            tasks_client::{TasksApiClient, extract_array, seg},
            updater,
        },
    },
    domain::{
        models::auth::AuthFailure,
        services::{
            auth::AuthService,
            filter::{
                TaskStaticFilter, apply_task_filters, task_ids_matching_goal,
                task_ids_matching_role,
            },
            resolver::{parse_uuid, resolve_named_entity},
        },
    },
    presentation::cli::{
        RuntimeContext,
        commands::{
            AssignCmd, AttachCmd, CommentCmd, ConfigCmd, ExtLinkCmd, LinkCmd, LoginArgs,
            ReminderCmd, ScheduleCmd, ShareCmd, TaskCmd, TaskCreateArgs, TaskEditArgs,
            TaskListArgs, TaskMoveArgs, UpdateArgs,
        },
        emit_result,
        render::{render_generic_table, render_pretty_json, render_task_detail, render_tasks_table},
    },
};

const VALID_STATUSES: &[&str] = &["idea", "todo", "in_progress", "completed", "cancelled"];
const VALID_VIEWS: &[&str] = &[
    "all",
    "my_day",
    "important",
    "planned",
    "assigned_to_me",
    "inbox",
    "completed",
];

// ---------------------------------------------------------------------------
// Shared Reference Resolvers
// ---------------------------------------------------------------------------

pub fn resolve_workspace_id(
    ctx: &RuntimeContext<'_>,
    api: &TasksApiClient<'_>,
    explicit: Option<&str>,
    fallback_first_personal: bool,
) -> Result<String, CliError> {
    let raw = explicit.or(ctx.default_workspace.as_deref());
    if let Some(q) = raw {
        if let Some(uuid) = parse_uuid(q) {
            return Ok(uuid);
        }
        let workspaces = api.list_workspaces()?;
        return resolve_named_entity("workspace", q, &workspaces, "name");
    }
    if fallback_first_personal {
        let workspaces = api.list_workspaces()?;
        if let Some(personal) = workspaces
            .iter()
            .find(|w| w["kind"].as_str() == Some("personal"))
            .or_else(|| workspaces.first())
            && let Some(id) = personal["id"].as_str()
        {
            return Ok(id.to_owned());
        }
    }
    Err(CliError::usage(
        "workspace_required",
        "Pass --workspace <id|name> or set a default via `tks config set default-workspace <name>`.",
    ))
}

pub fn resolve_project_id(
    api: &TasksApiClient<'_>,
    workspace_id: &str,
    query: &str,
) -> Result<String, CliError> {
    if let Some(uuid) = parse_uuid(query) {
        return Ok(uuid);
    }
    let projects = api.list_projects(workspace_id)?;
    resolve_named_entity("project", query, &projects, "name")
}

pub fn resolve_list_id(
    api: &TasksApiClient<'_>,
    workspace_id: &str,
    query: &str,
) -> Result<String, CliError> {
    if let Some(uuid) = parse_uuid(query) {
        return Ok(uuid);
    }
    let lists = api.list_lists(workspace_id)?;
    resolve_named_entity("list", query, &lists, "name")
}

pub fn resolve_role_id(api: &TasksApiClient<'_>, query: &str) -> Result<String, CliError> {
    if let Some(uuid) = parse_uuid(query) {
        return Ok(uuid);
    }
    let roles = api.list_roles()?;
    resolve_named_entity("role", query, &roles, "name")
}

pub fn resolve_goal_id(api: &TasksApiClient<'_>, query: &str) -> Result<String, CliError> {
    if let Some(uuid) = parse_uuid(query) {
        return Ok(uuid);
    }
    let goals = api.list_goals(None)?;
    resolve_named_entity("goal", query, &goals, "title")
}

/// Resolve a task reference by full UUID, `task_key`, or unambiguous UUID prefix (>= 4 hex chars).
pub fn resolve_task_id(
    api: &TasksApiClient<'_>,
    query: &str,
    workspace_hint: Option<&str>,
) -> Result<String, CliError> {
    let q = query.trim();
    if let Some(uuid) = parse_uuid(q) {
        return Ok(uuid);
    }
    // Try fast server-side search first
    if let Ok(search_data) = api.search_tasks(Some(q), workspace_hint, None, 50, None) {
        let items = extract_array(&search_data, "items");
        if let Ok(id) = resolve_named_entity("task", q, &items, "title") {
            return Ok(id);
        }
    }
    // Fallback to drained unified task list for prefix/key resolution
    let all_tasks = api.list_tasks_paginated(workspace_hint, vec![("view", "all".into())], true, 1000)?;
    resolve_named_entity("task", q, &all_tasks, "title")
}

// ---------------------------------------------------------------------------
// Auth, Config, Doctor, Health, Update
// ---------------------------------------------------------------------------

pub fn handle_login<W: Write>(
    ctx: &RuntimeContext<'_>,
    args: LoginArgs,
    out: &mut W,
) -> Result<(), CliError> {
    if ctx.no_input {
        return Err(CliError::usage(
            "interactive_login_required",
            "Interactive terminal is required for `tks login`. Run `tks login` in a TTY to complete browser sign-in on auth.asodya.com.",
        ));
    }
    let mut service = AuthService::new(ctx.gateway.clone(), RefStore(ctx.store));
    let handoff = service.start()?;
    let link = login_context::browser_url(handoff)?;
    let match_code = handoff.match_code.clone();

    eprintln!("Sign in to Asodya Tasks CLI:");
    eprintln!("  1. Open:       {link}");
    eprintln!("  2. Match code: {match_code}");
    eprintln!("  3. Complete sign-in in your browser, then return here and press Enter.");
    eprintln!("     Type 'cancel' and press Enter to cancel.");

    if args.open {
        open_browser(&link);
    }

    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        line.clear();
        eprint!("Press Enter after browser sign-in (or type 'cancel'): ");
        let _ = io::stderr().flush();
        let read = stdin
            .lock()
            .read_line(&mut line)
            .map_err(|e| CliError::usage("stdin_read_failed", e.to_string()))?;
        if read == 0 || line.trim().eq_ignore_ascii_case("cancel") {
            let _ = service.cancel();
            return Err(CliError::from(AuthFailure::Cancelled));
        }
        match service.finish() {
            Ok(signed) => {
                let data = json!({
                    "logged_in": true,
                    "persisted": signed.persisted,
                    "message": signed.location_message,
                });
                return emit_result(ctx, out, data, |d| {
                    let msg = d["message"].as_str().unwrap_or("Logged in");
                    if d["persisted"].as_bool() == Some(true) {
                        format!("{msg}. Session saved in OS secure storage.\n")
                    } else {
                        format!(
                            "{msg}. Warning: OS keyring was unavailable; session could not be persisted.\n"
                        )
                    }
                });
            }
            Err(AuthFailure::NotFinished) => {
                eprintln!("{}", AuthFailure::NotFinished);
            }
            Err(AuthFailure::Transport | AuthFailure::RateLimited) => {
                eprintln!("Temporary gateway error. Press Enter to retry or type 'cancel'.");
            }
            Err(err) => return Err(CliError::from(err)),
        }
    }
}

pub fn handle_logout<W: Write>(ctx: &RuntimeContext<'_>, out: &mut W) -> Result<(), CliError> {
    let mut service = AuthService::new(ctx.gateway.clone(), RefStore(ctx.store));
    service.logout()?;
    emit_result(ctx, out, json!({ "logged_out": true }), |_| {
        "Logged out and cleared local OS secure storage.\n".to_owned()
    })
}

pub fn handle_whoami<W: Write>(ctx: &RuntimeContext<'_>, out: &mut W) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let user = ctx.gateway.user_info(&session)?;
    let data = serde_json::to_value(&user).unwrap_or(Value::Null);
    emit_result(ctx, out, data, |d| {
        let name = d["display_name"].as_str().unwrap_or("-");
        let email = d["email"].as_str().unwrap_or("-");
        let uuid = d["user_uuid_id"].as_str().unwrap_or("-");
        format!("User:  {name}\nEmail: {email}\nUUID:  {uuid}\n")
    })
}

pub fn handle_health<W: Write>(ctx: &RuntimeContext<'_>, out: &mut W) -> Result<(), CliError> {
    let api = TasksApiClient::new(ctx.gateway, None);
    let health = api.health()?;
    let version = api.backend_version().ok();
    let data = json!({
        "cli_version": settings::VERSION,
        "gateway": ctx.gateway.base_url(),
        "health": health,
        "backend_version": version,
    });
    emit_result(ctx, out, data, |d| {
        format!(
            "CLI Version:     {}\nGateway:         {}\nTasks API:       {} ({})\n",
            d["cli_version"].as_str().unwrap_or("-"),
            d["gateway"].as_str().unwrap_or("-"),
            d["health"]["status"].as_str().unwrap_or("unknown"),
            d["health"]["version"].as_str().unwrap_or("-"),
        )
    })
}

pub fn handle_doctor<W: Write>(ctx: &RuntimeContext<'_>, out: &mut W) -> Result<(), CliError> {
    let api = TasksApiClient::new(ctx.gateway, None);
    let health = api.health().ok();
    let session_res = ctx.load_session();
    let (keyring_ok, signed_in, user, legal) = match session_res {
        Ok(Some(sess)) => {
            let user = ctx.gateway.user_info(&sess).ok();
            let legal = ctx.gateway.legal_status(&sess).ok();
            (true, user.is_some(), user, legal)
        }
        Ok(None) => (true, false, None, None),
        Err(_) => (false, false, None, None),
    };
    let latest = updater::check_latest_release().ok();
    let data = json!({
        "cli_version": settings::VERSION,
        "gateway_url": ctx.gateway.base_url(),
        "tasks_api_ok": health.is_some(),
        "tasks_api_version": health.as_ref().and_then(|h| h["version"].as_str()),
        "keyring_ok": keyring_ok,
        "signed_in": signed_in,
        "user": user,
        "legal_status": legal,
        "latest_cli_version": latest.as_ref().map(|r| &r.version),
        "default_workspace": ctx.default_workspace,
    });
    emit_result(ctx, out, data, |d| {
        format!(
            "tks version:       {}\nGateway:           {}\nTasks API healthy: {} (v{})\nOS keyring ok:     {}\nSigned in:         {}\nDefault workspace: {}\n",
            d["cli_version"].as_str().unwrap_or("-"),
            d["gateway_url"].as_str().unwrap_or("-"),
            d["tasks_api_ok"].as_bool().unwrap_or(false),
            d["tasks_api_version"].as_str().unwrap_or("-"),
            d["keyring_ok"].as_bool().unwrap_or(false),
            d["signed_in"].as_bool().unwrap_or(false),
            d["default_workspace"].as_str().unwrap_or("(unset)"),
        )
    })
}

pub fn handle_update<W: Write>(
    ctx: &RuntimeContext<'_>,
    args: UpdateArgs,
    out: &mut W,
) -> Result<(), CliError> {
    let data = updater::perform_self_update(args.check)?;
    emit_result(ctx, out, data, |d| {
        let cur = d["current_version"].as_str().unwrap_or("-");
        let latest = d["latest_version"].as_str().unwrap_or("-");
        if d["updated"].as_bool() == Some(true) {
            format!("Updated tks from v{cur} to v{latest}.\n")
        } else if d["update_available"].as_bool() == Some(true) {
            format!("Update available: v{cur} -> v{latest}. Run `tks update` to install.\n")
        } else {
            format!("tks v{cur} is already up to date.\n")
        }
    })
}

pub fn handle_config<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: ConfigCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let mut cfg = config_store::load_config();
    match cmd {
        ConfigCmd::List => {
            let val = serde_json::to_value(&cfg).unwrap_or(json!({}));
            emit_result(ctx, out, val, render_pretty_json)
        }
        ConfigCmd::Get { key } => {
            let val = cfg.get(&key).map(|s| Value::String(s.to_owned())).unwrap_or(Value::Null);
            emit_result(ctx, out, json!({ "key": key, "value": val }), |d| {
                format!("{}\n", d["value"].as_str().unwrap_or(""))
            })
        }
        ConfigCmd::Set { key, value } => {
            cfg.set(&key, value.clone())
                .map_err(|m| CliError::usage("invalid_config", m))?;
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "config": cfg }), render_pretty_json);
            }
            let path = config_store::save_config(&cfg)?;
            emit_result(
                ctx,
                out,
                json!({ "key": key, "value": value, "path": path.display().to_string() }),
                |d| format!("Saved {} in {}.\n", d["key"].as_str().unwrap_or(""), d["path"].as_str().unwrap_or("")),
            )
        }
        ConfigCmd::Unset { key } => {
            cfg.unset(&key)
                .map_err(|m| CliError::usage("invalid_config", m))?;
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "config": cfg }), render_pretty_json);
            }
            let path = config_store::save_config(&cfg)?;
            emit_result(
                ctx,
                out,
                json!({ "key": key, "unset": true, "path": path.display().to_string() }),
                |d| format!("Removed {}.\n", d["key"].as_str().unwrap_or("")),
            )
        }
    }
}

// ---------------------------------------------------------------------------
// Tasks CRUD, Static Filtering, Moves, Batch
// ---------------------------------------------------------------------------

pub fn handle_task<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: TaskCmd,
    out: &mut W,
) -> Result<(), CliError> {
    match cmd {
        TaskCmd::List(args) => handle_task_list(ctx, args, out),
        TaskCmd::Search {
            query,
            workspace,
            exclude_task,
            limit,
            cursor,
        } => {
            let session = ctx.require_session()?;
            let api = TasksApiClient::new(ctx.gateway, Some(&session));
            let ws_id = match workspace.as_deref() {
                Some(w) if !w.eq_ignore_ascii_case("all") => {
                    Some(resolve_workspace_id(ctx, &api, Some(w), false)?)
                }
                _ => None,
            };
            let exclude_id = match exclude_task.as_deref() {
                Some(ex) => Some(resolve_task_id(&api, ex, ws_id.as_deref())?),
                None => None,
            };
            let data = api.search_tasks(
                Some(&query),
                ws_id.as_deref(),
                exclude_id.as_deref(),
                limit,
                cursor.as_deref(),
            )?;
            let items = extract_array(&data, "items");
            emit_result(ctx, out, data, |_| render_tasks_table(&items, None))
        }
        TaskCmd::View {
            task_ref,
            subtasks,
            comments,
            links,
            attachments,
            activity,
            schedule,
            reminders,
        } => {
            let session = ctx.require_session()?;
            let api = TasksApiClient::new(ctx.gateway, Some(&session));
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let mut detail = api.get(&format!("/tasks/{}", seg(&task_id)), &[])?;
            if let Some(obj) = detail.as_object_mut() {
                if subtasks {
                    let ws = obj
                        .get("task")
                        .and_then(|t| t["workspace_id"].as_str())
                        .map(str::to_owned);
                    let all = api.list_tasks_paginated(ws.as_deref(), vec![("view", "all".into())], true, 1000)?;
                    let children: Vec<Value> = all
                        .into_iter()
                        .filter(|t| t["parent_task_id"].as_str() == Some(task_id.as_str()))
                        .collect();
                    obj.insert("subtasks".to_owned(), Value::Array(children));
                }
                if comments {
                    let c = api.get(&format!("/tasks/{}/comments", seg(&task_id)), &[])?;
                    obj.insert("comments".to_owned(), Value::Array(extract_array(&c, "comments")));
                }
                if links {
                    let l = api.get(&format!("/tasks/{}/links", seg(&task_id)), &[])?;
                    obj.insert("links".to_owned(), Value::Array(extract_array(&l, "links")));
                }
                if attachments {
                    let a = api.get(&format!("/tasks/{}/attachments", seg(&task_id)), &[])?;
                    obj.insert(
                        "attachments".to_owned(),
                        Value::Array(extract_array(&a, "attachments")),
                    );
                }
                if activity {
                    let act = api.get(&format!("/tasks/{}/activity", seg(&task_id)), &[])?;
                    obj.insert("activity".to_owned(), Value::Array(extract_array(&act, "activity")));
                }
                if schedule {
                    let sched = api.get(&format!("/tasks/{}/schedule", seg(&task_id)), &[])?;
                    obj.insert("schedule".to_owned(), sched);
                }
                if reminders {
                    let rem = api.get(&format!("/tasks/{}/reminders", seg(&task_id)), &[])?;
                    obj.insert("reminders".to_owned(), Value::Array(extract_array(&rem, "reminders")));
                }
            }
            emit_result(ctx, out, detail, render_task_detail)
        }
        TaskCmd::Create(args) => handle_task_create(ctx, args, out),
        TaskCmd::Edit(args) => handle_task_edit(ctx, args, out),
        TaskCmd::Move(args) => handle_task_move(ctx, args, out),
        TaskCmd::Done {
            task_ref,
            occurrence,
            completed_at,
            revision,
        } => {
            let session = ctx.require_session()?;
            let api = TasksApiClient::new(ctx.gateway, Some(&session));
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            if occurrence {
                let body = completed_at.map(|c| json!({ "completed_at": c }));
                if ctx.dry_run {
                    return emit_result(
                        ctx,
                        out,
                        json!({
                            "dry_run": true,
                            "method": "POST",
                            "path": format!("/tasks/{task_id}/complete-occurrence"),
                            "body": body,
                        }),
                        render_pretty_json,
                    );
                }
                let res = api.post(
                    &format!("/tasks/{}/complete-occurrence", seg(&task_id)),
                    body.as_ref(),
                )?;
                return emit_result(ctx, out, res, render_pretty_json);
            }
            let mut body = Map::new();
            body.insert("status".to_owned(), json!("completed"));
            if let Some(rev) = revision {
                body.insert("revision".to_owned(), json!(rev));
            }
            let payload = Value::Object(body);
            if ctx.dry_run {
                return emit_result(
                    ctx,
                    out,
                    json!({ "dry_run": true, "method": "PATCH", "path": format!("/tasks/{task_id}"), "body": payload }),
                    render_pretty_json,
                );
            }
            let res = api.patch(&format!("/tasks/{}", seg(&task_id)), &payload)?;
            emit_result(ctx, out, res, render_task_detail)
        }
        TaskCmd::Reopen { task_ref, revision } => {
            let session = ctx.require_session()?;
            let api = TasksApiClient::new(ctx.gateway, Some(&session));
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let mut body = Map::new();
            body.insert("status".to_owned(), json!("todo"));
            if let Some(rev) = revision {
                body.insert("revision".to_owned(), json!(rev));
            }
            let payload = Value::Object(body);
            if ctx.dry_run {
                return emit_result(
                    ctx,
                    out,
                    json!({ "dry_run": true, "method": "PATCH", "path": format!("/tasks/{task_id}"), "body": payload }),
                    render_pretty_json,
                );
            }
            let res = api.patch(&format!("/tasks/{}", seg(&task_id)), &payload)?;
            emit_result(ctx, out, res, render_task_detail)
        }
        TaskCmd::Promote {
            task_ref,
            project,
            list,
        } => {
            let session = ctx.require_session()?;
            let api = TasksApiClient::new(ctx.gateway, Some(&session));
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let existing = api.get(&format!("/tasks/{}", seg(&task_id)), &[])?;
            let ws_id = existing["task"]["workspace_id"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            let mut body = Map::new();
            if let Some(p) = project.as_deref() {
                body.insert("project_id".to_owned(), json!(resolve_project_id(&api, &ws_id, p)?));
            }
            if let Some(l) = list.as_deref() {
                body.insert("list_id".to_owned(), json!(resolve_list_id(&api, &ws_id, l)?));
            }
            let payload = if body.is_empty() {
                None
            } else {
                Some(Value::Object(body))
            };
            if ctx.dry_run {
                return emit_result(
                    ctx,
                    out,
                    json!({ "dry_run": true, "method": "POST", "path": format!("/tasks/{task_id}/promote"), "body": payload }),
                    render_pretty_json,
                );
            }
            let res = api.post(&format!("/tasks/{}/promote", seg(&task_id)), payload.as_ref())?;
            emit_result(ctx, out, res, render_task_detail)
        }
        TaskCmd::Delete { task_ref } => {
            let session = ctx.require_session()?;
            let api = TasksApiClient::new(ctx.gateway, Some(&session));
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            if ctx.dry_run {
                return emit_result(
                    ctx,
                    out,
                    json!({ "dry_run": true, "method": "DELETE", "path": format!("/tasks/{task_id}") }),
                    render_pretty_json,
                );
            }
            ctx.require_yes_or_confirm(&format!("delete task {}", short_id(&task_id)))?;
            let _ = api.delete(&format!("/tasks/{}", seg(&task_id)))?;
            emit_result(
                ctx,
                out,
                json!({ "deleted": true, "task_id": task_id }),
                |d| format!("Deleted task {}.\n", short_id(d["task_id"].as_str().unwrap_or(""))),
            )
        }
        TaskCmd::Batch {
            file,
            continue_on_error,
        } => handle_task_batch(ctx, &file, continue_on_error, out),
    }
}

pub fn handle_task_list<W: Write>(
    ctx: &RuntimeContext<'_>,
    args: TaskListArgs,
    out: &mut W,
) -> Result<(), CliError> {
    let view = args.view.trim().to_ascii_lowercase();
    if !VALID_VIEWS.contains(&view.as_str()) {
        return Err(CliError::usage(
            "invalid_view",
            format!("Invalid --view '{}'. Expected one of: {}.", args.view, VALID_VIEWS.join(", ")),
        ));
    }
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));

    let ws_id = match args.workspace.as_deref() {
        Some(w) if w.eq_ignore_ascii_case("all") => None,
        Some(w) => Some(resolve_workspace_id(ctx, &api, Some(w), false)?),
        None => {
            if let Some(def) = ctx.default_workspace.as_deref() {
                if def.eq_ignore_ascii_case("all") {
                    None
                } else {
                    Some(resolve_workspace_id(ctx, &api, Some(def), false)?)
                }
            } else {
                None
            }
        }
    };

    let mut statuses = Vec::new();
    if let Some(raw_status) = &args.status {
        for part in raw_status.split(',') {
            let s = part.trim().to_ascii_lowercase();
            if !s.is_empty() {
                if !VALID_STATUSES.contains(&s.as_str()) {
                    return Err(CliError::usage(
                        "invalid_status",
                        format!("Invalid status '{s}'. Expected one of: {}.", VALID_STATUSES.join(", ")),
                    ));
                }
                statuses.push(s);
            }
        }
    }

    let project_id = match args.project.as_deref() {
        Some(p) => Some(resolve_project_across_workspaces(&api, ws_id.as_deref(), p)?),
        None => None,
    };
    let list_id = match args.list.as_deref() {
        Some(l) => Some(resolve_list_across_workspaces(&api, ws_id.as_deref(), l)?),
        None => None,
    };
    let parent_id = match args.parent.as_deref() {
        Some(p) => Some(resolve_task_id(&api, p, ws_id.as_deref())?),
        None => None,
    };

    let has_client_filters = !statuses.is_empty()
        || args.priority.is_some()
        || args.important
        || project_id.is_some()
        || args.standalone
        || list_id.is_some()
        || parent_id.is_some()
        || args.due.is_some()
        || args.search.is_some()
        || args.role.is_some()
        || args.goal.is_some()
        || !args.include_subtasks;

    let drain_all = args.all || has_client_filters;
    let query = vec![("view", view)];
    let raw_tasks = api.list_tasks_paginated(ws_id.as_deref(), query, drain_all, args.limit)?;

    let role_task_ids = if let Some(role_ref) = args.role.as_deref() {
        let role_id = resolve_role_id(&api, role_ref)?;
        let bindings = api.list_role_bindings()?;
        Some(task_ids_matching_role(&raw_tasks, &bindings, &role_id))
    } else {
        None
    };

    let goal_task_ids = if let Some(goal_ref) = args.goal.as_deref() {
        let goal_id = resolve_goal_id(&api, goal_ref)?;
        let links = api.list_goal_links(&goal_id)?;
        Some(task_ids_matching_goal(&raw_tasks, &links))
    } else {
        None
    };

    let filter = TaskStaticFilter {
        statuses,
        priority: args.priority,
        important_only: args.important,
        workspace_id: ws_id,
        project_id,
        standalone_only: args.standalone,
        list_id,
        parent_id,
        include_subtasks: args.include_subtasks,
        due_filter: args.due,
        search: args.search,
        role_task_ids,
        goal_task_ids,
        tag_task_ids: None,
        sort: args.sort,
    };

    let mut filtered = apply_task_filters(raw_tasks, &filter);
    let total = filtered.len();
    if !args.all && filtered.len() > args.limit {
        filtered.truncate(args.limit);
    }

    let group_by = args.group_by.clone();
    let payload = json!({
        "items": filtered,
        "total": total,
        "returned": filtered.len(),
    });
    emit_result(ctx, out, payload, |d| {
        let arr = d["items"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        render_tasks_table(arr, group_by.as_deref())
    })
}

fn handle_task_create<W: Write>(
    ctx: &RuntimeContext<'_>,
    args: TaskCreateArgs,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));

    let ws_id = resolve_workspace_id(ctx, &api, args.workspace.as_deref(), true)?;
    let mut body = Map::new();
    body.insert("title".to_owned(), json!(args.title.trim()));

    if let Some(p) = args.project.as_deref() {
        body.insert("project_id".to_owned(), json!(resolve_project_id(&api, &ws_id, p)?));
    }
    if let Some(l) = args.list.as_deref() {
        body.insert("list_id".to_owned(), json!(resolve_list_id(&api, &ws_id, l)?));
    }
    if let Some(parent) = args.parent.as_deref() {
        body.insert(
            "parent_task_id".to_owned(),
            json!(resolve_task_id(&api, parent, Some(&ws_id))?),
        );
    }
    if let Some(status) = args.status.as_deref() {
        validate_status(status)?;
        body.insert("status".to_owned(), json!(status.to_ascii_lowercase()));
    }
    if let Some(prio) = args.priority {
        validate_priority(prio)?;
        body.insert("priority".to_owned(), json!(prio));
    }
    if args.important {
        body.insert("is_important".to_owned(), json!(true));
    }
    if let Some(kind) = args.kind.as_deref() {
        body.insert("task_kind".to_owned(), json!(kind));
    }
    if let Some(start) = args.start {
        body.insert("start_date".to_owned(), json!(start));
    }
    if let Some(due) = args.due {
        body.insert("due_date".to_owned(), json!(due));
    }
    if let Some(my_day) = args.my_day {
        body.insert("my_day_date".to_owned(), json!(my_day));
    }
    if let Some(horizon) = args.horizon {
        body.insert("horizon".to_owned(), json!(horizon));
    }
    if let Some(hk) = args.horizon_key {
        body.insert("horizon_key".to_owned(), json!(hk));
    }
    if let Some(desc) = read_optional_text(
        args.description.as_deref(),
        args.description_file.as_deref(),
        args.description_stdin,
    )? {
        body.insert("description".to_owned(), json!(desc));
    }
    if !args.checklist.is_empty() {
        let items: Vec<Value> = args
            .checklist
            .iter()
            .enumerate()
            .map(|(i, title)| json!({ "id": format!("item-{}", i + 1), "title": title, "completed": false }))
            .collect();
        body.insert("checklist".to_owned(), Value::Array(items));
    }

    let role_id = match args.role.as_deref() {
        Some(r) => Some(resolve_role_id(&api, r)?),
        None => None,
    };
    let mut goal_ids = Vec::new();
    for g in &args.goals {
        goal_ids.push(resolve_goal_id(&api, g)?);
    }

    let payload = Value::Object(body);
    let path = format!("/workspaces/{}/tasks", seg(&ws_id));
    if ctx.dry_run {
        return emit_result(
            ctx,
            out,
            json!({
                "dry_run": true,
                "method": "POST",
                "path": path,
                "body": payload,
                "post_bind_role_id": role_id,
                "post_link_goal_ids": goal_ids,
                "post_attach_tags": args.tags,
            }),
            render_pretty_json,
        );
    }

    let res = api.post(&path, Some(&payload))?;
    let created_id = res["task"]["id"].as_str().unwrap_or("").to_owned();
    if !created_id.is_empty() {
        if let Some(rid) = role_id {
            let _ = api.put(
                "/roles/bindings",
                &json!({ "target_type": "task", "target_id": created_id, "user_role_id": rid }),
            )?;
        }
        for gid in goal_ids {
            let _ = api.post(
                &format!("/goals/{}/links", seg(&gid)),
                Some(&json!({ "target_type": "task", "target_id": created_id })),
            )?;
        }
        for tag in &args.tags {
            let tag_body = if let Some(uuid) = parse_uuid(tag) {
                json!({ "tag_id": uuid })
            } else {
                json!({ "name": tag })
            };
            let _ = api.post(&format!("/tasks/{}/tags", seg(&created_id)), Some(&tag_body))?;
        }
    }
    emit_result(ctx, out, res, render_task_detail)
}

fn handle_task_edit<W: Write>(
    ctx: &RuntimeContext<'_>,
    args: TaskEditArgs,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    let task_id = resolve_task_id(&api, &args.task_ref, None)?;

    let mut body = Map::new();
    if let Some(title) = args.title {
        body.insert("title".to_owned(), json!(title.trim()));
    }
    if let Some(status) = args.status.as_deref() {
        validate_status(status)?;
        body.insert("status".to_owned(), json!(status.to_ascii_lowercase()));
    }
    if let Some(prio) = args.priority {
        validate_priority(prio)?;
        body.insert("priority".to_owned(), json!(prio));
    }
    if let Some(imp) = args.important {
        body.insert("is_important".to_owned(), json!(imp));
    }
    if args.clear_start {
        body.insert("start_date".to_owned(), Value::Null);
    } else if let Some(start) = args.start {
        body.insert("start_date".to_owned(), json!(start));
    }
    if args.clear_due {
        body.insert("due_date".to_owned(), Value::Null);
    } else if let Some(due) = args.due {
        body.insert("due_date".to_owned(), json!(due));
    }
    if args.clear_my_day {
        body.insert("my_day_date".to_owned(), Value::Null);
    } else if let Some(my_day) = args.my_day {
        body.insert("my_day_date".to_owned(), json!(my_day));
    }
    if args.clear_horizon {
        body.insert("horizon".to_owned(), Value::Null);
        body.insert("horizon_key".to_owned(), Value::Null);
    } else {
        if let Some(h) = args.horizon {
            body.insert("horizon".to_owned(), json!(h));
        }
        if let Some(hk) = args.horizon_key {
            body.insert("horizon_key".to_owned(), json!(hk));
        }
    }
    if args.clear_description {
        body.insert("description".to_owned(), Value::Null);
    } else if let Some(desc) = read_optional_text(
        args.description.as_deref(),
        args.description_file.as_deref(),
        args.description_stdin,
    )? {
        body.insert("description".to_owned(), json!(desc));
    }
    if let Some(rev) = args.revision {
        body.insert("revision".to_owned(), json!(rev));
    }

    if body.is_empty() {
        return Err(CliError::usage(
            "no_changes",
            "Specify at least one field flag to edit.",
        ));
    }
    let payload = Value::Object(body);
    let path = format!("/tasks/{}", seg(&task_id));
    if ctx.dry_run {
        return emit_result(
            ctx,
            out,
            json!({ "dry_run": true, "method": "PATCH", "path": path, "body": payload }),
            render_pretty_json,
        );
    }
    let res = api.patch(&path, &payload)?;
    emit_result(ctx, out, res, render_task_detail)
}

fn handle_task_move<W: Write>(
    ctx: &RuntimeContext<'_>,
    args: TaskMoveArgs,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    let task_id = resolve_task_id(&api, &args.task_ref, None)?;
    let existing = api.get(&format!("/tasks/{}", seg(&task_id)), &[])?;
    let current_ws = existing["task"]["workspace_id"]
        .as_str()
        .unwrap_or("")
        .to_owned();

    let target_ws = match args.workspace.as_deref() {
        Some(w) => resolve_workspace_id(ctx, &api, Some(w), false)?,
        None => current_ws.clone(),
    };

    let mut body = Map::new();
    if let Some(status) = args.status.as_deref() {
        validate_status(status)?;
        body.insert("status".to_owned(), json!(status.to_ascii_lowercase()));
    }
    if target_ws != current_ws {
        body.insert("workspace_id".to_owned(), json!(target_ws));
    }
    if args.clear_project {
        body.insert("project_id".to_owned(), Value::Null);
    } else if let Some(p) = args.project.as_deref() {
        body.insert("project_id".to_owned(), json!(resolve_project_id(&api, &target_ws, p)?));
    }
    if args.clear_list {
        body.insert("list_id".to_owned(), Value::Null);
    } else if let Some(l) = args.list.as_deref() {
        body.insert("list_id".to_owned(), json!(resolve_list_id(&api, &target_ws, l)?));
    }
    if args.detach_parent {
        body.insert("parent_task_id".to_owned(), Value::Null);
    } else if let Some(parent) = args.parent.as_deref() {
        body.insert(
            "parent_task_id".to_owned(),
            json!(resolve_task_id(&api, parent, Some(&target_ws))?),
        );
    }
    if let Some(pos) = args.position {
        body.insert("position".to_owned(), json!(pos));
    }
    if let Some(rev) = args.revision {
        body.insert("revision".to_owned(), json!(rev));
    }

    if body.is_empty() {
        return Err(CliError::usage(
            "no_changes",
            "Specify --status, --workspace, --project, --list, --parent, or --position.",
        ));
    }
    let payload = Value::Object(body);
    let path = format!("/tasks/{}", seg(&task_id));
    if ctx.dry_run {
        return emit_result(
            ctx,
            out,
            json!({ "dry_run": true, "method": "PATCH", "path": path, "body": payload }),
            render_pretty_json,
        );
    }
    let res = api.patch(&path, &payload)?;
    emit_result(ctx, out, res, render_task_detail)
}

fn handle_task_batch<W: Write>(
    ctx: &RuntimeContext<'_>,
    file: &str,
    continue_on_error: bool,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    let content = if file == "-" {
        let mut buf = String::new();
        io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| CliError::usage("stdin_read_failed", e.to_string()))?;
        buf
    } else {
        fs::read_to_string(file).map_err(|e| {
            CliError::usage("batch_file_read_failed", format!("Cannot read '{file}': {e}"))
        })?
    };

    let mut results = Vec::new();
    let mut succeeded = 0usize;
    let mut failed = 0usize;

    for (idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let line_no = idx + 1;
        let step_result = execute_batch_line(ctx, &api, trimmed);
        match step_result {
            Ok(data) => {
                succeeded += 1;
                results.push(json!({ "line": line_no, "ok": true, "data": data }));
            }
            Err(err) => {
                failed += 1;
                results.push(json!({ "line": line_no, "ok": false, "error": err.to_json()["error"] }));
                if !continue_on_error {
                    let summary = json!({
                        "dry_run": ctx.dry_run,
                        "succeeded": succeeded,
                        "failed": failed,
                        "results": results,
                    });
                    let _ = emit_result(ctx, out, summary, render_pretty_json);
                    return Err(err);
                }
            }
        }
    }

    let summary = json!({
        "dry_run": ctx.dry_run,
        "succeeded": succeeded,
        "failed": failed,
        "results": results,
    });
    emit_result(ctx, out, summary, |d| {
        format!(
            "Batch finished: {} succeeded, {} failed (dry_run: {}).\n",
            d["succeeded"].as_u64().unwrap_or(0),
            d["failed"].as_u64().unwrap_or(0),
            d["dry_run"].as_bool().unwrap_or(false),
        )
    })
}

fn execute_batch_line(
    ctx: &RuntimeContext<'_>,
    api: &TasksApiClient<'_>,
    raw_line: &str,
) -> Result<Value, CliError> {
    let mut obj: Map<String, Value> = serde_json::from_str(raw_line)
        .map_err(|e| CliError::usage("invalid_batch_json", format!("Invalid JSON: {e}")))?;
    let op = obj
        .remove("op")
        .and_then(|v| v.as_str().map(str::to_owned))
        .ok_or_else(|| CliError::usage("missing_batch_op", "Batch entry requires \"op\"."))?;

    match op.to_ascii_lowercase().as_str() {
        "create" => {
            let ws_ref = obj
                .remove("workspace")
                .or_else(|| obj.remove("workspace_id"))
                .and_then(|v| v.as_str().map(str::to_owned));
            let ws_id = resolve_workspace_id(ctx, api, ws_ref.as_deref(), true)?;
            if let Some(p) = obj.remove("project").and_then(|v| v.as_str().map(str::to_owned)) {
                obj.insert("project_id".to_owned(), json!(resolve_project_id(api, &ws_id, &p)?));
            }
            if let Some(l) = obj.remove("list").and_then(|v| v.as_str().map(str::to_owned)) {
                obj.insert("list_id".to_owned(), json!(resolve_list_id(api, &ws_id, &l)?));
            }
            let payload = Value::Object(obj);
            let path = format!("/workspaces/{}/tasks", seg(&ws_id));
            if ctx.dry_run {
                return Ok(json!({ "op": "create", "path": path, "body": payload }));
            }
            api.post(&path, Some(&payload))
        }
        "edit" | "move" => {
            let tref = obj
                .remove("task")
                .or_else(|| obj.remove("task_id"))
                .or_else(|| obj.remove("id"))
                .and_then(|v| v.as_str().map(str::to_owned))
                .ok_or_else(|| CliError::usage("missing_task_ref", "Edit/move requires \"task\" or \"id\"."))?;
            let task_id = resolve_task_id(api, &tref, None)?;
            let payload = Value::Object(obj);
            let path = format!("/tasks/{}", seg(&task_id));
            if ctx.dry_run {
                return Ok(json!({ "op": op, "path": path, "body": payload }));
            }
            api.patch(&path, &payload)
        }
        "done" | "reopen" => {
            let tref = obj
                .remove("task")
                .or_else(|| obj.remove("task_id"))
                .or_else(|| obj.remove("id"))
                .and_then(|v| v.as_str().map(str::to_owned))
                .ok_or_else(|| CliError::usage("missing_task_ref", "Done/reopen requires \"task\" or \"id\"."))?;
            let task_id = resolve_task_id(api, &tref, None)?;
            let status = if op == "done" { "completed" } else { "todo" };
            let mut body = json!({ "status": status });
            if let Some(rev) = obj.get("revision") {
                body["revision"] = rev.clone();
            }
            let path = format!("/tasks/{}", seg(&task_id));
            if ctx.dry_run {
                return Ok(json!({ "op": op, "path": path, "body": body }));
            }
            api.patch(&path, &body)
        }
        "delete" => {
            let tref = obj
                .remove("task")
                .or_else(|| obj.remove("task_id"))
                .or_else(|| obj.remove("id"))
                .and_then(|v| v.as_str().map(str::to_owned))
                .ok_or_else(|| CliError::usage("missing_task_ref", "Delete requires \"task\" or \"id\"."))?;
            let task_id = resolve_task_id(api, &tref, None)?;
            let path = format!("/tasks/{}", seg(&task_id));
            if ctx.dry_run {
                return Ok(json!({ "op": "delete", "path": path }));
            }
            api.delete(&path)?;
            Ok(json!({ "deleted": true, "task_id": task_id }))
        }
        other => Err(CliError::usage(
            "unsupported_batch_op",
            format!("Unknown batch op '{other}'. Supported: create, edit, move, done, reopen, delete."),
        )),
    }
}

// ---------------------------------------------------------------------------
// Comments, Links, External Links, Assignees, Attachments, Schedules, Reminders, Share
// ---------------------------------------------------------------------------

pub fn handle_comment<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: CommentCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        CommentCmd::List { task_ref } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let data = api.get(&format!("/tasks/{}/comments", seg(&task_id)), &[])?;
            let items = extract_array(&data, "comments");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No comments.",
                    &[("ID", "short_id"), ("CREATED", "created_at"), ("BODY", "body")],
                )
            })
        }
        CommentCmd::Add {
            task_ref,
            body,
            file,
            stdin,
        } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let text = read_optional_text(body.as_deref(), file.as_deref(), stdin)?
                .ok_or_else(|| CliError::usage("missing_body", "Provide comment text, --file, or --stdin."))?;
            let payload = json!({ "body": text });
            let path = format!("/tasks/{}/comments", seg(&task_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.post(&path, Some(&payload))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        CommentCmd::Edit { comment_id, body } => {
            let payload = json!({ "body": body });
            let path = format!("/comments/{}", seg(&comment_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        CommentCmd::Delete { comment_id } => {
            let path = format!("/comments/{}", seg(&comment_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete comment {}", short_id(&comment_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true, "comment_id": comment_id }), |_| "Comment deleted.\n".to_owned())
        }
    }
}

pub fn handle_link<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: LinkCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        LinkCmd::List { task_ref } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let data = api.get(&format!("/tasks/{}/links", seg(&task_id)), &[])?;
            let items = extract_array(&data, "links");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No task links.",
                    &[("TYPE", "link_type"), ("TARGET", "target_task_id")],
                )
            })
        }
        LinkCmd::Add {
            task_ref,
            link_type,
            target_task_ref,
        } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let target_id = resolve_task_id(&api, &target_task_ref, None)?;
            let payload = json!({ "target_task_id": target_id, "link_type": link_type });
            let path = format!("/tasks/{}/links", seg(&task_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.post(&path, Some(&payload))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        LinkCmd::Remove {
            task_ref,
            link_type,
            target_task_ref,
        } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let target_id = resolve_task_id(&api, &target_task_ref, None)?;
            let path = format!(
                "/tasks/{}/links/{}/{}",
                seg(&task_id),
                seg(&link_type),
                seg(&target_id)
            );
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "removed": true }), |_| "Task link removed.\n".to_owned())
        }
    }
}

pub fn handle_ext_link<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: ExtLinkCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        ExtLinkCmd::List { task_ref } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let data = api.get(&format!("/tasks/{}/external-links", seg(&task_id)), &[])?;
            let items = extract_array(&data, "external_links");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No external links.",
                    &[
                        ("ID", "short_id"),
                        ("APP", "source_app"),
                        ("TYPE", "resource_type"),
                        ("RESOURCE", "resource_id"),
                    ],
                )
            })
        }
        ExtLinkCmd::Add {
            task_ref,
            source_app,
            resource_type,
            resource_id,
            label,
        } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let mut body = json!({
                "source_app": source_app,
                "resource_type": resource_type,
                "resource_id": resource_id,
            });
            if let Some(l) = label {
                body["label"] = json!(l);
            }
            let path = format!("/tasks/{}/external-links", seg(&task_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ExtLinkCmd::Remove { task_ref, link_id } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let path = format!("/tasks/{}/external-links/{}", seg(&task_id), seg(&link_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "removed": true }), |_| "External link removed.\n".to_owned())
        }
    }
}

pub fn handle_assign<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: AssignCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        AssignCmd::List { task_ref } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let data = api.get(&format!("/tasks/{}/assignees", seg(&task_id)), &[])?;
            let items = extract_array(&data, "assignees");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No assignees.",
                    &[("TYPE", "actor_type"), ("ACTOR_ID", "actor_id")],
                )
            })
        }
        AssignCmd::Add {
            task_ref,
            actor_type,
            actor_id,
        } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let payload = json!({ "actor_type": actor_type, "actor_id": actor_id });
            let path = format!("/tasks/{}/assignees", seg(&task_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.post(&path, Some(&payload))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        AssignCmd::Remove {
            task_ref,
            actor_type,
            actor_id,
        } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let path = format!(
                "/tasks/{}/assignees/{}/{}",
                seg(&task_id),
                seg(&actor_type),
                seg(&actor_id)
            );
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "removed": true }), |_| "Assignee removed.\n".to_owned())
        }
    }
}

pub fn handle_attach<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: AttachCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        AttachCmd::List { task_ref } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let data = api.get(&format!("/tasks/{}/attachments", seg(&task_id)), &[])?;
            let items = extract_array(&data, "attachments");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No attachments.",
                    &[
                        ("ID", "short_id"),
                        ("SIZE", "size_bytes"),
                        ("TYPE", "content_type"),
                        ("FILENAME", "filename"),
                    ],
                )
            })
        }
        AttachCmd::Upload { task_ref, file } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            if ctx.dry_run {
                return emit_result(
                    ctx,
                    out,
                    json!({ "dry_run": true, "task_id": task_id, "file": file }),
                    render_pretty_json,
                );
            }
            let res = api.upload_attachment(&task_id, Path::new(&file))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        AttachCmd::Download {
            attachment_id,
            output,
        } => {
            let (bytes, suggested) = api.download_attachment(&attachment_id)?;
            let dest = output.unwrap_or_else(|| {
                suggested.unwrap_or_else(|| format!("attachment-{}", short_id(&attachment_id)))
            });
            fs::write(&dest, &bytes).map_err(|e| {
                CliError::usage("write_failed", format!("Failed to save '{dest}': {e}"))
            })?;
            emit_result(
                ctx,
                out,
                json!({ "attachment_id": attachment_id, "saved_to": dest, "bytes": bytes.len() }),
                |d| {
                    format!(
                        "Downloaded {} byte(s) to {}.\n",
                        d["bytes"].as_u64().unwrap_or(0),
                        d["saved_to"].as_str().unwrap_or("")
                    )
                },
            )
        }
        AttachCmd::Delete { attachment_id } => {
            let path = format!("/attachments/{}", seg(&attachment_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete attachment {}", short_id(&attachment_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true, "attachment_id": attachment_id }), |_| "Attachment deleted.\n".to_owned())
        }
    }
}

pub fn handle_schedule<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: ScheduleCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        ScheduleCmd::Get { task_ref } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let data = api.get(&format!("/tasks/{}/schedule", seg(&task_id)), &[])?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        ScheduleCmd::Set {
            task_ref,
            spec_json,
            file,
        } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let raw = read_optional_text(spec_json.as_deref(), file.as_deref(), false)?
                .ok_or_else(|| CliError::usage("missing_schedule_spec", "Provide --spec-json or --file."))?;
            let spec: Value = serde_json::from_str(&raw)
                .map_err(|e| CliError::usage("invalid_schedule_json", format!("Invalid JSON: {e}")))?;
            let path = format!("/tasks/{}/schedule", seg(&task_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": spec }), render_pretty_json);
            }
            let res = api.put(&path, &spec)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ScheduleCmd::CompleteOccurrence {
            task_ref,
            completed_at,
        } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let body = completed_at.map(|c| json!({ "completed_at": c }));
            let path = format!("/tasks/{}/complete-occurrence", seg(&task_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, body.as_ref())?;
            emit_result(ctx, out, res, render_pretty_json)
        }
    }
}

pub fn handle_reminder<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: ReminderCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        ReminderCmd::List { task_ref } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let data = api.get(&format!("/tasks/{}/reminders", seg(&task_id)), &[])?;
            let items = extract_array(&data, "reminders");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No reminders.",
                    &[("ID", "short_id"), ("KIND", "kind"), ("STATUS", "status"), ("REMIND_AT", "remind_at")],
                )
            })
        }
        ReminderCmd::Due { as_of } => {
            let mut q = Vec::new();
            if let Some(ts) = as_of {
                q.push(("as_of", ts));
            }
            let data = api.get("/reminders/due", &q)?;
            let items = extract_array(&data, "reminders");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No due reminders.",
                    &[("ID", "short_id"), ("TASK_ID", "task_id"), ("STATUS", "status"), ("REMIND_AT", "remind_at")],
                )
            })
        }
        ReminderCmd::Add { task_ref, at, kind } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let body = json!({ "remind_at": at, "kind": kind });
            let path = format!("/tasks/{}/reminders", seg(&task_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ReminderCmd::Update {
            reminder_id,
            at,
            status,
        } => {
            let mut body = Map::new();
            if let Some(v) = at {
                body.insert("remind_at".to_owned(), json!(v));
            }
            if let Some(v) = status {
                body.insert("status".to_owned(), json!(v));
            }
            let payload = Value::Object(body);
            let path = format!("/reminders/{}", seg(&reminder_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ReminderCmd::Delete { reminder_id } => {
            let path = format!("/reminders/{}", seg(&reminder_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete reminder {}", short_id(&reminder_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true }), |_| "Reminder deleted.\n".to_owned())
        }
    }
}

pub fn handle_share<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: ShareCmd,
    out: &mut W,
) -> Result<(), CliError> {
    match cmd {
        ShareCmd::Public { public_share_id } => {
            let api = TasksApiClient::new(ctx.gateway, None);
            let data = api.get_public(&format!("/public/tasks/{}", seg(&public_share_id)), &[])?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        ShareCmd::Preview {
            task_ref,
            include_description,
            include_subtasks,
        } => {
            let session = ctx.require_session()?;
            let api = TasksApiClient::new(ctx.gateway, Some(&session));
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let mut q = Vec::new();
            if let Some(v) = include_description {
                q.push(("include_description", v.to_string()));
            }
            if let Some(v) = include_subtasks {
                q.push(("include_subtasks", v.to_string()));
            }
            let data = api.get(&format!("/tasks/{}/public-preview", seg(&task_id)), &q)?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        ShareCmd::Visibility {
            task_ref,
            visibility,
            include_description,
            include_subtasks,
        } => {
            let session = ctx.require_session()?;
            let api = TasksApiClient::new(ctx.gateway, Some(&session));
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let mut body = json!({ "visibility": visibility });
            if let Some(v) = include_description {
                body["public_include_description"] = json!(v);
            }
            if let Some(v) = include_subtasks {
                body["public_include_subtasks"] = json!(v);
            }
            let path = format!("/tasks/{}/visibility", seg(&task_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.patch(&path, &body)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

struct RefStore<'a>(&'a dyn crate::domain::services::auth::SessionStore);

impl crate::domain::services::auth::SessionStore for RefStore<'_> {
    fn read(&self) -> Result<Option<crate::domain::models::auth::Session>, AuthFailure> {
        self.0.read()
    }
    fn write(&self, session: &crate::domain::models::auth::Session) -> Result<(), AuthFailure> {
        self.0.write(session)
    }
    fn delete(&self) -> Result<(), AuthFailure> {
        self.0.delete()
    }
}

fn resolve_project_across_workspaces(
    api: &TasksApiClient<'_>,
    ws_id: Option<&str>,
    query: &str,
) -> Result<String, CliError> {
    if let Some(uuid) = parse_uuid(query) {
        return Ok(uuid);
    }
    if let Some(w) = ws_id {
        return resolve_project_id(api, w, query);
    }
    let mut all = Vec::new();
    for ws in api.list_workspaces()? {
        if let Some(id) = ws["id"].as_str()
            && let Ok(projs) = api.list_projects(id)
        {
            all.extend(projs);
        }
    }
    resolve_named_entity("project", query, &all, "name")
}

fn resolve_list_across_workspaces(
    api: &TasksApiClient<'_>,
    ws_id: Option<&str>,
    query: &str,
) -> Result<String, CliError> {
    if let Some(uuid) = parse_uuid(query) {
        return Ok(uuid);
    }
    if let Some(w) = ws_id {
        return resolve_list_id(api, w, query);
    }
    let mut all = Vec::new();
    for ws in api.list_workspaces()? {
        if let Some(id) = ws["id"].as_str()
            && let Ok(lists) = api.list_lists(id)
        {
            all.extend(lists);
        }
    }
    resolve_named_entity("list", query, &all, "name")
}

fn validate_status(status: &str) -> Result<(), CliError> {
    let lower = status.trim().to_ascii_lowercase();
    if VALID_STATUSES.contains(&lower.as_str()) {
        Ok(())
    } else {
        Err(CliError::usage(
            "invalid_status",
            format!("Invalid status '{status}'. Expected one of: {}.", VALID_STATUSES.join(", ")),
        ))
    }
}

fn validate_priority(priority: i32) -> Result<(), CliError> {
    if (1..=4).contains(&priority) {
        Ok(())
    } else {
        Err(CliError::usage(
            "invalid_priority",
            format!("Priority must be between 1 and 4, got {priority}."),
        ))
    }
}

fn read_optional_text(
    direct: Option<&str>,
    file: Option<&str>,
    from_stdin: bool,
) -> Result<Option<String>, CliError> {
    if let Some(text) = direct {
        return Ok(Some(text.to_owned()));
    }
    if let Some(path) = file {
        let content = fs::read_to_string(path).map_err(|e| {
            CliError::usage("file_read_failed", format!("Cannot read '{path}': {e}"))
        })?;
        return Ok(Some(content));
    }
    if from_stdin {
        let mut buf = String::new();
        io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| CliError::usage("stdin_read_failed", e.to_string()))?;
        return Ok(Some(buf));
    }
    Ok(None)
}

fn open_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(url).spawn();
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(url).spawn();
}
