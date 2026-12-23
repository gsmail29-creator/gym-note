//! Integration tests for the gym-note API.
//!
//! Each test spins up the real axum router (built by gym_note::create_app)
//! on 127.0.0.1:0 against its own isolated SQLite database in a temp
//! directory, so the project's gym-note.db is never touched. Requests go
//! over real TCP sockets using a tiny HTTP/1.1 client, so no extra crates
//! are needed.

use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TestServer {
    addr: SocketAddr,
    db_path: PathBuf,
    dir: PathBuf,
    handle: JoinHandle<()>,
    cookie: String,
}

fn create_test_session_cookie(db_path: &PathBuf, user_id: i64) -> String {
    use sha2::{Digest, Sha256};
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let token = format!("testtoken{n:055}");
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    let token_hash = format!("{:x}", hasher.finalize());
    let conn = rusqlite::Connection::open(db_path).expect("open test db");
    conn.execute(
        "INSERT INTO auth_sessions (token_hash, user_id, expires_at) VALUES (?1, ?2, datetime('now', '+1 day'))",
        (token_hash, user_id),
    )
    .expect("insert test auth session");
    format!("gym_note_session={token}")
}

impl TestServer {
    async fn start() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "gym-note-test-{}-{}-{}",
            std::process::id(),
            n,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("test.db");

        let app = gym_note::create_app(db_path.to_str().unwrap()).expect("create_app");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let cookie = create_test_session_cookie(&db_path, 1);

        TestServer {
            addr,
            db_path,
            dir,
            handle,
            cookie,
        }
    }

    fn cookie_for(&self, user_id: i64) -> String {
        create_test_session_cookie(&self.db_path, user_id)
    }

    async fn get(&self, path: &str) -> Response {
        request_with_cookie(self.addr, "GET", path, None, Some(&self.cookie)).await
    }

    async fn post(&self, path: &str, body: Value) -> Response {
        request_with_cookie(self.addr, "POST", path, Some(body), Some(&self.cookie)).await
    }

    async fn patch(&self, path: &str, body: Value) -> Response {
        request_with_cookie(self.addr, "PATCH", path, Some(body), Some(&self.cookie)).await
    }

    async fn delete(&self, path: &str) -> Response {
        request_with_cookie(self.addr, "DELETE", path, None, Some(&self.cookie)).await
    }

    async fn get_as(&self, user_id: i64, path: &str) -> Response {
        let cookie = self.cookie_for(user_id);
        request_with_cookie(self.addr, "GET", path, None, Some(&cookie)).await
    }

    async fn post_as(&self, user_id: i64, path: &str, body: Value) -> Response {
        let cookie = self.cookie_for(user_id);
        request_with_cookie(self.addr, "POST", path, Some(body), Some(&cookie)).await
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.handle.abort();
        // Remove the temp DB (plus any SQLite journal/WAL side files).
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Debug)]
struct Response {
    status: u16,
    body: String,
}

impl Response {
    fn json_status_is_cancel_after_move(&self) -> bool {
        self.status == 400
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|e| panic!("invalid JSON ({e}): {:?}", self.body))
    }

    fn assert_status(&self, expected: u16) -> &Self {
        assert_eq!(
            self.status, expected,
            "expected status {expected}, got {} with body {:?}",
            self.status, self.body
        );
        self
    }
}

/// Minimal HTTP/1.1 client: one request per connection, Connection: close.
async fn request_with_cookie(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<Value>,
    cookie: Option<&str>,
) -> Response {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let cookie_header = cookie
        .map(|c| format!("Cookie: {c}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: application/json\r\n{cookie_header}Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(req.as_bytes())
        .await
        .expect("write request");

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.expect("read response");

    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("response has header terminator");
    let headers = String::from_utf8_lossy(&raw[..split]).to_string();
    let mut payload = raw[split + 4..].to_vec();

    let status: u16 = headers
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .expect("status code");

    if headers
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        payload = decode_chunked(&payload);
    }

    Response {
        status,
        body: String::from_utf8(payload).expect("utf-8 body"),
    }
}

fn decode_chunked(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let line_end = data
            .windows(2)
            .position(|w| w == b"\r\n")
            .expect("chunk size line");
        let size_str = String::from_utf8_lossy(&data[..line_end]);
        let size = usize::from_str_radix(size_str.trim().split(';').next().unwrap(), 16)
            .expect("chunk size");
        data = &data[line_end + 2..];
        if size == 0 {
            break;
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
    out
}

// ---------------------------------------------------------------------------
// Helpers for building data through the API
// ---------------------------------------------------------------------------

async fn create_session(s: &TestServer, title: &str) -> i64 {
    let r = s.post("/api/sessions", json!({ "title": title })).await;
    r.assert_status(201);
    r.json()["id"].as_i64().unwrap()
}

async fn create_block(s: &TestServer, session_id: i64, name: &str, kind: &str) -> Value {
    let r = s
        .post(
            &format!("/api/sessions/{session_id}/blocks"),
            json!({ "exercise_name": name, "block_type": kind }),
        )
        .await;
    r.assert_status(201);
    r.json()
}

async fn create_set(s: &TestServer, block_id: i64, body: Value) -> Value {
    let r = s.post(&format!("/api/blocks/{block_id}/sets"), body).await;
    r.assert_status(201);
    r.json()
}

fn set_numbers(block: &Value) -> Vec<i64> {
    block["sets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["set_number"].as_i64().unwrap())
        .collect()
}

fn block_names(session: &Value) -> Vec<&str> {
    session["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["exercise_name"].as_str().unwrap())
        .collect()
}

// ---------------------------------------------------------------------------
// Basic routes & seeded data
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn root_returns_live_message() {
    let s = TestServer::start().await;
    let r = s.get("/").await;
    r.assert_status(200);
    assert_eq!(r.body, "GymNote Rust Server is Live!");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn seeded_session_is_listed() {
    let s = TestServer::start().await;
    let r = s.get("/api/sessions").await;
    r.assert_status(200);
    let list = r.json();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"], 1);
    assert_eq!(list[0]["title"], "Full Body A");
    // Seeded session belongs to the seeded default solo client (id 1).
    assert_eq!(list[0]["user_id"], 1);
    assert_eq!(list[0]["created_by"], 1);

    let users = s.get("/api/users").await;
    users.assert_status(200);
    let users = users.json();
    let users = users.as_array().unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0]["id"], 1);
    assert_eq!(users[0]["name"], "Default Client");
    assert_eq!(users[0]["email"], "client@gymnote.local");
    assert_eq!(users[0]["role"], "client");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn seeded_session_has_three_blocks_and_nine_sets_in_order() {
    let s = TestServer::start().await;
    let r = s.get("/api/sessions/1").await;
    r.assert_status(200);
    let session = r.json();
    assert_eq!(session["id"], 1);
    assert_eq!(session["title"], "Full Body A");
    assert_eq!(session["notes"], "Seeded starter workout");
    assert_eq!(session["user_id"], 1);
    assert_eq!(session["created_by"], 1);

    let blocks = session["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 3);
    assert_eq!(
        block_names(&session),
        vec!["Back Squat", "Bench Press", "Barbell Row"]
    );

    let expected = [(135.0, 5), (95.0, 8), (95.0, 8)];
    let mut total_sets = 0;
    for (block, (weight, reps)) in blocks.iter().zip(expected) {
        assert_eq!(block["block_type"], "strength");
        assert_eq!(set_numbers(block), vec![1, 2, 3]);
        for set in block["sets"].as_array().unwrap() {
            assert_eq!(set["weight"].as_f64().unwrap(), weight);
            assert_eq!(set["reps"].as_i64().unwrap(), reps);
            assert_eq!(set["completed"], false);
            total_sets += 1;
        }
    }
    assert_eq!(total_sets, 9);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tests_use_isolated_temp_database() {
    let s = TestServer::start().await;
    assert!(s.db_path.exists());
    assert!(s.dir.starts_with(std::env::temp_dir()));
    let project_db = std::env::current_dir().unwrap().join("gym-note.db");
    assert_ne!(s.db_path, project_db);
}

// ---------------------------------------------------------------------------
// Full workflow
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn full_logging_workflow_persists_state() {
    let s = TestServer::start().await;

    // Create a session
    let r = s
        .post(
            "/api/sessions",
            json!({ "title": "Leg Day", "notes": "felt strong" }),
        )
        .await;
    r.assert_status(201);
    let created = r.json();
    let session_id = created["id"].as_i64().unwrap();
    assert_ne!(session_id, 1, "new session should not reuse the seeded id");
    assert_eq!(created["title"], "Leg Day");
    assert_eq!(created["notes"], "felt strong");
    assert!(created["created_at"].is_string());
    // No user_id given: defaults to the first user, created by themselves.
    assert_eq!(created["user_id"], 1);
    assert_eq!(created["created_by"], 1);

    // Add blocks; sort_order auto-increments. The response doesn't expose
    // sort_order, so verify via the order returned by GET /api/sessions/{id}.
    let squat = create_block(&s, session_id, "Front Squat", "strength").await;
    let squat_id = squat["id"].as_i64().unwrap();
    assert_eq!(squat["exercise_name"], "Front Squat");
    assert_eq!(squat["block_type"], "strength");
    assert_eq!(squat["sets"].as_array().unwrap().len(), 0);

    let rower = create_block(&s, session_id, "Rower", "conditioning").await;
    let rower_id = rower["id"].as_i64().unwrap();
    assert_eq!(rower["block_type"], "conditioning");

    let lunge = create_block(&s, session_id, "Lunges", "strength").await;
    let lunge_id = lunge["id"].as_i64().unwrap();

    // Add sets; set_number auto-increments
    let s1 = create_set(&s, squat_id, json!({ "weight": 100.0, "reps": 5 })).await;
    let s2 = create_set(&s, squat_id, json!({ "weight": 110.0, "reps": 5 })).await;
    let s3 = create_set(&s, squat_id, json!({ "weight": 120.0, "reps": 3 })).await;
    assert_eq!(s1["set_number"], 1);
    assert_eq!(s2["set_number"], 2);
    assert_eq!(s3["set_number"], 3);
    assert_eq!(s1["completed"], false);
    let s1_id = s1["id"].as_i64().unwrap();
    let s2_id = s2["id"].as_i64().unwrap();
    let s3_id = s3["id"].as_i64().unwrap();

    // Explicit set_number is respected
    let r1 = create_set(
        &s,
        rower_id,
        json!({ "set_number": 7, "reps": 20, "completed": true }),
    )
    .await;
    assert_eq!(r1["set_number"], 7);
    assert_eq!(r1["weight"], Value::Null);
    assert_eq!(r1["completed"], true);

    // Partial PATCH: only weight
    let r = s
        .patch(&format!("/api/sets/{s1_id}"), json!({ "weight": 102.5 }))
        .await;
    r.assert_status(200);
    let p = r.json();
    assert_eq!(p["weight"], 102.5);
    assert_eq!(p["reps"], 5);
    assert_eq!(p["completed"], false);
    assert_eq!(p["set_number"], 1);

    // Partial PATCH: only completed
    let r = s
        .patch(&format!("/api/sets/{s1_id}"), json!({ "completed": true }))
        .await;
    r.assert_status(200);
    let p = r.json();
    assert_eq!(p["weight"], 102.5);
    assert_eq!(p["reps"], 5);
    assert_eq!(p["completed"], true);

    // Partial PATCH: only reps
    let r = s
        .patch(&format!("/api/sets/{s2_id}"), json!({ "reps": 4 }))
        .await;
    r.assert_status(200);
    let p = r.json();
    assert_eq!(p["weight"], 110.0);
    assert_eq!(p["reps"], 4);
    assert_eq!(p["completed"], false);

    // Empty PATCH changes nothing
    let r = s.patch(&format!("/api/sets/{s3_id}"), json!({})).await;
    r.assert_status(200);
    let p = r.json();
    assert_eq!(p["weight"], 120.0);
    assert_eq!(p["reps"], 3);

    // Verify persisted state
    let r = s.get(&format!("/api/sessions/{session_id}")).await;
    r.assert_status(200);
    let session = r.json();
    assert_eq!(session["title"], "Leg Day");
    assert_eq!(session["notes"], "felt strong");
    assert_eq!(session["user_id"], 1);
    assert_eq!(session["created_by"], 1);
    let blocks = session["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0]["id"].as_i64().unwrap(), squat_id);
    assert_eq!(blocks[1]["id"].as_i64().unwrap(), rower_id);
    assert_eq!(blocks[2]["id"].as_i64().unwrap(), lunge_id);
    assert_eq!(blocks[1]["block_type"], "conditioning");

    let sets = blocks[0]["sets"].as_array().unwrap();
    assert_eq!(set_numbers(&blocks[0]), vec![1, 2, 3]);
    assert_eq!(sets[0]["weight"], 102.5);
    assert_eq!(sets[0]["reps"], 5);
    assert_eq!(sets[0]["completed"], true);
    assert_eq!(sets[1]["weight"], 110.0);
    assert_eq!(sets[1]["reps"], 4);
    assert_eq!(sets[1]["completed"], false);
    assert_eq!(sets[2]["weight"], 120.0);
    assert_eq!(sets[2]["reps"], 3);

    assert_eq!(set_numbers(&blocks[1]), vec![7]);
    assert_eq!(blocks[1]["sets"][0]["completed"], true);
    assert_eq!(blocks[2]["sets"].as_array().unwrap().len(), 0);

    // Listing shows newest first
    let list = s.get("/api/sessions").await.json();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["id"].as_i64().unwrap(), session_id);
    assert_eq!(list[1]["title"], "Full Body A");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explicit_block_sort_order_controls_display_order() {
    let s = TestServer::start().await;
    let session_id = create_session(&s, "Ordered").await;
    for (name, order) in [("Third", 30), ("First", 10), ("Second", 20)] {
        let r = s
            .post(
                &format!("/api/sessions/{session_id}/blocks"),
                json!({ "exercise_name": name, "block_type": "strength", "sort_order": order }),
            )
            .await;
        r.assert_status(201);
    }
    let session = s.get(&format!("/api/sessions/{session_id}")).await.json();
    assert_eq!(block_names(&session), vec!["First", "Second", "Third"]);
}

// ---------------------------------------------------------------------------
// Error cases
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_session_returns_404() {
    let s = TestServer::start().await;
    s.get("/api/sessions/9999").await.assert_status(404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adding_block_to_missing_session_returns_404() {
    let s = TestServer::start().await;
    s.post(
        "/api/sessions/9999/blocks",
        json!({ "exercise_name": "Ghost", "block_type": "strength" }),
    )
    .await
    .assert_status(404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adding_set_to_missing_block_returns_404() {
    let s = TestServer::start().await;
    s.post("/api/blocks/9999/sets", json!({ "weight": 50.0, "reps": 5 }))
        .await
        .assert_status(404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn patching_missing_set_returns_404() {
    let s = TestServer::start().await;
    s.patch("/api/sets/9999", json!({ "completed": true }))
        .await
        .assert_status(404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_block_type_returns_400() {
    let s = TestServer::start().await;
    s.post(
        "/api/sessions/1/blocks",
        json!({ "exercise_name": "Yoga", "block_type": "mobility" }),
    )
    .await
    .assert_status(400);

    // And nothing was inserted
    let session = s.get("/api/sessions/1").await.json();
    assert_eq!(session["blocks"].as_array().unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_without_title_is_rejected() {
    let s = TestServer::start().await;
    let r = s.post("/api/sessions", json!({ "notes": "no title" })).await;
    assert!(
        (400..500).contains(&r.status),
        "expected 4xx, got {}",
        r.status
    );
    let list = s.get("/api/sessions").await.json();
    assert_eq!(list.as_array().unwrap().len(), 1);
}

// ---------------------------------------------------------------------------
// Concurrency
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_session_creates_all_succeed_with_distinct_ids() {
    let s = TestServer::start().await;

    let mut tasks = Vec::new();
    for i in 0..20 {
        let addr = s.addr;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(
                addr,
                "POST",
                "/api/sessions",
                Some(json!({ "title": format!("Concurrent {i}") })),
                Some(&cookie),
            )
            .await
        }));
    }

    let mut ids = Vec::new();
    for t in tasks {
        let r = t.await.expect("task panicked");
        r.assert_status(201);
        ids.push(r.json()["id"].as_i64().unwrap());
    }
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 20, "all 20 sessions must have distinct ids");

    let list = s.get("/api/sessions").await;
    list.assert_status(200);
    let list = list.json();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 21, "1 seeded + 20 new sessions");
    let titles: Vec<String> = list
        .iter()
        .map(|x| x["title"].as_str().unwrap().to_string())
        .collect();
    assert!(titles.contains(&"Full Body A".to_string()));
    for i in 0..20 {
        assert!(titles.contains(&format!("Concurrent {i}")));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_set_creates_on_same_block_get_sequential_numbers() {
    let s = TestServer::start().await;
    let session_id = create_session(&s, "Race").await;
    let block = create_block(&s, session_id, "Deadlift", "strength").await;
    let block_id = block["id"].as_i64().unwrap();

    let mut tasks = Vec::new();
    for i in 0..20 {
        let addr = s.addr;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(
                addr,
                "POST",
                &format!("/api/blocks/{block_id}/sets"),
                Some(json!({ "weight": 100.0 + i as f64, "reps": 5 })),
                Some(&cookie),
            )
            .await
        }));
    }

    let mut returned = Vec::new();
    let mut ids = Vec::new();
    for t in tasks {
        let r = t.await.expect("task panicked");
        r.assert_status(201);
        let v = r.json();
        returned.push(v["set_number"].as_i64().unwrap());
        ids.push(v["id"].as_i64().unwrap());
    }
    returned.sort();
    assert_eq!(returned, (1..=20).collect::<Vec<i64>>());
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 20);

    let session = s.get(&format!("/api/sessions/{session_id}")).await.json();
    let b = &session["blocks"][0];
    assert_eq!(b["sets"].as_array().unwrap().len(), 20);
    assert_eq!(set_numbers(b), (1..=20).collect::<Vec<i64>>());

    // Each weight 100..=119 was stored exactly once (no lost/duplicated writes)
    let mut weights: Vec<i64> = b["sets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["weight"].as_f64().unwrap() as i64)
        .collect();
    weights.sort();
    assert_eq!(weights, (100..120).collect::<Vec<i64>>());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_block_creates_on_same_session_all_persist() {
    let s = TestServer::start().await;
    let session_id = create_session(&s, "Block race").await;

    let mut tasks = Vec::new();
    for i in 0..10 {
        let addr = s.addr;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(
                addr,
                "POST",
                &format!("/api/sessions/{session_id}/blocks"),
                Some(json!({ "exercise_name": format!("Ex {i}"), "block_type": "strength" })),
                Some(&cookie),
            )
            .await
        }));
    }
    for t in tasks {
        t.await.expect("task panicked").assert_status(201);
    }

    let session = s.get(&format!("/api/sessions/{session_id}")).await.json();
    assert_eq!(session["blocks"].as_array().unwrap().len(), 10);
    let mut names: Vec<&str> = block_names(&session);
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 10);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_patches_mixed_with_reads_persist_accurately() {
    let s = TestServer::start().await;
    let session_id = create_session(&s, "Patch race").await;
    let block = create_block(&s, session_id, "Bench Press", "strength").await;
    let block_id = block["id"].as_i64().unwrap();

    let mut set_ids = Vec::new();
    for i in 0..10 {
        let v = create_set(
            &s,
            block_id,
            json!({ "weight": 50.0 + i as f64, "reps": 10 }),
        )
        .await;
        set_ids.push(v["id"].as_i64().unwrap());
    }

    let mut tasks: Vec<JoinHandle<Response>> = Vec::new();

    // Writers: for each set, three separate partial patches (weight, reps, completed)
    for (i, &set_id) in set_ids.iter().enumerate() {
        for field in 0..3 {
            let addr = s.addr;
            let cookie = s.cookie.clone();
            tasks.push(tokio::spawn(async move {
                let body = match field {
                    0 => json!({ "weight": 200.0 + i as f64 }),
                    1 => json!({ "reps": 1 + i as i64 }),
                    _ => json!({ "completed": true }),
                };
                request_with_cookie(addr, "PATCH", &format!("/api/sets/{set_id}"), Some(body), Some(&cookie)).await
            }));
        }
    }

    // Readers running alongside the writers
    for _ in 0..20 {
        let addr = s.addr;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "GET", &format!("/api/sessions/{session_id}"), None, Some(&cookie)).await
        }));
    }

    for t in tasks {
        let r = t.await.expect("task panicked");
        r.assert_status(200);
        // Every read/patch response must be valid, consistent JSON
        let v = r.json();
        if let Some(blocks) = v.get("blocks") {
            // A concurrent read may observe a partially-updated snapshot, but
            // it must always see all sets with well-formed fields.
            let sets = blocks[0]["sets"].as_array().unwrap();
            assert_eq!(sets.len(), 10);
            for set in sets {
                assert!(set["weight"].is_number());
                assert!(set["reps"].is_number());
                assert!(set["completed"].is_boolean());
            }
        }
    }

    let session = s.get(&format!("/api/sessions/{session_id}")).await.json();
    let sets = session["blocks"][0]["sets"].as_array().unwrap();
    assert_eq!(sets.len(), 10);
    for (i, set) in sets.iter().enumerate() {
        assert_eq!(set["id"].as_i64().unwrap(), set_ids[i]);
        assert_eq!(set["set_number"].as_i64().unwrap(), (i + 1) as i64);
        assert_eq!(
            set["weight"].as_f64().unwrap(),
            200.0 + i as f64,
            "weight patch lost on set {i}"
        );
        assert_eq!(
            set["reps"].as_i64().unwrap(),
            1 + i as i64,
            "reps patch lost on set {i}"
        );
        assert_eq!(set["completed"], true, "completed patch lost on set {i}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_patches_on_same_set_do_not_lose_fields() {
    let s = TestServer::start().await;
    let session_id = create_session(&s, "Same set race").await;
    let block = create_block(&s, session_id, "Overhead Press", "strength").await;
    let block_id = block["id"].as_i64().unwrap();
    let set = create_set(&s, block_id, json!({ "weight": 40.0, "reps": 8 })).await;
    let set_id = set["id"].as_i64().unwrap();

    // Repeat several rounds to make interleavings more likely
    for round in 0..10 {
        let weight = 60.0 + round as f64;
        let reps = 2 + round as i64;
        let bodies = [
            json!({ "weight": weight }),
            json!({ "reps": reps }),
            json!({ "completed": true }),
        ];
        let mut tasks = Vec::new();
        for body in bodies {
            let addr = s.addr;
            let cookie = s.cookie.clone();
            tasks.push(tokio::spawn(async move {
                request_with_cookie(addr, "PATCH", &format!("/api/sets/{set_id}"), Some(body), Some(&cookie)).await
            }));
        }
        for t in tasks {
            t.await.expect("task panicked").assert_status(200);
        }

        let session = s.get(&format!("/api/sessions/{session_id}")).await.json();
        let st = &session["blocks"][0]["sets"][0];
        assert_eq!(st["weight"].as_f64().unwrap(), weight, "round {round}");
        assert_eq!(st["reps"].as_i64().unwrap(), reps, "round {round}");
        assert_eq!(st["completed"], true, "round {round}");
    }
}

// ---------------------------------------------------------------------------
// Users
// ---------------------------------------------------------------------------

async fn create_user(s: &TestServer, name: &str, email: &str, role: &str) -> i64 {
    let r = s
        .post("/api/users", json!({ "name": name, "email": email, "role": role }))
        .await;
    r.assert_status(201);
    r.json()["id"].as_i64().unwrap()
}

async fn link(s: &TestServer, trainer_id: i64, client_id: i64, status: Option<&str>) -> Response {
    let body = match status {
        Some(status) => json!({ "trainer_id": trainer_id, "client_id": client_id, "status": status }),
        None => json!({ "trainer_id": trainer_id, "client_id": client_id }),
    };
    s.post("/api/trainer-clients", body).await
}

fn ids_of(list: &Value, key: &str) -> Vec<i64> {
    let mut ids: Vec<i64> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x[key].as_i64().unwrap())
        .collect();
    ids.sort();
    ids
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_and_list_users_with_role_filter() {
    let s = TestServer::start().await;

    let r = s
        .post(
            "/api/users",
            json!({ "name": "Tina Trainer", "email": "tina@example.com", "role": "trainer" }),
        )
        .await;
    r.assert_status(201);
    let tina = r.json();
    assert_eq!(tina["name"], "Tina Trainer");
    assert_eq!(tina["email"], "tina@example.com");
    assert_eq!(tina["role"], "trainer");
    assert!(tina["created_at"].is_string());
    let tina_id = tina["id"].as_i64().unwrap();
    assert_ne!(tina_id, 1);

    let carl_id = create_user(&s, "Carl Client", "carl@example.com", "client").await;
    let tom_id = create_user(&s, "Tom Trainer", "tom@example.com", "trainer").await;

    // All users, including the seeded default client
    let all = s.get("/api/users").await;
    all.assert_status(200);
    assert_eq!(ids_of(&all.json(), "id"), vec![1, tina_id, carl_id, tom_id]);

    let trainers = s.get("/api/users?role=trainer").await;
    trainers.assert_status(200);
    let trainers_json = trainers.json();
    assert_eq!(ids_of(&trainers_json, "id"), vec![tina_id, tom_id]);
    for u in trainers_json.as_array().unwrap() {
        assert_eq!(u["role"], "trainer");
    }

    let clients = s.get("/api/users?role=client").await;
    clients.assert_status(200);
    let clients_json = clients.json();
    assert_eq!(ids_of(&clients_json, "id"), vec![1, carl_id]);
    for u in clients_json.as_array().unwrap() {
        assert_eq!(u["role"], "client");
    }

    s.get("/api/users?role=admin").await.assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_user_validation_and_duplicate_email() {
    let s = TestServer::start().await;
    create_user(&s, "Carl Client", "carl@example.com", "client").await;

    // Duplicate email -> 409
    s.post(
        "/api/users",
        json!({ "name": "Carl Again", "email": "carl@example.com", "role": "trainer" }),
    )
    .await
    .assert_status(409);
    // Seeded default client's email is taken too
    s.post(
        "/api/users",
        json!({ "name": "Imposter", "email": "client@gymnote.local", "role": "client" }),
    )
    .await
    .assert_status(409);

    // Invalid role -> 400
    s.post(
        "/api/users",
        json!({ "name": "Admin", "email": "admin@example.com", "role": "admin" }),
    )
    .await
    .assert_status(400);

    // Empty / blank name or email -> 400
    s.post(
        "/api/users",
        json!({ "name": "", "email": "x@example.com", "role": "client" }),
    )
    .await
    .assert_status(400);
    s.post(
        "/api/users",
        json!({ "name": "   ", "email": "y@example.com", "role": "client" }),
    )
    .await
    .assert_status(400);
    s.post(
        "/api/users",
        json!({ "name": "No Email", "email": "  ", "role": "client" }),
    )
    .await
    .assert_status(400);

    // Missing fields -> 4xx (JSON rejection)
    let r = s.post("/api/users", json!({ "name": "No Role" })).await;
    assert!((400..500).contains(&r.status), "got {}", r.status);

    // Only the default client + Carl exist
    let all = s.get("/api/users").await.json();
    assert_eq!(all.as_array().unwrap().len(), 2);
}

// ---------------------------------------------------------------------------
// Trainer-client relationships (multi-trainer, multi-client)
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn many_to_many_trainer_client_links_are_listed_both_ways() {
    let s = TestServer::start().await;
    let t1 = create_user(&s, "Trainer One", "t1@example.com", "trainer").await;
    let t2 = create_user(&s, "Trainer Two", "t2@example.com", "trainer").await;
    let c1 = create_user(&s, "Client One", "c1@example.com", "client").await;
    let c2 = create_user(&s, "Client Two", "c2@example.com", "client").await;

    // t1 -> c1, t1 -> c2, t2 -> c1, t2 -> c2 (pending)
    let l11 = link(&s, t1, c1, None).await;
    l11.assert_status(201);
    let l11 = l11.json();
    assert_eq!(l11["trainer_id"], t1);
    assert_eq!(l11["client_id"], c1);
    assert_eq!(l11["status"], "active", "status defaults to active");
    assert!(l11["created_at"].is_string());
    let l11_id = l11["id"].as_i64().unwrap();

    link(&s, t1, c2, Some("active")).await.assert_status(201);
    link(&s, t2, c1, Some("active")).await.assert_status(201);
    let l22 = link(&s, t2, c2, Some("pending")).await;
    l22.assert_status(201);
    assert_eq!(l22.json()["status"], "pending");

    // Trainer One's clients: c1 and c2
    let r = s.get(&format!("/api/trainers/{t1}/clients")).await;
    r.assert_status(200);
    let list = r.json();
    assert_eq!(ids_of(&list, "id"), vec![c1, c2]);
    let first = &list.as_array().unwrap()[0];
    assert_eq!(first["relationship_id"], l11_id);
    assert_eq!(first["status"], "active");
    assert_eq!(first["name"], "Client One");
    assert_eq!(first["email"], "c1@example.com");
    assert_eq!(first["role"], "client");
    assert!(first["created_at"].is_string());

    // Trainer Two's clients: c1 (active) and c2 (pending)
    let list = s.get(&format!("/api/trainers/{t2}/clients")).await.json();
    assert_eq!(ids_of(&list, "id"), vec![c1, c2]);
    for item in list.as_array().unwrap() {
        let expected = if item["id"].as_i64().unwrap() == c2 { "pending" } else { "active" };
        assert_eq!(item["status"], expected);
    }

    // Client One's trainers: t1 and t2
    let r = s.get(&format!("/api/clients/{c1}/trainers")).await;
    r.assert_status(200);
    let list = r.json();
    assert_eq!(ids_of(&list, "id"), vec![t1, t2]);
    for item in list.as_array().unwrap() {
        assert_eq!(item["role"], "trainer");
        assert_eq!(item["status"], "active");
        assert!(item["relationship_id"].is_i64());
    }

    // Client Two's trainers: t1 (active) and t2 (pending)
    let list = s.get(&format!("/api/clients/{c2}/trainers")).await.json();
    assert_eq!(ids_of(&list, "id"), vec![t1, t2]);
    for item in list.as_array().unwrap() {
        let expected = if item["id"].as_i64().unwrap() == t2 { "pending" } else { "active" };
        assert_eq!(item["status"], expected);
    }

    // Default solo client has no trainers
    let list = s.get("/api/clients/1/trainers").await;
    list.assert_status(200);
    assert_eq!(list.json().as_array().unwrap().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trainer_client_link_validation() {
    let s = TestServer::start().await;
    let t1 = create_user(&s, "Trainer One", "t1@example.com", "trainer").await;
    let t2 = create_user(&s, "Trainer Two", "t2@example.com", "trainer").await;
    let c1 = create_user(&s, "Client One", "c1@example.com", "client").await;
    let c2 = create_user(&s, "Client Two", "c2@example.com", "client").await;

    link(&s, t1, c1, None).await.assert_status(201);

    // Duplicate link -> 409 (even with a different status)
    link(&s, t1, c1, None).await.assert_status(409);
    link(&s, t1, c1, Some("pending")).await.assert_status(409);

    // Self link -> 400
    link(&s, t1, t1, None).await.assert_status(400);
    link(&s, c1, c1, None).await.assert_status(400);

    // Wrong trainer role -> 400 (any user can be a client of a trainer)
    link(&s, c1, c2, None).await.assert_status(400); // client as trainer
    link(&s, c2, t2, None).await.assert_status(400); // both swapped

    // Missing users -> 404
    link(&s, 9999, c1, None).await.assert_status(404);
    link(&s, t1, 9999, None).await.assert_status(404);

    // Invalid status -> 400
    link(&s, t2, c2, Some("paused")).await.assert_status(400);

    // Listing validation: 404 missing user, 400 when trainer id is not a trainer
    s.get("/api/trainers/9999/clients").await.assert_status(404);
    s.get("/api/clients/9999/trainers").await.assert_status(404);
    s.get(&format!("/api/trainers/{c1}/clients")).await.assert_status(400);
    let list = s.get(&format!("/api/clients/{t1}/trainers")).await;
    list.assert_status(200);
    assert!(list.json().as_array().unwrap().is_empty());

    // Only the one valid link exists
    let list = s.get(&format!("/api/trainers/{t1}/clients")).await.json();
    assert_eq!(ids_of(&list, "id"), vec![c1]);
    let list = s.get(&format!("/api/trainers/{t2}/clients")).await.json();
    assert_eq!(list.as_array().unwrap().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trainer_can_also_be_a_client_of_another_trainer() {
    let s = TestServer::start().await;
    let t1 = create_user(&s, "Trainer One", "t1@example.com", "trainer").await;
    let t2 = create_user(&s, "Trainer Two", "t2@example.com", "trainer").await;

    link(&s, t1, t2, Some("active")).await.assert_status(201);

    let clients = s.get(&format!("/api/trainers/{t1}/clients")).await.json();
    assert_eq!(ids_of(&clients, "id"), vec![t2]);
    let trainers = s.get(&format!("/api/clients/{t2}/trainers")).await.json();
    assert_eq!(ids_of(&trainers, "id"), vec![t1]);
}

// ---------------------------------------------------------------------------
// Session ownership
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn solo_client_sessions_and_user_filter() {
    let s = TestServer::start().await;
    let carl = create_user(&s, "Carl Client", "carl@example.com", "client").await;
    let dana = create_user(&s, "Dana Client", "dana@example.com", "client").await;

    let mut carl_sessions = Vec::new();
    for title in ["Carl Day 1", "Carl Day 2"] {
        let r = s
            .post_as(carl, "/api/sessions", json!({ "title": title, "user_id": carl }))
            .await;
        r.assert_status(201);
        let v = r.json();
        assert_eq!(v["user_id"], carl);
        assert_eq!(v["created_by"], carl, "solo client creates their own session");
        carl_sessions.push(v["id"].as_i64().unwrap());
    }
    let r = s
        .post_as(dana, "/api/sessions", json!({ "title": "Dana Day 1", "user_id": dana }))
        .await;
    r.assert_status(201);
    let dana_session = r.json()["id"].as_i64().unwrap();

    // Each user sees only their own sessions
    let list = s.get_as(carl, &format!("/api/sessions?user_id={carl}")).await;
    list.assert_status(200);
    let list = list.json();
    assert_eq!(ids_of(&list, "id"), {
        let mut v = carl_sessions.clone();
        v.sort();
        v
    });
    for item in list.as_array().unwrap() {
        assert_eq!(item["user_id"], carl);
    }

    let list = s.get_as(dana, &format!("/api/sessions?user_id={dana}")).await.json();
    assert_eq!(ids_of(&list, "id"), vec![dana_session]);

    // Default client owns only the seeded session (and ?user_id=9999 still scopes to self)
    let list = s.get("/api/sessions?user_id=1").await.json();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["title"], "Full Body A");

    let list = s.get("/api/sessions?user_id=9999").await;
    list.assert_status(200);
    assert_eq!(list.json().as_array().unwrap().len(), 1);

    // Unfiltered list is scoped to the authenticated user (user 1 -> seeded session only)
    let list = s.get("/api/sessions").await.json();
    assert_eq!(list.as_array().unwrap().len(), 1);

    // Detail includes ownership (fetched by owner)
    let detail = s
        .get_as(carl, &format!("/api/sessions/{}", carl_sessions[0]))
        .await
        .json();
    assert_eq!(detail["user_id"], carl);
    assert_eq!(detail["created_by"], carl);

    // Another user cannot view or mutate Carl's session, block, or set
    s.get(&format!("/api/sessions/{}", carl_sessions[0])).await.assert_status(404);
    let carl_cookie = s.cookie_for(carl);
    let block = request_with_cookie(
        s.addr,
        "POST",
        &format!("/api/sessions/{}/blocks", carl_sessions[0]),
        Some(json!({ "exercise_name": "Goblet Squat", "block_type": "strength" })),
        Some(&carl_cookie),
    )
    .await;
    block.assert_status(201);
    let bid = block.json()["id"].as_i64().unwrap();
    let set = request_with_cookie(
        s.addr,
        "POST",
        &format!("/api/blocks/{bid}/sets"),
        Some(json!({ "weight": 24.0, "reps": 10 })),
        Some(&carl_cookie),
    )
    .await;
    set.assert_status(201);
    let detail = s
        .get_as(carl, &format!("/api/sessions/{}", carl_sessions[0]))
        .await
        .json();
    assert_eq!(detail["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(detail["blocks"][0]["sets"].as_array().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_session_ownership_validation() {
    let s = TestServer::start().await;

    // Client cannot create a session for another user -> 403 (even if unknown)
    s.post("/api/sessions", json!({ "title": "Ghost", "user_id": 9999 }))
        .await
        .assert_status(403);

    // Unknown creator -> 404
    s.post(
        "/api/sessions",
        json!({ "title": "Ghost creator", "user_id": 1, "created_by": 9999 }),
    )
    .await
    .assert_status(404);

    // Explicit created_by equal to user_id is fine
    let r = s
        .post(
            "/api/sessions",
            json!({ "title": "Self", "user_id": 1, "created_by": 1 }),
        )
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["created_by"], 1);

    let list = s.get("/api/sessions").await.json();
    assert_eq!(list.as_array().unwrap().len(), 2, "failed creates insert nothing");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trainer_can_create_session_only_for_active_clients() {
    let s = TestServer::start().await;
    let active_trainer = create_user(&s, "Active Trainer", "active@example.com", "trainer").await;
    let pending_trainer = create_user(&s, "Pending Trainer", "pending@example.com", "trainer").await;
    let ended_trainer = create_user(&s, "Ended Trainer", "ended@example.com", "trainer").await;
    let unrelated_trainer = create_user(&s, "Other Trainer", "other@example.com", "trainer").await;
    let client = create_user(&s, "Client One", "c1@example.com", "client").await;
    let other_client = create_user(&s, "Client Two", "c2@example.com", "client").await;

    link(&s, active_trainer, client, Some("active")).await.assert_status(201);
    link(&s, pending_trainer, client, Some("pending")).await.assert_status(201);
    link(&s, ended_trainer, client, Some("ended")).await.assert_status(201);
    // other_client is actively trained by unrelated_trainer, but not 'client'
    link(&s, unrelated_trainer, other_client, Some("active")).await.assert_status(201);

    // Active trainer -> 201
    let r = s
        .post_as(
            active_trainer,
            "/api/sessions",
            json!({ "title": "Programmed by trainer", "user_id": client, "created_by": active_trainer }),
        )
        .await;
    r.assert_status(201);
    let v = r.json();
    assert_eq!(v["user_id"], client);
    assert_eq!(v["created_by"], active_trainer);
    let sid = v["id"].as_i64().unwrap();
    let detail = s.get_as(active_trainer, &format!("/api/sessions/{sid}")).await.json();
    assert_eq!(detail["user_id"], client);
    assert_eq!(detail["created_by"], active_trainer);

    // Pending, ended, unrelated trainers -> 403
    for trainer in [pending_trainer, ended_trainer, unrelated_trainer] {
        s.post_as(
            trainer,
            "/api/sessions",
            json!({ "title": "Nope", "user_id": client, "created_by": trainer }),
        )
        .await
        .assert_status(403);
    }

    // A client cannot create a session for another client -> 403
    s.post_as(
        other_client,
        "/api/sessions",
        json!({ "title": "Nope", "user_id": client, "created_by": other_client }),
    )
    .await
    .assert_status(403);

    // Link direction matters: client is not the trainer of the trainer
    s.post_as(
        client,
        "/api/sessions",
        json!({ "title": "Nope", "user_id": active_trainer, "created_by": client }),
    )
    .await
    .assert_status(403);

    // created_by omitted while user_id given -> created by the owner
    let r = s
        .post_as(client, "/api/sessions", json!({ "title": "Own", "user_id": client }))
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["created_by"], client);

    // The client sees exactly their 2 sessions (trainer-created + own)
    let list = s.get_as(client, &format!("/api/sessions?user_id={client}")).await.json();
    assert_eq!(list.as_array().unwrap().len(), 2);
    // Trainer's own user_id owns nothing
    let list = s
        .get_as(active_trainer, &format!("/api/sessions?user_id={active_trainer}"))
        .await
        .json();
    assert_eq!(list.as_array().unwrap().len(), 0);
}

// ---------------------------------------------------------------------------
// Concurrency: users & links
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_user_creates_with_duplicate_emails() {
    let s = TestServer::start().await;

    let mut tasks = Vec::new();
    // 20 distinct users
    for i in 0..20 {
        let addr = s.addr;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(
                addr,
                "POST",
                "/api/users",
                Some(json!({
                    "name": format!("User {i}"),
                    "email": format!("user{i}@example.com"),
                    "role": if i % 2 == 0 { "client" } else { "trainer" },
                })),
                Some(&cookie),
            )
            .await
        }));
    }
    // 10 racing attempts at the same email
    for i in 0..10 {
        let addr = s.addr;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(
                addr,
                "POST",
                "/api/users",
                Some(json!({ "name": format!("Dup {i}"), "email": "dup@example.com", "role": "client" })),
                Some(&cookie),
            )
            .await
        }));
    }

    let mut ids = Vec::new();
    let mut dup_created = 0;
    let mut dup_conflict = 0;
    for (i, t) in tasks.into_iter().enumerate() {
        let r = t.await.expect("task panicked");
        if i < 20 {
            r.assert_status(201);
            ids.push(r.json()["id"].as_i64().unwrap());
        } else if r.status == 201 {
            dup_created += 1;
        } else {
            r.assert_status(409);
            dup_conflict += 1;
        }
    }
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 20);
    assert_eq!(dup_created, 1, "exactly one duplicate-email insert wins");
    assert_eq!(dup_conflict, 9);

    let all = s.get("/api/users").await.json();
    assert_eq!(all.as_array().unwrap().len(), 22, "default + 20 + 1 duplicate winner");
    let clients = s.get("/api/users?role=client").await.json();
    let trainers = s.get("/api/users?role=trainer").await.json();
    assert_eq!(clients.as_array().unwrap().len(), 1 + 10 + 1);
    assert_eq!(trainers.as_array().unwrap().len(), 10);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_duplicate_trainer_client_links_yield_one_created() {
    let s = TestServer::start().await;
    let trainer = create_user(&s, "Trainer", "t@example.com", "trainer").await;
    let client = create_user(&s, "Client", "c@example.com", "client").await;

    let mut tasks = Vec::new();
    for _ in 0..20 {
        let addr = s.addr;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(
                addr,
                "POST",
                "/api/trainer-clients",
                Some(json!({ "trainer_id": trainer, "client_id": client })),
                Some(&cookie),
            )
            .await
        }));
    }

    let mut created = 0;
    let mut conflict = 0;
    for t in tasks {
        let r = t.await.expect("task panicked");
        match r.status {
            201 => created += 1,
            409 => conflict += 1,
            other => panic!("unexpected status {other}: {:?}", r.body),
        }
    }
    assert_eq!(created, 1, "exactly one concurrent link insert wins");
    assert_eq!(conflict, 19);

    let list = s.get(&format!("/api/trainers/{trainer}/clients")).await.json();
    assert_eq!(ids_of(&list, "id"), vec![client]);
    let list = s.get(&format!("/api/clients/{client}/trainers")).await.json();
    assert_eq!(ids_of(&list, "id"), vec![trainer]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_links_sessions_and_reads_across_many_users() {
    let s = TestServer::start().await;

    let mut trainers = Vec::new();
    for i in 0..3 {
        trainers.push(create_user(&s, &format!("T{i}"), &format!("t{i}@example.com"), "trainer").await);
    }
    let mut clients = Vec::new();
    for i in 0..4 {
        clients.push(create_user(&s, &format!("C{i}"), &format!("c{i}@example.com"), "client").await);
    }

    // Every trainer linked to every client, concurrently
    let mut tasks: Vec<JoinHandle<Response>> = Vec::new();
    for &t in &trainers {
        for &c in &clients {
            let addr = s.addr;
            let cookie = s.cookie.clone();
            tasks.push(tokio::spawn(async move {
                request_with_cookie(
                    addr,
                    "POST",
                    "/api/trainer-clients",
                    Some(json!({ "trainer_id": t, "client_id": c })),
                    Some(&cookie),
                )
                .await
            }));
        }
    }
    for t in tasks {
        t.await.expect("task panicked").assert_status(201);
    }

    // Concurrent sessions: each client creates 3 solo sessions, and each
    // trainer creates 2 sessions for each of their clients.
    let mut tasks: Vec<JoinHandle<Response>> = Vec::new();
    for &c in &clients {
        let c_cookie = s.cookie_for(c);
        for n in 0..3 {
            let addr = s.addr;
            let cookie = c_cookie.clone();
            tasks.push(tokio::spawn(async move {
                request_with_cookie(
                    addr,
                    "POST",
                    "/api/sessions",
                    Some(json!({ "title": format!("solo {c}-{n}"), "user_id": c })),
                    Some(&cookie),
                )
                .await
            }));
        }
        for &t in &trainers {
            let t_cookie = s.cookie_for(t);
            for n in 0..2 {
                let addr = s.addr;
                let cookie = t_cookie.clone();
                tasks.push(tokio::spawn(async move {
                    request_with_cookie(
                        addr,
                        "POST",
                        "/api/sessions",
                        Some(json!({ "title": format!("coach {t}->{c}-{n}"), "user_id": c, "created_by": t })),
                        Some(&cookie),
                    )
                    .await
                }));
            }
        }
    }
    // Readers interleaved
    for &c in &clients {
        let addr = s.addr;
        let cookie = s.cookie_for(c);
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "GET", &format!("/api/sessions?user_id={c}"), None, Some(&cookie)).await
        }));
        let addr = s.addr;
        let cookie = s.cookie_for(c);
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "GET", &format!("/api/clients/{c}/trainers"), None, Some(&cookie)).await
        }));
    }

    let mut session_ids = Vec::new();
    for t in tasks {
        let r = t.await.expect("task panicked");
        if r.status == 201 {
            session_ids.push(r.json()["id"].as_i64().unwrap());
        } else {
            r.assert_status(200);
        }
    }
    let expected_new = 4 * 3 + 4 * 3 * 2;
    assert_eq!(session_ids.len(), expected_new);
    session_ids.sort();
    session_ids.dedup();
    assert_eq!(session_ids.len(), expected_new, "distinct session ids");

    for &c in &clients {
        let list = s.get_as(c, &format!("/api/sessions?user_id={c}")).await.json();
        let list = list.as_array().unwrap();
        assert_eq!(list.len(), 3 + 3 * 2, "client {c}");
        let coached = list
            .iter()
            .filter(|x| x["created_by"].as_i64() != Some(c))
            .count();
        assert_eq!(coached, 6, "client {c} coached sessions");
        for x in list {
            assert_eq!(x["user_id"], c);
            let by = x["created_by"].as_i64().unwrap();
            assert!(by == c || trainers.contains(&by));
        }

        let linked = s.get(&format!("/api/clients/{c}/trainers")).await.json();
        assert_eq!(ids_of(&linked, "id"), {
            let mut v = trainers.clone();
            v.sort();
            v
        });
    }
    for &t in &trainers {
        let linked = s.get(&format!("/api/trainers/{t}/clients")).await.json();
        assert_eq!(linked.as_array().unwrap().len(), 4);
    }

    // Default user only sees their own seeded session (other users' sessions are isolated)
    let own = s.get("/api/sessions").await.json();
    assert_eq!(own.as_array().unwrap().len(), 1);
}

