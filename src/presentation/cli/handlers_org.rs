//! Organization and planning handlers: workspaces, projects, lists, tags, workflow flags,
//! roles, goals, AI drafts, cycles, milestones, saved views, webhooks, and workspace agents.

use std::io::Write;

use serde_json::{Map, Value, json};

use crate::{
    core::{error::CliError, output::short_id},
    dal::remote::tasks_client::{TasksApiClient, extract_array, seg},
    domain::services::resolver::{parse_uuid, resolve_named_entity},
    presentation::cli::{
        RuntimeContext,
        commands::{
            AgentCmd, CycleCmd, DraftCmd, FlagCmd, GoalCmd, ListCmd, MilestoneCmd, ProjectCmd,
            RoleCmd, TagCmd, ViewCmd, WebhookCmd, WorkspaceCmd,
        },
        emit_result,
        handlers_core::{
            resolve_goal_id, resolve_list_id, resolve_project_id, resolve_role_id, resolve_task_id,
            resolve_workspace_id,
        },
        render::{render_generic_table, render_pretty_json, render_tasks_table},
    },
};

// ---------------------------------------------------------------------------
// Workspaces
// ---------------------------------------------------------------------------

pub fn handle_workspace<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: WorkspaceCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        WorkspaceCmd::List => {
            let data = api.get("/workspaces", &[])?;
            let items = extract_array(&data, "workspaces");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No workspaces found.",
                    &[("ID", "short_id"), ("KIND", "kind"), ("SLUG", "slug"), ("NAME", "name")],
                )
            })
        }
        WorkspaceCmd::View { workspace_ref } => {
            let ws_id = resolve_workspace_id(ctx, &api, Some(&workspace_ref), false)?;
            let data = api.get(&format!("/workspaces/{}", seg(&ws_id)), &[])?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        WorkspaceCmd::Create {
            name,
            kind,
            description,
            owner_app_id,
        } => {
            let mut body = json!({ "name": name, "kind": kind });
            if let Some(d) = description {
                body["description"] = json!(d);
            }
            if let Some(app) = owner_app_id {
                body["owner_app_id"] = json!(app);
            }
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": "/workspaces", "body": body }), render_pretty_json);
            }
            let res = api.post("/workspaces", Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        WorkspaceCmd::Edit {
            workspace_ref,
            name,
            description,
            allow_public_task_sharing,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, Some(&workspace_ref), false)?;
            let mut body = Map::new();
            if let Some(n) = name {
                body.insert("name".to_owned(), json!(n));
            }
            if let Some(d) = description {
                body.insert("description".to_owned(), json!(d));
            }
            if let Some(p) = allow_public_task_sharing {
                body.insert("allow_public_task_sharing".to_owned(), json!(p));
            }
            let payload = Value::Object(body);
            let path = format!("/workspaces/{}", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        WorkspaceCmd::Delete { workspace_ref } => {
            let ws_id = resolve_workspace_id(ctx, &api, Some(&workspace_ref), false)?;
            let path = format!("/workspaces/{}", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete workspace {}", short_id(&ws_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true, "workspace_id": ws_id }), |_| "Workspace deleted.\n".to_owned())
        }
        WorkspaceCmd::Members { workspace_ref } => {
            let ws_id = resolve_workspace_id(ctx, &api, Some(&workspace_ref), false)?;
            let data = api.get(&format!("/workspaces/{}/members", seg(&ws_id)), &[])?;
            let items = extract_array(&data, "members");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No members.",
                    &[("USER_UUID", "user_uuid_id"), ("ROLE", "member_role")],
                )
            })
        }
        WorkspaceCmd::AddMember {
            workspace_ref,
            user_uuid_id,
            role,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, Some(&workspace_ref), false)?;
            let body = json!({ "user_uuid_id": user_uuid_id, "member_role": role });
            let path = format!("/workspaces/{}/members", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        WorkspaceCmd::UpdateMember {
            workspace_ref,
            user_uuid_id,
            role,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, Some(&workspace_ref), false)?;
            let body = json!({ "member_role": role });
            let path = format!("/workspaces/{}/members/{}", seg(&ws_id), seg(&user_uuid_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.patch(&path, &body)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        WorkspaceCmd::RemoveMember {
            workspace_ref,
            user_uuid_id,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, Some(&workspace_ref), false)?;
            let path = format!("/workspaces/{}/members/{}", seg(&ws_id), seg(&user_uuid_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("remove member {user_uuid_id}"))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "removed": true }), |_| "Member removed.\n".to_owned())
        }
        WorkspaceCmd::Invites { workspace_ref } => {
            let ws_id = resolve_workspace_id(ctx, &api, Some(&workspace_ref), false)?;
            let data = api.get(&format!("/workspaces/{}/invites", seg(&ws_id)), &[])?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        WorkspaceCmd::CreateInvite {
            workspace_ref,
            role,
            expires_at,
            max_uses,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, Some(&workspace_ref), false)?;
            let mut body = json!({ "target_member_role": role });
            if let Some(e) = expires_at {
                body["expires_at"] = json!(e);
            }
            if let Some(m) = max_uses {
                body["max_uses"] = json!(m);
            }
            let path = format!("/workspaces/{}/invites", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        WorkspaceCmd::RevokeInvite {
            workspace_ref,
            invite_id,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, Some(&workspace_ref), false)?;
            let path = format!("/workspaces/{}/invites/{}", seg(&ws_id), seg(&invite_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "revoked": true }), |_| "Invite revoked.\n".to_owned())
        }
        WorkspaceCmd::AcceptInvite { token } => {
            let path = format!("/invites/{}/accept", seg(&token));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": "/invites/[redacted]/accept" }), render_pretty_json);
            }
            let res = api.post(&path, None)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        WorkspaceCmd::Activity { workspace_ref } => {
            let ws_id = resolve_workspace_id(ctx, &api, Some(&workspace_ref), false)?;
            let data = api.get(&format!("/workspaces/{}/activity", seg(&ws_id)), &[])?;
            let items = extract_array(&data, "activity");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No activity.",
                    &[("AT", "created_at"), ("EVENT", "event_type"), ("SUMMARY", "summary")],
                )
            })
        }
    }
}

