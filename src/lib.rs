pub mod db;

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    http::{header, HeaderMap, HeaderName, HeaderValue},
    routing::{delete, get, patch, post, put},
    Json, Router,
};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex;
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
struct AppState {
    db: Arc<Mutex<rusqlite::Connection>>,
    rate_limiter: Arc<RateLimiter>,
}

#[derive(Serialize)]
struct SessionSummary {
    id: i64,
    user_id: i64,
    created_by: Option<i64>,
    subscription_id: Option<i64>,
    supervised: bool,
    title: String,
    notes: Option<String>,
    created_at: String,
    session_date: String,
    weight_unit: String,
    readiness_sleep: Option<i64>,
    readiness_energy: Option<i64>,
    readiness_stress: Option<i64>,
    readiness_mood: Option<i64>,
    goal: Option<String>,
    post_rpe: Option<i64>,
    post_feeling: Option<i64>,
    duration_seconds: Option<i64>,
    finished_at: Option<String>,
}

#[derive(Deserialize)]
struct CreateSessionRequest {
    title: String,
    notes: Option<String>,
    user_id: Option<i64>,
    created_by: Option<i64>,
    subscription_id: Option<i64>,
    session_date: Option<String>,
    weight_unit: Option<String>,
    readiness_sleep: Option<i64>,
    readiness_energy: Option<i64>,
    readiness_stress: Option<i64>,
    readiness_mood: Option<i64>,
    goal: Option<String>,
    template_id: Option<i64>,
    copy_from_session_id: Option<i64>,
    assignment_id: Option<i64>,
}

#[derive(Deserialize)]
struct ListSessionsQuery {
    user_id: Option<i64>,
    date: Option<String>,
    month: Option<String>,
    archived: Option<bool>,
}

#[derive(Deserialize)]
struct UpdateSessionRequest {
    title: Option<String>,
    notes: Option<String>,
    session_date: Option<String>,
    weight_unit: Option<String>,
    readiness_sleep: Option<i64>,
    readiness_energy: Option<i64>,
    readiness_stress: Option<i64>,
    readiness_mood: Option<i64>,
    goal: Option<String>,
    post_rpe: Option<i64>,
    post_feeling: Option<i64>,
    duration_seconds: Option<i64>,
    finished_at: Option<String>,
}

#[derive(Deserialize)]
struct CopySessionRequest {
    title: String,
    session_date: String,
    as_fresh: Option<bool>,
}

#[derive(Serialize)]
struct UserResponse {
    id: i64,
    name: String,
    email: String,
    phone: Option<String>,
    role: String,
    created_at: String,
}

#[derive(Deserialize)]
struct CreateUserRequest {
    name: String,
    email: String,
    phone: Option<String>,
    role: String,
}

#[derive(Deserialize)]
struct ListUsersQuery {
    role: Option<String>,
}

#[derive(Deserialize)]
struct CreateTrainerClientRequest {
    trainer_id: i64,
    client_id: i64,
    status: Option<String>,
    calendar_shared: Option<bool>,
}

#[derive(Deserialize)]
struct UpdateTrainerClientRequest {
    status: Option<String>,
    calendar_shared: Option<bool>,
}

#[derive(Serialize)]
struct TrainerClientResponse {
    id: i64,
    trainer_id: i64,
    client_id: i64,
    status: String,
    calendar_shared: bool,
    created_at: String,
}

#[derive(Serialize)]
struct LinkedUserResponse {
    relationship_id: i64,
    status: String,
    id: i64,
    name: String,
    email: String,
    phone: Option<String>,
    role: String,
    calendar_shared: bool,
    created_at: String,
}

#[derive(Deserialize)]
struct CreateBlockRequest {
    exercise_name: Option<String>,
    exercise_id: Option<i64>,
    muscle_group: Option<String>,
    block_type: String,
    notes: Option<String>,
    sort_order: Option<i32>,
    weight_unit: Option<String>,
    superset_group: Option<String>,
}

#[derive(Deserialize)]
struct CreateSetRequest {
    set_number: Option<i32>,
    weight: Option<f64>,
    reps: Option<i32>,
    completed: Option<bool>,
    notes: Option<String>,
    set_type: Option<String>,
}

#[derive(Deserialize)]
struct UpdateSetRequest {
    weight: Option<f64>,
    reps: Option<i32>,
    completed: Option<bool>,
    notes: Option<String>,
    set_number: Option<i32>,
    set_type: Option<String>,
}

#[derive(Serialize)]
struct SessionResponse {
    id: i64,
    user_id: i64,
    created_by: Option<i64>,
    subscription_id: Option<i64>,
    supervised: bool,
    title: String,
    notes: Option<String>,
    created_at: String,
    session_date: String,
    weight_unit: String,
    readiness_sleep: Option<i64>,
    readiness_energy: Option<i64>,
    readiness_stress: Option<i64>,
    readiness_mood: Option<i64>,
    goal: Option<String>,
    post_rpe: Option<i64>,
    post_feeling: Option<i64>,
    duration_seconds: Option<i64>,
    finished_at: Option<String>,
    blocks: Vec<BlockResponse>,
}

#[derive(Serialize)]
struct ExercisePrBest {
    best_weight: Option<f64>,
    best_e1rm: Option<f64>,
    best_volume: Option<f64>,
}

#[derive(Serialize)]
struct BlockResponse {
    id: i64,
    exercise_name: String,
    block_type: String,
    exercise_id: Option<i64>,
    muscle_group: Option<String>,
    weight_unit: String,
    notes: Option<String>,
    superset_group: Option<String>,
    sets: Vec<SetResponse>,
    last_time: Option<LastTimeBlock>,
    pr_best: Option<ExercisePrBest>,
}

/// The most recent earlier time this user did the same exercise.
#[derive(Serialize)]
struct LastTimeBlock {
    session_id: i64,
    session_date: String,
    session_title: String,
    weight_unit: String,
    notes: Option<String>,
    sets: Vec<SetResponse>,
}

