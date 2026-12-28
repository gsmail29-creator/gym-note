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

    async fn patch_as(&self, user_id: i64, path: &str, body: Value) -> Response {
        let cookie = self.cookie_for(user_id);
        request_with_cookie(self.addr, "PATCH", path, Some(body), Some(&cookie)).await
    }

    async fn delete_as(&self, user_id: i64, path: &str) -> Response {
        let cookie = self.cookie_for(user_id);
        request_with_cookie(self.addr, "DELETE", path, None, Some(&cookie)).await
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

    // Not actively linked (including a trainer who is not a client of this trainer) -> 403
    for client in [c.unlinked, ended_client, c.other_trainer] {
        subscribe(&s, json!({ "plan_id": plan, "client_id": client })).await.assert_status(403);
    }

    let all = s.get("/api/subscriptions").await.json();
    assert_eq!(all.as_array().unwrap().len(), 0, "failed subscriptions insert nothing");

    // A pending invite can have a plan attached at signup.
    subscribe(&s, json!({ "plan_id": plan, "client_id": pending_client }))
        .await
        .assert_status(201);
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

fn set_cancel_cutoff(s: &TestServer, trainer: i64, hours: i64) {
    let conn = rusqlite::Connection::open(&s.db_path).unwrap();
    conn.execute("UPDATE users SET cancel_cutoff_hours = ?1 WHERE id = ?2", (hours, trainer))
        .unwrap();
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
async fn client_reschedule_within_policy_moves_booking_atomically() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    set_cancel_cutoff(&s, sc.trainer, 24);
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

    // Client reschedule within policy -> direct move; old canceled, spot freed atomically.
    let r = book(&s, new_slot, json!({ "client_id": sc.a, "reschedule_from_booking_id": old_booking })).await;
    r.assert_status(201);
    let req = r.json();
    assert_eq!(req["status"], "confirmed");
    assert_eq!(req["reschedule_from_booking_id"], old_booking);
    let moved = req["id"].as_i64().unwrap();
    assert_eq!(booking_status(old_booking, &s.db_path), "canceled");

    let cal = trainer_calendar(&s, sc.trainer).await;
    assert_eq!(slot_in(&cal, old_slot)["confirmed_count"], 0);
    assert_eq!(slot_in(&cal, old_slot)["spots_remaining"], 1);
    assert_eq!(slot_in(&cal, old_slot)["available"], true);
    assert_eq!(slot_in(&cal, new_slot)["confirmed_count"], 1);

    // Freed spot can be taken by another client immediately
    trainer_book(&s, old_slot, sc.trainer, sc.b).await;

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
async fn reschedule_into_full_slot_conflicts_and_keeps_old() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    set_cancel_cutoff(&s, sc.trainer, 24);
    share_calendar(&s, sc.links[0], true).await;

    let old_slot = make_slot(&s, sc.trainer, "2027-01-09T09:00:00", "2027-01-09T10:00:00", None).await;
    let new_slot = make_slot(&s, sc.trainer, "2027-01-09T11:00:00", "2027-01-09T12:00:00", None).await;
    let old_booking = trainer_book(&s, old_slot, sc.trainer, sc.a).await;

    // Someone else takes the target slot first
    trainer_book(&s, new_slot, sc.trainer, sc.b).await;

    // Client reschedule into full slot -> 409, old booking untouched
    book(&s, new_slot, json!({ "client_id": sc.a, "reschedule_from_booking_id": old_booking }))
        .await
        .assert_status(409);
    assert_eq!(booking_status(old_booking, &s.db_path), "confirmed", "old booking untouched");
    let cal = trainer_calendar(&s, sc.trainer).await;
    assert_eq!(slot_in(&cal, new_slot)["confirmed_count"], 1);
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
async fn concurrent_booking_approvals_and_calendar_reads() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    set_cancel_cutoff(&s, sc.trainer, 0);
    for l in &sc.links {
        share_calendar(&s, *l, true).await;
    }

    // Two slots capacity 2. t1 gets 3 requests (a,b,c), t2 gets 2 (d,a).
    let t1 = make_slot(&s, sc.trainer, "2027-01-13T11:00:00", "2027-01-13T12:00:00", Some(2)).await;
    let t2 = make_slot(&s, sc.trainer, "2027-01-13T13:00:00", "2027-01-13T14:00:00", Some(2)).await;

    let mut tasks: Vec<JoinHandle<Response>> = Vec::new();
    for (client, target) in [(sc.a, t1), (sc.b, t1), (sc.c, t1), (sc.d, t2), (sc.a, t2)] {
        let addr = s.addr;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "POST", &format!("/api/slots/{target}/bookings"), Some(json!({ "client_id": client })), Some(&cookie)).await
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

    // Approve all pending concurrently while reading calendars.
    let mut tasks: Vec<JoinHandle<Response>> = Vec::new();
    for &(b, _) in &pending {
        let addr = s.addr;
        let trainer = sc.trainer;
        let cookie = s.cookie.clone();
        tasks.push(tokio::spawn(async move {
            request_with_cookie(addr, "PATCH", &format!("/api/bookings/{b}"), Some(json!({ "action": "approve", "actor_id": trainer })), Some(&cookie)).await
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
    for t in tasks {
        let r = t.await.expect("task panicked");
        if r.status == 200 && r.body.starts_with('[') {
            check_calendar(&r);
        } else if r.status == 200 {
            if r.json()["status"] == "confirmed" {
                approved += 1;
            }
        } else {
            r.assert_status(409);
            approve_conflict += 1;
        }
    }
    // t1 has 3 requests for capacity 2; t2 has 2 requests for capacity 2.
    assert_eq!(approved, 4);
    assert_eq!(approve_conflict, 1);

    let cal = trainer_calendar(&s, sc.trainer).await;
    check_calendar_final(&cal);
    let v1 = slot_in(&cal, t1);
    let v2 = slot_in(&cal, t2);
    assert_eq!(v1["confirmed_count"], 2);
    assert_eq!(v2["confirmed_count"], 2);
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
    for name in ["Back Squat", "Bench Press", "Bent Over Row"] {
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
    assert!(names.contains(&"Dumbbell Bench Press"));
    // Alias search: "Incline DB Bench Press" was merged into Incline Dumbbell Press.
    assert!(names.contains(&"Incline Dumbbell Press"));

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
async fn trainheroic_import_resolves_exercise_aliases_and_normalized_names() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;

    let list_before = s.get_as(sc.trainer, "/api/exercises").await.json();
    let count_before = list_before.as_array().unwrap().len();

    let set = json!({
        "weight": 100.0, "reps": 5, "duration_sec": null, "distance_m": null,
        "calories": null, "completed": true, "notes": null
    });
    let block = |name: &str| {
        json!({
            "exercise_name": name, "block_type": "strength", "weight_unit": "lb",
            "notes": null, "sets": [set.clone()]
        })
    };
    let res = s
        .post_as(
            sc.trainer,
            "/api/import/trainheroic/batch",
            json!({
                "sessions": [{
                    "session_date": "2027-03-05",
                    "title": "TH Alias Test",
                    "notes": null,
                    "weight_unit": "lb",
                    "blocks": [
                        block("DB Bench Press"),
                        block("Barbell Bench Press"),
                        block("RDL"),
                        block("Push Up"),
                        block("Incline Press"),
                        block("Calf Raise")
                    ]
                }]
            }),
        )
        .await;
    res.assert_status(200);
    assert_eq!(res.json()["imported_sessions"], 1);
    assert_eq!(res.json()["imported_blocks"], 6);

    let find_lib = |q: &str| {
        let s = &s;
        let trainer = sc.trainer;
        let q = q.to_string();
        async move {
            s.get_as(trainer, &format!("/api/exercises?q={}", q.replace(' ', "%20")))
                .await
                .json()
        }
    };
    let dumbbell_bench = find_lib("Dumbbell Bench Press").await[0]["id"].as_i64().unwrap();
    let bench = find_lib("Bench Press").await[0]["id"].as_i64().unwrap();
    let rdl = find_lib("Romanian Deadlift").await[0]["id"].as_i64().unwrap();
    let pushup = find_lib("Push-Up").await[0]["id"].as_i64().unwrap();
    let incline = find_lib("Incline Bench Press").await[0]["id"].as_i64().unwrap();

    let sessions = s
        .get_as(sc.trainer, &format!("/api/sessions?user_id={}", sc.trainer))
        .await
        .json();
    let sess_id = sessions
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["title"] == "TH Alias Test")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let detail = s
        .get_as(sc.trainer, &format!("/api/sessions/{sess_id}"))
        .await
        .json();
    let blocks = detail["blocks"].as_array().unwrap();
    let names: Vec<&str> = blocks.iter().map(|b| b["exercise_name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        vec![
            "Dumbbell Bench Press",
            "Bench Press",
            "Romanian Deadlift",
            "Push-Up",
            "Incline Bench Press",
            "Calf Raise"
        ]
    );
    let ids: Vec<i64> = blocks.iter().map(|b| b["exercise_id"].as_i64().unwrap()).collect();
    assert_eq!(ids[0], dumbbell_bench);
    assert_eq!(ids[1], bench);
    assert_eq!(ids[2], rdl);
    assert_eq!(ids[3], pushup);
    assert_eq!(ids[4], incline);
    // Unmapped names still become a custom exercise.
    let calf_id = ids[5];
    let list_after = s.get_as(sc.trainer, "/api/exercises").await.json();
    assert_eq!(list_after.as_array().unwrap().len(), count_before + 1);
    let custom = list_after
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == calf_id)
        .unwrap();
    assert_eq!(custom["name"], "Calf Raise");
    assert_eq!(custom["is_custom"], true);

    // Existing legacy duplicates are merged in fresh DBs/migrations too.
    let all = s.get_as(sc.trainer, "/api/exercises").await.json();
    let names_all: Vec<String> = all
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_string())
        .collect();
    assert!(!names_all.iter().any(|n| n == "DB Bench Press"));
    assert!(!names_all.iter().any(|n| n == "RDL"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exercise_search_matches_aliases_equipment_and_context() {
    let s = TestServer::start().await;
    let _ = session_on(&s, "Search Seed", "2027-03-10").await;

    let names_for = |q: &str| {
        let s = &s;
        let q = q.to_string();
        async move {
            let res = s
                .get(&format!("/api/exercises?q={}", q.replace(' ', "%20")))
                .await
                .json();
            res.as_array()
                .unwrap()
                .iter()
                .map(|e| e["name"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        }
    };

    let kettle_bell = names_for("kettle bell").await;
    assert!(kettle_bell.contains(&"Kettlebell Swing".to_string()), "{kettle_bell:?}");
    let kettle = names_for("kettle").await;
    assert!(kettle.contains(&"Kettlebell Swing".to_string()));
    let bell = names_for("bell").await;
    assert!(bell.contains(&"Kettlebell Swing".to_string()));
    let kb = names_for("kb").await;
    assert!(kb.contains(&"Kettlebell Swing".to_string()));
    let db = names_for("db").await;
    assert!(db.contains(&"Dumbbell Bench Press".to_string()));
    let dumbbell = names_for("dumbbell").await;
    assert!(dumbbell.contains(&"Dumbbell Bench Press".to_string()));
    // Context/cues search.
    let elbows = names_for("elbows").await;
    assert!(elbows.contains(&"Plank".to_string()));
    let hip_hinge = names_for("hip hinge").await;
    assert!(hip_hinge.contains(&"Kettlebell Swing".to_string()));
    // Relevance ranking: name matches should beat context/alias matches.
    let bench_ranked = names_for("bench press").await;
    assert_eq!(bench_ranked.first().map(String::as_str), Some("Bench Press"), "{bench_ranked:?}");

    // Equipment filter.
    let kb_equipment = s.get("/api/exercises?equipment=kettlebell").await.json();
    assert!(kb_equipment
        .as_array()
        .unwrap()
        .iter()
        .all(|e| e["equipment"] == "kettlebell"));
    assert!(kb_equipment
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["name"] == "Kettlebell Swing"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn custom_exercise_management_favorites_detail_and_duplicate_guard() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;

    // Create with context fields.
    let created = s
        .post_as(
            sc.trainer,
            "/api/exercises",
            json!({
                "name": "Landmine Squat Press",
                "muscle_group": "legs",
                "equipment": "Barbell",
                "description": "Full-body landmine squat to press.",
                "cues": "Squat tall, then press up and out.",
                "keywords": "landmine, squat press",
                "secondary_muscles": "shoulders, core"
            }),
        )
        .await;
    created.assert_status(201);
    let ex = created.json();
    let ex_id = ex["id"].as_i64().unwrap();
    assert_eq!(ex["equipment"], "barbell");
    assert_eq!(ex["description"], "Full-body landmine squat to press.");
    assert_eq!(ex["cues"], "Squat tall, then press up and out.");
    assert_eq!(ex["secondary_muscles"], "shoulders, core");
    assert_eq!(ex["is_custom"], true);
    assert_eq!(ex["created_by"], sc.trainer);
    assert_eq!(ex["is_favorite"], false);

    // Alias/normalized duplicate guard.
    s.post_as(
        sc.trainer,
        "/api/exercises",
        json!({ "name": "Kettle Bell Swing", "muscle_group": "conditioning" }),
    )
    .await
    .assert_status(409);
    s.post_as(
        sc.trainer,
        "/api/exercises",
        json!({ "name": "Barbell Bench Press", "muscle_group": "chest" }),
    )
    .await
    .assert_status(409);

    // Search by context finds the custom exercise.
    let found = s
        .get_as(sc.trainer, "/api/exercises?q=squat%20tall")
        .await
        .json();
    assert!(found.as_array().unwrap().iter().any(|e| e["id"] == ex_id));

    // Favorite toggle + favorites filter.
    let fav = s
        .post_as(
            sc.trainer,
            &format!("/api/exercises/{ex_id}/favorite"),
            json!({}),
        )
        .await;
    fav.assert_status(200);
    assert_eq!(fav.json()["favorite"], true);
    let favs = s
        .get_as(sc.trainer, "/api/exercises?favorites=true")
        .await
        .json();
    assert_eq!(favs.as_array().unwrap().len(), 1);
    assert_eq!(favs[0]["id"], ex_id);
    assert_eq!(favs[0]["is_favorite"], true);

    // Detail endpoint includes context + history summary (empty so far).
    let detail = s.get_as(sc.trainer, &format!("/api/exercises/{ex_id}")).await;
    detail.assert_status(200);
    let detail = detail.json();
    assert_eq!(detail["name"], "Landmine Squat Press");
    assert_eq!(detail["history"]["total_sessions"], 0);
    assert!(detail["history"]["recent_sessions"].as_array().unwrap().is_empty());

    // Another user cannot edit/delete someone else's custom exercise.
    s.patch_as(sc.a, &format!("/api/exercises/{ex_id}"), json!({ "name": "Hacked" }))
        .await
        .assert_status(403);
    s.delete_as(sc.a, &format!("/api/exercises/{ex_id}"))
        .await
        .assert_status(403);

    // Owner can edit.
    let updated = s
        .patch_as(
            sc.trainer,
            &format!("/api/exercises/{ex_id}"),
            json!({ "description": "Updated description", "equipment": "" }),
        )
        .await;
    updated.assert_status(200);
    assert_eq!(updated.json()["description"], "Updated description");
    assert_eq!(updated.json()["equipment"], Value::Null);

    // Owner can delete; favorite row/list cleaned up.
    s.delete_as(sc.trainer, &format!("/api/exercises/{ex_id}"))
        .await
        .assert_status(204);
    let favs = s
        .get_as(sc.trainer, "/api/exercises?favorites=true")
        .await
        .json();
    assert_eq!(favs.as_array().unwrap().len(), 0);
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
async fn template_builder_metadata_targets_update_and_validation() {
    let s = TestServer::start().await;
    let created = s
        .post(
            "/api/templates",
            json!({
                "name": "Upper Strength Block",
                "goal": "full_body",
                "description": "4-week upper body strength template",
                "duration_min": 60,
                "level": "intermediate",
                "tags": "upper, strength, 4 weeks",
                "blocks": [
                    {
                        "exercise_name": "Bench Press",
                        "default_sets": 4,
                        "block_type": "strength",
                        "target_reps": "4-6",
                        "rest_sec": 150,
                        "target_weight": "RPE 8",
                        "notes": "Pause on chest",
                        "superset_group": 1
                    },
                    {
                        "exercise_name": "Bent Over Row",
                        "default_sets": 4,
                        "target_reps": "6-8",
                        "rest_sec": 120,
                        "superset_group": 1
                    }
                ]
            }),
        )
        .await;
    created.assert_status(201);
    let tpl = created.json();
    let id = tpl["id"].as_i64().unwrap();
    assert_eq!(tpl["description"], "4-week upper body strength template");
    assert_eq!(tpl["duration_min"], 60);
    assert_eq!(tpl["level"], "intermediate");
    assert_eq!(tpl["tags"], "upper, strength, 4 weeks");
    assert_eq!(tpl["assigned_count"], 0);
    assert_eq!(tpl["blocks"][0]["target_reps"], "4-6");
    assert_eq!(tpl["blocks"][0]["rest_sec"], 150);
    assert_eq!(tpl["blocks"][0]["target_weight"], "RPE 8");
    assert_eq!(tpl["blocks"][0]["notes"], "Pause on chest");
    assert_eq!(tpl["blocks"][0]["superset_group"], 1);
    assert_eq!(tpl["blocks"][1]["superset_group"], 1);

    // Update metadata + blocks.
    let updated = s
        .patch(
            &format!("/api/templates/{id}"),
            json!({
                "description": "Updated description",
                "duration_min": 75,
                "level": "advanced",
                "tags": "upper, advanced",
                "blocks": [
                    {
                        "exercise_name": "Overhead Press",
                        "default_sets": 5,
                        "target_reps": "3-5",
                        "rest_sec": 180,
                        "target_weight": "85% 1RM",
                        "notes": "Brace hard"
                    }
                ]
            }),
        )
        .await;
    updated.assert_status(200);
    let up = updated.json();
    assert_eq!(up["description"], "Updated description");
    assert_eq!(up["duration_min"], 75);
    assert_eq!(up["level"], "advanced");
    assert_eq!(up["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(up["blocks"][0]["exercise_name"], "Overhead Press");
    assert_eq!(up["blocks"][0]["target_weight"], "85% 1RM");
    assert_eq!(up["blocks"][0]["rest_sec"], 180);

    // Validation.
    s.post("/api/templates", json!({ "name": "Bad level", "level": "godlike" }))
        .await
        .assert_status(400);
    s.post("/api/templates", json!({ "name": "Bad duration", "duration_min": 9999 }))
        .await
        .assert_status(400);
    s.post(
        "/api/templates",
        json!({ "name": "Bad rest", "blocks": [{ "exercise_name": "Bench Press", "rest_sec": 99999 }] }),
    )
    .await
    .assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn multi_week_program_crud_validation_and_assignment_scheduling() {
    let s = TestServer::start().await;
    let coach = create_user(&s, "Program Coach", "pcoach@example.com", "trainer").await;
    let client = create_user(&s, "Program Client", "pclient@example.com", "client").await;
    let ws = s
        .post_as(coach, "/api/workspaces", json!({ "name": "Program Studio", "kind": "coaching" }))
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let member_id = s
        .post_as(coach, &format!("/api/workspaces/{ws}/clients"), json!({ "email": "pclient@example.com" }))
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(200);

    let t1 = s
        .post_as(
            coach,
            "/api/templates",
            json!({ "name": "Day A", "workspace_id": ws, "blocks": [{ "exercise_name": "Bench Press", "default_sets": 4 }] }),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let t2 = s
        .post_as(
            coach,
            "/api/templates",
            json!({ "name": "Day B", "workspace_id": ws, "blocks": [{ "exercise_name": "Back Squat", "default_sets": 5 }] }),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();

    // Validation: bad weekday / unknown template.
    s.post_as(
        coach,
        "/api/programs",
        json!({ "name": "Bad", "workspace_id": ws, "weeks": [{ "days": [{ "day_of_week": 9, "template_id": t1 }] }] }),
    )
    .await
    .assert_status(400);
    s.post_as(
        coach,
        "/api/programs",
        json!({ "name": "Bad", "workspace_id": ws, "weeks": [{ "days": [{ "day_of_week": 0, "template_id": 999999 }] }] }),
    )
    .await
    .assert_status(400);

    // Create a two-week program.
    let created = s
        .post_as(
            coach,
            "/api/programs",
            json!({
                "name": "Strength 2-Week",
                "workspace_id": ws,
                "description": "Two week block",
                "goal": "full_body",
                "level": "intermediate",
                "tags": "strength, 2 weeks",
                "weeks": [
                    {
                        "title": "Foundation",
                        "phase": "Accumulation",
                        "notes": "Moderate volume",
                        "days": [
                            { "day_of_week": 0, "template_id": t1, "notes": "Push" },
                            { "day_of_week": 2, "template_id": t2 }
                        ]
                    },
                    {
                        "title": "Intensification",
                        "days": [{ "day_of_week": 0, "template_id": t1 }]
                    }
                ]
            }),
        )
        .await;
    created.assert_status(201);
    let prog = created.json();
    let program_id = prog["id"].as_i64().unwrap();
    assert_eq!(prog["duration_weeks"], 2);
    assert_eq!(prog["weeks"].as_array().unwrap().len(), 2);
    assert_eq!(prog["weeks"][0]["title"], "Foundation");
    assert_eq!(prog["weeks"][0]["phase"], "Accumulation");
    assert_eq!(prog["weeks"][0]["days"].as_array().unwrap().len(), 2);
    assert_eq!(prog["weeks"][0]["days"][0]["template_id"], t1);
    assert_eq!(prog["weeks"][0]["days"][1]["day_of_week"], 2);
    assert_eq!(prog["assigned_count"], 0);

    // Assign starting Monday 2027-01-04 -> assignments on Jan 4, Jan 6, Jan 11.
    let assigned = s
        .post_as(
            coach,
            &format!("/api/programs/{program_id}/assign"),
            json!({ "client_ids": [client], "workspace_id": ws, "start_date": "2027-01-04", "notes": "Block 1" }),
        )
        .await;
    assigned.assert_status(200);
    assert_eq!(assigned.json()["assignments_created"], 3);
    assert_eq!(assigned.json()["assignments_skipped"], 0);

    let assignments = s
        .get_as(client, &format!("/api/assignments?workspace_id={ws}"))
        .await
        .json();
    let rows = assignments.as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let dates: Vec<&str> = rows.iter().map(|a| a["scheduled_date"].as_str().unwrap()).collect();
    assert!(dates.contains(&"2027-01-04"));
    assert!(dates.contains(&"2027-01-06"));
    assert!(dates.contains(&"2027-01-11"));
    assert!(rows.iter().all(|a| a["notes"].as_str().unwrap().contains("Strength 2-Week")));
    assert!(rows.iter().any(|a| a["template_id"] == t1));
    assert!(rows.iter().any(|a| a["template_id"] == t2));

    // Re-assigning same start skips existing assignments.
    let again = s
        .post_as(
            coach,
            &format!("/api/programs/{program_id}/assign"),
            json!({ "client_ids": [client], "workspace_id": ws, "start_date": "2027-01-04" }),
        )
        .await;
    again.assert_status(200);
    assert_eq!(again.json()["assignments_created"], 0);
    assert_eq!(again.json()["assignments_skipped"], 3);

    // List + detail show assigned count; update metadata/weeks.
    let list = s.get_as(coach, &format!("/api/programs?workspace_id={ws}")).await.json();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["assigned_count"], 1);
    let updated = s
        .patch_as(
            coach,
            &format!("/api/programs/{program_id}"),
            json!({
                "name": "Strength 3-Week",
                "weeks": [
                    { "title": "W1", "days": [{ "day_of_week": 0, "template_id": t2 }] },
                    { "title": "W2", "days": [] },
                    { "title": "W3", "days": [] }
                ]
            }),
        )
        .await;
    updated.assert_status(200);
    let up = updated.json();
    assert_eq!(up["name"], "Strength 3-Week");
    assert_eq!(up["duration_weeks"], 3);
    assert_eq!(up["weeks"].as_array().unwrap().len(), 3);
    assert_eq!(up["weeks"][0]["days"][0]["template_id"], t2);

    // Editing weeks syncs future assignments: the removed days are gone and the
    // remaining session points at the updated template.
    let synced = s
        .get_as(client, &format!("/api/assignments?workspace_id={ws}"))
        .await
        .json();
    let synced_rows = synced.as_array().unwrap();
    assert_eq!(synced_rows.len(), 1);
    assert_eq!(synced_rows[0]["template_id"], t2);
    assert_eq!(synced_rows[0]["scheduled_date"], "2027-01-04");

    // Archive removes from list but leaves existing assignments.
    s.delete_as(coach, &format!("/api/programs/{program_id}"))
        .await
        .assert_status(204);
    let list = s.get_as(coach, &format!("/api/programs?workspace_id={ws}")).await.json();
    assert_eq!(list.as_array().unwrap().len(), 0);
    let assignments_after = s
        .get_as(client, &format!("/api/assignments?workspace_id={ws}"))
        .await
        .json();
    assert_eq!(assignments_after.as_array().unwrap().len(), 1);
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
    let mut body = body;
    // Proof-of-work challenge is required for auth endpoints; solve it like the browser does.
    if method == "POST"
        && matches!(
            path,
            "/api/auth/login" | "/api/auth/register" | "/api/auth/request-access"
        )
    {
        if let Some(obj) = body.as_mut().and_then(|b| b.as_object_mut()) {
            if !obj.contains_key("challenge_id") {
                let ch_resp = Box::pin(auth_request(s, "GET", "/api/auth/challenge", None, None, None)).await;
                assert_eq!(ch_resp.status, 200, "challenge: {}", ch_resp.body);
                let ch = ch_resp.json();
                let nonce = ch["nonce"].as_str().expect("nonce").to_string();
                let difficulty = ch["difficulty"].as_u64().expect("difficulty") as usize;
                let prefix = "0".repeat(difficulty);
                use sha2::{Digest, Sha256};
                let mut counter: u64 = 0;
                let solution = loop {
                    let mut h = Sha256::new();
                    h.update(format!("{nonce}:{counter}").as_bytes());
                    let digest = format!("{:x}", h.finalize());
                    if digest.starts_with(&prefix) {
                        break counter.to_string();
                    }
                    counter += 1;
                };
                obj.insert("challenge_id".to_string(), ch["challenge_id"].clone());
                obj.insert("solution".to_string(), Value::String(solution));
            }
        }
    }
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
    for attr in ["HttpOnly", "SameSite=Lax", "Path=/", "Max-Age=34560000"] {
        assert!(set.contains(attr), "cookie missing {attr}: {set}");
    }
    let token = set.split(';').next().unwrap().trim_start_matches("gym_note_session=");
    assert_eq!(token.len(), 64, "token should be 64 hex chars: {token}");
    assert!(token.chars().all(|c| c.is_ascii_hexdigit()), "token hex: {token}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_stays_logged_in_between_uses_and_expires_after_90_days_idle() {
    let s = TestServer::start().await;
    s.get("/api/sessions").await.assert_status(200);

    let conn = rusqlite::Connection::open(&s.db_path).expect("open test db");
    // Inactive for 31 minutes still authenticated (old 30-min idle timeout removed).
    conn.execute(
        "UPDATE auth_sessions SET last_seen_at = datetime('now', '-31 minutes') WHERE user_id = 1",
        [],
    )
    .expect("age last seen");
    s.get("/api/sessions").await.assert_status(200);

    // Activity slides the session expiry forward.
    let expires: String = conn
        .query_row("SELECT expires_at FROM auth_sessions WHERE user_id = 1", [], |r| r.get(0))
        .expect("expiry");
    let days_left: i64 = conn
        .query_row("SELECT CAST(julianday(?1) - julianday('now') AS INTEGER)", [&expires], |r| r.get(0))
        .expect("days left");
    assert!(days_left >= 89, "sliding expiry should be ~90 days, got {days_left}");

    conn.execute(
        "UPDATE auth_sessions SET expires_at = datetime('now', '-1 minute') WHERE user_id = 1",
        [],
    )
    .expect("expire session");
    s.get("/api/sessions").await.assert_status(401);

    // A fresh login/activity works again.
    conn.execute(
        "UPDATE auth_sessions SET expires_at = datetime('now', '+1 day') WHERE user_id = 1",
        [],
    )
    .expect("refresh session");
    s.get("/api/sessions").await.assert_status(200);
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

    let tz = auth_request(
        &s,
        "PATCH",
        "/api/auth/me",
        Some(json!({ "timezone": "Asia/Kolkata" })),
        Some(&cookie),
        None,
    )
    .await;
    let cur = auth_request(
        &s,
        "PATCH",
        "/api/auth/me",
        Some(json!({ "currency": "CAD" })),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(cur.status, 200, "{}", cur.body);
    assert_eq!(cur.json()["currency"], "CAD");
    let bad_cur = auth_request(
        &s,
        "PATCH",
        "/api/auth/me",
        Some(json!({ "currency": "CADD" })),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(bad_cur.status, 400);

    assert_eq!(tz.status, 200, "{}", tz.body);
    assert_eq!(tz.json()["timezone"], "Asia/Kolkata");
    let bad_tz = auth_request(
        &s,
        "PATCH",
        "/api/auth/me",
        Some(json!({ "timezone": "not a timezone!" })),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(bad_tz.status, 400);

    let theme = auth_request(
        &s,
        "PATCH",
        "/api/auth/me",
        Some(json!({ "theme": "dark" })),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(theme.status, 200, "{}", theme.body);
    assert_eq!(theme.json()["theme"], "dark");
    let bad_theme = auth_request(
        &s,
        "PATCH",
        "/api/auth/me",
        Some(json!({ "theme": "neon" })),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(bad_theme.status, 400);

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

// ---------------------------------------------------------------------------
// Workspace / membership model (coach + client, multi-coach gyms)
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workspace_lifecycle_and_scoped_coaching() {
    let s = TestServer::start().await;
    let coach = create_user(&s, "Coach", "coach@example.com", "client").await;
    let client = create_user(&s, "Client", "client2@example.com", "client").await;
    let stranger = create_user(&s, "Stranger", "stranger@example.com", "client").await;

    // Every user gets a personal workspace automatically.
    let me = s.get_as(coach, "/api/auth/me").await;
    me.assert_status(200);
    let workspaces = me.json()["workspaces"].as_array().unwrap().clone();
    assert_eq!(workspaces.len(), 1);
    assert_eq!(workspaces[0]["kind"], "personal");
    assert_eq!(workspaces[0]["role"], "owner");
    assert_eq!(workspaces[0]["status"], "active");

    // Any user can create a coaching workspace; identity role is untouched.
    let created = s
        .post_as(coach, "/api/workspaces", json!({ "name": "Coach Studio", "kind": "coaching" }))
        .await;
    created.assert_status(201);
    let ws_id = created.json()["id"].as_i64().unwrap();
    assert_eq!(created.json()["role"], "owner");
    assert_eq!(created.json()["kind"], "coaching");

    // Duplicate workspace names for the same owner are rejected.
    s.post_as(coach, "/api/workspaces", json!({ "name": "coach studio", "kind": "gym" }))
        .await
        .assert_status(409);

    // invite a client -> pending membership
    let invited = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "client2@example.com" }))
        .await;
    invited.assert_status(201);
    let member_id = invited.json()["id"].as_i64().unwrap();
    assert_eq!(invited.json()["status"], "pending");

    // duplicate invite conflicts; missing email 404; stranger cannot see workspace clients
    s.post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "client2@example.com" }))
        .await
        .assert_status(409);
    s.post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "nobody@example.com" }))
        .await
        .assert_status(404);
    s.get_as(stranger, &format!("/api/workspaces/{ws_id}/clients")).await.assert_status(403);

    // Client sees the pending invite via coach links and accepts it.
    let links = s.get_as(client, "/api/coach-links").await.json();
    assert_eq!(links.as_array().unwrap().len(), 1);
    assert_eq!(links[0]["relationship_id"], member_id);
    assert_eq!(links[0]["status"], "pending");
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(200);

    // Client-side coaching is surfaced via coach links, not as a switchable workspace.
    let cws = s.get_as(client, "/api/workspaces").await.json();
    assert!(!cws.as_array().unwrap().iter().any(|w| w["id"] == ws_id));
    let active_links = s.get_as(client, "/api/coach-links").await.json();
    let active_link = active_links.as_array().unwrap().iter().find(|l| l["relationship_id"] == member_id).unwrap();
    assert_eq!(active_link["status"], "active");

    // Roster shows the active client.
    let roster = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients")).await.json();
    assert_eq!(roster.as_array().unwrap().len(), 1);
    assert_eq!(roster[0]["id"], client);
    assert_eq!(roster[0]["status"], "active");

    // A workspace template + assignment are visible to the client.
    let tpl = s
        .post_as(
            coach,
            "/api/templates",
            json!({
                "name": "Studio Push",
                "goal": "full_body",
                "workspace_id": ws_id,
                "blocks": [{ "exercise_name": "Bench Press", "default_sets": 3, "block_type": "strength" }]
            }),
        )
        .await;
    tpl.assert_status(201);
    assert_eq!(tpl.json()["workspace_id"], ws_id);
    let tpl_id = tpl.json()["id"].as_i64().unwrap();

    // A coach in no shared workspace cannot use this template for a stranger.
    s.post_as(
        stranger,
        "/api/templates",
        json!({ "name": "Stolen", "workspace_id": ws_id, "blocks": [] }),
    )
    .await
    .assert_status(403);

    let assign = s
        .post_as(
            coach,
            "/api/assignments",
            json!({
                "client_id": client,
                "template_id": tpl_id,
                "workspace_id": ws_id,
                "scheduled_date": "2027-05-01"
            }),
        )
        .await;
    assign.assert_status(201);
    assert_eq!(assign.json()["workspace_id"], ws_id);

    let client_assignments = s
        .get_as(client, &format!("/api/assignments?workspace_id={ws_id}"))
        .await
        .json();
    assert_eq!(client_assignments.as_array().unwrap().len(), 1);

    // Client can start a session from the assignment; the coach can review it.
    let session = s
        .post_as(
            client,
            "/api/sessions",
            json!({ "title": "Studio Push", "assignment_id": assign.json()["id"] }),
        )
        .await;
    session.assert_status(201);
    let sid = session.json()["id"].as_i64().unwrap();

    // Coach dashboard aggregates workspace clients and unreviewed sessions.
    let dash = s.get_as(coach, &format!("/api/workspaces/{ws_id}/dashboard")).await;
    dash.assert_status(200);
    let dash = dash.json();
    assert_eq!(dash["clients_active"], 1);
    assert_eq!(dash["clients_pending"], 0);
    // Unfinished sessions are not reviewable yet.
    assert_eq!(dash["unreviewed_count"], 0);
    assert_eq!(dash["sessions_left_this_week"], 0);
    assert!(dash.get("unreviewed_sessions").is_none());
    assert!(dash.get("recent_sessions").is_none());
    assert!(dash.get("sessions_this_week").is_none());
    assert!(dash.get("open_assignments").is_none());
    s.get_as(stranger, &format!("/api/workspaces/{ws_id}/dashboard")).await.assert_status(403);
    s.get_as(coach, "/api/workspaces/1/dashboard").await.assert_status(403);

    // Coach cannot review an unfinished session, and it is not in the review queue.
    s.patch_as(coach, &format!("/api/sessions/{sid}/review"), json!({ "reviewed": true }))
        .await
        .assert_status(400);
    let reviews = s.get_as(coach, &format!("/api/workspaces/{ws_id}/reviews")).await;
    reviews.assert_status(200);
    let reviews = reviews.json();
    assert_eq!(reviews["pending_count"], 0);
    assert_eq!(reviews["reviewed_count"], 0);

    // Finishing the session puts it in the review queue.
    s.patch_as(client, &format!("/api/sessions/{sid}"), json!({ "finished_at": "2026-01-01 00:00:00" }))
        .await
        .assert_status(200);
    let reviews = s.get_as(coach, &format!("/api/workspaces/{ws_id}/reviews")).await.json();
    assert_eq!(reviews["pending_count"], 1);
    assert_eq!(reviews["pending"][0]["session_id"], sid);
    let dash = s.get_as(coach, &format!("/api/workspaces/{ws_id}/dashboard")).await.json();
    assert_eq!(dash["unreviewed_count"], 1);
    assert_eq!(reviews["pending"][0]["client_id"], client);
    assert_eq!(reviews["pending"][0]["client_name"], "Client");
    s.get_as(stranger, &format!("/api/workspaces/{ws_id}/reviews")).await.assert_status(403);
    s.get_as(coach, "/api/workspaces/1/reviews").await.assert_status(403);

    // Future sessions are never reviewable.
    let future = s
        .post_as(client, "/api/sessions", json!({ "title": "Future", "session_date": "2099-01-01" }))
        .await;
    future.assert_status(201);
    let future_id = future.json()["id"].as_i64().unwrap();
    s.patch_as(client, &format!("/api/sessions/{future_id}"), json!({ "finished_at": "2026-01-01 00:00:00" }))
        .await
        .assert_status(200);
    s.patch_as(coach, &format!("/api/sessions/{future_id}/review"), json!({ "reviewed": true }))
        .await
        .assert_status(400);
    let reviews = s.get_as(coach, &format!("/api/workspaces/{ws_id}/reviews")).await.json();
    assert_eq!(reviews["pending_count"], 1);
    assert!(reviews["pending"].as_array().unwrap().iter().all(|r| r["session_id"] != future_id));

    let filtered = s
        .get_as(coach, &format!("/api/sessions?user_id={client}"))
        .await
        .json();
    assert!(filtered.as_array().unwrap().iter().any(|x| x["id"] == sid));

    // Stranger cannot read the client's session or coach them.
    s.get_as(stranger, &format!("/api/sessions/{sid}")).await.assert_status(404);
    s.post_as(stranger, "/api/assignments", json!({ "client_id": client, "template_id": tpl_id, "scheduled_date": "2027-05-02" }))
        .await
        .assert_status(403);

    // Client comment is labelled client; coach comment is labelled trainer and marks reviewed.
    let c1 = s
        .post_as(client, &format!("/api/sessions/{sid}/comments"), json!({ "body": "Felt strong" }))
        .await;
    c1.assert_status(201);
    let coach_comment = s
        .post_as(coach, &format!("/api/sessions/{sid}/comments"), json!({ "body": "Add 5 lb" }))
        .await;
    coach_comment.assert_status(201);
    let feedback = coach_comment.json();
    let comments = feedback["comments"].as_array().unwrap();
    assert_eq!(comments[0]["author_role"], "client");
    assert_eq!(comments[1]["author_role"], "trainer");
    assert!(feedback["reviewed_at"].is_string());

    // Coach comment marks the session reviewed, clearing the dashboard/review queue.
    let dash = s.get_as(coach, &format!("/api/workspaces/{ws_id}/dashboard")).await.json();
    assert_eq!(dash["unreviewed_count"], 0);
    let reviews = s.get_as(coach, &format!("/api/workspaces/{ws_id}/reviews")).await.json();
    assert_eq!(reviews["pending_count"], 0);
    assert_eq!(reviews["reviewed_count"], 1);
    assert!(reviews["recently_reviewed"].as_array().unwrap().iter().any(|r| r["session_id"] == sid));

    // --- Item comments, grade, and overall feedback sharing ---
    let block = s
        .post_as(client, &format!("/api/sessions/{sid}/blocks"), json!({ "exercise_name": "Bench Press", "block_type": "strength" }))
        .await;
    block.assert_status(201);
    let block_id = block.json()["id"].as_i64().unwrap();
    let set = s
        .post_as(client, &format!("/api/blocks/{block_id}/sets"), json!({ "weight": 135, "reps": 8 }))
        .await;
    set.assert_status(201);
    let set_id = set.json()["id"].as_i64().unwrap();

    // Overall feedback/grade hidden from client until explicitly shared.
    let cfb = s.get_as(client, &format!("/api/sessions/{sid}/comments")).await.json();
    assert_eq!(cfb["feedback_shared"], false);
    assert!(cfb["grade"].is_null());
    assert!(cfb["comments"].as_array().unwrap().iter().all(|c| c["author_role"] == "client"));

    let grade = s
        .patch_as(coach, &format!("/api/sessions/{sid}/review"), json!({ "grade": "good" }))
        .await;
    grade.assert_status(200);
    assert_eq!(grade.json()["grade"], "good");
    assert_eq!(grade.json()["feedback_shared"], false);
    let cfb = s.get_as(client, &format!("/api/sessions/{sid}/comments")).await.json();
    assert!(cfb["grade"].is_null());
    s.patch_as(coach, &format!("/api/sessions/{sid}/review"), json!({ "grade": "invalid" }))
        .await
        .assert_status(400);

    let shared = s
        .patch_as(coach, &format!("/api/sessions/{sid}/review"), json!({ "feedback_shared": true }))
        .await;
    shared.assert_status(200);
    assert_eq!(shared.json()["feedback_shared"], true);
    let cfb = s.get_as(client, &format!("/api/sessions/{sid}/comments")).await.json();
    assert_eq!(cfb["feedback_shared"], true);
    assert_eq!(cfb["grade"], "good");
    assert!(cfb["comments"].as_array().unwrap().iter().any(|c| c["author_role"] == "trainer"));

    // Per-set / per-exercise comments are visible to both coach and client.
    let sc = s
        .post_as(
            coach,
            &format!("/api/sessions/{sid}/item-comments"),
            json!({ "set_id": set_id, "body": "Keep elbows tucked" }),
        )
        .await;
    sc.assert_status(201);
    assert_eq!(sc.json()["author_role"], "trainer");
    assert_eq!(sc.json()["set_id"], set_id);
    let bc = s
        .post_as(
            client,
            &format!("/api/sessions/{sid}/item-comments"),
            json!({ "block_id": block_id, "body": "Felt good today" }),
        )
        .await;
    bc.assert_status(201);
    assert_eq!(bc.json()["author_role"], "client");
    assert_eq!(bc.json()["block_id"], block_id);
    let item_comments = s.get_as(client, &format!("/api/sessions/{sid}/item-comments")).await.json();
    assert_eq!(item_comments.as_array().unwrap().len(), 2);
    s.post_as(stranger, &format!("/api/sessions/{sid}/item-comments"), json!({ "set_id": set_id, "body": "Hack" }))
        .await
        .assert_status(404);
    s.post_as(coach, &format!("/api/sessions/{sid}/item-comments"), json!({ "body": "No target" }))
        .await
        .assert_status(400);

    // Role mutation endpoint no longer switches capabilities.
    let bug = s
        .patch_as(coach, "/api/auth/me", json!({ "role": "client" }))
        .await;
    bug.assert_status(200);
    let ws_after = s.get_as(coach, "/api/workspaces").await.json();
    assert!(ws_after.as_array().unwrap().iter().any(|w| w["id"] == ws_id));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workspace_review_scope_filters_queues_and_counts() {
    let s = TestServer::start().await;
    let coach = create_user(&s, "Coach", "coach@example.com", "client").await;
    let client = create_user(&s, "Client", "client@example.com", "client").await;
    let stranger = create_user(&s, "Stranger", "stranger@example.com", "client").await;

    let created = s
        .post_as(coach, "/api/workspaces", json!({ "name": "Scope Studio", "kind": "coaching" }))
        .await;
    created.assert_status(201);
    let ws_id = created.json()["id"].as_i64().unwrap();
    assert_eq!(created.json()["review_scope"], "all");
    let invited = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "client@example.com" }))
        .await;
    let member_id = invited.json()["id"].as_i64().unwrap();
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(200);

    // Self-logged session.
    let self_session = s
        .post_as(client, "/api/sessions", json!({ "title": "Self Log" }))
        .await;
    self_session.assert_status(201);
    let self_id = self_session.json()["id"].as_i64().unwrap();
    s.patch_as(client, &format!("/api/sessions/{self_id}"), json!({ "finished_at": "2026-01-01 00:00:00" }))
        .await
        .assert_status(200);

    // Coach-led session (created by coach for client).
    let coach_session = s
        .post_as(
            coach,
            "/api/sessions",
            json!({ "title": "Coach Session", "user_id": client, "created_by": coach }),
        )
        .await;
    coach_session.assert_status(201);
    let coach_id = coach_session.json()["id"].as_i64().unwrap();
    s.patch_as(client, &format!("/api/sessions/{coach_id}"), json!({ "finished_at": "2026-01-01 00:00:00" }))
        .await
        .assert_status(200);

    // Default 'all' includes both.
    let dash = s.get_as(coach, &format!("/api/workspaces/{ws_id}/dashboard")).await.json();
    assert_eq!(dash["unreviewed_count"], 2);
    let reviews = s.get_as(coach, &format!("/api/workspaces/{ws_id}/reviews")).await.json();
    assert_eq!(reviews["pending_count"], 2);

    // self_only -> only client-created session.
    let patched = s
        .patch_as(coach, &format!("/api/workspaces/{ws_id}"), json!({ "review_scope": "self_only" }))
        .await;
    patched.assert_status(200);
    assert_eq!(patched.json()["review_scope"], "self_only");
    let reviews = s.get_as(coach, &format!("/api/workspaces/{ws_id}/reviews")).await.json();
    assert_eq!(reviews["pending_count"], 1);
    assert_eq!(reviews["pending"][0]["session_id"], self_id);
    let dash = s.get_as(coach, &format!("/api/workspaces/{ws_id}/dashboard")).await.json();
    assert_eq!(dash["unreviewed_count"], 1);
    let roster = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients")).await.json();
    assert_eq!(roster[0]["unreviewed_sessions"], 1);

    // coach_only -> only coach-created session.
    s.patch_as(coach, &format!("/api/workspaces/{ws_id}"), json!({ "review_scope": "coach_only" }))
        .await
        .assert_status(200);
    let reviews = s.get_as(coach, &format!("/api/workspaces/{ws_id}/reviews")).await.json();
    assert_eq!(reviews["pending_count"], 1);
    assert_eq!(reviews["pending"][0]["session_id"], coach_id);
    let roster = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients")).await.json();
    assert_eq!(roster[0]["unreviewed_sessions"], 1);

    // Validation and authorization.
    s.patch_as(coach, &format!("/api/workspaces/{ws_id}"), json!({ "review_scope": "nope" }))
        .await
        .assert_status(400);
    s.patch_as(stranger, &format!("/api/workspaces/{ws_id}"), json!({ "review_scope": "all" }))
        .await
        .assert_status(403);
    let me = s.get_as(coach, "/api/auth/me").await.json();
    let personal = me["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["kind"] == "personal")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    s.patch_as(coach, &format!("/api/workspaces/{personal}"), json!({ "review_scope": "all" }))
        .await
        .assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn declined_invite_history_and_accept_again() {
    let s = TestServer::start().await;
    let coach = create_user(&s, "Coach", "coach@example.com", "client").await;
    let client = create_user(&s, "Client", "client@example.com", "client").await;
    let client2 = create_user(&s, "Client Two", "client2@example.com", "client").await;
    let coach2 = create_user(&s, "Coach Two", "coach2@example.com", "client").await;

    let ws = s
        .post_as(coach, "/api/workspaces", json!({ "name": "Decline Studio", "kind": "coaching" }))
        .await;
    ws.assert_status(201);
    let ws_id = ws.json()["id"].as_i64().unwrap();

    // Client declines -> distinct 'declined' status, visible in roster + coach links.
    let inv = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "client@example.com" }))
        .await;
    inv.assert_status(201);
    let member_id = inv.json()["id"].as_i64().unwrap();
    let declined = s
        .post_as(client, &format!("/api/trainer-clients/{member_id}/decline"), json!({}))
        .await;
    declined.assert_status(200);
    assert_eq!(declined.json()["status"], "declined");

    let roster = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients")).await.json();
    assert_eq!(roster[0]["status"], "declined");
    let links = s.get_as(client, "/api/coach-links").await.json();
    assert!(links.as_array().unwrap().iter().any(|l| l["relationship_id"] == member_id && l["status"] == "declined"));

    // Declining side can accept again; coach cannot accept on their behalf.
    s.post_as(coach, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(403);
    let accepted = s
        .post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await;
    accepted.assert_status(200);
    assert_eq!(accepted.json()["status"], "active");

    // Previously ended links (by coach/leave) cannot be self-accepted again.
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/end"), json!({}))
        .await
        .assert_status(200);
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(403);

    // Coach can re-invite a declined invite (resets to pending).
    let inv2 = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "client2@example.com" }))
        .await;
    let m2 = inv2.json()["id"].as_i64().unwrap();
    s.post_as(client2, &format!("/api/trainer-clients/{m2}/decline"), json!({}))
        .await
        .assert_status(200);
    let reinv = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "client2@example.com" }))
        .await;
    reinv.assert_status(200);
    assert_eq!(reinv.json()["status"], "pending");
    s.post_as(client2, &format!("/api/trainer-clients/{m2}/accept"), json!({}))
        .await
        .assert_status(200);

    // Invited coach declines; their workspace list retains the declined invite so UI can accept again.
    let cinv = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/coaches"), json!({ "email": "coach2@example.com" }))
        .await;
    cinv.assert_status(201);
    let cm = cinv.json()["id"].as_i64().unwrap();
    s.post_as(coach2, &format!("/api/trainer-clients/{cm}/decline"), json!({}))
        .await
        .assert_status(200);
    let cws = s.get_as(coach2, "/api/workspaces").await.json();
    assert!(cws.as_array().unwrap().iter().any(|w| w["id"] == ws_id && w["status"] == "declined"));
    let re = s
        .post_as(coach2, &format!("/api/trainer-clients/{cm}/accept"), json!({}))
        .await;
    re.assert_status(200);
    assert_eq!(re.json()["status"], "active");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn multi_coach_gym_membership_and_visibility() {
    let s = TestServer::start().await;
    let owner = create_user(&s, "Gym Owner", "owner@example.com", "client").await;
    let coach2 = create_user(&s, "Second Coach", "coach2@example.com", "client").await;
    create_user(&s, "Third Coach", "coach3@example.com", "client").await;
    let client = create_user(&s, "Gym Client", "gymclient@example.com", "client").await;
    let outsider = create_user(&s, "Outsider", "outsider@example.com", "client").await;

    let gym = s
        .post_as(owner, "/api/workspaces", json!({ "name": "Iron Gym", "kind": "gym" }))
        .await;
    gym.assert_status(201);
    let gym_id = gym.json()["id"].as_i64().unwrap();

    // Owner invites coach2.
    let invite = s
        .post_as(owner, &format!("/api/workspaces/{gym_id}/coaches"), json!({ "email": "coach2@example.com" }))
        .await;
    invite.assert_status(201);
    let coach_member = invite.json()["id"].as_i64().unwrap();
    assert_eq!(invite.json()["role"], "coach");
    assert_eq!(invite.json()["status"], "pending");

    // Coach2 sees a pending workspace invite and accepts.
    let pending = s.get_as(coach2, "/api/workspaces").await.json();
    assert!(pending.as_array().unwrap().iter().any(|w| w["id"] == gym_id && w["status"] == "pending"));
    s.post_as(coach2, &format!("/api/trainer-clients/{coach_member}/accept"), json!({}))
        .await
        .assert_status(200);

    // Coach2 (not owner) cannot invite another coach, but can invite clients.
    s.post_as(coach2, &format!("/api/workspaces/{gym_id}/coaches"), json!({ "email": "coach3@example.com" }))
        .await
        .assert_status(403);
    let client_invite = s
        .post_as(coach2, &format!("/api/workspaces/{gym_id}/clients"), json!({ "email": "gymclient@example.com" }))
        .await;
    client_invite.assert_status(201);
    let client_member = client_invite.json()["id"].as_i64().unwrap();

    // Owner can also invite coach3; client accepts gym invitation.
    s.post_as(owner, &format!("/api/workspaces/{gym_id}/coaches"), json!({ "email": "coach3@example.com" }))
        .await
        .assert_status(201);
    s.post_as(client, &format!("/api/trainer-clients/{client_member}/accept"), json!({}))
        .await
        .assert_status(200);

    // Workspace-wide visibility: owner and coach2 both see the client and their sessions.
    for coach in [owner, coach2] {
        let roster = s.get_as(coach, &format!("/api/workspaces/{gym_id}/clients")).await.json();
        assert!(roster.as_array().unwrap().iter().any(|c| c["id"] == client));
    }
    let session = s
        .post_as(client, "/api/sessions", json!({ "title": "Gym Leg Day" }))
        .await;
    session.assert_status(201);
    let sid = session.json()["id"].as_i64().unwrap();
    s.get_as(coach2, &format!("/api/sessions/{sid}")).await.assert_status(200);

    // Any active coach in the workspace can assign/comment/review.
    let tpl = s
        .post_as(
            coach2,
            "/api/templates",
            json!({ "name": "Gym Legs", "workspace_id": gym_id, "blocks": [{ "exercise_name": "Back Squat", "default_sets": 5, "block_type": "strength" }] }),
        )
        .await;
    tpl.assert_status(201);
    let tpl_id = tpl.json()["id"].as_i64().unwrap();
    let assign = s
        .post_as(
            coach2,
            "/api/assignments",
            json!({ "client_id": client, "template_id": tpl_id, "workspace_id": gym_id, "scheduled_date": "2027-06-01" }),
        )
        .await;
    assign.assert_status(201);
    // Owner can also list the workspace template (shared across coaches).
    let shared_templates = s
        .get_as(owner, &format!("/api/templates?workspace_id={gym_id}"))
        .await
        .json();
    assert!(shared_templates.as_array().unwrap().iter().any(|t| t["id"] == tpl_id));
    s.post_as(owner, &format!("/api/sessions/{sid}/comments"), json!({ "body": "Nice depth" }))
        .await
        .assert_status(201);

    // Outsider cannot access the gym workspace or its client data.
    s.get_as(outsider, &format!("/api/workspaces/{gym_id}/clients")).await.assert_status(403);
    s.get_as(outsider, &format!("/api/sessions/{sid}")).await.assert_status(404);
    s.post_as(outsider, &format!("/api/workspaces/{gym_id}/clients"), json!({ "email": "gymclient@example.com" }))
        .await
        .assert_status(403);

    // Members list shows owner, coaches and clients.
    let members = s.get_as(coach2, &format!("/api/workspaces/{gym_id}/members")).await.json();
    let roles: Vec<&str> = members.as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles.iter().filter(|r| **r == "owner").count(), 1);
    assert_eq!(roles.iter().filter(|r| **r == "coach").count(), 2);
    assert_eq!(roles.iter().filter(|r| **r == "client").count(), 1);

    // A client can belong to multiple coaching workspaces at once.
    let solo = create_user(&s, "Solo Coach", "solo@example.com", "client").await;
    let solo_ws = s
        .post_as(solo, "/api/workspaces", json!({ "name": "Solo Coaching", "kind": "coaching" }))
        .await;
    solo_ws.assert_status(201);
    let solo_ws_id = solo_ws.json()["id"].as_i64().unwrap();
    let solo_invite = s
        .post_as(solo, &format!("/api/workspaces/{solo_ws_id}/clients"), json!({ "email": "gymclient@example.com" }))
        .await;
    solo_invite.assert_status(201);
    let solo_member = solo_invite.json()["id"].as_i64().unwrap();
    s.post_as(client, &format!("/api/trainer-clients/{solo_member}/accept"), json!({}))
        .await
        .assert_status(200);
    let cws = s.get_as(client, "/api/workspaces").await.json();
    let active_coaching: Vec<i64> = cws
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["status"] == "active" && w["kind"] != "personal")
        .map(|w| w["id"].as_i64().unwrap())
        .collect();
    assert!(active_coaching.is_empty());
    // Both coaching relationships still appear on the client's coach list.
    let client_links = s.get_as(client, "/api/coach-links").await.json();
    let linked_coaches: Vec<i64> = client_links
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["status"] == "active")
        .map(|l| l["relationship_id"].as_i64().unwrap())
        .collect();
    assert!(linked_coaches.contains(&client_member));
    assert!(linked_coaches.contains(&solo_member));
    // Both coaches can see the client.
    s.get_as(solo, &format!("/api/workspaces/{solo_ws_id}/clients")).await.assert_status(200);
    s.get_as(solo, &format!("/api/sessions/{sid}")).await.assert_status(200);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn client_profile_notes_metrics_photos_report_and_billing() {
    let s = TestServer::start().await;
    let coach = create_user(&s, "Coach", "coach@example.com", "client").await;
    let client = create_user(&s, "Client", "client@example.com", "client").await;
    let stranger = create_user(&s, "Stranger", "stranger@example.com", "client").await;

    let ws = s
        .post_as(coach, "/api/workspaces", json!({ "name": "Profile Studio", "kind": "coaching" }))
        .await;
    let ws_id = ws.json()["id"].as_i64().unwrap();
    let inv = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "client@example.com" }))
        .await;
    let member_id = inv.json()["id"].as_i64().unwrap();
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(200);

    // Profile read/update/validation/authz.
    let profile = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients/{client}/profile")).await;
    profile.assert_status(200);
    assert!(profile.json()["goals"].is_null());
    let coach_cookie = s.cookie_for(coach);
    let updated = request_with_cookie(
        s.addr,
        "PUT",
        &format!("/api/workspaces/{ws_id}/clients/{client}/profile"),
        Some(json!({
            "phone": "555-0199",
            "date_of_birth": "1990-05-12",
            "address": "123 Main St",
            "emergency_contact_name": "Jane",
            "emergency_contact_phone": "555-0100",
            "goals": "Build strength\nImprove mobility",
            "tags": "strength, morning"
        })),
        Some(&coach_cookie),
    )
    .await;
    updated.assert_status(200);
    assert_eq!(updated.json()["goals"], "Build strength\nImprove mobility");
    assert_eq!(updated.json()["date_of_birth"], "1990-05-12");
    assert_eq!(updated.json()["phone"], "555-0199");
    request_with_cookie(
        s.addr,
        "PUT",
        &format!("/api/workspaces/{ws_id}/clients/{client}/profile"),
        Some(json!({ "date_of_birth": "not-a-date" })),
        Some(&coach_cookie),
    )
    .await
    .assert_status(400);
    s.get_as(stranger, &format!("/api/workspaces/{ws_id}/clients/{client}/profile"))
        .await
        .assert_status(403);

    // Client can update their own personal details; visible on trainer profile.
    let self_profile = request_with_cookie(
        s.addr,
        "PUT",
        "/api/me/profile",
        Some(json!({
            "date_of_birth": "1988-02-03",
            "address": "456 Client Rd",
            "emergency_contact_name": "Mom",
            "emergency_contact_phone": "555-0111",
            "tags": "self-tag, evening"
        })),
        Some(&s.cookie_for(client)),
    )
    .await;
    self_profile.assert_status(200);
    assert_eq!(self_profile.json()["address"], "456 Client Rd");
    let coach_view = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients/{client}/profile")).await.json();
    assert_eq!(coach_view["address"], "456 Client Rd");
    assert_eq!(coach_view["tags"], "self-tag, evening");
    request_with_cookie(
        s.addr,
        "PUT",
        "/api/me/profile",
        Some(json!({ "date_of_birth": "bad-date" })),
        Some(&s.cookie_for(client)),
    )
    .await
    .assert_status(400);

    // Private trainer notes CRUD.
    let note = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/clients/{client}/notes"), json!({ "body": "Prefers morning sessions" }))
        .await;
    note.assert_status(201);
    let note_id = note.json()["id"].as_i64().unwrap();
    let notes = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients/{client}/notes")).await.json();
    assert_eq!(notes.as_array().unwrap().len(), 1);
    s.get_as(stranger, &format!("/api/workspaces/{ws_id}/clients/{client}/notes"))
        .await
        .assert_status(403);
    request_with_cookie(
        s.addr,
        "DELETE",
        &format!("/api/workspaces/{ws_id}/clients/{client}/notes/{note_id}"),
        None,
        Some(&coach_cookie),
    )
    .await
    .assert_status(204);

    // Body metrics.
    let metric = s
        .post_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/metrics"),
            json!({ "recorded_on": "2026-12-20", "weight": 180.5, "weight_unit": "lb", "body_fat": 18.2, "notes": "Morning weigh-in" }),
        )
        .await;
    metric.assert_status(201);
    let metric_id = metric.json()["id"].as_i64().unwrap();
    s.post_as(
        coach,
        &format!("/api/workspaces/{ws_id}/clients/{client}/metrics"),
        json!({ "body_fat": 120 }),
    )
    .await
    .assert_status(400);
    let metrics = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients/{client}/metrics")).await.json();
    assert_eq!(metrics.as_array().unwrap().len(), 1);
    assert_eq!(metrics[0]["weight"], 180.5);
    request_with_cookie(
        s.addr,
        "DELETE",
        &format!("/api/workspaces/{ws_id}/clients/{client}/metrics/{metric_id}"),
        None,
        Some(&coach_cookie),
    )
    .await
    .assert_status(204);

    // Client self-entry body metrics (separate from trainer-managed endpoints).
    let self_metric = s
        .post_as(
            client,
            "/api/me/metrics",
            json!({ "recorded_on": "2026-12-21", "weight": 179.0, "weight_unit": "lb", "body_fat": 17.5 }),
        )
        .await;
    self_metric.assert_status(201);
    let self_metric_id = self_metric.json()["id"].as_i64().unwrap();
    let client_metrics = s.get_as(client, "/api/me/metrics").await.json();
    assert_eq!(client_metrics.as_array().unwrap().len(), 1);
    let coach_metrics = s.get_as(coach, "/api/me/metrics").await.json();
    assert_eq!(coach_metrics.as_array().unwrap().len(), 0);
    let client_cookie = s.cookie_for(client);
    request_with_cookie(
        s.addr,
        "DELETE",
        &format!("/api/me/metrics/{self_metric_id}"),
        None,
        Some(&client_cookie),
    )
    .await
    .assert_status(204);

    // Progress photo upload (raw bytes) + list + delete.
    let photo_res = {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(s.addr).await.unwrap();
        let enc_cookie = coach_cookie.replace("gym_note_session=", "");
        let _ = enc_cookie;
        let raw_body = b"\x89PNG\r\n\x1a\nfakeimage";
        let req = format!(
            "POST /api/workspaces/{ws_id}/clients/{client}/photos?taken_on=2026-12-20&notes=front HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Type: image/png\r\nCookie: {coach_cookie}\r\nContent-Length: {}\r\n\r\n",
            s.addr,
            raw_body.len()
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        stream.write_all(raw_body).await.unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.unwrap();
        let text = String::from_utf8_lossy(&raw).to_string();
        let status: u16 = text.lines().next().unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, text)
    };
    assert_eq!(photo_res.0, 201, "{}", photo_res.1);
    let photos = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients/{client}/photos")).await.json();
    assert_eq!(photos.as_array().unwrap().len(), 1);
    assert_eq!(photos[0]["notes"], "front");
    let photo_id = photos[0]["id"].as_i64().unwrap();
    let image_status = {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(s.addr).await.unwrap();
        let req = format!(
            "GET /api/workspaces/{ws_id}/clients/{client}/photos/{photo_id} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nCookie: {coach_cookie}\r\n\r\n",
            s.addr
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.unwrap();
        let head = String::from_utf8_lossy(&raw[..raw.len().min(256)]).to_string();
        head.lines().next().unwrap().split_whitespace().nth(1).unwrap().parse::<u16>().unwrap()
    };
    assert_eq!(image_status, 200);
    request_with_cookie(
        s.addr,
        "DELETE",
        &format!("/api/workspaces/{ws_id}/clients/{client}/photos/{photo_id}"),
        None,
        Some(&coach_cookie),
    )
    .await
    .assert_status(204);

    // Session data for the report.
    let session = s.post_as(client, "/api/sessions", json!({ "title": "Report Day" })).await;
    let sid = session.json()["id"].as_i64().unwrap();
    s.patch_as(client, &format!("/api/sessions/{sid}"), json!({ "finished_at": "2026-12-20 12:00:00" }))
        .await
        .assert_status(200);
    let block = s
        .post_as(client, &format!("/api/sessions/{sid}/blocks"), json!({ "exercise_name": "Squat", "block_type": "strength" }))
        .await;
    let block_id = block.json()["id"].as_i64().unwrap();
    s.post_as(client, &format!("/api/blocks/{block_id}/sets"), json!({ "weight": 100, "reps": 5, "completed": true }))
        .await
        .assert_status(201);

    let report = s
        .get_as(coach, &format!("/api/workspaces/{ws_id}/clients/{client}/report?start_date=2026-12-01&end_date=2026-12-31"))
        .await;
    report.assert_status(200);
    let report = report.json();
    assert_eq!(report["client_name"], "Client");
    assert_eq!(report["sessions_logged"], 1);
    assert_eq!(report["completed_sets"], 1);
    assert_eq!(report["total_volume"], 500.0);
    s.get_as(stranger, &format!("/api/workspaces/{ws_id}/clients/{client}/report"))
        .await
        .assert_status(403);

    // Billing: plan + subscription visible in client billing; strangers blocked.
    let plan = s
        .post_as(
            coach,
            &format!("/api/trainers/{coach}/plans"),
            json!({ "name": "Coaching Monthly", "sessions_per_week": 3, "price_cents": 19900, "billing_interval": "monthly" }),
        )
        .await;
    plan.assert_status(201);
    let plan_id = plan.json()["id"].as_i64().unwrap();
    s.post_as(
        coach,
        "/api/subscriptions",
        json!({ "plan_id": plan_id, "client_id": client, "discount_percent": 10.0 }),
    )
    .await
    .assert_status(201);
    let billing = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients/{client}/billing")).await;
    billing.assert_status(200);
    let billing = billing.json();
    assert_eq!(billing["subscriptions"][0]["plan_name"], "Coaching Monthly");
    assert_eq!(billing["subscriptions"][0]["final_price_cents"], 17910);
    let invoices = billing["invoices"].as_array().unwrap();
    assert_eq!(invoices.len(), 1);
    assert_eq!(invoices[0]["kind"], "subscription");
    assert_eq!(invoices[0]["status"], "unpaid");
    assert_eq!(invoices[0]["amount_cents"], 17910);
    assert!(invoices[0]["invoice_number"].as_str().unwrap().starts_with("INV-"));
    s.get_as(stranger, &format!("/api/workspaces/{ws_id}/clients/{client}/billing"))
        .await
        .assert_status(403);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn client_goals_crud_progress_milestones_and_self_visibility() {
    let s = TestServer::start().await;
    let coach = create_user(&s, "Coach", "coach@example.com", "client").await;
    let client = create_user(&s, "Client", "client@example.com", "client").await;
    let stranger = create_user(&s, "Stranger", "stranger@example.com", "client").await;

    let ws = s
        .post_as(coach, "/api/workspaces", json!({ "name": "Goals Studio", "kind": "coaching" }))
        .await;
    let ws_id = ws.json()["id"].as_i64().unwrap();
    let inv = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "client@example.com" }))
        .await;
    let member_id = inv.json()["id"].as_i64().unwrap();
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(200);

    let exercises = s.get_as(coach, "/api/exercises?q=Bench%20Press").await.json();
    let bench_id = exercises[0]["id"].as_i64().unwrap();

    // Completed sets feeding exercise goal progress.
    let session = s.post_as(client, "/api/sessions", json!({ "title": "Goal Day" })).await;
    let sid = session.json()["id"].as_i64().unwrap();
    let block = s
        .post_as(
            client,
            &format!("/api/sessions/{sid}/blocks"),
            json!({ "exercise_id": bench_id, "exercise_name": "Bench Press", "block_type": "strength" }),
        )
        .await;
    let block_id = block.json()["id"].as_i64().unwrap();
    s.post_as(client, &format!("/api/blocks/{block_id}/sets"), json!({ "weight": 135, "reps": 5, "completed": true }))
        .await
        .assert_status(201);
    s.post_as(client, &format!("/api/blocks/{block_id}/sets"), json!({ "weight": 155, "reps": 3, "completed": true }))
        .await
        .assert_status(201);

    // Validation.
    s.post_as(
        coach,
        &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
        json!({ "title": "Bad metric", "metric_type": "bogus", "target_value": 10 }),
    )
    .await
    .assert_status(400);
    s.post_as(
        coach,
        &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
        json!({ "title": "No exercise", "metric_type": "exercise_max_weight", "target_value": 10 }),
    )
    .await
    .assert_status(400);

    // Strength goal with auto-progress + milestone 50.
    let goal = s
        .post_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
            json!({
                "title": "Bench 200",
                "metric_type": "exercise_max_weight",
                "exercise_id": bench_id,
                "start_value": 100,
                "target_value": 200,
                "unit": "lb",
                "target_date": "2027-06-01"
            }),
        )
        .await;
    goal.assert_status(201);
    let goal = goal.json();
    let goal_id = goal["id"].as_i64().unwrap();
    assert_eq!(goal["current_value"], 155.0);
    assert_eq!(goal["progress_percent"], 55.0);
    assert_eq!(goal["remaining"], 45.0);
    assert_eq!(goal["milestones_reached"], json!([50]));

    // Standard metrics: goal-current endpoint, nRM with rep target, auto baseline, baseline required.
    let current = s
        .get_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/goal-current?metric_type=exercise_e1rm&exercise_id={bench_id}&unit=lb"),
        )
        .await;
    current.assert_status(200);
    assert!(current.json()["current_value"].as_f64().unwrap() > 150.0);
    let nrm = s
        .post_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
            json!({
                "title": "Bench 5RM 150",
                "metric_type": "exercise_nrm",
                "exercise_id": bench_id,
                "rep_target": 5,
                "start_value": 100,
                "target_value": 150,
                "unit": "lb"
            }),
        )
        .await;
    nrm.assert_status(201);
    assert_eq!(nrm.json()["current_value"], 135.0);
    assert_eq!(nrm.json()["progress_percent"], 70.0);
    assert_eq!(nrm.json()["rep_target"], 5);
    s.post_as(
        coach,
        &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
        json!({ "title": "Bad nRM", "metric_type": "exercise_nrm", "exercise_id": bench_id, "target_value": 150 }),
    )
    .await
    .assert_status(400);
    // Auto baseline snapshots current value when start_value is omitted.
    let auto = s
        .post_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
            json!({ "title": "Auto baseline e1RM", "metric_type": "exercise_e1rm", "exercise_id": bench_id, "target_value": 250, "unit": "lb" }),
        )
        .await;
    auto.assert_status(201);
    assert_eq!(auto.json()["start_value"], auto.json()["current_value"]);
    assert_eq!(auto.json()["progress_percent"], 0.0);
    // No 1-rep history and no baseline supplied -> 400 (baseline required).
    s.post_as(
        coach,
        &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
        json!({ "title": "Tested 1RM", "metric_type": "exercise_1rm", "exercise_id": bench_id, "target_value": 200, "unit": "lb" }),
    )
    .await
    .assert_status(400);

    // Complete goal snapshots achieved value.
    let completed = s
        .patch_as(coach, &format!("/api/workspaces/{ws_id}/clients/{client}/goals/{goal_id}"), json!({ "status": "completed" }))
        .await;
    completed.assert_status(200);
    assert_eq!(completed.json()["achieved_value"], 155.0);
    assert!(completed.json()["completed_at"].is_string());

    // Body weight goal computes from latest body metric (decreasing target).
    s.post_as(
        coach,
        &format!("/api/workspaces/{ws_id}/clients/{client}/metrics"),
        json!({ "recorded_on": "2026-12-20", "weight": 180.0, "weight_unit": "lb" }),
    )
    .await
    .assert_status(201);
    let body_goal = s
        .post_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
            json!({
                "title": "Reach 170 lb",
                "metric_type": "body_weight",
                "start_value": 190,
                "target_value": 170,
                "unit": "lb"
            }),
        )
        .await;
    body_goal.assert_status(201);
    let body_goal = body_goal.json();
    assert_eq!(body_goal["current_value"], 180.0);
    assert_eq!(body_goal["progress_percent"], 50.0);
    assert_eq!(body_goal["milestones_reached"], json!([50]));

    // Client sees own goals via /api/me/goals; strangers are blocked.
    let my_goals = s.get_as(client, "/api/me/goals").await.json();
    assert_eq!(my_goals.as_array().unwrap().len(), 4);
    s.get_as(stranger, &format!("/api/workspaces/{ws_id}/clients/{client}/goals"))
        .await
        .assert_status(403);
    // Workspace-level active goals (for trainer planning) include client name.
    let ws_goals = s.get_as(coach, &format!("/api/workspaces/{ws_id}/goals")).await.json();
    assert_eq!(ws_goals.as_array().unwrap().len(), 3);
    assert!(ws_goals.as_array().unwrap().iter().any(|g| g["goal"]["title"] == "Reach 170 lb" && g["client_name"] == "Client"));
    s.get_as(client, &format!("/api/workspaces/{ws_id}/goals")).await.assert_status(403);

    // Delete goal; list shrinks.
    request_with_cookie(
        s.addr,
        "DELETE",
        &format!("/api/workspaces/{ws_id}/clients/{client}/goals/{goal_id}"),
        None,
        Some(&s.cookie_for(coach)),
    )
    .await
    .assert_status(204);
    let goals = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients/{client}/goals")).await.json();
    assert_eq!(goals.as_array().unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goal_milestones_complete_on_set_and_overdue_flags() {
    let s = TestServer::start().await;
    let coach = create_user(&s, "Coach", "coach@example.com", "client").await;
    let client = create_user(&s, "Client", "client@example.com", "client").await;
    let ws = s
        .post_as(coach, "/api/workspaces", json!({ "name": "Milestone Studio", "kind": "coaching" }))
        .await;
    let ws_id = ws.json()["id"].as_i64().unwrap();
    let inv = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "client@example.com" }))
        .await;
    let member_id = inv.json()["id"].as_i64().unwrap();
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(200);
    let exercises = s.get_as(coach, "/api/exercises?q=Bench%20Press").await.json();
    let bench_id = exercises[0]["id"].as_i64().unwrap();

    let session = s.post_as(client, "/api/sessions", json!({ "title": "Milestone Day" })).await;
    let sid = session.json()["id"].as_i64().unwrap();
    let block = s
        .post_as(
            client,
            &format!("/api/sessions/{sid}/blocks"),
            json!({ "exercise_id": bench_id, "exercise_name": "Bench Press", "block_type": "strength" }),
        )
        .await;
    let block_id = block.json()["id"].as_i64().unwrap();

    let goal = s
        .post_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
            json!({ "title": "Bench 180", "metric_type": "exercise_max_weight", "exercise_id": bench_id, "start_value": 100, "target_value": 180, "unit": "lb" }),
        )
        .await;
    goal.assert_status(201);
    let goal_id = goal.json()["id"].as_i64().unwrap();

    // Completing a set past the target reaches milestones + auto-completes + notifies.
    let set = s
        .post_as(client, &format!("/api/blocks/{block_id}/sets"), json!({ "weight": 190, "reps": 5, "completed": true }))
        .await;
    set.assert_status(201);
    let goals = s.get_as(coach, &format!("/api/workspaces/{ws_id}/clients/{client}/goals")).await.json();
    let g = goals.as_array().unwrap().iter().find(|g| g["id"] == goal_id).unwrap();
    assert_eq!(g["status"], "completed");
    assert_eq!(g["achieved_value"], 190.0);
    assert_eq!(g["progress_percent"], 100.0);
    let notifs = s.get_as(client, "/api/notifications").await.json();
    let kinds: Vec<&str> = notifs["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"goal_milestone"));
    assert!(kinds.contains(&"goal_completed"));
    let titles: Vec<String> = notifs["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap().to_string())
        .collect();
    assert!(titles.iter().any(|t| t.starts_with("You achieved your goal")));
    let coach_notifs = s.get_as(coach, "/api/notifications").await.json();
    let coach_titles: Vec<String> = coach_notifs["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap().to_string())
        .collect();
    assert!(coach_titles.iter().any(|t| t.starts_with("Client achieved goal")));

    // Overdue / at-risk flags.
    let overdue = s
        .post_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
            json!({ "title": "Overdue", "metric_type": "exercise_max_weight", "exercise_id": bench_id, "start_value": 100, "target_value": 500, "unit": "lb", "target_date": "2020-01-01" }),
        )
        .await;
    overdue.assert_status(201);
    assert_eq!(overdue.json()["overdue"], true);
    assert_eq!(overdue.json()["at_risk"], false);
    let soon: String = {
        let conn = rusqlite::Connection::open(&s.db_path).unwrap();
        conn.query_row("SELECT date('now', '+2 days')", [], |r| r.get(0)).unwrap()
    };
    let at_risk = s
        .post_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
            json!({ "title": "Soon", "metric_type": "exercise_max_weight", "exercise_id": bench_id, "start_value": 100, "target_value": 500, "unit": "lb", "target_date": soon }),
        )
        .await;
    at_risk.assert_status(201);
    assert_eq!(at_risk.json()["at_risk"], true);
    assert_eq!(at_risk.json()["days_left"], 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn notifications_cover_invites_assignments_reviews_comments_bookings_and_push() {
    let s = TestServer::start().await;
    let coach = create_user(&s, "Coach", "coach@example.com", "client").await;
    let client = create_user(&s, "Client", "client@example.com", "client").await;
    let stranger = create_user(&s, "Stranger", "stranger@example.com", "client").await;

    let notifications = |uid: i64| {
        let s = &s;
        async move { s.get_as(uid, "/api/notifications").await.json() }
    };

    // Invite -> client notified; accept -> coach notified.
    let ws = s
        .post_as(coach, "/api/workspaces", json!({ "name": "Notify Studio", "kind": "coaching" }))
        .await;
    ws.assert_status(201);
    let ws_id = ws.json()["id"].as_i64().unwrap();
    let inv = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "client@example.com" }))
        .await;
    let member_id = inv.json()["id"].as_i64().unwrap();
    let n = notifications(client).await;
    assert!(n["notifications"].as_array().unwrap().iter().any(|x| x["kind"] == "invite"));
    assert!(n["unread_count"].as_i64().unwrap() >= 1);
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(200);
    let cn = notifications(coach).await;
    assert!(cn["notifications"].as_array().unwrap().iter().any(|x| x["kind"] == "invite_response"));

    // Assignment -> client notified.
    let templates = s.get_as(coach, "/api/templates").await.json();
    let template_id = templates[0]["id"].as_i64().unwrap();
    s.post_as(
        coach,
        "/api/assignments",
        json!({ "client_id": client, "template_id": template_id, "workspace_id": ws_id, "scheduled_date": "2027-05-01" }),
    )
    .await
    .assert_status(201);
    let n = notifications(client).await;
    assert!(n["notifications"].as_array().unwrap().iter().any(|x| x["kind"] == "assignment"));

    // Finished session with a set for per-set comments.
    let session = s.post_as(client, "/api/sessions", json!({ "title": "Notify Day" })).await;
    let sid = session.json()["id"].as_i64().unwrap();
    s.patch_as(client, &format!("/api/sessions/{sid}"), json!({ "finished_at": "2026-01-01 00:00:00" }))
        .await
        .assert_status(200);
    let block = s
        .post_as(client, &format!("/api/sessions/{sid}/blocks"), json!({ "exercise_name": "Squat", "block_type": "strength" }))
        .await;
    let block_id = block.json()["id"].as_i64().unwrap();
    let set = s
        .post_as(client, &format!("/api/blocks/{block_id}/sets"), json!({ "weight": 135, "reps": 5 }))
        .await;
    let set_id = set.json()["id"].as_i64().unwrap();

    // Per-set comment notifies client; overall coach comment stays silent until shared.
    s.post_as(
        coach,
        &format!("/api/sessions/{sid}/item-comments"),
        json!({ "set_id": set_id, "body": "Nice depth" }),
    )
    .await
    .assert_status(201);
    s.post_as(coach, &format!("/api/sessions/{sid}/comments"), json!({ "body": "Overall note" }))
        .await
        .assert_status(201);
    let n = notifications(client).await;
    assert!(n["notifications"].as_array().unwrap().iter().any(|x| x["kind"] == "item_comment"));
    assert!(!n["notifications"].as_array().unwrap().iter().any(|x| x["kind"] == "session_comment"));

    // Sharing overall feedback/grade notifies client; un-review + re-review notifies review_completed.
    s.patch_as(coach, &format!("/api/sessions/{sid}/review"), json!({ "reviewed": false }))
        .await
        .assert_status(200);
    s.patch_as(
        coach,
        &format!("/api/sessions/{sid}/review"),
        json!({ "reviewed": true, "feedback_shared": true, "grade": "excellent" }),
    )
    .await
    .assert_status(200);
    let n = notifications(client).await;
    assert!(n["notifications"].as_array().unwrap().iter().any(|x| x["kind"] == "review_completed"));
    assert!(n["notifications"].as_array().unwrap().iter().any(|x| {
        x["kind"] == "feedback_shared" && x["body"].as_str().unwrap_or("").contains("Excellent")
    }));
    // Now that overall feedback is shared, new coach session comments notify client.
    s.post_as(coach, &format!("/api/sessions/{sid}/comments"), json!({ "body": "Shared update" }))
        .await
        .assert_status(201);
    let n = notifications(client).await;
    assert!(n["notifications"].as_array().unwrap().iter().any(|x| x["kind"] == "session_comment"));

    // Booking request notifies coach; approval notifies client.
    {
        let conn = rusqlite::Connection::open(&s.db_path).unwrap();
        conn.execute("UPDATE workspace_members SET calendar_shared = 1 WHERE id = ?1", [member_id])
            .unwrap();
    }
    let slot = s
        .post_as(
            coach,
            &format!("/api/trainers/{coach}/slots"),
            json!({ "starts_at": "2027-01-08T09:00:00", "ends_at": "2027-01-08T10:00:00" }),
        )
        .await;
    slot.assert_status(201);
    let slot_id = slot.json()["id"].as_i64().unwrap();
    let booking = s
        .post_as(client, &format!("/api/slots/{slot_id}/bookings"), json!({ "client_id": client }))
        .await;
    booking.assert_status(201);
    let booking_id = booking.json()["id"].as_i64().unwrap();
    let cn = notifications(coach).await;
    assert!(cn["notifications"].as_array().unwrap().iter().any(|x| x["kind"] == "booking_request"));
    s.patch_as(
        coach,
        &format!("/api/bookings/{booking_id}"),
        json!({ "action": "approve", "actor_id": coach }),
    )
    .await
    .assert_status(200);
    let n = notifications(client).await;
    assert!(n["notifications"].as_array().unwrap().iter().any(|x| x["kind"] == "booking_approved"));

    // Mark read / read-all / isolation.
    let n = notifications(client).await;
    let first_id = n["notifications"][0]["id"].as_i64().unwrap();
    let unread = n["unread_count"].as_i64().unwrap();
    s.patch_as(client, &format!("/api/notifications/{first_id}/read"), json!({}))
        .await
        .assert_status(204);
    let n = notifications(client).await;
    assert_eq!(n["unread_count"], unread - 1);
    s.patch_as(stranger, &format!("/api/notifications/{first_id}/read"), json!({}))
        .await
        .assert_status(404);
    s.patch_as(client, "/api/notifications/read-all", json!({}))
        .await
        .assert_status(204);
    let n = notifications(client).await;
    assert_eq!(n["unread_count"], 0);
    let sn = notifications(stranger).await;
    assert_eq!(sn["notifications"].as_array().unwrap().len(), 0);

    // Push public key + subscribe/unsubscribe.
    let key = s.get_as(coach, "/api/push/public-key").await;
    key.assert_status(200);
    assert!(!key.json()["public_key"].as_str().unwrap().is_empty());
    s.post_as(
        coach,
        "/api/push/subscribe",
        json!({ "endpoint": "https://example.invalid/push/abc", "keys": { "p256dh": "abc", "auth": "def" } }),
    )
    .await
    .assert_status(204);
    s.post_as(coach, "/api/push/unsubscribe", json!({ "endpoint": "https://example.invalid/push/abc" }))
        .await
        .assert_status(204);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scheduling_policy_self_service_cancel_reschedule_and_series() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    share_calendar(&s, sc.links[0], true).await;

    // Per-trainer policy endpoint.
    let p = s
        .patch_as(sc.trainer, "/api/me/booking-policy", json!({ "cancel_cutoff_hours": 24 }))
        .await;
    p.assert_status(200);
    assert_eq!(p.json()["cancel_cutoff_hours"], 24);
    s.patch_as(sc.a, "/api/me/booking-policy", json!({ "cancel_cutoff_hours": 24 }))
        .await
        .assert_status(403);
    let pol = s.get_as(sc.a, &format!("/api/trainers/{}/booking-policy", sc.trainer)).await;
    pol.assert_status(200);
    assert_eq!(pol.json()["cancel_cutoff_hours"], 24);

    // Client sessions endpoint: upcoming bookings + available slots + trainer cutoff.
    let slot1 = make_slot(&s, sc.trainer, "2027-02-01T09:00:00", "2027-02-01T10:00:00", None).await;
    let ms = s.get_as(sc.a, "/api/me/sessions").await;
    ms.assert_status(200);
    let ms = ms.json();
    assert_eq!(ms["trainers"][0]["cancel_cutoff_hours"], 24);
    assert!(ms["available_slots"].as_array().unwrap().iter().any(|x| x["slot_id"] == slot1));

    // Calendar month range filter on available slots.
    let ranged = s
        .get_as(sc.a, "/api/me/sessions?from=2027-02-01&to=2027-02-01")
        .await;
    ranged.assert_status(200);
    assert!(ranged.json()["available_slots"].as_array().unwrap().iter().any(|x| x["slot_id"] == slot1));
    let other_day = s
        .get_as(sc.a, "/api/me/sessions?from=2027-02-02&to=2027-02-02")
        .await;
    other_day.assert_status(200);
    assert!(!other_day.json()["available_slots"].as_array().unwrap().iter().any(|x| x["slot_id"] == slot1));
    s.get_as(sc.a, "/api/me/sessions?from=2027-02-02&to=2027-02-01")
        .await
        .assert_status(400);
    s.get_as(sc.a, "/api/me/sessions?from=bad").await.assert_status(400);

    // Client booking request still requires trainer approval.
    let req = book(&s, slot1, json!({ "client_id": sc.a })).await;
    req.assert_status(201);
    assert_eq!(req.json()["status"], "pending_approval");
    let b1 = req.json()["id"].as_i64().unwrap();

    // Overlapping time for the same client is rejected; adjacent time is allowed.
    let overlap_slot = make_slot(&s, sc.trainer, "2027-02-01T09:30:00", "2027-02-01T10:30:00", None).await;
    book(&s, overlap_slot, json!({ "client_id": sc.a })).await.assert_status(409);
    let adjacent_slot = make_slot(&s, sc.trainer, "2027-02-01T10:00:00", "2027-02-01T11:00:00", None).await;
    let adjacent = book(&s, adjacent_slot, json!({ "client_id": sc.a })).await;
    adjacent.assert_status(201);
    let adjacent_id = adjacent.json()["id"].as_i64().unwrap();
    s.patch_as(sc.a, &format!("/api/bookings/{adjacent_id}"), json!({ "action": "cancel", "actor_id": sc.a }))
        .await
        .assert_status(200);
    act(&s, b1, "approve", sc.trainer).await.assert_status(200);

    // Cancel with enough notice -> immediate canceled with reason.
    let cancel = s
        .patch_as(sc.a, &format!("/api/bookings/{b1}"), json!({ "action": "cancel", "actor_id": sc.a, "reason": "Sick" }))
        .await;
    cancel.assert_status(200);
    assert_eq!(cancel.json()["status"], "canceled");
    assert_eq!(cancel.json()["late_cancel"], false);
    assert_eq!(cancel.json()["cancel_reason"], "Sick");

    // Late cancellation is rejected; booking remains confirmed.
    set_cancel_cutoff(&s, sc.trainer, 100000);
    let slot2 = make_slot(&s, sc.trainer, "2027-02-02T09:00:00", "2027-02-02T10:00:00", None).await;
    let b2 = trainer_book(&s, slot2, sc.trainer, sc.a).await;
    let late = s
        .patch_as(sc.a, &format!("/api/bookings/{b2}"), json!({ "action": "cancel", "actor_id": sc.a, "reason": "Travel" }))
        .await;
    late.assert_status(400);
    assert_eq!(booking_status(b2, &s.db_path), "confirmed");

    // Immediate reschedule within policy.
    set_cancel_cutoff(&s, sc.trainer, 24);
    let old_slot = make_slot(&s, sc.trainer, "2027-02-03T09:00:00", "2027-02-03T10:00:00", None).await;
    let new_slot = make_slot(&s, sc.trainer, "2027-02-03T11:00:00", "2027-02-03T12:00:00", None).await;
    let old_b = trainer_book(&s, old_slot, sc.trainer, sc.a).await;
    let moved = book(&s, new_slot, json!({ "client_id": sc.a, "reschedule_from_booking_id": old_b })).await;
    moved.assert_status(201);
    assert_eq!(moved.json()["status"], "confirmed");
    assert_eq!(booking_status(old_b, &s.db_path), "canceled");

    // Late reschedule is rejected; original booking stays confirmed.
    set_cancel_cutoff(&s, sc.trainer, 100000);
    let old_slot2 = make_slot(&s, sc.trainer, "2027-02-04T09:00:00", "2027-02-04T10:00:00", None).await;
    let new_slot2 = make_slot(&s, sc.trainer, "2027-02-04T11:00:00", "2027-02-04T12:00:00", None).await;
    let old_b2 = trainer_book(&s, old_slot2, sc.trainer, sc.a).await;
    let pending = book(&s, new_slot2, json!({ "client_id": sc.a, "reschedule_from_booking_id": old_b2 })).await;
    pending.assert_status(400);
    assert_eq!(booking_status(old_b2, &s.db_path), "confirmed");

    // Recurring series: cancel all future occurrences.
    set_cancel_cutoff(&s, sc.trainer, 0);
    let rec = s
        .post(&format!("/api/trainers/{}/recurring-bookings", sc.trainer), json!({ "client_id": sc.d, "day_of_week": 2, "start_time": "07:00", "duration_min": 60 }))
        .await;
    rec.assert_status(201);
    let rec_id = rec.json()["id"].as_i64().unwrap();
    let gen = s
        .post(&format!("/api/trainers/{}/schedule/generate", sc.trainer), json!({ "week_start": "2027-03-01", "default_capacity": 1 }))
        .await;
    gen.assert_status(200);
    let cal = trainer_calendar(&s, sc.trainer).await;
    let series_booking: i64 = cal
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|sl| sl["bookings"].as_array().unwrap().clone())
        .find(|b| b["client_id"] == sc.d)
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let c = s
        .patch_as(
            sc.d,
            &format!("/api/bookings/{series_booking}"),
            json!({ "action": "cancel", "actor_id": sc.d, "reason": "Schedule change", "scope": "future" }),
        )
        .await;
    c.assert_status(200);
    assert_eq!(c.json()["status"], "canceled");
    let active: i64 = {
        let conn = rusqlite::Connection::open(&s.db_path).unwrap();
        conn.query_row("SELECT active FROM recurring_bookings WHERE id = ?1", [rec_id], |r| r.get(0)).unwrap()
    };
    assert_eq!(active, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn booking_policy_advance_window_filters_and_rejects() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    share_calendar(&s, sc.links[0], true).await;

    let slot = make_slot(&s, sc.trainer, "2027-02-10T09:00:00", "2027-02-10T10:00:00", None).await;
    let ms = s.get_as(sc.a, "/api/me/sessions").await;
    assert!(ms.json()["available_slots"].as_array().unwrap().iter().any(|x| x["slot_id"] == slot));

    // Default advance window is 365 days; trainer can tighten it.
    let p = s
        .patch_as(sc.trainer, "/api/me/booking-policy", json!({ "advance_booking_days": 0 }))
        .await;
    p.assert_status(200);
    assert_eq!(p.json()["advance_booking_days"], 0);
    assert_eq!(p.json()["cancel_cutoff_hours"], 24);
    let ms = s.get_as(sc.a, "/api/me/sessions").await;
    assert!(!ms.json()["available_slots"].as_array().unwrap().iter().any(|x| x["slot_id"] == slot));
    book(&s, slot, json!({ "client_id": sc.a })).await.assert_status(400);
    s.patch_as(sc.trainer, "/api/me/booking-policy", json!({ "advance_booking_days": 400 }))
        .await
        .assert_status(400);

    // Trainer direct booking bypasses the client advance window.
    trainer_book(&s, slot, sc.trainer, sc.a).await;

    // Widening the window exposes and allows booking another far slot.
    let slot2 = make_slot(&s, sc.trainer, "2027-02-11T09:00:00", "2027-02-11T10:00:00", None).await;
    s.patch_as(sc.trainer, "/api/me/booking-policy", json!({ "advance_booking_days": 365 }))
        .await
        .assert_status(200);
    let ms = s.get_as(sc.a, "/api/me/sessions").await;
    assert!(ms.json()["available_slots"].as_array().unwrap().iter().any(|x| x["slot_id"] == slot2));
    book(&s, slot2, json!({ "client_id": sc.a })).await.assert_status(201);
}