// ---------------------------------------------------------------------------
// Optional phone on users
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn users_can_be_created_with_or_without_phone() {
    let s = TestServer::start().await;

    // With phone (surrounding whitespace is trimmed)
    let r = s
        .post(
            "/api/users",
            json!({ "name": "Tina Trainer", "email": "tina@example.com", "phone": "  +1 604 555 0100 ", "role": "trainer" }),
        )
        .await;
    r.assert_status(201);
    let tina = r.json();
    assert_eq!(tina["phone"], "+1 604 555 0100");
    let tina_id = tina["id"].as_i64().unwrap();

    // Without phone -> null
    let r = s
        .post(
            "/api/users",
            json!({ "name": "Carl Client", "email": "carl@example.com", "role": "client" }),
        )
        .await;
    r.assert_status(201);
    let carl = r.json();
    assert_eq!(carl["phone"], Value::Null);
    let carl_id = carl["id"].as_i64().unwrap();

    // Explicit null and blank phone -> null
    let r = s
        .post(
            "/api/users",
            json!({ "name": "Null Phone", "email": "null@example.com", "phone": null, "role": "client" }),
        )
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["phone"], Value::Null);
    let r = s
        .post(
            "/api/users",
            json!({ "name": "Blank Phone", "email": "blank@example.com", "phone": "   ", "role": "client" }),
        )
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["phone"], Value::Null);
    let dana_id = create_user(&s, "Dana Client", "dana@example.com", "client").await;
    let r = s
        .post(
            "/api/users",
            json!({ "name": "Tom Trainer", "email": "tom@example.com", "phone": "604-555-0199", "role": "trainer" }),
        )
        .await;
    r.assert_status(201);
    let tom_id = r.json()["id"].as_i64().unwrap();

    // GET /api/users returns phone (seeded default client has none)
    let all = s.get("/api/users").await;
    all.assert_status(200);
    let all = all.json();
    let phone_of = |list: &Value, id: i64| -> Value {
        list.as_array()
            .unwrap()
            .iter()
            .find(|u| u["id"].as_i64() == Some(id))
            .unwrap_or_else(|| panic!("user {id} missing"))["phone"]
            .clone()
    };
    assert_eq!(phone_of(&all, 1), Value::Null);
    assert_eq!(phone_of(&all, tina_id), "+1 604 555 0100");
    assert_eq!(phone_of(&all, carl_id), Value::Null);
    assert_eq!(phone_of(&all, tom_id), "604-555-0199");

    let trainers = s.get("/api/users?role=trainer").await.json();
    assert_eq!(phone_of(&trainers, tina_id), "+1 604 555 0100");
    assert_eq!(phone_of(&trainers, tom_id), "604-555-0199");
    let clients = s.get("/api/users?role=client").await.json();
    assert_eq!(phone_of(&clients, carl_id), Value::Null);
    assert_eq!(phone_of(&clients, dana_id), Value::Null);

    // Phone shows up in linked-user listings
    link(&s, tina_id, carl_id, None).await.assert_status(201);
    link(&s, tina_id, dana_id, Some("pending")).await.assert_status(201);
    link(&s, tom_id, carl_id, None).await.assert_status(201);

    let r = s
        .post(
            "/api/users",
            json!({ "name": "Dana Phone", "email": "dana2@example.com", "phone": "778-555-0123", "role": "client" }),
        )
        .await;
    r.assert_status(201);
    let dana2_id = r.json()["id"].as_i64().unwrap();
    link(&s, tina_id, dana2_id, None).await.assert_status(201);

    let list = s.get(&format!("/api/trainers/{tina_id}/clients")).await;
    list.assert_status(200);
    let list = list.json();
    assert_eq!(phone_of(&list, carl_id), Value::Null);
    assert_eq!(phone_of(&list, dana_id), Value::Null);
    assert_eq!(phone_of(&list, dana2_id), "778-555-0123");

    let list = s.get(&format!("/api/clients/{carl_id}/trainers")).await;
    list.assert_status(200);
    let list = list.json();
    assert_eq!(phone_of(&list, tina_id), "+1 604 555 0100");
    assert_eq!(phone_of(&list, tom_id), "604-555-0199");
}

// ---------------------------------------------------------------------------
// Trainer plans
// ---------------------------------------------------------------------------