// ---------------------------------------------------------------------------
// Projects & Sections
// ---------------------------------------------------------------------------

pub fn handle_project<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: ProjectCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        ProjectCmd::List { workspace } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/projects", seg(&ws_id)), &[])?;
            let items = extract_array(&data, "projects");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No projects found.",
                    &[("ID", "short_id"), ("PREFIX", "key_prefix"), ("NAME", "name")],
                )
            })
        }
        ProjectCmd::View {
            project_ref,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let proj_id = resolve_project_id(&api, &ws_id, &project_ref)?;
            let data = api.get(
                &format!("/workspaces/{}/projects/{}", seg(&ws_id), seg(&proj_id)),
                &[],
            )?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        ProjectCmd::Create {
            name,
            workspace,
            key_prefix,
            description,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = json!({ "name": name });
            if let Some(kp) = key_prefix {
                body["key_prefix"] = json!(kp);
            }
            if let Some(d) = description {
                body["description"] = json!(d);
            }
            let path = format!("/workspaces/{}/projects", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ProjectCmd::Edit {
            project_ref,
            workspace,
            name,
            description,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let proj_id = resolve_project_id(&api, &ws_id, &project_ref)?;
            let mut body = Map::new();
            if let Some(n) = name {
                body.insert("name".to_owned(), json!(n));
            }
            if let Some(d) = description {
                body.insert("description".to_owned(), json!(d));
            }
            let payload = Value::Object(body);
            let path = format!("/workspaces/{}/projects/{}", seg(&ws_id), seg(&proj_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ProjectCmd::Delete {
            project_ref,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let proj_id = resolve_project_id(&api, &ws_id, &project_ref)?;
            let path = format!("/workspaces/{}/projects/{}", seg(&ws_id), seg(&proj_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete project {}", short_id(&proj_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true, "project_id": proj_id }), |_| "Project deleted.\n".to_owned())
        }
        ProjectCmd::Sections {
            project_ref,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let proj_id = resolve_project_id(&api, &ws_id, &project_ref)?;
            let data = api.get(
                &format!("/workspaces/{}/projects/{}/sections", seg(&ws_id), seg(&proj_id)),
                &[],
            )?;
            let items = extract_array(&data, "sections");
            emit_result(ctx, out, data, |_| {
                render_generic_table(&items, "No sections.", &[("ID", "short_id"), ("NAME", "name")])
            })
        }
        ProjectCmd::CreateSection {
            project_ref,
            name,
            workspace,
            position,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let proj_id = resolve_project_id(&api, &ws_id, &project_ref)?;
            let mut body = json!({ "name": name });
            if let Some(p) = position {
                body["position"] = json!(p);
            }
            let path = format!("/workspaces/{}/projects/{}/sections", seg(&ws_id), seg(&proj_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ProjectCmd::EditSection {
            project_ref,
            section_id,
            workspace,
            name,
            position,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let proj_id = resolve_project_id(&api, &ws_id, &project_ref)?;
            let mut body = Map::new();
            if let Some(n) = name {
                body.insert("name".to_owned(), json!(n));
            }
            if let Some(p) = position {
                body.insert("position".to_owned(), json!(p));
            }
            let payload = Value::Object(body);
            let path = format!(
                "/workspaces/{}/projects/{}/sections/{}",
                seg(&ws_id),
                seg(&proj_id),
                seg(&section_id)
            );
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ProjectCmd::DeleteSection {
            project_ref,
            section_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let proj_id = resolve_project_id(&api, &ws_id, &project_ref)?;
            let path = format!(
                "/workspaces/{}/projects/{}/sections/{}",
                seg(&ws_id),
                seg(&proj_id),
                seg(&section_id)
            );
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete section {}", short_id(&section_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true }), |_| "Section deleted.\n".to_owned())
        }
    }
}

// ---------------------------------------------------------------------------
// Task Lists & List Groups
// ---------------------------------------------------------------------------

pub fn handle_list<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: ListCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        ListCmd::Ls { workspace, project } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/lists", seg(&ws_id)), &[])?;
            let mut items = extract_array(&data, "lists");
            if let Some(p) = project.as_deref() {
                let proj_id = resolve_project_id(&api, &ws_id, p)?;
                items.retain(|l| l["project_id"].as_str() == Some(proj_id.as_str()));
            }
            let payload = json!({ "lists": items });
            emit_result(ctx, out, payload, |d| {
                let arr = d["lists"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                render_generic_table(
                    arr,
                    "No lists found.",
                    &[("ID", "short_id"), ("PROJECT_ID", "project_id"), ("NAME", "name")],
                )
            })
        }
        ListCmd::Create {
            name,
            workspace,
            project,
            group_id,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = json!({ "name": name });
            if let Some(p) = project.as_deref() {
                body["project_id"] = json!(resolve_project_id(&api, &ws_id, p)?);
            }
            if let Some(g) = group_id {
                body["list_group_id"] = json!(g);
            }
            let path = format!("/workspaces/{}/lists", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ListCmd::Edit {
            list_ref,
            workspace,
            name,
            project,
            standalone,
            position,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let list_id = resolve_list_id(&api, &ws_id, &list_ref)?;
            let mut body = Map::new();
            if let Some(n) = name {
                body.insert("name".to_owned(), json!(n));
            }
            if standalone {
                body.insert("project_id".to_owned(), Value::Null);
            } else if let Some(p) = project.as_deref() {
                body.insert("project_id".to_owned(), json!(resolve_project_id(&api, &ws_id, p)?));
            }
            if let Some(pos) = position {
                body.insert("position".to_owned(), json!(pos));
            }
            let payload = Value::Object(body);
            let path = format!("/workspaces/{}/lists/{}", seg(&ws_id), seg(&list_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ListCmd::Delete {
            list_ref,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let list_id = resolve_list_id(&api, &ws_id, &list_ref)?;
            let path = format!("/workspaces/{}/lists/{}", seg(&ws_id), seg(&list_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete list {}", short_id(&list_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true, "list_id": list_id }), |_| "List deleted.\n".to_owned())
        }
        ListCmd::Groups { workspace } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/list-groups", seg(&ws_id)), &[])?;
            let items = extract_array(&data, "list_groups");
            emit_result(ctx, out, data, |_| {
                render_generic_table(&items, "No list groups.", &[("ID", "short_id"), ("NAME", "name")])
            })
        }
        ListCmd::CreateGroup {
            name,
            workspace,
            project,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = json!({ "name": name });
            if let Some(p) = project.as_deref() {
                body["project_id"] = json!(resolve_project_id(&api, &ws_id, p)?);
            }
            let path = format!("/workspaces/{}/list-groups", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ListCmd::EditGroup {
            group_id,
            workspace,
            name,
            position,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = Map::new();
            if let Some(n) = name {
                body.insert("name".to_owned(), json!(n));
            }
            if let Some(pos) = position {
                body.insert("position".to_owned(), json!(pos));
            }
            let payload = Value::Object(body);
            let path = format!("/workspaces/{}/list-groups/{}", seg(&ws_id), seg(&group_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ListCmd::DeleteGroup {
            group_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let path = format!("/workspaces/{}/list-groups/{}", seg(&ws_id), seg(&group_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete list group {}", short_id(&group_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true }), |_| "List group deleted.\n".to_owned())
        }
    }
}

// ---------------------------------------------------------------------------
// Tags & Workflow Flags
// ---------------------------------------------------------------------------

pub fn handle_tag<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: TagCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        TagCmd::List { workspace } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/tags", seg(&ws_id)), &[])?;
            let items = extract_array(&data, "tags");
            emit_result(ctx, out, data, |_| {
                render_generic_table(&items, "No tags.", &[("ID", "short_id"), ("NAME", "name")])
            })
        }
        TagCmd::Create { name, workspace } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let body = json!({ "name": name });
            let path = format!("/workspaces/{}/tags", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        TagCmd::Delete { tag_ref, workspace } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let tags = api.list_tags(&ws_id)?;
            let tag_id = resolve_named_entity("tag", &tag_ref, &tags, "name")?;
            let path = format!("/workspaces/{}/tags/{}", seg(&ws_id), seg(&tag_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete tag {}", short_id(&tag_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true }), |_| "Tag deleted.\n".to_owned())
        }
        TagCmd::Attach {
            task_ref,
            tag_name_or_id,
        } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let body = if let Some(uuid) = parse_uuid(&tag_name_or_id) {
                json!({ "tag_id": uuid })
            } else {
                json!({ "name": tag_name_or_id })
            };
            let path = format!("/tasks/{}/tags", seg(&task_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        TagCmd::Detach { task_ref, tag_id } => {
            let task_id = resolve_task_id(&api, &task_ref, None)?;
            let path = format!("/tasks/{}/tags/{}", seg(&task_id), seg(&tag_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "detached": true }), |_| "Tag detached.\n".to_owned())
        }
    }
}

pub fn handle_flag<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: FlagCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        FlagCmd::List { workspace } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/workflow-flags", seg(&ws_id)), &[])?;
            let items = extract_array(&data, "workflow_flags");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No workflow flags.",
                    &[("ID", "short_id"), ("STATUS", "bound_status"), ("NAME", "name")],
                )
            })
        }
        FlagCmd::Create {
            name,
            workspace,
            bound_status,
            position,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = json!({ "name": name });
            if let Some(s) = bound_status {
                body["bound_status"] = json!(s);
            }
            if let Some(p) = position {
                body["position"] = json!(p);
            }
            let path = format!("/workspaces/{}/workflow-flags", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        FlagCmd::Edit {
            flag_id,
            workspace,
            name,
            bound_status,
            position,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = Map::new();
            if let Some(n) = name {
                body.insert("name".to_owned(), json!(n));
            }
            if let Some(s) = bound_status {
                body.insert("bound_status".to_owned(), json!(s));
            }
            if let Some(p) = position {
                body.insert("position".to_owned(), json!(p));
            }
            let payload = Value::Object(body);
            let path = format!("/workspaces/{}/workflow-flags/{}", seg(&ws_id), seg(&flag_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        FlagCmd::Delete { flag_id, workspace } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let path = format!("/workspaces/{}/workflow-flags/{}", seg(&ws_id), seg(&flag_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete workflow flag {}", short_id(&flag_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true }), |_| "Workflow flag deleted.\n".to_owned())
        }
    }
}

// ---------------------------------------------------------------------------
// Roles & Goals
// ---------------------------------------------------------------------------

pub fn handle_role<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: RoleCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        RoleCmd::List => {
            let data = api.get("/roles", &[])?;
            let items = extract_array(&data, "roles");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No roles found.",
                    &[("ID", "short_id"), ("NAME", "name"), ("DESCRIPTION", "description")],
                )
            })
        }
        RoleCmd::Create { name, description } => {
            let mut body = json!({ "name": name });
            if let Some(d) = description {
                body["description"] = json!(d);
            }
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": "/roles", "body": body }), render_pretty_json);
            }
            let res = api.post("/roles", Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        RoleCmd::Edit {
            role_ref,
            name,
            description,
        } => {
            let role_id = resolve_role_id(&api, &role_ref)?;
            let mut body = Map::new();
            if let Some(n) = name {
                body.insert("name".to_owned(), json!(n));
            }
            if let Some(d) = description {
                body.insert("description".to_owned(), json!(d));
            }
            let payload = Value::Object(body);
            let path = format!("/roles/{}", seg(&role_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        RoleCmd::Delete { role_ref } => {
            let role_id = resolve_role_id(&api, &role_ref)?;
            let path = format!("/roles/{}", seg(&role_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete role {}", short_id(&role_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true, "role_id": role_id }), |_| "Role deleted.\n".to_owned())
        }
        RoleCmd::Bindings => {
            let data = api.get("/roles/bindings", &[])?;
            let items = extract_array(&data, "bindings");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No role bindings.",
                    &[("ROLE_ID", "user_role_id"), ("TARGET_TYPE", "target_type"), ("TARGET_ID", "target_id")],
                )
            })
        }
        RoleCmd::Bind {
            role_ref,
            target_type,
            target_id,
        } => {
            let role_id = resolve_role_id(&api, &role_ref)?;
            let resolved_target = resolve_binding_target(ctx, &api, &target_type, &target_id)?;
            let body = json!({
                "user_role_id": role_id,
                "target_type": target_type,
                "target_id": resolved_target,
            });
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": "/roles/bindings", "body": body }), render_pretty_json);
            }
            let res = api.put("/roles/bindings", &body)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        RoleCmd::Unbind {
            target_type,
            target_id,
        } => {
            let resolved_target = resolve_binding_target(ctx, &api, &target_type, &target_id)?;
            let path = format!("/roles/bindings/{}/{}", seg(&target_type), seg(&resolved_target));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "unbound": true }), |_| "Role binding removed.\n".to_owned())
        }
        RoleCmd::Plan {
            horizon,
            horizon_key,
        } => {
            let mut q = Vec::new();
            if let Some(h) = horizon {
                q.push(("horizon", h));
            }
            if let Some(hk) = horizon_key {
                q.push(("horizon_key", hk));
            }
            let data = api.get("/planning/by-role", &q)?;
            emit_result(ctx, out, data, render_pretty_json)
        }
    }
}

pub fn handle_goal<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: GoalCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        GoalCmd::List {
            workspace,
            horizon,
            horizon_key,
        } => {
            let mut q = Vec::new();
            if let Some(w) = workspace.as_deref()
                && !w.eq_ignore_ascii_case("all")
            {
                q.push(("workspace_id", resolve_workspace_id(ctx, &api, Some(w), false)?));
            }
            if let Some(h) = horizon {
                q.push(("horizon", h));
            }
            if let Some(hk) = horizon_key {
                q.push(("horizon_key", hk));
            }
            let data = api.get("/goals", &q)?;
            let items = extract_array(&data, "goals");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No goals found.",
                    &[("ID", "short_id"), ("STATUS", "status"), ("HORIZON", "horizon"), ("TITLE", "title")],
                )
            })
        }
        GoalCmd::View { goal_ref } => {
            let goal_id = resolve_goal_id(&api, &goal_ref)?;
            let data = api.get(&format!("/goals/{}", seg(&goal_id)), &[])?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        GoalCmd::Create {
            title,
            workspace,
            description,
            horizon,
            horizon_key,
            status,
            role,
        } => {
            let mut body = json!({ "title": title });
            if let Some(w) = workspace.as_deref() {
                body["workspace_id"] = json!(resolve_workspace_id(ctx, &api, Some(w), false)?);
            }
            if let Some(d) = description {
                body["description"] = json!(d);
            }
            if let Some(h) = horizon {
                body["horizon"] = json!(h);
            }
            if let Some(hk) = horizon_key {
                body["horizon_key"] = json!(hk);
            }
            if let Some(s) = status {
                body["status"] = json!(s);
            }
            if let Some(r) = role.as_deref() {
                body["user_role_id"] = json!(resolve_role_id(&api, r)?);
            }
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": "/goals", "body": body }), render_pretty_json);
            }
            let res = api.post("/goals", Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        GoalCmd::Edit {
            goal_ref,
            title,
            description,
            status,
            progress,
        } => {
            let goal_id = resolve_goal_id(&api, &goal_ref)?;
            let mut body = Map::new();
            if let Some(t) = title {
                body.insert("title".to_owned(), json!(t));
            }
            if let Some(d) = description {
                body.insert("description".to_owned(), json!(d));
            }
            if let Some(s) = status {
                body.insert("status".to_owned(), json!(s));
            }
            if let Some(p) = progress {
                body.insert("progress_percent".to_owned(), json!(p));
            }
            let payload = Value::Object(body);
            let path = format!("/goals/{}", seg(&goal_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        GoalCmd::Delete { goal_ref } => {
            let goal_id = resolve_goal_id(&api, &goal_ref)?;
            let path = format!("/goals/{}", seg(&goal_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete goal {}", short_id(&goal_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true, "goal_id": goal_id }), |_| "Goal deleted.\n".to_owned())
        }
        GoalCmd::Links { goal_ref } => {
            let goal_id = resolve_goal_id(&api, &goal_ref)?;
            let data = api.get(&format!("/goals/{}/links", seg(&goal_id)), &[])?;
            let items = extract_array(&data, "links");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No goal links.",
                    &[("TARGET_TYPE", "target_type"), ("TARGET_ID", "target_id")],
                )
            })
        }
        GoalCmd::Link {
            goal_ref,
            target_type,
            target_id,
        } => {
            let goal_id = resolve_goal_id(&api, &goal_ref)?;
            let resolved_target = resolve_binding_target(ctx, &api, &target_type, &target_id)?;
            let body = json!({ "target_type": target_type, "target_id": resolved_target });
            let path = format!("/goals/{}/links", seg(&goal_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        GoalCmd::Unlink {
            goal_ref,
            target_type,
            target_id,
        } => {
            let goal_id = resolve_goal_id(&api, &goal_ref)?;
            let resolved_target = resolve_binding_target(ctx, &api, &target_type, &target_id)?;
            let path = format!(
                "/goals/{}/links/{}/{}",
                seg(&goal_id),
                seg(&target_type),
                seg(&resolved_target)
            );
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "unlinked": true }), |_| "Goal link removed.\n".to_owned())
        }
    }
}

// ---------------------------------------------------------------------------
// AI Drafts
// ---------------------------------------------------------------------------

pub fn handle_draft<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: DraftCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        DraftCmd::List { status } => {
            let mut q = Vec::new();
            if let Some(s) = status {
                q.push(("status", s));
            }
            let data = api.get("/drafts", &q)?;
            let items = extract_array(&data, "drafts");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No AI drafts found.",
                    &[("ID", "short_id"), ("STATUS", "status"), ("SOURCE", "source_app"), ("CREATED", "created_at")],
                )
            })
        }
        DraftCmd::View { draft_id } => {
            let data = api.get(&format!("/drafts/{}", seg(&draft_id)), &[])?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        DraftCmd::Catalog => {
            let data = api.get("/drafts/catalog", &[])?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        DraftCmd::Apply {
            draft_id,
            workspace,
            list,
            items,
        } => {
            let mut body = Map::new();
            if let Some(w) = workspace.as_deref() {
                let ws_id = resolve_workspace_id(ctx, &api, Some(w), false)?;
                body.insert("workspace_id".to_owned(), json!(ws_id));
                if let Some(l) = list.as_deref() {
                    body.insert("list_id".to_owned(), json!(resolve_list_id(&api, &ws_id, l)?));
                }
            }
            if let Some(raw_items) = items {
                let indices: Result<Vec<usize>, _> = raw_items
                    .split(',')
                    .map(|p| p.trim().parse::<usize>())
                    .collect();
                let indices = indices.map_err(|_| {
                    CliError::usage("invalid_items", "--items must be comma-separated 0-based integers.")
                })?;
                body.insert("selected_indices".to_owned(), json!(indices));
            }
            let payload = if body.is_empty() {
                None
            } else {
                Some(Value::Object(body))
            };
            let path = format!("/drafts/{}/apply", seg(&draft_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.post(&path, payload.as_ref())?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        DraftCmd::Discard { draft_id } => {
            let path = format!("/drafts/{}/discard", seg(&draft_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            let res = api.post(&path, None)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
    }
}

// ---------------------------------------------------------------------------
// Cycles, Milestones, Saved Views, Webhooks, Workspace Agents
// ---------------------------------------------------------------------------

pub fn handle_cycle<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: CycleCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        CycleCmd::List {
            workspace,
            project,
            state,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut q = Vec::new();
            if let Some(p) = project.as_deref() {
                q.push(("project_id", resolve_project_id(&api, &ws_id, p)?));
            }
            if let Some(s) = state {
                q.push(("state", s));
            }
            let data = api.get(&format!("/workspaces/{}/cycles", seg(&ws_id)), &q)?;
            let items = extract_array(&data, "cycles");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No cycles found.",
                    &[("ID", "short_id"), ("STATE", "state"), ("START", "start_date"), ("END", "end_date"), ("NAME", "name")],
                )
            })
        }
        CycleCmd::View {
            cycle_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/cycles/{}", seg(&ws_id), seg(&cycle_id)), &[])?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        CycleCmd::Create {
            name,
            start_date,
            end_date,
            workspace,
            project,
            description,
            state,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = json!({ "name": name, "start_date": start_date, "end_date": end_date });
            if let Some(p) = project.as_deref() {
                body["project_id"] = json!(resolve_project_id(&api, &ws_id, p)?);
            }
            if let Some(d) = description {
                body["description"] = json!(d);
            }
            if let Some(s) = state {
                body["state"] = json!(s);
            }
            let path = format!("/workspaces/{}/cycles", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        CycleCmd::Edit {
            cycle_id,
            workspace,
            name,
            start_date,
            end_date,
            state,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = Map::new();
            if let Some(v) = name {
                body.insert("name".to_owned(), json!(v));
            }
            if let Some(v) = start_date {
                body.insert("start_date".to_owned(), json!(v));
            }
            if let Some(v) = end_date {
                body.insert("end_date".to_owned(), json!(v));
            }
            if let Some(v) = state {
                body.insert("state".to_owned(), json!(v));
            }
            let payload = Value::Object(body);
            let path = format!("/workspaces/{}/cycles/{}", seg(&ws_id), seg(&cycle_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        CycleCmd::Delete {
            cycle_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let path = format!("/workspaces/{}/cycles/{}", seg(&ws_id), seg(&cycle_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete cycle {}", short_id(&cycle_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true }), |_| "Cycle deleted.\n".to_owned())
        }
        CycleCmd::Tasks {
            cycle_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/cycles/{}/tasks", seg(&ws_id), seg(&cycle_id)), &[])?;
            let items = extract_array(&data, "tasks");
            emit_result(ctx, out, data, |_| render_tasks_table(&items, None))
        }
        CycleCmd::Assign {
            cycle_id,
            task_refs,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut ids = Vec::new();
            for r in &task_refs {
                ids.push(resolve_task_id(&api, r, Some(&ws_id))?);
            }
            let body = json!({ "task_ids": ids });
            let path = format!("/workspaces/{}/cycles/{}/tasks", seg(&ws_id), seg(&cycle_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        CycleCmd::Unassign {
            cycle_id,
            task_ref,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let tid = resolve_task_id(&api, &task_ref, Some(&ws_id))?;
            let path = format!("/workspaces/{}/cycles/{}/tasks/{}", seg(&ws_id), seg(&cycle_id), seg(&tid));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "unassigned": true }), |_| "Task removed from cycle.\n".to_owned())
        }
    }
}

pub fn handle_milestone<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: MilestoneCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        MilestoneCmd::List {
            workspace,
            project,
            state,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut q = Vec::new();
            if let Some(p) = project.as_deref() {
                q.push(("project_id", resolve_project_id(&api, &ws_id, p)?));
            }
            if let Some(s) = state {
                q.push(("state", s));
            }
            let data = api.get(&format!("/workspaces/{}/milestones", seg(&ws_id)), &q)?;
            let items = extract_array(&data, "milestones");
            emit_result(ctx, out, data, |_| {
                render_generic_table(
                    &items,
                    "No milestones found.",
                    &[("ID", "short_id"), ("STATE", "state"), ("TARGET", "target_date"), ("NAME", "name")],
                )
            })
        }
        MilestoneCmd::View {
            milestone_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/milestones/{}", seg(&ws_id), seg(&milestone_id)), &[])?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        MilestoneCmd::Create {
            name,
            target_date,
            workspace,
            project,
            description,
            state,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = json!({ "name": name, "target_date": target_date });
            if let Some(p) = project.as_deref() {
                body["project_id"] = json!(resolve_project_id(&api, &ws_id, p)?);
            }
            if let Some(d) = description {
                body["description"] = json!(d);
            }
            if let Some(s) = state {
                body["state"] = json!(s);
            }
            let path = format!("/workspaces/{}/milestones", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        MilestoneCmd::Edit {
            milestone_id,
            workspace,
            name,
            target_date,
            state,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = Map::new();
            if let Some(v) = name {
                body.insert("name".to_owned(), json!(v));
            }
            if let Some(v) = target_date {
                body.insert("target_date".to_owned(), json!(v));
            }
            if let Some(v) = state {
                body.insert("state".to_owned(), json!(v));
            }
            let payload = Value::Object(body);
            let path = format!("/workspaces/{}/milestones/{}", seg(&ws_id), seg(&milestone_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        MilestoneCmd::Delete {
            milestone_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let path = format!("/workspaces/{}/milestones/{}", seg(&ws_id), seg(&milestone_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete milestone {}", short_id(&milestone_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true }), |_| "Milestone deleted.\n".to_owned())
        }
        MilestoneCmd::Tasks {
            milestone_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/milestones/{}/tasks", seg(&ws_id), seg(&milestone_id)), &[])?;
            let items = extract_array(&data, "tasks");
            emit_result(ctx, out, data, |_| render_tasks_table(&items, None))
        }
        MilestoneCmd::Assign {
            milestone_id,
            task_refs,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut ids = Vec::new();
            for r in &task_refs {
                ids.push(resolve_task_id(&api, r, Some(&ws_id))?);
            }
            let body = json!({ "task_ids": ids });
            let path = format!("/workspaces/{}/milestones/{}/tasks", seg(&ws_id), seg(&milestone_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        MilestoneCmd::Unassign {
            milestone_id,
            task_ref,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let tid = resolve_task_id(&api, &task_ref, Some(&ws_id))?;
            let path = format!("/workspaces/{}/milestones/{}/tasks/{}", seg(&ws_id), seg(&milestone_id), seg(&tid));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "unassigned": true }), |_| "Task removed from milestone.\n".to_owned())
        }
    }
}

pub fn handle_view<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: ViewCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        ViewCmd::List { workspace, project } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut q = Vec::new();
            if let Some(p) = project.as_deref() {
                q.push(("project_id", resolve_project_id(&api, &ws_id, p)?));
            }
            let data = api.get(&format!("/workspaces/{}/views", seg(&ws_id)), &q)?;
            let items = extract_array(&data, "views");
            emit_result(ctx, out, data, |_| {
                render_generic_table(&items, "No saved views.", &[("ID", "short_id"), ("TYPE", "view_type"), ("NAME", "name")])
            })
        }
        ViewCmd::View { view_id, workspace } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/views/{}", seg(&ws_id), seg(&view_id)), &[])?;
            emit_result(ctx, out, data, render_pretty_json)
        }
        ViewCmd::Create {
            name,
            view_type,
            spec_json,
            workspace,
            project,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let spec: Value = serde_json::from_str(&spec_json)
                .map_err(|e| CliError::usage("invalid_spec_json", format!("Invalid JSON: {e}")))?;
            let mut body = json!({ "name": name, "view_type": view_type, "spec": spec });
            if let Some(p) = project.as_deref() {
                body["project_id"] = json!(resolve_project_id(&api, &ws_id, p)?);
            }
            let path = format!("/workspaces/{}/views", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        ViewCmd::Delete { view_id, workspace } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let path = format!("/workspaces/{}/views/{}", seg(&ws_id), seg(&view_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete view {}", short_id(&view_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true }), |_| "Saved view deleted.\n".to_owned())
        }
        ViewCmd::Run {
            view_id,
            workspace,
            limit,
            cursor,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut q = Vec::new();
            if let Some(l) = limit {
                q.push(("limit", l.to_string()));
            }
            if let Some(c) = cursor {
                q.push(("cursor", c));
            }
            let data = api.get(&format!("/workspaces/{}/views/{}/execute", seg(&ws_id), seg(&view_id)), &q)?;
            emit_result(ctx, out, data, render_pretty_json)
        }
    }
}

pub fn handle_webhook<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: WebhookCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        WebhookCmd::List { workspace } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/webhooks", seg(&ws_id)), &[])?;
            let items = extract_array(&data, "webhooks");
            emit_result(ctx, out, data, |_| {
                render_generic_table(&items, "No webhooks.", &[("ID", "short_id"), ("ACTIVE", "is_active"), ("NAME", "name"), ("URL", "url")])
            })
        }
        WebhookCmd::Create {
            name,
            url,
            events,
            workspace,
            signing_secret,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let ev: Vec<String> = events
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            let mut body = json!({ "name": name, "url": url, "events": ev, "is_active": true });
            if let Some(s) = signing_secret {
                body["signing_secret"] = json!(s);
            }
            let path = format!("/workspaces/{}/webhooks", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        WebhookCmd::Edit {
            webhook_id,
            workspace,
            name,
            url,
            active,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = Map::new();
            if let Some(v) = name {
                body.insert("name".to_owned(), json!(v));
            }
            if let Some(v) = url {
                body.insert("url".to_owned(), json!(v));
            }
            if let Some(v) = active {
                body.insert("is_active".to_owned(), json!(v));
            }
            let payload = Value::Object(body);
            let path = format!("/workspaces/{}/webhooks/{}", seg(&ws_id), seg(&webhook_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": payload }), render_pretty_json);
            }
            let res = api.patch(&path, &payload)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        WebhookCmd::Delete {
            webhook_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let path = format!("/workspaces/{}/webhooks/{}", seg(&ws_id), seg(&webhook_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("delete webhook {}", short_id(&webhook_id)))?;
            let _ = api.delete(&path)?;
            emit_result(ctx, out, json!({ "deleted": true }), |_| "Webhook deleted.\n".to_owned())
        }
        WebhookCmd::Deliveries {
            webhook_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/webhooks/{}/deliveries", seg(&ws_id), seg(&webhook_id)), &[])?;
            emit_result(ctx, out, data, render_pretty_json)
        }
    }
}

pub fn handle_agent<W: Write>(
    ctx: &RuntimeContext<'_>,
    cmd: AgentCmd,
    out: &mut W,
) -> Result<(), CliError> {
    let session = ctx.require_session()?;
    let api = TasksApiClient::new(ctx.gateway, Some(&session));
    match cmd {
        AgentCmd::List { workspace } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let data = api.get(&format!("/workspaces/{}/agents", seg(&ws_id)), &[])?;
            let items = extract_array(&data, "agents");
            emit_result(ctx, out, data, |_| {
                render_generic_table(&items, "No workspace agents.", &[("AGENT_ID", "agent_id"), ("ROLE", "member_role"), ("NAME", "name")])
            })
        }
        AgentCmd::Register {
            name,
            role,
            workspace,
            agent_id,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let mut body = json!({ "name": name, "member_role": role });
            if let Some(id) = agent_id {
                body["agent_id"] = json!(id);
            }
            let path = format!("/workspaces/{}/agents", seg(&ws_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path, "body": body }), render_pretty_json);
            }
            let res = api.post(&path, Some(&body))?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        AgentCmd::Rotate {
            agent_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let path = format!("/workspaces/{}/agents/{}/rotate", seg(&ws_id), seg(&agent_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            let res = api.post(&path, None)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
        AgentCmd::Revoke {
            agent_id,
            workspace,
        } => {
            let ws_id = resolve_workspace_id(ctx, &api, workspace.as_deref(), true)?;
            let path = format!("/workspaces/{}/agents/{}/revoke", seg(&ws_id), seg(&agent_id));
            if ctx.dry_run {
                return emit_result(ctx, out, json!({ "dry_run": true, "path": path }), render_pretty_json);
            }
            ctx.require_yes_or_confirm(&format!("revoke agent {agent_id}"))?;
            let res = api.post(&path, None)?;
            emit_result(ctx, out, res, render_pretty_json)
        }
    }
}

fn resolve_binding_target(
    ctx: &RuntimeContext<'_>,
    api: &TasksApiClient<'_>,
    target_type: &str,
    raw: &str,
) -> Result<String, CliError> {
    if let Some(uuid) = parse_uuid(raw) {
        return Ok(uuid);
    }
    match target_type {
        "workspace" => resolve_workspace_id(ctx, api, Some(raw), false),
        "task" => resolve_task_id(api, raw, None),
        "project" => {
            let ws_id = resolve_workspace_id(ctx, api, None, true)?;
            resolve_project_id(api, &ws_id, raw)
        }
        "list" => {
            let ws_id = resolve_workspace_id(ctx, api, None, true)?;
            resolve_list_id(api, &ws_id, raw)
        }
        _ => Ok(raw.to_owned()),
    }
}