async fn open_calendar_slots_on(s: &TestServer, trainer: i64, date: &str) -> Vec<Value> {
    let cal = s
        .get_as(trainer, &format!("/api/trainers/{trainer}/calendar"))
        .await
        .json();
    cal.as_array()
        .unwrap()
        .iter()
        .filter(|slot| {
            slot["starts_at"].as_str().unwrap().starts_with(date) && slot["status"] == "open"
        })
        .cloned()
        .collect::<Vec<_>>()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn client_specific_discount_and_cash_etransfer_payments() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let plan = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/plans", sc.trainer),
            json!({ "name": "Monthly", "sessions_per_week": 4, "price_cents": 20000 }),
        )
        .await;
    plan.assert_status(201);
    let plan_id = plan.json()["id"].as_i64().unwrap();
    // Client-specific discount (10% then $25 off) + offline billing method.
    let sub = s
        .post_as(
            sc.trainer,
            "/api/subscriptions",
            json!({
                "plan_id": plan_id,
                "client_id": sc.a,
                "discount_percent": 10.0,
                "discount_cents": 2500,
                "billing_method": "etransfer"
            }),
        )
        .await;
    sub.assert_status(201);
    assert_eq!(sub.json()["final_price_cents"], 15500);
    assert_eq!(sub.json()["billing_method"], "etransfer");
    let sub_id = sub.json()["id"].as_i64().unwrap();

    // Trainer records a manual e-transfer payment; subscription becomes active.
    let paid = s
        .post_as(
            sc.trainer,
            &format!("/api/subscriptions/{sub_id}/manual-payment"),
            json!({ "method": "etransfer", "amount_cents": 15500, "note": "Sent Dec 1" }),
        )
        .await;
    paid.assert_status(200);
    assert_eq!(paid.json()["status"], "active");
    // Client cannot record payments for themselves.
    s.post_as(
        sc.a,
        &format!("/api/subscriptions/{sub_id}/manual-payment"),
        json!({ "method": "cash" }),
    )
    .await
    .assert_status(403);
    s.post_as(
        sc.trainer,
        &format!("/api/subscriptions/{sub_id}/manual-payment"),
        json!({ "method": "bitcoin" }),
    )
    .await
    .assert_status(400);

    let my_billing = s.get_as(sc.a, "/api/me/billing").await.json();
    let payments = my_billing["payments"].as_array().unwrap();
    assert_eq!(payments.len(), 1);
    assert_eq!(payments[0]["method"], "etransfer");
    assert_eq!(payments[0]["amount_cents"], 15500);
    assert_eq!(payments[0]["note"], "Sent Dec 1");
    let trainer_billing = s.get_as(sc.trainer, "/api/me/trainer-billing").await.json();
    assert_eq!(trainer_billing["payments"].as_array().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subscription_cycle_generates_invoices_across_cycles() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let plan = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/plans", sc.trainer),
            json!({ "name": "Weekly", "sessions_per_week": 2, "price_cents": 5000, "billing_interval": "weekly" }),
        )
        .await;
    plan.assert_status(201);
    let plan_id = plan.json()["id"].as_i64().unwrap();
    let sub = s
        .post_as(
            sc.trainer,
            "/api/subscriptions",
            json!({ "plan_id": plan_id, "client_id": sc.a, "billing_method": "cash" }),
        )
        .await;
    sub.assert_status(201);
    let sub_id = sub.json()["id"].as_i64().unwrap();
    assert!(sub.json()["billing_period_start"].is_string());
    assert!(sub.json()["billing_period_end"].is_string());
    let billing = s.get_as(sc.a, "/api/me/billing").await.json();
    let invoices = billing["invoices"].as_array().unwrap();
    assert_eq!(invoices.len(), 1);
    assert_eq!(invoices[0]["kind"], "subscription");
    assert_eq!(invoices[0]["amount_cents"], 5000);
    assert_eq!(invoices[0]["status"], "unpaid");

    // Simulate the cycle rolling over: push the period into the past.
    {
        let conn = rusqlite::Connection::open(&s.db_path).unwrap();
        conn.execute(
            "UPDATE subscriptions SET billing_period_start = '2026-01-01', billing_period_end = '2026-01-08',
                    next_invoice_date = '2026-01-08' WHERE id = ?1",
            [sub_id],
        )
        .unwrap();
        conn.execute("DELETE FROM billing_invoices WHERE subscription_id = ?1", [sub_id])
            .unwrap();
    }
    let billing = s.get_as(sc.a, "/api/me/billing").await.json();
    let invoices = billing["invoices"].as_array().unwrap();
    assert!(!invoices.is_empty());
    let latest = invoices.iter().max_by_key(|i| i["id"].as_i64().unwrap()).unwrap();
    assert_eq!(latest["kind"], "subscription");
    assert_eq!(latest["amount_cents"], 5000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invoice_lists_open_history_detail_and_html_download() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let plan = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/plans", sc.trainer),
            json!({ "name": "Monthly", "sessions_per_week": 2, "price_cents": 10000 }),
        )
        .await;
    plan.assert_status(201);
    let plan_id = plan.json()["id"].as_i64().unwrap();
    let sub = s
        .post_as(
            sc.trainer,
            "/api/subscriptions",
            json!({ "plan_id": plan_id, "client_id": sc.a, "billing_method": "cash" }),
        )
        .await;
    sub.assert_status(201);
    let sub_id = sub.json()["id"].as_i64().unwrap();
    let client_open = s.get_as(sc.a, "/api/me/invoices?status=open&page=1&limit=10").await;
    client_open.assert_status(200);
    let body = client_open.json();
    assert_eq!(body["total"], 1);
    let invoice_id = body["items"][0]["id"].as_i64().unwrap();
    assert_eq!(body["items"][0]["kind"], "subscription");
    assert_eq!(body["items"][0]["status"], "unpaid");
    // History is empty while unpaid.
    let history = s.get_as(sc.a, "/api/me/invoices?status=history").await.json();
    assert_eq!(history["total"], 0);
    // Trainer filtered list + detail + html document.
    let trainer_list = s
        .get_as(sc.trainer, &format!("/api/trainer/invoices?client_id={}&status=open", sc.a))
        .await
        .json();
    assert_eq!(trainer_list["total"], 1);
    let detail = s.get_as(sc.a, &format!("/api/invoices/{invoice_id}")).await;
    detail.assert_status(200);
    assert_eq!(detail.json()["trainer_name"], "Coach");
    assert_eq!(detail.json()["client_name"], "Client a");
    assert_eq!(detail.json()["amount_cents"], 10000);
    let html = s.get_as(sc.a, &format!("/api/invoices/{invoice_id}/html")).await;
    html.assert_status(200);
    assert!(html.body.contains("Amount due"));
    assert!(html.body.contains("INV-"));
    // Other users cannot view the invoice.
    s.get_as(sc.b, &format!("/api/invoices/{invoice_id}")).await.assert_status(403);
    // Paying it moves it to history with paid_at.
    let paid = s
        .post_as(
            sc.trainer,
            &format!("/api/subscriptions/{sub_id}/manual-payment"),
            json!({ "method": "cash", "paid_at": "2026-12-01T09:30" }),
        )
        .await;
    paid.assert_status(200);
    let open_after = s.get_as(sc.a, "/api/me/invoices?status=open").await.json();
    assert_eq!(open_after["total"], 0);
    let history_after = s.get_as(sc.a, "/api/me/invoices?status=history").await.json();
    assert_eq!(history_after["total"], 1);
    assert_eq!(history_after["items"][0]["status"], "paid");
    assert_eq!(history_after["items"][0]["paid_at"], "2026-12-01 09:30:00");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invoice_line_items_tax_settings_inclusive_and_exclusive() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let cookie = s.cookie_for(sc.trainer);
    let tax = request_with_cookie(
        s.addr,
        "PUT",
        "/api/me/tax-settings",
        Some(json!({ "tax_label": "GST", "tax_rate_percent": 5.0, "tax_inclusive": false, "tax_number": "GST-123" })),
        Some(&cookie),
    )
    .await;
    tax.assert_status(200);
    assert_eq!(tax.json()["tax_label"], "GST");
    s.get_as(sc.a, "/api/me/tax-settings").await.assert_status(403);
    let bad_tax = request_with_cookie(
        s.addr,
        "PUT",
        "/api/me/tax-settings",
        Some(json!({ "tax_rate_percent": 150.0 })),
        Some(&cookie),
    )
    .await;
    bad_tax.assert_status(400);

    // Subscription invoice: base 10000, 10% discount -> 9000, 5% tax -> 9450.
    let plan = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/plans", sc.trainer),
            json!({ "name": "Monthly", "sessions_per_week": 2, "price_cents": 10000 }),
        )
        .await;
    plan.assert_status(201);
    let plan_id = plan.json()["id"].as_i64().unwrap();
    let sub = s
        .post_as(
            sc.trainer,
            "/api/subscriptions",
            json!({ "plan_id": plan_id, "client_id": sc.a, "discount_percent": 10.0 }),
        )
        .await;
    sub.assert_status(201);
    let inv_list = s.get_as(sc.a, "/api/me/invoices?status=open").await.json();
    let inv_id = inv_list["items"][0]["id"].as_i64().unwrap();
    assert_eq!(inv_list["items"][0]["subtotal_cents"], 10000);
    assert_eq!(inv_list["items"][0]["discount_cents"], 1000);
    assert_eq!(inv_list["items"][0]["tax_rate_percent"], 5.0);
    assert_eq!(inv_list["items"][0]["tax_cents"], 450);
    assert_eq!(inv_list["items"][0]["tax_label"], "GST");
    assert_eq!(inv_list["items"][0]["amount_cents"], 9450);
    let detail = s.get_as(sc.a, &format!("/api/invoices/{inv_id}")).await.json();
    let lines = detail["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["kind"], "plan");
    assert_eq!(lines[0]["amount_cents"], 10000);
    assert_eq!(lines[1]["kind"], "discount");
    assert_eq!(lines[1]["amount_cents"], -1000);
    assert_eq!(detail["tax_number"], "GST-123");
    let html = s.get_as(sc.a, &format!("/api/invoices/{inv_id}/html")).await;
    assert!(html.body.contains("GST"));
    assert!(html.body.contains("Discount"));

    // Ad-hoc invoice with custom line items: 2 x 1000 = 2000 + 5% tax = 2100.
    let adhoc = s
        .post_as(
            sc.trainer,
            "/api/manual-invoices",
            json!({
                "client_id": sc.a,
                "line_items": [{ "description": "Extra session", "quantity": 2, "unit_amount_cents": 1000 }],
                "due_date": "2027-02-01"
            }),
        )
        .await;
    adhoc.assert_status(200);
    assert_eq!(adhoc.json()["subtotal_cents"], 2000);
    assert_eq!(adhoc.json()["tax_cents"], 100);
    assert_eq!(adhoc.json()["amount_cents"], 2100);
    let adhoc_detail = s
        .get_as(sc.trainer, &format!("/api/invoices/{}", adhoc.json()["id"]))
        .await
        .json();
    assert_eq!(adhoc_detail["line_items"][0]["description"], "Extra session");
    assert_eq!(adhoc_detail["line_items"][0]["quantity"], 2.0);

    // Tax-inclusive: switch to 13% inclusive, 11300 invoice -> tax 1300, total 11300.
    request_with_cookie(
        s.addr,
        "PUT",
        "/api/me/tax-settings",
        Some(json!({ "tax_label": "HST", "tax_rate_percent": 13.0, "tax_inclusive": true })),
        Some(&cookie),
    )
    .await
    .assert_status(200);
    let inclusive = s
        .post_as(
            sc.trainer,
            "/api/manual-invoices",
            json!({ "client_id": sc.a, "amount_cents": 11300 }),
        )
        .await;
    inclusive.assert_status(200);
    assert_eq!(inclusive.json()["tax_cents"], 1300);
    assert_eq!(inclusive.json()["amount_cents"], 11300);
    assert_eq!(inclusive.json()["tax_inclusive"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invoice_business_details_tax_override_and_apply_to_open() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let cookie = s.cookie_for(sc.trainer);

    // Business + tax settings persist and fall back correctly.
    let tax = request_with_cookie(
        s.addr,
        "PUT",
        "/api/me/tax-settings",
        Some(json!({
            "tax_label": "GST",
            "tax_rate_percent": 5.0,
            "tax_inclusive": false,
            "tax_number": "GST-999",
            "business_name": "Iron Coach Fitness",
            "business_email": "billing@ironcoach.test",
            "business_phone": "555-0100",
            "business_address": "123 Gym St\nToronto, ON"
        })),
        Some(&cookie),
    )
    .await;
    tax.assert_status(200);
    let saved = s.get_as(sc.trainer, "/api/me/tax-settings").await.json();
    assert_eq!(saved["business_name"], "Iron Coach Fitness");
    assert_eq!(saved["business_address"], "123 Gym St\nToronto, ON");

    // Standard invoice: 100 x 100.00 + 5% tax = 10500, seller snapshot + full HTML layout.
    let inv1 = s
        .post_as(
            sc.trainer,
            "/api/manual-invoices",
            json!({ "client_id": sc.a, "amount_cents": 10000, "description": "January coaching" }),
        )
        .await;
    inv1.assert_status(200);
    let inv1_id = inv1.json()["id"].as_i64().unwrap();
    assert_eq!(inv1.json()["tax_cents"], 500);
    assert_eq!(inv1.json()["amount_cents"], 10500);
    let detail = s.get_as(sc.a, &format!("/api/invoices/{inv1_id}")).await.json();
    assert_eq!(detail["trainer_name"], "Iron Coach Fitness");
    assert_eq!(detail["trainer_email"], "billing@ironcoach.test");
    assert_eq!(detail["trainer_phone"], "555-0100");
    assert_eq!(detail["trainer_address"], "123 Gym St\nToronto, ON");
    assert!(detail["client_email"].as_str().unwrap().contains('@'));
    let html = s.get_as(sc.a, &format!("/api/invoices/{inv1_id}/html")).await;
    assert!(html.body.contains("Iron Coach Fitness"));
    assert!(html.body.contains("123 Gym St"));
    assert!(html.body.contains("Bill to"));
    assert!(html.body.contains("Invoice number"));
    assert!(html.body.contains("GST (5%, added)"));
    assert!(html.body.contains("Amount due"));
    assert!(html.body.contains("Thank you for your business"));

    // Per-invoice tax override: 13% HST exclusive on 10000 -> 1300 tax, 11300 total.
    let inv2 = s
        .post_as(
            sc.trainer,
            "/api/manual-invoices",
            json!({
                "client_id": sc.a,
                "amount_cents": 10000,
                "tax_rate_percent": 13.0,
                "tax_label": "HST",
                "tax_inclusive": false
            }),
        )
        .await;
    inv2.assert_status(200);
    let inv2_id = inv2.json()["id"].as_i64().unwrap();
    assert_eq!(inv2.json()["tax_rate_percent"], 13.0);
    assert_eq!(inv2.json()["tax_label"], "HST");
    assert_eq!(inv2.json()["tax_cents"], 1300);
    assert_eq!(inv2.json()["amount_cents"], 11300);

    // Explicit 0% override creates a tax-free invoice.
    let inv3 = s
        .post_as(
            sc.trainer,
            "/api/manual-invoices",
            json!({ "client_id": sc.a, "amount_cents": 5000, "tax_rate_percent": 0.0 }),
        )
        .await;
    inv3.assert_status(200);
    let inv3_id = inv3.json()["id"].as_i64().unwrap();
    assert_eq!(inv3.json()["tax_cents"], 0);
    assert_eq!(inv3.json()["amount_cents"], 5000);

    // Paid invoice must not be touched by apply-tax.
    let paid_inv = s
        .post_as(
            sc.trainer,
            "/api/manual-invoices",
            json!({ "client_id": sc.a, "amount_cents": 2000, "tax_rate_percent": 0.0 }),
        )
        .await;
    let paid_id = paid_inv.json()["id"].as_i64().unwrap();
    s.post_as(
        sc.trainer,
        "/api/manual-payments",
        json!({ "client_id": sc.a, "invoice_id": paid_id, "amount_cents": 2000, "method": "cash" }),
    )
    .await
    .assert_status(200);

    // Apply current tax settings (GST 5% exclusive) to open invoices.
    s.post_as(sc.a, "/api/trainer/invoices/apply-tax", json!({}))
        .await
        .assert_status(403);
    let applied = s
        .post_as(sc.trainer, "/api/trainer/invoices/apply-tax", json!({}))
        .await;
    applied.assert_status(200);
    assert_eq!(applied.json()["updated"], 3);
    assert_eq!(applied.json()["tax_cents_added"], 500 + 500 + 250);

    let inv3_detail = s.get_as(sc.trainer, &format!("/api/invoices/{inv3_id}")).await.json();
    assert_eq!(inv3_detail["tax_rate_percent"], 5.0);
    assert_eq!(inv3_detail["tax_label"], "GST");
    assert_eq!(inv3_detail["tax_cents"], 250);
    assert_eq!(inv3_detail["amount_cents"], 5250);
    let inv2_detail = s.get_as(sc.trainer, &format!("/api/invoices/{inv2_id}")).await.json();
    assert_eq!(inv2_detail["tax_rate_percent"], 5.0);
    assert_eq!(inv2_detail["tax_cents"], 500);
    assert_eq!(inv2_detail["amount_cents"], 10500);
    let paid_detail = s.get_as(sc.trainer, &format!("/api/invoices/{paid_id}")).await.json();
    assert_eq!(paid_detail["tax_cents"], 0);
    assert_eq!(paid_detail["amount_cents"], 2000);
    assert_eq!(paid_detail["status"], "paid");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unapplied_credit_auto_applies_to_open_invoices() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;

    // Record a payment with no invoices -> fully unapplied credit.
    let credit = s
        .post_as(
            sc.trainer,
            "/api/manual-payments",
            json!({ "client_id": sc.a, "amount_cents": 30000, "method": "cash", "note": "prepaid" }),
        )
        .await;
    credit.assert_status(200);
    assert_eq!(credit.json()["allocated_cents"], 0);
    assert_eq!(credit.json()["unallocated_cents"], 30000);
    let billing = s.get_as(sc.a, "/api/me/billing").await.json();
    assert_eq!(
        billing["payments"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["invoice_id"].is_null())
            .count(),
        1
    );

    // New invoices consume credit oldest-first: paid, paid, partial, unpaid.
    let inv1 = s
        .post_as(
            sc.trainer,
            "/api/manual-invoices",
            json!({ "client_id": sc.a, "amount_cents": 10000, "due_date": "2027-03-01" }),
        )
        .await;
    inv1.assert_status(200);
    let inv1_id = inv1.json()["id"].as_i64().unwrap();
    assert_eq!(inv1.json()["status"], "paid");
    assert_eq!(inv1.json()["amount_paid_cents"], 10000);
    assert!(inv1.json()["paid_at"].is_string());

    let inv2 = s
        .post_as(
            sc.trainer,
            "/api/manual-invoices",
            json!({ "client_id": sc.a, "amount_cents": 15000, "due_date": "2027-03-02" }),
        )
        .await;
    inv2.assert_status(200);
    let inv2_id = inv2.json()["id"].as_i64().unwrap();
    assert_eq!(inv2.json()["status"], "paid");
    assert_eq!(inv2.json()["amount_paid_cents"], 15000);

    let inv3 = s
        .post_as(
            sc.trainer,
            "/api/manual-invoices",
            json!({ "client_id": sc.a, "amount_cents": 8000, "due_date": "2027-03-03" }),
        )
        .await;
    inv3.assert_status(200);
    let inv3_id = inv3.json()["id"].as_i64().unwrap();
    assert_eq!(inv3.json()["status"], "partial");
    assert_eq!(inv3.json()["amount_paid_cents"], 5000);
    assert!(inv3.json()["paid_at"].is_null());

    let inv4 = s
        .post_as(
            sc.trainer,
            "/api/manual-invoices",
            json!({ "client_id": sc.a, "amount_cents": 4000, "due_date": "2027-03-04" }),
        )
        .await;
    inv4.assert_status(200);
    let inv4_id = inv4.json()["id"].as_i64().unwrap();
    assert_eq!(inv4.json()["status"], "unpaid");
    assert_eq!(inv4.json()["amount_paid_cents"], 0);

    // All credit is now linked to invoices; no unapplied rows remain.
    let billing = s.get_as(sc.a, "/api/me/billing").await.json();
    let payments = billing["payments"].as_array().unwrap();
    assert_eq!(payments.len(), 3);
    assert!(payments.iter().all(|p| !p["invoice_id"].is_null()));
    let linked_total: i64 = payments.iter().map(|p| p["amount_cents"].as_i64().unwrap()).sum();
    assert_eq!(linked_total, 30000);

    // Detail endpoints reflect allocation.
    let d3 = s.get_as(sc.a, &format!("/api/invoices/{inv3_id}")).await.json();
    assert_eq!(d3["amount_paid_cents"], 5000);
    assert_eq!(d3["status"], "partial");
    let d1 = s.get_as(sc.a, &format!("/api/invoices/{inv1_id}")).await.json();
    assert_eq!(d1["status"], "paid");
    let _ = inv2_id;

    // New payment auto-applies to oldest open invoice (inv3 has 3000 remaining).
    let p2 = s
        .post_as(
            sc.trainer,
            "/api/manual-payments",
            json!({ "client_id": sc.a, "amount_cents": 1000, "method": "etransfer" }),
        )
        .await;
    p2.assert_status(200);
    assert_eq!(p2.json()["allocated_cents"], 1000);
    let d3 = s.get_as(sc.a, &format!("/api/invoices/{inv3_id}")).await.json();
    assert_eq!(d3["amount_paid_cents"], 6000);
    assert_eq!(d3["status"], "partial");
    let d4 = s.get_as(sc.a, &format!("/api/invoices/{inv4_id}")).await.json();
    assert_eq!(d4["amount_paid_cents"], 0);

    // Manual apply-credit endpoint: trainers only, per-client/all, no-op when nothing unapplied.
    s.post_as(sc.a, "/api/trainer/credit/apply", json!({}))
        .await
        .assert_status(403);
    s.post_as(sc.b, "/api/trainer/credit/apply", json!({}))
        .await
        .assert_status(403);
    let apply_none = s
        .post_as(sc.trainer, "/api/trainer/credit/apply", json!({ "client_id": sc.a }))
        .await;
    apply_none.assert_status(200);
    assert_eq!(apply_none.json()["allocated_cents"], 0);
    let apply_all = s
        .post_as(sc.trainer, "/api/trainer/credit/apply", json!({}))
        .await;
    apply_all.assert_status(200);
    assert_eq!(apply_all.json()["allocated_cents"], 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manual_invoices_partial_payments_and_receipts_state() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    let inv = s
        .post_as(
            sc.trainer,
            "/api/manual-invoices",
            json!({
                "client_id": sc.a,
                "amount_cents": 200000,
                "description": "December coaching",
                "due_date": "2027-01-15"
            }),
        )
        .await;
    inv.assert_status(200);
    let inv_json = inv.json();
    let inv_id = inv_json["id"].as_i64().unwrap();
    assert_eq!(inv_json["kind"], "manual");
    assert_eq!(inv_json["status"], "unpaid");
    assert_eq!(inv_json["amount_paid_cents"], 0);
    assert!(inv_json["invoice_number"].as_str().unwrap().starts_with("INV-"));

    // Partial e-transfer payment updates invoice to partial.
    let p1 = s
        .post_as(
            sc.trainer,
            "/api/manual-payments",
            json!({ "client_id": sc.a, "amount_cents": 50000, "method": "etransfer", "note": "first transfer" }),
        )
        .await;
    p1.assert_status(200);
    assert_eq!(p1.json()["allocated_cents"], 50000);
    let inv_row = s.get_as(sc.a, "/api/me/billing").await.json();
    let invoice = inv_row["invoices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == inv_id)
        .unwrap();
    assert_eq!(invoice["status"], "partial");
    assert_eq!(invoice["amount_paid_cents"], 50000);

    // Remaining payment against invoice marks paid and clears balance.
    let p2 = s
        .post_as(
            sc.trainer,
            "/api/manual-payments",
            json!({ "client_id": sc.a, "invoice_id": inv_id, "amount_cents": 150000, "method": "cash", "paid_at": "2026-12-01T09:30" }),
        )
        .await;
    p2.assert_status(200);
    assert_eq!(p2.json()["allocated_cents"], 150000);
    assert_eq!(p2.json()["unallocated_cents"], 0);
    let inv_row = s.get_as(sc.a, "/api/me/billing").await.json();
    let invoice = inv_row["invoices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == inv_id)
        .unwrap();
    assert_eq!(invoice["status"], "paid");
    assert_eq!(invoice["amount_paid_cents"], 200000);
    assert_eq!(invoice["paid_at"], "2026-12-01 09:30:00");

    // Payments linked to invoice show up in client and trainer billing.
    assert_eq!(inv_row["payments"].as_array().unwrap().len(), 2);
    assert_eq!(inv_row["payments"][0]["invoice_id"], inv_id);
    assert_eq!(inv_row["payments"][0]["paid_at"], "2026-12-01 09:30:00");
    // Client cannot create invoices or record manual payments.
    s.post_as(sc.a, "/api/manual-invoices", json!({ "client_id": sc.a, "amount_cents": 100 }))
        .await
        .assert_status(403);
    s.post_as(sc.a, "/api/manual-payments", json!({ "client_id": sc.a, "amount_cents": 100, "method": "cash" }))
        .await
        .assert_status(403);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn client_self_booking_requires_active_plan_and_weekly_quota() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    share_calendar(&s, sc.links[0], true).await;
    share_calendar(&s, sc.links[1], true).await;
    let plan = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/plans", sc.trainer),
            json!({ "name": "1x/week", "sessions_per_week": 1, "price_cents": 8000 }),
        )
        .await;
    plan.assert_status(201);
    let plan_id = plan.json()["id"].as_i64().unwrap();
    let slot1 = make_slot(&s, sc.trainer, "2027-02-22T09:00:00", "2027-02-22T10:00:00", Some(2)).await;
    let slot2 = make_slot(&s, sc.trainer, "2027-02-23T09:00:00", "2027-02-23T10:00:00", Some(2)).await;

    // Trainer has active plans -> client without subscription cannot self-book.
    s.post_as(sc.a, &format!("/api/slots/{slot1}/bookings"), json!({ "client_id": sc.a }))
        .await
        .assert_status(400);

    let sub = s
        .post_as(sc.trainer, "/api/subscriptions", json!({ "plan_id": plan_id, "client_id": sc.a }))
        .await;
    sub.assert_status(201);
    let first = s
        .post_as(sc.a, &format!("/api/slots/{slot1}/bookings"), json!({ "client_id": sc.a }))
        .await;
    first.assert_status(201);
    let first_id = first.json()["id"].as_i64().unwrap();
    // Pending requests do not consume the weekly confirmed quota.
    let second = s
        .post_as(sc.a, &format!("/api/slots/{slot2}/bookings"), json!({ "client_id": sc.a }))
        .await;
    second.assert_status(201);
    let second_id = second.json()["id"].as_i64().unwrap();
    // Approving the first request is allowed (1/week now confirmed).
    s.patch_as(
        sc.trainer,
        &format!("/api/bookings/{first_id}"),
        json!({ "action": "approve", "actor_id": sc.trainer }),
    )
    .await
    .assert_status(200);
    // Approval-time quota re-check rejects the second request with a clear message.
    let over_quota = s
        .patch_as(
            sc.trainer,
            &format!("/api/bookings/{second_id}"),
            json!({ "action": "approve", "actor_id": sc.trainer }),
        )
        .await;
    over_quota.assert_status(400);
    assert!(over_quota.body.contains("Weekly session limit reached"), "{}", over_quota.body);
    // Trainer can still book manually.
    let slot3 = make_slot(&s, sc.trainer, "2027-02-24T09:00:00", "2027-02-24T10:00:00", Some(2)).await;
    let manual = book(&s, slot3, json!({ "client_id": sc.a, "booked_by": sc.trainer })).await;
    manual.assert_status(201);
    // Unsubscribed client b is rejected.
    s.post_as(sc.b, &format!("/api/slots/{slot2}/bookings"), json!({ "client_id": sc.b }))
        .await
        .assert_status(400);

    let my_billing = s.get_as(sc.a, "/api/me/billing").await;
    my_billing.assert_status(200);
    assert_eq!(my_billing.json()["subscriptions"].as_array().unwrap().len(), 1);
    let trainer_billing = s.get_as(sc.trainer, "/api/me/trainer-billing").await;
    trainer_billing.assert_status(200);
    assert_eq!(trainer_billing.json()["subscriptions"].as_array().unwrap().len(), 1);
    s.get_as(sc.a, "/api/me/trainer-billing").await.assert_status(403);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trainer_plans_and_connected_stripe_settings() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;

    // Plan supports 1:1/group + group size.
    let plan = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/plans", sc.trainer),
            json!({
                "name": "Small Group 4x",
                "sessions_per_week": 4,
                "price_cents": 12000,
                "billing_interval": "monthly",
                "session_type": "group",
                "group_size": 4
            }),
        )
        .await;
    plan.assert_status(201);
    assert_eq!(plan.json()["session_type"], "group");
    assert_eq!(plan.json()["group_size"], 4);
    let plan_id = plan.json()["id"].as_i64().unwrap();
    s.post_as(
        sc.trainer,
        &format!("/api/trainers/{}/plans", sc.trainer),
        json!({ "name": "Bad", "sessions_per_week": 1, "price_cents": 100, "session_type": "group", "group_size": 0 }),
    )
    .await
    .assert_status(400);
    // Stripe settings: masked response, trainer-only, checkout blocked until connected.
    let initial = s.get_as(sc.trainer, "/api/me/payment-settings").await;
    initial.assert_status(200);
    assert_eq!(initial.json()["configured"], false);
    let sub = s
        .post_as(
            sc.trainer,
            "/api/subscriptions",
            json!({ "plan_id": plan_id, "client_id": sc.a }),
        )
        .await;
    sub.assert_status(201);
    let sub_id = sub.json()["id"].as_i64().unwrap();
    let updated = s
        .patch_as(sc.trainer, &format!("/api/trainer-plans/{plan_id}"), json!({ "active": false }))
        .await;
    updated.assert_status(200);
    assert_eq!(updated.json()["active"], false);
    s.post_as(
        sc.trainer,
        &format!("/api/subscriptions/{sub_id}/checkout"),
        json!({ "success_url": "http://localhost:3000/", "cancel_url": "http://localhost:3000/" }),
    )
    .await
    .assert_status(400);
    s.get_as(sc.a, "/api/me/payment-settings").await.assert_status(403);
    let saved = s
        .patch_as(
            sc.trainer,
            "/api/me/payment-settings",
            json!({
                "stripe_secret_key": "sk_test_123456789",
                "stripe_publishable_key": "pk_test_abc",
                "stripe_webhook_secret": "whsec_test"
            }),
        )
        .await;
    // PUT is the route; PATCH should not be allowed.
    assert_eq!(saved.status, 405);
    let saved = request_with_cookie(
        s.addr,
        "PUT",
        "/api/me/payment-settings",
        Some(json!({
            "stripe_secret_key": "sk_test_123456789",
            "stripe_publishable_key": "pk_test_abc",
            "stripe_webhook_secret": "whsec_test"
        })),
        Some(&s.cookie_for(sc.trainer)),
    )
    .await;
    saved.assert_status(200);
    assert_eq!(saved.json()["configured"], true);
    assert_eq!(saved.json()["publishable_key"], "pk_test_abc");
    assert_eq!(saved.json()["secret_key_last4"], "6789");
    assert!(saved.json().get("stripe_secret_key").is_none());
    let settings = s.get_as(sc.trainer, "/api/me/payment-settings").await;
    settings.assert_status(200);
    assert_eq!(settings.json()["configured"], true);
    assert_eq!(settings.json()["webhook_configured"], true);

    // Webhook requires a valid signature.
    s.post(&format!("/api/payments/stripe/webhook/{}", sc.trainer), json!({ "type": "noop" }))
        .await
        .assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scheduling_times_stored_utc_and_localized_per_user_timezone() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    s.patch_as(sc.trainer, "/api/auth/me", json!({ "timezone": "America/New_York" }))
        .await
        .assert_status(200);
    s.patch_as(sc.a, "/api/auth/me", json!({ "timezone": "Asia/Kolkata" }))
        .await
        .assert_status(200);
    share_calendar(&s, sc.links[0], true).await;

    // Trainer creates 09:00–10:00 New York time on Feb 1 2027 (EST = UTC-5).
    let created = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/slots", sc.trainer),
            json!({ "starts_at": "2027-02-01T09:00:00", "ends_at": "2027-02-01T10:00:00" }),
        )
        .await;
    created.assert_status(201);
    let slot_id = created.json()["id"].as_i64().unwrap();
    assert_eq!(created.json()["starts_at"], "2027-02-01T09:00:00");

    let stored: (String, String) = {
        let conn = rusqlite::Connection::open(&s.db_path).unwrap();
        conn.query_row(
            "SELECT starts_at, ends_at FROM trainer_slots WHERE id = ?1",
            [slot_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };
    assert_eq!(stored.0, "2027-02-01T14:00:00");
    assert_eq!(stored.1, "2027-02-01T15:00:00");

    // Client in Kolkata (UTC+5:30) sees 19:30–20:30 on the same date.
    let ms = s.get_as(sc.a, "/api/me/sessions").await.json();
    let avail = ms["available_slots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["slot_id"] == slot_id)
        .unwrap();
    assert_eq!(avail["starts_at"], "2027-02-01T19:30:00");
    assert_eq!(avail["ends_at"], "2027-02-01T20:30:00");

    // Client requests booking; trainer approves; each sees it in their own timezone.
    let req = s
        .post_as(sc.a, &format!("/api/slots/{slot_id}/bookings"), json!({ "client_id": sc.a }))
        .await;
    req.assert_status(201);
    let booking_id = req.json()["id"].as_i64().unwrap();
    act(&s, booking_id, "approve", sc.trainer).await.assert_status(200);

    let cal = s
        .get_as(sc.trainer, &format!("/api/trainers/{}/calendar", sc.trainer))
        .await
        .json();
    let trainer_slot = cal
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == slot_id)
        .unwrap();
    assert_eq!(trainer_slot["starts_at"], "2027-02-01T09:00:00");

    let client_ms = s.get_as(sc.a, "/api/me/sessions").await.json();
    let booking = client_ms["bookings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["booking_id"] == booking_id)
        .unwrap();
    assert_eq!(booking["starts_at"], "2027-02-01T19:30:00");
    assert_eq!(booking["ends_at"], "2027-02-01T20:30:00");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn past_slots_allowed_for_trainer_records_but_not_client_self_booking() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;
    share_calendar(&s, sc.links[0], true).await;

    // Trainer can create a past slot (e.g. recording a forgotten ad-hoc session).
    s.post_as(
        sc.trainer,
        &format!("/api/trainers/{}/slots", sc.trainer),
        json!({ "starts_at": "2020-01-01T09:00:00", "ends_at": "2020-01-01T10:00:00" }),
    )
    .await
    .assert_status(201);

    let slot = make_slot(&s, sc.trainer, "2027-02-20T09:00:00", "2027-02-20T10:00:00", Some(2)).await;
    {
        let conn = rusqlite::Connection::open(&s.db_path).unwrap();
        conn.execute(
            "UPDATE trainer_slots SET starts_at = '2020-01-01T09:00:00', ends_at = '2020-01-01T10:00:00' WHERE id = ?1",
            [slot],
        )
        .unwrap();
    }
    // Trainer can add a client to a past slot for record/billing consistency.
    book(&s, slot, json!({ "client_id": sc.a, "booked_by": sc.trainer }))
        .await
        .assert_status(201);
    // Client self-booking a past slot is rejected.
    book(&s, slot, json!({ "client_id": sc.a })).await.assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recurring_series_multi_slot_shared_participants() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;

    // Existing client a has 4 weekly sessions from Jan 4, 2027: Tue/Wed/Thu 15:00, Fri 15:30.
    let specs = [(1, "15:00"), (2, "15:00"), (3, "15:00"), (4, "15:30")];
    let mut ids = Vec::new();
    for (dow, start) in specs {
        let r = s
            .post_as(
                sc.trainer,
                &format!("/api/trainers/{}/recurring-series", sc.trainer),
                json!({
                    "day_of_week": dow,
                    "start_time": start,
                    "duration_min": 60,
                    "capacity": 1,
                    "client_ids": [sc.a],
                    "start_date": "2027-01-04",
                    "end_date": "2027-01-31"
                }),
            )
            .await;
        r.assert_status(201);
        ids.push(r.json()["id"].as_i64().unwrap());
    }
    let series = s
        .get_as(sc.trainer, &format!("/api/trainers/{}/recurring-series", sc.trainer))
        .await;
    series.assert_status(200);
    assert_eq!(series.json().as_array().unwrap().len(), 4);

    let ms_a = s.get_as(sc.a, "/api/me/sessions").await.json();
    assert_eq!(ms_a["weekly_schedule"].as_array().unwrap().len(), 4);
    let ms_b = s.get_as(sc.b, "/api/me/sessions").await.json();
    assert_eq!(ms_b["weekly_schedule"].as_array().unwrap().len(), 0);

    let slots_for = |series_id: i64, month: &str| -> Vec<(i64, i64, i64)> {
        let conn = rusqlite::Connection::open(&s.db_path).unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT s.id, s.capacity,
                        (SELECT COUNT(*) FROM slot_bookings b WHERE b.slot_id = s.id AND b.status = 'confirmed')
                 FROM trainer_slots s
                 WHERE s.recurring_series_id = ?1 AND s.status = 'open' AND s.starts_at LIKE ?2
                 ORDER BY s.starts_at",
            )
            .unwrap();
        stmt.query_map((series_id, month), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    for id in &ids {
        let rows = slots_for(*id, "2027-01-%");
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|(_, cap, confirmed)| *cap == 1 && *confirmed == 1));
    }

    // Friend b joins Wednesday and Friday series: spots 2, both participants booked.
    for id in [ids[1], ids[3]] {
        let r = s
            .patch_as(
                sc.trainer,
                &format!("/api/trainers/{}/recurring-series/{id}", sc.trainer),
                json!({
                    "capacity": 2,
                    "client_ids": [sc.a, sc.b],
                    "start_date": "2027-01-04",
                    "end_date": "2027-01-31"
                }),
            )
            .await;
        r.assert_status(200);
        assert_eq!(r.json()["capacity"], 2);
        assert_eq!(r.json()["participants"].as_array().unwrap().len(), 2);
        let rows = slots_for(id, "2027-01-%");
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|(_, cap, confirmed)| *cap == 2 && *confirmed == 2));
    }
    // Tue/Thu stay private 1:1.
    for id in [ids[0], ids[2]] {
        let rows = slots_for(id, "2027-01-%");
        assert!(rows.iter().all(|(_, cap, confirmed)| *cap == 1 && *confirmed == 1));
    }
    let ms_b = s.get_as(sc.b, "/api/me/sessions").await.json();
    assert_eq!(ms_b["weekly_schedule"].as_array().unwrap().len(), 2);

    // The friend only joins specific weeks if the series is narrowed; removing from Friday restores 1:1.
    let r = s
        .patch_as(
            sc.trainer,
            &format!("/api/trainers/{}/recurring-series/{}", sc.trainer, ids[3]),
            json!({
                "capacity": 1,
                "client_ids": [sc.a],
                "start_date": "2027-01-04",
                "end_date": "2027-01-31"
            }),
        )
        .await;
    r.assert_status(200);
    let rows = slots_for(ids[3], "2027-01-%");
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|(_, cap, confirmed)| *cap == 1 && *confirmed == 1));
    let ms_b = s.get_as(sc.b, "/api/me/sessions").await.json();
    assert_eq!(ms_b["weekly_schedule"].as_array().unwrap().len(), 1);

    // Delete series cleans future generated occurrences.
    s.delete_as(
        sc.trainer,
        &format!("/api/trainers/{}/recurring-series/{}", sc.trainer, ids[0]),
    )
    .await
    .assert_status(204);
    assert!(slots_for(ids[0], "2027-01-%").is_empty());
    let ms_a = s.get_as(sc.a, "/api/me/sessions").await.json();
    assert_eq!(ms_a["weekly_schedule"].as_array().unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn slot_spots_can_be_bumped_and_respect_confirmed_count() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;

    let slot = make_slot(&s, sc.trainer, "2027-02-15T09:00:00", "2027-02-15T10:00:00", Some(1)).await;
    trainer_book(&s, slot, sc.trainer, sc.a).await;
    // Full at 1 spot.
    let full = book(&s, slot, json!({ "client_id": sc.b, "booked_by": sc.trainer })).await;
    full.assert_status(409);
    // Bump spots to 2 for a friend joining this occurrence.
    let bumped = s
        .patch_as(
            sc.trainer,
            &format!("/api/trainers/{}/slots/{slot}", sc.trainer),
            json!({ "capacity": 2 }),
        )
        .await;
    bumped.assert_status(200);
    assert_eq!(bumped.json()["capacity"], 2);
    let b2 = book(&s, slot, json!({ "client_id": sc.b, "booked_by": sc.trainer })).await;
    b2.assert_status(201);
    // Cannot reduce below confirmed bookings.
    s.patch_as(
        sc.trainer,
        &format!("/api/trainers/{}/slots/{slot}", sc.trainer),
        json!({ "capacity": 1 }),
    )
    .await
    .assert_status(400);
    s.patch_as(
        sc.a,
        &format!("/api/trainers/{}/slots/{slot}", sc.trainer),
        json!({ "capacity": 3 }),
    )
    .await
    .assert_status(403);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trainer_availability_working_hours_breaks_time_off_and_conflicts() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;

    // Weekly working hours Monday 09:00–13:00, 60-min slots.
    let rule = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/availability", sc.trainer),
            json!({
                "day_of_week": 0,
                "start_time": "09:00",
                "end_time": "13:00",
                "slot_minutes": 60
            }),
        )
        .await;
    rule.assert_status(201);
    let rule_id = rule.json()["id"].as_i64().unwrap();
    s.post_as(
        sc.trainer,
        &format!("/api/trainers/{}/availability", sc.trainer),
        json!({ "day_of_week": 0, "start_time": "13:00", "end_time": "09:00" }),
    )
    .await
    .assert_status(400);
    s.post_as(
        sc.a,
        &format!("/api/trainers/{}/availability", sc.trainer),
        json!({ "day_of_week": 0, "start_time": "09:00", "end_time": "13:00" }),
    )
    .await
    .assert_status(403);
    let rules = s
        .get_as(sc.trainer, &format!("/api/trainers/{}/availability", sc.trainer))
        .await;
    rules.assert_status(200);
    assert_eq!(rules.json().as_array().unwrap().len(), 1);

    // Sync Monday 2027-02-01..Sunday 2027-02-07 -> 09, 10, 11, 12 slots.
    let sync = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/availability/sync", sc.trainer),
            json!({ "from": "2027-02-01", "to": "2027-02-07" }),
        )
        .await;
    sync.assert_status(200);
    assert_eq!(sync.json()["slots_created"], 4);
    assert_eq!(sync.json()["slots_removed"], 0);
    let mon = open_calendar_slots_on(&s, sc.trainer, "2027-02-01").await;
    let times: Vec<String> = mon.iter().map(|x| x["starts_at"].as_str().unwrap()[11..16].to_string()).collect();
    assert_eq!(times, vec!["09:00", "10:00", "11:00", "12:00"]);

    // Manual slot outside working hours survives sync and is allowed.
    let manual = make_slot(&s, sc.trainer, "2027-02-01T18:00:00", "2027-02-01T19:00:00", Some(1)).await;
    let sync2 = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/availability/sync", sc.trainer),
            json!({ "from": "2027-02-01", "to": "2027-02-07" }),
        )
        .await;
    sync2.assert_status(200);
    assert_eq!(sync2.json()["slots_created"], 0);
    assert_eq!(sync2.json()["slots_removed"], 0);
    assert_eq!(open_calendar_slots_on(&s, sc.trainer, "2027-02-01").await.len(), 5);

    // Book the 09:00 slot, then block 12:00–13:00: auto slot removed, booking kept.
    let slot9 = mon.iter().find(|x| x["starts_at"] == "2027-02-01T09:00:00").unwrap()["id"].as_i64().unwrap();
    let slot12 = mon.iter().find(|x| x["starts_at"] == "2027-02-01T12:00:00").unwrap()["id"].as_i64().unwrap();
    let booking09 = trainer_book(&s, slot9, sc.trainer, sc.a).await;
    let off_lunch = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/time-off", sc.trainer),
            json!({ "starts_at": "2027-02-01T12:00", "ends_at": "2027-02-01T13:00", "reason": "Lunch" }),
        )
        .await;
    off_lunch.assert_status(201);
    assert_eq!(off_lunch.json()["conflicts"].as_array().unwrap().len(), 0);
    let after_lunch = open_calendar_slots_on(&s, sc.trainer, "2027-02-01").await;
    assert!(!after_lunch.iter().any(|x| x["id"] == slot12));
    assert!(after_lunch.iter().any(|x| x["id"] == slot9));

    // Blocking 08:00–10:00 reports conflict with the 09:00 booking and keeps it.
    let off_conflict = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/time-off", sc.trainer),
            json!({ "starts_at": "2027-02-01T08:00", "ends_at": "2027-02-01T10:00", "reason": "Busy" }),
        )
        .await;
    off_conflict.assert_status(201);
    let conflicts = off_conflict.json()["conflicts"].as_array().unwrap().clone();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0]["slot_id"], slot9);
    assert_eq!(conflicts[0]["booking_id"], booking09);
    assert_eq!(booking_status(booking09, &s.db_path), "confirmed");
    let off_conflict_id = off_conflict.json()["time_off"]["id"].as_i64().unwrap();
    let off_lunch_id = off_lunch.json()["time_off"]["id"].as_i64().unwrap();

    // cancel_conflicts cancels overlapping bookings immediately.
    let rule2 = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/availability", sc.trainer),
            json!({ "day_of_week": 1, "start_time": "09:00", "end_time": "11:00", "slot_minutes": 60 }),
        )
        .await;
    rule2.assert_status(201);
    let sync3 = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/availability/sync", sc.trainer),
            json!({ "from": "2027-02-02", "to": "2027-02-02" }),
        )
        .await;
    sync3.assert_status(200);
    assert_eq!(sync3.json()["slots_created"], 2);
    let cal_tue = s
        .get_as(sc.trainer, &format!("/api/trainers/{}/calendar", sc.trainer))
        .await
        .json();
    let tue9 = cal_tue
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["starts_at"] == "2027-02-02T09:00:00")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let booking_tue = trainer_book(&s, tue9, sc.trainer, sc.b).await;
    let off_cancel = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/time-off", sc.trainer),
            json!({ "starts_at": "2027-02-02T08:00", "ends_at": "2027-02-02T10:00", "reason": "Vacation", "cancel_conflicts": true }),
        )
        .await;
    off_cancel.assert_status(201);
    assert_eq!(off_cancel.json()["cancelled_conflicts"], 1);
    assert_eq!(off_cancel.json()["conflicts"].as_array().unwrap().len(), 0);
    assert_eq!(booking_status(booking_tue, &s.db_path), "canceled");

    // Removing time off + syncing restores auto slots.
    s.delete_as(sc.trainer, &format!("/api/trainers/{}/time-off/{off_lunch_id}", sc.trainer))
        .await
        .assert_status(204);
    s.delete_as(sc.trainer, &format!("/api/trainers/{}/time-off/{off_conflict_id}", sc.trainer))
        .await
        .assert_status(204);
    let sync4 = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/availability/sync", sc.trainer),
            json!({ "from": "2027-02-01", "to": "2027-02-01" }),
        )
        .await;
    sync4.assert_status(200);
    assert_eq!(sync4.json()["slots_created"], 1);
    let restored = open_calendar_slots_on(&s, sc.trainer, "2027-02-01").await;
    assert!(restored.iter().any(|x| x["starts_at"] == "2027-02-01T12:00:00"));
    assert!(restored.iter().any(|x| x["id"] == manual));

    // Deleting a rule cleans up unbooked auto slots on next sync; deleting time-off idempotent 404.
    s.delete_as(sc.trainer, &format!("/api/trainers/{}/availability/{rule_id}", sc.trainer))
        .await
        .assert_status(204);
    let sync5 = s
        .post_as(
            sc.trainer,
            &format!("/api/trainers/{}/availability/sync", sc.trainer),
            json!({ "from": "2027-02-01", "to": "2027-02-07" }),
        )
        .await;
    sync5.assert_status(200);
    assert_eq!(sync5.json()["slots_removed"], 3);
    s.delete_as(sc.trainer, &format!("/api/trainers/{}/time-off/{off_lunch_id}", sc.trainer))
        .await
        .assert_status(404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trainer_recurring_bookings_list_delete_and_slot_cancel() {
    let s = TestServer::start().await;
    let sc = sched_setup(&s).await;

    // Recurring list is empty then returns created weekly times.
    s.get(&format!("/api/trainers/{}/recurring-bookings", sc.trainer))
        .await
        .assert_status(200);
    let created = s
        .post(
            &format!("/api/trainers/{}/recurring-bookings", sc.trainer),
            json!({ "client_id": sc.a, "day_of_week": 2, "start_time": "18:00", "duration_min": 45 }),
        )
        .await;
    created.assert_status(201);
    let rid = created.json()["id"].as_i64().unwrap();
    let list = s
        .get(&format!("/api/trainers/{}/recurring-bookings", sc.trainer))
        .await
        .json();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], rid);

    s.delete(&format!("/api/trainers/{}/recurring-bookings/{rid}", sc.trainer))
        .await
        .assert_status(204);
    s.delete(&format!("/api/trainers/{}/recurring-bookings/{rid}", sc.trainer))
        .await
        .assert_status(404);
    let list = s
        .get(&format!("/api/trainers/{}/recurring-bookings", sc.trainer))
        .await
        .json();
    assert!(list.as_array().unwrap().is_empty());

    // Canceling a slot cancels its active bookings and hides it from the open calendar dots.
    let slot = make_slot(&s, sc.trainer, "2027-01-08T09:00:00", "2027-01-08T10:00:00", Some(2)).await;
    let booking = trainer_book(&s, slot, sc.trainer, sc.a).await;
    s.delete(&format!("/api/trainers/{}/slots/{slot}", sc.trainer))
        .await
        .assert_status(204);
    let cal = trainer_calendar(&s, sc.trainer).await;
    let v = slot_in(&cal, slot);
    assert_eq!(v["status"], "canceled");
    assert_eq!(v["confirmed_count"], 0);
    assert_eq!(booking_status(booking, &s.db_path), "canceled");
    // Wrong trainer cannot cancel someone else's slot.
    s.delete(&format!("/api/trainers/{}/slots/{slot}", sc.a))
        .await
        .assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn template_progression_suggestions_use_client_history() {
    let s = TestServer::start().await;
    let coach = create_user(&s, "Prog Coach", "progcoach@example.com", "trainer").await;
    let client = create_user(&s, "Prog Client", "progclient@example.com", "client").await;
    let ws = s
        .post_as(coach, "/api/workspaces", json!({ "name": "Prog Studio", "kind": "coaching" }))
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let member_id = s
        .post_as(coach, &format!("/api/workspaces/{ws}/clients"), json!({ "email": "progclient@example.com" }))
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(200);

    let template_id = s
        .post_as(
            coach,
            "/api/templates",
            json!({
                "name": "Progression Base",
                "workspace_id": ws,
                "blocks": [
                    { "exercise_name": "Bench Press", "default_sets": 3, "target_reps": "5-8" }
                ]
            }),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();

    // No history yet.
    let none = s
        .get_as(coach, &format!("/api/templates/{template_id}/progression?client_id={client}"))
        .await;
    none.assert_status(200);
    let rows = none.json();
    assert_eq!(rows[0]["suggested_weight"], Value::Null);

    // Client logs working sets for Bench Press.
    let sid = s
        .post_as(client, "/api/sessions", json!({ "title": "Push", "user_id": client, "session_date": "2026-12-20" }))
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let bid = s
        .post_as(
            client,
            &format!("/api/sessions/{sid}/blocks"),
            json!({ "exercise_name": "Bench Press", "block_type": "strength" }),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    for _ in 0..3 {
        s.post_as(
            client,
            &format!("/api/blocks/{bid}/sets"),
            json!({ "weight": 100.0, "reps": 8, "completed": true }),
        )
        .await
        .assert_status(201);
    }

    let after = s
        .get_as(coach, &format!("/api/templates/{template_id}/progression?client_id={client}"))
        .await
        .json();
    assert_eq!(after[0]["exercise_name"], "Bench Press");
    assert!(after[0]["suggested_weight"].as_str().unwrap().contains("105"));
    assert_eq!(after[0]["suggested_reps"], "5");

    let pct = s
        .get_as(
            coach,
            &format!("/api/templates/{template_id}/progression?client_id={client}&percent_1rm=80"),
        )
        .await
        .json();
    assert!(pct[0]["suggested_weight"].is_string());
    assert!(pct[0]["basis"].as_str().unwrap().contains("80%"));

    // Client cannot read another user's suggestions without coaching access.
    let other = create_user(&s, "Other Client", "otherprog@example.com", "client").await;
    s.get_as(other, &format!("/api/templates/{template_id}/progression?client_id={client}"))
        .await
        .assert_status(403);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn intake_forms_seed_assign_submit_and_review() {
    let s = TestServer::start().await;
    let coach = create_user(&s, "Intake Coach", "icoach@example.com", "trainer").await;
    let client = create_user(&s, "Intake Client", "iclient@example.com", "client").await;
    let ws = s
        .post_as(coach, "/api/workspaces", json!({ "name": "Intake Studio", "kind": "coaching" }))
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let member_id = s
        .post_as(coach, &format!("/api/workspaces/{ws}/clients"), json!({ "email": "iclient@example.com" }))
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(200);

    // Default forms seed on first list (intake, PAR-Q, waiver).
    let forms = s
        .get_as(coach, &format!("/api/intake/forms?workspace_id={ws}"))
        .await
        .json();
    let forms = forms.as_array().unwrap();
    assert_eq!(forms.len(), 3);
    assert!(forms.iter().any(|f| f["kind"] == "parq"));
    assert!(forms.iter().any(|f| f["kind"] == "waiver"));
    assert!(forms.iter().all(|f| !f["questions"].as_array().unwrap().is_empty()));

    // Create a custom form with required + optional questions.
    let created = s
        .post_as(
            coach,
            "/api/intake/forms",
            json!({
                "workspace_id": ws,
                "name": "Kickoff Check-in",
                "kind": "custom",
                "description": "Before week one",
                "questions": [
                    { "label": "Sleep hours", "question_type": "number", "required": true },
                    { "label": "Injuries", "question_type": "textarea", "required": false }
                ]
            }),
        )
        .await;
    created.assert_status(201);
    let form = created.json();
    let form_id = form["id"].as_i64().unwrap();
    assert_eq!(form["questions"].as_array().unwrap().len(), 2);

    // Assign to client.
    let assigned = s
        .post_as(
            coach,
            &format!("/api/intake/forms/{form_id}/assign"),
            json!({ "client_ids": [client], "workspace_id": ws, "due_date": "2027-01-10" }),
        )
        .await;
    assigned.assert_status(200);
    assert_eq!(assigned.json()["assignments_created"], 1);
    // Duplicate active assignment is skipped.
    let dup = s
        .post_as(
            coach,
            &format!("/api/intake/forms/{form_id}/assign"),
            json!({ "client_ids": [client], "workspace_id": ws }),
        )
        .await
        .json();
    assert_eq!(dup["assignments_created"], 0);
    assert_eq!(dup["assignments_skipped"], 1);

    // Client sees it as pending.
    let mine = s.get_as(client, "/api/intake/assignments").await.json();
    assert_eq!(mine.as_array().unwrap().len(), 1);
    let assignment_id = mine[0]["id"].as_i64().unwrap();
    assert_eq!(mine[0]["status"], "pending");

    // Missing required answer -> 400.
    let q_id = form["questions"][0]["id"].as_i64().unwrap();
    s.post_as(client, &format!("/api/intake/assignments/{assignment_id}/submit"), json!({ "answers": [] }))
        .await
        .assert_status(400);

    // Valid submit.
    let submitted = s
        .post_as(
            client,
            &format!("/api/intake/assignments/{assignment_id}/submit"),
            json!({ "answers": [
                { "question_id": q_id, "answer": "7.5" },
                { "question_id": form["questions"][1]["id"], "answer": "None" }
            ] }),
        )
        .await;
    submitted.assert_status(200);
    let submitted = submitted.json();
    assert_eq!(submitted["assignment"]["status"], "submitted");
    assert_eq!(submitted["answers"].as_array().unwrap().len(), 2);

    // Coach sees detail and marks reviewed with note.
    let detail = s
        .get_as(coach, &format!("/api/intake/assignments/{assignment_id}"))
        .await
        .json();
    assert_eq!(detail["assignment"]["client_name"], "Intake Client");
    assert_eq!(detail["answers"][0]["answer"], "7.5");

    let reviewed = s
        .patch_as(
            coach,
            &format!("/api/intake/assignments/{assignment_id}/review"),
            json!({ "coach_note": "Looks good" }),
        )
        .await;
    reviewed.assert_status(200);
    let reviewed = reviewed.json();
    assert_eq!(reviewed["assignment"]["status"], "reviewed");
    assert_eq!(reviewed["assignment"]["coach_note"], "Looks good");

    // Reviewed forms cannot be edited question-wise, and client cannot submit again.
    s.patch_as(
        coach,
        &format!("/api/intake/forms/{form_id}"),
        json!({ "questions": [{ "label": "Changed", "question_type": "text" }] }),
    )
    .await
    .assert_status(400);
    s.post_as(client, &format!("/api/intake/assignments/{assignment_id}/submit"), json!({ "answers": [] }))
        .await
        .assert_status(400);

    // Client can read reviewed detail with coach note.
    let client_detail = s
        .get_as(client, &format!("/api/intake/assignments/{assignment_id}"))
        .await
        .json();
    assert_eq!(client_detail["assignment"]["status"], "reviewed");
    assert_eq!(client_detail["assignment"]["coach_note"], "Looks good");

    // Archive removes from forms list.
    s.delete_as(coach, &format!("/api/intake/forms/{form_id}"))
        .await
        .assert_status(204);
    let forms_after = s
        .get_as(coach, &format!("/api/intake/forms?workspace_id={ws}"))
        .await
        .json();
    assert!(!forms_after
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["id"] == form_id));
}

#[tokio::test]
async fn health_endpoint_reports_ok_without_auth() {
    let s = TestServer::start().await;
    let resp = request_with_cookie(s.addr, "GET", "/api/health", None, None).await;
    resp.assert_status(200);
    let body = resp.json();
    assert_eq!(body["status"], "ok");
    assert_eq!(body["db"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goals_support_ranges_pace_status_and_coach_tolerance() {
    let s = TestServer::start().await;
    let coach = create_user(&s, "Coach", "coach@example.com", "client").await;
    let client = create_user(&s, "Client", "client@example.com", "client").await;
    let ws = s
        .post_as(coach, "/api/workspaces", json!({ "name": "Pace Studio", "kind": "coaching" }))
        .await;
    let ws_id = ws.json()["id"].as_i64().unwrap();
    let inv = s
        .post_as(coach, &format!("/api/workspaces/{ws_id}/clients"), json!({ "email": "client@example.com" }))
        .await;
    let member_id = inv.json()["id"].as_i64().unwrap();
    s.post_as(client, &format!("/api/trainer-clients/{member_id}/accept"), json!({}))
        .await
        .assert_status(200);

    let today = chrono::Local::now().date_naive();
    let start = (today - chrono::Duration::days(10)).format("%Y-%m-%d").to_string();
    let end = (today + chrono::Duration::days(10)).format("%Y-%m-%d").to_string();

    s.post_as(
        client,
        "/api/me/metrics",
        json!({ "recorded_on": today.format("%Y-%m-%d").to_string(), "weight": 180.0, "weight_unit": "lb" }),
    )
    .await
    .assert_status(201);

    // Range goal: start 190, target range 170-175, current 180 => decreasing progress 66.7%.
    let created = s
        .post_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
            json!({
                "title": "Cut to 170-175 lb",
                "metric_type": "body_weight",
                "start_value": 190.0,
                "range_low": 170.0,
                "range_high": 175.0,
                "unit": "lb",
                "start_date": start,
                "target_date": end,
                "tolerance_percent": 10
            }),
        )
        .await;
    created.assert_status(201);
    let goal = created.json();
    let goal_id = goal["id"].as_i64().unwrap();
    assert_eq!(goal["direction"], "decrease");
    assert_eq!(goal["range_low"], 170.0);
    assert_eq!(goal["range_high"], 175.0);
    assert_eq!(goal["tolerance_percent"], 10.0);
    assert_eq!(goal["current_value"], 180.0);
    assert_eq!(goal["progress_percent"], 66.7);
    assert_eq!(goal["remaining"], 5.0);
    assert!(goal["expected_percent"].as_f64().unwrap() > 40.0);
    assert_eq!(goal["pace_status"], "on_pace");

    // Coach can override tolerance per goal.
    let updated = s
        .patch_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/goals/{goal_id}"),
            json!({ "tolerance_percent": 5 }),
        )
        .await;
    updated.assert_status(200);
    assert_eq!(updated.json()["tolerance_percent"], 5.0);
    assert_eq!(updated.json()["pace_status"], "on_pace");

    // Client's own goal list hides coach diagnostics (pace fields null).
    let mine = s.get_as(client, "/api/me/goals").await.json();
    let my_goal = mine.as_array().unwrap().iter().find(|g| g["id"] == goal_id).unwrap();
    assert!(my_goal["pace_status"].is_null());
    assert!(my_goal["expected_percent"].is_null());
    assert!(my_goal["projected_date"].is_null());
    assert_eq!(my_goal["progress_percent"], 66.7);
    assert_eq!(my_goal["range_low"], 170.0);

    // Past deadline + unmet => missed.
    let missed_goal = s
        .post_as(
            coach,
            &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
            json!({
                "title": "Missed target",
                "metric_type": "body_weight",
                "start_value": 190.0,
                "target_value": 160.0,
                "unit": "lb",
                "start_date": (today - chrono::Duration::days(20)).format("%Y-%m-%d").to_string(),
                "target_date": (today - chrono::Duration::days(1)).format("%Y-%m-%d").to_string()
            }),
        )
        .await;
    missed_goal.assert_status(201);
    assert_eq!(missed_goal.json()["pace_status"], "missed");

    // Invalid range rejected.
    s.post_as(
        coach,
        &format!("/api/workspaces/{ws_id}/clients/{client}/goals"),
        json!({
            "title": "Bad range",
            "metric_type": "body_weight",
            "start_value": 190.0,
            "range_low": 175.0,
            "range_high": 170.0,
            "unit": "lb"
        }),
    )
    .await
    .assert_status(400);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dexa_csv_parse_save_list_delete() {
    let s = TestServer::start().await;
    let cookie = s.cookie_for(1);

    // Raw CSV parse (plain text body, not JSON).
    let csv_body = "Date,Weight (lb),Body Fat %,Lean Mass (lb),Fat Mass (lb),VAT (cm2),Bone Density,T-Score\n2026-12-01,180,20.5,143.1,36.9,80,1.2,-0.5\n";
    let mut stream = TcpStream::connect(s.addr).await.expect("connect");
    let req = format!(
        "POST /api/me/dexa/parse?name=hologic.csv HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Type: text/csv\r\nCookie: {cookie}\r\nContent-Length: {}\r\n\r\n{csv_body}",
        s.addr,
        csv_body.len()
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&raw[..split]);
    assert!(head.starts_with("HTTP/1.1 200"), "head: {head}");
    let mut payload = raw[split + 4..].to_vec();
    if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        payload = decode_chunked(&payload);
    }
    let parsed: Value = serde_json::from_slice(&payload).unwrap();
    assert_eq!(parsed["scans"][0]["scan_date"], "2026-12-01");
    assert_eq!(parsed["scans"][0]["weight"], 180.0);
    assert_eq!(parsed["scans"][0]["body_fat_pct"], 20.5);
    assert_eq!(parsed["scans"][0]["lean_mass"], 143.1);
    assert_eq!(parsed["scans"][0]["visceral_fat"], 80.0);
    assert_eq!(parsed["scans"][0]["t_score"], -0.5);
    assert!(parsed["mapped_fields"].as_array().unwrap().iter().any(|f| f == "body_fat_pct"));

    // Save the parsed draft (edited by user) and list it.
    let created = s
        .post(
            "/api/me/dexa/scans",
            json!({ "scans": [{
                "scan_date": "2026-12-01",
                "weight": 180.0,
                "body_fat_pct": 20.5,
                "lean_mass": 143.1,
                "fat_mass": 36.9,
                "visceral_fat": 80.0,
                "visceral_fat_unit": "cm²",
                "bone_density": 1.2,
                "t_score": -0.5,
                "mass_unit": "lb",
                "source": "CSV",
                "raw_filename": "hologic.csv"
            }] }),
        )
        .await;
    created.assert_status(201);
    let scan = created.json();
    let scan_id = scan[0]["id"].as_i64().unwrap();
    assert_eq!(scan[0]["body_fat_pct"], 20.5);

    let listed = s.get("/api/me/dexa/scans").await.json();
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["id"], scan_id);

    // Invalid CSV rejected.
    let bad = s
        .post("/api/me/dexa/scans", json!({ "scans": [{ "scan_date": "2026-12-01" }] }))
        .await;
    bad.assert_status(400);

    // Delete own scan.
    request_with_cookie(s.addr, "DELETE", &format!("/api/me/dexa/scans/{scan_id}"), None, Some(&cookie))
        .await
        .assert_status(204);
    let after = s.get("/api/me/dexa/scans").await.json();
    assert_eq!(after.as_array().unwrap().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn client_self_goals_and_checkin_extras() {
    let s = TestServer::start().await;
    let today = chrono::Local::now().date_naive();
    let end = (today + chrono::Duration::days(30)).format("%Y-%m-%d").to_string();

    // Client creates own goal; can edit and delete.
    let created = s
        .post(
            "/api/me/goals",
            json!({
                "title": "My cut",
                "metric_type": "body_weight",
                "start_value": 180.0,
                "target_value": 170.0,
                "unit": "lb",
                "start_date": today.format("%Y-%m-%d").to_string(),
                "target_date": end
            }),
        )
        .await;
    created.assert_status(201);
    let goal = created.json();
    let goal_id = goal["id"].as_i64().unwrap();
    assert_eq!(goal["title"], "My cut");
    assert!(goal["pace_status"].is_null());
    let updated = s
        .patch(&format!("/api/me/goals/{goal_id}"), json!({ "target_value": 168.0 }))
        .await;
    updated.assert_status(200);
    assert_eq!(updated.json()["target_value"], 168.0);
    s.delete(&format!("/api/me/goals/{goal_id}")).await.assert_status(204);
    let list = s.get("/api/me/goals").await.json();
    assert!(!list.as_array().unwrap().iter().any(|g| g["id"] == goal_id));

    // Session check-in extras: fatigue, work stress, pain + body part.
    let sess = s
        .post(
            "/api/sessions",
            json!({
                "title": "Extra checkin",
                "readiness_fatigue": 2,
                "readiness_work_stress": 4,
                "readiness_pain": 3,
                "pain_location": "Lower back"
            }),
        )
        .await;
    sess.assert_status(201);
    let sid = sess.json()["id"].as_i64().unwrap();
    let detail = s.get(&format!("/api/sessions/{sid}")).await.json();
    assert_eq!(detail["readiness_fatigue"], 2);
    assert_eq!(detail["readiness_work_stress"], 4);
    assert_eq!(detail["readiness_pain"], 3);
    assert_eq!(detail["pain_location"], "Lower back");
    s.patch(&format!("/api/sessions/{sid}"), json!({ "readiness_pain": 0, "pain_location": "" }))
        .await
        .assert_status(200);
    let detail = s.get(&format!("/api/sessions/{sid}")).await.json();
    assert!(detail["readiness_pain"].is_null());
    assert!(detail["pain_location"].is_null());
}