async fn create_plan(s: &TestServer, trainer: i64, name: &str, per_week: i64, price: i64) -> i64 {
    let r = s
        .post(
            &format!("/api/trainers/{trainer}/plans"),
            json!({ "name": name, "sessions_per_week": per_week, "price_cents": price }),
        )
        .await;
    r.assert_status(201);
    r.json()["id"].as_i64().unwrap()
}

async fn subscribe(s: &TestServer, body: Value) -> Response {
    s.post("/api/subscriptions", body).await
}

async fn subscription(s: &TestServer, id: i64) -> Value {
    let list = s.get("/api/subscriptions").await;
    list.assert_status(200);
    list.json()
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"].as_i64() == Some(id))
        .cloned()
        .unwrap_or_else(|| panic!("subscription {id} missing"))
}

/// Trainer + two actively linked clients, plus one unlinked client.
struct Coaching {
    trainer: i64,
    other_trainer: i64,
    c1: i64,
    c2: i64,
    unlinked: i64,
}

async fn coaching_setup(s: &TestServer) -> Coaching {
    let trainer = create_user(s, "Coach", "coach@example.com", "trainer").await;
    let other_trainer = create_user(s, "Other Coach", "other-coach@example.com", "trainer").await;
    let c1 = create_user(s, "Client One", "c1@example.com", "client").await;
    let c2 = create_user(s, "Client Two", "c2@example.com", "client").await;
    let unlinked = create_user(s, "Unlinked", "unlinked@example.com", "client").await;
    link(s, trainer, c1, None).await.assert_status(201);
    link(s, trainer, c2, None).await.assert_status(201);
    Coaching { trainer, other_trainer, c1, c2, unlinked }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_and_list_trainer_plans() {
    let s = TestServer::start().await;
    let c = coaching_setup(&s).await;

    let r = s
        .post(
            &format!("/api/trainers/{}/plans", c.trainer),
            json!({ "name": "  3x / week  ", "sessions_per_week": 3, "price_cents": 20000 }),
        )
        .await;
    r.assert_status(201);
    let p = r.json();
    assert_eq!(p["trainer_id"], c.trainer);
    assert_eq!(p["name"], "3x / week", "name is trimmed");
    assert_eq!(p["sessions_per_week"], 3);
    assert_eq!(p["price_cents"], 20000);
    assert_eq!(p["billing_interval"], "monthly", "defaults to monthly");
    assert_eq!(p["active"], true);
    assert!(p["created_at"].is_string());
    let p1 = p["id"].as_i64().unwrap();

    let r = s
        .post(
            &format!("/api/trainers/{}/plans", c.trainer),
            json!({ "name": "Weekly drop-in", "sessions_per_week": 1, "price_cents": 0, "billing_interval": "weekly" }),
        )
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["billing_interval"], "weekly");
    assert_eq!(r.json()["price_cents"], 0);
    let p2 = r.json()["id"].as_i64().unwrap();

    let list = s.get(&format!("/api/trainers/{}/plans", c.trainer)).await;
    list.assert_status(200);
    let list = list.json();
    assert_eq!(ids_of(&list, "id"), vec![p1, p2]);
    assert_eq!(list[0]["id"], p1, "ordered by id");

    // Other trainer has no plans
    let list = s.get(&format!("/api/trainers/{}/plans", c.other_trainer)).await;
    list.assert_status(200);
    assert_eq!(list.json().as_array().unwrap().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trainer_plan_validation() {
    let s = TestServer::start().await;
    let c = coaching_setup(&s).await;
    let base = format!("/api/trainers/{}/plans", c.trainer);

    // Missing trainer -> 404, client id -> 400
    s.post("/api/trainers/9999/plans", json!({ "name": "X", "sessions_per_week": 2, "price_cents": 100 }))
        .await
        .assert_status(404);
    s.get("/api/trainers/9999/plans").await.assert_status(404);
    s.post(&format!("/api/trainers/{}/plans", c.c1), json!({ "name": "X", "sessions_per_week": 2, "price_cents": 100 }))
        .await
        .assert_status(400);
    s.get(&format!("/api/trainers/{}/plans", c.c1)).await.assert_status(400);

    // Bad fields -> 400
    for body in [
        json!({ "name": "   ", "sessions_per_week": 2, "price_cents": 100 }),
        json!({ "name": "X", "sessions_per_week": 0, "price_cents": 100 }),
        json!({ "name": "X", "sessions_per_week": -1, "price_cents": 100 }),
        json!({ "name": "X", "sessions_per_week": 2, "price_cents": -5 }),
        json!({ "name": "X", "sessions_per_week": 2, "price_cents": 100, "billing_interval": "yearly" }),
    ] {
        s.post(&base, body.clone()).await.assert_status(400);
    }
    let r = s.post(&base, json!({ "sessions_per_week": 2, "price_cents": 100 })).await;
    assert!((400..500).contains(&r.status), "missing name -> 4xx, got {}", r.status);

    let list = s.get(&base).await.json();
    assert_eq!(list.as_array().unwrap().len(), 0, "nothing inserted");
}

// ---------------------------------------------------------------------------
// Subscriptions & discounts
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reusable_plan_with_various_discounts() {
    let s = TestServer::start().await;
    let c = coaching_setup(&s).await;
    let c3 = create_user(&s, "Client Three", "c3@example.com", "client").await;
    let c4 = create_user(&s, "Client Four", "c4@example.com", "client").await;
    link(&s, c.trainer, c3, None).await.assert_status(201);
    link(&s, c.trainer, c4, None).await.assert_status(201);

    // One reusable plan: $200.00/month, 3 sessions/week
    let plan = create_plan(&s, c.trainer, "3x / week", 3, 20000).await;

    let cases = [
        (c.c1, json!({ "plan_id": plan, "client_id": c.c1 }), 0.0, 0, 20000),
        (c.c2, json!({ "plan_id": plan, "client_id": c.c2, "discount_percent": 20.0 }), 20.0, 0, 16000),
        (c3, json!({ "plan_id": plan, "client_id": c3, "discount_cents": 5000 }), 0.0, 5000, 15000),
        // 20% -> 16000, minus 5000 -> 11000
        (c4, json!({ "plan_id": plan, "client_id": c4, "discount_percent": 20.0, "discount_cents": 5000, "ends_at": "2027-06-30" }), 20.0, 5000, 11000),
    ];
    let mut sub_ids = Vec::new();
    for (client, body, pct, cents, expected) in cases {
        let r = subscribe(&s, body).await;
        r.assert_status(201);
        let v = r.json();
        assert_eq!(v["plan_id"], plan);
        assert_eq!(v["trainer_id"], c.trainer);
        assert_eq!(v["client_id"], client);
        assert_eq!(v["sessions_per_week"], 3);
        assert_eq!(v["base_price_cents"], 20000);
        assert_eq!(v["discount_percent"].as_f64().unwrap(), pct);
        assert_eq!(v["discount_cents"], cents);
        assert_eq!(v["final_price_cents"], expected, "client {client}");
        assert_eq!(v["billing_interval"], "monthly");
        assert_eq!(v["status"], "active");
        assert!(v["started_at"].is_string());
        assert_eq!(v["sessions_used_this_week"], 0);
        assert_eq!(v["sessions_remaining_this_week"], 3);
        sub_ids.push(v["id"].as_i64().unwrap());
    }
    assert_eq!(subscription(&s, sub_ids[3]).await["ends_at"], "2027-06-30");
    assert_eq!(subscription(&s, sub_ids[0]).await["ends_at"], Value::Null);

    // Percent rounding to nearest cent: 3333 * 0.85 = 2833.05 -> 2833
    let odd_plan = create_plan(&s, c.trainer, "Odd", 2, 3333).await;
    let r = subscribe(&s, json!({ "plan_id": odd_plan, "client_id": c.c1, "discount_percent": 15.0 })).await;
    r.assert_status(201);
    assert_eq!(r.json()["final_price_cents"], 2833);
    // 101 * 0.5 = 50.5 -> rounds half away from zero -> 51
    let half_plan = create_plan(&s, c.trainer, "Half", 1, 101).await;
    let r = subscribe(&s, json!({ "plan_id": half_plan, "client_id": c.c1, "discount_percent": 50.0 })).await;
    r.assert_status(201);
    assert_eq!(r.json()["final_price_cents"], 51);

    // Clamped at 0 when discounts exceed the price
    let r = subscribe(&s, json!({ "plan_id": plan, "client_id": c.c1, "discount_cents": 99999 })).await;
    r.assert_status(201);
    assert_eq!(r.json()["final_price_cents"], 0);
    let r = subscribe(&s, json!({ "plan_id": plan, "client_id": c.c1, "discount_percent": 50.0, "discount_cents": 10000 })).await;
    r.assert_status(201);
    assert_eq!(r.json()["final_price_cents"], 0);
    // 100% off
    let r = subscribe(&s, json!({ "plan_id": plan, "client_id": c.c2, "discount_percent": 100.0 })).await;
    r.assert_status(201);
    assert_eq!(r.json()["final_price_cents"], 0);

    // The plan itself is unchanged and reusable
    let plans = s.get(&format!("/api/trainers/{}/plans", c.trainer)).await.json();
    let p = plans.as_array().unwrap().iter().find(|p| p["id"] == plan).unwrap().clone();
    assert_eq!(p["price_cents"], 20000);

    // Listing filters, newest first
    let all = s.get("/api/subscriptions").await.json();
    let all_ids: Vec<i64> = all.as_array().unwrap().iter().map(|x| x["id"].as_i64().unwrap()).collect();
    let mut sorted = all_ids.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(all_ids, sorted, "ordered by id DESC");
    assert_eq!(all_ids.len(), 9);

    let by_client = s.get(&format!("/api/subscriptions?client_id={}", c.c2)).await.json();
    assert_eq!(by_client.as_array().unwrap().len(), 2);
    for x in by_client.as_array().unwrap() {
        assert_eq!(x["client_id"], c.c2);
    }
    let by_trainer = s.get(&format!("/api/subscriptions?trainer_id={}", c.other_trainer)).await.json();
    assert_eq!(by_trainer.as_array().unwrap().len(), 0);
    let both = s
        .get(&format!("/api/subscriptions?trainer_id={}&client_id={}", c.trainer, c4))
        .await
        .json();
    assert_eq!(both.as_array().unwrap().len(), 1);
    assert_eq!(both[0]["client_id"], c4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subscription_validation() {
    let s = TestServer::start().await;
    let c = coaching_setup(&s).await;
    let plan = create_plan(&s, c.trainer, "Plan", 2, 10000).await;
    let pending_client = create_user(&s, "Pending", "pending@example.com", "client").await;
    let ended_client = create_user(&s, "Ended", "ended@example.com", "client").await;
    link(&s, c.trainer, pending_client, Some("pending")).await.assert_status(201);
    link(&s, c.trainer, ended_client, Some("ended")).await.assert_status(201);

    // Invalid discounts -> 400
    for body in [
        json!({ "plan_id": plan, "client_id": c.c1, "discount_percent": -1.0 }),
        json!({ "plan_id": plan, "client_id": c.c1, "discount_percent": 100.5 }),
        json!({ "plan_id": plan, "client_id": c.c1, "discount_cents": -100 }),
    ] {
        subscribe(&s, body).await.assert_status(400);
    }

    // Missing plan / client -> 404
    subscribe(&s, json!({ "plan_id": 9999, "client_id": c.c1 })).await.assert_status(404);
    subscribe(&s, json!({ "plan_id": plan, "client_id": 9999 })).await.assert_status(404);

    // Trainer as client -> 400
    subscribe(&s, json!({ "plan_id": plan, "client_id": c.other_trainer })).await.assert_status(400);

    // Not actively linked -> 403
    for client in [c.unlinked, pending_client, ended_client] {
        subscribe(&s, json!({ "plan_id": plan, "client_id": client })).await.assert_status(403);
    }

    let all = s.get("/api/subscriptions").await.json();
    assert_eq!(all.as_array().unwrap().len(), 0, "failed subscriptions insert nothing");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn patch_subscription_discount_and_status() {
    let s = TestServer::start().await;
    let c = coaching_setup(&s).await;
    let plan = create_plan(&s, c.trainer, "Plan", 4, 20000).await;
    let r = subscribe(&s, json!({ "plan_id": plan, "client_id": c.c1 })).await;
    r.assert_status(201);
    let sub = r.json()["id"].as_i64().unwrap();
    let url = format!("/api/subscriptions/{sub}");

    // Add a percent discount
    let r = s.patch(&url, json!({ "discount_percent": 25.0 })).await;
    r.assert_status(200);
    let v = r.json();
    assert_eq!(v["discount_percent"], 25.0);
    assert_eq!(v["final_price_cents"], 15000);
    assert_eq!(v["status"], "active");

    // Add a flat discount on top
    let r = s.patch(&url, json!({ "discount_cents": 1000 })).await;
    r.assert_status(200);
    let v = r.json();
    assert_eq!(v["discount_percent"], 25.0, "percent preserved");
    assert_eq!(v["discount_cents"], 1000);
    assert_eq!(v["final_price_cents"], 14000);

    // Pause, set end date
    let r = s.patch(&url, json!({ "status": "paused", "ends_at": "2027-01-31" })).await;
    r.assert_status(200);
    let v = r.json();
    assert_eq!(v["status"], "paused");
    assert_eq!(v["ends_at"], "2027-01-31");
    assert_eq!(v["final_price_cents"], 14000);
    assert_eq!(v["sessions_remaining_this_week"], 4);

    // Reactivate, then cancel; remove discounts
    s.patch(&url, json!({ "status": "active" })).await.assert_status(200);
    let r = s
        .patch(&url, json!({ "status": "canceled", "discount_percent": 0.0, "discount_cents": 0 }))
        .await;
    r.assert_status(200);
    let v = r.json();
    assert_eq!(v["status"], "canceled");
    assert_eq!(v["final_price_cents"], 20000);

    // Empty patch changes nothing
    let r = s.patch(&url, json!({})).await;
    r.assert_status(200);
    assert_eq!(r.json()["status"], "canceled");

    // Persisted
    let v = subscription(&s, sub).await;
    assert_eq!(v["status"], "canceled");
    assert_eq!(v["ends_at"], "2027-01-31");
    assert_eq!(v["final_price_cents"], 20000);

    // Invalid status / discounts -> 400 and no change
    s.patch(&url, json!({ "status": "expired" })).await.assert_status(400);
    s.patch(&url, json!({ "discount_percent": 150.0 })).await.assert_status(400);
    s.patch(&url, json!({ "discount_cents": -1 })).await.assert_status(400);
    let v = subscription(&s, sub).await;
    assert_eq!(v["status"], "canceled");
    assert_eq!(v["discount_percent"], 0.0);

    // Missing subscription -> 404
    s.patch("/api/subscriptions/9999", json!({ "status": "paused" })).await.assert_status(404);
}

// ---------------------------------------------------------------------------
// Supervised sessions & weekly usage
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn supervised_sessions_consume_weekly_quota_solo_sessions_do_not() {
    let s = TestServer::start().await;
    let c = coaching_setup(&s).await;
    let plan = create_plan(&s, c.trainer, "2x / week", 2, 12000).await;
    let r = subscribe(&s, json!({ "plan_id": plan, "client_id": c.c1 })).await;
    r.assert_status(201);
    let sub = r.json()["id"].as_i64().unwrap();

    // Seeded session is solo
    let seeded = s.get("/api/sessions/1").await.json();
    assert_eq!(seeded["subscription_id"], Value::Null);
    assert_eq!(seeded["supervised"], false);

    // Trainer logs a supervised session for the client
    let r = s
        .post_as(c.trainer, "/api/sessions", json!({ "title": "Supervised 1", "user_id": c.c1, "created_by": c.trainer, "subscription_id": sub }))
        .await;
    r.assert_status(201);
    let v = r.json();
    assert_eq!(v["subscription_id"], sub);
    assert_eq!(v["supervised"], true);
    assert_eq!(v["user_id"], c.c1);
    assert_eq!(v["created_by"], c.trainer);
    let sup1 = v["id"].as_i64().unwrap();

    let v = subscription(&s, sub).await;
    assert_eq!(v["sessions_used_this_week"], 1);
    assert_eq!(v["sessions_remaining_this_week"], 1);

    // Solo sessions by the same client do not consume the quota
    let r = s.post_as(c.c1, "/api/sessions", json!({ "title": "Solo", "user_id": c.c1 })).await;
    r.assert_status(201);
    assert_eq!(r.json()["subscription_id"], Value::Null);
    assert_eq!(r.json()["supervised"], false);
    // Trainer-created session without subscription_id is not supervised either
    s.post_as(c.trainer, "/api/sessions", json!({ "title": "Coach note, no sub", "user_id": c.c1, "created_by": c.trainer }))
        .await
        .assert_status(201);
    let v = subscription(&s, sub).await;
    assert_eq!(v["sessions_used_this_week"], 1);

    // Client logs their own supervised session
    let r = s.post_as(c.c1, "/api/sessions", json!({ "title": "Supervised 2", "user_id": c.c1, "subscription_id": sub })).await;
    r.assert_status(201);
    assert_eq!(r.json()["created_by"], c.c1);
    assert_eq!(r.json()["supervised"], true);

    let v = subscription(&s, sub).await;
    assert_eq!(v["sessions_used_this_week"], 2);
    assert_eq!(v["sessions_remaining_this_week"], 0);

    // Over quota is still recorded; remaining stays clamped at 0
    s.post_as(c.c1, "/api/sessions", json!({ "title": "Supervised 3", "user_id": c.c1, "subscription_id": sub }))
        .await
        .assert_status(201);
    let v = subscription(&s, sub).await;
    assert_eq!(v["sessions_used_this_week"], 3);
    assert_eq!(v["sessions_remaining_this_week"], 0);

    // Detail view shows supervision (visible to the client owner and the authoring trainer)
    let d = s.get_as(c.c1, &format!("/api/sessions/{sup1}")).await.json();
    assert_eq!(d["subscription_id"], sub);
    assert_eq!(d["supervised"], true);

    // Listing shows it too; blocks/sets still work on supervised sessions
    let block = s
        .post_as(
            c.trainer,
            &format!("/api/sessions/{sup1}/blocks"),
            json!({ "exercise_name": "Bench Press", "block_type": "strength" }),
        )
        .await;
    block.assert_status(201);
    let d = s.get_as(c.trainer, &format!("/api/sessions/{sup1}")).await.json();
    assert_eq!(d["blocks"].as_array().unwrap().len(), 1);
    let list = s.get_as(c.c1, &format!("/api/sessions?user_id={}", c.c1)).await.json();
    let supervised_count = list.as_array().unwrap().iter().filter(|x| x["supervised"] == true).count();
    assert_eq!(supervised_count, 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn supervised_session_validation() {
    let s = TestServer::start().await;
    let c = coaching_setup(&s).await;
    link(&s, c.other_trainer, c.c1, None).await.assert_status(201);
    link(&s, c.other_trainer, c.c2, None).await.assert_status(201);

    let plan = create_plan(&s, c.trainer, "Plan", 3, 9000).await;
    let other_plan = create_plan(&s, c.other_trainer, "Other plan", 3, 9000).await;
    let sub = subscribe(&s, json!({ "plan_id": plan, "client_id": c.c1 })).await.json()["id"].as_i64().unwrap();
    let paused = subscribe(&s, json!({ "plan_id": plan, "client_id": c.c2 })).await.json()["id"].as_i64().unwrap();
    let canceled = subscribe(&s, json!({ "plan_id": other_plan, "client_id": c.c2 })).await.json()["id"].as_i64().unwrap();
    s.patch(&format!("/api/subscriptions/{paused}"), json!({ "status": "paused" })).await.assert_status(200);
    s.patch(&format!("/api/subscriptions/{canceled}"), json!({ "status": "canceled" })).await.assert_status(200);

    let before_c1 = s.get_as(c.c1, "/api/sessions").await.json().as_array().unwrap().len();
    let before_c2 = s.get_as(c.c2, "/api/sessions").await.json().as_array().unwrap().len();

    // Missing subscription -> 404
    s.post_as(c.c1, "/api/sessions", json!({ "title": "X", "user_id": c.c1, "subscription_id": 9999 })).await.assert_status(404);

    // Paused / canceled -> 403
    s.post_as(c.c2, "/api/sessions", json!({ "title": "X", "user_id": c.c2, "subscription_id": paused })).await.assert_status(403);
    s.post_as(c.c2, "/api/sessions", json!({ "title": "X", "user_id": c.c2, "subscription_id": canceled })).await.assert_status(403);

    // Wrong client -> 403
    s.post_as(c.c2, "/api/sessions", json!({ "title": "X", "user_id": c.c2, "subscription_id": sub })).await.assert_status(403);

    // Wrong trainer: other_trainer is actively linked to c1, but the subscription is with c.trainer
    s.post_as(c.other_trainer, "/api/sessions", json!({ "title": "X", "user_id": c.c1, "created_by": c.other_trainer, "subscription_id": sub }))
        .await
        .assert_status(403);

    // Right trainer works
    s.post_as(c.trainer, "/api/sessions", json!({ "title": "OK", "user_id": c.c1, "created_by": c.trainer, "subscription_id": sub }))
        .await
        .assert_status(201);

    // Reactivating the paused subscription allows supervised sessions again
    s.patch(&format!("/api/subscriptions/{paused}"), json!({ "status": "active" })).await.assert_status(200);
    s.post_as(c.c2, "/api/sessions", json!({ "title": "Back", "user_id": c.c2, "subscription_id": paused })).await.assert_status(201);

    assert_eq!(s.get_as(c.c1, "/api/sessions").await.json().as_array().unwrap().len(), before_c1 + 1);
    assert_eq!(s.get_as(c.c2, "/api/sessions").await.json().as_array().unwrap().len(), before_c2 + 1);

    assert_eq!(subscription(&s, sub).await["sessions_used_this_week"], 1);
    assert_eq!(subscription(&s, paused).await["sessions_used_this_week"], 1);
    assert_eq!(subscription(&s, canceled).await["sessions_used_this_week"], 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sessions_older_than_this_week_do_not_count() {
    let s = TestServer::start().await;
    let c = coaching_setup(&s).await;
    let plan = create_plan(&s, c.trainer, "Plan", 3, 9000).await;
    let sub = subscribe(&s, json!({ "plan_id": plan, "client_id": c.c1 })).await.json()["id"].as_i64().unwrap();

    s.post_as(c.c1, "/api/sessions", json!({ "title": "This week", "user_id": c.c1, "subscription_id": sub })).await.assert_status(201);
    let old = s.post_as(c.c1, "/api/sessions", json!({ "title": "Old", "user_id": c.c1, "subscription_id": sub })).await;
    old.assert_status(201);
    let old_id = old.json()["id"].as_i64().unwrap();
    assert_eq!(subscription(&s, sub).await["sessions_used_this_week"], 2);

    // Backdate one supervised session by 30 days directly in the temp DB
    let conn = rusqlite::Connection::open(&s.db_path).unwrap();
    conn.execute(
        "UPDATE sessions SET created_at = datetime('now', '-30 days') WHERE id = ?1",
        [old_id],
    )
    .unwrap();
    drop(conn);

    let v = subscription(&s, sub).await;
    assert_eq!(v["sessions_used_this_week"], 1);
    assert_eq!(v["sessions_remaining_this_week"], 2);
}

// ---------------------------------------------------------------------------
// Concurrency: subscriptions & supervised sessions
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_supervised_sessions_and_subscription_updates() {
    let s = TestServer::start().await;
    let c = coaching_setup(&s).await;
    let plan = create_plan(&s, c.trainer, "Plan", 5, 20000).await;
    let sub1 = subscribe(&s, json!({ "plan_id": plan, "client_id": c.c1 })).await.json()["id"].as_i64().unwrap();
    let sub2 = subscribe(&s, json!({ "plan_id": plan, "client_id": c.c2 })).await.json()["id"].as_i64().unwrap();

    let mut tasks: Vec<JoinHandle<Response>> = Vec::new();

    // 15 supervised sessions for sub1 (trainer-created), 15 solo for c1
    let trainer_cookie = s.cookie_for(c.trainer);
    let c1_cookie = s.cookie_for(c.c1);
    let c2_cookie = s.cookie_for(c.c2);
    for n in 0..15 {
        let addr = s.addr;
        let (client, trainer) = (c.c1, c.trainer);
        let tc = trainer_cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "POST", "/api/sessions", Some(json!({ "title": format!("sup {n}"), "user_id": client, "created_by": trainer, "subscription_id": sub1 })), Some(&tc)).await
        }));
        let addr = s.addr;
        let client = c.c1;
        let cc = c1_cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "POST", "/api/sessions", Some(json!({ "title": format!("solo {n}"), "user_id": client })), Some(&cc)).await
        }));
    }
    // 7 supervised sessions for sub2 (client-created)
    for n in 0..7 {
        let addr = s.addr;
        let client = c.c2;
        let cc = c2_cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "POST", "/api/sessions", Some(json!({ "title": format!("sup2 {n}"), "user_id": client, "subscription_id": sub2 })), Some(&cc)).await
        }));
    }
    // Concurrent subscription reads and discount updates on sub1
    for i in 0..10 {
        let addr = s.addr;
        let sc = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "GET", &format!("/api/subscriptions?client_id={}", 0), None, Some(&sc)).await
        }));
        let addr = s.addr;
        let sc = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "PATCH", &format!("/api/subscriptions/{sub1}"), Some(json!({ "discount_percent": (i * 5) as f64 })), Some(&sc)).await
        }));
    }
    // Concurrent plan creates for the same trainer
    for n in 0..5 {
        let addr = s.addr;
        let trainer = c.trainer;
        let sc = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "POST", &format!("/api/trainers/{trainer}/plans"), Some(json!({ "name": format!("P{n}"), "sessions_per_week": 1, "price_cents": 100 })), Some(&sc)).await
        }));
    }
    // Concurrent subscriptions of c2 to the same plan
    for _ in 0..5 {
        let addr = s.addr;
        let client = c.c2;
        let sc = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "POST", "/api/subscriptions", Some(json!({ "plan_id": plan, "client_id": client, "discount_cents": 100 })), Some(&sc)).await
        }));
    }

    let mut created_sessions = Vec::new();
    for t in tasks {
        let r = t.await.expect("task panicked");
        assert!(r.status == 200 || r.status == 201, "unexpected {} {:?}", r.status, r.body);
        let v = r.json();
        if r.status == 201 {
            if let Some(id) = v.get("subscription_id") {
                created_sessions.push((v["id"].as_i64().unwrap(), id.clone()));
            }
        }
    }
    let mut created_ids: Vec<i64> = created_sessions.iter().map(|(id, _)| *id).collect();
    created_ids.sort();
    created_ids.dedup();
    assert_eq!(created_ids.len(), 15 + 15 + 7, "distinct session ids");

    let v1 = subscription(&s, sub1).await;
    assert_eq!(v1["sessions_used_this_week"], 15);
    assert_eq!(v1["sessions_remaining_this_week"], 0);
    let pct = v1["discount_percent"].as_f64().unwrap();
    assert!((0.0..=45.0).contains(&pct) && (pct % 5.0) == 0.0, "pct {pct}");
    let expected_final = (20000.0 * (1.0 - pct / 100.0)).round() as i64;
    assert_eq!(v1["final_price_cents"], expected_final, "final price consistent with stored discount");

    let v2 = subscription(&s, sub2).await;
    assert_eq!(v2["sessions_used_this_week"], 7);
    assert_eq!(v2["sessions_remaining_this_week"], 0);

    // c1's sessions: 15 supervised + 15 solo
    let list = s.get_as(c.c1, &format!("/api/sessions?user_id={}", c.c1)).await.json();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 30);
    assert_eq!(list.iter().filter(|x| x["subscription_id"] == sub1).count(), 15);
    assert_eq!(list.iter().filter(|x| x["supervised"] == false).count(), 15);

    let plans = s.get(&format!("/api/trainers/{}/plans", c.trainer)).await.json();
    assert_eq!(plans.as_array().unwrap().len(), 6);
    let subs = s.get(&format!("/api/subscriptions?client_id={}", c.c2)).await.json();
    assert_eq!(subs.as_array().unwrap().len(), 6, "1 original + 5 concurrent");
    for x in subs.as_array().unwrap() {
        if x["id"] != sub2 {
            assert_eq!(x["final_price_cents"], 19900);
        }
    }
}