/// Finds the latest earlier block for the same user and exercise as 'block_id'.
fn load_last_time(conn: &rusqlite::Connection, block_id: i64) -> rusqlite::Result<Option<LastTimeBlock>> {
    let current = conn
        .query_row(
            "SELECT b.exercise_id, b.exercise_name, s.id, s.user_id,
                    COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10))
             FROM blocks b JOIN sessions s ON s.id = b.session_id
             WHERE b.id = ?1",
            [block_id],
            |row| {
                Ok((
                    row.get::<_, Option<i64>>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((exercise_id, exercise_name, session_id, user_id, session_date)) = current else {
        return Ok(None);
    };

    let prior = conn
        .query_row(
            "SELECT b.id, s.id,
                    COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)),
                    s.title, b.weight_unit, b.notes
             FROM blocks b JOIN sessions s ON s.id = b.session_id
             WHERE s.user_id = ?1
               AND s.archived_at IS NULL
               AND b.archived_at IS NULL
               AND s.id != ?2
               AND (COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) < ?3
                    OR (COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) = ?3 AND s.id < ?2))
               AND ((?4 IS NOT NULL AND b.exercise_id = ?4)
                    OR LOWER(b.exercise_name) = LOWER(?5))
             ORDER BY COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) DESC, s.id DESC, b.id DESC
             LIMIT 1",
            (user_id, session_id, &session_date, exercise_id, &exercise_name),
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    LastTimeBlock {
                        session_id: row.get(1)?,
                        session_date: row.get(2)?,
                        session_title: row.get(3)?,
                        weight_unit: row.get(4)?,
                        notes: row.get(5)?,
                        sets: vec![],
                    },
                ))
            },
        )
        .optional()?;
    let Some((prior_block_id, mut last)) = prior else {
        return Ok(None);
    };

    let mut stmt = conn.prepare(
        "SELECT id, set_number, weight, reps, completed, notes, COALESCE(set_type, 'working'), video_path IS NOT NULL FROM sets WHERE block_id = ?1 ORDER BY set_number ASC, id ASC",
    )?;
    last.sets = stmt
        .query_map([prior_block_id], |row| {
            Ok(SetResponse {
                id: row.get(0)?,
                set_number: row.get(1)?,
                weight: row.get(2)?,
                reps: row.get(3)?,
                completed: row.get::<_, i32>(4)? != 0,
                notes: row.get(5)?,
                set_type: row.get(6)?,
                has_video: row.get::<_, i32>(7)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(last))
}

fn normalize_set_type(raw: Option<String>) -> Result<String, StatusCode> {
    let Some(s) = raw else {
        return Ok("working".to_string());
    };
    let t = s.trim().to_ascii_lowercase();
    match t.as_str() {
        "working" | "warmup" | "drop" | "failure" => Ok(t),
        _ => Err(StatusCode::BAD_REQUEST),
    }
}

fn normalize_superset_group(raw: Option<String>) -> Option<String> {
    raw.and_then(|s| {
        let t = s.trim().to_ascii_uppercase();
        if t.is_empty() {
            None
        } else {
            Some(t.chars().take(4).collect())
        }
    })
}

fn load_pr_best(
    conn: &rusqlite::Connection,
    block_id: i64,
    target_unit: &str,
) -> rusqlite::Result<Option<ExercisePrBest>> {
    let current = conn
        .query_row(
            "SELECT b.exercise_id, b.exercise_name, s.id, s.user_id,
                    COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10))
             FROM blocks b JOIN sessions s ON s.id = b.session_id
             WHERE b.id = ?1",
            [block_id],
            |row| {
                Ok((
                    row.get::<_, Option<i64>>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((exercise_id, exercise_name, session_id, user_id, session_date)) = current else {
        return Ok(None);
    };

    let mut stmt = conn.prepare(
        "SELECT st.weight, st.reps, b.weight_unit
         FROM sets st
         JOIN blocks b ON b.id = st.block_id
         JOIN sessions s ON s.id = b.session_id
         WHERE s.user_id = ?1
           AND s.archived_at IS NULL
           AND b.archived_at IS NULL
           AND s.id != ?2
           AND (COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) < ?3
                OR (COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) = ?3 AND s.id < ?2))
           AND ((?4 IS NOT NULL AND b.exercise_id = ?4)
                OR LOWER(b.exercise_name) = LOWER(?5))
           AND st.completed = 1
           AND COALESCE(st.set_type, 'working') != 'warmup'
           AND st.weight IS NOT NULL AND st.weight > 0
           AND st.reps IS NOT NULL AND st.reps > 0",
    )?;

    let mut best_weight: Option<f64> = None;
    let mut best_e1rm: Option<f64> = None;
    let mut best_volume: Option<f64> = None;

    let rows = stmt.query_map(
        (user_id, session_id, &session_date, exercise_id, &exercise_name),
        |row| {
            Ok((
                row.get::<_, f64>(0)?,
                row.get::<_, i32>(1)?,
                row.get::<_, String>(2)?,
            ))
        },
    )?;

    for r in rows {
        let (raw_w, reps, unit) = r?;
        let w = convert_weight(raw_w, &unit, target_unit);
        let e1rm = round_1(w * (1.0 + (reps as f64) / 30.0));
        let vol = round_1(w * (reps as f64));
        if best_weight.map_or(true, |b| w > b) {
            best_weight = Some(w);
        }
        if best_e1rm.map_or(true, |b| e1rm > b) {
            best_e1rm = Some(e1rm);
        }
        if best_volume.map_or(true, |b| vol > b) {
            best_volume = Some(vol);
        }
    }

    if best_weight.is_none() {
        Ok(None)
    } else {
        Ok(Some(ExercisePrBest {
            best_weight,
            best_e1rm,
            best_volume,
        }))
    }
}

#[derive(Serialize)]
struct SetResponse {
    id: i64,
    set_number: i32,
    weight: Option<f64>,
    reps: Option<i32>,
    completed: bool,
    notes: Option<String>,
    set_type: String,
    has_video: bool,
}

fn load_session(
    conn: &rusqlite::Connection,
    session_id: i64,
) -> rusqlite::Result<Option<SessionResponse>> {
    let session = conn
        .query_row(
            "SELECT id, user_id, created_by, subscription_id, title, notes, created_at, session_date, weight_unit, readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal, post_rpe, post_feeling, duration_seconds, finished_at FROM sessions WHERE id = ?1 AND archived_at IS NULL",
            [session_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, Option<i64>>(9)?,
                    row.get::<_, Option<i64>>(10)?,
                    row.get::<_, Option<i64>>(11)?,
                    row.get::<_, Option<i64>>(12)?,
                    row.get::<_, Option<String>>(13)?,
                    row.get::<_, Option<i64>>(14)?,
                    row.get::<_, Option<i64>>(15)?,
                    row.get::<_, Option<i64>>(16)?,
                    row.get::<_, Option<String>>(17)?,
                ))
            },
        )
        .optional()?;

    let Some((
        id,
        user_id,
        created_by,
        subscription_id,
        title,
        notes,
        created_at,
        session_date,
        weight_unit,
        readiness_sleep,
        readiness_energy,
        readiness_stress,
        readiness_mood,
        goal,
        post_rpe,
        post_feeling,
        duration_seconds,
        finished_at,
    )) = session
    else {
        return Ok(None);
    };

    let mut stmt = conn.prepare(
        "SELECT id, exercise_name, block_type, exercise_id, muscle_group, weight_unit, notes, superset_group FROM blocks WHERE session_id = ?1 AND archived_at IS NULL ORDER BY sort_order",
    )?;

    let blocks = stmt
        .query_map([id], |row| {
            Ok(BlockResponse {
                id: row.get(0)?,
                exercise_name: row.get(1)?,
                block_type: row.get(2)?,
                exercise_id: row.get(3)?,
                muscle_group: row.get(4)?,
                weight_unit: row.get(5)?,
                notes: row.get(6)?,
                superset_group: row.get(7)?,
                sets: vec![],
                last_time: None,
                pr_best: None,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut blocks_with_sets = Vec::new();
    for mut block in blocks {
        block.last_time = load_last_time(conn, block.id)?;
        block.pr_best = load_pr_best(conn, block.id, &block.weight_unit)?;
        let mut set_stmt = conn.prepare(
            "SELECT id, set_number, weight, reps, completed, notes, COALESCE(set_type, 'working'), video_path IS NOT NULL FROM sets WHERE block_id = ?1 ORDER BY set_number",
        )?;

        let sets = set_stmt
            .query_map([block.id], |row| {
                Ok(SetResponse {
                    id: row.get(0)?,
                    set_number: row.get(1)?,
                    weight: row.get(2)?,
                    reps: row.get(3)?,
                    completed: row.get::<_, i32>(4)? != 0,
                    notes: row.get(5)?,
                    set_type: row.get(6)?,
                    has_video: row.get::<_, i32>(7)? != 0,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        block.sets = sets;
        blocks_with_sets.push(block);
    }

    Ok(Some(SessionResponse {
        id,
        user_id,
        created_by,
        subscription_id,
        supervised: subscription_id.is_some(),
        title,
        notes,
        session_date: session_date
            .unwrap_or_else(|| created_at.chars().take(10).collect()),
        created_at,
        weight_unit,
        readiness_sleep,
        readiness_energy,
        readiness_stress,
        readiness_mood,
        goal,
        post_rpe,
        post_feeling,
        duration_seconds,
        finished_at,
        blocks: blocks_with_sets,
    }))
}

fn session_summary_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionSummary> {
    let subscription_id: Option<i64> = row.get(3)?;
    let created_at: String = row.get(6)?;
    let session_date: Option<String> = row.get(7)?;
    Ok(SessionSummary {
        id: row.get(0)?,
        user_id: row.get(1)?,
        created_by: row.get(2)?,
        subscription_id,
        supervised: subscription_id.is_some(),
        title: row.get(4)?,
        notes: row.get(5)?,
        session_date: session_date.unwrap_or_else(|| created_at.chars().take(10).collect()),
        created_at,
        weight_unit: row.get(8)?,
        readiness_sleep: row.get(9)?,
        readiness_energy: row.get(10)?,
        readiness_stress: row.get(11)?,
        readiness_mood: row.get(12)?,
        goal: row.get(13)?,
        post_rpe: row.get(14)?,
        post_feeling: row.get(15)?,
        duration_seconds: row.get(16)?,
        finished_at: row.get(17)?,
    })
}

const GOALS: [&str; 4] = ["full_body", "specific_day", "cardio", "custom"];

fn is_valid_goal(g: &str) -> bool {
    GOALS.contains(&g)
}

fn is_valid_readiness(v: i64) -> bool {
    (1..=5).contains(&v)
}

/// Validates optional readiness scores (1..=5) and goal.
fn validate_readiness_and_goal(
    scores: [Option<i64>; 4],
    goal: Option<&str>,
) -> Result<(), StatusCode> {
    if scores.iter().flatten().any(|v| !is_valid_readiness(*v)) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(g) = goal {
        if !is_valid_goal(g) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    Ok(())
}

/// True for "YYYY-MM-DD" with a real calendar date.
fn is_valid_date(s: &str) -> bool {
    parse_date(s).is_some()
}

/// True for "YYYY-MM".
fn is_valid_month(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 7 || b[4] != b'-' {
        return false;
    }
    if !b[..4].iter().all(u8::is_ascii_digit) || !b[5..].iter().all(u8::is_ascii_digit) {
        return false;
    }
    matches!(s[5..].parse::<u32>(), Ok(m) if (1..=12).contains(&m))
}

fn is_valid_weight_unit(s: &str) -> bool {
    s == "lb" || s == "kg"
}

const MUSCLE_GROUPS: [&str; 8] = [
    "chest",
    "back",
    "legs",
    "shoulders",
    "biceps",
    "triceps",
    "core",
    "conditioning",
];

fn is_valid_muscle_group(s: &str) -> bool {
    MUSCLE_GROUPS.contains(&s)
}

async fn list_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(mut query): Query<ListSessionsQuery>,
) -> Result<Json<Vec<SessionSummary>>, StatusCode> {
    if let Some(date) = query.date.as_deref() {
        if !is_valid_date(date) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(month) = query.month.as_deref() {
        if !is_valid_month(month) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }

    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    // Clients can only list their own sessions; trainers default to their own
    // and can filter only to active clients.
    if query.user_id.is_none() || authed.role == "client" {
        query.user_id = Some(authed.id);
    } else if let Some(target) = query.user_id {
        if !can_access_user(&conn, target, &authed)? {
            return Ok(Json(vec![]));
        }
    }

    // Optional filters combine with AND: user_id, exact day, calendar month.
    let mut stmt = conn
        .prepare(
            "SELECT id, user_id, created_by, subscription_id, title, notes, created_at, session_date, weight_unit, readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal, post_rpe, post_feeling, duration_seconds, finished_at FROM sessions
             WHERE (?1 IS NULL OR user_id = ?1)
               AND (?2 IS NULL OR session_date = ?2)
               AND (?3 IS NULL OR substr(session_date, 1, 7) = ?3)
               AND ((?4 = 1 AND archived_at IS NOT NULL) OR (?4 = 0 AND archived_at IS NULL))
             ORDER BY CASE WHEN ?4 = 1 THEN archived_at END DESC, id DESC",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let sessions = stmt
        .query_map(
            (
                query.user_id,
                query.date.as_deref(),
                query.month.as_deref(),
                query.archived.unwrap_or(false),
            ),
            session_summary_from_row,
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(sessions))
}

fn user_exists(conn: &rusqlite::Connection, user_id: i64) -> Result<bool, StatusCode> {
    conn.query_row("SELECT 1 FROM users WHERE id = ?1", [user_id], |_| Ok(()))
        .optional()
        .map(|found| found.is_some())
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn create_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut payload): Json<CreateSessionRequest>,
) -> Result<(StatusCode, Json<SessionSummary>), StatusCode> {
    let session_date = match payload.session_date.as_deref().map(str::trim) {
        Some(d) if !is_valid_date(d) => return Err(StatusCode::BAD_REQUEST),
        Some(d) => Some(d.to_string()),
        None => None,
    };
    let weight_unit = payload.weight_unit.as_deref().unwrap_or("lb");
    if !is_valid_weight_unit(weight_unit) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let goal = payload.goal.as_deref().map(str::trim);
    validate_readiness_and_goal(
        [
            payload.readiness_sleep,
            payload.readiness_energy,
            payload.readiness_stress,
            payload.readiness_mood,
        ],
        goal,
    )?;
    if payload.template_id.is_some() && payload.copy_from_session_id.is_some() {
        return Err(StatusCode::BAD_REQUEST);
    }

    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    match payload.user_id {
        None => payload.user_id = Some(authed.id),
        Some(other) if !can_access_user(&conn, other, &authed)? => {
            return Err(StatusCode::FORBIDDEN);
        }
        Some(_) => {}
    }

    // Owner: explicit user_id, otherwise the first (default solo) user.
    let user_id = match payload.user_id {
        Some(user_id) => {
            if !user_exists(&conn, user_id)? {
                return Err(StatusCode::NOT_FOUND);
            }
            user_id
        }
        None => conn
            .query_row("SELECT id FROM users ORDER BY id LIMIT 1", [], |row| {
                row.get::<_, i64>(0)
            })
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .ok_or(StatusCode::NOT_FOUND)?,
    };

    // Author: defaults to the owner (solo client logging their own workout).
    let created_by = match payload.created_by {
        Some(created_by) if created_by != user_id => {
            if !user_exists(&conn, created_by)? {
                return Err(StatusCode::NOT_FOUND);
            }
            let active_link: Option<()> = conn
                .query_row(
                    "SELECT 1 FROM trainer_clients WHERE trainer_id = ?1 AND client_id = ?2 AND status = 'active'",
                    (created_by, user_id),
                    |_| Ok(()),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if active_link.is_none() {
                return Err(StatusCode::FORBIDDEN);
            }
            created_by
        }
        _ => user_id,
    };

    // Optional supervised session under a coaching subscription.
    if let Some(sub_id) = payload.subscription_id {
        let sub: Option<(i64, i64, String)> = conn
            .query_row(
                "SELECT trainer_id, client_id, status FROM subscriptions WHERE id = ?1",
                [sub_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let Some((sub_trainer_id, sub_client_id, sub_status)) = sub else {
            return Err(StatusCode::NOT_FOUND);
        };
        if sub_status != "active" {
            return Err(StatusCode::FORBIDDEN);
        }
        if sub_client_id != user_id {
            return Err(StatusCode::FORBIDDEN);
        }
        if created_by != user_id && sub_trainer_id != created_by {
            return Err(StatusCode::FORBIDDEN);
        }
    }

    let tx = conn
        .transaction()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Check the plan source exists and is accessible before creating anything.
    if let Some(template_id) = payload.template_id {
        let found: Option<i64> = tx
            .query_row(
                "SELECT t.id FROM workout_templates t
                 WHERE t.id = ?1 AND t.archived_at IS NULL
                   AND (t.is_builtin = 1 OR t.user_id = ?2
                        OR EXISTS (SELECT 1 FROM trainer_clients tc
                                   WHERE tc.trainer_id = t.user_id AND tc.client_id = ?2 AND tc.status = 'active'))",
                (template_id, user_id),
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if found.is_none() {
            return Err(StatusCode::NOT_FOUND);
        }
    }
    if let Some(source_id) = payload.copy_from_session_id {
        let found: Option<i64> = tx
            .query_row("SELECT id FROM sessions WHERE id = ?1 AND archived_at IS NULL", [source_id], |r| r.get(0))
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if found.is_none() {
            return Err(StatusCode::NOT_FOUND);
        }
        require_session_access(&tx, source_id, &authed)?;
    }
    if let Some(assignment_id) = payload.assignment_id {
        let found: Option<i64> = tx
            .query_row(
                "SELECT a.id FROM workout_assignments a
                 JOIN trainer_clients tc ON tc.trainer_id = a.trainer_id AND tc.client_id = a.client_id AND tc.status = 'active'
                 WHERE a.id = ?1 AND a.client_id = ?2 AND a.archived_at IS NULL",
                (assignment_id, user_id),
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if found.is_none() {
            return Err(StatusCode::NOT_FOUND);
        }
    }

    match &session_date {
        Some(d) => tx.execute(
            "INSERT INTO sessions (user_id, created_by, subscription_id, title, notes, session_date, weight_unit) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (user_id, created_by, payload.subscription_id, &payload.title, &payload.notes, d, weight_unit),
        ),
        // Default: today's date (UTC, same clock SQLite uses for created_at).
        None => tx.execute(
            "INSERT INTO sessions (user_id, created_by, subscription_id, title, notes, session_date, weight_unit) VALUES (?1, ?2, ?3, ?4, ?5, date('now'), ?6)",
            (user_id, created_by, payload.subscription_id, &payload.title, &payload.notes, weight_unit),
        ),
    }
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let session_id = tx.last_insert_rowid();

    tx.execute(
        "UPDATE sessions SET readiness_sleep = ?1, readiness_energy = ?2, readiness_stress = ?3, readiness_mood = ?4, goal = ?5 WHERE id = ?6",
        (
            payload.readiness_sleep,
            payload.readiness_energy,
            payload.readiness_stress,
            payload.readiness_mood,
            goal,
            session_id,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if let Some(template_id) = payload.template_id {
        copy_template_into_session(&tx, template_id, session_id, weight_unit)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(source_id) = payload.copy_from_session_id {
        copy_session_blocks(&tx, source_id, session_id)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(assignment_id) = payload.assignment_id {
        tx.execute(
            "UPDATE workout_assignments SET completed_session_id = ?1, completed_at = datetime('now') WHERE id = ?2",
            (session_id, assignment_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    let created = tx
        .query_row(
            "SELECT id, user_id, created_by, subscription_id, title, notes, created_at, session_date, weight_unit, readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal, post_rpe, post_feeling, duration_seconds, finished_at FROM sessions WHERE id = ?1",
            [session_id],
            session_summary_from_row,
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((StatusCode::CREATED, Json(created)))
}

/// A block to pre-create in a new session, with 'count' empty sets.
struct PlannedSessionBlock<'a> {
    exercise_name: &'a str,
    block_type: &'a str,
    exercise_id: Option<i64>,
    muscle_group: Option<&'a str>,
    weight_unit: &'a str,
    sort_order: i64,
    count: i64,
}

/// Adds a block with 'count' empty sets (weight/reps NULL, not completed).
fn add_planned_block(
    tx: &rusqlite::Transaction<'_>,
    session_id: i64,
    planned: &PlannedSessionBlock<'_>,
) -> rusqlite::Result<()> {
    let PlannedSessionBlock {
        exercise_name,
        block_type,
        exercise_id,
        muscle_group,
        weight_unit,
        sort_order,
        count,
    } = *planned;
    tx.execute(
        "INSERT INTO blocks (session_id, exercise_name, block_type, sort_order, exercise_id, muscle_group, weight_unit) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            session_id,
            exercise_name,
            block_type,
            sort_order,
            exercise_id,
            muscle_group,
            weight_unit,
        ),
    )?;
    let block_id = tx.last_insert_rowid();
    for set_number in 1..=count.max(0) {
        tx.execute(
            "INSERT INTO sets (block_id, set_number, completed) VALUES (?1, ?2, 0)",
            (block_id, set_number),
        )?;
    }
    Ok(())
}

/// Pre-populates a new session from a template's blocks and default set counts.
fn copy_template_into_session(
    tx: &rusqlite::Transaction<'_>,
    template_id: i64,
    session_id: i64,
    weight_unit: &str,
) -> rusqlite::Result<()> {
    type TemplateBlockRow = (String, Option<i64>, Option<String>, String, i64, i64);
    let blocks: Vec<TemplateBlockRow> = {
        let mut stmt = tx.prepare(
            "SELECT exercise_name, exercise_id, muscle_group, block_type, default_sets, sort_order
             FROM template_blocks WHERE template_id = ?1 ORDER BY sort_order, id",
        )?;
        let rows = stmt
            .query_map([template_id], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for (index, (name, exercise_id, muscle, block_type, default_sets, _)) in blocks.iter().enumerate() {
        add_planned_block(
            tx,
            session_id,
            &PlannedSessionBlock {
                exercise_name: name,
                block_type,
                exercise_id: *exercise_id,
                muscle_group: muscle.as_deref(),
                weight_unit,
                sort_order: (index + 1) as i64,
                count: *default_sets,
            },
        )?;
    }
    Ok(())
}

/// Clones a past session's blocks into a new session with the same number of empty sets.
fn copy_session_blocks(
    tx: &rusqlite::Transaction<'_>,
    source_id: i64,
    session_id: i64,
) -> rusqlite::Result<()> {
    type SourceBlockRow = (i64, String, String, Option<i64>, Option<String>, String);
    let blocks: Vec<SourceBlockRow> = {
        let mut stmt = tx.prepare(
            "SELECT id, exercise_name, block_type, exercise_id, muscle_group, weight_unit
             FROM blocks WHERE session_id = ?1 AND archived_at IS NULL ORDER BY sort_order, id",
        )?;
        let rows = stmt
            .query_map([source_id], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for (index, (block_id, name, block_type, exercise_id, muscle, unit)) in blocks.iter().enumerate() {
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM sets WHERE block_id = ?1",
            [block_id],
            |row| row.get(0),
        )?;
        add_planned_block(
            tx,
            session_id,
            &PlannedSessionBlock {
                exercise_name: name,
                block_type,
                exercise_id: *exercise_id,
                muscle_group: muscle.as_deref(),
                weight_unit: unit,
                sort_order: (index + 1) as i64,
                count,
            },
        )?;
    }
    Ok(())
}

/// Soft-archives a session (sets archived_at). Blocks and sets stay in the DB.
/// 204 on success, 404 if missing or already archived.
async fn delete_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;
    let rows_affected = conn
        .execute(
            "UPDATE sessions SET archived_at = datetime('now') WHERE id = ?1 AND archived_at IS NULL",
            [session_id],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if rows_affected == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Restores an archived session. 200 + summary, 404 if missing or not archived.
async fn restore_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
) -> Result<Json<SessionSummary>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;
    let rows_affected = conn
        .execute(
            "UPDATE sessions SET archived_at = NULL WHERE id = ?1 AND archived_at IS NOT NULL",
            [session_id],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if rows_affected == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    let restored = conn
        .query_row(
            "SELECT id, user_id, created_by, subscription_id, title, notes, created_at, session_date, weight_unit, readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal, post_rpe, post_feeling, duration_seconds, finished_at FROM sessions WHERE id = ?1",
            [session_id],
            session_summary_from_row,
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(restored))
}

/// Hard-resets a session: clears all logged set values, checkmarks, notes,
/// check-in readiness/goal, and post-workout checkout, while keeping the exercise blocks & set rows.
async fn reset_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
) -> Result<Json<SessionResponse>, StatusCode> {
    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;

    let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows_affected = tx
        .execute(
            "UPDATE sessions
             SET notes = NULL,
                 readiness_sleep = NULL,
                 readiness_energy = NULL,
                 readiness_stress = NULL,
                 readiness_mood = NULL,
                 goal = NULL,
                 post_rpe = NULL,
                 post_feeling = NULL,
                 duration_seconds = NULL,
                 finished_at = NULL
             WHERE id = ?1 AND archived_at IS NULL",
            [session_id],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if rows_affected == 0 {
        return Err(StatusCode::NOT_FOUND);
    }

    tx.execute(
        "UPDATE blocks SET notes = NULL WHERE session_id = ?1 AND archived_at IS NULL",
        [session_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    tx.execute(
        "UPDATE sets
         SET weight = NULL,
             reps = NULL,
             duration_sec = NULL,
             distance_m = NULL,
             calories = NULL,
             completed = 0,
             notes = NULL,
             set_type = 'working'
         WHERE block_id IN (SELECT id FROM blocks WHERE session_id = ?1 AND archived_at IS NULL)",
        [session_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let detail = load_session(&tx, session_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(detail))
}

/// Duplicates a session (blocks, sets, notes, and survey fields) into a new
/// session. `as_fresh` clears logged values/notes/check-in/finish fields while
/// keeping the exercise blocks and empty set rows.
async fn copy_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
    Json(payload): Json<CopySessionRequest>,
) -> Result<(StatusCode, Json<SessionResponse>), StatusCode> {
    let title = payload.title.trim();
    if title.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let session_date = payload.session_date.trim();
    if !is_valid_date(session_date) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let as_fresh = payload.as_fresh.unwrap_or(false);

    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;

    let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    type SourceSessionRow = (
        i64,
        i64,
        Option<i64>,
        Option<String>,
        String,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
    );
    let source: Option<SourceSessionRow> = tx
        .query_row(
            "SELECT user_id, created_by, subscription_id, notes, weight_unit,
                    readiness_sleep, readiness_energy, readiness_stress, readiness_mood,
                    goal, post_rpe, post_feeling, duration_seconds, finished_at
             FROM sessions WHERE id = ?1 AND archived_at IS NULL",
            [session_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    row.get(10)?,
                    row.get(11)?,
                    row.get(12)?,
                    row.get(13)?,
                ))
            },
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((
        user_id,
        created_by,
        subscription_id,
        notes,
        weight_unit,
        sleep,
        energy,
        stress,
        mood,
        goal,
        post_rpe,
        post_feeling,
        duration_seconds,
        finished_at,
    )) = source
    else {
        return Err(StatusCode::NOT_FOUND);
    };

    let (notes, sleep, energy, stress, mood, goal, post_rpe, post_feeling, duration_seconds, finished_at) =
        if as_fresh {
            (None, None, None, None, None, None, None, None, None, None)
        } else {
            (
                notes,
                sleep,
                energy,
                stress,
                mood,
                goal,
                post_rpe,
                post_feeling,
                duration_seconds,
                finished_at,
            )
        };

    tx.execute(
        "INSERT INTO sessions (user_id, created_by, subscription_id, title, notes, session_date, weight_unit,
             readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal,
             post_rpe, post_feeling, duration_seconds, finished_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        (
            user_id,
            created_by,
            subscription_id,
            title,
            &notes,
            session_date,
            &weight_unit,
            sleep,
            energy,
            stress,
            mood,
            &goal,
            post_rpe,
            post_feeling,
            duration_seconds,
            &finished_at,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let new_session_id = tx.last_insert_rowid();

    type SourceBlockRow = (
        i64,
        String,
        String,
        Option<String>,
        i64,
        Option<i64>,
        Option<String>,
        String,
        Option<String>,
    );
    let blocks: Vec<SourceBlockRow> = {
        let mut stmt = tx
            .prepare(
                "SELECT id, exercise_name, block_type, notes, sort_order, exercise_id, muscle_group, weight_unit, superset_group
                 FROM blocks WHERE session_id = ?1 AND archived_at IS NULL ORDER BY sort_order, id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([session_id], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };

    for (
        source_block_id,
        exercise_name,
        block_type,
        block_notes,
        sort_order,
        exercise_id,
        muscle_group,
        unit,
        superset_group,
    ) in blocks
    {
        tx.execute(
            "INSERT INTO blocks (session_id, exercise_name, block_type, notes, sort_order, exercise_id, muscle_group, weight_unit, superset_group)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            (
                new_session_id,
                &exercise_name,
                &block_type,
                if as_fresh { None } else { block_notes.as_ref() },
                sort_order,
                exercise_id,
                muscle_group.as_ref(),
                &unit,
                superset_group.as_ref(),
            ),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let new_block_id = tx.last_insert_rowid();

        type SourceSetRow = (
            i64,
            Option<f64>,
            Option<i64>,
            Option<i64>,
            Option<f64>,
            Option<i64>,
            i64,
            Option<String>,
            String,
        );
        let sets: Vec<SourceSetRow> = {
            let mut stmt = tx
                .prepare(
                    "SELECT set_number, weight, reps, duration_sec, distance_m, calories, completed, notes, COALESCE(set_type, 'working')
                     FROM sets WHERE block_id = ?1 ORDER BY set_number, id",
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let rows = stmt
                .query_map([source_block_id], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                        row.get(8)?,
                    ))
                })
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            rows
        };

        for (
            set_number,
            weight,
            reps,
            duration_sec,
            distance_m,
            calories,
            completed,
            set_notes,
            set_type,
        ) in sets
        {
            let (weight, reps, duration_sec, distance_m, calories, completed, set_notes, set_type) =
                if as_fresh {
                    (None, None, None, None, None, 0, None, "working".to_string())
                } else {
                    (
                        weight,
                        reps,
                        duration_sec,
                        distance_m,
                        calories,
                        completed,
                        set_notes,
                        set_type,
                    )
                };
            tx.execute(
                "INSERT INTO sets (block_id, set_number, weight, reps, duration_sec, distance_m, calories, completed, notes, set_type)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                (
                    new_block_id,
                    set_number,
                    weight,
                    reps,
                    duration_sec,
                    distance_m,
                    calories,
                    completed,
                    set_notes.as_ref(),
                    &set_type,
                ),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
    }

    let detail = load_session(&tx, new_session_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(detail)))
}

// ---------------------------------------------------------------------------
// Users & trainer-client relationships
// ---------------------------------------------------------------------------

/// True if the rusqlite error is a SQLite constraint violation (e.g. UNIQUE).
fn is_constraint_violation(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::SqliteFailure(e, _)
            if e.code == rusqlite::ErrorCode::ConstraintViolation
    )
}

fn user_role(conn: &rusqlite::Connection, user_id: i64) -> Result<Option<String>, StatusCode> {
    conn.query_row("SELECT role FROM users WHERE id = ?1", [user_id], |row| {
        row.get::<_, String>(0)
    })
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn create_user(
    State(state): State<AppState>,
    Json(payload): Json<CreateUserRequest>,
) -> Result<(StatusCode, Json<UserResponse>), StatusCode> {
    let name = payload.name.trim();
    let email = payload.email.trim();
    // Optional phone: trimmed; omitted, null, or blank is stored as NULL.
    let phone = payload
        .phone
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty());

    if name.is_empty() || email.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    if payload.role != "client" && payload.role != "trainer" {
        return Err(StatusCode::BAD_REQUEST);
    }

    let conn = state.db.lock().await;

    if let Err(err) = conn.execute(
        "INSERT INTO users (name, email, phone, role) VALUES (?1, ?2, ?3, ?4)",
        (name, email, phone, &payload.role),
    ) {
        return Err(if is_constraint_violation(&err) {
            StatusCode::CONFLICT
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        });
    }

    let user_id = conn.last_insert_rowid();

    let created = conn
        .query_row(
            "SELECT id, name, email, phone, role, created_at FROM users WHERE id = ?1",
            [user_id],
            |row| {
                Ok(UserResponse {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    email: row.get(2)?,
                    phone: row.get(3)?,
                    role: row.get(4)?,
                    created_at: row.get(5)?,
                })
            },
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((StatusCode::CREATED, Json(created)))
}

async fn list_users(
    State(state): State<AppState>,
    Query(query): Query<ListUsersQuery>,
) -> Result<Json<Vec<UserResponse>>, StatusCode> {
    if let Some(role) = query.role.as_deref() {
        if role != "client" && role != "trainer" {
            return Err(StatusCode::BAD_REQUEST);
        }
    }

    let conn = state.db.lock().await;

    let map_user = |row: &rusqlite::Row<'_>| -> rusqlite::Result<UserResponse> {
        Ok(UserResponse {
            id: row.get(0)?,
            name: row.get(1)?,
            email: row.get(2)?,
            phone: row.get(3)?,
            role: row.get(4)?,
            created_at: row.get(5)?,
        })
    };

    let users = match query.role.as_deref() {
        Some(role) => {
            let mut stmt = conn
                .prepare(
                    "SELECT id, name, email, phone, role, created_at FROM users WHERE role = ?1 ORDER BY id",
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let rows = stmt
                .query_map([role], map_user)
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            rows
        }
        None => {
            let mut stmt = conn
                .prepare("SELECT id, name, email, phone, role, created_at FROM users ORDER BY id")
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let rows = stmt
                .query_map([], map_user)
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            rows
        }
    };

    Ok(Json(users))
}

async fn create_trainer_client(
    State(state): State<AppState>,
    Json(payload): Json<CreateTrainerClientRequest>,
) -> Result<(StatusCode, Json<TrainerClientResponse>), StatusCode> {
    let status = payload.status.as_deref().unwrap_or("active");
    if status != "pending" && status != "active" && status != "ended" {
        return Err(StatusCode::BAD_REQUEST);
    }
    if payload.trainer_id == payload.client_id {
        return Err(StatusCode::BAD_REQUEST);
    }
    let calendar_shared = payload.calendar_shared.unwrap_or(false);

    let conn = state.db.lock().await;

    let Some(trainer_role) = user_role(&conn, payload.trainer_id)? else {
        return Err(StatusCode::NOT_FOUND);
    };
    if user_role(&conn, payload.client_id)?.is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    if trainer_role != "trainer" {
        return Err(StatusCode::BAD_REQUEST);
    }

    if let Err(err) = conn.execute(
        "INSERT INTO trainer_clients (trainer_id, client_id, status, calendar_shared) VALUES (?1, ?2, ?3, ?4)",
        (payload.trainer_id, payload.client_id, status, if calendar_shared { 1 } else { 0 }),
    ) {
        return Err(if is_constraint_violation(&err) {
            StatusCode::CONFLICT
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        });
    }

    let link_id = conn.last_insert_rowid();

    let created = load_trainer_client(&conn, link_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((StatusCode::CREATED, Json(created)))
}

fn load_trainer_client(
    conn: &rusqlite::Connection,
    link_id: i64,
) -> Result<Option<TrainerClientResponse>, StatusCode> {
    conn.query_row(
        "SELECT id, trainer_id, client_id, status, calendar_shared, created_at FROM trainer_clients WHERE id = ?1",
        [link_id],
        |row| {
            Ok(TrainerClientResponse {
                id: row.get(0)?,
                trainer_id: row.get(1)?,
                client_id: row.get(2)?,
                status: row.get(3)?,
                calendar_shared: row.get::<_, i64>(4)? != 0,
                created_at: row.get(5)?,
            })
        },
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn update_trainer_client(
    State(state): State<AppState>,
    Path(link_id): Path<i64>,
    Json(payload): Json<UpdateTrainerClientRequest>,
) -> Result<Json<TrainerClientResponse>, StatusCode> {
    if let Some(status) = payload.status.as_deref() {
        if status != "pending" && status != "active" && status != "ended" {
            return Err(StatusCode::BAD_REQUEST);
        }
    }

    let conn = state.db.lock().await;

    let Some(mut link) = load_trainer_client(&conn, link_id)? else {
        return Err(StatusCode::NOT_FOUND);
    };
    if let Some(status) = payload.status {
        link.status = status;
    }
    if let Some(shared) = payload.calendar_shared {
        link.calendar_shared = shared;
    }

    conn.execute(
        "UPDATE trainer_clients SET status = ?1, calendar_shared = ?2 WHERE id = ?3",
        (&link.status, if link.calendar_shared { 1 } else { 0 }, link_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(link))
}

fn linked_users(
    conn: &rusqlite::Connection,
    sql: &str,
    id: i64,
) -> Result<Vec<LinkedUserResponse>, StatusCode> {
    let mut stmt = conn
        .prepare(sql)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([id], |row| {
            Ok(LinkedUserResponse {
                relationship_id: row.get(0)?,
                status: row.get(1)?,
                id: row.get(2)?,
                name: row.get(3)?,
                email: row.get(4)?,
                phone: row.get(5)?,
                role: row.get(6)?,
                calendar_shared: row.get::<_, i64>(7)? != 0,
                created_at: row.get(8)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(rows)
}

/// Verifies the user exists (404) and has the expected role (400).
fn require_role(
    conn: &rusqlite::Connection,
    user_id: i64,
    expected_role: &str,
) -> Result<(), StatusCode> {
    match user_role(conn, user_id)? {
        None => Err(StatusCode::NOT_FOUND),
        Some(role) if role != expected_role => Err(StatusCode::BAD_REQUEST),
        Some(_) => Ok(()),
    }
}

async fn list_trainer_clients(
    State(state): State<AppState>,
    Path(trainer_id): Path<i64>,
) -> Result<Json<Vec<LinkedUserResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    require_role(&conn, trainer_id, "trainer")?;

    let clients = linked_users(
        &conn,
        "SELECT tc.id, tc.status, u.id, u.name, u.email, u.phone, u.role, tc.calendar_shared, u.created_at
         FROM trainer_clients tc
         JOIN users u ON u.id = tc.client_id
         WHERE tc.trainer_id = ?1
         ORDER BY tc.id",
        trainer_id,
    )?;

    Ok(Json(clients))
}

async fn list_client_trainers(
    State(state): State<AppState>,
    Path(client_id): Path<i64>,
) -> Result<Json<Vec<LinkedUserResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    if !user_exists(&conn, client_id)? {
        return Err(StatusCode::NOT_FOUND);
    }

    let trainers = linked_users(
        &conn,
        "SELECT tc.id, tc.status, u.id, u.name, u.email, u.phone, u.role, tc.calendar_shared, u.created_at
         FROM trainer_clients tc
         JOIN users u ON u.id = tc.trainer_id
         WHERE tc.client_id = ?1
         ORDER BY tc.id",
        client_id,
    )?;

    Ok(Json(trainers))
}

// ---------------------------------------------------------------------------
// Trainer-centric online programming & review
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct RosterClientResponse {
    relationship_id: i64,
    status: String,
    calendar_shared: bool,
    created_at: String,
    id: i64,
    name: String,
    email: String,
    phone: Option<String>,
    last_session_date: Option<String>,
    total_sessions: i64,
    unreviewed_sessions: i64,
    sessions_this_week: i64,
}

#[derive(Deserialize)]
struct AddRosterClientRequest {
    email: String,
}

async fn trainer_roster(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<RosterClientResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if authed.role != "trainer" {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut stmt = conn
        .prepare(
            "SELECT tc.id, tc.status, tc.calendar_shared, tc.created_at,
                    u.id, u.name, u.email, u.phone,
                    (SELECT MAX(COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)))
                       FROM sessions s WHERE s.user_id = u.id AND s.archived_at IS NULL),
                    (SELECT COUNT(*) FROM sessions s WHERE s.user_id = u.id AND s.archived_at IS NULL),
                    (SELECT COUNT(*) FROM sessions s
                       WHERE s.user_id = u.id AND s.archived_at IS NULL AND s.reviewed_at IS NULL),
                    (SELECT COUNT(*) FROM sessions s
                       WHERE s.user_id = u.id AND s.archived_at IS NULL
                         AND strftime('%Y-%W', COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10))) = strftime('%Y-%W', 'now'))
             FROM trainer_clients tc JOIN users u ON u.id = tc.client_id
             WHERE tc.trainer_id = ?1
             ORDER BY CASE tc.status WHEN 'pending' THEN 0 WHEN 'active' THEN 1 ELSE 2 END, tc.id",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let clients = stmt
        .query_map([authed.id], |row| {
            Ok(RosterClientResponse {
                relationship_id: row.get(0)?,
                status: row.get(1)?,
                calendar_shared: row.get::<_, i64>(2)? != 0,
                created_at: row.get(3)?,
                id: row.get(4)?,
                name: row.get(5)?,
                email: row.get(6)?,
                phone: row.get(7)?,
                last_session_date: row.get(8)?,
                total_sessions: row.get(9)?,
                unreviewed_sessions: row.get(10)?,
                sessions_this_week: row.get(11)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(clients))
}

async fn add_roster_client(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<AddRosterClientRequest>,
) -> Result<(StatusCode, Json<TrainerClientResponse>), StatusCode> {
    let email = payload.email.trim().to_lowercase();
    if email.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if authed.role != "trainer" {
        return Err(StatusCode::FORBIDDEN);
    }
    let client: Option<i64> = conn
        .query_row(
            "SELECT id FROM users WHERE email = ?1 COLLATE NOCASE",
            [&email],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(client_id) = client else {
        return Err(StatusCode::NOT_FOUND);
    };
    if client_id == authed.id {
        return Err(StatusCode::BAD_REQUEST);
    }
    let existing: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, status FROM trainer_clients WHERE trainer_id = ?1 AND client_id = ?2",
            (authed.id, client_id),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if let Some((link_id, status)) = existing {
        if status != "ended" {
            return Err(StatusCode::CONFLICT);
        }
        conn.execute(
            "UPDATE trainer_clients SET status = 'pending' WHERE id = ?1",
            [link_id],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let updated = load_trainer_client(&conn, link_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
        return Ok((StatusCode::OK, Json(updated)));
    }
    conn.execute(
        "INSERT INTO trainer_clients (trainer_id, client_id, status) VALUES (?1, ?2, 'pending')",
        (authed.id, client_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let link_id = conn.last_insert_rowid();
    let created = load_trainer_client(&conn, link_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}

fn load_my_coach_links(
    conn: &rusqlite::Connection,
    client_id: i64,
) -> Result<Vec<LinkedUserResponse>, StatusCode> {
    linked_users(
        conn,
        "SELECT tc.id, tc.status, u.id, u.name, u.email, u.phone, u.role, tc.calendar_shared, u.created_at
         FROM trainer_clients tc JOIN users u ON u.id = tc.trainer_id
         WHERE tc.client_id = ?1 ORDER BY tc.id",
        client_id,
    )
}

async fn my_coach_links(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<LinkedUserResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    Ok(Json(load_my_coach_links(&conn, authed.id)?))
}

async fn respond_coach_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((link_id, action)): Path<(i64, String)>,
) -> Result<Json<TrainerClientResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let Some(link) = load_trainer_client(&conn, link_id)? else {
        return Err(StatusCode::NOT_FOUND);
    };
    match action.as_str() {
        "accept" => {
            if link.client_id != authed.id || link.status != "pending" {
                return Err(StatusCode::FORBIDDEN);
            }
            conn.execute(
                "UPDATE trainer_clients SET status = 'active' WHERE id = ?1",
                [link_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        "decline" => {
            if link.client_id != authed.id || link.status != "pending" {
                return Err(StatusCode::FORBIDDEN);
            }
            conn.execute(
                "UPDATE trainer_clients SET status = 'ended' WHERE id = ?1",
                [link_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        "end" => {
            if link.trainer_id != authed.id && link.client_id != authed.id {
                return Err(StatusCode::FORBIDDEN);
            }
            conn.execute(
                "UPDATE trainer_clients SET status = 'ended' WHERE id = ?1",
                [link_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        _ => return Err(StatusCode::BAD_REQUEST),
    }
    let updated = load_trainer_client(&conn, link_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

#[derive(Deserialize)]
struct CreateAssignmentRequest {
    client_id: i64,
    template_id: i64,
    scheduled_date: Option<String>,
    day_of_week: Option<i64>,
    start_date: Option<String>,
    end_date: Option<String>,
    notes: Option<String>,
}

#[derive(Serialize)]
struct AssignmentResponse {
    id: i64,
    trainer_id: i64,
    client_id: i64,
    template_id: i64,
    template_name: String,
    scheduled_date: Option<String>,
    day_of_week: Option<i64>,
    start_date: Option<String>,
    end_date: Option<String>,
    notes: Option<String>,
    created_at: String,
    completed_session_id: Option<i64>,
    completed_at: Option<String>,
    template: Option<TemplateResponse>,
}

fn assignment_from_row(
    conn: &rusqlite::Connection,
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<AssignmentResponse> {
    let template_id: i64 = row.get(3)?;
    let template = load_template(conn, template_id).ok().flatten();
    Ok(AssignmentResponse {
        id: row.get(0)?,
        trainer_id: row.get(1)?,
        client_id: row.get(2)?,
        template_id,
        template_name: row.get(4)?,
        scheduled_date: row.get(5)?,
        day_of_week: row.get(6)?,
        start_date: row.get(7)?,
        end_date: row.get(8)?,
        notes: row.get(9)?,
        created_at: row.get(10)?,
        completed_session_id: row.get(11)?,
        completed_at: row.get(12)?,
        template,
    })
}

const ASSIGNMENT_SELECT: &str = "
    SELECT a.id, a.trainer_id, a.client_id, a.template_id, t.name,
           a.scheduled_date, a.day_of_week, a.start_date, a.end_date, a.notes, a.created_at,
           a.completed_session_id, a.completed_at
    FROM workout_assignments a
    JOIN workout_templates t ON t.id = a.template_id";

async fn list_assignments(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AssignmentQuery>,
) -> Result<Json<Vec<AssignmentResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let target = query.client_id.unwrap_or(authed.id);
    if target != authed.id && !can_access_user(&conn, target, &authed)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut stmt = conn
        .prepare(&format!(
            "{ASSIGNMENT_SELECT}
             WHERE a.client_id = ?1 AND a.archived_at IS NULL AND t.archived_at IS NULL
             ORDER BY COALESCE(a.scheduled_date, a.start_date, ''), a.id"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let ids: Vec<i64> = stmt
        .query_map([target], |row| row.get(0))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut out = Vec::new();
    for id in ids {
        let mut stmt2 = conn
            .prepare(&format!("{ASSIGNMENT_SELECT} WHERE a.id = ?1"))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let item = stmt2
            .query_row([id], |row| assignment_from_row(&conn, row))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        out.push(item);
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
struct AssignmentQuery {
    client_id: Option<i64>,
}

#[derive(Deserialize)]
struct UpdateAssignmentRequest {
    template_id: i64,
    scheduled_date: Option<String>,
    day_of_week: Option<i64>,
    start_date: Option<String>,
    end_date: Option<String>,
    notes: Option<String>,
}

async fn create_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateAssignmentRequest>,
) -> Result<(StatusCode, Json<AssignmentResponse>), StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if authed.role != "trainer" || !can_access_user(&conn, payload.client_id, &authed)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let template: Option<(Option<i64>, bool)> = conn
        .query_row(
            "SELECT user_id, is_builtin FROM workout_templates WHERE id = ?1 AND archived_at IS NULL",
            [payload.template_id],
            |row| Ok((row.get(0)?, row.get::<_, i64>(1)? != 0)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((template_owner_id, is_builtin)) = template else {
        return Err(StatusCode::NOT_FOUND);
    };
    let can_use_template = is_builtin
        || template_owner_id == Some(authed.id)
        || template_owner_id == Some(payload.client_id);
    if !can_use_template {
        return Err(StatusCode::FORBIDDEN);
    }
    let scheduled_date = payload.scheduled_date.as_deref().map(str::trim).filter(|d| !d.is_empty());
    let start_date = payload.start_date.as_deref().map(str::trim).filter(|d| !d.is_empty());
    let end_date = payload.end_date.as_deref().map(str::trim).filter(|d| !d.is_empty());
    for d in [scheduled_date, start_date, end_date].into_iter().flatten() {
        if !is_valid_date(d) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if (scheduled_date.is_some() && payload.day_of_week.is_some()) || (scheduled_date.is_none() && payload.day_of_week.is_none()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(dow) = payload.day_of_week {
        if !(0..=6).contains(&dow) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let (Some(s), Some(e)) = (start_date, end_date) {
        if s > e {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let notes = payload.notes.as_deref().map(str::trim).filter(|n| !n.is_empty());
    conn.execute(
        "INSERT INTO workout_assignments (trainer_id, client_id, template_id, scheduled_date, day_of_week, start_date, end_date, notes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        (
            authed.id,
            payload.client_id,
            payload.template_id,
            scheduled_date,
            payload.day_of_week,
            start_date,
            end_date,
            notes,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let id = conn.last_insert_rowid();
    let mut stmt = conn
        .prepare(&format!("{ASSIGNMENT_SELECT} WHERE a.id = ?1"))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let created = stmt
        .query_row([id], |row| assignment_from_row(&conn, row))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(assignment_id): Path<i64>,
    Json(payload): Json<UpdateAssignmentRequest>,
) -> Result<Json<AssignmentResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let existing: Option<(i64, i64)> = conn
        .query_row(
            "SELECT trainer_id, client_id FROM workout_assignments WHERE id = ?1 AND archived_at IS NULL",
            [assignment_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((trainer_id, client_id)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    if trainer_id != authed.id {
        return Err(StatusCode::FORBIDDEN);
    }
    let template: Option<(Option<i64>, bool)> = conn
        .query_row(
            "SELECT user_id, is_builtin FROM workout_templates WHERE id = ?1 AND archived_at IS NULL",
            [payload.template_id],
            |row| Ok((row.get(0)?, row.get::<_, i64>(1)? != 0)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((template_owner_id, is_builtin)) = template else {
        return Err(StatusCode::NOT_FOUND);
    };
    if !(is_builtin || template_owner_id == Some(authed.id) || template_owner_id == Some(client_id)) {
        return Err(StatusCode::FORBIDDEN);
    }
    let scheduled_date = payload.scheduled_date.as_deref().map(str::trim).filter(|d| !d.is_empty());
    let start_date = payload.start_date.as_deref().map(str::trim).filter(|d| !d.is_empty());
    let end_date = payload.end_date.as_deref().map(str::trim).filter(|d| !d.is_empty());
    for d in [scheduled_date, start_date, end_date].into_iter().flatten() {
        if !is_valid_date(d) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if (scheduled_date.is_some() && payload.day_of_week.is_some()) || (scheduled_date.is_none() && payload.day_of_week.is_none()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(dow) = payload.day_of_week {
        if !(0..=6).contains(&dow) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let (Some(s), Some(e)) = (start_date, end_date) {
        if s > e {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let notes = payload.notes.as_deref().map(str::trim).filter(|n| !n.is_empty());
    conn.execute(
        "UPDATE workout_assignments
         SET template_id = ?1, scheduled_date = ?2, day_of_week = ?3, start_date = ?4, end_date = ?5, notes = ?6
         WHERE id = ?7",
        (
            payload.template_id,
            scheduled_date,
            payload.day_of_week,
            start_date,
            end_date,
            notes,
            assignment_id,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut stmt = conn
        .prepare(&format!("{ASSIGNMENT_SELECT} WHERE a.id = ?1"))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let updated = stmt
        .query_row([assignment_id], |row| assignment_from_row(&conn, row))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

async fn delete_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(assignment_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let existing: Option<(i64, Option<String>)> = conn
        .query_row(
            "SELECT trainer_id, archived_at FROM workout_assignments WHERE id = ?1",
            [assignment_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((trainer_id, archived_at)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    if trainer_id != authed.id || archived_at.is_some() {
        return Err(StatusCode::NOT_FOUND);
    }
    conn.execute(
        "UPDATE workout_assignments SET archived_at = datetime('now') WHERE id = ?1",
        [assignment_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct SessionCommentResponse {
    id: i64,
    session_id: i64,
    author_id: i64,
    author_name: String,
    author_role: String,
    body: String,
    created_at: String,
}

#[derive(Serialize)]
struct SessionFeedbackResponse {
    comments: Vec<SessionCommentResponse>,
    reviewed_at: Option<String>,
    reviewed_by: Option<i64>,
}

#[derive(Deserialize)]
struct CreateCommentRequest {
    body: String,
}

#[derive(Deserialize)]
struct ReviewSessionRequest {
    reviewed: bool,
}

fn load_session_feedback(
    conn: &rusqlite::Connection,
    session_id: i64,
) -> Result<SessionFeedbackResponse, StatusCode> {
    let mut stmt = conn
        .prepare(
            "SELECT c.id, c.session_id, c.author_id, u.name, u.role, c.body, c.created_at
             FROM session_comments c JOIN users u ON u.id = c.author_id
             WHERE c.session_id = ?1 ORDER BY c.id ASC",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let comments = stmt
        .query_map([session_id], |row| {
            Ok(SessionCommentResponse {
                id: row.get(0)?,
                session_id: row.get(1)?,
                author_id: row.get(2)?,
                author_name: row.get(3)?,
                author_role: row.get(4)?,
                body: row.get(5)?,
                created_at: row.get(6)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let (reviewed_at, reviewed_by): (Option<String>, Option<i64>) = conn
        .query_row(
            "SELECT reviewed_at, reviewed_by FROM sessions WHERE id = ?1",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .unwrap_or((None, None));
    Ok(SessionFeedbackResponse {
        comments,
        reviewed_at,
        reviewed_by,
    })
}

async fn get_session_feedback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
) -> Result<Json<SessionFeedbackResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;
    Ok(Json(load_session_feedback(&conn, session_id)?))
}

async fn create_session_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
    Json(payload): Json<CreateCommentRequest>,
) -> Result<(StatusCode, Json<SessionFeedbackResponse>), StatusCode> {
    let body = payload.body.trim();
    if body.is_empty() || body.len() > 4000 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;
    conn.execute(
        "INSERT INTO session_comments (session_id, author_id, body) VALUES (?1, ?2, ?3)",
        (session_id, authed.id, body),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if authed.role == "trainer" {
        conn.execute(
            "UPDATE sessions SET reviewed_at = COALESCE(reviewed_at, datetime('now')), reviewed_by = COALESCE(reviewed_by, ?2) WHERE id = ?1",
            (session_id, authed.id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    Ok((StatusCode::CREATED, Json(load_session_feedback(&conn, session_id)?)))
}

#[derive(Deserialize)]
struct UpdateCommentRequest {
    body: String,
}

async fn update_session_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(comment_id): Path<i64>,
    Json(payload): Json<UpdateCommentRequest>,
) -> Result<Json<SessionFeedbackResponse>, StatusCode> {
    let body = payload.body.trim();
    if body.is_empty() || body.len() > 4000 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let existing: Option<(i64, i64)> = conn
        .query_row(
            "SELECT session_id, author_id FROM session_comments WHERE id = ?1",
            [comment_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((session_id, author_id)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    if author_id != authed.id {
        return Err(StatusCode::FORBIDDEN);
    }
    require_session_access(&conn, session_id, &authed)?;
    conn.execute(
        "UPDATE session_comments SET body = ?1 WHERE id = ?2",
        (body, comment_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(load_session_feedback(&conn, session_id)?))
}

async fn delete_session_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(comment_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let existing: Option<(i64, i64)> = conn
        .query_row(
            "SELECT session_id, author_id FROM session_comments WHERE id = ?1",
            [comment_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((session_id, author_id)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    if author_id != authed.id {
        return Err(StatusCode::FORBIDDEN);
    }
    require_session_access(&conn, session_id, &authed)?;
    conn.execute("DELETE FROM session_comments WHERE id = ?1", [comment_id])
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn review_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
    Json(payload): Json<ReviewSessionRequest>,
) -> Result<Json<SessionFeedbackResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if authed.role != "trainer" {
        return Err(StatusCode::FORBIDDEN);
    }
    require_session_access(&conn, session_id, &authed)?;
    if payload.reviewed {
        conn.execute(
            "UPDATE sessions SET reviewed_at = datetime('now'), reviewed_by = ?2 WHERE id = ?1",
            (session_id, authed.id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    } else {
        conn.execute(
            "UPDATE sessions SET reviewed_at = NULL, reviewed_by = NULL WHERE id = ?1",
            [session_id],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    Ok(Json(load_session_feedback(&conn, session_id)?))
}

// ---------------------------------------------------------------------------
// Trainer plans, coaching subscriptions, supervised sessions
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct TrainerPlanResponse {
    id: i64,
    trainer_id: i64,
    name: String,
    sessions_per_week: i64,
    price_cents: i64,
    billing_interval: String,
    active: bool,
    created_at: String,
}

#[derive(Deserialize)]
struct CreateTrainerPlanRequest {
    name: String,
    sessions_per_week: i64,
    price_cents: i64,
    billing_interval: Option<String>,
}

#[derive(Serialize)]
struct SubscriptionResponse {
    id: i64,
    plan_id: i64,
    trainer_id: i64,
    client_id: i64,
    sessions_per_week: i64,
    base_price_cents: i64,
    discount_percent: f64,
    discount_cents: i64,
    final_price_cents: i64,
    billing_interval: String,
    status: String,
    started_at: String,
    ends_at: Option<String>,
    sessions_used_this_week: i64,
    sessions_remaining_this_week: i64,
}

#[derive(Deserialize)]
struct CreateSubscriptionRequest {
    plan_id: i64,
    client_id: i64,
    discount_percent: Option<f64>,
    discount_cents: Option<i64>,
    ends_at: Option<String>,
}

#[derive(Deserialize)]
struct ListSubscriptionsQuery {
    client_id: Option<i64>,
    trainer_id: Option<i64>,
}

#[derive(Deserialize)]
struct UpdateSubscriptionRequest {
    status: Option<String>,
    discount_percent: Option<f64>,
    discount_cents: Option<i64>,
    ends_at: Option<String>,
}

/// Applies a percentage discount (rounded to the nearest cent), then a flat
/// cents discount, never going below 0.
fn compute_final_price_cents(
    base_price_cents: i64,
    discount_percent: f64,
    discount_cents: i64,
) -> Result<i64, StatusCode> {
    if !discount_percent.is_finite() || !(0.0..=100.0).contains(&discount_percent) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if discount_cents < 0 {
        return Err(StatusCode::BAD_REQUEST);
    }

    let after_pct = ((base_price_cents as f64) * (1.0 - discount_percent / 100.0)).round() as i64;
    Ok((after_pct - discount_cents).max(0))
}

fn trainer_plan_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TrainerPlanResponse> {
    Ok(TrainerPlanResponse {
        id: row.get(0)?,
        trainer_id: row.get(1)?,
        name: row.get(2)?,
        sessions_per_week: row.get(3)?,
        price_cents: row.get(4)?,
        billing_interval: row.get(5)?,
        active: row.get::<_, i64>(6)? != 0,
        created_at: row.get(7)?,
    })
}

const TRAINER_PLAN_COLUMNS: &str =
    "id, trainer_id, name, sessions_per_week, price_cents, billing_interval, active, created_at";

async fn create_trainer_plan(
    State(state): State<AppState>,
    Path(trainer_id): Path<i64>,
    Json(payload): Json<CreateTrainerPlanRequest>,
) -> Result<(StatusCode, Json<TrainerPlanResponse>), StatusCode> {
    let name = payload.name.trim();
    let billing_interval = payload.billing_interval.as_deref().unwrap_or("monthly");

    if name.is_empty()
        || payload.sessions_per_week <= 0
        || payload.price_cents < 0
        || (billing_interval != "weekly" && billing_interval != "monthly")
    {
        return Err(StatusCode::BAD_REQUEST);
    }

    let conn = state.db.lock().await;
    require_role(&conn, trainer_id, "trainer")?;

    conn.execute(
        "INSERT INTO trainer_plans (trainer_id, name, sessions_per_week, price_cents, billing_interval) VALUES (?1, ?2, ?3, ?4, ?5)",
        (trainer_id, name, payload.sessions_per_week, payload.price_cents, billing_interval),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let plan_id = conn.last_insert_rowid();
    let created = conn
        .query_row(
            &format!("SELECT {TRAINER_PLAN_COLUMNS} FROM trainer_plans WHERE id = ?1"),
            [plan_id],
            trainer_plan_from_row,
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((StatusCode::CREATED, Json(created)))
}

async fn list_trainer_plans(
    State(state): State<AppState>,
    Path(trainer_id): Path<i64>,
) -> Result<Json<Vec<TrainerPlanResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    require_role(&conn, trainer_id, "trainer")?;

    let mut stmt = conn
        .prepare(&format!(
            "SELECT {TRAINER_PLAN_COLUMNS} FROM trainer_plans WHERE trainer_id = ?1 ORDER BY id"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let plans = stmt
        .query_map([trainer_id], trainer_plan_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(plans))
}

/// Subscription columns plus live usage for the current Monday-based calendar
/// week (UTC): sessions logged against this subscription whose created_at falls
/// in the same strftime('%Y-%W') week as now.
const SUBSCRIPTION_SELECT: &str = "
    SELECT s.id, s.plan_id, s.trainer_id, s.client_id, s.sessions_per_week,
           s.base_price_cents, s.discount_percent, s.discount_cents, s.final_price_cents,
           s.billing_interval, s.status, s.started_at, s.ends_at,
           (SELECT COUNT(*) FROM sessions w
             WHERE w.subscription_id = s.id
               AND w.archived_at IS NULL
               AND strftime('%Y-%W', w.created_at) = strftime('%Y-%W', 'now')) AS used_this_week
    FROM subscriptions s";

fn subscription_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SubscriptionResponse> {
    let sessions_per_week: i64 = row.get(4)?;
    let used: i64 = row.get(13)?;
    Ok(SubscriptionResponse {
        id: row.get(0)?,
        plan_id: row.get(1)?,
        trainer_id: row.get(2)?,
        client_id: row.get(3)?,
        sessions_per_week,
        base_price_cents: row.get(5)?,
        discount_percent: row.get(6)?,
        discount_cents: row.get(7)?,
        final_price_cents: row.get(8)?,
        billing_interval: row.get(9)?,
        status: row.get(10)?,
        started_at: row.get(11)?,
        ends_at: row.get(12)?,
        sessions_used_this_week: used,
        sessions_remaining_this_week: (sessions_per_week - used).max(0),
    })
}

fn load_subscription(
    conn: &rusqlite::Connection,
    subscription_id: i64,
) -> Result<Option<SubscriptionResponse>, StatusCode> {
    conn.query_row(
        &format!("{SUBSCRIPTION_SELECT} WHERE s.id = ?1"),
        [subscription_id],
        subscription_from_row,
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn create_subscription(
    State(state): State<AppState>,
    Json(payload): Json<CreateSubscriptionRequest>,
) -> Result<(StatusCode, Json<SubscriptionResponse>), StatusCode> {
    let discount_percent = payload.discount_percent.unwrap_or(0.0);
    let discount_cents = payload.discount_cents.unwrap_or(0);

    let conn = state.db.lock().await;

    // Plan must exist and be active.
    let plan: Option<(i64, i64, i64, String, i64)> = conn
        .query_row(
            "SELECT trainer_id, sessions_per_week, price_cents, billing_interval, active FROM trainer_plans WHERE id = ?1",
            [payload.plan_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((trainer_id, sessions_per_week, base_price_cents, billing_interval, active)) = plan
    else {
        return Err(StatusCode::NOT_FOUND);
    };
    if active == 0 {
        return Err(StatusCode::BAD_REQUEST);
    }

    // Client must exist and be a client.
    match user_role(&conn, payload.client_id)? {
        None => return Err(StatusCode::NOT_FOUND),
        Some(role) if role != "client" => return Err(StatusCode::BAD_REQUEST),
        Some(_) => {}
    }

    // Client must be actively linked to the plan's trainer.
    let active_link: Option<()> = conn
        .query_row(
            "SELECT 1 FROM trainer_clients WHERE trainer_id = ?1 AND client_id = ?2 AND status = 'active'",
            (trainer_id, payload.client_id),
            |_| Ok(()),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if active_link.is_none() {
        return Err(StatusCode::FORBIDDEN);
    }

    let final_price_cents =
        compute_final_price_cents(base_price_cents, discount_percent, discount_cents)?;

    let ends_at = payload
        .ends_at
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty());

    conn.execute(
        "INSERT INTO subscriptions (plan_id, trainer_id, client_id, sessions_per_week, base_price_cents, discount_percent, discount_cents, final_price_cents, billing_interval, status, ends_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'active', ?10)",
        (
            payload.plan_id,
            trainer_id,
            payload.client_id,
            sessions_per_week,
            base_price_cents,
            discount_percent,
            discount_cents,
            final_price_cents,
            &billing_interval,
            ends_at,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let subscription_id = conn.last_insert_rowid();
    let created = load_subscription(&conn, subscription_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((StatusCode::CREATED, Json(created)))
}

async fn list_subscriptions(
    State(state): State<AppState>,
    Query(query): Query<ListSubscriptionsQuery>,
) -> Result<Json<Vec<SubscriptionResponse>>, StatusCode> {
    let conn = state.db.lock().await;

    let mut stmt = conn
        .prepare(&format!(
            "{SUBSCRIPTION_SELECT}
             WHERE (?1 IS NULL OR s.client_id = ?1)
               AND (?2 IS NULL OR s.trainer_id = ?2)
             ORDER BY s.id DESC"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let subs = stmt
        .query_map((query.client_id, query.trainer_id), subscription_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(subs))
}

async fn update_subscription(
    State(state): State<AppState>,
    Path(subscription_id): Path<i64>,
    Json(payload): Json<UpdateSubscriptionRequest>,
) -> Result<Json<SubscriptionResponse>, StatusCode> {
    if let Some(status) = payload.status.as_deref() {
        if status != "active" && status != "paused" && status != "canceled" {
            return Err(StatusCode::BAD_REQUEST);
        }
    }

    let conn = state.db.lock().await;

    let Some(mut sub) = load_subscription(&conn, subscription_id)? else {
        return Err(StatusCode::NOT_FOUND);
    };

    if let Some(status) = payload.status {
        sub.status = status;
    }
    if let Some(discount_percent) = payload.discount_percent {
        sub.discount_percent = discount_percent;
    }
    if let Some(discount_cents) = payload.discount_cents {
        sub.discount_cents = discount_cents;
    }
    if let Some(ends_at) = payload.ends_at {
        let trimmed = ends_at.trim();
        sub.ends_at = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }

    // Recompute from the stored base price (also validates discount values).
    sub.final_price_cents =
        compute_final_price_cents(sub.base_price_cents, sub.discount_percent, sub.discount_cents)?;

    conn.execute(
        "UPDATE subscriptions SET status = ?1, discount_percent = ?2, discount_cents = ?3, final_price_cents = ?4, ends_at = ?5 WHERE id = ?6",
        (
            &sub.status,
            sub.discount_percent,
            sub.discount_cents,
            sub.final_price_cents,
            &sub.ends_at,
            subscription_id,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let updated = load_subscription(&conn, subscription_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

async fn update_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
    Json(payload): Json<UpdateSessionRequest>,
) -> Result<Json<SessionSummary>, StatusCode> {
    if let Some(d) = payload.session_date.as_deref() {
        if !is_valid_date(d.trim()) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(u) = payload.weight_unit.as_deref() {
        if !is_valid_weight_unit(u) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(t) = payload.title.as_deref() {
        if t.trim().is_empty() {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let goal = payload.goal.as_deref().map(str::trim);
    if let Some(g) = goal {
        if !g.is_empty() && !is_valid_goal(g) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    for score in [
        payload.readiness_sleep,
        payload.readiness_energy,
        payload.readiness_stress,
        payload.readiness_mood,
    ]
    .into_iter()
    .flatten()
    {
        if score != 0 && !is_valid_readiness(score) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(rpe) = payload.post_rpe {
        if rpe != 0 && !(1..=10).contains(&rpe) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(f) = payload.post_feeling {
        if f != 0 && !(1..=5).contains(&f) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(dur) = payload.duration_seconds {
        if dur < 0 {
            return Err(StatusCode::BAD_REQUEST);
        }
    }

    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;

    let existing = conn
        .query_row(
            "SELECT id, user_id, created_by, subscription_id, title, notes, created_at, session_date, weight_unit, readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal, post_rpe, post_feeling, duration_seconds, finished_at FROM sessions WHERE id = ?1",
            [session_id],
            session_summary_from_row,
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(mut session) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };

    if let Some(title) = payload.title {
        session.title = title.trim().to_string();
    }
    if let Some(notes) = payload.notes {
        session.notes = if notes.trim().is_empty() {
            None
        } else {
            Some(notes.trim().to_string())
        };
    }
    if let Some(d) = payload.session_date {
        session.session_date = d.trim().to_string();
    }
    if let Some(u) = payload.weight_unit {
        session.weight_unit = u;
    }
    if let Some(v) = payload.readiness_sleep {
        session.readiness_sleep = if v == 0 { None } else { Some(v) };
    }
    if let Some(v) = payload.readiness_energy {
        session.readiness_energy = if v == 0 { None } else { Some(v) };
    }
    if let Some(v) = payload.readiness_stress {
        session.readiness_stress = if v == 0 { None } else { Some(v) };
    }
    if let Some(v) = payload.readiness_mood {
        session.readiness_mood = if v == 0 { None } else { Some(v) };
    }
    if let Some(g) = goal {
        session.goal = if g.is_empty() {
            None
        } else {
            Some(g.to_string())
        };
    }
    if let Some(rpe) = payload.post_rpe {
        session.post_rpe = if rpe == 0 { None } else { Some(rpe) };
    }
    if let Some(f) = payload.post_feeling {
        session.post_feeling = if f == 0 { None } else { Some(f) };
    }
    if let Some(dur) = payload.duration_seconds {
        session.duration_seconds = Some(dur);
    }
    if let Some(fa) = payload.finished_at {
        session.finished_at = if fa.trim().is_empty() {
            None
        } else {
            Some(fa.trim().to_string())
        };
    }

    conn.execute(
        "UPDATE sessions SET title = ?1, notes = ?2, session_date = ?3, weight_unit = ?4,
             readiness_sleep = ?5, readiness_energy = ?6, readiness_stress = ?7, readiness_mood = ?8, goal = ?9,
             post_rpe = ?10, post_feeling = ?11, duration_seconds = ?12, finished_at = ?13
         WHERE id = ?14",
        (
            &session.title,
            &session.notes,
            &session.session_date,
            &session.weight_unit,
            session.readiness_sleep,
            session.readiness_energy,
            session.readiness_stress,
            session.readiness_mood,
            &session.goal,
            session.post_rpe,
            session.post_feeling,
            session.duration_seconds,
            &session.finished_at,
            session_id,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(session))
}

async fn get_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
) -> Result<Json<SessionResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;

    match load_session(&conn, session_id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)? {
        Some(session) => Ok(Json(session)),
        None => Err(StatusCode::NOT_FOUND),
    }
}

/// Finds a library exercise by case-insensitive name.
fn find_exercise_by_name(
    conn: &rusqlite::Connection,
    name: &str,
) -> Result<Option<(i64, String, String)>, StatusCode> {
    conn.query_row(
        "SELECT id, name, muscle_group FROM exercises WHERE name = ?1 COLLATE NOCASE",
        [name],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn create_block(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
    Json(payload): Json<CreateBlockRequest>,
) -> Result<(StatusCode, Json<BlockResponse>), StatusCode> {
    if payload.block_type != "strength" && payload.block_type != "conditioning" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let requested_muscle = match payload.muscle_group.as_deref().map(str::trim) {
        Some(m) if !is_valid_muscle_group(m) => return Err(StatusCode::BAD_REQUEST),
        Some(m) => Some(m.to_string()),
        None => None,
    };
    let requested_name = payload
        .exercise_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string);
    if requested_name.is_none() && payload.exercise_id.is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let weight_unit = match payload.weight_unit.as_deref().map(str::trim) {
        Some(u) if !is_valid_weight_unit(u) => return Err(StatusCode::BAD_REQUEST),
        Some(u) => u.to_string(),
        None => "lb".to_string(),
    };

    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;

    let exists: Option<i64> = conn
        .query_row("SELECT id FROM sessions WHERE id = ?1", [session_id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if exists.is_none() {
        return Err(StatusCode::NOT_FOUND);
    }

    // Resolve the library link: explicit exercise_id wins, otherwise match by name.
    let (exercise_name, exercise_id, library_muscle) = match payload.exercise_id {
        Some(exercise_id) => {
            let found: Option<(String, String)> = conn
                .query_row(
                    "SELECT name, muscle_group FROM exercises WHERE id = ?1",
                    [exercise_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let Some((lib_name, lib_muscle)) = found else {
                return Err(StatusCode::NOT_FOUND);
            };
            // Keep a caller-supplied name if present, otherwise use the library name.
            (requested_name.unwrap_or(lib_name), Some(exercise_id), Some(lib_muscle))
        }
        None => {
            let name = requested_name.unwrap_or_default();
            match find_exercise_by_name(&conn, &name)? {
                Some((id, _, muscle)) => (name, Some(id), Some(muscle)),
                None => (name, None, None),
            }
        }
    };
    let muscle_group = requested_muscle.or(library_muscle);

    let sort_order = match payload.sort_order {
        Some(order) => order,
        None => conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), 0) + 1 FROM blocks WHERE session_id = ?1",
                [session_id],
                |row| row.get(0),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
    };

    let superset_group = normalize_superset_group(payload.superset_group);

    conn.execute(
        "INSERT INTO blocks (session_id, exercise_name, block_type, notes, sort_order, exercise_id, muscle_group, weight_unit, superset_group) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        (
            session_id,
            &exercise_name,
            &payload.block_type,
            &payload.notes,
            sort_order,
            exercise_id,
            &muscle_group,
            &weight_unit,
            &superset_group,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let block_id = conn.last_insert_rowid();
    let pr_best = load_pr_best(&conn, block_id, &weight_unit).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((
        StatusCode::CREATED,
        Json(BlockResponse {
            id: block_id,
            exercise_name,
            block_type: payload.block_type,
            exercise_id,
            muscle_group,
            weight_unit,
            notes: payload.notes,
            superset_group,
            sets: vec![],
            last_time: load_last_time(&conn, block_id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            pr_best,
        }),
    ))
}

#[derive(Deserialize)]
struct UpdateBlockRequest {
    weight_unit: Option<String>,
    convert_weights: Option<bool>,
    notes: Option<String>,
    exercise_id: Option<i64>,
    exercise_name: Option<String>,
    muscle_group: Option<String>,
    block_type: Option<String>,
    sort_order: Option<i32>,
    superset_group: Option<String>,
}

/// Loads one block (with its sets) in the same shape as blocks inside a session.
fn load_block(conn: &rusqlite::Connection, block_id: i64) -> rusqlite::Result<Option<BlockResponse>> {
    let block = conn
        .query_row(
            "SELECT id, exercise_name, block_type, exercise_id, muscle_group, weight_unit, notes, superset_group FROM blocks WHERE id = ?1",
            [block_id],
            |row| {
                Ok(BlockResponse {
                    id: row.get(0)?,
                    exercise_name: row.get(1)?,
                    block_type: row.get(2)?,
                    exercise_id: row.get(3)?,
                    muscle_group: row.get(4)?,
                    weight_unit: row.get(5)?,
                    notes: row.get(6)?,
                    superset_group: row.get(7)?,
                    sets: vec![],
                    last_time: None,
                    pr_best: None,
                })
            },
        )
        .optional()?;
    let Some(mut block) = block else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(
        "SELECT id, set_number, weight, reps, completed, notes, COALESCE(set_type, 'working'), video_path IS NOT NULL FROM sets WHERE block_id = ?1 ORDER BY set_number",
    )?;
    block.last_time = load_last_time(conn, block_id)?;
    block.pr_best = load_pr_best(conn, block_id, &block.weight_unit)?;
    block.sets = stmt
        .query_map([block_id], |row| {
            Ok(SetResponse {
                id: row.get(0)?,
                set_number: row.get(1)?,
                weight: row.get(2)?,
                reps: row.get(3)?,
                completed: row.get::<_, i32>(4)? != 0,
                notes: row.get(5)?,
                set_type: row.get(6)?,
                has_video: row.get::<_, i32>(7)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(block))
}

const LB_PER_KG: f64 = 2.2046226218;

fn round_1(w: f64) -> f64 {
    (w * 10.0).round() / 10.0
}

/// Converts a weight between "lb" and "kg", rounded to 1 decimal.
fn convert_weight(w: f64, from: &str, to: &str) -> f64 {
    match (from, to) {
        ("lb", "kg") => round_1(w / LB_PER_KG),
        ("kg", "lb") => round_1(w * LB_PER_KG),
        _ => w,
    }
}

/// True for auto-generated set-note summary lines ("Set 3: ...").
fn is_set_note_line(line: &str) -> bool {
    let t = line.trim_start();
    if let Some(rest) = t.strip_prefix("Set ") {
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        return digits > 0 && rest[digits..].starts_with(':');
    }
    false
}

/// Rebuilds the auto-synced part of a block's overall note from its set notes,
/// keeping any manual lines the user typed.
fn sync_block_notes(conn: &rusqlite::Connection, block_id: i64) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(
        "SELECT set_number, notes FROM sets WHERE block_id = ?1 AND notes IS NOT NULL ORDER BY set_number",
    )?;
    let parts = stmt
        .query_map([block_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|(_, note)| !note.trim().is_empty())
        .map(|(n, note)| format!("Set {n}: {}", note.trim()))
        .collect::<Vec<_>>();
    let summary = parts.join(" | ");

    let existing: Option<String> = conn.query_row(
        "SELECT notes FROM blocks WHERE id = ?1",
        [block_id],
        |row| row.get(0),
    )?;
    let mut lines: Vec<String> = existing
        .as_deref()
        .unwrap_or("")
        .split('\n')
        .filter(|l| !is_set_note_line(l))
        .map(str::to_string)
        .collect();
    // Drop leading/trailing blank manual lines so clearing is tidy.
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    if !summary.is_empty() {
        lines.push(summary);
    }
    let new_notes = if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    };
    conn.execute(
        "UPDATE blocks SET notes = ?1 WHERE id = ?2",
        (&new_notes, block_id),
    )?;
    Ok(())
}

async fn update_block(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(block_id): Path<i64>,
    Json(payload): Json<UpdateBlockRequest>,
) -> Result<Json<BlockResponse>, StatusCode> {
    let new_unit = match payload.weight_unit.as_deref().map(str::trim) {
        Some(u) if !is_valid_weight_unit(u) => return Err(StatusCode::BAD_REQUEST),
        Some(u) => Some(u.to_string()),
        None => None,
    };
    let convert = payload.convert_weights.unwrap_or(false);

    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let tx = conn
        .transaction()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    require_block_access(&tx, block_id, &authed)?;

    let current_unit: Option<String> = tx
        .query_row(
            "SELECT weight_unit FROM blocks WHERE id = ?1",
            [block_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(current_unit) = current_unit else {
        return Err(StatusCode::NOT_FOUND);
    };

    if let Some(unit) = &new_unit {
        if unit != &current_unit {
            if convert {
                let weights: Vec<(i64, f64)> = {
                    let mut stmt = tx
                        .prepare("SELECT id, weight FROM sets WHERE block_id = ?1 AND weight IS NOT NULL")
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    let rows = stmt
                        .query_map([block_id], |row| Ok((row.get(0)?, row.get(1)?)))
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    rows
                };
                for (set_id, w) in weights {
                    tx.execute(
                        "UPDATE sets SET weight = ?1 WHERE id = ?2",
                        (convert_weight(w, &current_unit, unit), set_id),
                    )
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                }
            }
            tx.execute(
                "UPDATE blocks SET weight_unit = ?1 WHERE id = ?2",
                (unit, block_id),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
    }

    if let Some(notes) = payload.notes {
        let notes = normalize_note(Some(notes));
        tx.execute(
            "UPDATE blocks SET notes = ?1 WHERE id = ?2",
            (&notes, block_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    if let Some(b_type) = payload.block_type.as_deref().map(str::trim) {
        if b_type != "strength" && b_type != "conditioning" {
            return Err(StatusCode::BAD_REQUEST);
        }
        tx.execute(
            "UPDATE blocks SET block_type = ?1 WHERE id = ?2",
            (b_type, block_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    if payload.exercise_id.is_some() || payload.exercise_name.is_some() {
        let mut resolved_id: Option<i64> = payload.exercise_id;
        let mut resolved_name: Option<String> = payload
            .exercise_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let mut resolved_muscle: Option<String> = payload
            .muscle_group
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        if let Some(eid) = resolved_id {
            let ex_row: Option<(String, String)> = tx
                .query_row(
                    "SELECT name, muscle_group FROM exercises WHERE id = ?1",
                    [eid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if let Some((ename, emuscle)) = ex_row {
                if resolved_name.is_none() {
                    resolved_name = Some(ename);
                }
                if resolved_muscle.is_none() {
                    resolved_muscle = Some(emuscle);
                }
            } else {
                return Err(StatusCode::BAD_REQUEST);
            }
        } else if let Some(ref ename) = resolved_name {
            let ex_row: Option<(i64, String)> = tx
                .query_row(
                    "SELECT id, muscle_group FROM exercises WHERE LOWER(name) = LOWER(?1) LIMIT 1",
                    [ename],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if let Some((eid, emuscle)) = ex_row {
                resolved_id = Some(eid);
                if resolved_muscle.is_none() {
                    resolved_muscle = Some(emuscle);
                }
            }
        }

        let Some(final_name) = resolved_name else {
            return Err(StatusCode::BAD_REQUEST);
        };
        tx.execute(
            "UPDATE blocks SET exercise_id = ?1, exercise_name = ?2, muscle_group = ?3 WHERE id = ?4",
            (resolved_id, final_name, resolved_muscle, block_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    } else if let Some(mg) = payload.muscle_group.as_deref().map(str::trim) {
        let final_mg = if mg.is_empty() { None } else { Some(mg.to_string()) };
        tx.execute(
            "UPDATE blocks SET muscle_group = ?1 WHERE id = ?2",
            (final_mg, block_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    if let Some(order) = payload.sort_order {
        tx.execute(
            "UPDATE blocks SET sort_order = ?1 WHERE id = ?2",
            (order, block_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    if let Some(raw_group) = payload.superset_group {
        let final_group = normalize_superset_group(Some(raw_group));
        tx.execute(
            "UPDATE blocks SET superset_group = ?1 WHERE id = ?2",
            (final_group, block_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    let block = load_block(&tx, block_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(block))
}

async fn delete_block(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(block_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_block_access(&conn, block_id, &authed)?;
    let n = conn
        .execute(
            "UPDATE blocks SET archived_at = datetime('now') WHERE id = ?1 AND archived_at IS NULL",
            [block_id],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if n == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn restore_block(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(block_id): Path<i64>,
) -> Result<Json<BlockResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_block_access(&conn, block_id, &authed)?;
    let n = conn
        .execute(
            "UPDATE blocks SET archived_at = NULL WHERE id = ?1 AND archived_at IS NOT NULL",
            [block_id],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if n == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    let block = load_block(&conn, block_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(block))
}

/// Trims a note; blank becomes None (stored as NULL).
fn normalize_note(note: Option<String>) -> Option<String> {
    note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty())
}

async fn create_set(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(block_id): Path<i64>,
    Json(payload): Json<CreateSetRequest>,
) -> Result<(StatusCode, Json<SetResponse>), StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_block_access(&conn, block_id, &authed)?;

    let set_number = match payload.set_number {
        Some(num) => num,
        None => conn
            .query_row(
                "SELECT COALESCE(MAX(set_number), 0) + 1 FROM sets WHERE block_id = ?1",
                [block_id],
                |row| row.get(0),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
    };

    let completed = payload.completed.unwrap_or(false);
    let notes = normalize_note(payload.notes);
    let set_type = normalize_set_type(payload.set_type)?;

    conn.execute(
        "INSERT INTO sets (block_id, set_number, weight, reps, completed, notes, set_type) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            block_id,
            set_number,
            payload.weight,
            payload.reps,
            if completed { 1 } else { 0 },
            &notes,
            &set_type,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let set_id = conn.last_insert_rowid();

    if notes.is_some() {
        sync_block_notes(&conn, block_id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    Ok((
        StatusCode::CREATED,
        Json(SetResponse {
            id: set_id,
            set_number,
            weight: payload.weight,
            reps: payload.reps,
            completed,
            notes,
            set_type,
            has_video: false,
        }),
    ))
}

async fn update_set(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(set_id): Path<i64>,
    Json(payload): Json<UpdateSetRequest>,
) -> Result<Json<SetResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_set_access(&conn, set_id, &authed)?;

    let existing = conn
        .query_row(
            "SELECT id, set_number, weight, reps, completed, notes, COALESCE(set_type, 'working'), video_path IS NOT NULL FROM sets WHERE id = ?1",
            [set_id],
            |row| {
                Ok(SetResponse {
                    id: row.get(0)?,
                    set_number: row.get(1)?,
                    weight: row.get(2)?,
                    reps: row.get(3)?,
                    completed: row.get::<_, i32>(4)? != 0,
                    notes: row.get(5)?,
                    set_type: row.get(6)?,
                    has_video: row.get::<_, i32>(7)? != 0,
                })
            },
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some(mut set) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    let notes_changed = payload.notes.is_some();

    if let Some(weight) = payload.weight {
        set.weight = Some(weight);
    }
    if let Some(reps) = payload.reps {
        set.reps = Some(reps);
    }
    if let Some(completed) = payload.completed {
        set.completed = completed;
    }
    if let Some(num) = payload.set_number {
        if num < 1 {
            return Err(StatusCode::BAD_REQUEST);
        }
        set.set_number = num;
    }
    if let Some(raw_type) = payload.set_type {
        set.set_type = normalize_set_type(Some(raw_type))?;
    }
    // notes: omitted = unchanged; blank/whitespace = clear (NULL).
    if payload.notes.is_some() {
        set.notes = normalize_note(payload.notes);
    }

    conn.execute(
        "UPDATE sets SET set_number = ?1, weight = ?2, reps = ?3, completed = ?4, notes = ?5, set_type = ?6 WHERE id = ?7",
        (
            set.set_number,
            set.weight,
            set.reps,
            if set.completed { 1 } else { 0 },
            &set.notes,
            &set.set_type,
            set.id,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if notes_changed {
        let block_id: i64 = conn
            .query_row("SELECT block_id FROM sets WHERE id = ?1", [set_id], |row| row.get(0))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        sync_block_notes(&conn, block_id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    Ok(Json(set))
}

async fn delete_set(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(set_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_set_access(&conn, set_id, &authed)?;

    let row: Option<(i64, Option<String>)> = conn
        .query_row(
            "SELECT block_id, video_path FROM sets WHERE id = ?1",
            [set_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((block_id, old_video_path)) = row else {
        return Err(StatusCode::NOT_FOUND);
    };
    if let Some(p) = old_video_path {
        let _ = std::fs::remove_file(p);
    }

    conn.execute("DELETE FROM sets WHERE id = ?1", [set_id])
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Renumber remaining sets sequentially (1..N)
    let mut stmt = conn
        .prepare("SELECT id FROM sets WHERE block_id = ?1 ORDER BY set_number, id")
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let ids: Vec<i64> = stmt
        .query_map([block_id], |r| r.get(0))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    for (idx, id) in ids.into_iter().enumerate() {
        conn.execute(
            "UPDATE sets SET set_number = ?1 WHERE id = ?2",
            ((idx + 1) as i32, id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    sync_block_notes(&conn, block_id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Trainer scheduling: slots, calendar sharing, recurring times, bookings
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone)]
struct SlotBookingResponse {
    id: i64,
    slot_id: i64,
    client_id: i64,
    subscription_id: Option<i64>,
    status: String,
    reschedule_from_booking_id: Option<i64>,
    created_at: String,
}

#[derive(Serialize)]
struct TrainerSlotResponse {
    id: i64,
    trainer_id: i64,
    starts_at: String,
    ends_at: String,
    capacity: i64,
    status: String,
    confirmed_count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pending_count: Option<i64>,
    spots_remaining: i64,
    available: bool,
    /// Trainer view only: every pending/confirmed booking on the slot.
    #[serde(skip_serializing_if = "Option::is_none")]
    bookings: Option<Vec<SlotBookingResponse>>,
    /// Client view only: the viewer's own pending/confirmed booking, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    my_booking: Option<SlotBookingResponse>,
}

#[derive(Deserialize)]
struct CreateSlotRequest {
    starts_at: String,
    ends_at: String,
    capacity: Option<i64>,
}

#[derive(Deserialize)]
struct CalendarQuery {
    viewer_id: Option<i64>,
    from: Option<String>,
    to: Option<String>,
}

#[derive(Serialize)]
struct RecurringBookingResponse {
    id: i64,
    trainer_id: i64,
    client_id: i64,
    subscription_id: Option<i64>,
    day_of_week: i64,
    start_time: String,
    duration_min: i64,
    active: bool,
    created_at: String,
}

#[derive(Deserialize)]
struct CreateRecurringBookingRequest {
    client_id: i64,
    subscription_id: Option<i64>,
    day_of_week: i64,
    start_time: String,
    duration_min: i64,
}

#[derive(Deserialize)]
struct GenerateScheduleRequest {
    week_start: String,
    default_capacity: Option<i64>,
}

#[derive(Serialize)]
struct GenerateScheduleResponse {
    slots_created: i64,
    bookings_created: i64,
    slots: Vec<TrainerSlotResponse>,
}

#[derive(Deserialize)]
struct CreateSlotBookingRequest {
    client_id: i64,
    subscription_id: Option<i64>,
    booked_by: Option<i64>,
    reschedule_from_booking_id: Option<i64>,
}

#[derive(Deserialize)]
struct BookingActionRequest {
    action: String,
    actor_id: i64,
}

// --- small date/time helpers (no extra crates) ------------------------------

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Parses "YYYY-MM-DD" into (year, month, day).
fn parse_date(s: &str) -> Option<(i64, i64, i64)> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    if !b[..4].iter().all(u8::is_ascii_digit)
        || !b[5..7].iter().all(u8::is_ascii_digit)
        || !b[8..].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let year: i64 = s[..4].parse().ok()?;
    let month: i64 = s[5..7].parse().ok()?;
    let day: i64 = s[8..].parse().ok()?;
    if year < 1 || !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    Some((year, month, day))
}

/// Days since 1970-01-01 (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Parses "HH:MM" into minutes since midnight.
fn parse_hhmm(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 5 || b[2] != b':' {
        return None;
    }
    if !b[..2].iter().all(u8::is_ascii_digit) || !b[3..].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let h: i64 = s[..2].parse().ok()?;
    let m: i64 = s[3..].parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    Some(h * 60 + m)
}

/// Formats day number + minutes (may exceed one day) as "YYYY-MM-DDTHH:MM:00".
fn format_datetime(day_number: i64, minutes: i64) -> String {
    let day_number = day_number + minutes.div_euclid(1440);
    let mins = minutes.rem_euclid(1440);
    let (y, m, d) = civil_from_days(day_number);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:00", mins / 60, mins % 60)
}

// --- shared queries ---------------------------------------------------------

fn slot_booking_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SlotBookingResponse> {
    Ok(SlotBookingResponse {
        id: row.get(0)?,
        slot_id: row.get(1)?,
        client_id: row.get(2)?,
        subscription_id: row.get(3)?,
        status: row.get(4)?,
        reschedule_from_booking_id: row.get(5)?,
        created_at: row.get(6)?,
    })
}

const SLOT_BOOKING_COLUMNS: &str =
    "id, slot_id, client_id, subscription_id, status, reschedule_from_booking_id, created_at";

fn load_slot_booking(
    conn: &rusqlite::Connection,
    booking_id: i64,
) -> Result<Option<SlotBookingResponse>, StatusCode> {
    conn.query_row(
        &format!("SELECT {SLOT_BOOKING_COLUMNS} FROM slot_bookings WHERE id = ?1"),
        [booking_id],
        slot_booking_from_row,
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn slot_bookings_where(
    conn: &rusqlite::Connection,
    sql_tail: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<SlotBookingResponse>, StatusCode> {
    let mut stmt = conn
        .prepare(&format!("SELECT {SLOT_BOOKING_COLUMNS} FROM slot_bookings {sql_tail}"))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map(params, slot_booking_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(rows)
}

fn count_bookings(
    conn: &rusqlite::Connection,
    slot_id: i64,
    status: &str,
) -> Result<i64, StatusCode> {
    conn.query_row(
        "SELECT COUNT(*) FROM slot_bookings WHERE slot_id = ?1 AND status = ?2",
        (slot_id, status),
        |row| row.get(0),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

struct SlotRow {
    id: i64,
    trainer_id: i64,
    starts_at: String,
    ends_at: String,
    capacity: i64,
    status: String,
}

fn slot_row_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SlotRow> {
    Ok(SlotRow {
        id: row.get(0)?,
        trainer_id: row.get(1)?,
        starts_at: row.get(2)?,
        ends_at: row.get(3)?,
        capacity: row.get(4)?,
        status: row.get(5)?,
    })
}

const SLOT_COLUMNS: &str = "id, trainer_id, starts_at, ends_at, capacity, status";

fn load_slot(conn: &rusqlite::Connection, slot_id: i64) -> Result<Option<SlotRow>, StatusCode> {
    conn.query_row(
        &format!("SELECT {SLOT_COLUMNS} FROM trainer_slots WHERE id = ?1"),
        [slot_id],
        slot_row_from_row,
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// Builds the calendar representation of a slot.
/// viewer_client: None for the trainer view, Some(client_id) for a client view.
fn slot_view(
    conn: &rusqlite::Connection,
    slot: SlotRow,
    viewer_client: Option<i64>,
) -> Result<TrainerSlotResponse, StatusCode> {
    let confirmed_count = count_bookings(conn, slot.id, "confirmed")?;
    let spots_remaining = (slot.capacity - confirmed_count).max(0);
    let available = slot.status == "open" && spots_remaining > 0;

    let (pending_count, bookings, my_booking) = match viewer_client {
        None => {
            let pending = count_bookings(conn, slot.id, "pending_approval")?;
            let bookings = slot_bookings_where(
                conn,
                "WHERE slot_id = ?1 AND status IN ('pending_approval', 'confirmed') ORDER BY id",
                [slot.id],
            )?;
            (Some(pending), Some(bookings), None)
        }
        Some(client_id) => {
            let mine = slot_bookings_where(
                conn,
                "WHERE slot_id = ?1 AND client_id = ?2 AND status IN ('pending_approval', 'confirmed') ORDER BY id DESC LIMIT 1",
                (slot.id, client_id),
            )?
            .into_iter()
            .next();
            (None, None, mine)
        }
    };

    Ok(TrainerSlotResponse {
        id: slot.id,
        trainer_id: slot.trainer_id,
        starts_at: slot.starts_at,
        ends_at: slot.ends_at,
        capacity: slot.capacity,
        status: slot.status,
        confirmed_count,
        pending_count,
        spots_remaining,
        available,
        bookings,
        my_booking,
    })
}

/// Returns the link (status, calendar_shared) between trainer and client, if any.
fn trainer_client_link(
    conn: &rusqlite::Connection,
    trainer_id: i64,
    client_id: i64,
) -> Result<Option<(String, bool)>, StatusCode> {
    conn.query_row(
        "SELECT status, calendar_shared FROM trainer_clients WHERE trainer_id = ?1 AND client_id = ?2",
        (trainer_id, client_id),
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0)),
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn require_active_link(
    conn: &rusqlite::Connection,
    trainer_id: i64,
    client_id: i64,
) -> Result<bool, StatusCode> {
    match trainer_client_link(conn, trainer_id, client_id)? {
        Some((status, shared)) if status == "active" => Ok(shared),
        _ => Err(StatusCode::FORBIDDEN),
    }
}

/// If a subscription is given, it must exist (404) and belong to this trainer
/// and client (400).
fn check_subscription_for(
    conn: &rusqlite::Connection,
    subscription_id: Option<i64>,
    trainer_id: i64,
    client_id: i64,
) -> Result<(), StatusCode> {
    let Some(subscription_id) = subscription_id else {
        return Ok(());
    };
    let sub: Option<(i64, i64)> = conn
        .query_row(
            "SELECT trainer_id, client_id FROM subscriptions WHERE id = ?1",
            [subscription_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match sub {
        None => Err(StatusCode::NOT_FOUND),
        Some((t, c)) if t == trainer_id && c == client_id => Ok(()),
        Some(_) => Err(StatusCode::BAD_REQUEST),
    }
}

// --- slots & calendar -------------------------------------------------------

async fn create_trainer_slot(
    State(state): State<AppState>,
    Path(trainer_id): Path<i64>,
    Json(payload): Json<CreateSlotRequest>,
) -> Result<(StatusCode, Json<TrainerSlotResponse>), StatusCode> {
    let starts_at = payload.starts_at.trim();
    let ends_at = payload.ends_at.trim();
    let capacity = payload.capacity.unwrap_or(1);

    if starts_at.is_empty() || ends_at.is_empty() || starts_at >= ends_at || capacity <= 0 {
        return Err(StatusCode::BAD_REQUEST);
    }

    let conn = state.db.lock().await;
    require_role(&conn, trainer_id, "trainer")?;

    conn.execute(
        "INSERT INTO trainer_slots (trainer_id, starts_at, ends_at, capacity) VALUES (?1, ?2, ?3, ?4)",
        (trainer_id, starts_at, ends_at, capacity),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let slot_id = conn.last_insert_rowid();
    let slot = load_slot(&conn, slot_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(slot_view(&conn, slot, None)?)))
}

async fn get_trainer_calendar(
    State(state): State<AppState>,
    Path(trainer_id): Path<i64>,
    Query(query): Query<CalendarQuery>,
) -> Result<Json<Vec<TrainerSlotResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    require_role(&conn, trainer_id, "trainer")?;

    let viewer_client = match query.viewer_id {
        None => None,
        Some(viewer_id) if viewer_id == trainer_id => None,
        Some(viewer_id) => {
            let shared = require_active_link(&conn, trainer_id, viewer_id)?;
            if !shared {
                return Err(StatusCode::FORBIDDEN);
            }
            Some(viewer_id)
        }
    };

    let mut stmt = conn
        .prepare(&format!(
            "SELECT {SLOT_COLUMNS} FROM trainer_slots
             WHERE trainer_id = ?1
               AND (?2 IS NULL OR starts_at >= ?2)
               AND (?3 IS NULL OR starts_at < ?3)
             ORDER BY starts_at, id"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let slots = stmt
        .query_map(
            (trainer_id, query.from.as_deref(), query.to.as_deref()),
            slot_row_from_row,
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut out = Vec::with_capacity(slots.len());
    for slot in slots {
        out.push(slot_view(&conn, slot, viewer_client)?);
    }
    Ok(Json(out))
}

// --- recurring usual times & week generation --------------------------------

async fn create_recurring_booking(
    State(state): State<AppState>,
    Path(trainer_id): Path<i64>,
    Json(payload): Json<CreateRecurringBookingRequest>,
) -> Result<(StatusCode, Json<RecurringBookingResponse>), StatusCode> {
    if !(0..=6).contains(&payload.day_of_week)
        || parse_hhmm(&payload.start_time).is_none()
        || payload.duration_min <= 0
    {
        return Err(StatusCode::BAD_REQUEST);
    }

    let conn = state.db.lock().await;
    require_role(&conn, trainer_id, "trainer")?;
    require_active_link(&conn, trainer_id, payload.client_id)?;
    check_subscription_for(&conn, payload.subscription_id, trainer_id, payload.client_id)?;

    conn.execute(
        "INSERT INTO recurring_bookings (trainer_id, client_id, subscription_id, day_of_week, start_time, duration_min) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (
            trainer_id,
            payload.client_id,
            payload.subscription_id,
            payload.day_of_week,
            &payload.start_time,
            payload.duration_min,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let id = conn.last_insert_rowid();
    let created = conn
        .query_row(
            "SELECT id, trainer_id, client_id, subscription_id, day_of_week, start_time, duration_min, active, created_at FROM recurring_bookings WHERE id = ?1",
            [id],
            |row| {
                Ok(RecurringBookingResponse {
                    id: row.get(0)?,
                    trainer_id: row.get(1)?,
                    client_id: row.get(2)?,
                    subscription_id: row.get(3)?,
                    day_of_week: row.get(4)?,
                    start_time: row.get(5)?,
                    duration_min: row.get(6)?,
                    active: row.get::<_, i64>(7)? != 0,
                    created_at: row.get(8)?,
                })
            },
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((StatusCode::CREATED, Json(created)))
}

async fn generate_schedule(
    State(state): State<AppState>,
    Path(trainer_id): Path<i64>,
    Json(payload): Json<GenerateScheduleRequest>,
) -> Result<Json<GenerateScheduleResponse>, StatusCode> {
    let Some((y, m, d)) = parse_date(payload.week_start.trim()) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let week_start_day = days_from_civil(y, m, d);
    let default_capacity = payload.default_capacity.unwrap_or(1);
    if default_capacity <= 0 {
        return Err(StatusCode::BAD_REQUEST);
    }

    let mut conn = state.db.lock().await;
    require_role(&conn, trainer_id, "trainer")?;

    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let recurring: Vec<(i64, Option<i64>, i64, String, i64)> = {
        let mut stmt = tx
            .prepare(
                "SELECT rb.client_id, rb.subscription_id, rb.day_of_week, rb.start_time, rb.duration_min
                 FROM recurring_bookings rb
                 JOIN trainer_clients tc
                   ON tc.trainer_id = rb.trainer_id AND tc.client_id = rb.client_id AND tc.status = 'active'
                 WHERE rb.trainer_id = ?1 AND rb.active = 1
                 ORDER BY rb.day_of_week, rb.start_time, rb.id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([trainer_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };

    let mut slots_created = 0;
    let mut bookings_created = 0;
    let mut slot_ids: Vec<i64> = Vec::new();

    for (client_id, subscription_id, day_of_week, start_time, duration_min) in recurring {
        let Some(start_min) = parse_hhmm(&start_time) else {
            continue;
        };
        let day = week_start_day + day_of_week;
        let starts_at = format_datetime(day, start_min);
        let ends_at = format_datetime(day, start_min + duration_min);

        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM trainer_slots WHERE trainer_id = ?1 AND starts_at = ?2 AND ends_at = ?3 AND status = 'open' ORDER BY id LIMIT 1",
                (trainer_id, &starts_at, &ends_at),
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let slot_id = match existing {
            Some(id) => id,
            None => {
                tx.execute(
                    "INSERT INTO trainer_slots (trainer_id, starts_at, ends_at, capacity) VALUES (?1, ?2, ?3, ?4)",
                    (trainer_id, &starts_at, &ends_at, default_capacity),
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                slots_created += 1;
                tx.last_insert_rowid()
            }
        };
        if !slot_ids.contains(&slot_id) {
            slot_ids.push(slot_id);
        }

        let already: Option<i64> = tx
            .query_row(
                "SELECT id FROM slot_bookings WHERE slot_id = ?1 AND client_id = ?2 AND status IN ('pending_approval', 'confirmed') LIMIT 1",
                (slot_id, client_id),
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if already.is_some() {
            continue;
        }

        // Don't overbook: skip this client if the slot is already full.
        let capacity: i64 = tx
            .query_row(
                "SELECT capacity FROM trainer_slots WHERE id = ?1",
                [slot_id],
                |row| row.get(0),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let confirmed: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM slot_bookings WHERE slot_id = ?1 AND status = 'confirmed'",
                [slot_id],
                |row| row.get(0),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if confirmed >= capacity {
            continue;
        }

        tx.execute(
            "INSERT INTO slot_bookings (slot_id, client_id, subscription_id, status) VALUES (?1, ?2, ?3, 'confirmed')",
            (slot_id, client_id, subscription_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        bookings_created += 1;
    }

    let mut slots = Vec::with_capacity(slot_ids.len());
    for slot_id in slot_ids {
        let slot = load_slot(&tx, slot_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
        slots.push(slot_view(&tx, slot, None)?);
    }
    slots.sort_by(|a, b| a.starts_at.cmp(&b.starts_at).then(a.id.cmp(&b.id)));

    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(GenerateScheduleResponse {
        slots_created,
        bookings_created,
        slots,
    }))
}

// --- bookings, reschedules, approvals --------------------------------------

async fn create_slot_booking(
    State(state): State<AppState>,
    Path(slot_id): Path<i64>,
    Json(payload): Json<CreateSlotBookingRequest>,
) -> Result<(StatusCode, Json<SlotBookingResponse>), StatusCode> {
    let mut conn = state.db.lock().await;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some(slot) = load_slot(&tx, slot_id)? else {
        return Err(StatusCode::NOT_FOUND);
    };
    if slot.status != "open" {
        return Err(StatusCode::BAD_REQUEST);
    }

    let calendar_shared = require_active_link(&tx, slot.trainer_id, payload.client_id)?;
    check_subscription_for(&tx, payload.subscription_id, slot.trainer_id, payload.client_id)?;

    let is_trainer_booking = payload.booked_by == Some(slot.trainer_id);
    if !is_trainer_booking && !calendar_shared {
        return Err(StatusCode::FORBIDDEN);
    }
    let status = if is_trainer_booking {
        "confirmed"
    } else {
        "pending_approval"
    };

    if let Some(old_id) = payload.reschedule_from_booking_id {
        let old: Option<(i64, i64, String, i64)> = tx
            .query_row(
                "SELECT b.client_id, b.slot_id, b.status, s.trainer_id
                 FROM slot_bookings b JOIN trainer_slots s ON s.id = b.slot_id
                 WHERE b.id = ?1",
                [old_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let Some((old_client, old_slot, old_status, old_trainer)) = old else {
            return Err(StatusCode::NOT_FOUND);
        };
        if old_client != payload.client_id {
            return Err(StatusCode::FORBIDDEN);
        }
        if old_trainer != slot.trainer_id {
            return Err(StatusCode::FORBIDDEN);
        }
        if old_status != "confirmed" {
            return Err(StatusCode::BAD_REQUEST);
        }
        if old_slot == slot_id {
            return Err(StatusCode::BAD_REQUEST);
        }
    }

    let duplicate: Option<i64> = tx
        .query_row(
            "SELECT id FROM slot_bookings WHERE slot_id = ?1 AND client_id = ?2 AND status IN ('pending_approval', 'confirmed') LIMIT 1",
            (slot_id, payload.client_id),
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if duplicate.is_some() {
        return Err(StatusCode::CONFLICT);
    }

    let confirmed: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM slot_bookings WHERE slot_id = ?1 AND status = 'confirmed'",
            [slot_id],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if confirmed >= slot.capacity {
        return Err(StatusCode::CONFLICT);
    }

    tx.execute(
        "INSERT INTO slot_bookings (slot_id, client_id, subscription_id, status, reschedule_from_booking_id) VALUES (?1, ?2, ?3, ?4, ?5)",
        (
            slot_id,
            payload.client_id,
            payload.subscription_id,
            status,
            payload.reschedule_from_booking_id,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let booking_id = tx.last_insert_rowid();

    // Trainer moving a client directly: free the old spot right away.
    if is_trainer_booking {
        if let Some(old_id) = payload.reschedule_from_booking_id {
            tx.execute(
                "UPDATE slot_bookings SET status = 'canceled' WHERE id = ?1",
                [old_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
    }

    let created = load_slot_booking(&tx, booking_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_booking(
    State(state): State<AppState>,
    Path(booking_id): Path<i64>,
    Json(payload): Json<BookingActionRequest>,
) -> Result<Json<SlotBookingResponse>, StatusCode> {
    if payload.action != "approve" && payload.action != "decline" && payload.action != "cancel" {
        return Err(StatusCode::BAD_REQUEST);
    }

    let mut conn = state.db.lock().await;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let booking = load_slot_booking(&tx, booking_id)?.ok_or(StatusCode::NOT_FOUND)?;
    let slot = load_slot(&tx, booking.slot_id)?.ok_or(StatusCode::NOT_FOUND)?;

    match payload.action.as_str() {
        "approve" => {
            if payload.actor_id != slot.trainer_id {
                return Err(StatusCode::FORBIDDEN);
            }
            if booking.status != "pending_approval" {
                return Err(StatusCode::BAD_REQUEST);
            }
            if slot.status != "open" {
                return Err(StatusCode::BAD_REQUEST);
            }
            let confirmed: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM slot_bookings WHERE slot_id = ?1 AND status = 'confirmed'",
                    [slot.id],
                    |row| row.get(0),
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if confirmed >= slot.capacity {
                return Err(StatusCode::CONFLICT);
            }
            tx.execute(
                "UPDATE slot_bookings SET status = 'confirmed' WHERE id = ?1",
                [booking_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

            if let Some(old_id) = booking.reschedule_from_booking_id {
                tx.execute(
                    "UPDATE slot_bookings SET status = 'canceled' WHERE id = ?1 AND status = 'confirmed'",
                    [old_id],
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            }
        }
        "decline" => {
            if payload.actor_id != slot.trainer_id {
                return Err(StatusCode::FORBIDDEN);
            }
            if booking.status != "pending_approval" {
                return Err(StatusCode::BAD_REQUEST);
            }
            tx.execute(
                "UPDATE slot_bookings SET status = 'declined' WHERE id = ?1",
                [booking_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        _ => {
            if payload.actor_id != booking.client_id && payload.actor_id != slot.trainer_id {
                return Err(StatusCode::FORBIDDEN);
            }
            if booking.status != "pending_approval" && booking.status != "confirmed" {
                return Err(StatusCode::BAD_REQUEST);
            }
            tx.execute(
                "UPDATE slot_bookings SET status = 'canceled' WHERE id = ?1",
                [booking_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
    }

    let updated = load_slot_booking(&tx, booking_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

// ---------------------------------------------------------------------------
// Exercise library & recovery check
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct ExerciseResponse {
    id: i64,
    name: String,
    muscle_group: String,
    equipment: Option<String>,
    is_custom: bool,
    created_at: String,
}

#[derive(Deserialize)]
struct ListExercisesQuery {
    muscle_group: Option<String>,
    q: Option<String>,
}

#[derive(Deserialize)]
struct CreateExerciseRequest {
    name: String,
    muscle_group: String,
    equipment: Option<String>,
}

#[derive(Deserialize)]
struct RecoveryCheckQuery {
    date: Option<String>,
    exercise_name: Option<String>,
    muscle_group: Option<String>,
    user_id: Option<i64>,
}

#[derive(Serialize)]
struct RecoveryCheckResponse {
    same_exercise_dates: Vec<String>,
    same_muscle_dates: Vec<String>,
    warning: Option<String>,
}

fn exercise_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ExerciseResponse> {
    Ok(ExerciseResponse {
        id: row.get(0)?,
        name: row.get(1)?,
        muscle_group: row.get(2)?,
        equipment: row.get(3)?,
        is_custom: row.get::<_, i64>(4)? != 0,
        created_at: row.get(5)?,
    })
}

const EXERCISE_COLUMNS: &str = "id, name, muscle_group, equipment, is_custom, created_at";

async fn list_exercises(
    State(state): State<AppState>,
    Query(query): Query<ListExercisesQuery>,
) -> Result<Json<Vec<ExerciseResponse>>, StatusCode> {
    let muscle_group = query
        .muscle_group
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_lowercase);
    if let Some(m) = muscle_group.as_deref() {
        if !is_valid_muscle_group(m) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let q = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(str::to_lowercase);

    let conn = state.db.lock().await;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {EXERCISE_COLUMNS} FROM exercises
             WHERE (?1 IS NULL OR muscle_group = ?1)
               AND (?2 IS NULL OR instr(lower(name), ?2) > 0)
             ORDER BY muscle_group, name COLLATE NOCASE"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let exercises = stmt
        .query_map((muscle_group.as_deref(), q.as_deref()), exercise_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(exercises))
}

async fn create_exercise(
    State(state): State<AppState>,
    Json(payload): Json<CreateExerciseRequest>,
) -> Result<(StatusCode, Json<ExerciseResponse>), StatusCode> {
    let name = payload.name.trim();
    let muscle_group = payload.muscle_group.trim().to_lowercase();
    if name.is_empty() || !is_valid_muscle_group(&muscle_group) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let equipment = payload
        .equipment
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(str::to_lowercase);

    let conn = state.db.lock().await;

    // Case-insensitive duplicate check (the UNIQUE COLLATE NOCASE constraint is
    // the final guard against races).
    if find_exercise_by_name(&conn, name)?.is_some() {
        return Err(StatusCode::CONFLICT);
    }

    if let Err(err) = conn.execute(
        "INSERT INTO exercises (name, muscle_group, equipment, is_custom) VALUES (?1, ?2, ?3, 1)",
        (name, &muscle_group, equipment.as_deref()),
    ) {
        return Err(if is_constraint_violation(&err) {
            StatusCode::CONFLICT
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        });
    }

    let id = conn.last_insert_rowid();
    let created = conn
        .query_row(
            &format!("SELECT {EXERCISE_COLUMNS} FROM exercises WHERE id = ?1"),
            [id],
            exercise_from_row,
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((StatusCode::CREATED, Json(created)))
}

/// Formats a day count back to "YYYY-MM-DD".
fn date_string(day_number: i64) -> String {
    let (y, m, d) = civil_from_days(day_number);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Distinct session dates (newest first) in [from, to] for this user where a
/// block matches the exercise (by linked id or case-insensitive name).
fn exercise_dates(
    conn: &rusqlite::Connection,
    user_id: i64,
    from: &str,
    to: &str,
    exercise_id: Option<i64>,
    exercise_name: &str,
) -> Result<Vec<String>, StatusCode> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT s.session_date
             FROM sessions s JOIN blocks b ON b.session_id = s.id
             WHERE s.user_id = ?1
               AND s.archived_at IS NULL
               AND s.session_date BETWEEN ?2 AND ?3
               AND ((?4 IS NOT NULL AND b.exercise_id = ?4) OR b.exercise_name = ?5 COLLATE NOCASE)
             ORDER BY s.session_date DESC",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map((user_id, from, to, exercise_id, exercise_name), |row| {
            row.get::<_, String>(0)
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(rows)
}

/// Distinct session dates (newest first) in [from, to] for this user where a
/// block trained this muscle group (stored on the block, or via its library link).
fn muscle_dates(
    conn: &rusqlite::Connection,
    user_id: i64,
    from: &str,
    to: &str,
    muscle_group: &str,
) -> Result<Vec<String>, StatusCode> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT s.session_date
             FROM sessions s JOIN blocks b ON b.session_id = s.id
             WHERE s.user_id = ?1
               AND s.archived_at IS NULL
               AND s.session_date BETWEEN ?2 AND ?3
               AND COALESCE(b.muscle_group, (SELECT e.muscle_group FROM exercises e WHERE e.id = b.exercise_id)) = ?4
             ORDER BY s.session_date DESC",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map((user_id, from, to, muscle_group), |row| row.get::<_, String>(0))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(rows)
}

async fn recovery_check(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(mut query): Query<RecoveryCheckQuery>,
) -> Result<Json<RecoveryCheckResponse>, StatusCode> {
    let requested_muscle = match query.muscle_group.as_deref().map(str::trim) {
        Some(m) if !m.is_empty() => {
            let m = m.to_lowercase();
            if !is_valid_muscle_group(&m) {
                return Err(StatusCode::BAD_REQUEST);
            }
            Some(m)
        }
        _ => None,
    };
    let exercise_name = query
        .exercise_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string);

    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    match query.user_id {
        None => query.user_id = Some(authed.id),
        Some(target) if !can_access_user(&conn, target, &authed)? => {
            query.user_id = Some(authed.id);
        }
        Some(_) => {}
    }

    let date = match query.date.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => {
            if !is_valid_date(d) {
                return Err(StatusCode::BAD_REQUEST);
            }
            d.to_string()
        }
        None => conn
            .query_row("SELECT date('now')", [], |row| row.get::<_, String>(0))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
    };
    let (y, m, d) = parse_date(&date).ok_or(StatusCode::BAD_REQUEST)?;
    let day = days_from_civil(y, m, d);
    let from = date_string(day - 3);
    let to = date_string(day - 1);
    // "Within the last 2 days" = the day before and two days before.
    let two_days_ago = date_string(day - 2);

    let user_id = match query.user_id {
        Some(id) => id,
        None => conn
            .query_row("SELECT id FROM users ORDER BY id LIMIT 1", [], |row| {
                row.get::<_, i64>(0)
            })
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .ok_or(StatusCode::NOT_FOUND)?,
    };

    // Resolve the exercise in the library (for id matching and its muscle group).
    let library = match exercise_name.as_deref() {
        Some(name) => find_exercise_by_name(&conn, name)?,
        None => None,
    };
    let muscle_group = requested_muscle.or_else(|| library.as_ref().map(|(_, _, mg)| mg.clone()));

    let same_exercise_dates = match exercise_name.as_deref() {
        Some(name) => exercise_dates(
            &conn,
            user_id,
            &from,
            &to,
            library.as_ref().map(|(id, _, _)| *id),
            name,
        )?,
        None => vec![],
    };
    let same_muscle_dates = match muscle_group.as_deref() {
        Some(mg) => muscle_dates(&conn, user_id, &from, &to, mg)?,
        None => vec![],
    };

    let recent = |dates: &[String]| -> Vec<String> {
        dates
            .iter()
            .filter(|d| d.as_str() >= two_days_ago.as_str())
            .cloned()
            .collect()
    };

    let recent_exercise = recent(&same_exercise_dates);
    let recent_muscle = recent(&same_muscle_dates);

    let warning = if !recent_exercise.is_empty() {
        let display_name = library
            .as_ref()
            .map(|(_, n, _)| n.clone())
            .or_else(|| exercise_name.clone())
            .unwrap_or_default();
        Some(format!(
            "You already did {} on {} - hitting the same lift back-to-back can hurt recovery.",
            display_name,
            recent_exercise.join(", ")
        ))
    } else if !recent_muscle.is_empty() {
        Some(format!(
            "You trained {} on {} - consider giving it 48h to recover.",
            muscle_group.clone().unwrap_or_default(),
            recent_muscle.join(", ")
        ))
    } else {
        None
    };

    Ok(Json(RecoveryCheckResponse {
        same_exercise_dates,
        same_muscle_dates,
        warning,
    }))
}

/// Opens (and seeds) the database at `db_path` and builds the API router.
/// Use `":memory:"` for an isolated in-memory database (handy for tests).

// ---------------------------------------------------------------------------
// Workout templates (built-in starters + user-saved)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct TemplateBlockResponse {
    id: i64,
    exercise_id: Option<i64>,
    exercise_name: String,
    muscle_group: Option<String>,
    block_type: String,
    default_sets: i64,
    sort_order: i64,
}

#[derive(Serialize)]
struct TemplateResponse {
    id: i64,
    user_id: Option<i64>,
    name: String,
    goal: String,
    is_builtin: bool,
    created_at: String,
    blocks: Vec<TemplateBlockResponse>,
}

#[derive(Deserialize)]
struct ListTemplatesQuery {
    goal: Option<String>,
    user_id: Option<i64>,
}

#[derive(Deserialize)]
struct CreateTemplateBlockRequest {
    exercise_id: Option<i64>,
    exercise_name: Option<String>,
    muscle_group: Option<String>,
    block_type: Option<String>,
    default_sets: Option<i64>,
}

#[derive(Deserialize)]
struct CreateTemplateRequest {
    name: String,
    goal: Option<String>,
    user_id: Option<i64>,
    blocks: Option<Vec<CreateTemplateBlockRequest>>,
}

#[derive(Deserialize)]
struct UpdateTemplateRequest {
    name: Option<String>,
    goal: Option<String>,
    blocks: Option<Vec<CreateTemplateBlockRequest>>,
}

#[derive(Deserialize)]
struct SaveTemplateRequest {
    name: Option<String>,
    goal: Option<String>,
}

fn load_template(
    conn: &rusqlite::Connection,
    template_id: i64,
) -> rusqlite::Result<Option<TemplateResponse>> {
    let template = conn
        .query_row(
            "SELECT id, user_id, name, goal, is_builtin, created_at FROM workout_templates WHERE id = ?1",
            [template_id],
            |row| {
                Ok(TemplateResponse {
                    id: row.get(0)?,
                    user_id: row.get(1)?,
                    name: row.get(2)?,
                    goal: row.get(3)?,
                    is_builtin: row.get::<_, i64>(4)? != 0,
                    created_at: row.get(5)?,
                    blocks: vec![],
                })
            },
        )
        .optional()?;
    let Some(mut template) = template else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(
        "SELECT id, exercise_id, exercise_name, muscle_group, block_type, default_sets, sort_order
         FROM template_blocks WHERE template_id = ?1 ORDER BY sort_order, id",
    )?;
    template.blocks = stmt
        .query_map([template_id], |row| {
            Ok(TemplateBlockResponse {
                id: row.get(0)?,
                exercise_id: row.get(1)?,
                exercise_name: row.get(2)?,
                muscle_group: row.get(3)?,
                block_type: row.get(4)?,
                default_sets: row.get(5)?,
                sort_order: row.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(template))
}

/// Resolves the owner for a custom template: explicit user, else the first user.
fn template_owner(conn: &rusqlite::Connection, user_id: Option<i64>) -> Result<i64, StatusCode> {
    match user_id {
        Some(id) => {
            if !user_exists(conn, id)? {
                return Err(StatusCode::NOT_FOUND);
            }
            Ok(id)
        }
        None => conn
            .query_row("SELECT id FROM users ORDER BY id LIMIT 1", [], |row| row.get(0))
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .ok_or(StatusCode::NOT_FOUND),
    }
}

#[derive(Serialize)]
struct TemplateScheduleEntry {
    day_of_week: i64,
    template_id: i64,
    template_name: String,
    goal: String,
}

#[derive(Deserialize)]
struct SetTemplateScheduleRequest {
    template_id: Option<i64>,
}

fn load_template_schedule(
    conn: &rusqlite::Connection,
    user_id: i64,
) -> rusqlite::Result<Vec<TemplateScheduleEntry>> {
    let mut stmt = conn.prepare(
        "SELECT s.day_of_week, s.template_id, t.name, t.goal
         FROM template_schedule s
         JOIN workout_templates t ON t.id = s.template_id
         WHERE s.user_id = ?1
         ORDER BY s.day_of_week ASC",
    )?;
    let rows = stmt
        .query_map([user_id], |row| {
            Ok(TemplateScheduleEntry {
                day_of_week: row.get(0)?,
                template_id: row.get(1)?,
                template_name: row.get(2)?,
                goal: row.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

async fn get_template_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<TemplateScheduleEntry>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let entries = load_template_schedule(&conn, authed.id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(entries))
}

async fn set_template_schedule_day(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(day_of_week): Path<i64>,
    Json(payload): Json<SetTemplateScheduleRequest>,
) -> Result<Json<Vec<TemplateScheduleEntry>>, StatusCode> {
    if !(0..=6).contains(&day_of_week) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;

    match payload.template_id {
        None => {
            conn.execute(
                "DELETE FROM template_schedule WHERE user_id = ?1 AND day_of_week = ?2",
                (authed.id, day_of_week),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        Some(template_id) => {
            let accessible: Option<i64> = conn
                .query_row(
                    "SELECT id FROM workout_templates WHERE id = ?1 AND archived_at IS NULL AND (is_builtin = 1 OR user_id = ?2)",
                    (template_id, authed.id),
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if accessible.is_none() {
                return Err(StatusCode::NOT_FOUND);
            }
            conn.execute(
                "INSERT INTO template_schedule (user_id, day_of_week, template_id)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(user_id, day_of_week) DO UPDATE SET template_id = excluded.template_id",
                (authed.id, day_of_week, template_id),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
    }

    let entries = load_template_schedule(&conn, authed.id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(entries))
}

async fn list_templates(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(mut query): Query<ListTemplatesQuery>,
) -> Result<Json<Vec<TemplateResponse>>, StatusCode> {
    let goal = query.goal.as_deref().map(str::trim).filter(|g| !g.is_empty());
    if let Some(g) = goal {
        if !is_valid_goal(g) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let target = query.user_id.unwrap_or(authed.id);
    if target != authed.id && !(authed.role == "trainer" && can_access_user(&conn, target, &authed)?) {
        return Err(StatusCode::FORBIDDEN);
    }
    // Built-ins plus the target user's templates.
    query.user_id = Some(target);
    let ids: Vec<i64> = {
        let mut stmt = conn
            .prepare(
                "SELECT id FROM workout_templates
                 WHERE archived_at IS NULL
                   AND (is_builtin = 1 OR ?1 IS NULL OR user_id = ?1)
                   AND (?2 IS NULL OR goal = ?2)
                 ORDER BY is_builtin DESC, id ASC",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((query.user_id, goal), |row| row.get(0))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let mut out = Vec::new();
    for id in ids {
        if let Some(t) = load_template(&conn, id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)? {
            out.push(t);
        }
    }
    Ok(Json(out))
}

async fn create_template(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut payload): Json<CreateTemplateRequest>,
) -> Result<(StatusCode, Json<TemplateResponse>), StatusCode> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let goal = payload.goal.as_deref().map(str::trim).unwrap_or("custom").to_string();
    if !is_valid_goal(&goal) {
        return Err(StatusCode::BAD_REQUEST);
    }

    // Validate blocks up front.
    struct PlannedBlock {
        exercise_id: Option<i64>,
        exercise_name: Option<String>,
        muscle_group: Option<String>,
        block_type: String,
        default_sets: i64,
    }
    let mut planned = Vec::new();
    for b in payload.blocks.unwrap_or_default() {
        let exercise_name = b
            .exercise_name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string);
        if exercise_name.is_none() && b.exercise_id.is_none() {
            return Err(StatusCode::BAD_REQUEST);
        }
        // Default block_type: explicit, else inferred later from the muscle group.
        let block_type = b.block_type.as_deref().unwrap_or("").to_string();
        if !block_type.is_empty() && block_type != "strength" && block_type != "conditioning" {
            return Err(StatusCode::BAD_REQUEST);
        }
        let muscle_group = match b.muscle_group.as_deref().map(str::trim) {
            Some(m) if !is_valid_muscle_group(m) => return Err(StatusCode::BAD_REQUEST),
            Some(m) => Some(m.to_string()),
            None => None,
        };
        let default_sets = b.default_sets.unwrap_or(3);
        if !(0..=50).contains(&default_sets) {
            return Err(StatusCode::BAD_REQUEST);
        }
        planned.push(PlannedBlock {
            exercise_id: b.exercise_id,
            exercise_name,
            muscle_group,
            block_type,
            default_sets,
        });
    }

    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    match payload.user_id {
        None => payload.user_id = Some(authed.id),
        Some(other) if !can_access_user(&conn, other, &authed)? => {
            return Err(StatusCode::FORBIDDEN);
        }
        Some(_) => {}
    }
    let owner = template_owner(&conn, payload.user_id)?;
    let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute(
        "INSERT INTO workout_templates (user_id, name, goal, is_builtin) VALUES (?1, ?2, ?3, 0)",
        (owner, &name, &goal),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let template_id = tx.last_insert_rowid();

    for (index, b) in planned.iter().enumerate() {
        // Link to the library by id or name, filling in missing name / muscle group.
        let lib: Option<(i64, String, String)> = match b.exercise_id {
            Some(id) => tx
                .query_row(
                    "SELECT id, name, muscle_group FROM exercises WHERE id = ?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            None => tx
                .query_row(
                    "SELECT id, name, muscle_group FROM exercises WHERE name = ?1 COLLATE NOCASE",
                    [b.exercise_name.clone().unwrap_or_default()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        };
        if b.exercise_id.is_some() && lib.is_none() {
            return Err(StatusCode::NOT_FOUND);
        }
        let exercise_name = b
            .exercise_name
            .clone()
            .or_else(|| lib.as_ref().map(|l| l.1.clone()))
            .unwrap_or_default();
        let muscle_group = b
            .muscle_group
            .clone()
            .or_else(|| lib.as_ref().map(|l| l.2.clone()));
        let block_type = if !b.block_type.is_empty() {
            b.block_type.clone()
        } else if muscle_group.as_deref() == Some("conditioning") {
            "conditioning".to_string()
        } else {
            "strength".to_string()
        };
        tx.execute(
            "INSERT INTO template_blocks (template_id, exercise_id, exercise_name, muscle_group, block_type, default_sets, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (
                template_id,
                lib.as_ref().map(|l| l.0),
                &exercise_name,
                &muscle_group,
                &block_type,
                b.default_sets,
                (index + 1) as i64,
            ),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    let created = load_template(&tx, template_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_template(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(template_id): Path<i64>,
    Json(payload): Json<UpdateTemplateRequest>,
) -> Result<Json<TemplateResponse>, StatusCode> {
    let name = payload.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    if payload.name.is_some() && name.is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let goal = payload.goal.as_deref().map(str::trim).map(str::to_string);
    if let Some(g) = goal.as_deref() {
        if !is_valid_goal(g) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }

    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let existing: Option<(Option<i64>, bool)> = conn
        .query_row(
            "SELECT user_id, is_builtin FROM workout_templates WHERE id = ?1 AND archived_at IS NULL",
            [template_id],
            |row| Ok((row.get(0)?, row.get::<_, i64>(1)? != 0)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((owner_id, is_builtin)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    if is_builtin {
        return Err(StatusCode::FORBIDDEN);
    }
    let owner_id = owner_id.ok_or(StatusCode::FORBIDDEN)?;
    if owner_id != authed.id && !(authed.role == "trainer" && can_access_user(&conn, owner_id, &authed)?) {
        return Err(StatusCode::FORBIDDEN);
    }

    let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if let Some(name) = name {
        tx.execute(
            "UPDATE workout_templates SET name = ?1 WHERE id = ?2",
            (&name, template_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(goal) = goal {
        tx.execute(
            "UPDATE workout_templates SET goal = ?1 WHERE id = ?2",
            (&goal, template_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(blocks) = payload.blocks {
        struct PlannedBlock {
            exercise_id: Option<i64>,
            exercise_name: Option<String>,
            muscle_group: Option<String>,
            block_type: String,
            default_sets: i64,
        }
        let mut planned = Vec::new();
        for b in blocks {
            let default_sets = b.default_sets.unwrap_or(3);
            if !(0..=50).contains(&default_sets) {
                return Err(StatusCode::BAD_REQUEST);
            }
            let exercise_name = b
                .exercise_name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_string);
            if exercise_name.is_none() && b.exercise_id.is_none() {
                return Err(StatusCode::BAD_REQUEST);
            }
            let block_type = b.block_type.unwrap_or_default();
            if !block_type.is_empty() && block_type != "strength" && block_type != "conditioning" {
                return Err(StatusCode::BAD_REQUEST);
            }
            let muscle_group = match b.muscle_group.as_deref().map(str::trim) {
                Some(m) if !is_valid_muscle_group(m) => return Err(StatusCode::BAD_REQUEST),
                Some(m) => Some(m.to_string()),
                None => None,
            };
            planned.push(PlannedBlock {
                exercise_id: b.exercise_id,
                exercise_name,
                muscle_group,
                block_type,
                default_sets,
            });
        }
        tx.execute("DELETE FROM template_blocks WHERE template_id = ?1", [template_id])
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        for (index, b) in planned.iter().enumerate() {
            let lib: Option<(i64, String, String)> = match b.exercise_id {
                Some(id) => tx
                    .query_row(
                        "SELECT id, name, muscle_group FROM exercises WHERE id = ?1",
                        [id],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )
                    .optional()
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
                None => tx
                    .query_row(
                        "SELECT id, name, muscle_group FROM exercises WHERE name = ?1 COLLATE NOCASE",
                        [b.exercise_name.clone().unwrap_or_default()],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )
                    .optional()
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            };
            if b.exercise_id.is_some() && lib.is_none() {
                return Err(StatusCode::NOT_FOUND);
            }
            let exercise_name = b
                .exercise_name
                .clone()
                .or_else(|| lib.as_ref().map(|l| l.1.clone()))
                .unwrap_or_default();
            let muscle_group = b
                .muscle_group
                .clone()
                .or_else(|| lib.as_ref().map(|l| l.2.clone()));
            let block_type = if !b.block_type.is_empty() {
                b.block_type.clone()
            } else if muscle_group.as_deref() == Some("conditioning") {
                "conditioning".to_string()
            } else {
                "strength".to_string()
            };
            tx.execute(
                "INSERT INTO template_blocks (template_id, exercise_id, exercise_name, muscle_group, block_type, default_sets, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                (
                    template_id,
                    lib.as_ref().map(|l| l.0),
                    &exercise_name,
                    &muscle_group,
                    &block_type,
                    b.default_sets,
                    (index + 1) as i64,
                ),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
    }
    let updated = load_template(&tx, template_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

async fn delete_template(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(template_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let existing: Option<(Option<i64>, bool)> = conn
        .query_row(
            "SELECT user_id, is_builtin FROM workout_templates WHERE id = ?1 AND archived_at IS NULL",
            [template_id],
            |row| Ok((row.get(0)?, row.get::<_, i64>(1)? != 0)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((owner_id, is_builtin)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    if is_builtin {
        return Err(StatusCode::FORBIDDEN);
    }
    let owner_id = owner_id.ok_or(StatusCode::FORBIDDEN)?;
    if owner_id != authed.id && !(authed.role == "trainer" && can_access_user(&conn, owner_id, &authed)?) {
        return Err(StatusCode::FORBIDDEN);
    }
    conn.execute(
        "UPDATE workout_templates SET archived_at = datetime('now') WHERE id = ?1",
        [template_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn save_session_template(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
    body: axum::body::Bytes,
) -> Result<(StatusCode, Json<TemplateResponse>), StatusCode> {
    // Body is optional.
    let payload: SaveTemplateRequest = if body.iter().all(u8::is_ascii_whitespace) {
        SaveTemplateRequest { name: None, goal: None }
    } else {
        serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?
    };

    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;
    let session: Option<(i64, String, Option<String>)> = conn
        .query_row(
            "SELECT user_id, title, goal FROM sessions WHERE id = ?1",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((user_id, title, session_goal)) = session else {
        return Err(StatusCode::NOT_FOUND);
    };

    let name = payload
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(title.trim())
        .to_string();
    let goal = match payload.goal.as_deref().map(str::trim).filter(|g| !g.is_empty()) {
        Some(g) => {
            if !is_valid_goal(g) {
                return Err(StatusCode::BAD_REQUEST);
            }
            g.to_string()
        }
        None => session_goal
            .filter(|g| is_valid_goal(g))
            .unwrap_or_else(|| "custom".to_string()),
    };

    let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute(
        "INSERT INTO workout_templates (user_id, name, goal, is_builtin) VALUES (?1, ?2, ?3, 0)",
        (user_id, &name, &goal),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let template_id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO template_blocks (template_id, exercise_id, exercise_name, muscle_group, block_type, default_sets, sort_order)
         SELECT ?1, b.exercise_id, b.exercise_name, b.muscle_group, b.block_type,
                (SELECT COUNT(*) FROM sets st WHERE st.block_id = b.id),
                b.sort_order
         FROM blocks b WHERE b.session_id = ?2 AND b.archived_at IS NULL ORDER BY b.sort_order, b.id",
        (template_id, session_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let created = load_template(&tx, template_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}


// ---------------------------------------------------------------------------
// Email + password auth (Argon2id hashes, opaque tokens stored as SHA-256)
// ---------------------------------------------------------------------------

const AUTH_COOKIE: &str = "gym_note_session";

#[derive(Serialize, Clone, Debug)]
struct UserSummary {
    id: i64,
    name: String,
    email: String,
    phone: Option<String>,
    role: String,
    is_admin: bool,
    default_weight_unit: String,
    default_rest_sec: i64,
    warn_minutes: i64,
}

#[derive(Deserialize)]
struct RegisterRequest {
    name: String,
    email: String,
    password: String,
    phone: Option<String>,
    role: Option<String>,
    invite_code: Option<String>,
}

#[derive(Deserialize)]
struct LoginRequest {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct UpdateMeRequest {
    name: Option<String>,
    phone: Option<String>,
    current_password: Option<String>,
    new_password: Option<String>,
    default_weight_unit: Option<String>,
    default_rest_sec: Option<i64>,
    warn_minutes: Option<i64>,
    role: Option<String>,
}

type ApiError = (StatusCode, Json<serde_json::Value>);

fn api_error(status: StatusCode, message: &str) -> ApiError {
    (status, Json(serde_json::json!({ "error": message })))
}

fn db_error() -> ApiError {
    api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error")
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn sha256_hex(input: &str) -> String {
    use sha2::{Digest, Sha256};
    hex_encode(&Sha256::digest(input.as_bytes()))
}

/// 32 random bytes, hex-encoded (64 chars).
fn generate_token() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex_encode(&bytes)
}

fn hash_password(password: &str) -> Result<String, ApiError> {
    use argon2::password_hash::{rand_core::OsRng, PasswordHasher, SaltString};
    let salt = SaltString::generate(&mut OsRng);
    argon2::Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Could not hash password"))
}

fn verify_password(password: &str, stored: &str) -> bool {
    use argon2::password_hash::{PasswordHash, PasswordVerifier};
    match PasswordHash::new(stored) {
        Ok(parsed) => argon2::Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

fn is_valid_email(email: &str) -> bool {
    email.contains('@') && email.contains('.') && !email.contains(char::is_whitespace)
}

/// Raw token from the session cookie, or from the Authorization: Bearer header.
fn extract_token(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(token) = auth.strip_prefix("Bearer ") {
            let token = token.trim();
            if !token.is_empty() {
                return Some(token.to_string());
            }
        }
    }
    let cookies = headers.get(header::COOKIE).and_then(|v| v.to_str().ok())?;
    for part in cookies.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix("gym_note_session=") {
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// Returns the logged-in user for this request, if the token is valid and unexpired.
fn extract_auth_user(
    headers: &HeaderMap,
    db: &rusqlite::Connection,
) -> Result<Option<UserSummary>, StatusCode> {
    let Some(token) = extract_token(headers) else {
        return Ok(None);
    };
    let token_hash = sha256_hex(&token);
    db.query_row(
        "SELECT u.id, u.name, u.email, u.phone, u.role, u.is_admin,
                u.default_weight_unit, u.default_rest_sec, u.warn_minutes
         FROM auth_sessions a JOIN users u ON u.id = a.user_id
         WHERE a.token_hash = ?1 AND a.expires_at > datetime('now')",
        [token_hash],
        |row| {
            Ok(UserSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                email: row.get(2)?,
                phone: row.get(3)?,
                role: row.get(4)?,
                is_admin: row.get::<_, i64>(5)? != 0,
                default_weight_unit: row.get(6)?,
                default_rest_sec: row.get(7)?,
                warn_minutes: row.get(8)?,
            })
        },
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// Creates a login token row and returns the raw token.
fn create_auth_session(db: &rusqlite::Connection, user_id: i64) -> Result<String, ApiError> {
    let token = generate_token();
    db.execute(
        "INSERT INTO auth_sessions (token_hash, user_id, expires_at) VALUES (?1, ?2, datetime('now', '+30 days'))",
        (sha256_hex(&token), user_id),
    )
    .map_err(|_| db_error())?;
    Ok(token)
}

fn session_cookie(token: &str) -> HeaderValue {
    HeaderValue::from_str(&format!(
        "{AUTH_COOKIE}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age=2592000"
    ))
    .expect("cookie header is valid ascii")
}

fn clear_cookie() -> HeaderValue {
    HeaderValue::from_static("gym_note_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0")
}

fn load_user_summary(db: &rusqlite::Connection, user_id: i64) -> Result<Option<UserSummary>, ApiError> {
    db.query_row(
        "SELECT id, name, email, phone, role, is_admin,
                default_weight_unit, default_rest_sec, warn_minutes
         FROM users WHERE id = ?1",
        [user_id],
        |row| {
            Ok(UserSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                email: row.get(2)?,
                phone: row.get(3)?,
                role: row.get(4)?,
                is_admin: row.get::<_, i64>(5)? != 0,
                default_weight_unit: row.get(6)?,
                default_rest_sec: row.get(7)?,
                warn_minutes: row.get(8)?,
            })
        },
    )
    .optional()
    .map_err(|_| db_error())
}

async fn auth_register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<RegisterRequest>,
) -> Result<(StatusCode, [(HeaderName, HeaderValue); 1], Json<UserSummary>), ApiError> {
    enforce_rate_limit(&state, &headers, "register", 5)?;
    let name = payload.name.trim().to_string();
    let email = normalize_email(&payload.email);
    let role = payload.role.as_deref().map(str::trim).unwrap_or("client").to_string();
    if name.is_empty() {
        return Err(api_error(StatusCode::BAD_REQUEST, "Name is required"));
    }
    if !is_valid_email(&email) {
        return Err(api_error(StatusCode::BAD_REQUEST, "Enter a valid email address"));
    }
    if payload.password.len() < 8 {
        return Err(api_error(StatusCode::BAD_REQUEST, "Password must be at least 8 characters"));
    }
    if role != "client" && role != "trainer" {
        return Err(api_error(StatusCode::BAD_REQUEST, "Role must be client or trainer"));
    }
    let phone = normalize_note(payload.phone);

    let password_hash = hash_password(&payload.password)?;
    let mut conn = state.db.lock().await;
    let bootstrap = needs_setup(&conn)?;
    let tx = conn.transaction().map_err(|_| db_error())?;

    // Invite check (unless this is the first-time admin setup).
    let mut invite_request_id: Option<i64> = None;
    if !bootstrap {
        let invalid = || api_error(StatusCode::FORBIDDEN, "Invalid or expired invite code for this email.");
        let code = payload.invite_code.as_deref().map(normalize_invite_code).unwrap_or_default();
        if code.is_empty() {
            return Err(invalid());
        }
        let found: Option<(i64, Option<String>)> = tx
            .query_row(
                "SELECT id, code_hash FROM signup_requests
                 WHERE email = ?1 AND status = 'approved' AND expires_at > datetime('now')",
                [&email],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|_| db_error())?;
        match found {
            Some((id, Some(stored))) if stored == sha256_hex(&code) => invite_request_id = Some(id),
            _ => return Err(invalid()),
        }
    }

    let taken: Option<i64> = tx
        .query_row("SELECT id FROM users WHERE email = ?1 COLLATE NOCASE", [&email], |r| r.get(0))
        .optional()
        .map_err(|_| db_error())?;
    if taken.is_some() {
        return Err(api_error(StatusCode::CONFLICT, "An account with that email already exists"));
    }
    tx.execute(
        "INSERT INTO users (name, email, phone, role, password_hash, is_admin) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (&name, &email, &phone, &role, &password_hash, bootstrap as i64),
    )
    .map_err(|e| {
        if is_constraint_violation(&e) {
            api_error(StatusCode::CONFLICT, "An account with that email already exists")
        } else {
            db_error()
        }
    })?;
    let user_id = tx.last_insert_rowid();
    if let Some(req_id) = invite_request_id {
        tx.execute(
            "UPDATE signup_requests SET status = 'used', code_hash = NULL WHERE id = ?1",
            [req_id],
        )
        .map_err(|_| db_error())?;
    }
    tx.commit().map_err(|_| db_error())?;
    let token = create_auth_session(&conn, user_id)?;
    let user = load_user_summary(&conn, user_id)?.ok_or_else(db_error)?;
    Ok((
        StatusCode::CREATED,
        [(header::SET_COOKIE, session_cookie(&token))],
        Json(user),
    ))
}

async fn auth_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> Result<(StatusCode, [(HeaderName, HeaderValue); 1], Json<UserSummary>), ApiError> {
    enforce_rate_limit(&state, &headers, "login", 15)?;
    let email = normalize_email(&payload.email);
    let invalid = || api_error(StatusCode::UNAUTHORIZED, "Invalid email or password");
    let conn = state.db.lock().await;
    let found: Option<(i64, Option<String>)> = conn
        .query_row(
            "SELECT id, password_hash FROM users WHERE email = ?1 COLLATE NOCASE",
            [&email],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| db_error())?;
    let Some((user_id, stored)) = found else {
        return Err(invalid());
    };
    let Some(stored) = stored else {
        return Err(invalid());
    };
    if !verify_password(&payload.password, &stored) {
        return Err(invalid());
    }
    let token = create_auth_session(&conn, user_id)?;
    let user = load_user_summary(&conn, user_id)?.ok_or_else(db_error)?;
    Ok((
        StatusCode::OK,
        [(header::SET_COOKIE, session_cookie(&token))],
        Json(user),
    ))
}

async fn auth_logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> (StatusCode, [(HeaderName, HeaderValue); 1]) {
    if let Some(token) = extract_token(&headers) {
        let conn = state.db.lock().await;
        let _ = conn.execute("DELETE FROM auth_sessions WHERE token_hash = ?1", [sha256_hex(&token)]);
    }
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, clear_cookie())])
}

async fn auth_me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<UserSummary>, StatusCode> {
    let conn = state.db.lock().await;
    match extract_auth_user(&headers, &conn)? {
        Some(user) => Ok(Json(user)),
        None => Err(StatusCode::UNAUTHORIZED),
    }
}

async fn auth_update_me(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateMeRequest>,
) -> Result<Json<UserSummary>, ApiError> {
    let conn = state.db.lock().await;
    let user = extract_auth_user(&headers, &conn)
        .map_err(|_| db_error())?
        .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;

    let name = match payload.name.as_deref().map(str::trim) {
        Some("") => return Err(api_error(StatusCode::BAD_REQUEST, "Name cannot be empty")),
        other => other.map(str::to_string),
    };
    if let Some(role) = payload.role.as_deref().map(str::trim) {
        if role != "client" && role != "trainer" {
            return Err(api_error(StatusCode::BAD_REQUEST, "Role must be client or trainer"));
        }
        conn.execute("UPDATE users SET role = ?1 WHERE id = ?2", (role, user.id))
            .map_err(|_| db_error())?;
    }

    let mut new_hash: Option<String> = None;
    if let Some(new_password) = payload.new_password.as_deref() {
        let Some(current) = payload.current_password.as_deref() else {
            return Err(api_error(StatusCode::BAD_REQUEST, "Current password is required"));
        };
        if new_password.len() < 8 {
            return Err(api_error(StatusCode::BAD_REQUEST, "Password must be at least 8 characters"));
        }
        let stored: Option<String> = conn
            .query_row("SELECT password_hash FROM users WHERE id = ?1", [user.id], |r| r.get(0))
            .optional()
            .map_err(|_| db_error())?
            .flatten();
        let ok = stored.as_deref().is_some_and(|h| verify_password(current, h));
        if !ok {
            return Err(api_error(StatusCode::UNAUTHORIZED, "Current password is incorrect"));
        }
        new_hash = Some(hash_password(new_password)?);
    }

    if let Some(name) = &name {
        conn.execute("UPDATE users SET name = ?1 WHERE id = ?2", (name, user.id))
            .map_err(|_| db_error())?;
    }
    if let Some(phone) = payload.phone {
        let phone = normalize_note(Some(phone));
        conn.execute("UPDATE users SET phone = ?1 WHERE id = ?2", (&phone, user.id))
            .map_err(|_| db_error())?;
    }
    if let Some(hash) = &new_hash {
        conn.execute("UPDATE users SET password_hash = ?1 WHERE id = ?2", (hash, user.id))
            .map_err(|_| db_error())?;
    }
    if let Some(unit) = payload.default_weight_unit.as_deref().map(str::trim) {
        if !is_valid_weight_unit(unit) {
            return Err(api_error(StatusCode::BAD_REQUEST, "default_weight_unit must be lb or kg"));
        }
        conn.execute(
            "UPDATE users SET default_weight_unit = ?1 WHERE id = ?2",
            (unit, user.id),
        )
        .map_err(|_| db_error())?;
    }
    if let Some(rest_sec) = payload.default_rest_sec {
        if rest_sec < 5 {
            return Err(api_error(StatusCode::BAD_REQUEST, "default_rest_sec must be at least 5"));
        }
        conn.execute(
            "UPDATE users SET default_rest_sec = ?1 WHERE id = ?2",
            (rest_sec, user.id),
        )
        .map_err(|_| db_error())?;
    }
    if let Some(warn_min) = payload.warn_minutes {
        if warn_min < 1 {
            return Err(api_error(StatusCode::BAD_REQUEST, "warn_minutes must be at least 1"));
        }
        conn.execute(
            "UPDATE users SET warn_minutes = ?1 WHERE id = ?2",
            (warn_min, user.id),
        )
        .map_err(|_| db_error())?;
    }
    let updated = load_user_summary(&conn, user.id)?.ok_or_else(db_error)?;
    Ok(Json(updated))
}

/// Requires a valid, unexpired login token; otherwise returns 401.
fn require_auth(
    headers: &HeaderMap,
    db: &rusqlite::Connection,
) -> Result<UserSummary, StatusCode> {
    extract_auth_user(headers, db)?.ok_or(StatusCode::UNAUTHORIZED)
}

/// True if 'authed' is the target user or a trainer with an active link to them.
fn can_access_user(
    db: &rusqlite::Connection,
    target_user_id: i64,
    authed: &UserSummary,
) -> Result<bool, StatusCode> {
    if target_user_id == authed.id {
        return Ok(true);
    }
    if authed.role != "trainer" {
        return Ok(false);
    }
    let linked: Option<()> = db
        .query_row(
            "SELECT 1 FROM trainer_clients WHERE trainer_id = ?1 AND client_id = ?2 AND status = 'active'",
            (authed.id, target_user_id),
            |_| Ok(()),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(linked.is_some())
}

/// True if 'authed' may access this session: the owner, or a trainer with an
/// active link to the owner (full client access).
fn can_access_session(db: &rusqlite::Connection, session_id: i64, authed: &UserSummary) -> Result<bool, StatusCode> {
    let owner: Option<i64> = db
        .query_row(
            "SELECT user_id FROM sessions WHERE id = ?1",
            [session_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(owner) = owner else {
        return Ok(false);
    };
    if owner == authed.id {
        return Ok(true);
    }
    if authed.role != "trainer" {
        return Ok(false);
    }
    can_access_user(db, owner, authed)
}

/// Returns 404 unless the session exists and is accessible to 'authed'.
fn require_session_access(
    db: &rusqlite::Connection,
    session_id: i64,
    authed: &UserSummary,
) -> Result<(), StatusCode> {
    if !can_access_session(db, session_id, authed)? {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(())
}

/// Returns 404 unless the block exists and its parent session is accessible to 'authed'.
fn require_block_access(
    db: &rusqlite::Connection,
    block_id: i64,
    authed: &UserSummary,
) -> Result<i64, StatusCode> {
    let session_id: Option<i64> = db
        .query_row("SELECT session_id FROM blocks WHERE id = ?1", [block_id], |r| r.get(0))
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(session_id) = session_id else {
        return Err(StatusCode::NOT_FOUND);
    };
    require_session_access(db, session_id, authed)?;
    Ok(session_id)
}

/// Returns 404 unless the set exists and its parent session is accessible to 'authed'.
fn require_set_access(
    db: &rusqlite::Connection,
    set_id: i64,
    authed: &UserSummary,
) -> Result<i64, StatusCode> {
    let session_id: Option<i64> = db
        .query_row(
            "SELECT b.session_id FROM sets s JOIN blocks b ON b.id = s.block_id WHERE s.id = ?1",
            [set_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(session_id) = session_id else {
        return Err(StatusCode::NOT_FOUND);
    };
    require_session_access(db, session_id, authed)?;
    Ok(session_id)
}

/// Blocks unauthenticated requests on protected API routes with 401 JSON.
async fn require_auth_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let conn = state.db.lock().await;
    let authed = extract_auth_user(req.headers(), &conn);
    drop(conn);
    match authed {
        Ok(Some(_)) => next.run(req).await,
        Ok(None) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "Please sign in." })),
        )
            .into_response(),
        Err(status) => status.into_response(),
    }
}


// ---------------------------------------------------------------------------
// Invite-only waitlist: request access, honeypot, flagging, rate limiting, admin approval
// ---------------------------------------------------------------------------

const REQUEST_RECEIVED: &str = "Request received! You'll get an invite code once approved.";
const RATE_LIMIT_MESSAGE: &str = "Too many attempts. Please wait a few minutes and try again.";
const RATE_WINDOW: std::time::Duration = std::time::Duration::from_secs(15 * 60);
const MAX_PENDING_REQUESTS: i64 = 500;

/// In-memory sliding-window limiter keyed by (bucket, client_ip).
#[derive(Default)]
struct RateLimiter {
    hits: std::sync::Mutex<std::collections::HashMap<(String, String), Vec<Instant>>>,
}

impl RateLimiter {
    /// Records a hit and returns false when the bucket is over its limit for this IP.
    fn check(&self, bucket: &str, ip: &str, limit: usize) -> bool {
        let now = Instant::now();
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        let entry = hits.entry((bucket.to_string(), ip.to_string())).or_default();
        entry.retain(|t| now.duration_since(*t) < RATE_WINDOW);
        if entry.len() >= limit {
            return false;
        }
        entry.push(now);
        true
    }
}

fn client_ip(headers: &HeaderMap) -> String {
    let from_header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.split(',').next().unwrap_or("").trim().to_string())
            .filter(|v| !v.is_empty())
    };
    from_header("x-forwarded-for")
        .or_else(|| from_header("x-real-ip"))
        .unwrap_or_else(|| "local".to_string())
}

fn enforce_rate_limit(state: &AppState, headers: &HeaderMap, bucket: &str, limit: usize) -> Result<(), ApiError> {
    let ip = client_ip(headers);
    if state.rate_limiter.check(bucket, &ip, limit) {
        Ok(())
    } else {
        Err(api_error(StatusCode::TOO_MANY_REQUESTS, RATE_LIMIT_MESSAGE))
    }
}

const DISPOSABLE_DOMAINS: &[&str] = &[
    "mailinator.com",
    "tempmail.com",
    "guerrillamail.com",
    "10minutemail.com",
    "yopmail.com",
    "throwaway.email",
    "trashmail.com",
    "sharklasers.com",
    "dispostable.com",
    "fakeinbox.com",
    "getnada.com",
];

/// Strict-ish email format: one '@', non-empty local part, domain containing '.', no spaces, <= 254 chars.
fn is_strict_email(email: &str) -> bool {
    if email.is_empty() || email.len() > 254 || email.contains(char::is_whitespace) {
        return false;
    }
    let mut parts = email.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if local.is_empty() || domain.is_empty() || !domain.contains('.') {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    labels.iter().all(|l| !l.is_empty())
}

/// Returns a flag reason for suspicious emails, or None.
fn suspicious_email_reason(email: &str) -> Option<&'static str> {
    let domain = email.rsplit('@').next().unwrap_or("");
    if DISPOSABLE_DOMAINS
        .iter()
        .any(|d| domain == *d || domain.ends_with(&format!(".{d}")))
    {
        return Some("disposable_domain");
    }
    let local = email.split('@').next().unwrap_or("");
    let junk = matches!(email, "test@test.com" | "a@b.c" | "test@example.com" | "admin@admin.com")
        || email.contains("..")
        || local.starts_with('.')
        || local.ends_with('.')
        || matches!(local, "test" | "asdf" | "aaa" | "abc" | "fake" | "spam" | "none" | "noone")
        || domain.rsplit('.').next().is_some_and(|tld| tld.len() < 2);
    if junk {
        Some("suspicious_pattern")
    } else {
        None
    }
}

fn needs_setup(db: &rusqlite::Connection) -> Result<bool, ApiError> {
    let admins: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM users WHERE is_admin = 1 AND password_hash IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .map_err(|_| db_error())?;
    Ok(admins == 0)
}

/// Invite codes: trim, uppercase, drop spaces and hyphens.
fn normalize_invite_code(code: &str) -> String {
    code.trim()
        .to_uppercase()
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .collect()
}

/// 8 unambiguous chars formatted XXXX-XXXX.
fn generate_invite_code() -> String {
    use rand::RngCore;
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut out = String::new();
    let mut i = 0;
    while i < 8 {
        let mut b = [0u8; 1];
        rand::rngs::OsRng.fill_bytes(&mut b);
        // Rejection sampling keeps the distribution uniform (256 is not a multiple of 32? 256/32 = 8 exactly).
        let idx = (b[0] % 32) as usize;
        if i == 4 {
            out.push('-');
        }
        out.push(ALPHABET[idx] as char);
        i += 1;
    }
    out
}

#[derive(Serialize, Clone, Debug)]
struct SignupRequestRow {
    id: i64,
    email: String,
    status: String,
    flagged_reason: Option<String>,
    expires_at: Option<String>,
    created_at: String,
}

fn signup_row_from_db(row: &rusqlite::Row<'_>) -> rusqlite::Result<SignupRequestRow> {
    Ok(SignupRequestRow {
        id: row.get(0)?,
        email: row.get(1)?,
        status: row.get(2)?,
        flagged_reason: row.get(3)?,
        expires_at: row.get(4)?,
        created_at: row.get(5)?,
    })
}

const SIGNUP_COLS: &str = "id, email, status, flagged_reason, expires_at, created_at";

fn load_signup_request(db: &rusqlite::Connection, id: i64) -> Result<Option<SignupRequestRow>, ApiError> {
    db.query_row(
        &format!("SELECT {SIGNUP_COLS} FROM signup_requests WHERE id = ?1"),
        [id],
        signup_row_from_db,
    )
    .optional()
    .map_err(|_| db_error())
}

async fn auth_status(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let conn = state.db.lock().await;
    Ok(Json(serde_json::json!({ "needs_setup": needs_setup(&conn)? })))
}

#[derive(Deserialize)]
struct RequestAccessBody {
    email: String,
    website: Option<String>,
}

fn received(status: StatusCode) -> (StatusCode, Json<serde_json::Value>) {
    (status, Json(serde_json::json!({ "message": REQUEST_RECEIVED })))
}

async fn auth_request_access(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<RequestAccessBody>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    enforce_rate_limit(&state, &headers, "request_access", 5)?;
    // Honeypot: bots fill the hidden "website" field. Pretend success, store nothing.
    if payload.website.as_deref().is_some_and(|w| !w.trim().is_empty()) {
        return Ok(received(StatusCode::OK));
    }
    let email = normalize_email(&payload.email);
    if !is_strict_email(&email) {
        return Err(api_error(StatusCode::BAD_REQUEST, "Enter a valid email address"));
    }
    let conn = state.db.lock().await;
    // Already registered, or already requested: same generic answer (no account enumeration).
    let registered: Option<i64> = conn
        .query_row(
            "SELECT id FROM users WHERE email = ?1 COLLATE NOCASE AND password_hash IS NOT NULL",
            [&email],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| db_error())?;
    let existing: Option<i64> = conn
        .query_row("SELECT id FROM signup_requests WHERE email = ?1", [&email], |r| r.get(0))
        .optional()
        .map_err(|_| db_error())?;
    if registered.is_some() || existing.is_some() {
        return Ok(received(StatusCode::OK));
    }
    let pending: i64 = conn
        .query_row("SELECT COUNT(*) FROM signup_requests WHERE status = 'pending'", [], |r| r.get(0))
        .map_err(|_| db_error())?;
    if pending >= MAX_PENDING_REQUESTS {
        return Err(api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "The waitlist is full right now. Please try again later.",
        ));
    }
    let flagged = suspicious_email_reason(&email);
    conn.execute(
        "INSERT INTO signup_requests (email, status, flagged_reason) VALUES (?1, 'pending', ?2)",
        (&email, flagged),
    )
    .map_err(|_| db_error())?;
    Ok(received(StatusCode::CREATED))
}

/// Admin guard: 401 if not logged in, 403 if logged in but not an admin.
async fn require_admin(state: &AppState, headers: &HeaderMap) -> Result<UserSummary, ApiError> {
    let conn = state.db.lock().await;
    let user = extract_auth_user(headers, &conn)
        .map_err(|_| db_error())?
        .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    if !user.is_admin {
        return Err(api_error(StatusCode::FORBIDDEN, "Admin access required"));
    }
    Ok(user)
}

async fn admin_list_signup_requests(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<SignupRequestRow>>, ApiError> {
    require_admin(&state, &headers).await?;
    let conn = state.db.lock().await;
    let mut stmt = conn
        .prepare(&format!("SELECT {SIGNUP_COLS} FROM signup_requests ORDER BY id DESC"))
        .map_err(|_| db_error())?;
    let rows = stmt
        .query_map([], signup_row_from_db)
        .map_err(|_| db_error())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| db_error())?;
    Ok(Json(rows))
}

#[derive(Serialize)]
struct ApproveResponse {
    request: SignupRequestRow,
    invite_code: String,
}

async fn admin_approve_signup_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<ApproveResponse>, ApiError> {
    require_admin(&state, &headers).await?;
    let conn = state.db.lock().await;
    let existing = load_signup_request(&conn, id)?.ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Request not found"))?;
    if existing.status == "used" {
        return Err(api_error(StatusCode::CONFLICT, "This invite has already been used"));
    }
    let code = generate_invite_code();
    let code_hash = sha256_hex(&normalize_invite_code(&code));
    conn.execute(
        "UPDATE signup_requests SET status = 'approved', code_hash = ?1, expires_at = datetime('now', '+7 days') WHERE id = ?2",
        (&code_hash, id),
    )
    .map_err(|_| db_error())?;
    let request = load_signup_request(&conn, id)?.ok_or_else(db_error)?;
    Ok(Json(ApproveResponse { request, invite_code: code }))
}

async fn admin_reject_signup_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<SignupRequestRow>, ApiError> {
    require_admin(&state, &headers).await?;
    let conn = state.db.lock().await;
    let existing = load_signup_request(&conn, id)?.ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Request not found"))?;
    if existing.status == "used" {
        return Err(api_error(StatusCode::CONFLICT, "This invite has already been used"));
    }
    conn.execute(
        "UPDATE signup_requests SET status = 'rejected', code_hash = NULL, expires_at = NULL WHERE id = ?1",
        [id],
    )
    .map_err(|_| db_error())?;
    let request = load_signup_request(&conn, id)?.ok_or_else(db_error)?;
    Ok(Json(request))
}

async fn admin_delete_signup_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    require_admin(&state, &headers).await?;
    let conn = state.db.lock().await;
    let n = conn
        .execute("DELETE FROM signup_requests WHERE id = ?1", [id])
        .map_err(|_| db_error())?;
    if n == 0 {
        return Err(api_error(StatusCode::NOT_FOUND, "Request not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn admin_purge_flagged(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&state, &headers).await?;
    let conn = state.db.lock().await;
    let n = conn
        .execute(
            "DELETE FROM signup_requests WHERE flagged_reason IS NOT NULL OR status = 'rejected'",
            [],
        )
        .map_err(|_| db_error())?;
    Ok(Json(serde_json::json!({ "deleted": n })))
}


// ---------------------------------------------------------------------------
// History & Stats: GET /api/stats (logged-in user only, archived sessions excluded)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct StatsQuery {
    unit: Option<String>,
    date: Option<String>,
    exercise: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    user_id: Option<i64>,
}

#[derive(Serialize)]
struct BestWeight {
    exercise_name: String,
    weight: f64,
    unit: String,
    reps: Option<i64>,
    session_date: String,
}

#[derive(Serialize)]
struct WeeklyStat {
    week_start: String,
    workouts: i64,
    completed_sets: i64,
    volume: f64,
}

#[derive(Serialize)]
struct MonthlyStat {
    month: String,
    workouts: i64,
    completed_sets: i64,
    volume: f64,
}

#[derive(Serialize)]
struct YearlyStat {
    year: String,
    workouts: i64,
    completed_sets: i64,
    volume: f64,
}

#[derive(Serialize)]
struct MuscleGroupStat {
    muscle_group: String,
    sets: i64,
}

#[derive(Serialize)]
struct ProgressionPoint {
    session_date: String,
    session_id: i64,
    max_weight: f64,
    est_1rm: f64,
    volume: f64,
    best_reps: Option<i64>,
    sets: i64,
}

#[derive(Serialize)]
struct StatsResponse {
    unit: String,
    total_workouts: i64,
    this_week: i64,
    this_month: i64,
    weekly_streak: i64,
    completed_sets: i64,
    best_weights: Vec<BestWeight>,
    weekly_activity: Vec<WeeklyStat>,
    monthly_activity: Vec<MonthlyStat>,
    yearly_activity: Vec<YearlyStat>,
    muscle_groups: Vec<MuscleGroupStat>,
    exercises: Vec<String>,
    progression_exercise: Option<String>,
    progression: Vec<ProgressionPoint>,
}

/// Monday-based week index for a day number (1970-01-01 was a Thursday).
fn week_index(day: i64) -> i64 {
    (day + 3).div_euclid(7)
}

fn day_to_iso(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn shift_year_month(year: i64, month: i64, delta_months: i64) -> (i64, i64) {
    let total = year * 12 + (month - 1) + delta_months;
    (total.div_euclid(12), total.rem_euclid(12) + 1)
}

fn estimate_1rm(weight: f64, reps: Option<i64>) -> f64 {
    match reps {
        Some(r) if r > 1 => weight * (1.0 + r as f64 / 30.0),
        _ => weight,
    }
}

fn to_unit(in_lb: f64, unit: &str) -> f64 {
    if unit == "kg" {
        round_1(in_lb / LB_PER_KG)
    } else {
        round_1(in_lb)
    }
}

async fn get_stats(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<StatsQuery>,
) -> Result<Json<StatsResponse>, ApiError> {
    let unit = query.unit.as_deref().map(str::trim).unwrap_or("lb").to_string();
    if !is_valid_weight_unit(&unit) {
        return Err(api_error(StatusCode::BAD_REQUEST, "unit must be lb or kg"));
    }
    let conn = state.db.lock().await;
    let user = extract_auth_user(&headers, &conn)
        .map_err(|_| db_error())?
        .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let target_user_id = match query.user_id {
        None => user.id,
        Some(uid) if uid == user.id => user.id,
        Some(uid) if can_access_user(&conn, uid, &user).map_err(|_| db_error())? => uid,
        Some(_) => return Err(api_error(StatusCode::FORBIDDEN, "Not allowed to view this user")),
    };

    // "Today" comes from the browser when given (local date), else the server's UTC date.
    let today = match query.date.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => {
            if !is_valid_date(d) {
                return Err(api_error(StatusCode::BAD_REQUEST, "date must be YYYY-MM-DD"));
            }
            d.to_string()
        }
        None => conn
            .query_row("SELECT date('now')", [], |r| r.get::<_, String>(0))
            .map_err(|_| db_error())?,
    };
    let (y, m, d) = parse_date(&today).ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "date must be YYYY-MM-DD"))?;
    let today_day = days_from_civil(y, m, d);
    let week_start = today_day - (today_day + 3).rem_euclid(7);
    let week_end = week_start + 6;
    let month_prefix = today[..7].to_string();
    let current_week = week_index(today_day);

    let start_date = match query.start_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            if !is_valid_date(s) {
                return Err(api_error(StatusCode::BAD_REQUEST, "start_date must be YYYY-MM-DD"));
            }
            Some(s.to_string())
        }
        None => None,
    };
    let end_date = match query.end_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            if !is_valid_date(s) {
                return Err(api_error(StatusCode::BAD_REQUEST, "end_date must be YYYY-MM-DD"));
            }
            Some(s.to_string())
        }
        None => None,
    };
    let has_custom_range = start_date.is_some() || end_date.is_some();

    let all_dates: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT COALESCE(NULLIF(session_date, ''), substr(created_at, 1, 10)) FROM sessions WHERE user_id = ?1 AND archived_at IS NULL")
            .map_err(|_| db_error())?;
        let rows = stmt
            .query_map([target_user_id], |r| r.get::<_, String>(0))
            .map_err(|_| db_error())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| db_error())?;
        rows
    };

    let in_range = |d_str: &str| -> bool {
        if let Some(sd) = &start_date {
            if d_str < sd.as_str() {
                return false;
            }
        }
        if let Some(ed) = &end_date {
            if d_str > ed.as_str() {
                return false;
            }
        }
        true
    };

    let dates: Vec<String> = all_dates.into_iter().filter(|d_str| in_range(d_str)).collect();
    let total_workouts = dates.len() as i64;

    let mut weekly_map: std::collections::BTreeMap<i64, (i64, i64, f64)> = std::collections::BTreeMap::new();
    let mut monthly_map: std::collections::BTreeMap<String, (i64, i64, f64)> = std::collections::BTreeMap::new();
    let mut yearly_map: std::collections::BTreeMap<String, (i64, i64, f64)> = std::collections::BTreeMap::new();

    if has_custom_range {
        let min_data_date = dates.iter().min().cloned();
        let effective_start = match (&start_date, &min_data_date) {
            (Some(sd), Some(md)) if sd == "1970-01-01" => md.clone(),
            (Some(sd), _) => sd.clone(),
            (None, Some(md)) => md.clone(),
            (None, None) => today.clone(),
        };
        let effective_end = end_date.clone().unwrap_or_else(|| today.clone());
        if let (Some((sy, sm, sd_d)), Some((ey, em, ed_d))) = (parse_date(&effective_start), parse_date(&effective_end)) {
            let s_day = days_from_civil(sy, sm, sd_d);
            let e_day = days_from_civil(ey, em, ed_d);
            if s_day <= e_day {
                let sw = week_index(s_day);
                let ew = week_index(e_day);
                let start_w = if ew - sw > 260 { ew - 260 } else { sw };
                for wi in start_w..=ew {
                    weekly_map.insert(wi, (0, 0, 0.0));
                }
                let mut cur_y = sy;
                let mut cur_m = sm;
                let mut count = 0;
                while (cur_y < ey || (cur_y == ey && cur_m <= em)) && count < 120 {
                    monthly_map.insert(format!("{cur_y:04}-{cur_m:02}"), (0, 0, 0.0));
                    let next = shift_year_month(cur_y, cur_m, 1);
                    cur_y = next.0;
                    cur_m = next.1;
                    count += 1;
                }
                for yy in sy..=ey {
                    yearly_map.insert(format!("{yy:04}"), (0, 0, 0.0));
                }
            }
        }
    } else {
        // Default: last 12 weeks and last 6 months.
        for offset in (0..12).rev() {
            weekly_map.insert(current_week - offset, (0, 0, 0.0));
        }
        for offset in (0..6).rev() {
            let (my, mm) = shift_year_month(y, m, -offset);
            monthly_map.insert(format!("{my:04}-{mm:02}"), (0, 0, 0.0));
        }
        yearly_map.insert(format!("{y:04}"), (0, 0, 0.0));
    }

    let mut this_week = 0;
    let mut this_month = 0;
    let mut weeks = std::collections::HashSet::new();
    for date in &dates {
        if let Some((yy, mm, dd)) = parse_date(date) {
            let day = days_from_civil(yy, mm, dd);
            if day >= week_start && day <= week_end {
                this_week += 1;
            }
            let wi = week_index(day);
            weeks.insert(wi);
            if let Some(entry) = weekly_map.get_mut(&wi) {
                entry.0 += 1;
            }
        }
        if date.starts_with(&month_prefix) {
            this_month += 1;
        }
        if date.len() >= 7 {
            if let Some(entry) = monthly_map.get_mut(&date[..7]) {
                entry.0 += 1;
            }
        }
        if date.len() >= 4 {
            let yr = date[..4].to_string();
            if has_custom_range {
                if let Some(entry) = yearly_map.get_mut(&yr) {
                    entry.0 += 1;
                }
            } else {
                yearly_map.entry(yr).or_insert((0, 0, 0.0)).0 += 1;
            }
        }
    }
    // Streak: consecutive weeks with >= 1 workout, ending this week (or last week if
    // this week has none yet, so an unfinished week doesn't break the streak).
    let mut cursor = if weeks.contains(&current_week) {
        current_week
    } else {
        current_week - 1
    };
    let mut weekly_streak = 0;
    while weeks.contains(&cursor) {
        weekly_streak += 1;
        cursor -= 1;
    }

    // Load all non-archived sets once and compute completed count, weekly/monthly volume,
    // 30-day muscle balance, best weights, exercise list, and per-exercise progression.
    let mut completed_sets: i64 = 0;
    let mut muscle_counts: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    let mut best: std::collections::HashMap<String, (String, f64, Option<i64>, String)> = std::collections::HashMap::new();
    let mut exercise_display: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    // Map: lower_exercise_name -> (session_date, session_id) -> (max_lb, best_reps, best_1rm_lb, vol_lb, sets)
    let mut per_ex_sessions: std::collections::HashMap<
        String,
        std::collections::BTreeMap<(String, i64), (f64, Option<i64>, f64, f64, i64)>,
    > = std::collections::HashMap::new();
    let muscle_window_start = today_day - 29;

    {
        let mut stmt = conn
            .prepare(
                "SELECT s.id, COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)),
                        b.exercise_name, b.muscle_group, b.weight_unit,
                        st.weight, st.reps, st.completed
                 FROM sets st
                 JOIN blocks b ON b.id = st.block_id
                 JOIN sessions s ON s.id = b.session_id
                 WHERE s.user_id = ?1 AND s.archived_at IS NULL AND b.archived_at IS NULL",
            )
            .map_err(|_| db_error())?;
        let rows = stmt
            .query_map([target_user_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<f64>>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, i64>(7)? != 0,
                ))
            })
            .map_err(|_| db_error())?;

        for row in rows {
            let (session_id, date, name, muscle_group, set_unit, weight, reps, completed) =
                row.map_err(|_| db_error())?;
            if !in_range(&date) {
                continue;
            }
            let parsed_day = parse_date(&date).map(|(yy, mm, dd)| days_from_civil(yy, mm, dd));
            let counted_for_volume = completed || reps.is_some();

            if completed {
                completed_sets += 1;
                if let Some(day) = parsed_day {
                    if let Some(entry) = weekly_map.get_mut(&week_index(day)) {
                        entry.1 += 1;
                    }
                }
                if date.len() >= 7 {
                    if let Some(entry) = monthly_map.get_mut(&date[..7]) {
                        entry.1 += 1;
                    }
                }
                if date.len() >= 4 {
                    let yr = date[..4].to_string();
                    if has_custom_range {
                        if let Some(entry) = yearly_map.get_mut(&yr) {
                            entry.1 += 1;
                        }
                    } else {
                        yearly_map.entry(yr).or_insert((0, 0, 0.0)).1 += 1;
                    }
                }
            }

            if let Some(day) = parsed_day {
                let in_muscle_window = if has_custom_range {
                    true
                } else {
                    day >= muscle_window_start && day <= today_day
                };
                if in_muscle_window && (completed || (weight.is_some() && reps.is_some())) {
                    if let Some(mg) = muscle_group.as_deref() {
                        for tag in mg.split(',').map(str::trim).filter(|g| !g.is_empty()) {
                            *muscle_counts.entry(tag.to_lowercase()).or_insert(0) += 1;
                        }
                    }
                }
            }

            if let Some(w) = weight {
                if w > 0.0 && counted_for_volume {
                    let in_lb = if set_unit == "kg" { w * LB_PER_KG } else { w };
                    let vol_lb = in_lb * reps.unwrap_or(0).max(0) as f64;

                    if let Some(day) = parsed_day {
                        if let Some(entry) = weekly_map.get_mut(&week_index(day)) {
                            entry.2 += vol_lb;
                        }
                    }
                    if date.len() >= 7 {
                        if let Some(entry) = monthly_map.get_mut(&date[..7]) {
                            entry.2 += vol_lb;
                        }
                    }
                    if date.len() >= 4 {
                        let yr = date[..4].to_string();
                        if has_custom_range {
                            if let Some(entry) = yearly_map.get_mut(&yr) {
                                entry.2 += vol_lb;
                            }
                        } else {
                            yearly_map.entry(yr).or_insert((0, 0, 0.0)).2 += vol_lb;
                        }
                    }

                    let trimmed = name.trim().to_string();
                    let key = trimmed.to_lowercase();
                    exercise_display.entry(key.clone()).or_insert_with(|| trimmed.clone());

                    let better = match best.get(&key) {
                        Some((_, prev, _, prev_date)) => {
                            in_lb > *prev + 1e-9 || ((in_lb - *prev).abs() <= 1e-9 && date > *prev_date)
                        }
                        None => true,
                    };
                    if better {
                        best.insert(key.clone(), (trimmed.clone(), in_lb, reps, date.clone()));
                    }

                    let est_1rm_lb = estimate_1rm(in_lb, reps);
                    let pt = per_ex_sessions
                        .entry(key)
                        .or_default()
                        .entry((date, session_id))
                        .or_insert((0.0, None, 0.0, 0.0, 0));
                    if in_lb > pt.0 + 1e-9 || ((in_lb - pt.0).abs() <= 1e-9 && reps.unwrap_or(0) > pt.1.unwrap_or(0)) {
                        pt.0 = in_lb;
                        pt.1 = reps;
                    }
                    if est_1rm_lb > pt.2 {
                        pt.2 = est_1rm_lb;
                    }
                    pt.3 += vol_lb;
                    pt.4 += 1;
                }
            }
        }
    }

    let mut best_weights: Vec<BestWeight> = best
        .into_values()
        .map(|(exercise_name, in_lb, reps, session_date)| BestWeight {
            exercise_name,
            weight: to_unit(in_lb, &unit),
            unit: unit.clone(),
            reps,
            session_date,
        })
        .collect();
    best_weights.sort_by(|a, b| {
        b.weight
            .partial_cmp(&a.weight)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.exercise_name.to_lowercase().cmp(&b.exercise_name.to_lowercase()))
    });
    best_weights.truncate(10);

    let weekly_activity: Vec<WeeklyStat> = weekly_map
        .into_iter()
        .map(|(wi, (workouts, completed_sets, vol_lb))| WeeklyStat {
            // Monday of week wi: inverse of week_index(day) = (day + 3) / 7
            week_start: day_to_iso(wi * 7 - 3),
            workouts,
            completed_sets,
            volume: to_unit(vol_lb, &unit),
        })
        .collect();

    let monthly_activity: Vec<MonthlyStat> = monthly_map
        .into_iter()
        .map(|(month, (workouts, completed_sets, vol_lb))| MonthlyStat {
            month,
            workouts,
            completed_sets,
            volume: to_unit(vol_lb, &unit),
        })
        .collect();

    let yearly_activity: Vec<YearlyStat> = yearly_map
        .into_iter()
        .map(|(year, (workouts, completed_sets, vol_lb))| YearlyStat {
            year,
            workouts,
            completed_sets,
            volume: to_unit(vol_lb, &unit),
        })
        .collect();

    let mut muscle_groups: Vec<MuscleGroupStat> = muscle_counts
        .into_iter()
        .map(|(muscle_group, sets)| MuscleGroupStat { muscle_group, sets })
        .collect();
    muscle_groups.sort_by(|a, b| b.sets.cmp(&a.sets).then_with(|| a.muscle_group.cmp(&b.muscle_group)));

    let mut exercises: Vec<String> = exercise_display.values().cloned().collect();
    exercises.sort_by_key(|a| a.to_lowercase());

    // Pick requested exercise (case-insensitive), or default to the one with the most logged sessions.
    let requested_key = query
        .exercise
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let chosen_key = match requested_key {
        Some(k) if per_ex_sessions.contains_key(&k) => Some(k),
        _ => per_ex_sessions
            .iter()
            .max_by(|(ka, va), (kb, vb)| {
                va.len()
                    .cmp(&vb.len())
                    .then_with(|| kb.cmp(ka))
            })
            .map(|(k, _)| k.clone()),
    };

    let progression_exercise = chosen_key.as_ref().and_then(|k| exercise_display.get(k).cloned());
    let progression: Vec<ProgressionPoint> = chosen_key
        .and_then(|k| per_ex_sessions.remove(&k))
        .map(|map| {
            map.into_iter()
                .map(|((session_date, session_id), (max_lb, best_reps, est_1rm_lb, vol_lb, sets))| {
                    ProgressionPoint {
                        session_date,
                        session_id,
                        max_weight: to_unit(max_lb, &unit),
                        est_1rm: to_unit(est_1rm_lb, &unit),
                        volume: to_unit(vol_lb, &unit),
                        best_reps,
                        sets,
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(Json(StatsResponse {
        unit,
        total_workouts,
        this_week,
        this_month,
        weekly_streak,
        completed_sets,
        best_weights,
        weekly_activity,
        monthly_activity,
        yearly_activity,
        muscle_groups,
        exercises,
        progression_exercise,
        progression,
    }))
}

#[derive(Serialize, Deserialize, Clone)]
struct ImportedSet {
    weight: Option<f64>,
    reps: Option<i32>,
    duration_sec: Option<i32>,
    distance_m: Option<f64>,
    calories: Option<i32>,
    completed: bool,
    notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
struct ImportedBlock {
    exercise_name: String,
    block_type: String,
    weight_unit: String,
    notes: Option<String>,
    sets: Vec<ImportedSet>,
}

#[derive(Serialize, Deserialize, Clone)]
struct ImportedSession {
    session_date: String,
    title: String,
    notes: Option<String>,
    weight_unit: String,
    blocks: Vec<ImportedBlock>,
}

#[derive(Serialize)]
struct ParseTrainHeroicResponse {
    sessions: Vec<ImportedSession>,
    total_rows: usize,
    total_sets: usize,
}

#[derive(Deserialize)]
struct ImportTrainHeroicBatchRequest {
    sessions: Vec<ImportedSession>,
}

#[derive(Serialize)]
struct ImportTrainHeroicBatchResponse {
    imported_sessions: usize,
    skipped_sessions: usize,
    imported_blocks: usize,
    imported_sets: usize,
}

#[derive(Deserialize)]
struct TrainHeroicRow {
    #[serde(rename = "WorkoutTitle")]
    workout_title: Option<String>,
    #[serde(rename = "ScheduledDate")]
    scheduled_date: Option<String>,
    #[serde(rename = "RescheduledDate")]
    rescheduled_date: Option<String>,
    #[serde(rename = "WorkoutNotes")]
    workout_notes: Option<String>,
    #[serde(rename = "BlockInstructions")]
    block_instructions: Option<String>,
    #[serde(rename = "BlockNotes")]
    block_notes: Option<String>,
    #[serde(rename = "ExerciseTitle")]
    exercise_title: Option<String>,
    #[serde(rename = "ExerciseData")]
    exercise_data: Option<String>,
    #[serde(rename = "ExerciseNotes")]
    exercise_notes: Option<String>,
}

fn strip_unit_tokens(s: &str) -> (Vec<&str>, Vec<&str>) {
    let mut nums = Vec::new();
    let mut units = Vec::new();
    for raw_tok in s.split(|c: char| c == ',' || c.is_whitespace()) {
        let tok = raw_tok.trim();
        if tok.is_empty() {
            continue;
        }
        if tok.chars().all(|c| c.is_ascii_digit() || c == '.') && tok.chars().any(|c| c.is_ascii_digit()) {
            nums.push(tok);
        } else {
            units.push(tok);
        }
    }
    (nums, units)
}

fn parse_trainheroic_exercise_data(raw: &str) -> (String, String, Vec<ImportedSet>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "x" {
        return ("strength".to_string(), "lb".to_string(), Vec::new());
    }

    let (left_str, right_str) = match trimmed.split_once('x') {
        Some((l, r)) => (l.trim(), r.trim()),
        None => (trimmed, ""),
    };

    let (left_nums, left_units) = strip_unit_tokens(left_str);
    let (right_nums, right_units) = strip_unit_tokens(right_str);

    let left_unit = left_units.first().map(|u| u.to_lowercase()).unwrap_or_default();
    let right_unit = right_units.first().map(|u| u.to_lowercase()).unwrap_or_default();

    let weight_unit = if right_unit == "kilogram" || right_unit == "kg" {
        "kg".to_string()
    } else {
        "lb".to_string()
    };

    let is_conditioning = matches!(
        left_unit.as_str(),
        "meter" | "yard" | "foot" | "second" | "time"
    ) || matches!(
        right_unit.as_str(),
        "time" | "second" | "calorie" | "meter"
    );

    let block_type = if is_conditioning {
        "conditioning".to_string()
    } else {
        "strength".to_string()
    };

    let count = left_nums.len().max(right_nums.len());
    if count == 0 {
        return (block_type, weight_unit, Vec::new());
    }

    let is_weight_unit = right_unit.is_empty()
        || right_unit == "pound"
        || right_unit == "lb"
        || right_unit == "kilogram"
        || right_unit == "kg";

    let mut sets = Vec::with_capacity(count);
    for i in 0..count {
        let l_val = left_nums.get(i).and_then(|s| s.parse::<f64>().ok());
        let r_val = right_nums.get(i).and_then(|s| s.parse::<f64>().ok());

        let mut reps: Option<i32> = None;
        let mut weight: Option<f64> = None;
        let mut duration_sec: Option<i32> = None;
        let mut distance_m: Option<f64> = None;
        let mut calories: Option<i32> = None;
        let mut note_parts: Vec<String> = Vec::new();

        if let Some(lv) = l_val {
            match left_unit.as_str() {
                "meter" => distance_m = Some(lv),
                "yard" => distance_m = Some(round_1(lv * 0.9144)),
                "foot" => distance_m = Some(round_1(lv * 0.3048)),
                "second" | "time" => duration_sec = Some(lv.round() as i32),
                "pound" => weight = Some(lv),
                _ => reps = Some(lv.round() as i32),
            }
        }

        if let Some(rv) = r_val {
            if is_weight_unit && weight.is_none() {
                weight = Some(rv);
            } else if right_unit == "time" || right_unit == "second" {
                duration_sec = Some(rv.round() as i32);
            } else if right_unit == "calorie" {
                calories = Some(rv.round() as i32);
            } else if right_unit == "meter" {
                distance_m = Some(rv);
            } else if right_unit == "percent" {
                note_parts.push(format!("{rv}%"));
            } else if right_unit == "rpe" {
                note_parts.push(format!("RPE {rv}"));
            } else if !right_unit.is_empty() {
                note_parts.push(format!("{rv} {right_unit}"));
            }
        }

        let notes = if note_parts.is_empty() {
            None
        } else {
            Some(note_parts.join(", "))
        };

        sets.push(ImportedSet {
            weight,
            reps,
            duration_sec,
            distance_m,
            calories,
            completed: true,
            notes,
        });
    }

    (block_type, weight_unit, sets)
}

async fn import_trainheroic_parse(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: String,
) -> Result<Json<ParseTrainHeroicResponse>, ApiError> {
    {
        let conn = state.db.lock().await;
        extract_auth_user(&headers, &conn)
            .map_err(|_| db_error())?
            .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    }

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(body.as_bytes());

    let mut session_map: std::collections::BTreeMap<(String, String), ImportedSession> =
        std::collections::BTreeMap::new();
    let mut total_rows = 0usize;
    let mut total_sets = 0usize;

    for result in reader.deserialize::<TrainHeroicRow>() {
        let row = result.map_err(|e| {
            api_error(StatusCode::BAD_REQUEST, &format!("Invalid CSV format: {e}"))
        })?;
        total_rows += 1;

        let resched = row.rescheduled_date.as_deref().map(str::trim).unwrap_or("");
        let sched = row.scheduled_date.as_deref().map(str::trim).unwrap_or("");
        let session_date = if is_valid_date(resched) {
            resched.to_string()
        } else if is_valid_date(sched) {
            sched.to_string()
        } else {
            continue;
        };

        let exercise_name = match row.exercise_title.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => continue,
        };

        let title = match row.workout_title.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => "Imported Workout".to_string(),
        };

        let workout_notes = row
            .workout_notes
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut note_chunks: Vec<String> = Vec::new();
        for opt in [
            row.exercise_notes.as_deref(),
            row.block_notes.as_deref(),
            row.block_instructions.as_deref(),
        ] {
            if let Some(s) = opt.map(str::trim).filter(|s| !s.is_empty()) {
                if !note_chunks.iter().any(|existing| existing == s) {
                    note_chunks.push(s.to_string());
                }
            }
        }
        let block_notes = if note_chunks.is_empty() {
            None
        } else {
            Some(note_chunks.join("\n\n"))
        };

        let (block_type, weight_unit, sets) =
            parse_trainheroic_exercise_data(row.exercise_data.as_deref().unwrap_or(""));
        total_sets += sets.len();

        let entry = session_map
            .entry((session_date.clone(), title.clone()))
            .or_insert_with(|| ImportedSession {
                session_date,
                title,
                notes: workout_notes.clone(),
                weight_unit: weight_unit.clone(),
                blocks: Vec::new(),
            });

        if entry.notes.is_none() && workout_notes.is_some() {
            entry.notes = workout_notes;
        }
        if weight_unit == "kg" {
            entry.weight_unit = "kg".to_string();
        }

        entry.blocks.push(ImportedBlock {
            exercise_name,
            block_type,
            weight_unit,
            notes: block_notes,
            sets,
        });
    }

    let sessions: Vec<ImportedSession> = session_map.into_values().collect();
    Ok(Json(ParseTrainHeroicResponse {
        sessions,
        total_rows,
        total_sets,
    }))
}

async fn import_trainheroic_batch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<ImportTrainHeroicBatchRequest>,
) -> Result<Json<ImportTrainHeroicBatchResponse>, ApiError> {
    let mut conn = state.db.lock().await;
    let user = extract_auth_user(&headers, &conn)
        .map_err(|_| db_error())?
        .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;

    let tx = conn.transaction().map_err(|_| db_error())?;

    let mut imported_sessions = 0usize;
    let mut skipped_sessions = 0usize;
    let mut imported_blocks = 0usize;
    let mut imported_sets = 0usize;

    for sess in payload.sessions {
        let existing_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM sessions WHERE user_id = ?1 AND session_date = ?2 AND title = ?3 AND archived_at IS NULL LIMIT 1",
                (user.id, &sess.session_date, &sess.title),
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| db_error())?;

        if existing_id.is_some() {
            skipped_sessions += 1;
            continue;
        }

        let unit = if sess.weight_unit == "kg" { "kg" } else { "lb" };
        tx.execute(
            "INSERT INTO sessions (user_id, created_by, title, notes, session_date, weight_unit)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (
                user.id,
                user.id,
                &sess.title,
                &sess.notes,
                &sess.session_date,
                unit,
            ),
        )
        .map_err(|_| db_error())?;
        let session_id = tx.last_insert_rowid();
        imported_sessions += 1;

        for (idx, block) in sess.blocks.into_iter().enumerate() {
            let ex_row: Option<(i64, String)> = tx
                .query_row(
                    "SELECT id, muscle_group FROM exercises WHERE LOWER(name) = LOWER(?1) LIMIT 1",
                    [&block.exercise_name],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|_| db_error())?;

            let (exercise_id, muscle_group) = match ex_row {
                Some((id, mg)) => (id, mg),
                None => {
                    let default_mg = "conditioning".to_string();
                    tx.execute(
                        "INSERT INTO exercises (name, muscle_group, equipment, is_custom) VALUES (?1, ?2, '', 1)",
                        (&block.exercise_name, &default_mg),
                    )
                    .map_err(|_| db_error())?;
                    (tx.last_insert_rowid(), default_mg)
                }
            };

            let b_type = if block.block_type == "conditioning" {
                "conditioning"
            } else {
                "strength"
            };
            let b_unit = if block.weight_unit == "kg" { "kg" } else { "lb" };

            tx.execute(
                "INSERT INTO blocks (session_id, exercise_name, block_type, notes, sort_order, exercise_id, muscle_group, weight_unit)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                (
                    session_id,
                    &block.exercise_name,
                    b_type,
                    &block.notes,
                    idx as i32,
                    exercise_id,
                    &muscle_group,
                    b_unit,
                ),
            )
            .map_err(|_| db_error())?;
            let block_id = tx.last_insert_rowid();
            imported_blocks += 1;

            for (set_idx, s) in block.sets.into_iter().enumerate() {
                tx.execute(
                    "INSERT INTO sets (block_id, set_number, weight, reps, duration_sec, distance_m, calories, completed, notes)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    (
                        block_id,
                        (set_idx + 1) as i32,
                        s.weight,
                        s.reps,
                        s.duration_sec,
                        s.distance_m,
                        s.calories,
                        if s.completed { 1 } else { 0 },
                        &s.notes,
                    ),
                )
                .map_err(|_| db_error())?;
                imported_sets += 1;
            }
        }
    }

    tx.commit().map_err(|_| db_error())?;

    Ok(Json(ImportTrainHeroicBatchResponse {
        imported_sessions,
        skipped_sessions,
        imported_blocks,
        imported_sets,
    }))
}

pub fn create_app(db_path: &str) -> rusqlite::Result<Router> {
    create_app_with_web(db_path, None)
}

pub fn create_app_with_web(db_path: &str, web_dir: Option<&str>) -> rusqlite::Result<Router> {
    let conn = db::init_db(db_path)?;

    let state = AppState {
        db: Arc::new(Mutex::new(conn)),
        rate_limiter: Arc::new(RateLimiter::default()),
    };

    let public = Router::new()
        .route("/api/auth/register", post(auth_register))
        .route("/api/auth/login", post(auth_login))
        .route("/api/auth/logout", post(auth_logout))
        .route("/api/auth/me", get(auth_me).patch(auth_update_me))
        .route("/api/auth/status", get(auth_status))
        .route("/api/auth/request-access", post(auth_request_access))
        .route("/api/admin/signup-requests", get(admin_list_signup_requests))
        .route("/api/admin/signup-requests/purge-flagged", post(admin_purge_flagged))
        .route("/api/admin/signup-requests/{id}", delete(admin_delete_signup_request))
        .route("/api/admin/signup-requests/{id}/approve", post(admin_approve_signup_request))
        .route("/api/admin/signup-requests/{id}/reject", post(admin_reject_signup_request));

    let protected = Router::new()
        .route("/api/sessions", get(list_sessions).post(create_session))
        .route("/api/sessions/{id}", get(get_session).patch(update_session).delete(delete_session))
        .route("/api/users", get(list_users).post(create_user))
        .route("/api/exercises", get(list_exercises).post(create_exercise))
        .route("/api/recovery-check", get(recovery_check))
        .route("/api/stats", get(get_stats))
        .route("/api/trainer-clients", post(create_trainer_client))
        .route("/api/trainer-clients/{id}", patch(update_trainer_client))
        .route("/api/trainer-clients/{id}/{action}", post(respond_coach_link))
        .route("/api/trainer/clients", get(trainer_roster).post(add_roster_client))
        .route("/api/coach-links", get(my_coach_links))
        .route("/api/assignments", get(list_assignments).post(create_assignment))
        .route("/api/assignments/{id}", patch(update_assignment).delete(delete_assignment))
        .route("/api/sessions/{id}/comments", get(get_session_feedback).post(create_session_comment))
        .route("/api/sessions/{id}/review", patch(review_session))
        .route(
            "/api/session-comments/{id}",
            patch(update_session_comment).delete(delete_session_comment),
        )
        .route("/api/trainers/{id}/slots", post(create_trainer_slot))
        .route("/api/trainers/{id}/calendar", get(get_trainer_calendar))
        .route("/api/trainers/{id}/recurring-bookings", post(create_recurring_booking))
        .route("/api/trainers/{id}/schedule/generate", post(generate_schedule))
        .route("/api/slots/{id}/bookings", post(create_slot_booking))
        .route("/api/bookings/{id}", patch(update_booking))
        .route("/api/trainers/{id}/clients", get(list_trainer_clients))
        .route("/api/clients/{id}/trainers", get(list_client_trainers))
        .route("/api/trainers/{id}/plans", get(list_trainer_plans).post(create_trainer_plan))
        .route("/api/subscriptions", get(list_subscriptions).post(create_subscription))
        .route("/api/subscriptions/{id}", patch(update_subscription))
        .route("/api/sessions/{id}/blocks", post(create_block))
        .route("/api/templates", get(list_templates).post(create_template))
        .route("/api/templates/{id}", patch(update_template).delete(delete_template))
        .route("/api/template-schedule", get(get_template_schedule))
        .route("/api/template-schedule/{day}", put(set_template_schedule_day))
        .route("/api/sessions/{id}/save-template", post(save_session_template))
        .route("/api/sessions/{id}/restore", post(restore_session))
        .route("/api/sessions/{id}/reset", post(reset_session))
        .route("/api/sessions/{id}/copy", post(copy_session))
        .route("/api/blocks/{id}", patch(update_block).delete(delete_block))
        .route("/api/blocks/{id}/restore", post(restore_block))
        .route("/api/blocks/{id}/sets", post(create_set))
        .route("/api/sets/{id}", patch(update_set).delete(delete_set))
        .route(
            "/api/sets/{id}/video",
            get(get_set_video)
                .post(upload_set_video)
                .delete(delete_set_video)
                .layer(DefaultBodyLimit::max(100 * 1024 * 1024)),
        )
        .route(
            "/api/import/trainheroic/parse",
            post(import_trainheroic_parse).layer(DefaultBodyLimit::max(15 * 1024 * 1024)),
        )
        .route("/api/import/trainheroic/batch", post(import_trainheroic_batch))
        .route(
            "/api/voice/transcribe",
            post(voice_transcribe).layer(DefaultBodyLimit::max(5 * 1024 * 1024)),
        )
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth_middleware));

    let app = public
        .merge(protected)
        .with_state(state);

    let app = if let Some(dir) = web_dir {
        let index = format!("{}/index.html", dir.trim_end_matches('/'));
        app.fallback_service(ServeDir::new(dir).not_found_service(ServeFile::new(index)))
    } else {
        app.route("/", get(|| async { "GymNote Rust Server is Live!" }))
    };

    let app = app.layer(middleware::from_fn(log_requests));

    Ok(app)
}

async fn voice_transcribe(
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<serde_json::Value>, StatusCode> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    if body.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }

    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("audio/webm");

    let addr = std::env::var("GYM_NOTE_WHISPER_ADDR").unwrap_or_else(|_| "127.0.0.1:3001".to_string());
    let mut stream = tokio::net::TcpStream::connect(&addr)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

    let req_head = format!(
        "POST /transcribe HTTP/1.1\r\nHost: {addr}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(req_head.as_bytes())
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    stream
        .write_all(&body)
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    stream.flush().await.map_err(|_| StatusCode::BAD_GATEWAY)?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;

    let Some(split) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Err(StatusCode::BAD_GATEWAY);
    };
    let head_str = std::str::from_utf8(&raw[..split]).unwrap_or("");
    let body_bytes = &raw[split + 4..];

    if !head_str.starts_with("HTTP/1.1 200") && !head_str.starts_with("HTTP/1.0 200") {
        return Err(StatusCode::BAD_GATEWAY);
    }

    let json: serde_json::Value =
        serde_json::from_slice(body_bytes).map_err(|_| StatusCode::BAD_GATEWAY)?;
    Ok(Json(json))
}

fn video_upload_dir() -> std::path::PathBuf {
    std::env::var("GYM_NOTE_UPLOAD_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("uploads/videos"))
}

fn video_ext_from_content_type(ct: &str) -> &'static str {
    let lower = ct.to_ascii_lowercase();
    if lower.contains("quicktime") {
        "mov"
    } else if lower.contains("webm") {
        "webm"
    } else if lower.contains("x-m4v") || lower.contains("m4v") {
        "m4v"
    } else {
        "mp4"
    }
}

async fn upload_set_video(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(set_id): Path<i64>,
    body: Bytes,
) -> Result<Json<SetResponse>, StatusCode> {
    if body.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }

    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("video/mp4");
    let ext = video_ext_from_content_type(content_type);

    let old_path: Option<String> = {
        let conn = state.db.lock().await;
        let authed = require_auth(&headers, &conn)?;
        require_set_access(&conn, set_id, &authed)?;
        conn.query_row("SELECT video_path FROM sets WHERE id = ?1", [set_id], |r| r.get(0))
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .ok_or(StatusCode::NOT_FOUND)?
    };

    let dir = video_upload_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let file_path = dir.join(format!("set_{}_{}.{}", set_id, ts, ext));
    tokio::fs::write(&file_path, &body)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let file_path_str = file_path.to_string_lossy().to_string();

    let conn = state.db.lock().await;
    conn.execute(
        "UPDATE sets SET video_path = ?1 WHERE id = ?2",
        (&file_path_str, set_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if let Some(old) = old_path {
        if old != file_path_str {
            let _ = std::fs::remove_file(old);
        }
    }

    let updated = conn
        .query_row(
            "SELECT id, set_number, weight, reps, completed, notes, COALESCE(set_type, 'working'), video_path IS NOT NULL FROM sets WHERE id = ?1",
            [set_id],
            |row| {
                Ok(SetResponse {
                    id: row.get(0)?,
                    set_number: row.get(1)?,
                    weight: row.get(2)?,
                    reps: row.get(3)?,
                    completed: row.get::<_, i32>(4)? != 0,
                    notes: row.get(5)?,
                    set_type: row.get(6)?,
                    has_video: row.get::<_, i32>(7)? != 0,
                })
            },
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(updated))
}

async fn get_set_video(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(set_id): Path<i64>,
    req: Request,
) -> Result<Response, StatusCode> {
    let video_path: Option<String> = {
        let conn = state.db.lock().await;
        let authed = require_auth(&headers, &conn)?;
        require_set_access(&conn, set_id, &authed)?;
        conn.query_row("SELECT video_path FROM sets WHERE id = ?1", [set_id], |r| r.get(0))
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .ok_or(StatusCode::NOT_FOUND)?
    };

    let Some(path) = video_path else {
        return Err(StatusCode::NOT_FOUND);
    };

    ServeFile::new(path)
        .try_call(req)
        .await
        .map(|r| r.into_response())
        .map_err(|_| StatusCode::NOT_FOUND)
}

async fn delete_set_video(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(set_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_set_access(&conn, set_id, &authed)?;

    let video_path: Option<String> = conn
        .query_row("SELECT video_path FROM sets WHERE id = ?1", [set_id], |r| r.get(0))
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;

    conn.execute("UPDATE sets SET video_path = NULL WHERE id = ?1", [set_id])
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if let Some(p) = video_path {
        let _ = std::fs::remove_file(p);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn log_requests(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let start = Instant::now();
    let response = next.run(req).await;
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    println!("{} {} -> {} ({:.2}ms)", method, uri, response.status(), ms);
    response
}
