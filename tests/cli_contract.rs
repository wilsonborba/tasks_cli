use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use serde_json::{Value, json};
use tasks_cli::{
    core::{error::ExitCode, output::OutputFormat},
    dal::remote::{gateway::GatewayClient, login_context},
    domain::{
        models::auth::{AuthFailure, Handoff, Session},
        services::auth::{AuthService, SessionStore},
    },
    presentation::cli::{RuntimeContext, run_with_context},
};

struct MemoryStore(Mutex<Option<Session>>);

impl MemoryStore {
    fn signed_in() -> Self {
        Self(Mutex::new(Some(Session {
            session_id: "11111111-2222-4333-8444-555555555555".to_owned(),
            csrf_token: "csrf-test-token-123".to_owned(),
        })))
    }
    fn empty() -> Self {
        Self(Mutex::new(None))
    }
}

impl SessionStore for MemoryStore {
    fn read(&self) -> Result<Option<Session>, AuthFailure> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .as_ref()
            .map(Session::clone_credentials))
    }
    fn write(&self, session: &Session) -> Result<(), AuthFailure> {
        *self.0.lock().unwrap() = Some(session.clone_credentials());
        Ok(())
    }
    fn delete(&self) -> Result<(), AuthFailure> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct RecordedReq {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

type Handler = Box<dyn Fn(&RecordedReq) -> (u16, String, Vec<u8>) + Send + Sync>;
type MockGatewayHandle = (String, Arc<Mutex<Vec<RecordedReq>>>, Arc<Mutex<bool>>);

fn start_mock_gateway(handler: Handler) -> MockGatewayHandle {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(Mutex::new(false));
    let rec_clone = recorded.clone();
    let stop_clone = stop.clone();

    thread::spawn(move || {
        while !*stop_clone.lock().unwrap() {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                    if let Some(req) = read_http_request(&mut stream) {
                        let (status, ctype, resp_body) = handler(&req);
                        rec_clone.lock().unwrap().push(req);
                        let status_text = match status {
                            200 => "OK",
                            201 => "Created",
                            204 => "No Content",
                            400 => "Bad Request",
                            401 => "Unauthorized",
                            403 => "Forbidden",
                            404 => "Not Found",
                            409 => "Conflict",
                            422 => "Unprocessable Entity",
                            _ => "Error",
                        };
                        let header = format!(
                            "HTTP/1.1 {status} {status_text}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            resp_body.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(&resp_body);
                        let _ = stream.flush();
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    (format!("http://127.0.0.1:{}", addr.port()), recorded, stop)
}

fn read_http_request(stream: &mut impl Read) -> Option<RecordedReq> {
    let mut raw = Vec::new();
    let mut byte = [0u8; 1];
    while !raw.ends_with(b"\r\n\r\n") {
        if stream.read_exact(&mut byte).is_err() {
            return None;
        }
        raw.push(byte[0]);
        if raw.len() > 131_072 {
            return None;
        }
    }
    let header_str = String::from_utf8_lossy(&raw).into_owned();
    let mut lines = header_str.lines();
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let mut headers = HashMap::new();
    let mut content_len = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_owned();
            if key == "content-length" {
                content_len = val.parse().unwrap_or(0);
            }
            headers.insert(key, val);
        }
    }
    let mut body_bytes = vec![0u8; content_len];
    if content_len > 0 {
        stream.read_exact(&mut body_bytes).ok()?;
    }
    Some(RecordedReq {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body_bytes).into_owned(),
    })
}

fn json_resp(status: u16, v: Value) -> (u16, String, Vec<u8>) {
    (status, "application/json".to_owned(), v.to_string().into_bytes())
}

#[test]
fn native_handoff_exchange_and_logout_contract() {
    let (base, recorded, stop) = start_mock_gateway(Box::new(|req| {
        if req.path == "/apps/api/v1/exchange" && req.method == "POST" {
            let body: Value = serde_json::from_str(&req.body).unwrap();
            assert_eq!(body["app"], "tasks");
            if body.get("cancel") == Some(&json!(true)) {
                return json_resp(200, json!({ "data": { "status": "cancelled" } }));
            }
            return json_resp(
                200,
                json!({
                    "data": {
                        "session_id": "aaaa1111-bbbb-4ccc-8ddd-eeee22223333",
                        "csrf_token": "csrf-handoff-ok",
                        "expires_in": 86400,
                        "location": { "city": "Bangkok", "country": "Thailand" }
                    }
                }),
            );
        }
        if req.path == "/user/sync/v1/log-out" && req.method == "POST" {
            assert_eq!(
                req.headers.get("x-csrf-token").map(String::as_str),
                Some("csrf-handoff-ok")
            );
            return json_resp(200, json!({ "message": "Logged out", "data": null }));
        }
        json_resp(404, json!({ "detail": "not found" }))
    }));

    let gateway = GatewayClient::with_loopback_for_test(&base).unwrap();
    let store = MemoryStore::empty();
    let mut service = AuthService::new(gateway, store);
    let handoff = service.start().unwrap();
    let url = login_context::browser_url(handoff).unwrap();
    assert!(url.starts_with("https://auth.asodya.com/login?app_context="));
    assert_eq!(handoff.match_code.len(), 4);

    let signed = service.finish().unwrap();
    assert!(signed.persisted);
    assert_eq!(signed.location_message, "Logged in from Bangkok, Thailand");

    service.logout().unwrap();
    assert!(service.restore().unwrap().is_none());

    // Verify cancel path too
    let h2 = Handoff::from_bytes([1; 32], [2; 32]);
    service.pending = Some(h2);
    service.cancel().unwrap();

    *stop.lock().unwrap() = true;
    assert_eq!(recorded.lock().unwrap().len(), 3);
}

#[test]
fn tasks_filters_smart_refs_dry_run_conflict_exit5_batch_and_csrf() {
    const WS_ID: &str = "10000000-0000-4000-8000-000000000001";
    const PROJ_ID: &str = "20000000-0000-4000-8000-000000000002";
    const LIST_ID: &str = "30000000-0000-4000-8000-000000000003";
    const ROLE_ID: &str = "40000000-0000-4000-8000-000000000004";
    const GOAL_ID: &str = "50000000-0000-4000-8000-000000000005";
    const T1_ID: &str = "a1111111-0000-4000-8000-000000000011";
    const T2_ID: &str = "b2222222-0000-4000-8000-000000000022";

    let (base, recorded, stop) = start_mock_gateway(Box::new(|req| {
        if req.method != "GET" && req.path.starts_with("/apps/tasks/v1/") {
            assert_eq!(
                req.headers.get("x-csrf-token").map(String::as_str),
                Some("csrf-test-token-123"),
                "Missing CSRF header on {} {}",
                req.method,
                req.path
            );
        }
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/apps/tasks/v1/health") => json_resp(
                200,
                json!({ "data": { "status": "ok", "app_id": "tasks", "version": "1.2.1" } }),
            ),
            ("GET", "/apps/tasks/v1/version") => json_resp(
                200,
                json!({ "data": { "app_id": "tasks", "version": "1.2.1" } }),
            ),
            ("GET", "/apps/tasks/v1/workspaces") => json_resp(
                200,
                json!({
                    "data": {
                        "workspaces": [
                            { "id": WS_ID, "name": "Personal", "slug": "personal", "kind": "personal" }
                        ]
                    }
                }),
            ),
            ("GET", p) if p == format!("/apps/tasks/v1/workspaces/{WS_ID}/projects") => json_resp(
                200,
                json!({
                    "data": {
                        "projects": [
                            { "id": PROJ_ID, "name": "Master Eletronics", "key_prefix": "ME" }
                        ]
                    }
                }),
            ),
            ("GET", p) if p == format!("/apps/tasks/v1/workspaces/{WS_ID}/lists") => json_resp(
                200,
                json!({
                    "data": {
                        "lists": [
                            { "id": LIST_ID, "name": "Thesis", "project_id": PROJ_ID }
                        ]
                    }
                }),
            ),
            ("GET", "/apps/tasks/v1/roles") => json_resp(
                200,
                json!({ "data": { "roles": [ { "id": ROLE_ID, "name": "Researcher" } ] } }),
            ),
            ("GET", "/apps/tasks/v1/roles/bindings") => json_resp(
                200,
                json!({
                    "data": {
                        "bindings": [
                            { "user_role_id": ROLE_ID, "target_type": "project", "target_id": PROJ_ID }
                        ]
                    }
                }),
            ),
            ("GET", "/apps/tasks/v1/goals") => json_resp(
                200,
                json!({ "data": { "goals": [ { "id": GOAL_ID, "title": "Graduate 2027" } ] } }),
            ),
            ("GET", p) if p == format!("/apps/tasks/v1/goals/{GOAL_ID}/links") => json_resp(
                200,
                json!({
                    "data": {
                        "links": [
                            { "target_type": "project", "target_id": PROJ_ID }
                        ]
                    }
                }),
            ),
            ("GET", p) if p.starts_with("/apps/tasks/v1/tasks/search") => json_resp(
                200,
                json!({
                    "data": {
                        "items": [
                            { "id": T1_ID, "task_key": "ME-42", "title": "Write thesis chapter", "workspace_id": WS_ID, "project_id": PROJ_ID, "list_id": LIST_ID, "status": "todo", "priority": 1, "is_important": true, "revision": 3 }
                        ]
                    }
                }),
            ),
            ("GET", p) if p.starts_with("/apps/tasks/v1/tasks") || p.starts_with(&format!("/apps/tasks/v1/workspaces/{WS_ID}/tasks")) => {
                if p.contains(&format!("/tasks/{T1_ID}")) {
                    return json_resp(
                        200,
                        json!({
                            "data": {
                                "task": {
                                    "id": T1_ID, "task_key": "ME-42", "title": "Write thesis chapter",
                                    "workspace_id": WS_ID, "project_id": PROJ_ID, "list_id": LIST_ID,
                                    "status": "todo", "task_kind": "work_item", "priority": 1,
                                    "is_important": true, "revision": 3
                                }
                            }
                        }),
                    );
                }
                json_resp(
                    200,
                    json!({
                        "data": {
                            "items": [
                                {
                                    "id": T1_ID, "task_key": "ME-42", "title": "Write thesis chapter",
                                    "workspace_id": WS_ID, "project_id": PROJ_ID, "list_id": LIST_ID,
                                    "parent_task_id": null, "status": "todo", "priority": 1,
                                    "is_important": true, "due_date": "2026-12-31", "revision": 3
                                },
                                {
                                    "id": T2_ID, "task_key": null, "title": "Subtask references",
                                    "workspace_id": WS_ID, "project_id": PROJ_ID, "list_id": LIST_ID,
                                    "parent_task_id": T1_ID, "status": "completed", "priority": 2,
                                    "is_important": false, "due_date": null, "revision": 1
                                }
                            ],
                            "has_more": false,
                            "next_cursor": null
                        }
                    }),
                )
            }
            ("POST", p) if p == format!("/apps/tasks/v1/workspaces/{WS_ID}/tasks") => {
                let body: Value = serde_json::from_str(&req.body).unwrap();
                json_resp(
                    201,
                    json!({
                        "data": {
                            "task": {
                                "id": "c3333333-0000-4000-8000-000000000033",
                                "title": body["title"],
                                "workspace_id": WS_ID,
                                "project_id": body.get("project_id").cloned().unwrap_or(Value::Null),
                                "status": "todo",
                                "task_kind": "todo",
                                "priority": body.get("priority").cloned().unwrap_or(json!(3)),
                                "is_important": false,
                                "revision": 1
                            }
                        }
                    }),
                )
            }
            ("PATCH", p) if p == format!("/apps/tasks/v1/tasks/{T1_ID}") => {
                let body: Value = serde_json::from_str(&req.body).unwrap();
                if body.get("revision") == Some(&json!(1)) {
                    return json_resp(
                        409,
                        json!({
                            "message": {
                                "code": "revision_conflict",
                                "text": "Task was modified concurrently.",
                                "details": { "submitted_revision": 1, "current_revision": 3 }
                            },
                            "data": null
                        }),
                    );
                }
                json_resp(
                    200,
                    json!({
                        "data": {
                            "task": {
                                "id": T1_ID, "task_key": "ME-42", "title": body.get("title").and_then(Value::as_str).unwrap_or("Write thesis chapter"),
                                "workspace_id": WS_ID, "status": body.get("status").and_then(Value::as_str).unwrap_or("todo"),
                                "task_kind": "work_item", "priority": 1, "is_important": true, "revision": 4
                            }
                        }
                    }),
                )
            }
            ("DELETE", p) if p == format!("/apps/tasks/v1/tasks/{T1_ID}") => {
                json_resp(200, json!({ "data": { "deleted": true } }))
            }
            ("GET", "/apps/tasks/v1/drafts") => json_resp(
                200,
                json!({ "data": { "drafts": [{ "id": "d4444444-0000-4000-8000-000000000044", "status": "pending", "source_app": "annotations", "created_at": "2026-12-30T10:00:00Z" }] } }),
            ),
            _ => json_resp(404, json!({ "message": { "code": "not_found", "text": "Not found" } })),
        }
    }));

    let gateway = GatewayClient::with_loopback_for_test(&base).unwrap();
    let store = MemoryStore::signed_in();
    let ctx = RuntimeContext {
        gateway: &gateway,
        store: &store,
        format: OutputFormat::Json,
        fields: None,
        dry_run: false,
        yes: false,
        no_input: true,
        default_workspace: Some("Personal".to_owned()),
    };

    // 1. Static filter by role + goal + --fields projection (verifies inherited project role & goal match BOTH parent + subtask)
    let mut buf = Vec::new();
    run_with_context(
        &ctx,
        &[
            "tks",
            "ls",
            "--role",
            "Researcher",
            "--goal",
            "Graduate 2027",
            "--fields",
            "id,key,title,status",
            "--json",
        ],
        &mut buf,
    )
    .unwrap();
    let out: Value = serde_json::from_slice(&buf).unwrap();
    assert_eq!(out["ok"], true);
    assert_eq!(out["data"]["items"].as_array().unwrap().len(), 2);
    assert_eq!(out["data"]["items"][0]["task_key"], "ME-42");
    assert!(out["data"]["items"][0].get("workspace_id").is_none());

    // 2. Dry-run create sends ZERO POST /tasks requests
    let before_posts = recorded
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.method == "POST")
        .count();
    let mut buf = Vec::new();
    run_with_context(
        &ctx,
        &[
            "tks",
            "task",
            "create",
            "Draft proposal",
            "--project",
            "Master Eletronics",
            "--priority",
            "2",
            "--dry-run",
            "--json",
        ],
        &mut buf,
    )
    .unwrap();
    let dry: Value = serde_json::from_slice(&buf).unwrap();
    assert_eq!(dry["data"]["dry_run"], true);
    assert_eq!(dry["data"]["body"]["project_id"], PROJ_ID);
    let after_posts = recorded
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.method == "POST")
        .count();
    assert_eq!(before_posts, after_posts);

    // 3. Optimistic revision conflict returns ExitCode::Conflict (5)
    let mut buf = Vec::new();
    let err = run_with_context(
        &ctx,
        &["tks", "task", "edit", "ME-42", "--title", "Updated", "--revision", "1", "--json"],
        &mut buf,
    )
    .unwrap_err();
    assert_eq!(err.exit_code, ExitCode::Conflict);
    assert_eq!(err.code, "revision_conflict");

    // 4. Delete without --yes in non-interactive mode fails fast with ExitCode::Usage (2)
    let mut buf = Vec::new();
    let del_err = run_with_context(&ctx, &["tks", "task", "delete", "ME-42"], &mut buf).unwrap_err();
    assert_eq!(del_err.exit_code, ExitCode::Usage);

    // 5. Delete with --yes succeeds and sends CSRF header
    let mut buf = Vec::new();
    run_with_context(&ctx, &["tks", "task", "delete", "ME-42", "--yes", "--json"], &mut buf).unwrap();
    let del_out: Value = serde_json::from_slice(&buf).unwrap();
    assert_eq!(del_out["data"]["deleted"], true);

    // 6. Batch JSONL creates + completes tasks cleanly
    let tmp = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(
        tmp.path(),
        "{\"op\":\"create\",\"title\":\"Batch 1\",\"project\":\"Master Eletronics\"}\n{\"op\":\"done\",\"task\":\"ME-42\"}\n",
    )
    .unwrap();
    let mut buf = Vec::new();
    run_with_context(
        &ctx,
        &["tks", "task", "batch", tmp.path().to_str().unwrap(), "--json"],
        &mut buf,
    )
    .unwrap();
    let batch_out: Value = serde_json::from_slice(&buf).unwrap();
    assert_eq!(batch_out["data"]["succeeded"], 2);
    assert_eq!(batch_out["data"]["failed"], 0);

    // 7. Draft list works cleanly
    let mut buf = Vec::new();
    run_with_context(&ctx, &["tks", "draft", "list", "--json"], &mut buf).unwrap();
    let draft_out: Value = serde_json::from_slice(&buf).unwrap();
    assert_eq!(draft_out["data"]["drafts"].as_array().unwrap().len(), 1);

    *stop.lock().unwrap() = true;
}
