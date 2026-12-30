//! Complete typed REST client for `tasks_api` v1 exposed exclusively through `api.asodya.com`.

use std::{fs, path::Path};

use reqwest::blocking::multipart;
use serde_json::{Value, json};

use crate::{
    core::{error::CliError, settings},
    dal::remote::gateway::GatewayClient,
    domain::models::auth::Session,
};

pub struct TasksApiClient<'a> {
    gateway: &'a GatewayClient,
    session: Option<&'a Session>,
}

impl<'a> TasksApiClient<'a> {
    pub fn new(gateway: &'a GatewayClient, session: Option<&'a Session>) -> Self {
        Self { gateway, session }
    }

    fn url(&self, path: &str, query: &[(&str, String)]) -> Result<url::Url, CliError> {
        let base = format!(
            "{}{}{}",
            self.gateway.base_url(),
            settings::TASKS_API_PATH,
            path
        );
        let mut parsed = url::Url::parse(&base)
            .map_err(|e| CliError::usage("invalid_url", format!("Invalid request URL: {e}")))?;
        if !query.is_empty() {
            let mut pairs = parsed.query_pairs_mut();
            for (k, v) in query {
                if !v.is_empty() {
                    pairs.append_pair(k, v);
                }
            }
        }
        Ok(parsed)
    }

    fn require_session(&self) -> Result<&Session, CliError> {
        let session = self.session.ok_or_else(|| {
            CliError::auth(
                "not_signed_in",
                "Not signed in. Run `tks login` to sign in via auth.asodya.com.",
            )
        })?;
        if !session.is_valid() {
            return Err(CliError::auth(
                "session_invalid",
                "Stored session is invalid. Run `tks login` again.",
            ));
        }
        Ok(session)
    }

    pub fn request_json(
        &self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
        authenticated: bool,
    ) -> Result<Value, CliError> {
        let target = self.url(path, query)?;
        let mut req = self
            .gateway
            .http()
            .request(method.clone(), target)
            .header("Accept", "application/json");
        if authenticated {
            let session = self.require_session()?;
            req = req.header(
                "Cookie",
                format!("sid={}; csrf={}", session.session_id, session.csrf_token),
            );
            if matches!(
                method,
                reqwest::Method::POST
                    | reqwest::Method::PUT
                    | reqwest::Method::PATCH
                    | reqwest::Method::DELETE
            ) {
                req = req.header("X-CSRF-Token", &session.csrf_token);
            }
        }
        if let Some(payload) = body {
            req = req.json(payload);
        }
        let resp = req.send().map_err(|e| {
            CliError::network(
                "gateway_unreachable",
                format!("Failed to contact api.asodya.com: {e}"),
            )
        })?;
        decode_option2_envelope(resp)
    }

    pub fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value, CliError> {
        self.request_json(reqwest::Method::GET, path, query, None, true)
    }

    pub fn get_public(&self, path: &str, query: &[(&str, String)]) -> Result<Value, CliError> {
        self.request_json(reqwest::Method::GET, path, query, None, false)
    }

    pub fn post(&self, path: &str, body: Option<&Value>) -> Result<Value, CliError> {
        self.request_json(reqwest::Method::POST, path, &[], body, true)
    }

    pub fn put(&self, path: &str, body: &Value) -> Result<Value, CliError> {
        self.request_json(reqwest::Method::PUT, path, &[], Some(body), true)
    }

    pub fn patch(&self, path: &str, body: &Value) -> Result<Value, CliError> {
        self.request_json(reqwest::Method::PATCH, path, &[], Some(body), true)
    }

    pub fn delete(&self, path: &str) -> Result<Value, CliError> {
        self.request_json(reqwest::Method::DELETE, path, &[], None, true)
    }