// ---------------------------------------------------------------------------
// Scheduling: calendar sharing, slots, recurring times, bookings
// ---------------------------------------------------------------------------

/// Trainer with 4 actively linked clients (a, b, c, d) and 1 unlinked client.
struct Sched {
    trainer: i64,
    a: i64,
    b: i64,
    c: i64,
    d: i64,
    unlinked: i64,
    links: Vec<i64>,
}

async fn sched_setup(s: &TestServer) -> Sched {
    let trainer = create_user(s, "Coach", "coach@example.com", "trainer").await;
    let mut clients = Vec::new();
    let mut links = Vec::new();
    for name in ["a", "b", "c", "d"] {
        let id = create_user(s, &format!("Client {name}"), &format!("{name}@example.com"), "client").await;
        let r = link(s, trainer, id, None).await;
        r.assert_status(201);
        links.push(r.json()["id"].as_i64().unwrap());
        clients.push(id);
    }
    let unlinked = create_user(s, "Unlinked", "unlinked@example.com", "client").await;
    Sched { trainer, a: clients[0], b: clients[1], c: clients[2], d: clients[3], unlinked, links }
}

async fn share_calendar(s: &TestServer, link_id: i64, shared: bool) {
    s.patch(&format!("/api/trainer-clients/{link_id}"), json!({ "calendar_shared": shared }))
        .await
        .assert_status(200);
}

async fn make_slot(s: &TestServer, trainer: i64, start: &str, end: &str, capacity: Option<i64>) -> i64 {
    let mut body = json!({ "starts_at": start, "ends_at": end });
    if let Some(c) = capacity {
        body["capacity"] = json!(c);
    }
    let r = s.post(&format!("/api/trainers/{trainer}/slots"), body).await;
    r.assert_status(201);
    r.json()["id"].as_i64().unwrap()
}

async fn book(s: &TestServer, slot: i64, body: Value) -> Response {
    s.post(&format!("/api/slots/{slot}/bookings"), body).await
}

/// Trainer books a client directly (confirmed).
async fn trainer_book(s: &TestServer, slot: i64, trainer: i64, client: i64) -> i64 {
    let r = book(s, slot, json!({ "client_id": client, "booked_by": trainer })).await;
    r.assert_status(201);
    assert_eq!(r.json()["status"], "confirmed");
    r.json()["id"].as_i64().unwrap()
}

async fn act(s: &TestServer, booking: i64, action: &str, actor: i64) -> Response {
    s.patch(&format!("/api/bookings/{booking}"), json!({ "action": action, "actor_id": actor }))
        .await
}

async fn trainer_calendar(s: &TestServer, trainer: i64) -> Value {
    let r = s.get(&format!("/api/trainers/{trainer}/calendar")).await;
    r.assert_status(200);
    r.json()
}

fn slot_in(calendar: &Value, slot_id: i64) -> Value {
    calendar
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"].as_i64() == Some(slot_id))
        .cloned()
        .unwrap_or_else(|| panic!("slot {slot_id} not in calendar"))
}

fn booking_status(booking_id: i64, db_path: &std::path::Path) -> String {
    let conn = rusqlite::Connection::open(db_path).unwrap();
    conn.query_row("SELECT status FROM slot_bookings WHERE id = ?1", [booking_id], |r| r.get(0))
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calendar_sharing_toggle_and_client_privacy() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;

    // New links default to not shared
    let clients = s.get(&format!("/api/trainers/{}/clients", sc.trainer)).await.json();
    for c in clients.as_array().unwrap() {
        assert_eq!(c["calendar_shared"], false);
    }

    let slot1 = make_slot(&s, sc.trainer, "2027-01-04T09:00:00", "2027-01-04T10:00:00", Some(3)).await;
    let slot2 = make_slot(&s, sc.trainer, "2027-01-05T09:00:00", "2027-01-05T10:00:00", None).await;

    // Unshared -> client cannot view calendar
    s.get(&format!("/api/trainers/{}/calendar?viewer_id={}", sc.trainer, sc.a))
        .await
        .assert_status(403);
    // Unlinked viewer -> 403
    s.get(&format!("/api/trainers/{}/calendar?viewer_id={}", sc.trainer, sc.unlinked))
        .await
        .assert_status(403);

    // Share with a and b via PATCH
    let r = s
        .patch(&format!("/api/trainer-clients/{}", sc.links[0]), json!({ "calendar_shared": true }))
        .await;
    r.assert_status(200);
    assert_eq!(r.json()["calendar_shared"], true);
    assert_eq!(r.json()["status"], "active");
    share_calendar(&s, sc.links[1], true).await;

    let clients = s.get(&format!("/api/trainers/{}/clients", sc.trainer)).await.json();
    for c in clients.as_array().unwrap() {
        let shared = c["id"] == sc.a || c["id"] == sc.b;
        assert_eq!(c["calendar_shared"], shared);
    }
    let trainers = s.get(&format!("/api/clients/{}/trainers", sc.a)).await.json();
    assert_eq!(trainers[0]["calendar_shared"], true);

    // PATCH validation
    s.patch("/api/trainer-clients/9999", json!({ "calendar_shared": true })).await.assert_status(404);
    s.patch(&format!("/api/trainer-clients/{}", sc.links[0]), json!({ "status": "bogus" })).await.assert_status(400);

    // Link created with calendar_shared: true
    let other_trainer = create_user(&s, "Other", "other@example.com", "trainer").await;
    let r = s
        .post("/api/trainer-clients", json!({ "trainer_id": other_trainer, "client_id": sc.a, "calendar_shared": true }))
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["calendar_shared"], true);

    // Bookings: a confirmed by trainer, b pending request, c confirmed by trainer
    let ba = trainer_book(&s, slot1, sc.trainer, sc.a).await;
    let bb = book(&s, slot1, json!({ "client_id": sc.b })).await;
    bb.assert_status(201);
    assert_eq!(bb.json()["status"], "pending_approval");
    trainer_book(&s, slot1, sc.trainer, sc.c).await;

    // Trainer view (no viewer, or viewer = trainer)
    for path in [
        format!("/api/trainers/{}/calendar", sc.trainer),
        format!("/api/trainers/{}/calendar?viewer_id={}", sc.trainer, sc.trainer),
    ] {
        let cal = s.get(&path).await;
        cal.assert_status(200);
        let cal = cal.json();
        assert_eq!(cal.as_array().unwrap().len(), 2);
        assert_eq!(cal[0]["id"], slot1, "ordered by start time");
        let v = slot_in(&cal, slot1);
        assert_eq!(v["capacity"], 3);
        assert_eq!(v["confirmed_count"], 2);
        assert_eq!(v["pending_count"], 1);
        assert_eq!(v["spots_remaining"], 1);
        assert_eq!(v["available"], true);
        let bookings = v["bookings"].as_array().expect("trainer sees bookings");
        assert_eq!(bookings.len(), 3);
        assert!(v.get("my_booking").is_none());
    }

    // Client a view: privacy-safe
    let r = s.get(&format!("/api/trainers/{}/calendar?viewer_id={}", sc.trainer, sc.a)).await;
    r.assert_status(200);
    let cal = r.json();
    let v = slot_in(&cal, slot1);
    assert!(v.get("bookings").is_none(), "client view must not expose other clients' bookings");
    assert!(v.get("pending_count").is_none());
    assert_eq!(v["capacity"], 3);
    assert_eq!(v["confirmed_count"], 2);
    assert_eq!(v["spots_remaining"], 1);
    assert_eq!(v["available"], true);
    assert_eq!(v["my_booking"]["id"], ba);
    assert_eq!(v["my_booking"]["client_id"], sc.a);
    assert_eq!(v["my_booking"]["status"], "confirmed");
    let v2 = slot_in(&cal, slot2);
    assert_eq!(v2["capacity"], 1, "capacity defaults to 1");
    assert_eq!(v2["my_booking"], Value::Null);
    assert!(!serde_json::to_string(&cal).unwrap().contains(&format!("\"client_id\":{}", sc.c)),
        "other client's id leaked into client view");

    // Client b sees own pending booking
    let cal = s.get(&format!("/api/trainers/{}/calendar?viewer_id={}", sc.trainer, sc.b)).await.json();
    let v = slot_in(&cal, slot1);
    assert_eq!(v["my_booking"]["status"], "pending_approval");
    assert!(v.get("bookings").is_none());

    // Range filters: from inclusive, to exclusive
    let cal = s
        .get(&format!("/api/trainers/{}/calendar?from=2027-01-05T00:00:00&to=2027-01-06T00:00:00", sc.trainer))
        .await
        .json();
    assert_eq!(ids_of(&cal, "id"), vec![slot2]);

    // Ending the relationship or unsharing revokes calendar access
    share_calendar(&s, sc.links[1], false).await;
    s.get(&format!("/api/trainers/{}/calendar?viewer_id={}", sc.trainer, sc.b)).await.assert_status(403);
    s.patch(&format!("/api/trainer-clients/{}", sc.links[0]), json!({ "status": "ended" })).await.assert_status(200);
    s.get(&format!("/api/trainers/{}/calendar?viewer_id={}", sc.trainer, sc.a)).await.assert_status(403);

    // Calendar of missing / non-trainer
    s.get("/api/trainers/9999/calendar").await.assert_status(404);
    s.get(&format!("/api/trainers/{}/calendar", sc.c)).await.assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn slot_creation_validation() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let url = format!("/api/trainers/{}/slots", sc.trainer);

    s.post("/api/trainers/9999/slots", json!({ "starts_at": "2027-01-04T09:00:00", "ends_at": "2027-01-04T10:00:00" }))
        .await
        .assert_status(404);
    s.post(&format!("/api/trainers/{}/slots", sc.a), json!({ "starts_at": "2027-01-04T09:00:00", "ends_at": "2027-01-04T10:00:00" }))
        .await
        .assert_status(400);
    for body in [
        json!({ "starts_at": "2027-01-04T10:00:00", "ends_at": "2027-01-04T09:00:00" }),
        json!({ "starts_at": "2027-01-04T10:00:00", "ends_at": "2027-01-04T10:00:00" }),
        json!({ "starts_at": "", "ends_at": "2027-01-04T10:00:00" }),
        json!({ "starts_at": "2027-01-04T09:00:00", "ends_at": "2027-01-04T10:00:00", "capacity": 0 }),
        json!({ "starts_at": "2027-01-04T09:00:00", "ends_at": "2027-01-04T10:00:00", "capacity": -2 }),
    ] {
        s.post(&url, body).await.assert_status(400);
    }
    let r = s.post(&url, json!({ "starts_at": "2027-01-04T09:00:00", "ends_at": "2027-01-04T10:00:00" })).await;
    r.assert_status(201);
    let v = r.json();
    assert_eq!(v["capacity"], 1);
    assert_eq!(v["status"], "open");
    assert_eq!(v["spots_remaining"], 1);
    assert_eq!(v["available"], true);
    assert_eq!(v["bookings"].as_array().unwrap().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn multi_client_slot_holds_several_clients() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let slot = make_slot(&s, sc.trainer, "2027-01-06T18:00:00", "2027-01-06T19:00:00", Some(3)).await;

    trainer_book(&s, slot, sc.trainer, sc.a).await;
    trainer_book(&s, slot, sc.trainer, sc.b).await;
    let v = slot_in(&trainer_calendar(&s, sc.trainer).await, slot);
    assert_eq!(v["confirmed_count"], 2);
    assert_eq!(v["spots_remaining"], 1);

    // Duplicate active booking by same client -> 409
    book(&s, slot, json!({ "client_id": sc.a, "booked_by": sc.trainer })).await.assert_status(409);

    trainer_book(&s, slot, sc.trainer, sc.c).await;
    let v = slot_in(&trainer_calendar(&s, sc.trainer).await, slot);
    assert_eq!(v["confirmed_count"], 3);
    assert_eq!(v["spots_remaining"], 0);
    assert_eq!(v["available"], false);

    // Full -> 409 for trainer and client requests
    book(&s, slot, json!({ "client_id": sc.d, "booked_by": sc.trainer })).await.assert_status(409);
    share_calendar(&s, sc.links[3], true).await;
    book(&s, slot, json!({ "client_id": sc.d })).await.assert_status(409);

    // Unlinked client -> 403; client request without shared calendar -> 403
    book(&s, slot, json!({ "client_id": sc.unlinked, "booked_by": sc.trainer })).await.assert_status(403);

    // Missing slot -> 404
    book(&s, 9999, json!({ "client_id": sc.a, "booked_by": sc.trainer })).await.assert_status(404);

    let v = slot_in(&trainer_calendar(&s, sc.trainer).await, slot);
    let clients: Vec<i64> = v["bookings"].as_array().unwrap().iter().map(|b| b["client_id"].as_i64().unwrap()).collect();
    assert_eq!(clients, vec![sc.a, sc.b, sc.c]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn client_requests_need_approval_and_decline_or_cancel() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let slot = make_slot(&s, sc.trainer, "2027-01-07T07:00:00", "2027-01-07T08:00:00", Some(2)).await;

    // Client self-booking requires shared calendar
    book(&s, slot, json!({ "client_id": sc.a })).await.assert_status(403);
    share_calendar(&s, sc.links[0], true).await;
    share_calendar(&s, sc.links[1], true).await;

    let r = book(&s, slot, json!({ "client_id": sc.a })).await;
    r.assert_status(201);
    assert_eq!(r.json()["status"], "pending_approval");
    let pa = r.json()["id"].as_i64().unwrap();

    // Pending does not consume capacity
    let v = slot_in(&trainer_calendar(&s, sc.trainer).await, slot);
    assert_eq!(v["confirmed_count"], 0);
    assert_eq!(v["pending_count"], 1);

    // Same client requesting again -> 409
    book(&s, slot, json!({ "client_id": sc.a })).await.assert_status(409);

    // Only the trainer can approve/decline
    act(&s, pa, "approve", sc.a).await.assert_status(403);
    act(&s, pa, "decline", sc.b).await.assert_status(403);
    act(&s, pa, "reschedule", sc.trainer).await.assert_status(400);
    act(&s, 9999, "approve", sc.trainer).await.assert_status(404);

    let r = act(&s, pa, "approve", sc.trainer).await;
    r.assert_status(200);
    assert_eq!(r.json()["status"], "confirmed");
    // Approving twice -> 400
    act(&s, pa, "approve", sc.trainer).await.assert_status(400);
    act(&s, pa, "decline", sc.trainer).await.assert_status(400);

    // Decline a request
    let pb = book(&s, slot, json!({ "client_id": sc.b })).await.json()["id"].as_i64().unwrap();
    let r = act(&s, pb, "decline", sc.trainer).await;
    r.assert_status(200);
    assert_eq!(r.json()["status"], "declined");
    act(&s, pb, "cancel", sc.b).await.assert_status(400);

    // Client cancel frees a spot
    let pc = book(&s, slot, json!({ "client_id": sc.b })).await; // declined before, can request again
    pc.assert_status(201);
    let pc = pc.json()["id"].as_i64().unwrap();
    act(&s, pc, "approve", sc.trainer).await.assert_status(200);
    let v = slot_in(&trainer_calendar(&s, sc.trainer).await, slot);
    assert_eq!(v["confirmed_count"], 2);
    assert_eq!(v["available"], false);

    // A third party cannot cancel
    act(&s, pa, "cancel", sc.c).await.assert_status(403);
    let r = act(&s, pa, "cancel", sc.a).await;
    r.assert_status(200);
    assert_eq!(r.json()["status"], "canceled");
    act(&s, pa, "cancel", sc.a).await.assert_status(400);

    let v = slot_in(&trainer_calendar(&s, sc.trainer).await, slot);
    assert_eq!(v["confirmed_count"], 1);
    assert_eq!(v["spots_remaining"], 1);
    assert_eq!(v["available"], true);
    // Trainer view hides canceled/declined bookings
    assert_eq!(v["bookings"].as_array().unwrap().len(), 1);

    // Trainer can cancel too
    let pd = trainer_book(&s, slot, sc.trainer, sc.c).await;
    act(&s, pd, "cancel", sc.trainer).await.assert_status(200);
    let v = slot_in(&trainer_calendar(&s, sc.trainer).await, slot);
    assert_eq!(v["confirmed_count"], 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recurring_usual_times_generate_week_idempotently() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let url = format!("/api/trainers/{}/recurring-bookings", sc.trainer);

    // Two clients share Monday 07:00 (60 min); one client on Wednesday 18:30 (45 min);
    // one late Sunday session crossing midnight.
    for (client, dow, time, dur) in [
        (sc.a, 0, "07:00", 60),
        (sc.b, 0, "07:00", 60),
        (sc.c, 2, "18:30", 45),
        (sc.d, 6, "23:30", 60),
    ] {
        let r = s
            .post(&url, json!({ "client_id": client, "day_of_week": dow, "start_time": time, "duration_min": dur }))
            .await;
        r.assert_status(201);
        let v = r.json();
        assert_eq!(v["trainer_id"], sc.trainer);
        assert_eq!(v["client_id"], client);
        assert_eq!(v["day_of_week"], dow);
        assert_eq!(v["start_time"], time);
        assert_eq!(v["active"], true);
    }

    // Validation
    for body in [
        json!({ "client_id": sc.a, "day_of_week": 7, "start_time": "07:00", "duration_min": 60 }),
        json!({ "client_id": sc.a, "day_of_week": -1, "start_time": "07:00", "duration_min": 60 }),
        json!({ "client_id": sc.a, "day_of_week": 1, "start_time": "24:00", "duration_min": 60 }),
        json!({ "client_id": sc.a, "day_of_week": 1, "start_time": "7:00", "duration_min": 60 }),
        json!({ "client_id": sc.a, "day_of_week": 1, "start_time": "07:60", "duration_min": 60 }),
        json!({ "client_id": sc.a, "day_of_week": 1, "start_time": "07:00", "duration_min": 0 }),
    ] {
        s.post(&url, body).await.assert_status(400);
    }
    s.post(&url, json!({ "client_id": sc.unlinked, "day_of_week": 1, "start_time": "07:00", "duration_min": 60 }))
        .await
        .assert_status(403);
    s.post("/api/trainers/9999/recurring-bookings", json!({ "client_id": sc.a, "day_of_week": 1, "start_time": "07:00", "duration_min": 60 }))
        .await
        .assert_status(404);

    // Generate the week of Monday 2027-01-04, capacity 3 for shared slots
    let gen_url = format!("/api/trainers/{}/schedule/generate", sc.trainer);
    s.post(&gen_url, json!({ "week_start": "2027-1-4" })).await.assert_status(400);
    s.post(&gen_url, json!({ "week_start": "2027-02-30" })).await.assert_status(400);
    s.post(&gen_url, json!({ "week_start": "2027-01-04", "default_capacity": 0 })).await.assert_status(400);

    let r = s.post(&gen_url, json!({ "week_start": "2027-01-04", "default_capacity": 3 })).await;
    r.assert_status(200);
    let g = r.json();
    assert_eq!(g["slots_created"], 3);
    assert_eq!(g["bookings_created"], 4);
    let slots = g["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 3);
    assert_eq!(slots[0]["starts_at"], "2027-01-04T07:00:00");
    assert_eq!(slots[0]["ends_at"], "2027-01-04T08:00:00");
    assert_eq!(slots[0]["capacity"], 3);
    assert_eq!(slots[0]["confirmed_count"], 2, "both Monday clients share one slot");
    let monday_clients = ids_of(&slots[0]["bookings"], "client_id");
    assert_eq!(monday_clients, { let mut v = vec![sc.a, sc.b]; v.sort(); v });
    for b in slots[0]["bookings"].as_array().unwrap() {
        assert_eq!(b["status"], "confirmed");
    }
    assert_eq!(slots[1]["starts_at"], "2027-01-06T18:30:00");
    assert_eq!(slots[1]["ends_at"], "2027-01-06T19:15:00");
    assert_eq!(slots[2]["starts_at"], "2027-01-10T23:30:00");
    assert_eq!(slots[2]["ends_at"], "2027-01-11T00:30:00", "crosses midnight");

    // Idempotent: second call creates nothing new
    let r = s.post(&gen_url, json!({ "week_start": "2027-01-04", "default_capacity": 3 })).await;
    r.assert_status(200);
    let g2 = r.json();
    assert_eq!(g2["slots_created"], 0);
    assert_eq!(g2["bookings_created"], 0);
    assert_eq!(ids_of(&g2["slots"], "id"), ids_of(&g["slots"], "id"));

    let cal = trainer_calendar(&s, sc.trainer).await;
    assert_eq!(cal.as_array().unwrap().len(), 3);
    let total_bookings: usize = cal.as_array().unwrap().iter().map(|x| x["bookings"].as_array().unwrap().len()).sum();
    assert_eq!(total_bookings, 4);

    // Next week generates fresh slots
    let r = s.post(&gen_url, json!({ "week_start": "2027-01-11", "default_capacity": 3 })).await;
    r.assert_status(200);
    assert_eq!(r.json()["slots_created"], 3);
    assert_eq!(r.json()["bookings_created"], 4);
    // Month/year rollover: Monday 2027-12-27 + Sunday
    let r = s.post(&gen_url, json!({ "week_start": "2027-12-27", "default_capacity": 3 })).await;
    r.assert_status(200);
    let g = r.json();
    assert_eq!(g["slots"][2]["starts_at"], "2028-01-02T23:30:00");
    assert_eq!(g["slots"][2]["ends_at"], "2028-01-03T00:30:00");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn generate_respects_existing_slot_capacity() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let url = format!("/api/trainers/{}/recurring-bookings", sc.trainer);
    for client in [sc.a, sc.b] {
        s.post(&url, json!({ "client_id": client, "day_of_week": 1, "start_time": "12:00", "duration_min": 30 }))
            .await
            .assert_status(201);
    }
    // Pre-existing capacity-1 slot at that time is reused and not overbooked
    let slot = make_slot(&s, sc.trainer, "2027-01-05T12:00:00", "2027-01-05T12:30:00", None).await;
    let r = s
        .post(&format!("/api/trainers/{}/schedule/generate", sc.trainer), json!({ "week_start": "2027-01-04", "default_capacity": 5 }))
        .await;
    r.assert_status(200);
    let g = r.json();
    assert_eq!(g["slots_created"], 0);
    assert_eq!(g["bookings_created"], 1);
    assert_eq!(g["slots"][0]["id"], slot);
    assert_eq!(g["slots"][0]["capacity"], 1);
    assert_eq!(g["slots"][0]["confirmed_count"], 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn client_reschedule_request_approval_moves_booking_atomically() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    share_calendar(&s, sc.links[0], true).await;
    share_calendar(&s, sc.links[1], true).await;

    let old_slot = make_slot(&s, sc.trainer, "2027-01-08T09:00:00", "2027-01-08T10:00:00", None).await;
    let new_slot = make_slot(&s, sc.trainer, "2027-01-08T11:00:00", "2027-01-08T12:00:00", None).await;
    let decline_slot = make_slot(&s, sc.trainer, "2027-01-08T13:00:00", "2027-01-08T14:00:00", None).await;

    let old_booking = trainer_book(&s, old_slot, sc.trainer, sc.a).await;
    assert_eq!(slot_in(&trainer_calendar(&s, sc.trainer).await, old_slot)["spots_remaining"], 0);

    // Reschedule validation
    book(&s, new_slot, json!({ "client_id": sc.a, "reschedule_from_booking_id": 9999 })).await.assert_status(404);
    book(&s, new_slot, json!({ "client_id": sc.b, "reschedule_from_booking_id": old_booking })).await.assert_status(403);
    book(&s, old_slot, json!({ "client_id": sc.a, "reschedule_from_booking_id": old_booking })).await.assert_status(400);

    // Other trainer's slot -> 403
    let other_trainer = create_user(&s, "Other", "other@example.com", "trainer").await;
    link(&s, other_trainer, sc.a, None).await.assert_status(201);
    let other_slot = make_slot(&s, other_trainer, "2027-01-08T15:00:00", "2027-01-08T16:00:00", None).await;
    book(&s, other_slot, json!({ "client_id": sc.a, "reschedule_from_booking_id": old_booking })).await.assert_status(403);

    // Client reschedule request -> pending; old booking stays confirmed meanwhile
    let r = book(&s, new_slot, json!({ "client_id": sc.a, "reschedule_from_booking_id": old_booking })).await;
    r.assert_status(201);
    let req = r.json();
    assert_eq!(req["status"], "pending_approval");
    assert_eq!(req["reschedule_from_booking_id"], old_booking);
    let req_id = req["id"].as_i64().unwrap();
    assert_eq!(booking_status(old_booking, &s.db_path), "confirmed");

    // Trainer approves: new confirmed, old canceled, old spot freed
    let r = act(&s, req_id, "approve", sc.trainer).await;
    r.assert_status(200);
    assert_eq!(r.json()["status"], "confirmed");
    assert_eq!(booking_status(old_booking, &s.db_path), "canceled");

    let cal = trainer_calendar(&s, sc.trainer).await;
    assert_eq!(slot_in(&cal, old_slot)["confirmed_count"], 0);
    assert_eq!(slot_in(&cal, old_slot)["spots_remaining"], 1);
    assert_eq!(slot_in(&cal, old_slot)["available"], true);
    assert_eq!(slot_in(&cal, new_slot)["confirmed_count"], 1);

    // Freed spot can be taken by another client immediately
    trainer_book(&s, old_slot, sc.trainer, sc.b).await;

    // Decline keeps the original booking
    let moved = req_id;
    let r = book(&s, decline_slot, json!({ "client_id": sc.a, "reschedule_from_booking_id": moved })).await;
    r.assert_status(201);
    let req2 = r.json()["id"].as_i64().unwrap();
    let r = act(&s, req2, "decline", sc.trainer).await;
    r.assert_status(200);
    assert_eq!(r.json()["status"], "declined");
    assert_eq!(booking_status(moved, &s.db_path), "confirmed");
    let cal = trainer_calendar(&s, sc.trainer).await;
    assert_eq!(slot_in(&cal, decline_slot)["confirmed_count"], 0);
    assert_eq!(slot_in(&cal, new_slot)["confirmed_count"], 1);

    // Rescheduling from a non-confirmed booking -> 400
    book(&s, decline_slot, json!({ "client_id": sc.a, "reschedule_from_booking_id": old_booking })).await.assert_status(400);

    // Trainer moves a client directly: confirmed immediately, old canceled
    let r = book(&s, decline_slot, json!({ "client_id": sc.a, "booked_by": sc.trainer, "reschedule_from_booking_id": moved })).await;
    r.assert_status(201);
    assert_eq!(r.json()["status"], "confirmed");
    assert_eq!(booking_status(moved, &s.db_path), "canceled");
    let cal = trainer_calendar(&s, sc.trainer).await;
    assert_eq!(slot_in(&cal, new_slot)["spots_remaining"], 1);
    assert_eq!(slot_in(&cal, decline_slot)["confirmed_count"], 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn approving_reschedule_into_full_slot_conflicts_and_keeps_old() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    share_calendar(&s, sc.links[0], true).await;

    let old_slot = make_slot(&s, sc.trainer, "2027-01-09T09:00:00", "2027-01-09T10:00:00", None).await;
    let new_slot = make_slot(&s, sc.trainer, "2027-01-09T11:00:00", "2027-01-09T12:00:00", None).await;
    let old_booking = trainer_book(&s, old_slot, sc.trainer, sc.a).await;

    let req = book(&s, new_slot, json!({ "client_id": sc.a, "reschedule_from_booking_id": old_booking })).await;
    req.assert_status(201);
    let req = req.json()["id"].as_i64().unwrap();

    // Someone else takes the target slot first
    trainer_book(&s, new_slot, sc.trainer, sc.b).await;

    act(&s, req, "approve", sc.trainer).await.assert_status(409);
    assert_eq!(booking_status(req, &s.db_path), "pending_approval");
    assert_eq!(booking_status(old_booking, &s.db_path), "confirmed", "old booking untouched");
}

// ---------------------------------------------------------------------------
// Concurrency: bookings and approvals
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_trainer_bookings_never_overbook() {
    let s = TestServer::start().await;
    let trainer = create_user(&s, "Coach", "coach@example.com", "trainer").await;
    let slot = make_slot(&s, trainer, "2027-01-11T09:00:00", "2027-01-11T10:00:00", Some(2)).await;

    let mut clients = Vec::new();
    for i in 0..10 {
        let c = create_user(&s, &format!("C{i}"), &format!("c{i}@example.com"), "client").await;
        link(&s, trainer, c, None).await.assert_status(201);
        clients.push(c);
    }

    let mut tasks = Vec::new();
    for &c in &clients {
        let addr = s.addr;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "POST", &format!("/api/slots/{slot}/bookings"), Some(json!({ "client_id": c, "booked_by": trainer })), Some(&cookie)).await
        }));
    }
    let mut confirmed = 0;
    let mut conflict = 0;
    for t in tasks {
        let r = t.await.expect("task panicked");
        match r.status {
            201 => {
                assert_eq!(r.json()["status"], "confirmed");
                confirmed += 1;
            }
            409 => conflict += 1,
            other => panic!("unexpected {other}: {:?}", r.body),
        }
    }
    assert_eq!(confirmed, 2);
    assert_eq!(conflict, 8);

    let v = slot_in(&trainer_calendar(&s, trainer).await, slot);
    assert_eq!(v["confirmed_count"], 2);
    assert_eq!(v["spots_remaining"], 0);
    assert_eq!(v["bookings"].as_array().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_approvals_never_overbook() {
    let s = TestServer::start().await;
    let trainer = create_user(&s, "Coach", "coach@example.com", "trainer").await;
    let slot = make_slot(&s, trainer, "2027-01-12T09:00:00", "2027-01-12T10:00:00", Some(2)).await;

    let mut pending = Vec::new();
    for i in 0..10 {
        let c = create_user(&s, &format!("C{i}"), &format!("c{i}@example.com"), "client").await;
        let l = link(&s, trainer, c, None).await;
        l.assert_status(201);
        share_calendar(&s, l.json()["id"].as_i64().unwrap(), true).await;
        let r = book(&s, slot, json!({ "client_id": c })).await;
        r.assert_status(201);
        pending.push(r.json()["id"].as_i64().unwrap());
    }
    let v = slot_in(&trainer_calendar(&s, trainer).await, slot);
    assert_eq!(v["pending_count"], 10);
    assert_eq!(v["confirmed_count"], 0);

    let mut tasks = Vec::new();
    for &b in &pending {
        let addr = s.addr;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "PATCH", &format!("/api/bookings/{b}"), Some(json!({ "action": "approve", "actor_id": trainer })), Some(&cookie)).await
        }));
    }
    let mut confirmed = 0;
    let mut conflict = 0;
    for t in tasks {
        let r = t.await.expect("task panicked");
        match r.status {
            200 => confirmed += 1,
            409 => conflict += 1,
            other => panic!("unexpected {other}: {:?}", r.body),
        }
    }
    assert_eq!(confirmed, 2);
    assert_eq!(conflict, 8);

    let v = slot_in(&trainer_calendar(&s, trainer).await, slot);
    assert_eq!(v["confirmed_count"], 2);
    assert_eq!(v["pending_count"], 8);
    assert_eq!(v["spots_remaining"], 0);

    let conn = rusqlite::Connection::open(&s.db_path).unwrap();
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM slot_bookings WHERE slot_id = ?1 AND status = 'confirmed'", [slot], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_reschedules_cancellations_and_calendar_reads() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    for l in &sc.links {
        share_calendar(&s, *l, true).await;
    }

    // Source slot (capacity 3) with a, b, c confirmed; target slots capacity 2.
    let src = make_slot(&s, sc.trainer, "2027-01-13T09:00:00", "2027-01-13T10:00:00", Some(3)).await;
    let t1 = make_slot(&s, sc.trainer, "2027-01-13T11:00:00", "2027-01-13T12:00:00", Some(2)).await;
    let t2 = make_slot(&s, sc.trainer, "2027-01-13T13:00:00", "2027-01-13T14:00:00", Some(2)).await;
    let ba = trainer_book(&s, src, sc.trainer, sc.a).await;
    let bb = trainer_book(&s, src, sc.trainer, sc.b).await;
    let bc = trainer_book(&s, src, sc.trainer, sc.c).await;

    let mut tasks: Vec<JoinHandle<Response>> = Vec::new();

    // Client reschedule requests: a -> t1, b -> t1, c -> t2 (all pending)
    for (client, target, old) in [(sc.a, t1, ba), (sc.b, t1, bb), (sc.c, t2, bc)] {
        let addr = s.addr;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "POST", &format!("/api/slots/{target}/bookings"), Some(json!({ "client_id": client, "reschedule_from_booking_id": old })), Some(&cookie)).await
        }));
    }
    // d requests t2 and t1 directly (pending)
    for target in [t1, t2] {
        let addr = s.addr;
        let d = sc.d;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "POST", &format!("/api/slots/{target}/bookings"), Some(json!({ "client_id": d })), Some(&cookie)).await
        }));
    }
    // Calendar readers (trainer + clients) running throughout
    for i in 0..30 {
        let addr = s.addr;
        let trainer = sc.trainer;
        let viewer = [sc.a, sc.b, sc.c, sc.d][i % 4];
        let path = if i % 2 == 0 {
            format!("/api/trainers/{trainer}/calendar")
        } else {
            format!("/api/trainers/{trainer}/calendar?viewer_id={viewer}")
        };
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move { request_with_cookie(addr, "GET", &path, None, Some(&cookie)).await }));
    }

    let check_calendar = |r: &Response| {
        for slot in r.json().as_array().unwrap() {
            let cap = slot["capacity"].as_i64().unwrap();
            let confirmed = slot["confirmed_count"].as_i64().unwrap();
            assert!(confirmed <= cap, "overbooked: {slot}");
            assert!(slot["spots_remaining"].as_i64().unwrap() >= 0, "negative spots: {slot}");
        }
    };

    for t in tasks {
        let r = t.await.expect("task panicked");
        if r.status == 200 && r.body.starts_with('[') {
            check_calendar(&r);
        } else {
            r.assert_status(201);
        }
    }

    // Collect pending request ids per slot from trainer view
    let cal = trainer_calendar(&s, sc.trainer).await;
    let mut pending: Vec<(i64, i64)> = Vec::new(); // (booking, slot)
    for slot in [t1, t2] {
        for b in slot_in(&cal, slot)["bookings"].as_array().unwrap() {
            if b["status"] == "pending_approval" {
                pending.push((b["id"].as_i64().unwrap(), slot));
            }
        }
    }
    assert_eq!(pending.len(), 5);

    // Approve all pending concurrently, while canceling c's source booking and reading calendars
    let mut tasks: Vec<JoinHandle<Response>> = Vec::new();
    for &(b, _) in &pending {
        let addr = s.addr;
        let trainer = sc.trainer;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "PATCH", &format!("/api/bookings/{b}"), Some(json!({ "action": "approve", "actor_id": trainer })), Some(&cookie)).await
        }));
    }
    {
        let addr = s.addr;
        let c = sc.c;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "PATCH", &format!("/api/bookings/{bc}"), Some(json!({ "action": "cancel", "actor_id": c })), Some(&cookie)).await
        }));
    }
    for i in 0..20 {
        let addr = s.addr;
        let trainer = sc.trainer;
        let viewer = [sc.a, sc.b, sc.d][i % 3];
        let path = if i % 2 == 0 {
            format!("/api/trainers/{trainer}/calendar")
        } else {
            format!("/api/trainers/{trainer}/calendar?viewer_id={viewer}")
        };
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move { request_with_cookie(addr, "GET", &path, None, Some(&cookie)).await }));
    }

    let mut approved = 0;
    let mut approve_conflict = 0;
    let mut canceled_already = 0;
    for t in tasks {
        let r = t.await.expect("task panicked");
        if r.status == 200 && r.body.starts_with('[') {
            check_calendar(&r);
        } else if r.status == 200 {
            if r.json()["status"] == "confirmed" {
                approved += 1;
            }
        } else if r.json_status_is_cancel_after_move() {
            // c's own cancel raced with approval of c's reschedule, which had
            // already canceled the source booking -> 400 (no longer active).
            canceled_already += 1;
        } else {
            r.assert_status(409);
            approve_conflict += 1;
        }
    }
    // t1 has 3 requests for capacity 2; t2 has 2 requests for capacity 2.
    assert_eq!(approved, 4);
    assert_eq!(approve_conflict, 1);
    assert!(canceled_already <= 1);

    let cal = trainer_calendar(&s, sc.trainer).await;
    check_calendar_final(&cal);
    let v1 = slot_in(&cal, t1);
    let v2 = slot_in(&cal, t2);
    assert_eq!(v1["confirmed_count"], 2);
    assert_eq!(v2["confirmed_count"], 2);

    // A source booking is canceled exactly when its reschedule request was approved
    // (c may also have been canceled by c's own cancel).
    let mut still_confirmed = 0;
    for (old, client) in [(ba, sc.a), (bb, sc.b), (bc, sc.c)] {
        let req_status: String = {
            let conn = rusqlite::Connection::open(&s.db_path).unwrap();
            conn.query_row(
                "SELECT status FROM slot_bookings WHERE reschedule_from_booking_id = ?1 AND client_id = ?2 ORDER BY id DESC LIMIT 1",
                (old, client),
                |r| r.get(0),
            )
            .unwrap()
        };
        let old_status = booking_status(old, &s.db_path);
        if req_status == "confirmed" {
            assert_eq!(old_status, "canceled", "approved reschedule must cancel source booking {old}");
        } else if old != bc {
            assert_eq!(old_status, "confirmed", "unapproved reschedule must keep source booking {old}");
        }
        if old_status == "confirmed" {
            still_confirmed += 1;
        }
    }
    assert_eq!(slot_in(&cal, src)["confirmed_count"], still_confirmed);
    assert_eq!(slot_in(&cal, src)["spots_remaining"], 3 - still_confirmed);
}