    /// Upload a file attachment to a task via multipart `POST /tasks/{task_id}/attachments`.
    pub fn upload_attachment(&self, task_id: &str, file_path: &Path) -> Result<Value, CliError> {
        let session = self.require_session()?;
        let bytes = fs::read(file_path).map_err(|e| {
            CliError::usage(
                "file_read_failed",
                format!("Cannot read file '{}': {e}", file_path.display()),
            )
        })?;
        if bytes.is_empty() {
            return Err(CliError::usage(
                "empty_attachment",
                "Cannot upload an empty 0-byte file.",
            ));
        }
        let filename = file_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("attachment")
            .to_owned();
        let part = multipart::Part::bytes(bytes).file_name(filename);
        let form = multipart::Form::new().part("file", part);
        let target = self.url(&format!("/tasks/{}/attachments", seg(task_id)), &[])?;
        let resp = self
            .gateway
            .http()
            .post(target)
            .header(
                "Cookie",
                format!("sid={}; csrf={}", session.session_id, session.csrf_token),
            )
            .header("X-CSRF-Token", &session.csrf_token)
            .header("Accept", "application/json")
            .multipart(form)
            .send()
            .map_err(|e| {
                CliError::network("upload_failed", format!("Failed to upload attachment: {e}"))
            })?;
        decode_option2_envelope(resp)
    }

    /// Download raw bytes of an attachment via `GET /attachments/{attachment_id}`.
    pub fn download_attachment(
        &self,
        attachment_id: &str,
    ) -> Result<(Vec<u8>, Option<String>), CliError> {
        let session = self.require_session()?;
        let target = self.url(&format!("/attachments/{}", seg(attachment_id)), &[])?;
        let resp = self
            .gateway
            .http()
            .get(target)
            .header(
                "Cookie",
                format!("sid={}; csrf={}", session.session_id, session.csrf_token),
            )
            .send()
            .map_err(|e| {
                CliError::network(
                    "download_failed",
                    format!("Failed to download attachment: {e}"),
                )
            })?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(decode_option2_envelope(resp)
                .err()
                .unwrap_or_else(|| CliError::from_api(status, "download_failed", "Download failed.", None)));
        }
        let filename = resp
            .headers()
            .get("content-disposition")
            .and_then(|v| v.to_str().ok())
            .and_then(parse_disposition_filename);
        let bytes = resp
            .bytes()
            .map_err(|e| CliError::network("download_failed", e.to_string()))?
            .to_vec();
        Ok((bytes, filename))
    }

    /// Drain cursor-paginated task lists cleanly (`GET /tasks` or `GET /workspaces/{wid}/tasks`).
    pub fn list_tasks_paginated(
        &self,
        workspace_id: Option<&str>,
        mut base_query: Vec<(&str, String)>,
        drain_all: bool,
        max_items: usize,
    ) -> Result<Vec<Value>, CliError> {
        let path = match workspace_id {
            Some(wid) => format!("/workspaces/{}/tasks", seg(wid)),
            None => "/tasks".to_owned(),
        };
        if !base_query.iter().any(|(k, _)| *k == "limit") {
            let page_limit = if drain_all {
                200
            } else {
                max_items.clamp(1, 200)
            };
            base_query.push(("limit", page_limit.to_string()));
        }

        let mut all_items: Vec<Value> = Vec::new();
        let mut cursor: Option<String> = None;
        let max_pages = if drain_all { 50 } else { 1 };
        for _ in 0..max_pages {
            let mut query = base_query.clone();
            if let Some(c) = &cursor {
                query.push(("cursor", c.clone()));
            }
            let data = self.get(&path, &query)?;
            let page_items = data
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            all_items.extend(page_items);
            if !drain_all && all_items.len() >= max_items {
                all_items.truncate(max_items);
                break;
            }
            let has_more = data
                .get("has_more")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let next_cursor = data
                .get("next_cursor")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            if !has_more || next_cursor.is_none() || all_items.len() >= 10_000 {
                break;
            }
            cursor = next_cursor;
        }
        Ok(all_items)
    }

    pub fn list_workspaces(&self) -> Result<Vec<Value>, CliError> {
        let data = self.get("/workspaces", &[])?;
        Ok(extract_array(&data, "workspaces"))
    }

    pub fn list_projects(&self, workspace_id: &str) -> Result<Vec<Value>, CliError> {
        let data = self.get(&format!("/workspaces/{}/projects", seg(workspace_id)), &[])?;
        Ok(extract_array(&data, "projects"))
    }

    pub fn list_lists(&self, workspace_id: &str) -> Result<Vec<Value>, CliError> {
        let data = self.get(&format!("/workspaces/{}/lists", seg(workspace_id)), &[])?;
        Ok(extract_array(&data, "lists"))
    }

    pub fn list_roles(&self) -> Result<Vec<Value>, CliError> {
        let data = self.get("/roles", &[])?;
        Ok(extract_array(&data, "roles"))
    }

    pub fn list_role_bindings(&self) -> Result<Vec<Value>, CliError> {
        let data = self.get("/roles/bindings", &[])?;
        Ok(extract_array(&data, "bindings"))
    }

    pub fn list_goals(&self, workspace_id: Option<&str>) -> Result<Vec<Value>, CliError> {
        let mut q = Vec::new();
        if let Some(ws) = workspace_id {
            q.push(("workspace_id", ws.to_owned()));
        }
        let data = self.get("/goals", &q)?;
        Ok(extract_array(&data, "goals"))
    }

    pub fn list_goal_links(&self, goal_id: &str) -> Result<Vec<Value>, CliError> {
        let data = self.get(&format!("/goals/{}/links", seg(goal_id)), &[])?;
        Ok(extract_array(&data, "links"))
    }

    pub fn list_tags(&self, workspace_id: &str) -> Result<Vec<Value>, CliError> {
        let data = self.get(&format!("/workspaces/{}/tags", seg(workspace_id)), &[])?;
        Ok(extract_array(&data, "tags"))
    }

    pub fn search_tasks(
        &self,
        query: Option<&str>,
        workspace_id: Option<&str>,
        exclude_task_id: Option<&str>,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<Value, CliError> {
        let mut params = vec![("limit", limit.clamp(1, 200).to_string())];
        if let Some(q) = query.filter(|s| !s.trim().is_empty()) {
            params.push(("q", q.trim().to_owned()));
        }
        if let Some(ws) = workspace_id.filter(|s| !s.trim().is_empty()) {
            params.push(("workspace_id", ws.trim().to_owned()));
        }
        if let Some(ex) = exclude_task_id.filter(|s| !s.trim().is_empty()) {
            params.push(("exclude_task_id", ex.trim().to_owned()));
        }
        if let Some(c) = cursor.filter(|s| !s.trim().is_empty()) {
            params.push(("cursor", c.trim().to_owned()));
        }
        self.get("/tasks/search", &params)
    }

    pub fn health(&self) -> Result<Value, CliError> {
        self.get_public("/health", &[])
    }

    pub fn backend_version(&self) -> Result<Value, CliError> {
        self.get_public("/version", &[])
    }
}