fn check_calendar_final(cal: &Value) {
    for slot in cal.as_array().unwrap() {
        let cap = slot["capacity"].as_i64().unwrap();
        let confirmed = slot["confirmed_count"].as_i64().unwrap();
        assert!(confirmed <= cap, "overbooked: {slot}");
        assert!(slot["spots_remaining"].as_i64().unwrap() >= 0);
        let confirmed_listed = slot["bookings"].as_array().unwrap().iter().filter(|b| b["status"] == "confirmed").count() as i64;
        assert_eq!(confirmed_listed, confirmed);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_schedule_generation_is_idempotent() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let url = format!("/api/trainers/{}/recurring-bookings", sc.trainer);
    for (client, dow) in [(sc.a, 0), (sc.b, 0), (sc.c, 3)] {
        s.post(&url, json!({ "client_id": client, "day_of_week": dow, "start_time": "07:00", "duration_min": 60 }))
            .await
            .assert_status(201);
    }

    let mut tasks = Vec::new();
    for _ in 0..8 {
        let addr = s.addr;
        let trainer = sc.trainer;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "POST", &format!("/api/trainers/{trainer}/schedule/generate"), Some(json!({ "week_start": "2027-01-04", "default_capacity": 2 })), Some(&cookie)).await
        }));
    }
    let mut slots_created = 0;
    let mut bookings_created = 0;
    for t in tasks {
        let r = t.await.expect("task panicked");
        r.assert_status(200);
        slots_created += r.json()["slots_created"].as_i64().unwrap();
        bookings_created += r.json()["bookings_created"].as_i64().unwrap();
    }
    assert_eq!(slots_created, 2);
    assert_eq!(bookings_created, 3);

    let cal = trainer_calendar(&s, sc.trainer).await;
    assert_eq!(cal.as_array().unwrap().len(), 2);
    let total: usize = cal.as_array().unwrap().iter().map(|x| x["bookings"].as_array().unwrap().len()).sum();
    assert_eq!(total, 3);
}

// ---------------------------------------------------------------------------
// Iteration 2: exercise library, session dates/units, set notes, recovery
// ---------------------------------------------------------------------------

/// Adds `days` to a YYYY-MM-DD date using SQLite's own date math.
fn shift_date(date: &str, days: i64) -> String {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.query_row(
        "SELECT date(?1, ?2)",
        (date, format!("{days} days")),
        |r| r.get(0),
    )
    .unwrap()
}

fn sqlite_today() -> String {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.query_row("SELECT date('now')", [], |r| r.get(0)).unwrap()
}

async fn session_on(s: &TestServer, title: &str, date: &str) -> i64 {
    let r = s
        .post("/api/sessions", json!({ "title": title, "session_date": date }))
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["session_date"], date);
    r.json()["id"].as_i64().unwrap()
}

async fn block_named(s: &TestServer, session_id: i64, name: &str) -> Value {
    let r = s
        .post(
            &format!("/api/sessions/{session_id}/blocks"),
            json!({ "exercise_name": name, "block_type": "strength" }),
        )
        .await;
    r.assert_status(201);
    r.json()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exercise_library_is_seeded_and_filterable() {
    let s = TestServer::start().await;
    let r = s.get("/api/exercises").await;
    r.assert_status(200);
    let all = r.json();
    let all = all.as_array().unwrap();
    assert!(all.len() >= 45, "expected ~45 seeded exercises, got {}", all.len());

    let mut groups: Vec<&str> = all.iter().map(|e| e["muscle_group"].as_str().unwrap()).collect();
    groups.sort();
    groups.dedup();
    assert_eq!(
        groups,
        vec!["back", "biceps", "chest", "conditioning", "core", "legs", "shoulders", "triceps"]
    );
    for e in all {
        assert_eq!(e["is_custom"], false);
        assert!(e["name"].is_string());
    }
    // Ordered by muscle_group, name
    let keys: Vec<(String, String)> = all
        .iter()
        .map(|e| {
            (
                e["muscle_group"].as_str().unwrap().to_string(),
                e["name"].as_str().unwrap().to_lowercase(),
            )
        })
        .collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted);

    // Sample workout exercises are in the library and linked on the seeded blocks
    for name in ["Back Squat", "Bench Press", "Barbell Row"] {
        assert!(all.iter().any(|e| e["name"] == name), "{name} missing");
    }
    let seeded = s.get("/api/sessions/1").await.json();
    for b in seeded["blocks"].as_array().unwrap() {
        assert!(b["exercise_id"].is_i64(), "seeded block not linked: {b}");
        assert!(b["muscle_group"].is_string());
    }
    assert_eq!(seeded["blocks"][1]["muscle_group"], "chest");

    // muscle_group filter
    let chest = s.get("/api/exercises?muscle_group=chest").await;
    chest.assert_status(200);
    let chest = chest.json();
    assert!(!chest.as_array().unwrap().is_empty());
    for e in chest.as_array().unwrap() {
        assert_eq!(e["muscle_group"], "chest");
    }
    s.get("/api/exercises?muscle_group=forearms").await.assert_status(400);

    // q: case-insensitive substring
    let q = s.get("/api/exercises?q=BENCH").await.json();
    let names: Vec<&str> = q.as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Bench Press"));
    assert!(names.contains(&"Incline Bench Press"));
    assert!(names.iter().all(|n| n.to_lowercase().contains("bench")));

    // Combined filters
    let both = s.get("/api/exercises?muscle_group=triceps&q=press").await.json();
    for e in both.as_array().unwrap() {
        assert_eq!(e["muscle_group"], "triceps");
    }
    assert!(both.as_array().unwrap().iter().any(|e| e["name"] == "Close-Grip Bench Press"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn custom_exercises_can_be_created_with_validation() {
    let s = TestServer::start().await;
    let before = s.get("/api/exercises").await.json().as_array().unwrap().len();

    let r = s
        .post(
            "/api/exercises",
            json!({ "name": "  Zercher Squat ", "muscle_group": "Legs", "equipment": "Barbell" }),
        )
        .await;
    r.assert_status(201);
    let v = r.json();
    assert_eq!(v["name"], "Zercher Squat");
    assert_eq!(v["muscle_group"], "legs");
    assert_eq!(v["equipment"], "barbell");
    assert_eq!(v["is_custom"], true);
    let id = v["id"].as_i64().unwrap();

    // No equipment -> null
    let r = s
        .post("/api/exercises", json!({ "name": "Sissy Squat", "muscle_group": "legs" }))
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["equipment"], Value::Null);

    // Case-insensitive duplicates -> 409
    s.post("/api/exercises", json!({ "name": "zercher squat", "muscle_group": "legs" }))
        .await
        .assert_status(409);
    s.post("/api/exercises", json!({ "name": "BENCH PRESS", "muscle_group": "chest" }))
        .await
        .assert_status(409);

    // Validation -> 400
    s.post("/api/exercises", json!({ "name": "   ", "muscle_group": "legs" })).await.assert_status(400);
    s.post("/api/exercises", json!({ "name": "Neck Curl", "muscle_group": "neck" })).await.assert_status(400);

    let after = s.get("/api/exercises").await.json();
    assert_eq!(after.as_array().unwrap().len(), before + 2);
    let found = s.get("/api/exercises?q=zercher").await.json();
    assert_eq!(found[0]["id"].as_i64().unwrap(), id);

    // Custom exercise links when added to a session by name
    let session = session_on(&s, "Custom", "2027-03-01").await;
    let b = block_named(&s, session, "zercher squat").await;
    assert_eq!(b["exercise_id"].as_i64().unwrap(), id);
    assert_eq!(b["muscle_group"], "legs");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocks_link_to_library_by_id_or_name() {
    let s = TestServer::start().await;
    let session = session_on(&s, "Links", "2027-03-02").await;
    let lib = s.get("/api/exercises?q=lat%20pulldown").await.json();
    let lat_id = lib[0]["id"].as_i64().unwrap();

    // By exercise_id only: name inferred from library
    let r = s
        .post(
            &format!("/api/sessions/{session}/blocks"),
            json!({ "exercise_id": lat_id, "block_type": "strength" }),
        )
        .await;
    r.assert_status(201);
    let b = r.json();
    assert_eq!(b["exercise_name"], "Lat Pulldown");
    assert_eq!(b["exercise_id"], lat_id);
    assert_eq!(b["muscle_group"], "back");

    // By name with different case
    let b = block_named(&s, session, "bench press").await;
    assert_eq!(b["exercise_name"], "bench press");
    assert!(b["exercise_id"].is_i64());
    assert_eq!(b["muscle_group"], "chest");

    // Unknown name: unlinked
    let b = block_named(&s, session, "Mystery Lift").await;
    assert_eq!(b["exercise_id"], Value::Null);
    assert_eq!(b["muscle_group"], Value::Null);

    // Explicit muscle_group wins
    let r = s
        .post(
            &format!("/api/sessions/{session}/blocks"),
            json!({ "exercise_name": "Mystery Lift 2", "block_type": "strength", "muscle_group": "core" }),
        )
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["muscle_group"], "core");

    // Errors
    s.post(
        &format!("/api/sessions/{session}/blocks"),
        json!({ "exercise_id": 99999, "block_type": "strength" }),
    )
    .await
    .assert_status(404);
    s.post(
        &format!("/api/sessions/{session}/blocks"),
        json!({ "block_type": "strength" }),
    )
    .await
    .assert_status(400);
    s.post(
        &format!("/api/sessions/{session}/blocks"),
        json!({ "exercise_name": "Plank", "block_type": "strength", "muscle_group": "neck" }),
    )
    .await
    .assert_status(400);

    let d = s.get(&format!("/api/sessions/{session}")).await.json();
    assert_eq!(d["blocks"].as_array().unwrap().len(), 4);
    assert_eq!(d["blocks"][0]["exercise_id"], lat_id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_dates_month_filter_and_patch() {
    let s = TestServer::start().await;

    // Seeded session got a session_date and default unit
    let seeded = s.get("/api/sessions").await.json();
    assert_eq!(seeded[0]["session_date"], sqlite_today());
    assert_eq!(seeded[0]["weight_unit"], "lb");

    // Default date = today, default unit = lb
    let r = s.post("/api/sessions", json!({ "title": "Today" })).await;
    r.assert_status(201);
    assert_eq!(r.json()["session_date"], sqlite_today());
    assert_eq!(r.json()["weight_unit"], "lb");

    let a = session_on(&s, "Feb 3", "2027-02-03").await;
    let b = session_on(&s, "Feb 3 again", "2027-02-03").await;
    let c = session_on(&s, "Feb 20", "2027-02-20").await;
    let d = session_on(&s, "Mar 1", "2027-03-01").await;

    let r = s
        .post("/api/sessions", json!({ "title": "Metric", "session_date": "2027-02-10", "weight_unit": "kg" }))
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["weight_unit"], "kg");

    // Exact day
    let day = s.get("/api/sessions?date=2027-02-03").await;
    day.assert_status(200);
    assert_eq!(ids_of(&day.json(), "id"), { let mut v = vec![a, b]; v.sort(); v });

    // Month
    let feb = s.get("/api/sessions?month=2027-02").await.json();
    assert_eq!(feb.as_array().unwrap().len(), 4);
    assert!(ids_of(&feb, "id").contains(&c));
    let mar = s.get("/api/sessions?month=2027-03").await.json();
    assert_eq!(ids_of(&mar, "id"), vec![d]);

    // Combined with user_id (a client's query for another user stays scoped to self)
    let feb_u = s.get("/api/sessions?month=2027-02&user_id=1").await.json();
    assert_eq!(feb_u.as_array().unwrap().len(), 4);
    let feb_other = s.get("/api/sessions?month=2027-02&user_id=999").await.json();
    assert_eq!(feb_other.as_array().unwrap().len(), 4);

    // Invalid filters / inputs
    s.get("/api/sessions?date=2027-2-3").await.assert_status(400);
    s.get("/api/sessions?date=2027-02-30").await.assert_status(400);
    s.get("/api/sessions?month=2027-13").await.assert_status(400);
    s.post("/api/sessions", json!({ "title": "Bad", "session_date": "Feb 3" })).await.assert_status(400);
    s.post("/api/sessions", json!({ "title": "Bad", "weight_unit": "stone" })).await.assert_status(400);

    // PATCH
    let r = s
        .patch(
            &format!("/api/sessions/{a}"),
            json!({ "weight_unit": "kg", "title": "Feb 3 renamed", "session_date": "2027-02-04", "notes": "moved" }),
        )
        .await;
    r.assert_status(200);
    let v = r.json();
    assert_eq!(v["weight_unit"], "kg");
    assert_eq!(v["title"], "Feb 3 renamed");
    assert_eq!(v["session_date"], "2027-02-04");
    assert_eq!(v["notes"], "moved");

    // Toggle back to lb; other fields unchanged
    let r = s.patch(&format!("/api/sessions/{a}"), json!({ "weight_unit": "lb" })).await;
    r.assert_status(200);
    assert_eq!(r.json()["weight_unit"], "lb");
    assert_eq!(r.json()["title"], "Feb 3 renamed");

    let detail = s.get(&format!("/api/sessions/{a}")).await.json();
    assert_eq!(detail["session_date"], "2027-02-04");
    assert_eq!(detail["weight_unit"], "lb");
    assert_eq!(detail["notes"], "moved");

    // Moved session shows up on its new date
    let day = s.get("/api/sessions?date=2027-02-04").await.json();
    assert_eq!(ids_of(&day, "id"), vec![a]);

    s.patch(&format!("/api/sessions/{a}"), json!({ "weight_unit": "stone" })).await.assert_status(400);
    s.patch(&format!("/api/sessions/{a}"), json!({ "session_date": "2027-13-01" })).await.assert_status(400);
    s.patch(&format!("/api/sessions/{a}"), json!({ "title": "  " })).await.assert_status(400);
    s.patch("/api/sessions/9999", json!({ "title": "x" })).await.assert_status(404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn set_notes_create_update_and_clear() {
    let s = TestServer::start().await;
    let session = session_on(&s, "Notes", "2027-03-03").await;
    let block = block_named(&s, session, "Bench Press").await;
    let block_id = block["id"].as_i64().unwrap();

    // Seeded sets have notes: null
    let seeded = s.get("/api/sessions/1").await.json();
    assert_eq!(seeded["blocks"][0]["sets"][0]["notes"], Value::Null);

    let r = s
        .post(
            &format!("/api/blocks/{block_id}/sets"),
            json!({ "weight": 100.0, "reps": 5, "notes": "  felt easy " }),
        )
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["notes"], "felt easy");
    let set_id = r.json()["id"].as_i64().unwrap();

    let plain = create_set(&s, block_id, json!({ "weight": 100.0, "reps": 5 })).await;
    assert_eq!(plain["notes"], Value::Null);

    // Update note only; other fields preserved
    let r = s.patch(&format!("/api/sets/{set_id}"), json!({ "notes": "paused reps" })).await;
    r.assert_status(200);
    assert_eq!(r.json()["notes"], "paused reps");
    assert_eq!(r.json()["weight"], 100.0);

    // Other partial patch keeps the note
    let r = s.patch(&format!("/api/sets/{set_id}"), json!({ "completed": true })).await;
    r.assert_status(200);
    assert_eq!(r.json()["notes"], "paused reps");

    // Clear with empty / whitespace
    let r = s.patch(&format!("/api/sets/{set_id}"), json!({ "notes": "" })).await;
    r.assert_status(200);
    assert_eq!(r.json()["notes"], Value::Null);
    s.patch(&format!("/api/sets/{set_id}"), json!({ "notes": "again" })).await.assert_status(200);
    let r = s.patch(&format!("/api/sets/{set_id}"), json!({ "notes": "   " })).await;
    r.assert_status(200);
    assert_eq!(r.json()["notes"], Value::Null);

    let d = s.get(&format!("/api/sessions/{session}")).await.json();
    assert_eq!(d["blocks"][0]["sets"][0]["notes"], Value::Null);
    assert_eq!(d["blocks"][0]["sets"][0]["completed"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recovery_check_warns_about_recent_training() {
    let s = TestServer::start().await;
    let target = "2027-04-10";

    // Bench Press yesterday (back-to-back)
    let y = session_on(&s, "Yesterday", &shift_date(target, -1)).await;
    block_named(&s, y, "Bench Press").await;
    // Incline Dumbbell Press 3 days before (chest, outside 48h window)
    let d3 = session_on(&s, "Three days", &shift_date(target, -3)).await;
    block_named(&s, d3, "Incline Dumbbell Press").await;
    // Back Squat 2 days before
    let d2 = session_on(&s, "Two days", &shift_date(target, -2)).await;
    block_named(&s, d2, "Back Squat").await;
    // Pull-Up 5 days before: outside the 3-day lookback
    let d5 = session_on(&s, "Five days", &shift_date(target, -5)).await;
    block_named(&s, d5, "Pull-Up").await;

    // Same exercise within 2 days -> exercise warning
    let r = s
        .get(&format!("/api/recovery-check?date={target}&exercise_name=bench%20press"))
        .await;
    r.assert_status(200);
    let v = r.json();
    assert_eq!(v["same_exercise_dates"], json!([shift_date(target, -1)]));
    let warn = v["warning"].as_str().expect("warning");
    assert!(warn.contains("Bench Press"), "{warn}");
    assert!(warn.contains(&shift_date(target, -1)), "{warn}");

    // Different chest exercise within 2 days -> muscle warning
    let v = s
        .get(&format!("/api/recovery-check?date={target}&exercise_name=Cable%20Fly"))
        .await
        .json();
    assert_eq!(v["same_exercise_dates"], json!([]));
    assert_eq!(
        v["same_muscle_dates"],
        json!([shift_date(target, -1), shift_date(target, -3)]),
        "dates newest first, including the 3-day-old one"
    );
    let warn = v["warning"].as_str().expect("muscle warning");
    assert!(warn.contains("chest"), "{warn}");
    assert!(warn.contains(&shift_date(target, -1)), "{warn}");

    // Explicit muscle_group
    let v = s
        .get(&format!("/api/recovery-check?date={target}&muscle_group=legs"))
        .await
        .json();
    assert_eq!(v["same_muscle_dates"], json!([shift_date(target, -2)]));
    assert!(v["warning"].as_str().unwrap().contains("legs"));

    // Only 3 days ago for that muscle -> reported? legs only at -2. Use back:
    let v = s
        .get(&format!("/api/recovery-check?date={target}&exercise_name=Pull-Up"))
        .await
        .json();
    assert_eq!(v["same_exercise_dates"], json!([]), "5 days ago is outside lookback");

    // 3+ days rest: check on a date where the latest chest work is 3 days earlier
    let later = shift_date(target, 2); // bench was 3 days before 'later'
    let v = s
        .get(&format!("/api/recovery-check?date={later}&exercise_name=Bench%20Press"))
        .await
        .json();
    assert_eq!(v["same_exercise_dates"], json!([shift_date(target, -1)]));
    assert_eq!(v["warning"], Value::Null, "3 days rest -> no warning");

    // Untrained muscle -> no dates, no warning
    let v = s
        .get(&format!("/api/recovery-check?date={target}&muscle_group=biceps"))
        .await
        .json();
    assert_eq!(v["same_muscle_dates"], json!([]));
    assert_eq!(v["warning"], Value::Null);

    // Defaults: date defaults to today
    let r = s.get("/api/recovery-check").await;
    r.assert_status(200);
    assert_eq!(r.json()["warning"], Value::Null);

    // Validation
    s.get("/api/recovery-check?date=April").await.assert_status(400);
    s.get("/api/recovery-check?muscle_group=neck").await.assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recovery_check_is_scoped_to_user() {
    let s = TestServer::start().await;
    let other = create_user(&s, "Other", "other@example.com", "client").await;
    let target = "2027-05-10";
    let r = s
        .post_as(
            other,
            "/api/sessions",
            json!({ "title": "Other bench", "session_date": shift_date(target, -1), "user_id": other }),
        )
        .await;
    r.assert_status(201);
    let other_session = r.json()["id"].as_i64().unwrap();
    let other_cookie = s.cookie_for(other);
    request_with_cookie(
        s.addr,
        "POST",
        &format!("/api/sessions/{other_session}/blocks"),
        Some(json!({ "exercise_name": "Bench Press", "block_type": "strength" })),
        Some(&other_cookie),
    )
    .await
    .assert_status(201);

    let v = s
        .get(&format!("/api/recovery-check?date={target}&exercise_name=Bench%20Press&user_id=1"))
        .await
        .json();
    assert_eq!(v["warning"], Value::Null);

    // Client 1 querying other's recovery-check is still scoped to client 1 (no leak).
    let v = s
        .get(&format!("/api/recovery-check?date={target}&exercise_name=Bench%20Press&user_id={other}"))
        .await
        .json();
    assert_eq!(v["warning"], Value::Null);

    // The other user sees their own warning.
    let v = s
        .get_as(other, &format!("/api/recovery-check?date={target}&exercise_name=Bench%20Press&user_id={other}"))
        .await
        .json();
    assert!(v["warning"].is_string());
}

// ---------------------------------------------------------------------------
// Iteration 2 refinements: per-exercise weight unit + overall exercise notes
// ---------------------------------------------------------------------------

async fn block_in_session(s: &TestServer, session: i64, block_id: i64) -> Value {
    let d = s.get(&format!("/api/sessions/{session}")).await.json();
    d["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"].as_i64() == Some(block_id))
        .cloned()
        .unwrap()
}

fn weights(block: &Value) -> Vec<Value> {
    block["sets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["weight"].clone())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn block_weight_unit_defaults_and_creation() {
    let s = TestServer::start().await;
    // Seeded blocks default to lb and expose notes.
    let seeded = s.get("/api/sessions/1").await.json();
    for b in seeded["blocks"].as_array().unwrap() {
        assert_eq!(b["weight_unit"], "lb");
        assert!(b.get("notes").is_some());
    }

    let session = session_on(&s, "Units", "2027-04-01").await;
    let b = block_named(&s, session, "Bench Press").await;
    assert_eq!(b["weight_unit"], "lb");
    assert_eq!(b["notes"], Value::Null);

    let r = s
        .post(
            &format!("/api/sessions/{session}/blocks"),
            json!({ "exercise_name": "Back Squat", "block_type": "strength", "weight_unit": "kg", "notes": "kg block" }),
        )
        .await;
    r.assert_status(201);
    assert_eq!(r.json()["weight_unit"], "kg");
    assert_eq!(r.json()["notes"], "kg block");
    let kg_id = r.json()["id"].as_i64().unwrap();
    assert_eq!(block_in_session(&s, session, kg_id).await["weight_unit"], "kg");

    s.post(
        &format!("/api/sessions/{session}/blocks"),
        json!({ "exercise_name": "Deadlift", "block_type": "strength", "weight_unit": "stone" }),
    )
    .await
    .assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn block_unit_toggle_converts_set_weights() {
    let s = TestServer::start().await;
    let session = session_on(&s, "Convert", "2027-04-02").await;
    let block_id = block_named(&s, session, "Bench Press").await["id"].as_i64().unwrap();
    create_set(&s, block_id, json!({ "weight": 135.0, "reps": 5 })).await;
    create_set(&s, block_id, json!({ "weight": 100.0, "reps": 5 })).await;
    create_set(&s, block_id, json!({ "reps": 12 })).await; // bodyweight, null weight

    // lb -> kg with conversion
    let r = s
        .patch(&format!("/api/blocks/{block_id}"), json!({ "weight_unit": "kg", "convert_weights": true }))
        .await;
    r.assert_status(200);
    let b = r.json();
    assert_eq!(b["weight_unit"], "kg");
    assert_eq!(weights(&b), vec![json!(61.2), json!(45.4), Value::Null]);

    // Same unit again: no-op, no double conversion
    let r = s
        .patch(&format!("/api/blocks/{block_id}"), json!({ "weight_unit": "kg", "convert_weights": true }))
        .await;
    r.assert_status(200);
    assert_eq!(weights(&r.json()), vec![json!(61.2), json!(45.4), Value::Null]);

    // kg -> lb with conversion
    let r = s
        .patch(&format!("/api/blocks/{block_id}"), json!({ "weight_unit": "lb", "convert_weights": true }))
        .await;
    r.assert_status(200);
    assert_eq!(r.json()["weight_unit"], "lb");
    assert_eq!(weights(&r.json()), vec![json!(134.9), json!(100.1), Value::Null]);

    // Without convert_weights the numbers stay as they are
    let r = s.patch(&format!("/api/blocks/{block_id}"), json!({ "weight_unit": "kg" })).await;
    r.assert_status(200);
    assert_eq!(r.json()["weight_unit"], "kg");
    assert_eq!(weights(&r.json()), vec![json!(134.9), json!(100.1), Value::Null]);

    // Persisted
    let stored = block_in_session(&s, session, block_id).await;
    assert_eq!(stored["weight_unit"], "kg");
    assert_eq!(weights(&stored), vec![json!(134.9), json!(100.1), Value::Null]);

    // Validation
    s.patch(&format!("/api/blocks/{block_id}"), json!({ "weight_unit": "lbs" })).await.assert_status(400);
    s.patch("/api/blocks/999999", json!({ "weight_unit": "kg", "convert_weights": true })).await.assert_status(404);
    s.patch("/api/blocks/999999", json!({ "notes": "x" })).await.assert_status(404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn block_notes_manual_and_synced_from_set_notes() {
    let s = TestServer::start().await;
    let session = session_on(&s, "Block notes", "2027-04-03").await;
    let block_id = block_named(&s, session, "Bench Press").await["id"].as_i64().unwrap();
    let url = format!("/api/blocks/{block_id}");

    // Manual overall note
    let r = s.patch(&url, json!({ "notes": "  Focus on form  " })).await;
    r.assert_status(200);
    assert_eq!(r.json()["notes"], "Focus on form");

    // Set notes sync into the overall note, after the manual line
    let s1 = create_set(&s, block_id, json!({ "weight": 100.0, "reps": 5, "notes": "pause at bottom" })).await;
    let s1 = s1["id"].as_i64().unwrap();
    assert_eq!(block_in_session(&s, session, block_id).await["notes"], "Focus on form\nSet 1: pause at bottom");
    let s2 = create_set(&s, block_id, json!({ "weight": 100.0, "reps": 5 })).await["id"].as_i64().unwrap();
    let s3 = create_set(&s, block_id, json!({ "weight": 100.0, "reps": 5 })).await["id"].as_i64().unwrap();
    s.patch(&format!("/api/sets/{s3}"), json!({ "notes": "felt heavy" })).await.assert_status(200);
    assert_eq!(
        block_in_session(&s, session, block_id).await["notes"],
        "Focus on form\nSet 1: pause at bottom | Set 3: felt heavy"
    );

    // Editing a set note updates the summary
    s.patch(&format!("/api/sets/{s1}"), json!({ "notes": "paused" })).await.assert_status(200);
    s.patch(&format!("/api/sets/{s2}"), json!({ "notes": "easy" })).await.assert_status(200);
    assert_eq!(
        block_in_session(&s, session, block_id).await["notes"],
        "Focus on form\nSet 1: paused | Set 2: easy | Set 3: felt heavy"
    );

    // Manual edit keeps working (returned block includes sets)
    let r = s.patch(&url, json!({ "notes": "New manual\nSet goals: tempo" })).await;
    r.assert_status(200);
    assert_eq!(r.json()["notes"], "New manual\nSet goals: tempo");
    assert_eq!(r.json()["sets"].as_array().unwrap().len(), 3);

    // Next set-note change keeps the manual lines and refreshes the summary
    s.patch(&format!("/api/sets/{s2}"), json!({ "notes": "" })).await.assert_status(200);
    assert_eq!(
        block_in_session(&s, session, block_id).await["notes"],
        "New manual\nSet goals: tempo\nSet 1: paused | Set 3: felt heavy"
    );

    // Clearing all set notes removes the summary line but keeps manual text
    s.patch(&format!("/api/sets/{s1}"), json!({ "notes": "" })).await.assert_status(200);
    s.patch(&format!("/api/sets/{s3}"), json!({ "notes": "  " })).await.assert_status(200);
    assert_eq!(block_in_session(&s, session, block_id).await["notes"], "New manual\nSet goals: tempo");

    // Without manual text, clearing all set notes gives null
    s.patch(&url, json!({ "notes": "" })).await.assert_status(200);
    assert_eq!(block_in_session(&s, session, block_id).await["notes"], Value::Null);
    s.patch(&format!("/api/sets/{s1}"), json!({ "notes": "solo" })).await.assert_status(200);
    assert_eq!(block_in_session(&s, session, block_id).await["notes"], "Set 1: solo");
    s.patch(&format!("/api/sets/{s1}"), json!({ "notes": "" })).await.assert_status(200);
    assert_eq!(block_in_session(&s, session, block_id).await["notes"], Value::Null);

    // Patching other set fields does not touch the overall note
    s.patch(&url, json!({ "notes": "keep me" })).await.assert_status(200);
    s.patch(&format!("/api/sets/{s1}"), json!({ "completed": true })).await.assert_status(200);
    assert_eq!(block_in_session(&s, session, block_id).await["notes"], "keep me");
}

// ---------------------------------------------------------------------------
// last_time history per exercise + session notes clearing
// ---------------------------------------------------------------------------

async fn user_session_on(s: &TestServer, user: i64, title: &str, date: &str) -> i64 {
    let r = s
        .post_as(user, "/api/sessions", json!({ "title": title, "session_date": date, "user_id": user }))
        .await;
    r.assert_status(201);
    r.json()["id"].as_i64().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn last_time_is_null_without_prior_history() {
    let s = TestServer::start().await;
    let session = session_on(&s, "Fresh", "2027-05-01").await;
    let b = block_named(&s, session, "Totally Unique Lift").await;
    assert_eq!(b["last_time"], Value::Null);
    let d = s.get(&format!("/api/sessions/{session}")).await.json();
    assert_eq!(d["blocks"][0]["last_time"], Value::Null);

    // A later session does not count as "last time" for an earlier one.
    let later = session_on(&s, "Later", "2027-05-10").await;
    let lb = block_named(&s, later, "Totally Unique Lift").await;
    let bid = b["id"].as_i64().unwrap();
    create_set(&s, lb["id"].as_i64().unwrap(), json!({ "weight": 50.0, "reps": 5 })).await;
    assert_eq!(block_in_session(&s, session, bid).await["last_time"], Value::Null);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn last_time_returns_most_recent_earlier_block_for_same_user() {
    let s = TestServer::start().await;
    let other = create_user(&s, "Other", "other-lasttime@example.com", "client").await;

    // Older prior session
    let old = session_on(&s, "Old", "2027-06-01").await;
    let ob = block_named(&s, old, "Bench Press").await["id"].as_i64().unwrap();
    create_set(&s, ob, json!({ "weight": 95.0, "reps": 8 })).await;

    // Most recent prior session (by library id, matched case-insensitively by name too)
    let recent = session_on(&s, "Recent Push", "2027-06-08").await;
    let rb = s
        .post(
            &format!("/api/sessions/{recent}/blocks"),
            json!({ "exercise_name": "bench press", "block_type": "strength", "weight_unit": "kg", "notes": "felt strong" }),
        )
        .await;
    rb.assert_status(201);
    let rb_id = rb.json()["id"].as_i64().unwrap();
    create_set(&s, rb_id, json!({ "weight": 60.0, "reps": 8, "notes": "warmup" })).await;
    create_set(&s, rb_id, json!({ "weight": 65.0, "reps": 6 })).await;

    // Later session: ignored
    let later = session_on(&s, "Later", "2027-06-20").await;
    let lb = block_named(&s, later, "Bench Press").await["id"].as_i64().unwrap();
    create_set(&s, lb, json!({ "weight": 999.0, "reps": 1 })).await;

    // Other user's session in between: ignored
    let theirs = user_session_on(&s, other, "Theirs", "2027-06-09").await;
    let other_cookie = s.cookie_for(other);
    let tb = request_with_cookie(
        s.addr,
        "POST",
        &format!("/api/sessions/{theirs}/blocks"),
        Some(json!({ "exercise_name": "Bench Press", "block_type": "strength" })),
        Some(&other_cookie),
    )
    .await;
    tb.assert_status(201);
    let tb_id = tb.json()["id"].as_i64().unwrap();
    request_with_cookie(
        s.addr,
        "POST",
        &format!("/api/blocks/{tb_id}/sets"),
        Some(json!({ "weight": 500.0, "reps": 1 })),
        Some(&other_cookie),
    )
    .await
    .assert_status(201);

    // Current session: POST returns last_time immediately
    let current = session_on(&s, "Today", "2027-06-10").await;
    let cb = block_named(&s, current, "Bench Press").await;
    let lt = &cb["last_time"];
    assert_eq!(lt["session_id"].as_i64(), Some(recent));
    assert_eq!(lt["session_date"], "2027-06-08");
    assert_eq!(lt["session_title"], "Recent Push");
    assert_eq!(lt["weight_unit"], "kg");
    assert_eq!(lt["notes"], "felt strong\nSet 1: warmup");
    let sets = lt["sets"].as_array().unwrap();
    assert_eq!(sets.len(), 2);
    assert_eq!(sets[0]["weight"], 60.0);
    assert_eq!(sets[0]["reps"], 8);
    assert_eq!(sets[0]["notes"], "warmup");
    assert_eq!(sets[1]["weight"], 65.0);
    assert_eq!(sets[1]["set_number"], 2);

    // GET session and PATCH block include the same last_time
    let cb_id = cb["id"].as_i64().unwrap();
    assert_eq!(block_in_session(&s, current, cb_id).await["last_time"], *lt);
    let patched = s.patch(&format!("/api/blocks/{cb_id}"), json!({ "notes": "x" })).await;
    patched.assert_status(200);
    assert_eq!(patched.json()["last_time"], *lt);

    // Same-day earlier session (smaller id) wins over older dates
    let same_day = session_on(&s, "Same day earlier", "2027-06-10").await;
    let sb = block_named(&s, same_day, "Bench Press").await["id"].as_i64().unwrap();
    create_set(&s, sb, json!({ "weight": 70.0, "reps": 5 })).await;
    let after = session_on(&s, "Same day later", "2027-06-10").await;
    let ab = block_named(&s, after, "Bench Press").await;
    assert_eq!(ab["last_time"]["session_id"].as_i64(), Some(same_day));
    assert_eq!(ab["last_time"]["sets"][0]["weight"], 70.0);
    // ...but the earlier same-day session itself does not see the later one
    assert_eq!(block_in_session(&s, same_day, sb).await["last_time"]["session_id"].as_i64(), Some(current));

    // The other user's history only sees their own sessions
    let their_next = user_session_on(&s, other, "Theirs next", "2027-06-15").await;
    let tnb = request_with_cookie(
        s.addr,
        "POST",
        &format!("/api/sessions/{their_next}/blocks"),
        Some(json!({ "exercise_name": "Bench Press", "block_type": "strength" })),
        Some(&other_cookie),
    )
    .await;
    tnb.assert_status(201);
    assert_eq!(tnb.json()["last_time"]["session_id"].as_i64(), Some(theirs));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_notes_can_be_updated_and_cleared() {
    let s = TestServer::start().await;
    let session = session_on(&s, "Notes", "2027-07-01").await;
    let url = format!("/api/sessions/{session}");

    let r = s.patch(&url, json!({ "notes": "  slept well, good energy " })).await;
    r.assert_status(200);
    assert_eq!(r.json()["notes"], "slept well, good energy");
    assert_eq!(s.get(&url).await.json()["notes"], "slept well, good energy");

    // Other fields unchanged when only notes omitted
    let r = s.patch(&url, json!({ "title": "Notes renamed" })).await;
    r.assert_status(200);
    assert_eq!(r.json()["notes"], "slept well, good energy");

    let r = s.patch(&url, json!({ "notes": "" })).await;
    r.assert_status(200);
    assert_eq!(r.json()["notes"], Value::Null);
    s.patch(&url, json!({ "notes": "again" })).await.assert_status(200);
    let r = s.patch(&url, json!({ "notes": "   " })).await;
    r.assert_status(200);
    assert_eq!(r.json()["notes"], Value::Null);
    let d = s.get(&url).await.json();
    assert_eq!(d["notes"], Value::Null);
    assert_eq!(d["title"], "Notes renamed");
}

// ---------------------------------------------------------------------------
// Pre-session flow: readiness, goals, workout templates, repeat past session
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn builtin_templates_are_seeded_and_filterable_by_goal() {
    let s = TestServer::start().await;
    let r = s.get("/api/templates").await;
    r.assert_status(200);
    let all = r.json();
    let all = all.as_array().unwrap();
    let builtins: Vec<&Value> = all.iter().filter(|t| t["is_builtin"] == true).collect();
    let names: Vec<&str> = builtins.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        vec![
            "Full Body A",
            "Push Day",
            "Pull Day",
            "Leg Day",
            "Chest Day (Bro Split)",
            "Back Day (Bro Split)",
            "Arms & Shoulders",
            "Cardio & Conditioning",
        ]
    );
    let full_body = builtins[0];
    assert_eq!(full_body["goal"], "full_body");
    assert_eq!(full_body["user_id"], Value::Null);
    let blocks = full_body["blocks"].as_array().unwrap();
    let summary: Vec<(&str, i64)> = blocks
        .iter()
        .map(|b| (b["exercise_name"].as_str().unwrap(), b["default_sets"].as_i64().unwrap()))
        .collect();
    assert_eq!(
        summary,
        vec![("Back Squat", 3), ("Bench Press", 3), ("Barbell Row", 3), ("Overhead Press", 3), ("Plank", 3)]
    );
    // Every built-in block links to the library.
    for t in &builtins {
        for b in t["blocks"].as_array().unwrap() {
            assert!(b["exercise_id"].is_i64(), "{} / {} not linked", t["name"], b["exercise_name"]);
            assert!(b["muscle_group"].is_string());
        }
    }
    let cardio = builtins.iter().find(|t| t["name"] == "Cardio & Conditioning").unwrap();
    assert_eq!(cardio["goal"], "cardio");
    assert_eq!(cardio["blocks"][0]["block_type"], "conditioning");
    assert_eq!(cardio["blocks"][0]["default_sets"], 1);

    let r = s.get("/api/templates?goal=cardio").await;
    r.assert_status(200);
    let cardio_list = r.json();
    assert_eq!(cardio_list.as_array().unwrap().len(), 1);
    assert_eq!(cardio_list[0]["name"], "Cardio & Conditioning");
    let specific = s.get("/api/templates?goal=specific_day").await.json();
    assert_eq!(specific.as_array().unwrap().len(), 6);
    s.get("/api/templates?goal=nope").await.assert_status(400);

    // Custom template creation
    let r = s
        .post(
            "/api/templates",
            json!({ "name": "My Upper", "goal": "specific_day", "blocks": [
                { "exercise_name": "Bench Press", "default_sets": 5 },
                { "exercise_id": cardio["blocks"][0]["exercise_id"], "default_sets": 1 }
            ] }),
        )
        .await;
    r.assert_status(201);
    let mine = r.json();
    assert_eq!(mine["is_builtin"], false);
    assert_eq!(mine["user_id"], 1);
    assert_eq!(mine["blocks"][0]["default_sets"], 5);
    assert_eq!(mine["blocks"][0]["muscle_group"], "chest");
    assert_eq!(mine["blocks"][1]["exercise_name"], "Treadmill Run");
    assert_eq!(mine["blocks"][1]["block_type"], "conditioning");
    let all = s.get("/api/templates").await.json();
    let all = all.as_array().unwrap();
    assert_eq!(all.len(), 9);
    assert_eq!(all[8]["name"], "My Upper"); // built-ins first

    s.post("/api/templates", json!({ "name": "  " })).await.assert_status(400);
    s.post("/api/templates", json!({ "name": "x", "goal": "legs" })).await.assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_with_readiness_goal_and_template() {
    let s = TestServer::start().await;
    let templates = s.get("/api/templates").await.json();
    let push = templates.as_array().unwrap().iter().find(|t| t["name"] == "Push Day").unwrap().clone();
    let push_id = push["id"].as_i64().unwrap();

    let r = s
        .post(
            "/api/sessions",
            json!({
                "title": "Push Day", "session_date": "2027-08-02", "weight_unit": "kg",
                "readiness_sleep": 4, "readiness_energy": 5, "readiness_stress": 2, "readiness_mood": 4,
                "goal": "specific_day", "template_id": push_id
            }),
        )
        .await;
    r.assert_status(201);
    let created = r.json();
    assert_eq!(created["readiness_sleep"], 4);
    assert_eq!(created["readiness_energy"], 5);
    assert_eq!(created["readiness_stress"], 2);
    assert_eq!(created["readiness_mood"], 4);
    assert_eq!(created["goal"], "specific_day");
    let sid = created["id"].as_i64().unwrap();

    let d = s.get(&format!("/api/sessions/{sid}")).await.json();
    assert_eq!(d["readiness_mood"], 4);
    assert_eq!(d["goal"], "specific_day");
    let blocks = d["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 5);
    assert_eq!(blocks[0]["exercise_name"], "Bench Press");
    assert_eq!(blocks[0]["sets"].as_array().unwrap().len(), 4);
    assert_eq!(blocks[1]["sets"].as_array().unwrap().len(), 3);
    for b in blocks {
        assert_eq!(b["weight_unit"], "kg");
        for set in b["sets"].as_array().unwrap() {
            assert_eq!(set["weight"], Value::Null);
            assert_eq!(set["reps"], Value::Null);
            assert_eq!(set["completed"], false);
        }
    }
    let list = s.get("/api/sessions").await.json();
    let listed = list.as_array().unwrap().iter().find(|x| x["id"].as_i64() == Some(sid)).unwrap().clone();
    assert_eq!(listed["readiness_energy"], 5);
    assert_eq!(listed["goal"], "specific_day");

    // Plain sessions have null readiness/goal
    let plain = s.get("/api/sessions/1").await.json();
    assert_eq!(plain["readiness_sleep"], Value::Null);
    assert_eq!(plain["goal"], Value::Null);

    // Validation
    for bad in [
        json!({ "title": "x", "readiness_sleep": 0 }),
        json!({ "title": "x", "readiness_energy": 6 }),
        json!({ "title": "x", "readiness_stress": -1 }),
        json!({ "title": "x", "readiness_mood": 10 }),
        json!({ "title": "x", "goal": "legs" }),
        json!({ "title": "x", "template_id": push_id, "copy_from_session_id": 1 }),
    ] {
        s.post("/api/sessions", bad).await.assert_status(400);
    }
    s.post("/api/sessions", json!({ "title": "x", "template_id": 999999 })).await.assert_status(404);
    s.post("/api/sessions", json!({ "title": "x", "copy_from_session_id": 999999 })).await.assert_status(404);

    // PATCH readiness/goal
    let r = s
        .patch(&format!("/api/sessions/{sid}"), json!({ "readiness_sleep": 3, "goal": "custom" }))
        .await;
    r.assert_status(200);
    assert_eq!(r.json()["readiness_sleep"], 3);
    assert_eq!(r.json()["readiness_energy"], 5);
    assert_eq!(r.json()["goal"], "custom");
    assert_eq!(r.json()["title"], "Push Day");
    // Zero readiness scores and empty goal clear the stored values.
    let cleared = s
        .patch(&format!("/api/sessions/{sid}"), json!({ "readiness_mood": 0, "readiness_sleep": 0, "goal": "" }))
        .await;
    cleared.assert_status(200);
    assert_eq!(cleared.json()["readiness_mood"], Value::Null);
    assert_eq!(cleared.json()["readiness_sleep"], Value::Null);
    assert_eq!(cleared.json()["readiness_energy"], 5);
    assert_eq!(cleared.json()["goal"], Value::Null);
    s.patch(&format!("/api/sessions/{sid}"), json!({ "readiness_mood": 6 })).await.assert_status(400);
    s.patch(&format!("/api/sessions/{sid}"), json!({ "readiness_stress": -1 })).await.assert_status(400);
    s.patch(&format!("/api/sessions/{sid}"), json!({ "goal": "nope" })).await.assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_copied_from_past_session_has_empty_sets_and_last_time() {
    let s = TestServer::start().await;
    let past = session_on(&s, "Leg Day Past", "2027-09-01").await;
    let squat = block_named(&s, past, "Back Squat").await["id"].as_i64().unwrap();
    create_set(&s, squat, json!({ "weight": 185.0, "reps": 5 })).await;
    create_set(&s, squat, json!({ "weight": 195.0, "reps": 5 })).await;
    let run = s
        .post(
            &format!("/api/sessions/{past}/blocks"),
            json!({ "exercise_name": "Treadmill Run", "block_type": "conditioning", "weight_unit": "kg" }),
        )
        .await
        .json();
    create_set(&s, run["id"].as_i64().unwrap(), json!({})).await;
    s.patch(&format!("/api/sets/{}", {
        let d = s.get(&format!("/api/sessions/{past}")).await.json();
        d["blocks"][0]["sets"][0]["id"].as_i64().unwrap()
    }), json!({ "completed": true })).await.assert_status(200);

    let r = s
        .post(
            "/api/sessions",
            json!({ "title": "Leg Day Repeat", "session_date": "2027-09-08", "copy_from_session_id": past }),
        )
        .await;
    r.assert_status(201);
    let sid = r.json()["id"].as_i64().unwrap();
    let d = s.get(&format!("/api/sessions/{sid}")).await.json();
    let blocks = d["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0]["exercise_name"], "Back Squat");
    assert!(blocks[0]["exercise_id"].is_i64());
    assert_eq!(blocks[0]["muscle_group"], "legs");
    assert_eq!(blocks[0]["sets"].as_array().unwrap().len(), 2);
    for set in blocks[0]["sets"].as_array().unwrap() {
        assert_eq!(set["weight"], Value::Null);
        assert_eq!(set["reps"], Value::Null);
        assert_eq!(set["completed"], false);
    }
    assert_eq!(blocks[1]["exercise_name"], "Treadmill Run");
    assert_eq!(blocks[1]["block_type"], "conditioning");
    assert_eq!(blocks[1]["weight_unit"], "kg");
    assert_eq!(blocks[1]["sets"].as_array().unwrap().len(), 1);

    // last_time points at the past session automatically
    assert_eq!(blocks[0]["last_time"]["session_id"].as_i64(), Some(past));
    assert_eq!(blocks[0]["last_time"]["sets"][0]["weight"], 185.0);
    assert_eq!(blocks[0]["last_time"]["sets"][1]["weight"], 195.0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_can_be_saved_as_template() {
    let s = TestServer::start().await;
    let session = session_on(&s, "My Push", "2027-10-01").await;
    s.patch(&format!("/api/sessions/{session}"), json!({ "goal": "specific_day" })).await.assert_status(200);
    let bench = block_named(&s, session, "Bench Press").await["id"].as_i64().unwrap();
    for _ in 0..4 {
        create_set(&s, bench, json!({ "weight": 135.0, "reps": 8 })).await;
    }
    let raise = block_named(&s, session, "Lateral Raise").await["id"].as_i64().unwrap();
    create_set(&s, raise, json!({ "weight": 20.0, "reps": 12 })).await;

    let r = s
        .post(&format!("/api/sessions/{session}/save-template"), json!({ "name": "Saved Push" }))
        .await;
    r.assert_status(201);
    let t = r.json();
    assert_eq!(t["name"], "Saved Push");
    assert_eq!(t["goal"], "specific_day"); // defaults to the session's goal
    assert_eq!(t["is_builtin"], false);
    assert_eq!(t["user_id"], 1);
    let blocks = t["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0]["exercise_name"], "Bench Press");
    assert_eq!(blocks[0]["default_sets"], 4);
    assert_eq!(blocks[1]["exercise_name"], "Lateral Raise");
    assert_eq!(blocks[1]["default_sets"], 1);

    // Defaults: name = session title, and it shows up in GET /api/templates
    let r = s.post(&format!("/api/sessions/{session}/save-template"), json!({})).await;
    r.assert_status(201);
    assert_eq!(r.json()["name"], "My Push");
    let all = s.get("/api/templates").await.json();
    assert_eq!(all.as_array().unwrap().len(), 10);

    // The saved template can start a new session
    let tid = t["id"].as_i64().unwrap();
    let r = s.post("/api/sessions", json!({ "title": "Saved Push", "template_id": tid })).await;
    r.assert_status(201);
    let d = s.get(&format!("/api/sessions/{}", r.json()["id"])).await.json();
    assert_eq!(d["blocks"][0]["sets"].as_array().unwrap().len(), 4);

    s.post("/api/sessions/999999/save-template", json!({})).await.assert_status(404);
    s.post(&format!("/api/sessions/{session}/save-template"), json!({ "goal": "bad" })).await.assert_status(400);
}

// ---------------------------------------------------------------------------
// Archiving (soft-delete) and restoring a session
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_can_be_archived_and_restored_with_data_preserved() {
    let s = TestServer::start().await;
    let session = session_on(&s, "Accidental", "2027-11-01").await;
    let keep = session_on(&s, "Keep me", "2027-11-01").await;
    let block = block_named(&s, session, "Bench Press").await["id"].as_i64().unwrap();
    create_set(&s, block, json!({ "weight": 100.0, "reps": 5 })).await;
    create_set(&s, block, json!({ "weight": 100.0, "reps": 5 })).await;
    // A later session whose Bench Press last_time points at the session we'll archive.
    let later = session_on(&s, "Later", "2027-11-03").await;
    let later_block = block_named(&s, later, "Bench Press").await["id"].as_i64().unwrap();

    let count = |sql: &str, id: i64| -> i64 {
        let conn = rusqlite::Connection::open(&s.db_path).unwrap();
        conn.query_row(sql, [id], |r| r.get(0)).unwrap()
    };
    let ids = |v: Value| -> Vec<i64> { v.as_array().unwrap().iter().map(|x| x["id"].as_i64().unwrap()).collect() };

    let before = block_in_session(&s, later, later_block).await;
    assert_eq!(before["last_time"]["session_id"].as_i64(), Some(session));
    let rc_before = s
        .get("/api/recovery-check?date=2027-11-02&exercise_name=Bench%20Press")
        .await
        .json();
    assert!(rc_before["same_exercise_dates"].as_array().unwrap().iter().any(|d| d == "2027-11-01"));

    // Archive
    let r = s.delete(&format!("/api/sessions/{session}")).await;
    r.assert_status(204);
    assert!(r.body.is_empty(), "204 should have an empty body, got {:?}", r.body);

    s.get(&format!("/api/sessions/{session}")).await.assert_status(404);
    let list = ids(s.get("/api/sessions").await.json());
    assert!(!list.contains(&session));
    assert!(list.contains(&keep));
    assert!(!ids(s.get("/api/sessions?archived=false").await.json()).contains(&session));

    // Blocks and sets are preserved in SQLite.
    assert_eq!(count("SELECT COUNT(*) FROM sessions WHERE id = ?1", session), 1);
    assert_eq!(count("SELECT COUNT(*) FROM blocks WHERE session_id = ?1", session), 1);
    assert_eq!(count("SELECT COUNT(*) FROM sets WHERE block_id = ?1", block), 2);
    assert_eq!(count("SELECT COUNT(*) FROM sessions WHERE id = ?1 AND archived_at IS NOT NULL", session), 1);

    // Listed among archived sessions
    let archived = ids(s.get("/api/sessions?archived=true").await.json());
    assert_eq!(archived, vec![session]);

    // Archived session no longer counts for last_time or recovery-check
    let after = block_in_session(&s, later, later_block).await;
    assert_ne!(after["last_time"]["session_id"].as_i64(), Some(session));
    let rc_after = s
        .get("/api/recovery-check?date=2027-11-02&exercise_name=Bench%20Press")
        .await
        .json();
    assert!(!rc_after["same_exercise_dates"].as_array().unwrap().iter().any(|d| d == "2027-11-01"));

    // Archiving again / non-existent -> 404
    s.delete(&format!("/api/sessions/{session}")).await.assert_status(404);
    s.delete("/api/sessions/999999").await.assert_status(404);

    // Restore
    let r = s.post(&format!("/api/sessions/{session}/restore"), json!({})).await;
    r.assert_status(200);
    assert_eq!(r.json()["id"].as_i64(), Some(session));
    assert_eq!(r.json()["title"], "Accidental");
    let d = s.get(&format!("/api/sessions/{session}")).await;
    d.assert_status(200);
    let d = d.json();
    assert_eq!(d["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(d["blocks"][0]["sets"].as_array().unwrap().len(), 2);
    assert_eq!(d["blocks"][0]["sets"][0]["weight"], 100.0);
    assert!(ids(s.get("/api/sessions").await.json()).contains(&session));
    assert!(ids(s.get("/api/sessions?archived=true").await.json()).is_empty());
    let restored = block_in_session(&s, later, later_block).await;
    assert_eq!(restored["last_time"]["session_id"].as_i64(), Some(session));

    // Restoring a non-archived or missing session -> 404
    s.post(&format!("/api/sessions/{session}/restore"), json!({})).await.assert_status(404);
    s.post("/api/sessions/999999/restore", json!({})).await.assert_status(404);
}


// ---------------------------------------------------------------------------
// Auth: register, login, logout, profile, per-user isolation
// ---------------------------------------------------------------------------

struct AuthResponse {
    status: u16,
    body: String,
    headers: Vec<(String, String)>,
}

impl AuthResponse {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("invalid JSON ({e}): {:?}", self.body))
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The session cookie pair from Set-Cookie.
    fn cookie(&self) -> String {
        let set = self.header("set-cookie").expect("Set-Cookie header");
        set.split(';').next().unwrap().trim().to_string()
    }
}

async fn auth_request(
    s: &TestServer,
    method: &str,
    path: &str,
    body: Option<Value>,
    cookie: Option<&str>,
    bearer: Option<&str>,
) -> AuthResponse {
    let addr = s.addr;
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let mut extra = String::new();
    if let Some(c) = cookie {
        extra.push_str(&format!("Cookie: {c}\r\n"));
    }
    if let Some(b) = bearer {
        extra.push_str(&format!("Authorization: Bearer {b}\r\n"));
    }
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(req.as_bytes()).await.expect("write request");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.expect("read response");
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("header terminator");
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let mut payload = raw[split + 4..].to_vec();
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .expect("status code");
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect();
    if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        payload = decode_chunked(&payload);
    }
    AuthResponse {
        status,
        body: String::from_utf8(payload).expect("utf-8 body"),
        headers,
    }
}

async fn register(s: &TestServer, name: &str, email: &str, password: &str) -> AuthResponse {
    auth_request(
        s,
        "POST",
        "/api/auth/register",
        Some(json!({ "name": name, "email": email, "password": password })),
        None,
        None,
    )
    .await
}

fn assert_session_cookie(r: &AuthResponse) {
    let set = r.header("set-cookie").expect("Set-Cookie header");
    assert!(set.starts_with("gym_note_session="), "cookie: {set}");
    for attr in ["HttpOnly", "SameSite=Lax", "Path=/", "Max-Age=2592000"] {
        assert!(set.contains(attr), "cookie missing {attr}: {set}");
    }
    let token = set.split(';').next().unwrap().trim_start_matches("gym_note_session=");
    assert_eq!(token.len(), 64, "token should be 64 hex chars: {token}");
    assert!(token.chars().all(|c| c.is_ascii_hexdigit()), "token hex: {token}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auth_register_sets_cookie_and_me_returns_user() {
    let s = TestServer::start().await;
    let bad = register(&s, "Short", "short@example.com", "1234567").await;
    assert_eq!(bad.status, 400, "{}", bad.body);
    let bad = register(&s, "NoEmail", "not-an-email", "password123").await;
    assert_eq!(bad.status, 400, "{}", bad.body);

    let r = auth_request(
        &s,
        "POST",
        "/api/auth/register",
        Some(json!({ "name": "  Alice ", "email": " Alice@Example.COM ", "password": "password123", "phone": "555-0100" })),
        None,
        None,
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_session_cookie(&r);
    let user = r.json();
    assert_eq!(user["name"], "Alice");
    assert_eq!(user["email"], "alice@example.com");
    assert_eq!(user["phone"], "555-0100");
    assert_eq!(user["role"], "client");
    assert!(user.get("password_hash").is_none(), "password_hash must never be returned");

    let me = auth_request(&s, "GET", "/api/auth/me", None, Some(&r.cookie()), None).await;
    assert_eq!(me.status, 200, "{}", me.body);
    assert_eq!(me.json()["id"], user["id"]);
    assert!(me.json().get("password_hash").is_none());

    // Bearer token works too.
    let token = r.cookie().trim_start_matches("gym_note_session=").to_string();
    let me = auth_request(&s, "GET", "/api/auth/me", None, None, Some(&token)).await;
    assert_eq!(me.status, 200, "{}", me.body);

    let anon = auth_request(&s, "GET", "/api/auth/me", None, None, None).await;
    assert_eq!(anon.status, 401);
    let bogus = auth_request(&s, "GET", "/api/auth/me", None, Some("gym_note_session=deadbeef"), None).await;
    assert_eq!(bogus.status, 401);

    // Duplicate email (case-insensitive): invite-only now, so without a code it is refused.
    let dup = register(&s, "Alice Two", "ALICE@example.com", "password123").await;
    assert_eq!(dup.status, 403, "{}", dup.body);

    // Trainer role is allowed (with an invite approved by Alice, the admin).
    let code = invite(&s, &r.cookie(), "coach@example.com").await;
    let t = auth_request(
        &s,
        "POST",
        "/api/auth/register",
        Some(json!({ "name": "Coach", "email": "coach@example.com", "password": "password123", "role": "trainer", "invite_code": code })),
        None,
        None,
    )
    .await;
    assert_eq!(t.status, 201, "{}", t.body);
    assert_eq!(t.json()["role"], "trainer");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auth_login_logout_flow() {
    let s = TestServer::start().await;
    register(&s, "Alice", "alice@example.com", "password123").await;
    let login = |email: &'static str, password: &'static str| {
        auth_request(&s, "POST", "/api/auth/login", Some(json!({ "email": email, "password": password })), None, None)
    };

    let ok = login("ALICE@example.com", "password123").await;
    assert_eq!(ok.status, 200, "{}", ok.body);
    assert_session_cookie(&ok);
    assert_eq!(ok.json()["email"], "alice@example.com");

    let wrong = login("alice@example.com", "wrong-password").await;
    assert_eq!(wrong.status, 401);
    assert_eq!(wrong.json()["error"], "Invalid email or password");
    let unknown = login("nobody@example.com", "password123").await;
    assert_eq!(unknown.status, 401);
    assert_eq!(unknown.json()["error"], "Invalid email or password");

    // A legacy user without a password can't log in.
    s.post("/api/users", json!({ "name": "Legacy", "email": "legacy@example.com" })).await;
    let legacy = login("legacy@example.com", "password123").await;
    assert_eq!(legacy.status, 401);

    let cookie = ok.cookie();
    let me = auth_request(&s, "GET", "/api/auth/me", None, Some(&cookie), None).await;
    assert_eq!(me.status, 200);

    let out = auth_request(&s, "POST", "/api/auth/logout", None, Some(&cookie), None).await;
    assert_eq!(out.status, 204);
    let cleared = out.header("set-cookie").expect("clearing cookie");
    assert!(cleared.starts_with("gym_note_session=;"), "{cleared}");
    assert!(cleared.contains("Max-Age=0"), "{cleared}");

    let me = auth_request(&s, "GET", "/api/auth/me", None, Some(&cookie), None).await;
    assert_eq!(me.status, 401, "old cookie must be invalid after logout");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auth_update_profile_and_password() {
    let s = TestServer::start().await;
    let r = register(&s, "Alice", "alice@example.com", "password123").await;
    let cookie = r.cookie();

    let anon = auth_request(&s, "PATCH", "/api/auth/me", Some(json!({ "name": "X" })), None, None).await;
    assert_eq!(anon.status, 401);

    let upd = auth_request(
        &s,
        "PATCH",
        "/api/auth/me",
        Some(json!({ "name": "Alice Smith", "phone": "555-0199" })),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(upd.status, 200, "{}", upd.body);
    assert_eq!(upd.json()["name"], "Alice Smith");
    assert_eq!(upd.json()["phone"], "555-0199");

    // Empty phone clears it.
    let upd = auth_request(&s, "PATCH", "/api/auth/me", Some(json!({ "phone": "" })), Some(&cookie), None).await;
    assert_eq!(upd.status, 200, "{}", upd.body);
    assert!(upd.json()["phone"].is_null());

    let empty_name = auth_request(&s, "PATCH", "/api/auth/me", Some(json!({ "name": "  " })), Some(&cookie), None).await;
    assert_eq!(empty_name.status, 400);

    // Wrong current password is rejected.
    let bad = auth_request(
        &s,
        "PATCH",
        "/api/auth/me",
        Some(json!({ "current_password": "nope-nope", "new_password": "newpassword1" })),
        Some(&cookie),
        None,
    )
    .await;
    assert!(bad.status == 400 || bad.status == 401, "{}", bad.status);

    // Missing current password is rejected.
    let bad = auth_request(&s, "PATCH", "/api/auth/me", Some(json!({ "new_password": "newpassword1" })), Some(&cookie), None).await;
    assert_eq!(bad.status, 400);

    // Too-short new password is rejected.
    let bad = auth_request(
        &s,
        "PATCH",
        "/api/auth/me",
        Some(json!({ "current_password": "password123", "new_password": "short" })),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(bad.status, 400);

    let ok = auth_request(
        &s,
        "PATCH",
        "/api/auth/me",
        Some(json!({ "current_password": "password123", "new_password": "newpassword1" })),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(ok.status, 200, "{}", ok.body);
    assert_eq!(ok.json()["name"], "Alice Smith");

    let old = auth_request(&s, "POST", "/api/auth/login", Some(json!({ "email": "alice@example.com", "password": "password123" })), None, None).await;
    assert_eq!(old.status, 401, "old password must stop working");
    let new = auth_request(&s, "POST", "/api/auth/login", Some(json!({ "email": "alice@example.com", "password": "newpassword1" })), None, None).await;
    assert_eq!(new.status, 200, "{}", new.body);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auth_sessions_are_isolated_per_user() {
    let s = TestServer::start().await;
    // Alice is the first user, so she becomes the admin and approves Bob's signup request.
    let alice = register(&s, "Alice", "alice@example.com", "password123").await;
    assert_eq!(alice.json()["is_admin"], true);
    let bob_code = invite(&s, &alice.cookie(), "bob@example.com").await;
    let bob = register_invited(&s, "Bob", "bob@example.com", "password123", &bob_code).await;
    assert_eq!(bob.status, 201, "{}", bob.body);
    assert_eq!(bob.json()["is_admin"], false);
    let a = alice.cookie();
    let b = bob.cookie();
    let alice_id = alice.json()["id"].as_i64().unwrap();
    let bob_id = bob.json()["id"].as_i64().unwrap();

    // user_id omitted -> owned by the logged-in user.
    let sa = auth_request(&s, "POST", "/api/sessions", Some(json!({ "title": "Alice push" })), Some(&a), None).await;
    assert_eq!(sa.status, 201, "{}", sa.body);
    assert_eq!(sa.json()["user_id"], alice_id);
    let sb = auth_request(&s, "POST", "/api/sessions", Some(json!({ "title": "Bob pull" })), Some(&b), None).await;
    assert_eq!(sb.status, 201, "{}", sb.body);
    assert_eq!(sb.json()["user_id"], bob_id);
    let alice_session = sa.json()["id"].as_i64().unwrap();
    let bob_session = sb.json()["id"].as_i64().unwrap();

    // A client cannot create another user's session.
    let forbidden = auth_request(&s, "POST", "/api/sessions", Some(json!({ "title": "Sneaky", "user_id": bob_id })), Some(&a), None).await;
    assert_eq!(forbidden.status, 403, "{}", forbidden.body);

    let la = auth_request(&s, "GET", &format!("/api/sessions?user_id={bob_id}"), None, Some(&a), None).await;
    assert_eq!(la.status, 200);
    let ids: Vec<i64> = la.json().as_array().unwrap().iter().map(|x| x["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, vec![alice_session], "Alice only sees her own session");

    let lb = auth_request(&s, "GET", "/api/sessions", None, Some(&b), None).await;
    let ids: Vec<i64> = lb.json().as_array().unwrap().iter().map(|x| x["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, vec![bob_session], "Bob only sees his own session");

    let own = auth_request(&s, "GET", &format!("/api/sessions/{alice_session}"), None, Some(&a), None).await;
    assert_eq!(own.status, 200);

    let path = format!("/api/sessions/{bob_session}");
    assert_eq!(auth_request(&s, "GET", &path, None, Some(&a), None).await.status, 404);
    assert_eq!(auth_request(&s, "PATCH", &path, Some(json!({ "title": "Hacked" })), Some(&a), None).await.status, 404);
    assert_eq!(auth_request(&s, "POST", &format!("{path}/blocks"), Some(json!({ "block_type": "strength", "exercise_name": "Squat" })), Some(&a), None).await.status, 404);
    assert_eq!(auth_request(&s, "POST", &format!("{path}/save-template"), Some(json!({})), Some(&a), None).await.status, 404);
    assert_eq!(auth_request(&s, "DELETE", &path, None, Some(&a), None).await.status, 404);
    assert_eq!(auth_request(&s, "POST", &format!("{path}/restore"), Some(json!({})), Some(&a), None).await.status, 404);

    // Bob's session is untouched and still visible to Bob.
    let still = auth_request(&s, "GET", &path, None, Some(&b), None).await;
    assert_eq!(still.status, 200, "{}", still.body);
    assert_eq!(still.json()["title"], "Bob pull");

    // Templates: Alice's custom template is hidden from Bob; built-ins remain.
    let t = auth_request(&s, "POST", "/api/templates", Some(json!({ "name": "Alice template", "goal": "custom" })), Some(&a), None).await;
    assert_eq!(t.status, 201, "{}", t.body);
    assert_eq!(t.json()["user_id"], alice_id);
    let ta = auth_request(&s, "GET", "/api/templates", None, Some(&a), None).await.json();
    let tb = auth_request(&s, "GET", "/api/templates", None, Some(&b), None).await.json();
    let names = |v: &Value| v.as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert!(names(&ta).contains(&"Alice template".to_string()));
    assert!(!names(&tb).contains(&"Alice template".to_string()), "Bob must not see Alice's template");
    assert!(tb.as_array().unwrap().iter().any(|x| x["is_builtin"] == true), "built-ins still listed");
}


// ---------------------------------------------------------------------------
// Invite-only waitlist, honeypot, flagging, rate limiting, admin approval
// ---------------------------------------------------------------------------

async fn request_access(s: &TestServer, body: Value) -> AuthResponse {
    auth_request(s, "POST", "/api/auth/request-access", Some(body), None, None).await
}

async fn list_requests(s: &TestServer, admin_cookie: &str) -> Vec<Value> {
    let r = auth_request(s, "GET", "/api/admin/signup-requests", None, Some(admin_cookie), None).await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.json().as_array().unwrap().clone()
}

fn find_request<'a>(rows: &'a [Value], email: &str) -> &'a Value {
    rows.iter().find(|r| r["email"] == email).unwrap_or_else(|| panic!("no request for {email}"))
}

/// Request access for email, approve it as admin, return the invite code.
async fn invite(s: &TestServer, admin_cookie: &str, email: &str) -> String {
    let r = request_access(s, json!({ "email": email })).await;
    assert!(r.status == 201 || r.status == 200, "{}", r.body);
    let rows = list_requests(s, admin_cookie).await;
    let id = find_request(&rows, &email.to_lowercase())["id"].as_i64().unwrap();
    let a = auth_request(s, "POST", &format!("/api/admin/signup-requests/{id}/approve"), Some(json!({})), Some(admin_cookie), None).await;
    assert_eq!(a.status, 200, "{}", a.body);
    a.json()["invite_code"].as_str().unwrap().to_string()
}

async fn register_invited(s: &TestServer, name: &str, email: &str, password: &str, code: &str) -> AuthResponse {
    auth_request(
        s,
        "POST",
        "/api/auth/register",
        Some(json!({ "name": name, "email": email, "password": password, "invite_code": code })),
        None,
        None,
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invite_first_user_bootstraps_admin() {
    let s = TestServer::start().await;
    let st = auth_request(&s, "GET", "/api/auth/status", None, None, None).await;
    assert_eq!(st.status, 200);
    assert_eq!(st.json()["needs_setup"], true);

    let admin = register(&s, "Owner", "owner@example.com", "password123").await;
    assert_eq!(admin.status, 201, "{}", admin.body);
    assert_eq!(admin.json()["is_admin"], true, "first user becomes admin");

    let st = auth_request(&s, "GET", "/api/auth/status", None, None, None).await;
    assert_eq!(st.json()["needs_setup"], false);

    let second = register(&s, "Second", "second@example.com", "password123").await;
    assert_eq!(second.status, 403, "{}", second.body);
    assert_eq!(second.json()["error"], "Invalid or expired invite code for this email.");

    let bogus = register_invited(&s, "Second", "second@example.com", "password123", "ABCD-2345").await;
    assert_eq!(bogus.status, 403, "{}", bogus.body);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invite_honeypot_is_silently_ignored() {
    let s = TestServer::start().await;
    let admin = register(&s, "Owner", "owner@example.com", "password123").await;
    let cookie = admin.cookie();

    let r = request_access(&s, json!({ "email": "bot@example.com", "website": "http://spam.example" })).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.json()["message"], "Request received! You'll get an invite code once approved.");
    assert!(list_requests(&s, &cookie).await.is_empty(), "honeypot must not store anything");

    // Blank honeypot is treated as a human.
    let r = request_access(&s, json!({ "email": "human@example.com", "website": "  " })).await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(list_requests(&s, &cookie).await.len(), 1);

    let bad = request_access(&s, json!({ "email": "not an email" })).await;
    assert_eq!(bad.status, 400, "{}", bad.body);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invite_disposable_email_flagged_and_purged() {
    let s = TestServer::start().await;
    let admin = register(&s, "Owner", "owner@example.com", "password123").await;
    let cookie = admin.cookie();

    assert_eq!(request_access(&s, json!({ "email": "Foo@Mailinator.com" })).await.status, 201);
    assert_eq!(request_access(&s, json!({ "email": "real.person@example.com" })).await.status, 201);
    assert_eq!(request_access(&s, json!({ "email": "test@test.com" })).await.status, 201);
    // Duplicate request keeps the existing row and answers generically.
    assert_eq!(request_access(&s, json!({ "email": "foo@mailinator.com" })).await.status, 200);

    let rows = list_requests(&s, &cookie).await;
    assert_eq!(rows.len(), 3);
    assert_eq!(find_request(&rows, "foo@mailinator.com")["flagged_reason"], "disposable_domain");
    assert_eq!(find_request(&rows, "test@test.com")["flagged_reason"], "suspicious_pattern");
    assert!(find_request(&rows, "real.person@example.com")["flagged_reason"].is_null());
    assert!(rows[0].get("code_hash").is_none(), "code_hash is never listed");

    // Reject the real one, then purge removes flagged + rejected.
    let real_id = find_request(&rows, "real.person@example.com")["id"].as_i64().unwrap();
    // (leave real pending; purge should keep it)
    let _ = real_id;
    let p = auth_request(&s, "POST", "/api/admin/signup-requests/purge-flagged", Some(json!({})), Some(&cookie), None).await;
    assert_eq!(p.status, 200, "{}", p.body);
    assert_eq!(p.json()["deleted"], 2);
    let rows = list_requests(&s, &cookie).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["email"], "real.person@example.com");

    let rej = auth_request(&s, "POST", &format!("/api/admin/signup-requests/{real_id}/reject"), Some(json!({})), Some(&cookie), None).await;
    assert_eq!(rej.status, 200, "{}", rej.body);
    assert_eq!(rej.json()["status"], "rejected");
    let p = auth_request(&s, "POST", "/api/admin/signup-requests/purge-flagged", Some(json!({})), Some(&cookie), None).await;
    assert_eq!(p.json()["deleted"], 1);
    assert!(list_requests(&s, &cookie).await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invite_approve_register_reuse_and_admin_guard() {
    let s = TestServer::start().await;
    let admin = register(&s, "Owner", "owner@example.com", "password123").await;
    let admin_cookie = admin.cookie();

    let code = invite(&s, &admin_cookie, "newbie@example.com").await;
    assert_eq!(code.len(), 9, "{code}");
    assert_eq!(&code[4..5], "-");
    let rows = list_requests(&s, &admin_cookie).await;
    let row = find_request(&rows, "newbie@example.com");
    assert_eq!(row["status"], "approved");
    assert!(row["expires_at"].is_string());
    let req_id = row["id"].as_i64().unwrap();

    // Wrong email with a valid code fails.
    let wrong = register_invited(&s, "Other", "other@example.com", "password123", &code).await;
    assert_eq!(wrong.status, 403, "{}", wrong.body);

    // Code typed lowercase without the hyphen still works.
    let typed = code.replace('-', "").to_lowercase();
    let ok = register_invited(&s, "Newbie", "Newbie@example.com", "password123", &typed).await;
    assert_eq!(ok.status, 201, "{}", ok.body);
    assert_eq!(ok.json()["is_admin"], false);
    let newbie_cookie = ok.cookie();
    let rows = list_requests(&s, &admin_cookie).await;
    assert_eq!(find_request(&rows, "newbie@example.com")["status"], "used");

    // Code cannot be reused.
    let reuse = register_invited(&s, "Newbie2", "newbie@example.com", "password123", &code).await;
    assert_eq!(reuse.status, 403, "{}", reuse.body);

    // Non-admin gets 403 on admin endpoints; anonymous gets 401.
    for (method, path) in [
        ("GET", "/api/admin/signup-requests".to_string()),
        ("POST", format!("/api/admin/signup-requests/{req_id}/approve")),
        ("POST", format!("/api/admin/signup-requests/{req_id}/reject")),
        ("DELETE", format!("/api/admin/signup-requests/{req_id}")),
        ("POST", "/api/admin/signup-requests/purge-flagged".to_string()),
    ] {
        let r = auth_request(&s, method, &path, Some(json!({})), Some(&newbie_cookie), None).await;
        assert_eq!(r.status, 403, "{method} {path}: {}", r.body);
        let r = auth_request(&s, method, &path, Some(json!({})), None, None).await;
        assert_eq!(r.status, 401, "{method} {path}: {}", r.body);
    }

    // Admin can delete a request.
    assert_eq!(request_access(&s, json!({ "email": "gone@example.com" })).await.status, 201);
    let rows = list_requests(&s, &admin_cookie).await;
    let gone = find_request(&rows, "gone@example.com")["id"].as_i64().unwrap();
    let d = auth_request(&s, "DELETE", &format!("/api/admin/signup-requests/{gone}"), None, Some(&admin_cookie), None).await;
    assert_eq!(d.status, 204, "{}", d.body);
    let d = auth_request(&s, "DELETE", &format!("/api/admin/signup-requests/{gone}"), None, Some(&admin_cookie), None).await;
    assert_eq!(d.status, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invite_rate_limit_request_access() {
    let s = TestServer::start().await;
    for i in 0..5 {
        let r = request_access(&s, json!({ "email": format!("person{i}@example.com") })).await;
        assert_eq!(r.status, 201, "request {i}: {}", r.body);
    }
    let sixth = request_access(&s, json!({ "email": "person5@example.com" })).await;
    assert_eq!(sixth.status, 429, "{}", sixth.body);
    assert_eq!(sixth.json()["error"], "Too many attempts. Please wait a few minutes and try again.");

    // Still limited for the same IP.
    let again = request_access(&s, json!({ "email": "person6@example.com" })).await;
    assert_eq!(again.status, 429);
}


// ---------------------------------------------------------------------------
// GET /api/stats
// ---------------------------------------------------------------------------

async fn stats_session(s: &TestServer, cookie: &str, title: &str, date: &str) -> i64 {
    let r = auth_request(
        s,
        "POST",
        "/api/sessions",
        Some(json!({ "title": title, "session_date": date })),
        Some(cookie),
        None,
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.body);
    r.json()["id"].as_i64().unwrap()
}

async fn stats_block(s: &TestServer, cookie: &str, session: i64, name: &str, unit: &str) -> i64 {
    let r = auth_request(
        s,
        "POST",
        &format!("/api/sessions/{session}/blocks"),
        Some(json!({ "exercise_name": name, "block_type": "strength", "weight_unit": unit })),
        Some(cookie),
        None,
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.body);
    r.json()["id"].as_i64().unwrap()
}

async fn stats_set(s: &TestServer, cookie: &str, block: i64, body: Value) {
    let r = auth_request(s, "POST", &format!("/api/blocks/{block}/sets"), Some(body), Some(cookie), None).await;
    assert_eq!(r.status, 201, "{}", r.body);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stats_requires_login_and_counts_per_user() {
    let s = TestServer::start().await;
    let anon = auth_request(&s, "GET", "/api/stats", None, None, None).await;
    assert_eq!(anon.status, 401);

    // Alice is the first user (admin). Bob joins with an invite.
    let alice = register(&s, "Alice", "alice@example.com", "password123").await;
    let a = alice.cookie();
    let code = invite(&s, &a, "bob@example.com").await;
    let bob = register_invited(&s, "Bob", "bob@example.com", "password123", &code).await;
    let b = bob.cookie();

    // Reference day: Monday 2026-12-21. Week = Dec 21-27, previous week Dec 14-20.
    let d = "date=2026-12-21";
    let s1 = stats_session(&s, &a, "Mon", "2026-12-21").await;
    stats_session(&s, &a, "Prev week", "2026-12-16").await;
    stats_session(&s, &a, "Prev month", "2026-11-10").await;
    let archived = stats_session(&s, &a, "Archived", "2026-12-21").await;

    let bench = stats_block(&s, &a, s1, "Bench Press", "lb").await;
    stats_set(&s, &a, bench, json!({ "weight": 135.0, "reps": 8, "completed": true })).await;
    stats_set(&s, &a, bench, json!({ "weight": 145.0, "reps": 5, "completed": false })).await; // weight + reps counts
    stats_set(&s, &a, bench, json!({ "weight": 300.0, "completed": false })).await; // not counted
    let bench_kg = stats_block(&s, &a, s1, "bench press", "kg").await;
    stats_set(&s, &a, bench_kg, json!({ "weight": 70.0, "reps": 3, "completed": true })).await; // 154.3 lb
    let squat = stats_block(&s, &a, s1, "Back Squat", "lb").await;
    stats_set(&s, &a, squat, json!({ "weight": 225.0, "reps": 5, "completed": true })).await;

    // Archived session with a huge lift must be excluded everywhere.
    let ab = stats_block(&s, &a, archived, "Bench Press", "lb").await;
    stats_set(&s, &a, ab, json!({ "weight": 999.0, "reps": 1, "completed": true })).await;
    let del = auth_request(&s, "DELETE", &format!("/api/sessions/{archived}"), None, Some(&a), None).await;
    assert_eq!(del.status, 204);

    // Bob's data must not leak into Alice's stats.
    let bs = stats_session(&s, &b, "Bob", "2026-12-21").await;
    let bb = stats_block(&s, &b, bs, "Deadlift", "lb").await;
    stats_set(&s, &b, bb, json!({ "weight": 405.0, "reps": 1, "completed": true })).await;

    let r = auth_request(&s, "GET", &format!("/api/stats?{d}"), None, Some(&a), None).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let v = r.json();
    assert_eq!(v["unit"], "lb");
    assert_eq!(v["total_workouts"], 3, "{v}");
    assert_eq!(v["this_week"], 1, "{v}");
    assert_eq!(v["this_month"], 2, "{v}");
    assert_eq!(v["weekly_streak"], 2, "{v}");
    assert_eq!(v["completed_sets"], 3, "{v}");
    let best = v["best_weights"].as_array().unwrap();
    let names: Vec<&str> = best.iter().map(|x| x["exercise_name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["Back Squat", "bench press"], "{v}");
    assert_eq!(best[1]["weight"], 154.3, "70 kg -> lb: {v}");
    assert_eq!(best[1]["unit"], "lb");

    let kg = auth_request(&s, "GET", &format!("/api/stats?{d}&unit=kg"), None, Some(&a), None).await;
    let v = kg.json();
    assert_eq!(v["unit"], "kg");
    let best = v["best_weights"].as_array().unwrap();
    assert_eq!(best[0]["weight"], 102.1, "225 lb -> kg: {v}");
    assert_eq!(best[1]["weight"], 70.0, "{v}");

    let bad = auth_request(&s, "GET", "/api/stats?unit=stone", None, Some(&a), None).await;
    assert_eq!(bad.status, 400);

    let rb = auth_request(&s, "GET", &format!("/api/stats?{d}"), None, Some(&b), None).await;
    let v = rb.json();
    assert_eq!(v["total_workouts"], 1, "{v}");
    assert_eq!(v["best_weights"][0]["exercise_name"], "Deadlift");

    // Reference day in the following week with no workouts yet: streak continues from last week.
    let later = auth_request(&s, "GET", "/api/stats?date=2026-12-30", None, Some(&a), None).await;
    assert_eq!(later.json()["weekly_streak"], 2, "{}", later.body);
    let much_later = auth_request(&s, "GET", "/api/stats?date=2027-01-20", None, Some(&a), None).await;
    assert_eq!(much_later.json()["weekly_streak"], 0, "{}", much_later.body);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auth_required_and_block_set_ownership_enforced() {
    let s = TestServer::start().await;

    // Unauthenticated requests to data endpoints must return 401.
    for (method, path, body) in [
        ("GET", "/api/sessions", None),
        ("POST", "/api/sessions", Some(json!({ "title": "Anon" }))),
        ("GET", "/api/sessions/1", None),
        ("PATCH", "/api/sessions/1", Some(json!({ "title": "Anon" }))),
        ("DELETE", "/api/sessions/1", None),
        ("POST", "/api/sessions/1/restore", Some(json!({}))),
        ("POST", "/api/sessions/1/blocks", Some(json!({ "exercise_name": "Squat", "block_type": "strength" }))),
        ("PATCH", "/api/blocks/1", Some(json!({ "notes": "hacked" }))),
        ("POST", "/api/blocks/1/sets", Some(json!({ "weight": 999.0, "reps": 1 }))),
        ("PATCH", "/api/sets/1", Some(json!({ "weight": 999.0 }))),
        ("GET", "/api/templates", None),
        ("POST", "/api/templates", Some(json!({ "name": "Anon" }))),
        ("GET", "/api/exercises", None),
        ("POST", "/api/exercises", Some(json!({ "name": "Anon Lift", "muscle_group": "legs" }))),
        ("GET", "/api/recovery-check", None),
        ("GET", "/api/users", None),
    ] {
        let r = auth_request(&s, method, path, body, None, None).await;
        assert_eq!(r.status, 401, "{method} {path} expected 401, got {} ({})", r.status, r.body);
    }

    // Create two users: Alice (admin) and Bob (client).
    let alice = register(&s, "Alice", "alice@example.com", "password123").await;
    let a = alice.cookie();
    let bob_code = invite(&s, &a, "bob@example.com").await;
    let bob = register_invited(&s, "Bob", "bob@example.com", "password123", &bob_code).await;
    let b = bob.cookie();

    // Bob creates a session, block, set, and custom template.
    let bob_session = auth_request(&s, "POST", "/api/sessions", Some(json!({ "title": "Bob Leg Day" })), Some(&b), None)
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let bob_block = auth_request(
        &s,
        "POST",
        &format!("/api/sessions/{bob_session}/blocks"),
        Some(json!({ "exercise_name": "Back Squat", "block_type": "strength" })),
        Some(&b),
        None,
    )
    .await
    .json()["id"]
    .as_i64()
    .unwrap();
    let bob_set = auth_request(
        &s,
        "POST",
        &format!("/api/blocks/{bob_block}/sets"),
        Some(json!({ "weight": 225.0, "reps": 5 })),
        Some(&b),
        None,
    )
    .await
    .json()["id"]
    .as_i64()
    .unwrap();
    let bob_template = auth_request(
        &s,
        "POST",
        "/api/templates",
        Some(json!({ "name": "Bob Secret Split", "goal": "custom" })),
        Some(&b),
        None,
    )
    .await
    .json()["id"]
    .as_i64()
    .unwrap();

    // Alice cannot modify Bob's block or set, copy Bob's session, or use Bob's template.
    let r = auth_request(&s, "PATCH", &format!("/api/blocks/{bob_block}"), Some(json!({ "notes": "tampered", "weight_unit": "kg", "convert_weights": true })), Some(&a), None).await;
    assert_eq!(r.status, 404, "PATCH block: {}", r.body);
    let r = auth_request(&s, "POST", &format!("/api/blocks/{bob_block}/sets"), Some(json!({ "weight": 999.0, "reps": 1 })), Some(&a), None).await;
    assert_eq!(r.status, 404, "POST set: {}", r.body);
    let r = auth_request(&s, "PATCH", &format!("/api/sets/{bob_set}"), Some(json!({ "weight": 999.0, "completed": true })), Some(&a), None).await;
    assert_eq!(r.status, 404, "PATCH set: {}", r.body);
    let r = auth_request(&s, "POST", "/api/sessions", Some(json!({ "title": "Copy Bob", "copy_from_session_id": bob_session })), Some(&a), None).await;
    assert_eq!(r.status, 404, "copy_from_session_id: {}", r.body);
    let r = auth_request(&s, "POST", "/api/sessions", Some(json!({ "title": "Use Bob Tpl", "template_id": bob_template })), Some(&a), None).await;
    assert_eq!(r.status, 404, "template_id: {}", r.body);

    // Bob's data is completely untouched.
    let bob_detail = auth_request(&s, "GET", &format!("/api/sessions/{bob_session}"), None, Some(&b), None).await.json();
    let blk = &bob_detail["blocks"][0];
    assert_eq!(blk["weight_unit"], "lb");
    assert_eq!(blk["notes"], Value::Null);
    assert_eq!(blk["sets"].as_array().unwrap().len(), 1);
    assert_eq!(blk["sets"][0]["weight"], 225.0);
    assert_eq!(blk["sets"][0]["completed"], false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn template_schedule_assign_clear_and_isolate() {
    let s = TestServer::start().await;

    // Unauthenticated requests return 401.
    assert_eq!(auth_request(&s, "GET", "/api/template-schedule", None, None, None).await.status, 401);
    assert_eq!(auth_request(&s, "PUT", "/api/template-schedule/0", Some(json!({ "template_id": 1 })), None, None).await.status, 401);

    let alice = register(&s, "Alice", "alice@example.com", "password123").await;
    let a = alice.cookie();
    let bob_code = invite(&s, &a, "bob@example.com").await;
    let bob = register_invited(&s, "Bob", "bob@example.com", "password123", &bob_code).await;
    let b = bob.cookie();

    // Initially empty.
    let empty = auth_request(&s, "GET", "/api/template-schedule", None, Some(&a), None).await;
    assert_eq!(empty.status, 200);
    assert_eq!(empty.json().as_array().unwrap().len(), 0);

    // Invalid day_of_week -> 400.
    assert_eq!(auth_request(&s, "PUT", "/api/template-schedule/7", Some(json!({ "template_id": 1 })), Some(&a), None).await.status, 400);

    // Find two built-in templates and create a custom one for Bob.
    let templates = auth_request(&s, "GET", "/api/templates", None, Some(&a), None).await.json();
    let t1 = templates[0]["id"].as_i64().unwrap();
    let t2 = templates[1]["id"].as_i64().unwrap();
    let bob_tpl = auth_request(&s, "POST", "/api/templates", Some(json!({ "name": "Bob Split", "goal": "custom" })), Some(&b), None)
        .await
        .json()["id"]
        .as_i64()
        .unwrap();

    // Alice cannot assign Bob's custom template.
    assert_eq!(auth_request(&s, "PUT", "/api/template-schedule/0", Some(json!({ "template_id": bob_tpl })), Some(&a), None).await.status, 404);

    // Alice assigns Mon=t1, Wed=t2, replaces Mon=t2, then clears Wed.
    let r = auth_request(&s, "PUT", "/api/template-schedule/0", Some(json!({ "template_id": t1 })), Some(&a), None).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.json().as_array().unwrap().len(), 1);
    assert_eq!(r.json()[0]["day_of_week"], 0);
    assert_eq!(r.json()[0]["template_id"], t1);

    let r = auth_request(&s, "PUT", "/api/template-schedule/2", Some(json!({ "template_id": t2 })), Some(&a), None).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.json().as_array().unwrap().len(), 2);

    let r = auth_request(&s, "PUT", "/api/template-schedule/0", Some(json!({ "template_id": t2 })), Some(&a), None).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.json()[0]["template_id"], t2);

    let r = auth_request(&s, "PUT", "/api/template-schedule/2", Some(json!({ "template_id": null })), Some(&a), None).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.json().as_array().unwrap().len(), 1);
    assert_eq!(r.json()[0]["day_of_week"], 0);

    // Bob's schedule is completely independent.
    let bob_sched = auth_request(&s, "GET", "/api/template-schedule", None, Some(&b), None).await.json();
    assert_eq!(bob_sched.as_array().unwrap().len(), 0);
    let bob_set = auth_request(&s, "PUT", "/api/template-schedule/0", Some(json!({ "template_id": bob_tpl })), Some(&b), None).await;
    assert_eq!(bob_set.status, 200);
    assert_eq!(bob_set.json()[0]["template_name"], "Bob Split");
}