pub fn extract_array(data: &Value, field: &str) -> Vec<Value> {
    data.get(field)
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| data.as_array().cloned())
        .unwrap_or_default()
}

pub fn seg(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

fn decode_option2_envelope(resp: reqwest::blocking::Response) -> Result<Value, CliError> {
    let status = resp.status().as_u16();
    let text = resp
        .text()
        .map_err(|e| CliError::network("response_read_failed", e.to_string()))?;
    if text.trim().is_empty() {
        if (200..300).contains(&status) {
            return Ok(json!({}));
        }
        return Err(CliError::from_api(
            status,
            "empty_error_response",
            format!("Gateway returned HTTP {status}."),
            None,
        ));
    }
    let parsed: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
    if (200..300).contains(&status) {
        return Ok(parsed.get("data").cloned().unwrap_or(parsed));
    }
    let code = parsed
        .pointer("/message/code")
        .and_then(Value::as_str)
        .or_else(|| parsed.pointer("/data/code").and_then(Value::as_str))
        .unwrap_or(match status {
            401 => "unauthorized",
            403 => "forbidden",
            404 => "not_found",
            409 => "conflict",
            422 => "validation_error",
            _ => "api_error",
        });
    let message = parsed
        .pointer("/message/text")
        .and_then(Value::as_str)
        .or_else(|| parsed.get("detail").and_then(Value::as_str))
        .or_else(|| parsed.get("message").and_then(Value::as_str))
        .unwrap_or("Request failed.");
    let details = parsed
        .pointer("/message/details")
        .cloned()
        .or_else(|| parsed.get("data").filter(|d| !d.is_null()).cloned());
    Err(CliError::from_api(status, code, message, details))
}

fn parse_disposition_filename(header: &str) -> Option<String> {
    for part in header.split(';') {
        let trimmed = part.trim();
        if let Some(rest) = trimmed.strip_prefix("filename=") {
            let clean = rest.trim().trim_matches('"').trim_matches('\'');
            if !clean.is_empty() {
                return Some(clean.to_owned());
            }
        }
    }
    None
}
