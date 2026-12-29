pub mod db;

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    http::{header, HeaderMap, HeaderName, HeaderValue},
    routing::{delete, get, patch, post, put},
    Json, Router,
};
use ct_codecs::{Base64UrlSafeNoPadding, Encoder};
use rand::RngCore;
use rusqlite::OptionalExtension;
use sad_web_push::{
    ContentEncoding, HyperWebPushClient, SubscriptionInfo, VapidSignatureBuilder, WebPushClient,
    WebPushMessageBuilder, WebPushError,
};
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex;
use tower_http::services::{ServeDir, ServeFile};

fn parse_tz(name: &str) -> Tz {
    name.trim().parse::<Tz>().unwrap_or(chrono_tz::UTC)
}

fn user_currency(conn: &rusqlite::Connection, user_id: i64) -> String {
    conn.query_row("SELECT currency FROM users WHERE id = ?1", [user_id], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or_else(|| "USD".to_string())
        .to_uppercase()
}

fn user_timezone(conn: &rusqlite::Connection, user_id: i64) -> Tz {
    let name: Option<String> = conn
        .query_row("SELECT timezone FROM users WHERE id = ?1", [user_id], |row| row.get(0))
        .optional()
        .ok()
        .flatten();
    match name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(tz) => parse_tz(tz),
        None => server_timezone(),
    }
}

fn server_timezone() -> Tz {
    iana_time_zone::get_timezone()
        .ok()
        .and_then(|name| name.parse::<Tz>().ok())
        .unwrap_or(chrono_tz::UTC)
}

fn format_naive_stored(dt: NaiveDateTime) -> String {
    dt.format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn parse_stored_datetime(value: &str) -> Option<NaiveDateTime> {
    let trimmed = value.trim();
    NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M"))
        .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S"))
        .ok()
}

fn now_utc_naive_string() -> String {
    format_naive_stored(Utc::now().naive_utc())
}

/// Convert a wall-clock date/time in `tz` to stored UTC naive string.
fn local_wall_to_utc_naive(date: &str, time: &str, tz: Tz) -> Option<String> {
    let date = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok()?;
    let time_trimmed = time.trim();
    let time = NaiveTime::parse_from_str(time_trimmed, "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(time_trimmed, "%H:%M"))
        .ok()?;
    let local = NaiveDateTime::new(date, time);
    let dt = tz.from_local_datetime(&local).earliest()?;
    Some(format_naive_stored(dt.naive_utc()))
}

fn local_datetime_to_utc_naive(value: &str, tz: Tz) -> Option<String> {
    let local = parse_stored_datetime(value)?;
    let dt = tz.from_local_datetime(&local).earliest()?;
    Some(format_naive_stored(dt.naive_utc()))
}

/// Convert stored UTC naive string to wall-clock string in `tz` (same naive format).
fn utc_naive_to_local_string(value: &str, tz: Tz) -> String {
    match parse_stored_datetime(value) {
        Some(utc_naive) => {
            let local = Utc.from_utc_datetime(&utc_naive).with_timezone(&tz);
            format_naive_stored(local.naive_local())
        }
        None => value.to_string(),
    }
}

fn convert_utc_opt_to_local(value: Option<String>, tz: Tz) -> Option<String> {
    value.map(|v| utc_naive_to_local_string(&v, tz))
}

fn local_today_for_tz(tz: Tz) -> NaiveDate {
    Utc::now().with_timezone(&tz).date_naive()
}

fn weekday_from_days(z: i64) -> i64 {
    (z + 3).rem_euclid(7)
}

fn format_hhmm_from_minutes(minutes: i64) -> String {
    let mins = minutes.rem_euclid(1440);
    format!("{:02}:{:02}", mins / 60, mins % 60)
}

fn next_wall_occurrence_in_viewer(
    day_of_week: i64,
    start_time: &str,
    trainer_tz: Tz,
    viewer_tz: Tz,
) -> Option<(i64, String)> {
    let Some(start_min) = parse_hhmm(start_time) else {
        return None;
    };
    let today = local_today_for_tz(trainer_tz);
    let current_dow = today.weekday().num_days_from_monday() as i64;
    let delta = (day_of_week - current_dow).rem_euclid(7);
    let date = today + chrono::Duration::days(delta);
    let date_str = date.format("%Y-%m-%d").to_string();
    let time_str = format_hhmm_from_minutes(start_min);
    let utc = local_wall_to_utc_naive(&date_str, &time_str, trainer_tz)?;
    let utc_naive = parse_stored_datetime(&utc)?;
    let viewer_local = Utc.from_utc_datetime(&utc_naive).with_timezone(&viewer_tz);
    Some((
        viewer_local.weekday().num_days_from_monday() as i64,
        viewer_local.format("%H:%M").to_string(),
    ))
}

#[derive(Clone)]
struct AppState {
    db: Arc<Mutex<rusqlite::Connection>>,
    rate_limiter: Arc<RateLimiter>,
    challenges: Arc<std::sync::Mutex<std::collections::HashMap<String, AuthChallenge>>>,
}

#[derive(Clone)]
struct AuthChallenge {
    nonce: String,
    difficulty: usize,
    expires_at: i64,
    ip: String,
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
    readiness_fatigue: Option<i64>,
    readiness_work_stress: Option<i64>,
    readiness_pain: Option<i64>,
    pain_location: Option<String>,
    goal: Option<String>,
    post_rpe: Option<i64>,
    post_feeling: Option<i64>,
    duration_seconds: Option<i64>,
    finished_at: Option<String>,
    reviewed_at: Option<String>,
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
    readiness_fatigue: Option<i64>,
    readiness_work_stress: Option<i64>,
    readiness_pain: Option<i64>,
    pain_location: Option<String>,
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
    readiness_fatigue: Option<i64>,
    readiness_work_stress: Option<i64>,
    readiness_pain: Option<i64>,
    pain_location: Option<String>,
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
    readiness_fatigue: Option<i64>,
    readiness_work_stress: Option<i64>,
    readiness_pain: Option<i64>,
    pain_location: Option<String>,
    goal: Option<String>,
    post_rpe: Option<i64>,
    post_feeling: Option<i64>,
    duration_seconds: Option<i64>,
    finished_at: Option<String>,
    blocks: Vec<BlockResponse>,
}

#[derive(Serialize)]
struct RepMaxBest {
    reps: i32,
    weight: f64,
}

#[derive(Serialize)]
struct ExercisePrBest {
    best_weight: Option<f64>,
    best_e1rm: Option<f64>,
    best_volume: Option<f64>,
    rep_maxes: Vec<RepMaxBest>,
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
    let mut rep_maxes: std::collections::BTreeMap<i32, f64> = std::collections::BTreeMap::new();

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
        rep_maxes
            .entry(reps)
            .and_modify(|b| {
                if w > *b {
                    *b = w;
                }
            })
            .or_insert(w);
    }

    if best_weight.is_none() {
        Ok(None)
    } else {
        Ok(Some(ExercisePrBest {
            best_weight,
            best_e1rm,
            best_volume,
            rep_maxes: rep_maxes
                .into_iter()
                .map(|(reps, weight)| RepMaxBest { reps, weight })
                .collect(),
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

fn sanitize_readiness(v: Option<i64>) -> Option<i64> {
    v.and_then(|x| if (1..=5).contains(&x) { Some(x) } else if x == 0 { None } else { None })
}

fn save_checkin_extras(
    conn: &rusqlite::Connection,
    session_id: i64,
    fatigue: Option<i64>,
    work_stress: Option<i64>,
    pain: Option<i64>,
    pain_location: Option<&str>,
) -> rusqlite::Result<()> {
    let part = pain_location.map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_string());
    conn.execute(
        "INSERT INTO session_checkin_extras (session_id, fatigue, work_stress, pain_severity, pain_location)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(session_id) DO UPDATE SET
            fatigue = excluded.fatigue,
            work_stress = excluded.work_stress,
            pain_severity = excluded.pain_severity,
            pain_location = excluded.pain_location,
            updated_at = datetime('now')",
        (
            session_id,
            sanitize_readiness(fatigue),
            sanitize_readiness(work_stress),
            sanitize_readiness(pain),
            part,
        ),
    )?;
    Ok(())
}

fn load_session(
    conn: &rusqlite::Connection,
    session_id: i64,
) -> rusqlite::Result<Option<SessionResponse>> {
    let session = conn
        .query_row(
            "SELECT id, user_id, created_by, subscription_id, title, notes, created_at, session_date, weight_unit, readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal, post_rpe, post_feeling, duration_seconds, finished_at, reviewed_at FROM sessions WHERE id = ?1 AND archived_at IS NULL",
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

    let (readiness_fatigue, readiness_work_stress, readiness_pain, pain_location): (
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
    ) = conn
        .query_row(
            "SELECT fatigue, work_stress, pain_severity, pain_location FROM session_checkin_extras WHERE session_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .unwrap_or((None, None, None, None));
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
        readiness_fatigue,
        readiness_work_stress,
        readiness_pain,
        pain_location,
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
        readiness_fatigue: None,
        readiness_work_stress: None,
        readiness_pain: None,
        pain_location: None,
        goal: row.get(13)?,
        post_rpe: row.get(14)?,
        post_feeling: row.get(15)?,
        duration_seconds: row.get(16)?,
        finished_at: row.get(17)?,
        reviewed_at: row.get(18)?,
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
    // Default to own sessions; only an active coach may filter to a coached client.
    if query.user_id.is_none() || !user_is_coach(&conn, authed.id)? {
        query.user_id = Some(authed.id);
    } else if let Some(target) = query.user_id {
        if target != authed.id && !can_access_user(&conn, target, &authed)? {
            return Ok(Json(vec![]));
        }
    }

    // Optional filters combine with AND: user_id, exact day, calendar month.
    let mut stmt = conn
        .prepare(
            "SELECT id, user_id, created_by, subscription_id, title, notes, created_at, session_date, weight_unit, readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal, post_rpe, post_feeling, duration_seconds, finished_at, reviewed_at FROM sessions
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
            if !can_coach_user(&conn, created_by, user_id)? {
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
                        OR EXISTS (
                            SELECT 1 FROM workspace_members cm
                            JOIN workspace_members tm ON tm.workspace_id = cm.workspace_id
                            JOIN workspaces w ON w.id = cm.workspace_id
                            WHERE cm.user_id = ?2 AND cm.role = 'client' AND cm.status = 'active'
                              AND tm.user_id = t.user_id AND tm.role IN ('owner', 'coach') AND tm.status = 'active'
                              AND w.kind IN ('coaching', 'gym')
                        ))",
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
                 JOIN workspace_members cm ON cm.workspace_id = a.workspace_id
                      AND cm.user_id = ?2 AND cm.role = 'client' AND cm.status = 'active'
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
    if payload.readiness_fatigue.is_some()
        || payload.readiness_work_stress.is_some()
        || payload.readiness_pain.is_some()
        || payload.pain_location.is_some()
    {
        save_checkin_extras(
            &tx,
            session_id,
            payload.readiness_fatigue,
            payload.readiness_work_stress,
            payload.readiness_pain,
            payload.pain_location.as_deref(),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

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
            "SELECT id, user_id, created_by, subscription_id, title, notes, created_at, session_date, weight_unit, readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal, post_rpe, post_feeling, duration_seconds, finished_at, reviewed_at FROM sessions WHERE id = ?1",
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
    target_reps: Option<&'a str>,
    target_weight: Option<&'a str>,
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
        target_reps,
        target_weight,
    } = *planned;
    tx.execute(
        "INSERT INTO blocks (session_id, exercise_name, block_type, sort_order, exercise_id, muscle_group, weight_unit, target_reps, target_weight) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        (
            session_id,
            exercise_name,
            block_type,
            sort_order,
            exercise_id,
            muscle_group,
            weight_unit,
            target_reps,
            target_weight,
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
    type TemplateBlockRow = (
        String,
        Option<i64>,
        Option<String>,
        String,
        i64,
        i64,
        Option<String>,
        Option<String>,
    );
    let blocks: Vec<TemplateBlockRow> = {
        let mut stmt = tx.prepare(
            "SELECT exercise_name, exercise_id, muscle_group, block_type, default_sets, sort_order,
                    target_reps, target_weight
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
                    row.get(6)?,
                    row.get(7)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for (index, (name, exercise_id, muscle, block_type, default_sets, _, target_reps, target_weight)) in blocks.iter().enumerate() {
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
                target_reps: target_reps.as_deref(),
                target_weight: target_weight.as_deref(),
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
    type SourceBlockRow = (i64, String, String, Option<i64>, Option<String>, String, Option<String>, Option<String>);
    let blocks: Vec<SourceBlockRow> = {
        let mut stmt = tx.prepare(
            "SELECT id, exercise_name, block_type, exercise_id, muscle_group, weight_unit, target_reps, target_weight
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
                    row.get(6)?,
                    row.get(7)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for (index, (block_id, name, block_type, exercise_id, muscle, unit, target_reps, target_weight)) in blocks.iter().enumerate() {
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
                target_reps: target_reps.as_deref(),
                target_weight: target_weight.as_deref(),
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
            "SELECT id, user_id, created_by, subscription_id, title, notes, created_at, session_date, weight_unit, readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal, post_rpe, post_feeling, duration_seconds, finished_at, reviewed_at FROM sessions WHERE id = ?1",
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

    tx.execute("DELETE FROM session_checkin_extras WHERE session_id = ?1", [session_id])
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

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

// ---------------------------------------------------------------------------
// Workspaces & membership-based authorization
// ---------------------------------------------------------------------------

fn load_user_workspaces(
    conn: &rusqlite::Connection,
    user_id: i64,
) -> Result<Vec<WorkspaceSummary>, StatusCode> {
    let mut stmt = conn
        .prepare(
            "SELECT w.id, m.id, w.name, w.kind, w.owner_id, m.role, m.status,
                    m.calendar_shared, inviter.name, COALESCE(w.review_scope, 'all'), m.created_at
             FROM workspace_members m
             JOIN workspaces w ON w.id = m.workspace_id
             LEFT JOIN users inviter ON inviter.id = m.invited_by
             WHERE m.user_id = ?1 AND m.status != 'ended' AND m.role != 'client'
             ORDER BY CASE w.kind WHEN 'personal' THEN 1 ELSE 0 END, w.id",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([user_id], |row| {
            Ok(WorkspaceSummary {
                id: row.get(0)?,
                member_id: row.get(1)?,
                name: row.get(2)?,
                kind: row.get(3)?,
                owner_id: row.get(4)?,
                role: row.get(5)?,
                status: row.get(6)?,
                calendar_shared: row.get::<_, i64>(7)? != 0,
                invited_by_name: row.get(8)?,
                review_scope: row.get(9)?,
                created_at: row.get(10)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(rows)
}

fn review_scope_clause(scope: &str) -> &'static str {
    match scope {
        "coach_only" => {
            " AND ((s.created_by IS NOT NULL AND s.created_by != s.user_id) OR s.subscription_id IS NOT NULL)"
        }
        "self_only" => " AND (s.created_by IS NULL OR s.created_by = s.user_id) AND s.subscription_id IS NULL",
        _ => "",
    }
}

fn create_workspace_with_owner(
    conn: &rusqlite::Connection,
    owner_id: i64,
    name: &str,
    kind: &str,
) -> Result<i64, StatusCode> {
    conn.execute(
        "INSERT INTO workspaces (name, kind, owner_id) VALUES (?1, ?2, ?3)",
        (name, kind, owner_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let workspace_id = conn.last_insert_rowid();
    conn.execute(
        "INSERT OR IGNORE INTO workspace_members (workspace_id, user_id, role, status)
         VALUES (?1, ?2, 'owner', 'active')",
        (workspace_id, owner_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(workspace_id)
}

fn ensure_personal_workspace(conn: &rusqlite::Connection, user_id: i64) -> Result<i64, StatusCode> {
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM workspaces WHERE owner_id = ?1 AND kind = 'personal' ORDER BY id LIMIT 1",
            [user_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let workspace_id = match existing {
        Some(id) => id,
        None => {
            let name: String = conn
                .query_row("SELECT name FROM users WHERE id = ?1", [user_id], |row| row.get(0))
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            create_workspace_with_owner(conn, user_id, &format!("{name}'s Log"), "personal")?
        }
    };
    conn.execute(
        "INSERT OR IGNORE INTO workspace_members (workspace_id, user_id, role, status)
         VALUES (?1, ?2, 'owner', 'active')",
        (workspace_id, user_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(workspace_id)
}

fn ensure_coaching_workspace(conn: &rusqlite::Connection, user_id: i64) -> Result<i64, StatusCode> {
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM workspaces WHERE owner_id = ?1 AND kind IN ('coaching', 'gym') ORDER BY id LIMIT 1",
            [user_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if let Some(id) = existing {
        conn.execute(
            "INSERT OR IGNORE INTO workspace_members (workspace_id, user_id, role, status)
             VALUES (?1, ?2, 'owner', 'active')",
            (id, user_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        return Ok(id);
    }
    let name: String = conn
        .query_row("SELECT name FROM users WHERE id = ?1", [user_id], |row| row.get(0))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    create_workspace_with_owner(conn, user_id, &format!("{name}'s Coaching"), "coaching")
}

fn workspace_membership(
    conn: &rusqlite::Connection,
    workspace_id: i64,
    user_id: i64,
) -> Result<Option<(i64, String, String, bool)>, StatusCode> {
    conn.query_row(
        "SELECT id, role, status, calendar_shared FROM workspace_members
         WHERE workspace_id = ?1 AND user_id = ?2",
        (workspace_id, user_id),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get::<_, i64>(3)? != 0)),
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// True when the user is an active owner/coach of at least one coaching/gym workspace.
fn user_is_coach(conn: &rusqlite::Connection, user_id: i64) -> Result<bool, StatusCode> {
    let found: Option<()> = conn
        .query_row(
            "SELECT 1 FROM workspace_members m
             JOIN workspaces w ON w.id = m.workspace_id
             WHERE m.user_id = ?1 AND m.status = 'active'
               AND m.role IN ('owner', 'coach') AND w.kind IN ('coaching', 'gym')
             LIMIT 1",
            [user_id],
            |_| Ok(()),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(found.is_some())
}

/// True when the user is an active owner/coach in this specific workspace.
fn can_manage_workspace(
    conn: &rusqlite::Connection,
    workspace_id: i64,
    user_id: i64,
) -> Result<bool, StatusCode> {
    match workspace_membership(conn, workspace_id, user_id)? {
        Some((_, role, status, _)) => Ok(status == "active" && (role == "owner" || role == "coach")),
        None => Ok(false),
    }
}

/// True when 'coach_id' coaches 'client_id' in at least one shared workspace.
fn can_coach_user(
    conn: &rusqlite::Connection,
    coach_id: i64,
    client_id: i64,
) -> Result<bool, StatusCode> {
    let found: Option<()> = conn
        .query_row(
            "SELECT 1 FROM workspace_members c
             JOIN workspace_members t ON t.workspace_id = c.workspace_id
             JOIN workspaces w ON w.id = c.workspace_id
             WHERE c.user_id = ?2 AND c.role = 'client' AND c.status = 'active'
               AND t.user_id = ?1 AND t.role IN ('owner', 'coach') AND t.status = 'active'
               AND w.kind IN ('coaching', 'gym')
             LIMIT 1",
            (coach_id, client_id),
            |_| Ok(()),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(found.is_some())
}

/// Lowest shared workspace id where 'coach_id' can coach 'client_id'.
fn shared_workspace_id(
    conn: &rusqlite::Connection,
    coach_id: i64,
    client_id: i64,
) -> Result<Option<i64>, StatusCode> {
    conn.query_row(
        "SELECT c.workspace_id FROM workspace_members c
         JOIN workspace_members t ON t.workspace_id = c.workspace_id
         JOIN workspaces w ON w.id = c.workspace_id
         WHERE c.user_id = ?2 AND c.role = 'client' AND c.status = 'active'
           AND t.user_id = ?1 AND t.role IN ('owner', 'coach') AND t.status = 'active'
           AND w.kind IN ('coaching', 'gym')
         ORDER BY c.workspace_id LIMIT 1",
        (coach_id, client_id),
        |row| row.get(0),
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// True if the user exists (404) and has a coaching/gym workspace (400 otherwise).
fn require_coach(conn: &rusqlite::Connection, user_id: i64) -> Result<(), StatusCode> {
    if !user_exists(conn, user_id)? {
        return Err(StatusCode::NOT_FOUND);
    }
    if !user_is_coach(conn, user_id)? {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(())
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
    ensure_personal_workspace(&conn, user_id)?;
    if payload.role == "trainer" {
        ensure_coaching_workspace(&conn, user_id)?;
    }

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

    if !user_exists(&conn, payload.client_id)? {
        return Err(StatusCode::NOT_FOUND);
    }
    require_coach(&conn, payload.trainer_id)?;
    let workspace_id = ensure_coaching_workspace(&conn, payload.trainer_id)?;

    if let Err(err) = conn.execute(
        "INSERT INTO workspace_members (workspace_id, user_id, role, status, calendar_shared, invited_by)
         VALUES (?1, ?2, 'client', ?3, ?4, ?5)",
        (
            workspace_id,
            payload.client_id,
            status,
            if calendar_shared { 1 } else { 0 },
            payload.trainer_id,
        ),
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
        "SELECT m.id, w.owner_id, m.user_id, m.status, m.calendar_shared, m.created_at
         FROM workspace_members m JOIN workspaces w ON w.id = m.workspace_id
         WHERE m.id = ?1 AND w.kind IN ('coaching', 'gym')",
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
        "UPDATE workspace_members SET status = ?1, calendar_shared = ?2 WHERE id = ?3",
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

/// Verifies the user exists (404) and has the expected capability (400).
fn require_role(
    conn: &rusqlite::Connection,
    user_id: i64,
    expected_role: &str,
) -> Result<(), StatusCode> {
    if !user_exists(conn, user_id)? {
        return Err(StatusCode::NOT_FOUND);
    }
    if expected_role == "trainer" {
        if !user_is_coach(conn, user_id)? {
            return Err(StatusCode::BAD_REQUEST);
        }
        return Ok(());
    }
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
        "SELECT m.id, m.status, u.id, u.name, u.email, u.phone, u.role, m.calendar_shared, u.created_at
         FROM workspace_members m
         JOIN workspaces w ON w.id = m.workspace_id
         JOIN workspace_members t ON t.workspace_id = m.workspace_id
              AND t.user_id = ?1 AND t.role IN ('owner', 'coach') AND t.status = 'active'
         JOIN users u ON u.id = m.user_id
         WHERE m.role = 'client' AND w.kind IN ('coaching', 'gym')
         ORDER BY m.id",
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
        "SELECT c.id, c.status, u.id, u.name, u.email, u.phone, u.role, c.calendar_shared, c.created_at
         FROM workspace_members c
         JOIN workspaces w ON w.id = c.workspace_id
         JOIN workspace_members m ON m.workspace_id = c.workspace_id
              AND m.role IN ('owner', 'coach') AND m.status = 'active'
         JOIN users u ON u.id = m.user_id
         WHERE c.user_id = ?1 AND c.role = 'client' AND w.kind IN ('coaching', 'gym')
         ORDER BY c.id, u.id",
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
    workspace_id: Option<i64>,
    workspace_name: Option<String>,
    goals: Option<String>,
    tags: Option<String>,
    invited_by_name: Option<String>,
    invited_by: Option<i64>,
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
    if !user_is_coach(&conn, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut stmt = conn
        .prepare(
            "SELECT m.id, m.status, m.calendar_shared, m.created_at,
                    u.id, u.name, u.email, u.phone,
                    (SELECT MAX(COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)))
                       FROM sessions s WHERE s.user_id = u.id AND s.archived_at IS NULL),
                    (SELECT COUNT(*) FROM sessions s WHERE s.user_id = u.id AND s.archived_at IS NULL),
                    (SELECT COUNT(*) FROM sessions s
                       WHERE s.user_id = u.id AND s.archived_at IS NULL AND s.reviewed_at IS NULL AND s.finished_at IS NOT NULL
                         AND COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) <= date('now')
                         AND (w.review_scope = 'all'
                              OR (w.review_scope = 'coach_only' AND ((s.created_by IS NOT NULL AND s.created_by != s.user_id) OR s.subscription_id IS NOT NULL))
                              OR (w.review_scope = 'self_only' AND (s.created_by IS NULL OR s.created_by = s.user_id) AND s.subscription_id IS NULL))),
                    (SELECT COUNT(*) FROM sessions s
                       WHERE s.user_id = u.id AND s.archived_at IS NULL
                         AND strftime('%Y-%W', COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10))) = strftime('%Y-%W', 'now')),
                    w.id, w.name, p.goals, p.tags, inviter.name, m.invited_by
             FROM workspace_members m
             JOIN workspaces w ON w.id = m.workspace_id
             JOIN workspace_members t ON t.workspace_id = m.workspace_id
                  AND t.user_id = ?1 AND t.role IN ('owner', 'coach') AND t.status = 'active'
             JOIN users u ON u.id = m.user_id
             LEFT JOIN client_profiles p ON p.user_id = u.id
             LEFT JOIN users inviter ON inviter.id = m.invited_by
             WHERE m.role = 'client' AND w.kind IN ('coaching', 'gym')
             ORDER BY CASE m.status WHEN 'pending' THEN 0 WHEN 'active' THEN 1 ELSE 2 END, m.id",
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
                workspace_id: row.get(12)?,
                workspace_name: row.get(13)?,
                goals: row.get(14)?,
                tags: row.get(15)?,
                invited_by_name: row.get(16)?,
                invited_by: row.get(17)?,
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
    let workspace_id = ensure_coaching_workspace(&conn, authed.id)?;
    let ws_name = workspace_name(&conn, workspace_id);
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
            "SELECT id, status FROM workspace_members
             WHERE workspace_id = ?1 AND user_id = ?2 AND role = 'client'",
            (workspace_id, client_id),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if let Some((link_id, status)) = existing {
        if status != "ended" && status != "declined" {
            return Err(StatusCode::CONFLICT);
        }
        conn.execute(
            "UPDATE workspace_members SET status = 'pending', invited_by = ?2 WHERE id = ?1",
            (link_id, authed.id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let updated = load_trainer_client(&conn, link_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
        notify_user(
            &state,
            &conn,
            client_id,
            Some(authed.id),
            Some(workspace_id),
            None,
            "invite",
            "Coaching invite",
            &format!("{} invited you to join {}", authed.name, ws_name),
        );
        return Ok((StatusCode::OK, Json(updated)));
    }
    if let Err(err) = conn.execute(
        "INSERT INTO workspace_members (workspace_id, user_id, role, status, invited_by)
         VALUES (?1, ?2, 'client', 'pending', ?3)",
        (workspace_id, client_id, authed.id),
    ) {
        return Err(if is_constraint_violation(&err) {
            StatusCode::CONFLICT
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        });
    }
    let link_id = conn.last_insert_rowid();
    let created = load_trainer_client(&conn, link_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    notify_user(
        &state,
        &conn,
        client_id,
        Some(authed.id),
        Some(workspace_id),
        None,
        "invite",
        "Coaching invite",
        &format!("{} invited you to join {}", authed.name, ws_name),
    );
    Ok((StatusCode::CREATED, Json(created)))
}

fn load_my_coach_links(
    conn: &rusqlite::Connection,
    client_id: i64,
) -> Result<Vec<LinkedUserResponse>, StatusCode> {
    linked_users(
        conn,
        "SELECT c.id, c.status, u.id, u.name, u.email, u.phone, u.role, c.calendar_shared, c.created_at
         FROM workspace_members c
         JOIN workspaces w ON w.id = c.workspace_id
         JOIN workspace_members m ON m.workspace_id = c.workspace_id
              AND m.role IN ('owner', 'coach') AND m.status = 'active'
         JOIN users u ON u.id = m.user_id
         WHERE c.user_id = ?1 AND c.role = 'client' AND w.kind IN ('coaching', 'gym')
         ORDER BY c.id, u.id",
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
    let membership: Option<(i64, i64, String, String, i64, Option<i64>)> = conn
        .query_row(
            "SELECT m.workspace_id, m.user_id, m.role, m.status, w.owner_id, m.invited_by
             FROM workspace_members m JOIN workspaces w ON w.id = m.workspace_id
             WHERE m.id = ?1",
            [link_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((workspace_id, member_user_id, member_role, status, owner_id, invited_by)) = membership else {
        return Err(StatusCode::NOT_FOUND);
    };
    match action.as_str() {
        "accept" => {
            if member_user_id != authed.id || (status != "pending" && status != "declined") {
                return Err(StatusCode::FORBIDDEN);
            }
            conn.execute(
                "UPDATE workspace_members SET status = 'active' WHERE id = ?1",
                [link_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        "decline" => {
            if member_user_id != authed.id || status != "pending" {
                return Err(StatusCode::FORBIDDEN);
            }
            conn.execute(
                "UPDATE workspace_members SET status = 'declined' WHERE id = ?1",
                [link_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        "end" => {
            let is_owner = owner_id == authed.id;
            let is_manager = member_role == "client" && can_manage_workspace(&conn, workspace_id, authed.id)?;
            if member_user_id != authed.id && !is_owner && !is_manager {
                return Err(StatusCode::FORBIDDEN);
            }
            conn.execute(
                "UPDATE workspace_members SET status = 'ended' WHERE id = ?1",
                [link_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        _ => return Err(StatusCode::BAD_REQUEST),
    }
    let updated = load_trainer_client(&conn, link_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    if action == "accept" || action == "decline" {
        let target = invited_by.unwrap_or(owner_id);
        let member_name = user_name(&conn, member_user_id);
        let ws_name = workspace_name(&conn, workspace_id);
        let (title, verb) = if action == "accept" {
            ("Invite accepted", "accepted")
        } else {
            ("Invite declined", "declined")
        };
        notify_user(
            &state,
            &conn,
            target,
            Some(authed.id),
            Some(workspace_id),
            None,
            "invite_response",
            title,
            &format!("{} {} the invite to {}", member_name, verb, ws_name),
        );
    }
    Ok(Json(updated))
}

#[derive(Deserialize)]
struct CreateWorkspaceRequest {
    name: String,
    kind: Option<String>,
}

#[derive(Deserialize)]
struct InviteWorkspaceMemberRequest {
    email: String,
}

#[derive(Serialize)]
struct WorkspaceMemberResponse {
    id: i64,
    workspace_id: i64,
    user_id: i64,
    name: String,
    email: String,
    phone: Option<String>,
    role: String,
    status: String,
    calendar_shared: bool,
    created_at: String,
}

fn load_workspace_member(
    conn: &rusqlite::Connection,
    member_id: i64,
) -> Result<Option<WorkspaceMemberResponse>, StatusCode> {
    conn.query_row(
        "SELECT m.id, m.workspace_id, m.user_id, u.name, u.email, u.phone,
                m.role, m.status, m.calendar_shared, m.created_at
         FROM workspace_members m JOIN users u ON u.id = m.user_id
         WHERE m.id = ?1",
        [member_id],
        |row| {
            Ok(WorkspaceMemberResponse {
                id: row.get(0)?,
                workspace_id: row.get(1)?,
                user_id: row.get(2)?,
                name: row.get(3)?,
                email: row.get(4)?,
                phone: row.get(5)?,
                role: row.get(6)?,
                status: row.get(7)?,
                calendar_shared: row.get::<_, i64>(8)? != 0,
                created_at: row.get(9)?,
            })
        },
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn list_workspaces(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<WorkspaceSummary>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    Ok(Json(load_user_workspaces(&conn, authed.id)?))
}

async fn create_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateWorkspaceRequest>,
) -> Result<(StatusCode, Json<WorkspaceSummary>), StatusCode> {
    let name = payload.name.trim();
    if name.is_empty() || name.len() > 120 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let kind = payload.kind.as_deref().unwrap_or("coaching");
    if kind != "coaching" && kind != "gym" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let duplicate: Option<i64> = conn
        .query_row(
            "SELECT id FROM workspaces WHERE owner_id = ?1 AND lower(name) = lower(?2) LIMIT 1",
            (authed.id, name),
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if duplicate.is_some() {
        return Err(StatusCode::CONFLICT);
    }
    let workspace_id = create_workspace_with_owner(&conn, authed.id, name, kind)?;
    let created = load_user_workspaces(&conn, authed.id)?
        .into_iter()
        .find(|w| w.id == workspace_id)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}

#[derive(Deserialize)]
struct UpdateWorkspaceRequest {
    review_scope: Option<String>,
}

async fn update_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(workspace_id): Path<i64>,
    Json(payload): Json<UpdateWorkspaceRequest>,
) -> Result<Json<WorkspaceSummary>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !can_manage_workspace(&conn, workspace_id, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let kind: String = conn
        .query_row(
            "SELECT kind FROM workspaces WHERE id = ?1",
            [workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if kind == "personal" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let Some(scope) = payload.review_scope.as_deref() else {
        return Err(StatusCode::BAD_REQUEST);
    };
    if !matches!(scope, "all" | "coach_only" | "self_only") {
        return Err(StatusCode::BAD_REQUEST);
    }
    conn.execute(
        "UPDATE workspaces SET review_scope = ?1 WHERE id = ?2",
        (scope, workspace_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let updated = load_user_workspaces(&conn, authed.id)?
        .into_iter()
        .find(|w| w.id == workspace_id)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

async fn list_workspace_members(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(workspace_id): Path<i64>,
) -> Result<Json<Vec<WorkspaceMemberResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if workspace_membership(&conn, workspace_id, authed.id)?.is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    let mut stmt = conn
        .prepare(
            "SELECT m.id, m.workspace_id, m.user_id, u.name, u.email, u.phone,
                    m.role, m.status, m.calendar_shared, m.created_at
             FROM workspace_members m JOIN users u ON u.id = m.user_id
             WHERE m.workspace_id = ?1
             ORDER BY CASE m.role WHEN 'owner' THEN 0 WHEN 'coach' THEN 1 ELSE 2 END, m.id",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([workspace_id], |row| {
            Ok(WorkspaceMemberResponse {
                id: row.get(0)?,
                workspace_id: row.get(1)?,
                user_id: row.get(2)?,
                name: row.get(3)?,
                email: row.get(4)?,
                phone: row.get(5)?,
                role: row.get(6)?,
                status: row.get(7)?,
                calendar_shared: row.get::<_, i64>(8)? != 0,
                created_at: row.get(9)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

async fn invite_workspace_client(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(workspace_id): Path<i64>,
    Json(payload): Json<InviteWorkspaceMemberRequest>,
) -> Result<(StatusCode, Json<WorkspaceMemberResponse>), StatusCode> {
    let email = payload.email.trim().to_lowercase();
    if email.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !can_manage_workspace(&conn, workspace_id, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let kind: String = conn
        .query_row("SELECT kind FROM workspaces WHERE id = ?1", [workspace_id], |row| row.get(0))
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if kind == "personal" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let ws_name = workspace_name(&conn, workspace_id);
    let client_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM users WHERE email = ?1 COLLATE NOCASE",
            [&email],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(client_id) = client_id else {
        return Err(StatusCode::NOT_FOUND);
    };
    if client_id == authed.id {
        return Err(StatusCode::BAD_REQUEST);
    }
    let existing = workspace_membership(&conn, workspace_id, client_id)?;
    if let Some((member_id, _role, status, _)) = existing {
        if status == "ended" || status == "declined" {
            conn.execute(
                "UPDATE workspace_members SET role = 'client', status = 'pending', invited_by = ?2 WHERE id = ?1",
                (member_id, authed.id),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let updated = load_workspace_member(&conn, member_id)?
                .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
            notify_user(
                &state,
                &conn,
                client_id,
                Some(authed.id),
                Some(workspace_id),
                None,
                "invite",
                "Coaching invite",
                &format!("{} invited you to join {}", authed.name, ws_name),
            );
            return Ok((StatusCode::OK, Json(updated)));
        }
        return Err(StatusCode::CONFLICT);
    }
    if let Err(err) = conn.execute(
        "INSERT INTO workspace_members (workspace_id, user_id, role, status, invited_by)
         VALUES (?1, ?2, 'client', 'pending', ?3)",
        (workspace_id, client_id, authed.id),
    ) {
        return Err(if is_constraint_violation(&err) {
            StatusCode::CONFLICT
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        });
    }
    let member_id = conn.last_insert_rowid();
    let created = load_workspace_member(&conn, member_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    notify_user(
        &state,
        &conn,
        client_id,
        Some(authed.id),
        Some(workspace_id),
        None,
        "invite",
        "Coaching invite",
        &format!("{} invited you to join {}", authed.name, ws_name),
    );
    Ok((StatusCode::CREATED, Json(created)))
}

async fn invite_workspace_coach(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(workspace_id): Path<i64>,
    Json(payload): Json<InviteWorkspaceMemberRequest>,
) -> Result<(StatusCode, Json<WorkspaceMemberResponse>), StatusCode> {
    let email = payload.email.trim().to_lowercase();
    if email.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let is_owner = matches!(
        workspace_membership(&conn, workspace_id, authed.id)?,
        Some((_, role, status, _)) if role == "owner" && status == "active"
    );
    if !is_owner {
        return Err(StatusCode::FORBIDDEN);
    }
    let kind: String = conn
        .query_row("SELECT kind FROM workspaces WHERE id = ?1", [workspace_id], |row| row.get(0))
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if kind == "personal" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let ws_name = workspace_name(&conn, workspace_id);
    let coach_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM users WHERE email = ?1 COLLATE NOCASE",
            [&email],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(coach_id) = coach_id else {
        return Err(StatusCode::NOT_FOUND);
    };
    if coach_id == authed.id {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some((member_id, _role, status, _)) = workspace_membership(&conn, workspace_id, coach_id)? {
        if status != "ended" && status != "declined" {
            return Err(StatusCode::CONFLICT);
        }
        conn.execute(
            "UPDATE workspace_members SET role = 'coach', status = 'pending', invited_by = ?2 WHERE id = ?1",
            (member_id, authed.id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let updated = load_workspace_member(&conn, member_id)?
            .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
        notify_user(
            &state,
            &conn,
            coach_id,
            Some(authed.id),
            Some(workspace_id),
            None,
            "invite",
            "Coach invite",
            &format!("{} invited you to coach in {}", authed.name, ws_name),
        );
        return Ok((StatusCode::OK, Json(updated)));
    }
    if let Err(err) = conn.execute(
        "INSERT INTO workspace_members (workspace_id, user_id, role, status, invited_by)
         VALUES (?1, ?2, 'coach', 'pending', ?3)",
        (workspace_id, coach_id, authed.id),
    ) {
        return Err(if is_constraint_violation(&err) {
            StatusCode::CONFLICT
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        });
    }
    let member_id = conn.last_insert_rowid();
    let created = load_workspace_member(&conn, member_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    notify_user(
        &state,
        &conn,
        coach_id,
        Some(authed.id),
        Some(workspace_id),
        None,
        "invite",
        "Coach invite",
        &format!("{} invited you to coach in {}", authed.name, ws_name),
    );
    Ok((StatusCode::CREATED, Json(created)))
}

async fn workspace_clients(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(workspace_id): Path<i64>,
) -> Result<Json<Vec<RosterClientResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !can_manage_workspace(&conn, workspace_id, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut stmt = conn
        .prepare(
            "SELECT m.id, m.status, m.calendar_shared, m.created_at,
                    u.id, u.name, u.email, u.phone,
                    (SELECT MAX(COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)))
                       FROM sessions s WHERE s.user_id = u.id AND s.archived_at IS NULL),
                    (SELECT COUNT(*) FROM sessions s WHERE s.user_id = u.id AND s.archived_at IS NULL),
                    (SELECT COUNT(*) FROM sessions s
                       WHERE s.user_id = u.id AND s.archived_at IS NULL AND s.reviewed_at IS NULL AND s.finished_at IS NOT NULL
                         AND COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) <= date('now')
                         AND (w.review_scope = 'all'
                              OR (w.review_scope = 'coach_only' AND ((s.created_by IS NOT NULL AND s.created_by != s.user_id) OR s.subscription_id IS NOT NULL))
                              OR (w.review_scope = 'self_only' AND (s.created_by IS NULL OR s.created_by = s.user_id) AND s.subscription_id IS NULL))),
                    (SELECT COUNT(*) FROM sessions s
                       WHERE s.user_id = u.id AND s.archived_at IS NULL
                         AND strftime('%Y-%W', COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10))) = strftime('%Y-%W', 'now')),
                    w.id, w.name, p.goals, p.tags, inviter.name, m.invited_by
             FROM workspace_members m
             JOIN workspaces w ON w.id = m.workspace_id
             JOIN users u ON u.id = m.user_id
             LEFT JOIN client_profiles p ON p.user_id = u.id
             LEFT JOIN users inviter ON inviter.id = m.invited_by
             WHERE m.workspace_id = ?1 AND m.role = 'client'
             ORDER BY CASE m.status WHEN 'pending' THEN 0 WHEN 'active' THEN 1 ELSE 2 END, m.id",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let clients = stmt
        .query_map([workspace_id], |row| {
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
                workspace_id: row.get(12)?,
                workspace_name: row.get(13)?,
                goals: row.get(14)?,
                tags: row.get(15)?,
                invited_by_name: row.get(16)?,
                invited_by: row.get(17)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(clients))
}

#[derive(Serialize)]
struct DashboardSessionRow {
    session_id: i64,
    client_id: i64,
    client_name: String,
    title: String,
    session_date: String,
    created_at: String,
    finished_at: Option<String>,
    reviewed_at: Option<String>,
}

#[derive(Serialize)]
struct DashboardBooking {
    booking_id: i64,
    slot_id: i64,
    starts_at: String,
    ends_at: String,
    client_id: i64,
    client_name: String,
    status: String,
    reschedule_from_starts_at: Option<String>,
    cancel_reason: Option<String>,
    late_cancel: bool,
    recurring_booking_id: Option<i64>,
    cancel_scope: String,
    reschedule_scope: String,
}

#[derive(Serialize)]
struct DashboardGoalRow {
    client_id: i64,
    client_name: String,
    goal: ClientGoalResponse,
}

#[derive(Serialize)]
struct DashboardInactiveClient {
    client_id: i64,
    client_name: String,
    last_session_date: Option<String>,
    days_inactive: Option<i64>,
}

#[derive(Serialize)]
struct DashboardRenewal {
    subscription_id: i64,
    client_name: String,
    plan_name: String,
    final_price_cents: i64,
    billing_interval: String,
    ends_at: String,
}

#[derive(Serialize)]
struct DashboardPlanSlice {
    plan_id: i64,
    plan_name: String,
    active_clients: i64,
    monthly_revenue_cents: i64,
}

#[derive(Serialize)]
struct DashboardBusiness {
    active_subscriptions: i64,
    paused_subscriptions: i64,
    canceled_subscriptions: i64,
    active_plans: i64,
    subscribed_clients: i64,
    unsubscribed_active_clients: i64,
    mrr_cents: i64,
    arr_cents: i64,
    avg_revenue_per_subscription_cents: i64,
    paused_value_cents: i64,
    upcoming_renewals_count: i64,
    upcoming_renewals_value_cents: i64,
    upcoming_renewals: Vec<DashboardRenewal>,
    plan_mix: Vec<DashboardPlanSlice>,
    quota_used_sessions: i64,
    quota_included_sessions: i64,
    quota_utilization_percent: i64,
    clients_over_quota: i64,
    clients_under_quota: i64,
}

#[derive(Serialize)]
struct WorkspaceDashboardResponse {
    workspace_id: i64,
    workspace_name: String,
    clients_active: i64,
    clients_pending: i64,
    unreviewed_count: i64,
    sessions_left_this_week: i64,
    pending_approvals: i64,
    active_goals: i64,
    overdue_goals: i64,
    at_risk_goals: i64,
    missed_assignments: i64,
    inactive_clients_count: i64,
    today_bookings: Vec<DashboardBooking>,
    upcoming_bookings: Vec<DashboardBooking>,
    goals_spotlight: Vec<DashboardGoalRow>,
    recent_activity: Vec<DashboardSessionRow>,
    inactive_clients: Vec<DashboardInactiveClient>,
    business: DashboardBusiness,
    scheduling_requests: Vec<DashboardBooking>,
    scheduling_notifications: Vec<NotificationResponse>,
}

#[derive(Serialize)]
struct WorkspaceReviewsResponse {
    workspace_id: i64,
    pending_count: i64,
    reviewed_count: i64,
    pending: Vec<DashboardSessionRow>,
    recently_reviewed: Vec<DashboardSessionRow>,
}

fn dashboard_session_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DashboardSessionRow> {
    Ok(DashboardSessionRow {
        session_id: row.get(0)?,
        client_id: row.get(1)?,
        client_name: row.get(2)?,
        title: row.get(3)?,
        session_date: row.get(4)?,
        created_at: row.get(5)?,
        finished_at: row.get(6)?,
        reviewed_at: row.get(7)?,
    })
}

async fn workspace_dashboard(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(workspace_id): Path<i64>,
) -> Result<Json<WorkspaceDashboardResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !can_manage_workspace(&conn, workspace_id, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let tz = user_timezone(&conn, authed.id);
    let (workspace_name, kind, review_scope): (String, String, String) = conn
        .query_row(
            "SELECT name, kind, COALESCE(review_scope, 'all') FROM workspaces WHERE id = ?1",
            [workspace_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if kind == "personal" {
        return Err(StatusCode::BAD_REQUEST);
    }

    let clients_active: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM workspace_members WHERE workspace_id = ?1 AND role = 'client' AND status = 'active'",
            [workspace_id],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let clients_pending: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM workspace_members WHERE workspace_id = ?1 AND role = 'client' AND status = 'pending'",
            [workspace_id],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let unreviewed_count: i64 = conn
        .query_row(
            &format!(
                "SELECT COUNT(*) FROM sessions s
                 JOIN workspace_members m ON m.user_id = s.user_id
                      AND m.workspace_id = ?1 AND m.role = 'client' AND m.status = 'active'
                 WHERE s.archived_at IS NULL AND s.reviewed_at IS NULL AND s.finished_at IS NOT NULL
                   AND COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) <= date('now'){}",
                review_scope_clause(&review_scope)
            ),
            [workspace_id],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let local_today = local_today_for_tz(tz);
    let today = local_today.format("%Y-%m-%d").to_string();
    let local_dow = local_today.weekday().num_days_from_monday() as i64;
    let week_start_date = local_today - chrono::Duration::days(local_dow);
    let week_end_date = week_start_date + chrono::Duration::days(7);
    let week_end = week_end_date.format("%Y-%m-%d").to_string();
    let sessions_left_this_week: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM slot_bookings b
             JOIN trainer_slots s ON s.id = b.slot_id
             WHERE s.trainer_id = ?1 AND s.status = 'open'
               AND b.status IN ('confirmed', 'pending_approval')
               AND replace(s.starts_at, 'T', ' ') >= datetime('now')
               AND replace(s.starts_at, 'T', ' ') < replace(?2, 'T', ' ')",
            (
                authed.id,
                local_wall_to_utc_naive(&week_end, "00:00", tz)
                    .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?,
            ),
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Today's + upcoming (7 day) bookings for the caller's slots.
    let booking_sql = "SELECT b.id, s.id, s.starts_at, s.ends_at, u.id, u.name, b.status,
                (SELECT ts.starts_at FROM slot_bookings rb JOIN trainer_slots ts ON ts.id = rb.slot_id WHERE rb.id = b.reschedule_from_booking_id),
                b.cancel_reason, b.late_cancel, b.recurring_booking_id, b.cancel_scope, b.reschedule_scope
         FROM slot_bookings b
         JOIN trainer_slots s ON s.id = b.slot_id
         JOIN users u ON u.id = b.client_id
         WHERE s.trainer_id = ?1 AND s.status = 'open'
           AND b.status IN ('confirmed', 'pending_approval', 'cancel_requested')";
    let map_booking = |row: &rusqlite::Row<'_>| -> rusqlite::Result<DashboardBooking> {
        let starts_at: String = row.get(2)?;
        let ends_at: String = row.get(3)?;
        let reschedule_from: Option<String> = row.get(7)?;
        Ok(DashboardBooking {
            booking_id: row.get(0)?,
            slot_id: row.get(1)?,
            starts_at: utc_naive_to_local_string(&starts_at, tz),
            ends_at: utc_naive_to_local_string(&ends_at, tz),
            client_id: row.get(4)?,
            client_name: row.get(5)?,
            status: row.get(6)?,
            reschedule_from_starts_at: convert_utc_opt_to_local(reschedule_from, tz),
            cancel_reason: row.get(8)?,
            late_cancel: row.get::<_, i64>(9)? != 0,
            recurring_booking_id: row.get(10)?,
            cancel_scope: row.get(11)?,
            reschedule_scope: row.get(12)?,
        })
    };
    let today_start_utc = local_wall_to_utc_naive(&today, "00:00", tz)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let next_day_date = (local_today + chrono::Duration::days(1)).format("%Y-%m-%d").to_string();
    let tomorrow_start_utc = local_wall_to_utc_naive(&next_day_date, "00:00", tz)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let week_ahead_date = (local_today + chrono::Duration::days(8)).format("%Y-%m-%d").to_string();
    let week_ahead_utc = local_wall_to_utc_naive(&week_ahead_date, "00:00", tz)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let today_bookings: Vec<DashboardBooking> = {
        let mut stmt = conn
            .prepare(&format!(
                "{booking_sql} AND s.starts_at >= ?2 AND s.starts_at < ?3 ORDER BY s.starts_at, b.id"
            ))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((authed.id, &today_start_utc, &tomorrow_start_utc), map_booking)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let upcoming_bookings: Vec<DashboardBooking> = {
        let mut stmt = conn
            .prepare(&format!(
                "{booking_sql} AND s.starts_at >= ?2 AND s.starts_at < ?3 ORDER BY s.starts_at, b.id LIMIT 20"
            ))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((authed.id, &tomorrow_start_utc, &week_ahead_utc), map_booking)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let pending_approvals: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM slot_bookings b
             JOIN trainer_slots s ON s.id = b.slot_id
             WHERE s.trainer_id = ?1 AND s.status = 'open' AND b.status = 'pending_approval'
               AND replace(s.starts_at, 'T', ' ') >= datetime('now')",
            [authed.id],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Goals: active across active clients + completed in last 7 days.
    let mut active_goals_rows: Vec<DashboardGoalRow> = Vec::new();
    let mut completed_goals_rows: Vec<DashboardGoalRow> = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT g.id, g.client_id, g.status, u.name FROM client_goals g
                 JOIN users u ON u.id = g.client_id
                 JOIN workspace_members m ON m.workspace_id = g.workspace_id AND m.user_id = g.client_id
                      AND m.role = 'client' AND m.status = 'active'
                 WHERE g.workspace_id = ?1
                   AND (g.status = 'active' OR (g.status = 'completed' AND g.completed_at >= datetime('now', '-7 days')))",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let metas = stmt
            .query_map([workspace_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        for (gid, cid, status, cname) in metas {
            if let Some(row) = load_goal(&conn, Some(workspace_id), cid, gid)? {
                let goal = goal_to_response(&conn, row, true)?;
                let entry = DashboardGoalRow { client_id: cid, client_name: cname, goal };
                if status == "active" {
                    active_goals_rows.push(entry);
                } else {
                    completed_goals_rows.push(entry);
                }
            }
        }
    }
    let active_goals = active_goals_rows.len() as i64;
    let overdue_goals = active_goals_rows.iter().filter(|g| g.goal.overdue).count() as i64;
    let at_risk_goals = active_goals_rows.iter().filter(|g| g.goal.at_risk).count() as i64;
    active_goals_rows.sort_by(|a, b| {
        let rank = |g: &DashboardGoalRow| {
            if g.goal.overdue { 0 } else if g.goal.at_risk { 1 } else if g.goal.progress_percent.unwrap_or(0.0) >= 75.0 { 2 } else { 3 }
        };
        rank(a).cmp(&rank(b)).then_with(|| {
            b.goal.progress_percent.unwrap_or(0.0).partial_cmp(&a.goal.progress_percent.unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal)
        })
    });
    active_goals_rows.truncate(6);
    completed_goals_rows.truncate(2);
    let mut goals_spotlight = active_goals_rows;
    goals_spotlight.extend(completed_goals_rows);

    // Missed assignments (past scheduled date, not completed).
    let missed_assignments: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM workout_assignments a
             JOIN workspace_members m ON m.workspace_id = ?1 AND m.user_id = a.client_id
                  AND m.role = 'client' AND m.status = 'active'
             WHERE a.archived_at IS NULL AND a.completed_at IS NULL
               AND a.scheduled_date IS NOT NULL AND a.scheduled_date < ?2",
            (workspace_id, &today),
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Recent activity (latest client sessions).
    let recent_activity: Vec<DashboardSessionRow> = {
        let session_sql = format!(
            "SELECT s.id, u.id, u.name, s.title,
                    COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)),
                    s.created_at, s.finished_at, s.reviewed_at
             FROM sessions s
             JOIN users u ON u.id = s.user_id
             JOIN workspace_members m ON m.user_id = s.user_id
                  AND m.workspace_id = ?1 AND m.role = 'client' AND m.status = 'active'
             WHERE s.archived_at IS NULL{}",
            review_scope_clause(&review_scope)
        );
        let mut stmt = conn
            .prepare(&format!(
                "{session_sql} ORDER BY COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) DESC, s.id DESC LIMIT 8"
            ))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([workspace_id], dashboard_session_from_row)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };

    // Inactive clients (no session in last 14 days or never).
    let inactive_clients: Vec<DashboardInactiveClient> = {
        let mut stmt = conn
            .prepare(
                "SELECT client_id, client_name, last_date,
                        CASE WHEN last_date IS NULL THEN NULL
                             ELSE CAST(julianday(?2) - julianday(last_date) AS INTEGER) END
                 FROM (
                   SELECT u.id AS client_id, u.name AS client_name,
                     (SELECT MAX(COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)))
                        FROM sessions s WHERE s.user_id = u.id AND s.archived_at IS NULL) AS last_date
                   FROM workspace_members m JOIN users u ON u.id = m.user_id
                   WHERE m.workspace_id = ?1 AND m.role = 'client' AND m.status = 'active'
                 )
                 WHERE last_date IS NULL OR last_date <= date(?2, '-14 days')
                 ORDER BY last_date IS NOT NULL, last_date ASC",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((workspace_id, &today), |row| {
                Ok(DashboardInactiveClient {
                    client_id: row.get(0)?,
                    client_name: row.get(1)?,
                    last_session_date: row.get(2)?,
                    days_inactive: row.get(3)?,
                })
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let inactive_clients_count = inactive_clients.len() as i64;

    // Business snapshot (internal pricing bookkeeping; no payment gateway yet).
    let (
        active_subscriptions,
        paused_subscriptions,
        canceled_subscriptions,
        mrr_cents,
        paused_value_cents,
    ): (i64, i64, i64, i64, i64) = conn
        .query_row(
            "SELECT
               COALESCE(SUM(CASE WHEN status = 'active' THEN 1 ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN status = 'paused' THEN 1 ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN status = 'canceled' THEN 1 ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN status = 'active'
                    THEN CASE WHEN billing_interval = 'monthly' THEN final_price_cents
                              ELSE CAST(ROUND(final_price_cents * 52.0 / 12.0) AS INTEGER) END
                    ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN status = 'paused'
                    THEN CASE WHEN billing_interval = 'monthly' THEN final_price_cents
                              ELSE CAST(ROUND(final_price_cents * 52.0 / 12.0) AS INTEGER) END
                    ELSE 0 END), 0)
             FROM subscriptions WHERE trainer_id = ?1",
            [authed.id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let arr_cents = mrr_cents * 12;
    let avg_revenue_per_subscription_cents = if active_subscriptions > 0 {
        mrr_cents / active_subscriptions
    } else {
        0
    };
    let active_plans: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM trainer_plans WHERE trainer_id = ?1 AND active = 1",
            [authed.id],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let subscribed_clients: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT s.client_id) FROM subscriptions s
             JOIN workspace_members m ON m.workspace_id = ?2 AND m.user_id = s.client_id
                  AND m.role = 'client' AND m.status = 'active'
             WHERE s.trainer_id = ?1 AND s.status = 'active'",
            (authed.id, workspace_id),
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let unsubscribed_active_clients = (clients_active - subscribed_clients).max(0);
    let (upcoming_renewals_count, upcoming_renewals_value_cents): (i64, i64) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(final_price_cents), 0) FROM subscriptions
             WHERE trainer_id = ?1 AND status = 'active' AND ends_at IS NOT NULL
               AND date(ends_at) >= date('now', 'localtime')
               AND date(ends_at) <= date('now', 'localtime', '+30 days')",
            [authed.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let upcoming_renewals: Vec<DashboardRenewal> = {
        let mut stmt = conn
            .prepare(
                "SELECT s.id, u.name, p.name, s.final_price_cents, s.billing_interval, s.ends_at
                 FROM subscriptions s
                 JOIN users u ON u.id = s.client_id
                 JOIN trainer_plans p ON p.id = s.plan_id
                 WHERE s.trainer_id = ?1 AND s.status = 'active'
                   AND s.ends_at IS NOT NULL
                   AND date(s.ends_at) >= date('now', 'localtime')
                   AND date(s.ends_at) <= date('now', 'localtime', '+30 days')
                 ORDER BY s.ends_at LIMIT 10",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([authed.id], |row| {
                Ok(DashboardRenewal {
                    subscription_id: row.get(0)?,
                    client_name: row.get(1)?,
                    plan_name: row.get(2)?,
                    final_price_cents: row.get(3)?,
                    billing_interval: row.get(4)?,
                    ends_at: row.get(5)?,
                })
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };

    let plan_mix: Vec<DashboardPlanSlice> = {
        let mut stmt = conn
            .prepare(
                "SELECT p.id, p.name, COUNT(s.id),
                        COALESCE(SUM(CASE WHEN s.billing_interval = 'monthly'
                            THEN s.final_price_cents
                            ELSE CAST(ROUND(s.final_price_cents * 52.0 / 12.0) AS INTEGER) END), 0)
                 FROM trainer_plans p
                 JOIN subscriptions s ON s.plan_id = p.id AND s.status = 'active'
                 JOIN workspace_members m ON m.workspace_id = ?2 AND m.user_id = s.client_id
                      AND m.role = 'client' AND m.status = 'active'
                 WHERE p.trainer_id = ?1
                 GROUP BY p.id, p.name
                 HAVING COUNT(s.id) > 0
                 ORDER BY 4 DESC, p.id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((authed.id, workspace_id), |row| {
                Ok(DashboardPlanSlice {
                    plan_id: row.get(0)?,
                    plan_name: row.get(1)?,
                    active_clients: row.get(2)?,
                    monthly_revenue_cents: row.get(3)?,
                })
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let mut quota_used_sessions = 0i64;
    let mut quota_included_sessions = 0i64;
    let mut clients_over_quota = 0i64;
    let mut clients_under_quota = 0i64;
    {
        let mut stmt = conn
            .prepare(
                "SELECT s.sessions_per_week,
                        (SELECT COUNT(*) FROM sessions w
                          WHERE w.subscription_id = s.id AND w.archived_at IS NULL
                            AND strftime('%Y-%W', w.created_at) = strftime('%Y-%W', 'now')) AS used
                 FROM subscriptions s
                 JOIN workspace_members m ON m.workspace_id = ?2 AND m.user_id = s.client_id
                      AND m.role = 'client' AND m.status = 'active'
                 WHERE s.trainer_id = ?1 AND s.status = 'active'",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((authed.id, workspace_id), |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        for row in rows.flatten() {
            let (included, used) = row;
            quota_included_sessions += included;
            quota_used_sessions += used;
            if used >= included && included > 0 {
                clients_over_quota += 1;
            } else if used * 2 < included {
                clients_under_quota += 1;
            }
        }
    }
    let quota_utilization_percent = if quota_included_sessions > 0 {
        ((quota_used_sessions as f64 / quota_included_sessions as f64) * 100.0).round() as i64
    } else {
        0
    };

    let scheduling_requests: Vec<DashboardBooking> = {
        let mut stmt = conn
            .prepare(&format!(
                "{booking_sql} AND b.status IN ('pending_approval', 'cancel_requested')
                 AND replace(s.starts_at, 'T', ' ') >= datetime('now')
                 ORDER BY s.starts_at, b.id LIMIT 20"
            ))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([authed.id], map_booking)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let scheduling_notifications: Vec<NotificationResponse> = {
        let mut stmt = conn
            .prepare(
                "SELECT id, actor_id, workspace_id, session_id, kind, title, body, read_at, created_at
                 FROM notifications WHERE user_id = ?1
                   AND (kind LIKE 'booking_%' OR kind LIKE 'reschedule_%' OR kind LIKE 'cancel_%')
                   AND kind NOT IN ('booking_request', 'reschedule_request', 'cancel_request')
                 ORDER BY id DESC LIMIT 5",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([authed.id], notification_from_row)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };

    Ok(Json(WorkspaceDashboardResponse {
        workspace_id,
        workspace_name,
        clients_active,
        clients_pending,
        unreviewed_count,
        sessions_left_this_week,
        pending_approvals,
        active_goals,
        overdue_goals,
        at_risk_goals,
        missed_assignments,
        inactive_clients_count,
        today_bookings,
        upcoming_bookings,
        goals_spotlight,
        recent_activity,
        inactive_clients,
        scheduling_requests,
        scheduling_notifications,
        business: DashboardBusiness {
            active_subscriptions,
            paused_subscriptions,
            canceled_subscriptions,
            active_plans,
            subscribed_clients,
            unsubscribed_active_clients,
            mrr_cents,
            arr_cents,
            avg_revenue_per_subscription_cents,
            paused_value_cents,
            upcoming_renewals_count,
            upcoming_renewals_value_cents,
            upcoming_renewals,
            plan_mix,
            quota_used_sessions,
            quota_included_sessions,
            quota_utilization_percent,
            clients_over_quota,
            clients_under_quota,
        },
    }))
}

async fn workspace_reviews(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(workspace_id): Path<i64>,
) -> Result<Json<WorkspaceReviewsResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !can_manage_workspace(&conn, workspace_id, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let (kind, review_scope): (String, String) = conn
        .query_row(
            "SELECT kind, COALESCE(review_scope, 'all') FROM workspaces WHERE id = ?1",
            [workspace_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if kind == "personal" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let scope_clause = review_scope_clause(&review_scope);

    let session_select = format!(
        "SELECT s.id, u.id, u.name, s.title,
            COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)),
            s.created_at, s.finished_at, s.reviewed_at
         FROM sessions s
         JOIN users u ON u.id = s.user_id
         JOIN workspace_members m ON m.user_id = s.user_id
              AND m.workspace_id = ?1 AND m.role = 'client' AND m.status = 'active'
         WHERE s.archived_at IS NULL AND s.finished_at IS NOT NULL
           AND COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) <= date('now'){}",
        scope_clause
    );

    let pending = {
        let mut stmt = conn
            .prepare(&format!(
                "{session_select} AND s.reviewed_at IS NULL
                 ORDER BY COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) DESC, s.id DESC
                 LIMIT 50"
            ))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([workspace_id], dashboard_session_from_row)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let recently_reviewed = {
        let mut stmt = conn
            .prepare(&format!(
                "{session_select} AND s.reviewed_at IS NOT NULL
                 ORDER BY s.reviewed_at DESC, s.id DESC
                 LIMIT 20"
            ))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([workspace_id], dashboard_session_from_row)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let reviewed_count: i64 = conn
        .query_row(
            &format!(
                "SELECT COUNT(*) FROM sessions s
                 JOIN workspace_members m ON m.user_id = s.user_id
                      AND m.workspace_id = ?1 AND m.role = 'client' AND m.status = 'active'
                 WHERE s.archived_at IS NULL AND s.finished_at IS NOT NULL AND s.reviewed_at IS NOT NULL
                   AND COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) <= date('now'){}",
                scope_clause
            ),
            [workspace_id],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(WorkspaceReviewsResponse {
        workspace_id,
        pending_count: pending.len() as i64,
        reviewed_count,
        pending,
        recently_reviewed,
    }))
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
    workspace_id: Option<i64>,
}

#[derive(Serialize)]
struct AssignmentResponse {
    id: i64,
    trainer_id: i64,
    client_id: i64,
    workspace_id: Option<i64>,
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
    program_id: Option<i64>,
    program_day_id: Option<i64>,
    program_name: Option<String>,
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
        workspace_id: row.get(13)?,
        program_id: row.get(14)?,
        program_day_id: row.get(15)?,
        program_name: row.get(16)?,
        template,
    })
}

const ASSIGNMENT_SELECT: &str = "
    SELECT a.id, a.trainer_id, a.client_id, a.template_id, t.name,
           a.scheduled_date, a.day_of_week, a.start_date, a.end_date, a.notes, a.created_at,
           a.completed_session_id, a.completed_at, a.workspace_id,
           a.program_id, a.program_day_id, p.name
    FROM workout_assignments a
    JOIN workout_templates t ON t.id = a.template_id
    LEFT JOIN programs p ON p.id = a.program_id";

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
    if let Some(workspace_id) = query.workspace_id {
        if workspace_membership(&conn, workspace_id, authed.id)?.is_none() {
            return Err(StatusCode::FORBIDDEN);
        }
    }
    let mut stmt = conn
        .prepare(&format!(
            "{ASSIGNMENT_SELECT}
             WHERE a.client_id = ?1 AND a.archived_at IS NULL AND t.archived_at IS NULL
               AND (?2 IS NULL OR a.workspace_id = ?2)
             ORDER BY COALESCE(a.scheduled_date, a.start_date, ''), a.id"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let ids: Vec<i64> = stmt
        .query_map((target, query.workspace_id), |row| row.get(0))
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
    workspace_id: Option<i64>,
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
    let workspace_id = match payload.workspace_id {
        Some(workspace_id) => {
            if !can_manage_workspace(&conn, workspace_id, authed.id)?
                || !can_coach_user(&conn, authed.id, payload.client_id)?
            {
                return Err(StatusCode::FORBIDDEN);
            }
            let client_member = matches!(
                workspace_membership(&conn, workspace_id, payload.client_id)?,
                Some((_, role, status, _)) if role == "client" && status == "active"
            );
            if !client_member {
                return Err(StatusCode::FORBIDDEN);
            }
            Some(workspace_id)
        }
        None => shared_workspace_id(&conn, authed.id, payload.client_id)?,
    };
    let Some(workspace_id) = workspace_id else {
        return Err(StatusCode::FORBIDDEN);
    };
    if !can_manage_workspace(&conn, workspace_id, authed.id)?
        || !can_coach_user(&conn, authed.id, payload.client_id)?
    {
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
    let owner_is_workspace_coach = match template_owner_id {
        Some(owner_id) => {
            matches!(
                workspace_membership(&conn, workspace_id, owner_id)?,
                Some((_, role, status, _))
                    if (role == "owner" || role == "coach") && status == "active"
            )
        }
        None => false,
    };
    let can_use_template = is_builtin
        || template_owner_id == Some(authed.id)
        || template_owner_id == Some(payload.client_id)
        || owner_is_workspace_coach;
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
        "INSERT INTO workout_assignments (trainer_id, client_id, workspace_id, template_id, scheduled_date, day_of_week, start_date, end_date, notes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        (
            authed.id,
            payload.client_id,
            workspace_id,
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
    if payload.client_id != authed.id {
        let template_name: String = conn
            .query_row(
                "SELECT name FROM workout_templates WHERE id = ?1",
                [payload.template_id],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| "a workout".to_string());
        notify_user(
            &state,
            &conn,
            payload.client_id,
            Some(authed.id),
            Some(workspace_id),
            None,
            "assignment",
            "New workout assigned",
            &format!("{} assigned \"{}\" to you", authed.name, template_name),
        );
    }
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
    let existing: Option<(i64, i64, Option<i64>)> = conn
        .query_row(
            "SELECT trainer_id, client_id, workspace_id FROM workout_assignments WHERE id = ?1 AND archived_at IS NULL",
            [assignment_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((trainer_id, client_id, workspace_id)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    let allowed = match workspace_id {
        Some(workspace_id) => can_manage_workspace(&conn, workspace_id, authed.id)?,
        None => trainer_id == authed.id,
    };
    if !allowed {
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
    let owner_is_workspace_coach = match (template_owner_id, workspace_id) {
        (Some(owner_id), Some(workspace_id)) => matches!(
            workspace_membership(&conn, workspace_id, owner_id)?,
            Some((_, role, status, _))
                if (role == "owner" || role == "coach") && status == "active"
        ),
        _ => false,
    };
    if !(is_builtin
        || template_owner_id == Some(authed.id)
        || template_owner_id == Some(client_id)
        || owner_is_workspace_coach)
    {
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
    let existing: Option<(i64, Option<i64>, Option<String>)> = conn
        .query_row(
            "SELECT trainer_id, workspace_id, archived_at FROM workout_assignments WHERE id = ?1",
            [assignment_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((trainer_id, workspace_id, archived_at)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    let allowed = match workspace_id {
        Some(workspace_id) => can_manage_workspace(&conn, workspace_id, authed.id)?,
        None => trainer_id == authed.id,
    };
    if !allowed || archived_at.is_some() {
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
    grade: Option<String>,
    feedback_shared: bool,
}

#[derive(Deserialize)]
struct CreateCommentRequest {
    body: String,
}

#[derive(Deserialize)]
struct ReviewSessionRequest {
    reviewed: Option<bool>,
    grade: Option<String>,
    feedback_shared: Option<bool>,
}

fn load_session_feedback(
    conn: &rusqlite::Connection,
    session_id: i64,
) -> Result<SessionFeedbackResponse, StatusCode> {
    let mut stmt = conn
        .prepare(
            "SELECT c.id, c.session_id, c.author_id, u.name,
                    CASE WHEN c.author_id = s.user_id THEN 'client'
                         WHEN EXISTS (
                             SELECT 1 FROM workspace_members cm
                             JOIN workspace_members tm ON tm.workspace_id = cm.workspace_id
                             JOIN workspaces w ON w.id = cm.workspace_id
                             WHERE cm.user_id = s.user_id AND cm.role = 'client' AND cm.status = 'active'
                               AND tm.user_id = c.author_id AND tm.role IN ('owner', 'coach') AND tm.status = 'active'
                               AND w.kind IN ('coaching', 'gym')
                         ) THEN 'trainer'
                         ELSE 'client' END,
                    c.body, c.created_at
             FROM session_comments c
             JOIN users u ON u.id = c.author_id
             JOIN sessions s ON s.id = c.session_id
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
    let (reviewed_at, reviewed_by, grade, feedback_shared): (Option<String>, Option<i64>, Option<String>, i64) = conn
        .query_row(
            "SELECT reviewed_at, reviewed_by, grade, feedback_shared FROM sessions WHERE id = ?1",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .unwrap_or((None, None, None, 0));
    Ok(SessionFeedbackResponse {
        comments,
        reviewed_at,
        reviewed_by,
        grade,
        feedback_shared: feedback_shared != 0,
    })
}

/// Client viewers only see their own overall thread comments and no grade unless
/// the trainer explicitly shared the overall feedback.
fn feedback_for_viewer(
    conn: &rusqlite::Connection,
    session_id: i64,
    viewer_id: i64,
    mut feedback: SessionFeedbackResponse,
) -> Result<SessionFeedbackResponse, StatusCode> {
    let (owner_id, shared): (i64, i64) = conn
        .query_row(
            "SELECT user_id, COALESCE(feedback_shared, 0) FROM sessions WHERE id = ?1",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if owner_id == viewer_id && shared == 0 {
        feedback.comments.retain(|c| c.author_id == viewer_id);
        feedback.grade = None;
        feedback.feedback_shared = false;
    }
    Ok(feedback)
}

async fn get_session_feedback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
) -> Result<Json<SessionFeedbackResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;
    let fb = load_session_feedback(&conn, session_id)?;
    Ok(Json(feedback_for_viewer(&conn, session_id, authed.id, fb)?))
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
    let (owner_id, session_title, feedback_shared): (i64, String, i64) = conn
        .query_row(
            "SELECT user_id, title, COALESCE(feedback_shared, 0) FROM sessions WHERE id = ?1",
            [session_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let body_preview = preview_text(body, 100);
    if owner_id != authed.id && can_coach_user(&conn, authed.id, owner_id)? {
        conn.execute(
            "UPDATE sessions SET reviewed_at = COALESCE(reviewed_at, datetime('now')), reviewed_by = COALESCE(reviewed_by, ?2) WHERE id = ?1",
            (session_id, authed.id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if feedback_shared != 0 {
            let ws = shared_workspace_id(&conn, authed.id, owner_id)?;
            notify_user(
                &state,
                &conn,
                owner_id,
                Some(authed.id),
                ws,
                Some(session_id),
                "session_comment",
                &format!("New coach feedback on {}", session_title),
                &format!("{}: {}", authed.name, body_preview),
            );
        }
    } else if owner_id == authed.id {
        for (coach_id, ws) in coach_recipients(&conn, owner_id) {
            notify_user(
                &state,
                &conn,
                coach_id,
                Some(authed.id),
                ws,
                Some(session_id),
                "session_comment",
                &format!("New reply from {}", authed.name),
                &format!("{}: {}", session_title, body_preview),
            );
        }
    }
    let fb = load_session_feedback(&conn, session_id)?;
    Ok((StatusCode::CREATED, Json(feedback_for_viewer(&conn, session_id, authed.id, fb)?)))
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
    let fb = load_session_feedback(&conn, session_id)?;
    Ok(Json(feedback_for_viewer(&conn, session_id, authed.id, fb)?))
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
    if payload.reviewed.is_none() && payload.grade.is_none() && payload.feedback_shared.is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;
    let (owner_id, finished, due, session_title, prev_reviewed, prev_shared, prev_grade): (
        i64,
        bool,
        bool,
        String,
        bool,
        bool,
        Option<String>,
    ) = conn
        .query_row(
            "SELECT user_id, finished_at IS NOT NULL,
                    COALESCE(NULLIF(session_date, ''), substr(created_at, 1, 10)) <= date('now'),
                    title, reviewed_at IS NOT NULL, COALESCE(feedback_shared, 0), grade
             FROM sessions WHERE id = ?1",
            [session_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get::<_, i64>(1)? != 0,
                    r.get::<_, i64>(2)? != 0,
                    r.get(3)?,
                    r.get::<_, i64>(4)? != 0,
                    r.get::<_, i64>(5)? != 0,
                    r.get(6)?,
                ))
            },
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if owner_id == authed.id || !can_coach_user(&conn, authed.id, owner_id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    if !finished || !due {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(reviewed) = payload.reviewed {
        if reviewed {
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
    }
    if let Some(grade) = payload.grade.as_deref() {
        let grade = grade.trim();
        if !matches!(grade, "" | "excellent" | "good" | "needs_improvement") {
            return Err(StatusCode::BAD_REQUEST);
        }
        if grade.is_empty() {
            conn.execute("UPDATE sessions SET grade = NULL WHERE id = ?1", [session_id])
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        } else {
            conn.execute("UPDATE sessions SET grade = ?1 WHERE id = ?2", (grade, session_id))
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
    }
    if let Some(shared) = payload.feedback_shared {
        conn.execute(
            "UPDATE sessions SET feedback_shared = ?1 WHERE id = ?2",
            (if shared { 1 } else { 0 }, session_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    let ws = shared_workspace_id(&conn, authed.id, owner_id)?;
    if payload.reviewed == Some(true) && !prev_reviewed {
        notify_user(
            &state,
            &conn,
            owner_id,
            Some(authed.id),
            ws,
            Some(session_id),
            "review_completed",
            "Session reviewed",
            &format!("{} reviewed your session \"{}\"", authed.name, session_title),
        );
    }
    let new_shared = payload.feedback_shared.unwrap_or(prev_shared);
    let new_grade = if payload.grade.is_some() {
        payload.grade.as_deref().map(str::trim).filter(|g| !g.is_empty()).map(str::to_string)
    } else {
        prev_grade.clone()
    };
    let grade_changed = new_grade != prev_grade;
    if new_shared && (!prev_shared || grade_changed) {
        let grade_label = match new_grade.as_deref() {
            Some("excellent") => Some("Excellent"),
            Some("good") => Some("Good"),
            Some("needs_improvement") => Some("Needs Improvement"),
            _ => None,
        };
        let body = match grade_label {
            Some(label) => format!("{} shared overall feedback for \"{}\" — grade: {}", authed.name, session_title, label),
            None => format!("{} shared overall feedback for \"{}\"", authed.name, session_title),
        };
        notify_user(
            &state,
            &conn,
            owner_id,
            Some(authed.id),
            ws,
            Some(session_id),
            "feedback_shared",
            "Coach shared feedback",
            &body,
        );
    }
    let fb = load_session_feedback(&conn, session_id)?;
    Ok(Json(feedback_for_viewer(&conn, session_id, authed.id, fb)?))
}

// ---------------------------------------------------------------------------
// Per-set / per-exercise comments
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct ItemCommentResponse {
    id: i64,
    session_id: i64,
    set_id: Option<i64>,
    block_id: Option<i64>,
    author_id: i64,
    author_name: String,
    author_role: String,
    body: String,
    created_at: String,
}

fn item_comment_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ItemCommentResponse> {
    Ok(ItemCommentResponse {
        id: row.get(0)?,
        session_id: row.get(1)?,
        set_id: row.get(2)?,
        block_id: row.get(3)?,
        author_id: row.get(4)?,
        author_name: row.get(5)?,
        author_role: row.get(6)?,
        body: row.get(7)?,
        created_at: row.get(8)?,
    })
}

const ITEM_COMMENT_SELECT: &str = "SELECT c.id, c.session_id, c.set_id, c.block_id, c.author_id, u.name,
        CASE WHEN c.author_id = s.user_id THEN 'client' ELSE 'trainer' END,
        c.body, c.created_at
     FROM session_item_comments c
     JOIN users u ON u.id = c.author_id
     JOIN sessions s ON s.id = c.session_id";

async fn list_item_comments(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
) -> Result<Json<Vec<ItemCommentResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;
    let mut stmt = conn
        .prepare(&format!("{ITEM_COMMENT_SELECT} WHERE c.session_id = ?1 ORDER BY c.id ASC"))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([session_id], item_comment_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct CreateItemCommentRequest {
    set_id: Option<i64>,
    block_id: Option<i64>,
    body: String,
}

async fn create_item_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<i64>,
    Json(payload): Json<CreateItemCommentRequest>,
) -> Result<(StatusCode, Json<ItemCommentResponse>), StatusCode> {
    let body = payload.body.trim();
    if body.is_empty() || body.len() > 2000 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_session_access(&conn, session_id, &authed)?;
    match (payload.set_id, payload.block_id) {
        (Some(set_id), None) => {
            let found: Option<i64> = conn
                .query_row(
                    "SELECT st.id FROM sets st JOIN blocks b ON b.id = st.block_id WHERE st.id = ?1 AND b.session_id = ?2",
                    (set_id, session_id),
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if found.is_none() {
                return Err(StatusCode::NOT_FOUND);
            }
        }
        (None, Some(block_id)) => {
            let found: Option<i64> = conn
                .query_row(
                    "SELECT id FROM blocks WHERE id = ?1 AND session_id = ?2",
                    (block_id, session_id),
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if found.is_none() {
                return Err(StatusCode::NOT_FOUND);
            }
        }
        _ => return Err(StatusCode::BAD_REQUEST),
    }
    let cur = conn
        .execute(
            "INSERT INTO session_item_comments (session_id, set_id, block_id, author_id, body) VALUES (?1, ?2, ?3, ?4, ?5)",
            (session_id, payload.set_id, payload.block_id, authed.id, body),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let comment_id = conn.last_insert_rowid();
    let _ = cur;
    let created = conn
        .query_row(
            &format!("{ITEM_COMMENT_SELECT} WHERE c.id = ?1"),
            [comment_id],
            item_comment_from_row,
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if let Some((owner_id, session_title)) = conn
        .query_row(
            "SELECT user_id, title FROM sessions WHERE id = ?1",
            [session_id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        let target_name = match (payload.set_id, payload.block_id) {
            (Some(_), None) => conn
                .query_row(
                    "SELECT b.exercise_name FROM sets st JOIN blocks b ON b.id = st.block_id WHERE st.id = ?1",
                    [payload.set_id.unwrap()],
                    |row| row.get::<_, String>(0),
                )
                .unwrap_or_else(|_| "an exercise".to_string()),
            (None, Some(block_id)) => conn
                .query_row(
                    "SELECT exercise_name FROM blocks WHERE id = ?1",
                    [block_id],
                    |row| row.get::<_, String>(0),
                )
                .unwrap_or_else(|_| "an exercise".to_string()),
            _ => "an exercise".to_string(),
        };
        let body_preview = preview_text(body, 100);
        if authed.id != owner_id {
            if can_coach_user(&conn, authed.id, owner_id)? {
                let ws = shared_workspace_id(&conn, authed.id, owner_id)?;
                notify_user(
                    &state,
                    &conn,
                    owner_id,
                    Some(authed.id),
                    ws,
                    Some(session_id),
                    "item_comment",
                    &format!("New coach comment on {}", session_title),
                    &format!("{} ({}) — {}", authed.name, target_name, body_preview),
                );
            }
        } else {
            for (coach_id, ws) in coach_recipients(&conn, owner_id) {
                notify_user(
                    &state,
                    &conn,
                    coach_id,
                    Some(authed.id),
                    ws,
                    Some(session_id),
                    "item_comment",
                    &format!("New comment from {}", authed.name),
                    &format!("{} on {}: {}", session_title, target_name, body_preview),
                );
            }
        }
    }
    Ok((StatusCode::CREATED, Json(created)))
}

// ---------------------------------------------------------------------------
// Notifications & web push
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct NotificationResponse {
    id: i64,
    actor_id: Option<i64>,
    workspace_id: Option<i64>,
    session_id: Option<i64>,
    kind: String,
    title: String,
    body: String,
    read_at: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
struct NotificationListResponse {
    notifications: Vec<NotificationResponse>,
    unread_count: i64,
}

fn notification_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<NotificationResponse> {
    Ok(NotificationResponse {
        id: row.get(0)?,
        actor_id: row.get(1)?,
        workspace_id: row.get(2)?,
        session_id: row.get(3)?,
        kind: row.get(4)?,
        title: row.get(5)?,
        body: row.get(6)?,
        read_at: row.get(7)?,
        created_at: row.get(8)?,
    })
}

fn vapid_private_key(conn: &rusqlite::Connection) -> Result<String, StatusCode> {
    if let Some(existing) = conn
        .query_row(
            "SELECT value FROM server_config WHERE key = 'vapid_private_key'",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        return Ok(existing);
    }
    let mut rng = rand::thread_rng();
    let mut key = String::new();
    for _ in 0..16 {
        let mut bytes = [0u8; 32];
        rng.fill_bytes(&mut bytes);
        let encoded = Base64UrlSafeNoPadding::encode_to_string(bytes)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if VapidSignatureBuilder::from_base64_no_sub(&encoded).is_ok() {
            key = encoded;
            break;
        }
    }
    if key.is_empty() {
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    }
    conn.execute(
        "INSERT OR REPLACE INTO server_config (key, value) VALUES ('vapid_private_key', ?1)",
        [&key],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(key)
}

fn vapid_public_key(conn: &rusqlite::Connection) -> Result<String, StatusCode> {
    let private = vapid_private_key(conn)?;
    let builder = VapidSignatureBuilder::from_base64_no_sub(&private)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Base64UrlSafeNoPadding::encode_to_string(builder.get_public_key())
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn push_to_user(state: AppState, user_id: i64, title: String, body: String) {
    let (private_key, subs) = {
        let conn = state.db.lock().await;
        let Ok(private_key) = vapid_private_key(&conn) else {
            return;
        };
        let mut stmt = match conn.prepare(
            "SELECT endpoint, p256dh, auth FROM push_subscriptions WHERE user_id = ?1",
        ) {
            Ok(stmt) => stmt,
            Err(_) => return,
        };
        let subs = stmt
            .query_map([user_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .ok()
            .and_then(|rows| rows.collect::<Result<Vec<_>, _>>().ok())
            .unwrap_or_default();
        (private_key, subs)
    };
    if subs.is_empty() {
        return;
    }
    let Ok(client) = HyperWebPushClient::new() else {
        return;
    };
    let payload = serde_json::json!({ "title": title, "body": body, "url": "/" }).to_string();
    for (endpoint, p256dh, auth) in subs {
        let info = SubscriptionInfo::new(endpoint.clone(), p256dh, auth);
        let Ok(mut sig_builder) = VapidSignatureBuilder::from_base64(&private_key, &info) else {
            continue;
        };
        sig_builder.add_claim("sub", "mailto:admin@gymnote.local");
        let Ok(signature) = sig_builder.build() else {
            continue;
        };
        let mut builder = WebPushMessageBuilder::new(&info);
        builder.set_payload(ContentEncoding::Aes128Gcm, payload.as_bytes());
        builder.set_vapid_signature(signature);
        builder.set_ttl(86400);
        let Ok(message) = builder.build() else {
            continue;
        };
        if let Err(err) = client.send(message).await {
            if matches!(
                err,
                WebPushError::EndpointNotFound(_) | WebPushError::EndpointNotValid(_)
            ) {
                let conn = state.db.lock().await;
                let _ = conn.execute("DELETE FROM push_subscriptions WHERE endpoint = ?1", [&endpoint]);
            }
        }
    }
}

/// Insert an in-app notification and schedule a web-push delivery.
fn notify_user(
    state: &AppState,
    conn: &rusqlite::Connection,
    user_id: i64,
    actor_id: Option<i64>,
    workspace_id: Option<i64>,
    session_id: Option<i64>,
    kind: &str,
    title: &str,
    body: &str,
) {
    if actor_id == Some(user_id) {
        return;
    }
    let result = conn.execute(
        "INSERT INTO notifications (user_id, actor_id, workspace_id, session_id, kind, title, body)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (user_id, actor_id, workspace_id, session_id, kind, title, body),
    );
    if result.is_err() {
        return;
    }
    let st = state.clone();
    let title = title.to_string();
    let body = body.to_string();
    tokio::spawn(async move {
        push_to_user(st, user_id, title, body).await;
    });
}

fn user_name(conn: &rusqlite::Connection, user_id: i64) -> String {
    conn.query_row("SELECT name FROM users WHERE id = ?1", [user_id], |row| row.get(0))
        .unwrap_or_else(|_| "Someone".to_string())
}

fn workspace_name(conn: &rusqlite::Connection, workspace_id: i64) -> String {
    conn.query_row("SELECT name FROM workspaces WHERE id = ?1", [workspace_id], |row| row.get(0))
        .unwrap_or_else(|_| "workspace".to_string())
}

/// Active owners/coaches in coaching/gym workspaces where `client_id` is an active client.
fn coach_recipients(conn: &rusqlite::Connection, client_id: i64) -> Vec<(i64, Option<i64>)> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT tm.user_id, cm.workspace_id FROM workspace_members cm
         JOIN workspace_members tm ON tm.workspace_id = cm.workspace_id
              AND tm.role IN ('owner', 'coach') AND tm.status = 'active'
         JOIN workspaces w ON w.id = cm.workspace_id
         WHERE cm.user_id = ?1 AND cm.role = 'client' AND cm.status = 'active'
           AND w.kind IN ('coaching', 'gym') AND tm.user_id != ?1
         ORDER BY tm.user_id, cm.workspace_id",
    ) else {
        return Vec::new();
    };
    let rows = stmt
        .query_map([client_id], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
        .ok();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    if let Some(rows) = rows {
        for item in rows.flatten() {
            if seen.insert(item.0) {
                out.push((item.0, Some(item.1)));
            }
        }
    }
    out
}

fn preview_text(body: &str, max: usize) -> String {
    let clean = body.trim().replace('\n', " ");
    if clean.chars().count() <= max {
        clean
    } else {
        let mut out: String = clean.chars().take(max).collect();
        out.push('…');
        out
    }
}

async fn list_notifications(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<NotificationListResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, actor_id, workspace_id, session_id, kind, title, body, read_at, created_at
             FROM notifications WHERE user_id = ?1 ORDER BY id DESC LIMIT 50",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let notifications = stmt
        .query_map([authed.id], notification_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let unread_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM notifications WHERE user_id = ?1 AND read_at IS NULL",
            [authed.id],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(NotificationListResponse {
        notifications,
        unread_count,
    }))
}

async fn mark_notification_read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(notification_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let changed = conn
        .execute(
            "UPDATE notifications SET read_at = COALESCE(read_at, datetime('now')) WHERE id = ?1 AND user_id = ?2",
            (notification_id, authed.id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if changed == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn mark_all_notifications_read(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    conn.execute(
        "UPDATE notifications SET read_at = datetime('now') WHERE user_id = ?1 AND read_at IS NULL",
        [authed.id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn push_public_key(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.db.lock().await;
    let _authed = require_auth(&headers, &conn)?;
    let public_key = vapid_public_key(&conn)?;
    Ok(Json(serde_json::json!({ "public_key": public_key })))
}

#[derive(Deserialize)]
struct PushSubscribeRequest {
    endpoint: String,
    keys: PushSubscribeKeys,
}

#[derive(Deserialize)]
struct PushSubscribeKeys {
    p256dh: String,
    auth: String,
}

async fn push_subscribe(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<PushSubscribeRequest>,
) -> Result<StatusCode, StatusCode> {
    if payload.endpoint.trim().is_empty()
        || payload.keys.p256dh.trim().is_empty()
        || payload.keys.auth.trim().is_empty()
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    conn.execute(
        "INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(endpoint) DO UPDATE SET user_id = excluded.user_id, p256dh = excluded.p256dh, auth = excluded.auth",
        (
            authed.id,
            payload.endpoint.trim(),
            payload.keys.p256dh.trim(),
            payload.keys.auth.trim(),
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct PushUnsubscribeRequest {
    endpoint: String,
}

async fn push_unsubscribe(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<PushUnsubscribeRequest>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    conn.execute(
        "DELETE FROM push_subscriptions WHERE user_id = ?1 AND endpoint = ?2",
        (authed.id, payload.endpoint.trim()),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Client profile, notes, metrics, photos, reports, billing
// ---------------------------------------------------------------------------

fn require_workspace_client(
    conn: &rusqlite::Connection,
    workspace_id: i64,
    client_id: i64,
    authed_id: i64,
) -> Result<(), StatusCode> {
    if !can_manage_workspace(conn, workspace_id, authed_id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    match workspace_membership(conn, workspace_id, client_id)? {
        Some((_, role, _status, _)) if role == "client" => Ok(()),
        _ => Err(StatusCode::NOT_FOUND),
    }
}

#[derive(Serialize)]
struct ClientProfileResponse {
    user_id: i64,
    name: String,
    email: String,
    phone: Option<String>,
    status: String,
    joined_at: String,
    calendar_shared: bool,
    date_of_birth: Option<String>,
    address: Option<String>,
    emergency_contact_name: Option<String>,
    emergency_contact_phone: Option<String>,
    goals: Option<String>,
    tags: Option<String>,
}

fn load_client_profile(
    conn: &rusqlite::Connection,
    workspace_id: i64,
    client_id: i64,
) -> Result<ClientProfileResponse, StatusCode> {
    conn.query_row(
        "SELECT u.id, u.name, u.email, u.phone, m.status, m.created_at, m.calendar_shared,
                p.date_of_birth, p.address, p.emergency_contact_name, p.emergency_contact_phone, p.goals, p.tags
         FROM workspace_members m
         JOIN users u ON u.id = m.user_id
         LEFT JOIN client_profiles p ON p.user_id = u.id
         WHERE m.workspace_id = ?1 AND m.user_id = ?2 AND m.role = 'client'",
        (workspace_id, client_id),
        |row| {
            Ok(ClientProfileResponse {
                user_id: row.get(0)?,
                name: row.get(1)?,
                email: row.get(2)?,
                phone: row.get(3)?,
                status: row.get(4)?,
                joined_at: row.get(5)?,
                calendar_shared: row.get::<_, i64>(6)? != 0,
                date_of_birth: row.get(7)?,
                address: row.get(8)?,
                emergency_contact_name: row.get(9)?,
                emergency_contact_phone: row.get(10)?,
                goals: row.get(11)?,
                tags: row.get(12)?,
            })
        },
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(StatusCode::NOT_FOUND)
}

async fn get_client_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
) -> Result<Json<ClientProfileResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    Ok(Json(load_client_profile(&conn, workspace_id, client_id)?))
}

#[derive(Deserialize)]
struct UpdateClientProfileRequest {
    phone: Option<String>,
    date_of_birth: Option<String>,
    address: Option<String>,
    emergency_contact_name: Option<String>,
    emergency_contact_phone: Option<String>,
    goals: Option<String>,
    tags: Option<String>,
}

fn clean_opt(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

async fn update_client_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
    Json(payload): Json<UpdateClientProfileRequest>,
) -> Result<Json<ClientProfileResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    if let Some(dob) = payload.date_of_birth.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !is_valid_date(dob) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let current = load_client_profile(&conn, workspace_id, client_id)?;
    let pick = |new: Option<String>, old: Option<String>| -> Option<String> {
        match new {
            Some(v) => clean_opt(Some(v)),
            None => old,
        }
    };
    if let Some(phone_in) = payload.phone.as_ref() {
        let phone = clean_opt(Some(phone_in.clone()));
        conn.execute("UPDATE users SET phone = ?1 WHERE id = ?2", (&phone, client_id))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    let dob = pick(payload.date_of_birth, current.date_of_birth);
    let address = pick(payload.address, current.address);
    let ec_name = pick(payload.emergency_contact_name, current.emergency_contact_name);
    let ec_phone = pick(payload.emergency_contact_phone, current.emergency_contact_phone);
    let goals = pick(payload.goals, current.goals);
    let tags = pick(payload.tags, current.tags);
    conn.execute(
        "INSERT INTO client_profiles (user_id, date_of_birth, address, emergency_contact_name, emergency_contact_phone, goals, tags, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, datetime('now'))
         ON CONFLICT(user_id) DO UPDATE SET
           date_of_birth = excluded.date_of_birth,
           address = excluded.address,
           emergency_contact_name = excluded.emergency_contact_name,
           emergency_contact_phone = excluded.emergency_contact_phone,
           goals = excluded.goals,
           tags = excluded.tags,
           updated_at = datetime('now')",
        (client_id, &dob, &address, &ec_name, &ec_phone, &goals, &tags),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(load_client_profile(&conn, workspace_id, client_id)?))
}

#[derive(Serialize)]
struct ClientNoteResponse {
    id: i64,
    body: String,
    author_id: i64,
    author_name: String,
    created_at: String,
    session_id: Option<i64>,
}

fn load_my_profile(conn: &rusqlite::Connection, user_id: i64) -> Result<ClientProfileResponse, StatusCode> {
    conn.query_row(
        "SELECT u.id, u.name, u.email, u.phone, u.created_at, p.date_of_birth, p.address,
                p.emergency_contact_name, p.emergency_contact_phone, p.goals, p.tags
         FROM users u LEFT JOIN client_profiles p ON p.user_id = u.id WHERE u.id = ?1",
        [user_id],
        |row| {
            Ok(ClientProfileResponse {
                user_id: row.get(0)?,
                name: row.get(1)?,
                email: row.get(2)?,
                phone: row.get(3)?,
                status: "active".to_string(),
                joined_at: row.get(4)?,
                calendar_shared: false,
                date_of_birth: row.get(5)?,
                address: row.get(6)?,
                emergency_contact_name: row.get(7)?,
                emergency_contact_phone: row.get(8)?,
                goals: row.get(9)?,
                tags: row.get(10)?,
            })
        },
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(StatusCode::NOT_FOUND)
}

async fn get_my_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ClientProfileResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    Ok(Json(load_my_profile(&conn, authed.id)?))
}

#[derive(Deserialize)]
struct UpdateMyProfileRequest {
    date_of_birth: Option<String>,
    address: Option<String>,
    emergency_contact_name: Option<String>,
    emergency_contact_phone: Option<String>,
    tags: Option<String>,
}

async fn update_my_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateMyProfileRequest>,
) -> Result<Json<ClientProfileResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if let Some(dob) = payload.date_of_birth.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !is_valid_date(dob) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let current = load_my_profile(&conn, authed.id)?;
    let pick = |new: Option<String>, old: Option<String>| -> Option<String> {
        match new {
            Some(v) => clean_opt(Some(v)),
            None => old,
        }
    };
    let dob = pick(payload.date_of_birth, current.date_of_birth);
    let address = pick(payload.address, current.address);
    let ec_name = pick(payload.emergency_contact_name, current.emergency_contact_name);
    let ec_phone = pick(payload.emergency_contact_phone, current.emergency_contact_phone);
    let tags = pick(payload.tags, current.tags);
    conn.execute(
        "INSERT INTO client_profiles (user_id, date_of_birth, address, emergency_contact_name, emergency_contact_phone, goals, tags, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, datetime('now'))
         ON CONFLICT(user_id) DO UPDATE SET
           date_of_birth = excluded.date_of_birth,
           address = excluded.address,
           emergency_contact_name = excluded.emergency_contact_name,
           emergency_contact_phone = excluded.emergency_contact_phone,
           tags = excluded.tags,
           updated_at = datetime('now')",
        (authed.id, &dob, &address, &ec_name, &ec_phone, &current.goals, &tags),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(load_my_profile(&conn, authed.id)?))
}

async fn list_client_notes(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
) -> Result<Json<Vec<ClientNoteResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let mut stmt = conn
        .prepare(
            "SELECT n.id, n.body, n.author_id, u.name, n.created_at, n.session_id
             FROM trainer_client_notes n JOIN users u ON u.id = n.author_id
             WHERE n.workspace_id = ?1 AND n.client_id = ?2 ORDER BY n.id DESC",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map((workspace_id, client_id), |row| {
            Ok(ClientNoteResponse {
                id: row.get(0)?,
                body: row.get(1)?,
                author_id: row.get(2)?,
                author_name: row.get(3)?,
                created_at: row.get(4)?,
                session_id: row.get(5)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct ClientNoteRequest {
    body: String,
    session_id: Option<i64>,
}

async fn create_client_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
    Json(payload): Json<ClientNoteRequest>,
) -> Result<(StatusCode, Json<ClientNoteResponse>), StatusCode> {
    let body = payload.body.trim();
    if body.is_empty() || body.len() > 4000 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    if let Some(session_id) = payload.session_id {
        let valid: Option<i64> = conn
            .query_row(
                "SELECT id FROM sessions WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL",
                (session_id, client_id),
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if valid.is_none() {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    conn.execute(
        "INSERT INTO trainer_client_notes (workspace_id, client_id, author_id, body, session_id) VALUES (?1, ?2, ?3, ?4, ?5)",
        (workspace_id, client_id, authed.id, body, payload.session_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let id = conn.last_insert_rowid();
    let created = conn
        .query_row(
            "SELECT n.id, n.body, n.author_id, u.name, n.created_at, n.session_id
             FROM trainer_client_notes n JOIN users u ON u.id = n.author_id WHERE n.id = ?1",
            [id],
            |row| {
                Ok(ClientNoteResponse {
                    id: row.get(0)?,
                    body: row.get(1)?,
                    author_id: row.get(2)?,
                    author_name: row.get(3)?,
                    created_at: row.get(4)?,
                    session_id: row.get(5)?,
                })
            },
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn delete_client_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id, note_id)): Path<(i64, i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let changed = conn
        .execute(
            "DELETE FROM trainer_client_notes WHERE id = ?1 AND workspace_id = ?2 AND client_id = ?3",
            (note_id, workspace_id, client_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if changed == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct BodyMetricResponse {
    id: i64,
    recorded_on: String,
    weight: Option<f64>,
    weight_unit: String,
    body_fat: Option<f64>,
    notes: Option<String>,
    created_at: String,
}

async fn list_my_metrics(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<BodyMetricResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, recorded_on, weight, weight_unit, body_fat, notes, created_at
             FROM body_metrics WHERE user_id = ?1 ORDER BY recorded_on DESC, id DESC LIMIT 100",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([authed.id], |row| {
            Ok(BodyMetricResponse {
                id: row.get(0)?,
                recorded_on: row.get(1)?,
                weight: row.get(2)?,
                weight_unit: row.get(3)?,
                body_fat: row.get(4)?,
                notes: row.get(5)?,
                created_at: row.get(6)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

async fn create_my_metric(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateBodyMetricRequest>,
) -> Result<(StatusCode, Json<BodyMetricResponse>), StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let recorded_on = payload
        .recorded_on
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    if !recorded_on.is_empty() && !is_valid_date(recorded_on) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(w) = payload.weight {
        if !w.is_finite() || w < 0.0 {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(bf) = payload.body_fat {
        if !bf.is_finite() || !(0.0..=100.0).contains(&bf) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let unit = payload.weight_unit.as_deref().unwrap_or("lb");
    if unit != "lb" && unit != "kg" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let notes = clean_opt(payload.notes);
    if recorded_on.is_empty() {
        conn.execute(
            "INSERT INTO body_metrics (user_id, recorded_on, weight, weight_unit, body_fat, notes, created_by) VALUES (?1, date('now'), ?2, ?3, ?4, ?5, ?6)",
            (authed.id, payload.weight, unit, payload.body_fat, &notes, authed.id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    } else {
        conn.execute(
            "INSERT INTO body_metrics (user_id, recorded_on, weight, weight_unit, body_fat, notes, created_by) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (authed.id, recorded_on, payload.weight, unit, payload.body_fat, &notes, authed.id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    let id = conn.last_insert_rowid();
    let created = conn
        .query_row(
            "SELECT id, recorded_on, weight, weight_unit, body_fat, notes, created_at FROM body_metrics WHERE id = ?1",
            [id],
            |row| {
                Ok(BodyMetricResponse {
                    id: row.get(0)?,
                    recorded_on: row.get(1)?,
                    weight: row.get(2)?,
                    weight_unit: row.get(3)?,
                    body_fat: row.get(4)?,
                    notes: row.get(5)?,
                    created_at: row.get(6)?,
                })
            },
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = check_goal_events(&state, &conn, authed.id, Some(authed.id), None, None, true);
    Ok((StatusCode::CREATED, Json(created)))
}

async fn delete_my_metric(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(metric_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let changed = conn
        .execute(
            "DELETE FROM body_metrics WHERE id = ?1 AND user_id = ?2",
            (metric_id, authed.id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if changed == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn list_my_photos(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<ProgressPhotoResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, taken_on, notes, content_type, created_at
             FROM progress_photos WHERE user_id = ?1 ORDER BY taken_on DESC, id DESC LIMIT 100",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([authed.id], |row| {
            Ok(ProgressPhotoResponse {
                id: row.get(0)?,
                taken_on: row.get(1)?,
                notes: row.get(2)?,
                content_type: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

async fn upload_my_photo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<UploadPhotoQuery>,
    body: Bytes,
) -> Result<(StatusCode, Json<ProgressPhotoResponse>), StatusCode> {
    if body.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();
    let ext = match content_type.as_str() {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/jpeg" | "image/jpg" => "jpg",
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    let taken_on = query.taken_on.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(d) = taken_on {
        if !is_valid_date(d) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let notes = clean_opt(query.notes);
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let dir = photo_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let nonce: u64 = rand::random();
    let filename = format!("{}-{}-{}.{}", authed.id, chrono_free_timestamp(), nonce, ext);
    let path = format!("{}/{}", dir.trim_end_matches('/'), filename);
    tokio::fs::write(&path, &body)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let insert_result = if let Some(d) = taken_on {
        conn.execute(
            "INSERT INTO progress_photos (user_id, taken_on, file_path, content_type, notes, uploaded_by) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (authed.id, d, &path, &content_type, &notes, authed.id),
        )
    } else {
        conn.execute(
            "INSERT INTO progress_photos (user_id, taken_on, file_path, content_type, notes, uploaded_by) VALUES (?1, date('now'), ?2, ?3, ?4, ?5)",
            (authed.id, &path, &content_type, &notes, authed.id),
        )
    };
    if insert_result.is_err() {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    }
    let id = conn.last_insert_rowid();
    let created = conn
        .query_row(
            "SELECT id, taken_on, notes, content_type, created_at FROM progress_photos WHERE id = ?1",
            [id],
            |row| {
                Ok(ProgressPhotoResponse {
                    id: row.get(0)?,
                    taken_on: row.get(1)?,
                    notes: row.get(2)?,
                    content_type: row.get(3)?,
                    created_at: row.get(4)?,
                })
            },
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn get_my_photo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(photo_id): Path<i64>,
) -> Result<Response, StatusCode> {
    let (path, content_type) = {
        let conn = state.db.lock().await;
        let authed = require_auth(&headers, &conn)?;
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT file_path, content_type FROM progress_photos WHERE id = ?1 AND user_id = ?2",
                (photo_id, authed.id),
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        row.ok_or(StatusCode::NOT_FOUND)?
    };
    let bytes = tokio::fs::read(&path).await.map_err(|_| StatusCode::NOT_FOUND)?;
    let mut res = bytes.into_response();
    if let Ok(v) = HeaderValue::from_str(&content_type) {
        res.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    Ok(res)
}

async fn delete_my_photo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(photo_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let row: Option<String> = conn
        .query_row(
            "SELECT file_path FROM progress_photos WHERE id = ?1 AND user_id = ?2",
            (photo_id, authed.id),
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(path) = row else {
        return Err(StatusCode::NOT_FOUND);
    };
    conn.execute("DELETE FROM progress_photos WHERE id = ?1", [photo_id])
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = tokio::fs::remove_file(path).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_body_metrics(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
) -> Result<Json<Vec<BodyMetricResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, recorded_on, weight, weight_unit, body_fat, notes, created_at
             FROM body_metrics WHERE user_id = ?1 ORDER BY recorded_on DESC, id DESC LIMIT 100",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([client_id], |row| {
            Ok(BodyMetricResponse {
                id: row.get(0)?,
                recorded_on: row.get(1)?,
                weight: row.get(2)?,
                weight_unit: row.get(3)?,
                body_fat: row.get(4)?,
                notes: row.get(5)?,
                created_at: row.get(6)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct CreateBodyMetricRequest {
    recorded_on: Option<String>,
    weight: Option<f64>,
    weight_unit: Option<String>,
    body_fat: Option<f64>,
    notes: Option<String>,
}

async fn create_body_metric(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
    Json(payload): Json<CreateBodyMetricRequest>,
) -> Result<(StatusCode, Json<BodyMetricResponse>), StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let recorded_on = payload
        .recorded_on
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    if !recorded_on.is_empty() && !is_valid_date(recorded_on) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(w) = payload.weight {
        if !w.is_finite() || w < 0.0 {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(bf) = payload.body_fat {
        if !bf.is_finite() || !(0.0..=100.0).contains(&bf) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let unit = payload.weight_unit.as_deref().unwrap_or("lb");
    if unit != "lb" && unit != "kg" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let notes = clean_opt(payload.notes);
    if recorded_on.is_empty() {
        conn.execute(
            "INSERT INTO body_metrics (user_id, recorded_on, weight, weight_unit, body_fat, notes, created_by) VALUES (?1, date('now'), ?2, ?3, ?4, ?5, ?6)",
            (client_id, payload.weight, unit, payload.body_fat, &notes, authed.id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    } else {
        conn.execute(
            "INSERT INTO body_metrics (user_id, recorded_on, weight, weight_unit, body_fat, notes, created_by) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (client_id, recorded_on, payload.weight, unit, payload.body_fat, &notes, authed.id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    let id = conn.last_insert_rowid();
    let created = conn
        .query_row(
            "SELECT id, recorded_on, weight, weight_unit, body_fat, notes, created_at FROM body_metrics WHERE id = ?1",
            [id],
            |row| {
                Ok(BodyMetricResponse {
                    id: row.get(0)?,
                    recorded_on: row.get(1)?,
                    weight: row.get(2)?,
                    weight_unit: row.get(3)?,
                    body_fat: row.get(4)?,
                    notes: row.get(5)?,
                    created_at: row.get(6)?,
                })
            },
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = check_goal_events(&state, &conn, client_id, Some(authed.id), None, None, true);
    Ok((StatusCode::CREATED, Json(created)))
}

async fn delete_body_metric(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id, metric_id)): Path<(i64, i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let changed = conn
        .execute(
            "DELETE FROM body_metrics WHERE id = ?1 AND user_id = ?2",
            (metric_id, client_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if changed == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct ProgressPhotoResponse {
    id: i64,
    taken_on: String,
    notes: Option<String>,
    content_type: String,
    created_at: String,
}

async fn list_progress_photos(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
) -> Result<Json<Vec<ProgressPhotoResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, taken_on, notes, content_type, created_at
             FROM progress_photos WHERE user_id = ?1 ORDER BY taken_on DESC, id DESC LIMIT 100",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([client_id], |row| {
            Ok(ProgressPhotoResponse {
                id: row.get(0)?,
                taken_on: row.get(1)?,
                notes: row.get(2)?,
                content_type: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

fn photo_dir() -> String {
    std::env::var("GYM_NOTE_PHOTO_DIR").unwrap_or_else(|_| "uploads/photos".to_string())
}

#[derive(Deserialize)]
struct UploadPhotoQuery {
    taken_on: Option<String>,
    notes: Option<String>,
}

async fn upload_progress_photo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
    Query(query): Query<UploadPhotoQuery>,
    body: Bytes,
) -> Result<(StatusCode, Json<ProgressPhotoResponse>), StatusCode> {
    if body.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();
    let ext = match content_type.as_str() {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/jpeg" | "image/jpg" => "jpg",
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    let taken_on = query.taken_on.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(d) = taken_on {
        if !is_valid_date(d) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let notes = clean_opt(query.notes);
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let dir = photo_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let nonce: u64 = rand::random();
    let filename = format!("{}-{}-{}.{}", client_id, chrono_free_timestamp(), nonce, ext);
    let path = format!("{}/{}", dir.trim_end_matches('/'), filename);
    tokio::fs::write(&path, &body)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let date_value = taken_on.map(str::to_string);
    let insert_result = if let Some(ref d) = date_value {
        conn.execute(
            "INSERT INTO progress_photos (user_id, taken_on, file_path, content_type, notes, uploaded_by) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (client_id, d, &path, &content_type, &notes, authed.id),
        )
    } else {
        conn.execute(
            "INSERT INTO progress_photos (user_id, taken_on, file_path, content_type, notes, uploaded_by) VALUES (?1, date('now'), ?2, ?3, ?4, ?5)",
            (client_id, &path, &content_type, &notes, authed.id),
        )
    };
    if insert_result.is_err() {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    }
    let id = conn.last_insert_rowid();
    let created = conn
        .query_row(
            "SELECT id, taken_on, notes, content_type, created_at FROM progress_photos WHERE id = ?1",
            [id],
            |row| {
                Ok(ProgressPhotoResponse {
                    id: row.get(0)?,
                    taken_on: row.get(1)?,
                    notes: row.get(2)?,
                    content_type: row.get(3)?,
                    created_at: row.get(4)?,
                })
            },
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}

fn chrono_free_timestamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

async fn get_progress_photo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id, photo_id)): Path<(i64, i64, i64)>,
) -> Result<Response, StatusCode> {
    let (path, content_type) = {
        let conn = state.db.lock().await;
        let authed = require_auth(&headers, &conn)?;
        require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT file_path, content_type FROM progress_photos WHERE id = ?1 AND user_id = ?2",
                (photo_id, client_id),
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        row.ok_or(StatusCode::NOT_FOUND)?
    };
    let bytes = tokio::fs::read(&path).await.map_err(|_| StatusCode::NOT_FOUND)?;
    let mut res = bytes.into_response();
    if let Ok(v) = HeaderValue::from_str(&content_type) {
        res.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    Ok(res)
}

async fn delete_progress_photo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id, photo_id)): Path<(i64, i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let row: Option<String> = conn
        .query_row(
            "SELECT file_path FROM progress_photos WHERE id = ?1 AND user_id = ?2",
            (photo_id, client_id),
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(path) = row else {
        return Err(StatusCode::NOT_FOUND);
    };
    conn.execute("DELETE FROM progress_photos WHERE id = ?1", [photo_id])
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = tokio::fs::remove_file(path).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ReportQuery {
    start_date: Option<String>,
    end_date: Option<String>,
}

#[derive(Serialize)]
struct ClientReportResponse {
    client_name: String,
    client_email: String,
    start_date: String,
    end_date: String,
    goals: Option<String>,
    sessions_logged: i64,
    finished_sessions: i64,
    reviewed_sessions: i64,
    completed_sets: i64,
    total_volume: f64,
    volume_unit: String,
    grades: serde_json::Value,
    assignments_completed: i64,
    assignments_total: i64,
    recent_metrics: Vec<BodyMetricResponse>,
}

async fn client_report(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
    Query(query): Query<ReportQuery>,
) -> Result<Json<ClientReportResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let start_date = query
        .start_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    let end_date = query
        .end_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    if !start_date.is_empty() && !is_valid_date(start_date) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if !end_date.is_empty() && !is_valid_date(end_date) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let start_date = if start_date.is_empty() {
        conn.query_row("SELECT date('now', '-30 days')", [], |r| r.get::<_, String>(0))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    } else {
        start_date.to_string()
    };
    let end_date = if end_date.is_empty() {
        conn.query_row("SELECT date('now')", [], |r| r.get::<_, String>(0))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    } else {
        end_date.to_string()
    };
    if start_date > end_date {
        return Err(StatusCode::BAD_REQUEST);
    }
    let profile = load_client_profile(&conn, workspace_id, client_id)?;
    let volume_unit: String = conn
        .query_row("SELECT default_weight_unit FROM users WHERE id = ?1", [client_id], |r| r.get(0))
        .unwrap_or_else(|_| "lb".to_string());
    let sessions_logged: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sessions WHERE user_id = ?1 AND archived_at IS NULL
               AND COALESCE(NULLIF(session_date, ''), substr(created_at, 1, 10)) >= ?2
               AND COALESCE(NULLIF(session_date, ''), substr(created_at, 1, 10)) <= ?3",
            (client_id, &start_date, &end_date),
            |r| r.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let finished_sessions: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sessions WHERE user_id = ?1 AND archived_at IS NULL AND finished_at IS NOT NULL
               AND COALESCE(NULLIF(session_date, ''), substr(created_at, 1, 10)) >= ?2
               AND COALESCE(NULLIF(session_date, ''), substr(created_at, 1, 10)) <= ?3",
            (client_id, &start_date, &end_date),
            |r| r.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let reviewed_sessions: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sessions WHERE user_id = ?1 AND archived_at IS NULL AND reviewed_at IS NOT NULL
               AND COALESCE(NULLIF(session_date, ''), substr(created_at, 1, 10)) >= ?2
               AND COALESCE(NULLIF(session_date, ''), substr(created_at, 1, 10)) <= ?3",
            (client_id, &start_date, &end_date),
            |r| r.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let completed_sets: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sets st JOIN blocks b ON b.id = st.block_id JOIN sessions s ON s.id = b.session_id
             WHERE s.user_id = ?1 AND s.archived_at IS NULL AND b.archived_at IS NULL AND st.completed = 1
               AND COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) >= ?2
               AND COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) <= ?3",
            (client_id, &start_date, &end_date),
            |r| r.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut total_volume = 0.0;
    {
        let mut stmt = conn
            .prepare(
                "SELECT st.weight, st.reps, b.weight_unit FROM sets st
                 JOIN blocks b ON b.id = st.block_id JOIN sessions s ON s.id = b.session_id
                 WHERE s.user_id = ?1 AND s.archived_at IS NULL AND b.archived_at IS NULL
                   AND st.completed = 1 AND COALESCE(st.set_type, 'working') != 'warmup'
                   AND st.weight IS NOT NULL AND st.reps IS NOT NULL
                   AND COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) >= ?2
                   AND COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)) <= ?3",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((client_id, &start_date, &end_date), |r| {
                Ok((r.get::<_, f64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        for row in rows.flatten() {
            let w = convert_weight(row.0, &row.2, &volume_unit);
            total_volume += w * row.1 as f64;
        }
        total_volume = round_1(total_volume);
    }
    let mut grade_map = serde_json::Map::new();
    for grade in ["excellent", "good", "needs_improvement"] {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sessions WHERE user_id = ?1 AND archived_at IS NULL AND grade = ?4
                   AND COALESCE(NULLIF(session_date, ''), substr(created_at, 1, 10)) >= ?2
                   AND COALESCE(NULLIF(session_date, ''), substr(created_at, 1, 10)) <= ?3",
                (client_id, &start_date, &end_date, grade),
                |r| r.get(0),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        grade_map.insert(grade.to_string(), serde_json::json!(count));
    }
    let assignments_total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM workout_assignments WHERE client_id = ?1 AND archived_at IS NULL AND (?2 IS NULL OR workspace_id = ?2)",
            (client_id, workspace_id),
            |r| r.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let assignments_completed: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM workout_assignments WHERE client_id = ?1 AND archived_at IS NULL AND completed_at IS NOT NULL AND (?2 IS NULL OR workspace_id = ?2)",
            (client_id, workspace_id),
            |r| r.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut metrics_stmt = conn
        .prepare(
            "SELECT id, recorded_on, weight, weight_unit, body_fat, notes, created_at
             FROM body_metrics WHERE user_id = ?1 ORDER BY recorded_on DESC, id DESC LIMIT 5",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let recent_metrics = metrics_stmt
        .query_map([client_id], |row| {
            Ok(BodyMetricResponse {
                id: row.get(0)?,
                recorded_on: row.get(1)?,
                weight: row.get(2)?,
                weight_unit: row.get(3)?,
                body_fat: row.get(4)?,
                notes: row.get(5)?,
                created_at: row.get(6)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(ClientReportResponse {
        client_name: profile.name,
        client_email: profile.email,
        start_date,
        end_date,
        goals: profile.goals,
        sessions_logged,
        finished_sessions,
        reviewed_sessions,
        completed_sets,
        total_volume,
        volume_unit,
        grades: serde_json::Value::Object(grade_map),
        assignments_completed,
        assignments_total,
        recent_metrics,
    }))
}

#[derive(Serialize)]
struct BillingSubscriptionRow {
    id: i64,
    plan_id: i64,
    plan_name: String,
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
    stripe_customer_id: Option<String>,
    stripe_subscription_id: Option<String>,
    stripe_checkout_session_id: Option<String>,
    cancel_at_period_end: bool,
    current_period_end: Option<String>,
    billing_method: String,
    currency: String,
    billing_period_start: Option<String>,
    billing_period_end: Option<String>,
    next_invoice_date: Option<String>,
}

#[derive(Serialize)]
struct BillingPaymentRow {
    id: i64,
    subscription_id: Option<i64>,
    invoice_id: Option<i64>,
    amount_cents: i64,
    currency: String,
    method: String,
    note: Option<String>,
    paid_at: String,
    created_at: String,
}

#[derive(Serialize)]
struct BillingInvoiceRow {
    id: i64,
    subscription_id: Option<i64>,
    stripe_invoice_id: String,
    amount_cents: i64,
    currency: String,
    status: String,
    hosted_invoice_url: Option<String>,
    pdf_url: Option<String>,
    period_start: Option<String>,
    period_end: Option<String>,
    paid_at: Option<String>,
    created_at: String,
    kind: String,
    invoice_number: Option<String>,
    due_date: Option<String>,
    description: Option<String>,
    notes: Option<String>,
    amount_paid_cents: i64,
    subtotal_cents: i64,
    discount_cents: i64,
    tax_rate_percent: f64,
    tax_label: Option<String>,
    tax_number: Option<String>,
    tax_inclusive: bool,
    tax_cents: i64,
}

#[derive(Serialize, Clone)]
struct InvoiceLineItemRow {
    id: i64,
    description: String,
    quantity: f64,
    unit_amount_cents: i64,
    amount_cents: i64,
    kind: String,
}

#[derive(Serialize)]
struct ClientBillingResponse {
    subscriptions: Vec<BillingSubscriptionRow>,
    invoices: Vec<BillingInvoiceRow>,
    payments: Vec<BillingPaymentRow>,
}

async fn client_billing(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
) -> Result<Json<ClientBillingResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let _ = roll_due_subscription_invoices(&conn);
    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.plan_id, p.name, s.trainer_id, s.client_id, s.sessions_per_week,
                    s.base_price_cents, s.discount_percent, s.discount_cents, s.final_price_cents,
                    s.billing_interval, s.status, s.started_at, s.ends_at,
                    (SELECT COUNT(*) FROM sessions w
                      WHERE w.subscription_id = s.id AND w.archived_at IS NULL
                        AND strftime('%Y-%W', w.created_at) = strftime('%Y-%W', 'now')),
                    s.stripe_customer_id, s.stripe_subscription_id, s.stripe_checkout_session_id,
                    s.cancel_at_period_end, s.current_period_end, s.billing_method, s.currency,
                    s.billing_period_start, s.billing_period_end, s.next_invoice_date
             FROM subscriptions s JOIN trainer_plans p ON p.id = s.plan_id
             WHERE s.client_id = ?1 AND s.trainer_id = ?2
             ORDER BY s.id DESC",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let subscriptions = stmt
        .query_map((client_id, authed.id), |row| {
            let sessions_per_week: i64 = row.get(5)?;
            let used: i64 = row.get(14)?;
            Ok(BillingSubscriptionRow {
                id: row.get(0)?,
                plan_id: row.get(1)?,
                plan_name: row.get(2)?,
                trainer_id: row.get(3)?,
                client_id: row.get(4)?,
                sessions_per_week,
                base_price_cents: row.get(6)?,
                discount_percent: row.get(7)?,
                discount_cents: row.get(8)?,
                final_price_cents: row.get(9)?,
                billing_interval: row.get(10)?,
                status: row.get(11)?,
                started_at: row.get(12)?,
                ends_at: row.get(13)?,
                sessions_used_this_week: used,
                sessions_remaining_this_week: (sessions_per_week - used).max(0),
                stripe_customer_id: row.get(15)?,
                stripe_subscription_id: row.get(16)?,
                stripe_checkout_session_id: row.get(17)?,
                cancel_at_period_end: row.get::<_, i64>(18)? != 0,
                current_period_end: row.get(19)?,
                billing_method: row.get(20)?,
                currency: row.get(21)?,
                billing_period_start: row.get(22)?,
                billing_period_end: row.get(23)?,
                next_invoice_date: row.get(24)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let invoices: Vec<BillingInvoiceRow> = {
        let mut stmt = conn
            .prepare(
                "SELECT id, subscription_id, stripe_invoice_id, amount_cents, currency, status,
                        hosted_invoice_url, pdf_url, period_start, period_end, paid_at, created_at,
                        kind, invoice_number, due_date, description, notes, amount_paid_cents,
                        subtotal_cents, discount_cents, tax_rate_percent, tax_label, tax_number,
                        tax_inclusive, tax_cents
                 FROM billing_invoices WHERE client_id = ?1 AND trainer_id = ?2
                 ORDER BY id DESC LIMIT 100",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((client_id, authed.id), |row| {
                Ok(BillingInvoiceRow {
                    id: row.get(0)?,
                    subscription_id: row.get(1)?,
                    stripe_invoice_id: row.get(2)?,
                    amount_cents: row.get(3)?,
                    currency: row.get(4)?,
                    status: row.get(5)?,
                    hosted_invoice_url: row.get(6)?,
                    pdf_url: row.get(7)?,
                    period_start: row.get(8)?,
                    period_end: row.get(9)?,
                    paid_at: row.get(10)?,
                    created_at: row.get(11)?,
                    kind: row.get(12)?,
                    invoice_number: row.get(13)?,
                    due_date: row.get(14)?,
                    description: row.get(15)?,
                    notes: row.get(16)?,
                    amount_paid_cents: row.get(17)?,
                    subtotal_cents: row.get(18)?,
                    discount_cents: row.get(19)?,
                    tax_rate_percent: row.get(20)?,
                    tax_label: row.get(21)?,
                    tax_number: row.get(22)?,
                    tax_inclusive: row.get::<_, i64>(23)? != 0,
                    tax_cents: row.get(24)?,
                })
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let payments: Vec<BillingPaymentRow> = {
        let mut stmt = conn
            .prepare(
                "SELECT id, subscription_id, invoice_id, amount_cents, currency, method, note, paid_at, created_at
                 FROM billing_payments WHERE client_id = ?1 AND trainer_id = ?2
                 ORDER BY id DESC LIMIT 100",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((client_id, authed.id), |row| {
                Ok(BillingPaymentRow {
                    id: row.get(0)?,
                    subscription_id: row.get(1)?,
                    invoice_id: row.get(2)?,
                    amount_cents: row.get(3)?,
                    currency: row.get(4)?,
                    method: row.get(5)?,
                    note: row.get(6)?,
                    paid_at: row.get(7)?,
                    created_at: row.get(8)?,
                })
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    Ok(Json(ClientBillingResponse {
        subscriptions,
        invoices,
        payments,
    }))
}

#[derive(Serialize)]
struct TrainerBillingInvoiceRow {
    id: i64,
    subscription_id: Option<i64>,
    client_id: i64,
    client_name: String,
    plan_name: Option<String>,
    stripe_invoice_id: String,
    amount_cents: i64,
    currency: String,
    status: String,
    hosted_invoice_url: Option<String>,
    pdf_url: Option<String>,
    period_start: Option<String>,
    period_end: Option<String>,
    paid_at: Option<String>,
    created_at: String,
    kind: String,
    invoice_number: Option<String>,
    due_date: Option<String>,
    description: Option<String>,
    notes: Option<String>,
    amount_paid_cents: i64,
    subtotal_cents: i64,
    discount_cents: i64,
    tax_rate_percent: f64,
    tax_label: Option<String>,
    tax_number: Option<String>,
    tax_inclusive: bool,
    tax_cents: i64,
}

#[derive(Serialize)]
struct TrainerBillingPaymentRow {
    id: i64,
    subscription_id: Option<i64>,
    invoice_id: Option<i64>,
    client_id: i64,
    client_name: String,
    amount_cents: i64,
    currency: String,
    method: String,
    note: Option<String>,
    paid_at: String,
    created_at: String,
}

#[derive(Serialize)]
struct TrainerBillingResponse {
    subscriptions: Vec<SubscriptionResponse>,
    invoices: Vec<TrainerBillingInvoiceRow>,
    payments: Vec<TrainerBillingPaymentRow>,
}

fn load_my_billing_rows(
    conn: &rusqlite::Connection,
    client_id: i64,
) -> Result<ClientBillingResponse, StatusCode> {
    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.plan_id, p.name, s.trainer_id, s.client_id, s.sessions_per_week,
                    s.base_price_cents, s.discount_percent, s.discount_cents, s.final_price_cents,
                    s.billing_interval, s.status, s.started_at, s.ends_at,
                    (SELECT COUNT(*) FROM sessions w
                      WHERE w.subscription_id = s.id AND w.archived_at IS NULL
                        AND strftime('%Y-%W', w.created_at) = strftime('%Y-%W', 'now')),
                    s.stripe_customer_id, s.stripe_subscription_id, s.stripe_checkout_session_id,
                    s.cancel_at_period_end, s.current_period_end, s.billing_method, s.currency,
                    s.billing_period_start, s.billing_period_end, s.next_invoice_date
             FROM subscriptions s JOIN trainer_plans p ON p.id = s.plan_id
             WHERE s.client_id = ?1
             ORDER BY s.id DESC",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let subscriptions = stmt
        .query_map([client_id], |row| {
            let sessions_per_week: i64 = row.get(5)?;
            let used: i64 = row.get(14)?;
            Ok(BillingSubscriptionRow {
                id: row.get(0)?,
                plan_id: row.get(1)?,
                plan_name: row.get(2)?,
                trainer_id: row.get(3)?,
                client_id: row.get(4)?,
                sessions_per_week,
                base_price_cents: row.get(6)?,
                discount_percent: row.get(7)?,
                discount_cents: row.get(8)?,
                final_price_cents: row.get(9)?,
                billing_interval: row.get(10)?,
                status: row.get(11)?,
                started_at: row.get(12)?,
                ends_at: row.get(13)?,
                sessions_used_this_week: used,
                sessions_remaining_this_week: (sessions_per_week - used).max(0),
                stripe_customer_id: row.get(15)?,
                stripe_subscription_id: row.get(16)?,
                stripe_checkout_session_id: row.get(17)?,
                cancel_at_period_end: row.get::<_, i64>(18)? != 0,
                current_period_end: row.get(19)?,
                billing_method: row.get(20)?,
                currency: row.get(21)?,
                billing_period_start: row.get(22)?,
                billing_period_end: row.get(23)?,
                next_invoice_date: row.get(24)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let invoices: Vec<BillingInvoiceRow> = {
        let mut stmt = conn
            .prepare(
                "SELECT id, subscription_id, stripe_invoice_id, amount_cents, currency, status,
                        hosted_invoice_url, pdf_url, period_start, period_end, paid_at, created_at,
                        kind, invoice_number, due_date, description, notes, amount_paid_cents,
                        subtotal_cents, discount_cents, tax_rate_percent, tax_label, tax_number,
                        tax_inclusive, tax_cents
                 FROM billing_invoices WHERE client_id = ?1
                 ORDER BY id DESC LIMIT 100",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([client_id], |row| {
                Ok(BillingInvoiceRow {
                    id: row.get(0)?,
                    subscription_id: row.get(1)?,
                    stripe_invoice_id: row.get(2)?,
                    amount_cents: row.get(3)?,
                    currency: row.get(4)?,
                    status: row.get(5)?,
                    hosted_invoice_url: row.get(6)?,
                    pdf_url: row.get(7)?,
                    period_start: row.get(8)?,
                    period_end: row.get(9)?,
                    paid_at: row.get(10)?,
                    created_at: row.get(11)?,
                    kind: row.get(12)?,
                    invoice_number: row.get(13)?,
                    due_date: row.get(14)?,
                    description: row.get(15)?,
                    notes: row.get(16)?,
                    amount_paid_cents: row.get(17)?,
                    subtotal_cents: row.get(18)?,
                    discount_cents: row.get(19)?,
                    tax_rate_percent: row.get(20)?,
                    tax_label: row.get(21)?,
                    tax_number: row.get(22)?,
                    tax_inclusive: row.get::<_, i64>(23)? != 0,
                    tax_cents: row.get(24)?,
                })
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let payments: Vec<BillingPaymentRow> = {
        let mut stmt = conn
            .prepare(
                "SELECT id, subscription_id, invoice_id, amount_cents, currency, method, note, paid_at, created_at
                 FROM billing_payments WHERE client_id = ?1 ORDER BY id DESC LIMIT 100",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([client_id], |row| {
                Ok(BillingPaymentRow {
                    id: row.get(0)?,
                    subscription_id: row.get(1)?,
                    invoice_id: row.get(2)?,
                    amount_cents: row.get(3)?,
                    currency: row.get(4)?,
                    method: row.get(5)?,
                    note: row.get(6)?,
                    paid_at: row.get(7)?,
                    created_at: row.get(8)?,
                })
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    Ok(ClientBillingResponse {
        subscriptions,
        invoices,
        payments,
    })
}

async fn my_billing(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ClientBillingResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let _ = roll_due_subscription_invoices(&conn);
    let billing = load_my_billing_rows(&conn, authed.id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    Ok(Json(billing))
}

async fn trainer_billing(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<TrainerBillingResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    if !user_is_coach(&conn, authed.id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
    {
        return Err(api_error(StatusCode::FORBIDDEN, "Not a trainer account"));
    }
    let _ = roll_due_subscription_invoices(&conn);
    let mut stmt = conn
        .prepare(&format!(
            "{SUBSCRIPTION_SELECT} WHERE s.trainer_id = ?1 ORDER BY s.id DESC"
        ))
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let subscriptions = stmt
        .query_map([authed.id], subscription_from_row)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let mut stmt = conn
        .prepare(
            "SELECT i.id, i.subscription_id, i.client_id, COALESCE(u.name, 'Client'),
                    p.name, i.stripe_invoice_id, i.amount_cents, i.currency, i.status,
                    i.hosted_invoice_url, i.pdf_url, i.period_start, i.period_end, i.paid_at, i.created_at,
                    i.kind, i.invoice_number, i.due_date, i.description, i.notes, i.amount_paid_cents,
                    i.subtotal_cents, i.discount_cents, i.tax_rate_percent, i.tax_label, i.tax_number,
                    i.tax_inclusive, i.tax_cents
             FROM billing_invoices i
             LEFT JOIN users u ON u.id = i.client_id
             LEFT JOIN subscriptions s ON s.id = i.subscription_id
             LEFT JOIN trainer_plans p ON p.id = s.plan_id
             WHERE i.trainer_id = ?1
             ORDER BY i.id DESC LIMIT 200",
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let invoices = stmt
        .query_map([authed.id], |row| {
            Ok(TrainerBillingInvoiceRow {
                id: row.get(0)?,
                subscription_id: row.get(1)?,
                client_id: row.get(2)?,
                client_name: row.get(3)?,
                plan_name: row.get(4)?,
                stripe_invoice_id: row.get(5)?,
                amount_cents: row.get(6)?,
                currency: row.get(7)?,
                status: row.get(8)?,
                hosted_invoice_url: row.get(9)?,
                pdf_url: row.get(10)?,
                period_start: row.get(11)?,
                period_end: row.get(12)?,
                paid_at: row.get(13)?,
                created_at: row.get(14)?,
                kind: row.get(15)?,
                invoice_number: row.get(16)?,
                due_date: row.get(17)?,
                description: row.get(18)?,
                notes: row.get(19)?,
                amount_paid_cents: row.get(20)?,
                subtotal_cents: row.get(21)?,
                discount_cents: row.get(22)?,
                tax_rate_percent: row.get(23)?,
                tax_label: row.get(24)?,
                tax_number: row.get(25)?,
                tax_inclusive: row.get::<_, i64>(26)? != 0,
                tax_cents: row.get(27)?,
            })
        })
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let mut stmt = conn
        .prepare(
            "SELECT p.id, p.subscription_id, p.invoice_id, p.client_id, COALESCE(u.name, 'Client'),
                    p.amount_cents, p.currency, p.method, p.note, p.paid_at, p.created_at
             FROM billing_payments p LEFT JOIN users u ON u.id = p.client_id
             WHERE p.trainer_id = ?1 ORDER BY p.id DESC LIMIT 200",
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let payments = stmt
        .query_map([authed.id], |row| {
            Ok(TrainerBillingPaymentRow {
                id: row.get(0)?,
                subscription_id: row.get(1)?,
                invoice_id: row.get(2)?,
                client_id: row.get(3)?,
                client_name: row.get(4)?,
                amount_cents: row.get(5)?,
                currency: row.get(6)?,
                method: row.get(7)?,
                note: row.get(8)?,
                paid_at: row.get(9)?,
                created_at: row.get(10)?,
            })
        })
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    Ok(Json(TrainerBillingResponse {
        subscriptions,
        invoices,
        payments,
    }))
}

#[derive(Deserialize)]
struct InvoiceListQuery {
    status: Option<String>,
    kind: Option<String>,
    client_id: Option<i64>,
    from: Option<String>,
    to: Option<String>,
    q: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

#[derive(Serialize)]
struct InvoiceListResponse<T> {
    items: Vec<T>,
    total: i64,
    page: i64,
    limit: i64,
}

#[derive(Serialize)]
struct InvoiceDetailResponse {
    id: i64,
    invoice_number: Option<String>,
    kind: String,
    status: String,
    description: Option<String>,
    notes: Option<String>,
    due_date: Option<String>,
    period_start: Option<String>,
    period_end: Option<String>,
    created_at: String,
    paid_at: Option<String>,
    amount_cents: i64,
    amount_paid_cents: i64,
    currency: String,
    trainer_id: i64,
    trainer_name: String,
    trainer_email: String,
    trainer_phone: String,
    trainer_address: String,
    client_id: i64,
    client_name: String,
    client_email: String,
    client_phone: String,
    client_address: String,
    plan_name: Option<String>,
    subscription_id: Option<i64>,
    subtotal_cents: i64,
    discount_cents: i64,
    tax_rate_percent: f64,
    tax_label: Option<String>,
    tax_number: Option<String>,
    tax_inclusive: bool,
    tax_cents: i64,
    line_items: Vec<InvoiceLineItemRow>,
    payments: Vec<BillingPaymentRow>,
}

fn invoice_status_clause(status: Option<&str>) -> Option<&'static str> {
    match status.unwrap_or("open") {
        "open" => Some("status IN ('unpaid', 'partial', 'overdue', 'open')"),
        "history" => Some("status IN ('paid', 'void')"),
        "all" => None,
        _ => Some("status IN ('unpaid', 'partial', 'overdue', 'open')"),
    }
}

async fn my_invoices_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<InvoiceListQuery>,
) -> Result<Json<InvoiceListResponse<BillingInvoiceRow>>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let _ = roll_due_subscription_invoices(&conn);
    let page = query.page.unwrap_or(1).max(1);
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = (page - 1) * limit;
    let mut where_parts: Vec<String> = vec!["i.client_id = ?".to_string()];
    if let Some(clause) = invoice_status_clause(query.status.as_deref()) {
        where_parts.push(clause.to_string());
    }
    let kind_filter = query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty() && *k != "all")
        .map(str::to_string);
    let where_sql = format!("WHERE {}", where_parts.join(" AND "));
    let total: i64 = conn
        .query_row(
            &format!("SELECT COUNT(*) FROM billing_invoices i {where_sql}"),
            [authed.id],
            |r| r.get(0),
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT i.id, i.subscription_id, i.stripe_invoice_id, i.amount_cents, i.currency, i.status,
                    i.hosted_invoice_url, i.pdf_url, i.period_start, i.period_end, i.paid_at, i.created_at,
                    i.kind, i.invoice_number, i.due_date, i.description, i.notes, i.amount_paid_cents,
                    i.subtotal_cents, i.discount_cents, i.tax_rate_percent, i.tax_label, i.tax_number,
                    i.tax_inclusive, i.tax_cents
             FROM billing_invoices i {where_sql}
               AND (?2 IS NULL OR i.kind = ?2)
             ORDER BY i.created_at DESC, i.id DESC LIMIT ?3 OFFSET ?4"
        ))
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let items = stmt
        .query_map(rusqlite::params![authed.id, kind_filter, limit, offset], |row| {
            Ok(BillingInvoiceRow {
                id: row.get(0)?,
                subscription_id: row.get(1)?,
                stripe_invoice_id: row.get(2)?,
                amount_cents: row.get(3)?,
                currency: row.get(4)?,
                status: row.get(5)?,
                hosted_invoice_url: row.get(6)?,
                pdf_url: row.get(7)?,
                period_start: row.get(8)?,
                period_end: row.get(9)?,
                paid_at: row.get(10)?,
                created_at: row.get(11)?,
                kind: row.get(12)?,
                invoice_number: row.get(13)?,
                due_date: row.get(14)?,
                description: row.get(15)?,
                notes: row.get(16)?,
                amount_paid_cents: row.get(17)?,
                subtotal_cents: row.get(18)?,
                discount_cents: row.get(19)?,
                tax_rate_percent: row.get(20)?,
                tax_label: row.get(21)?,
                tax_number: row.get(22)?,
                tax_inclusive: row.get::<_, i64>(23)? != 0,
                tax_cents: row.get(24)?,
            })
        })
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    Ok(Json(InvoiceListResponse { items, total, page, limit }))
}

async fn trainer_invoices_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<InvoiceListQuery>,
) -> Result<Json<InvoiceListResponse<TrainerBillingInvoiceRow>>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    if !user_is_coach(&conn, authed.id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
    {
        return Err(api_error(StatusCode::FORBIDDEN, "Not a trainer account"));
    }
    let _ = roll_due_subscription_invoices(&conn);
    let page = query.page.unwrap_or(1).max(1);
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = (page - 1) * limit;
    let mut where_parts: Vec<String> = vec!["i.trainer_id = ?1".to_string()];
    if let Some(clause) = invoice_status_clause(query.status.as_deref()) {
        where_parts.push(clause.replacen("status", "i.status", 1));
    }
    let kind_filter = query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty() && *k != "all")
        .map(str::to_string);
    let from = query
        .from
        .as_deref()
        .map(str::trim)
        .filter(|s| is_valid_date(s))
        .map(str::to_string);
    let to = query
        .to
        .as_deref()
        .map(str::trim)
        .filter(|s| is_valid_date(s))
        .map(str::to_string);
    let q_text = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_lowercase()));
    let where_sql = format!(
        "WHERE {} AND (?2 IS NULL OR i.kind = ?2) AND (?3 IS NULL OR substr(i.created_at, 1, 10) >= ?3)
           AND (?4 IS NULL OR substr(i.created_at, 1, 10) <= ?4) AND (?5 IS NULL OR ?6 IS NULL)
           AND (?5 IS NULL OR ?5 = '')",
        where_parts.join(" AND ")
    );
    // Simpler dynamic approach for q with separate params: build query inline with optional client/q handled via SQL.
    let _ = where_sql;
    let base_where = where_parts.join(" AND ");
    let total: i64 = conn
        .query_row(
            &format!(
                "SELECT COUNT(*) FROM billing_invoices i LEFT JOIN users u ON u.id = i.client_id
                 WHERE {base_where}
                   AND (?2 IS NULL OR i.kind = ?2)
                   AND (?3 IS NULL OR substr(i.created_at, 1, 10) >= ?3)
                   AND (?4 IS NULL OR substr(i.created_at, 1, 10) <= ?4)
                   AND (?5 IS NULL OR u.name LIKE ?5 OR i.invoice_number LIKE ?5 OR i.description LIKE ?5)
                   AND (?6 IS NULL OR i.client_id = ?6)"
            ),
            rusqlite::params![authed.id, kind_filter, from, to, q_text, query.client_id],
            |r| r.get(0),
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT i.id, i.subscription_id, i.client_id, COALESCE(u.name, 'Client'),
                    p.name, i.stripe_invoice_id, i.amount_cents, i.currency, i.status,
                    i.hosted_invoice_url, i.pdf_url, i.period_start, i.period_end, i.paid_at, i.created_at,
                    i.kind, i.invoice_number, i.due_date, i.description, i.notes, i.amount_paid_cents,
                    i.subtotal_cents, i.discount_cents, i.tax_rate_percent, i.tax_label, i.tax_number,
                    i.tax_inclusive, i.tax_cents
             FROM billing_invoices i
             LEFT JOIN users u ON u.id = i.client_id
             LEFT JOIN subscriptions s ON s.id = i.subscription_id
             LEFT JOIN trainer_plans p ON p.id = s.plan_id
             WHERE {base_where}
               AND (?2 IS NULL OR i.kind = ?2)
               AND (?3 IS NULL OR substr(i.created_at, 1, 10) >= ?3)
               AND (?4 IS NULL OR substr(i.created_at, 1, 10) <= ?4)
               AND (?5 IS NULL OR u.name LIKE ?5 OR i.invoice_number LIKE ?5 OR i.description LIKE ?5)
               AND (?6 IS NULL OR i.client_id = ?6)
             ORDER BY i.created_at DESC, i.id DESC LIMIT ?7 OFFSET ?8"
        ))
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let items = stmt
        .query_map(
            rusqlite::params![authed.id, kind_filter, from, to, q_text, query.client_id, limit, offset],
            |row| {
                Ok(TrainerBillingInvoiceRow {
                    id: row.get(0)?,
                    subscription_id: row.get(1)?,
                    client_id: row.get(2)?,
                    client_name: row.get(3)?,
                    plan_name: row.get(4)?,
                    stripe_invoice_id: row.get(5)?,
                    amount_cents: row.get(6)?,
                    currency: row.get(7)?,
                    status: row.get(8)?,
                    hosted_invoice_url: row.get(9)?,
                    pdf_url: row.get(10)?,
                    period_start: row.get(11)?,
                    period_end: row.get(12)?,
                    paid_at: row.get(13)?,
                    created_at: row.get(14)?,
                    kind: row.get(15)?,
                    invoice_number: row.get(16)?,
                    due_date: row.get(17)?,
                    description: row.get(18)?,
                    notes: row.get(19)?,
                    amount_paid_cents: row.get(20)?,
                    subtotal_cents: row.get(21)?,
                    discount_cents: row.get(22)?,
                    tax_rate_percent: row.get(23)?,
                    tax_label: row.get(24)?,
                    tax_number: row.get(25)?,
                    tax_inclusive: row.get::<_, i64>(26)? != 0,
                    tax_cents: row.get(27)?,
                })
            },
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    Ok(Json(InvoiceListResponse { items, total, page, limit }))
}

fn load_invoice_detail(
    conn: &rusqlite::Connection,
    invoice_id: i64,
    authed_id: i64,
) -> Result<InvoiceDetailResponse, ApiError> {
    let detail: Option<(i64, Option<String>, String, String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, String, Option<String>, i64, i64, String, i64, String, String, String, String, i64, String, String, String, String, Option<String>, Option<i64>, i64, i64, f64, Option<String>, Option<String>, i64, i64)> = conn
        .query_row(
            "SELECT i.id, i.invoice_number, i.kind, i.status, i.description, i.notes, i.due_date,
                    i.period_start, i.period_end, i.created_at, i.paid_at, i.amount_cents, i.amount_paid_cents,
                    i.currency, i.trainer_id, COALESCE(NULLIF(i.seller_name, ''), t.name, 'Trainer'),
                    COALESCE(NULLIF(i.seller_email, ''), t.email, ''),
                    COALESCE(NULLIF(i.seller_phone, ''), COALESCE(t.phone, ''), ''),
                    COALESCE(i.seller_address, ''),
                    i.client_id, COALESCE(c.name, 'Client'),
                    COALESCE(c.email, ''), COALESCE(cp.address, ''), COALESCE(c.phone, ''),
                    p.name, i.subscription_id,
                    i.subtotal_cents, i.discount_cents, i.tax_rate_percent, i.tax_label, i.tax_number,
                    i.tax_inclusive, i.tax_cents
             FROM billing_invoices i
             LEFT JOIN users t ON t.id = i.trainer_id
             LEFT JOIN users c ON c.id = i.client_id
             LEFT JOIN client_profiles cp ON cp.user_id = i.client_id
             LEFT JOIN subscriptions s ON s.id = i.subscription_id
             LEFT JOIN trainer_plans p ON p.id = s.plan_id
             WHERE i.id = ?1",
            [invoice_id],
            |r| {
                Ok((
                    r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?,
                    r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?,
                    r.get(14)?, r.get(15)?, r.get(16)?, r.get(17)?, r.get(18)?, r.get(19)?, r.get(20)?,
                    r.get(21)?, r.get(22)?, r.get(23)?, r.get(24)?, r.get(25)?, r.get(26)?, r.get(27)?,
                    r.get(28)?, r.get(29)?, r.get(30)?, r.get(31)?, r.get(32)?,
                ))
            },
        )
        .optional()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let Some((id, invoice_number, kind, status, description, notes, due_date, period_start, period_end, created_at, paid_at, amount_cents, amount_paid_cents, currency, trainer_id, trainer_name, trainer_email, trainer_phone, trainer_address, client_id, client_name, client_email, client_address, client_phone, plan_name, subscription_id, subtotal_cents, discount_cents, tax_rate_percent, tax_label, tax_number, tax_inclusive, tax_cents)) = detail else {
        return Err(api_error(StatusCode::NOT_FOUND, "Invoice not found"));
    };
    if authed_id != trainer_id && authed_id != client_id {
        return Err(api_error(StatusCode::FORBIDDEN, "Not allowed"));
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, description, quantity, unit_amount_cents, amount_cents, kind
             FROM invoice_line_items WHERE invoice_id = ?1 ORDER BY id",
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let line_items = stmt
        .query_map([invoice_id], |row| {
            Ok(InvoiceLineItemRow {
                id: row.get(0)?,
                description: row.get(1)?,
                quantity: row.get(2)?,
                unit_amount_cents: row.get(3)?,
                amount_cents: row.get(4)?,
                kind: row.get(5)?,
            })
        })
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let mut stmt = conn
        .prepare(
            "SELECT id, subscription_id, invoice_id, amount_cents, currency, method, note, paid_at, created_at
             FROM billing_payments WHERE invoice_id = ?1 ORDER BY id",
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let payments = stmt
        .query_map([invoice_id], |row| {
            Ok(BillingPaymentRow {
                id: row.get(0)?,
                subscription_id: row.get(1)?,
                invoice_id: row.get(2)?,
                amount_cents: row.get(3)?,
                currency: row.get(4)?,
                method: row.get(5)?,
                note: row.get(6)?,
                paid_at: row.get(7)?,
                created_at: row.get(8)?,
            })
        })
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    Ok(InvoiceDetailResponse {
        id,
        invoice_number,
        kind,
        status,
        description,
        notes,
        due_date,
        period_start,
        period_end,
        created_at,
        paid_at,
        amount_cents,
        amount_paid_cents,
        currency,
        trainer_id,
        trainer_name,
        trainer_email,
        trainer_phone,
        trainer_address,
        client_id,
        client_name,
        client_email,
        client_phone,
        client_address,
        plan_name,
        subscription_id,
        subtotal_cents,
        discount_cents,
        tax_rate_percent,
        tax_label,
        tax_number,
        tax_inclusive: tax_inclusive != 0,
        tax_cents,
        line_items,
        payments,
    })
}

async fn invoice_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(invoice_id): Path<i64>,
) -> Result<Json<InvoiceDetailResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let _ = roll_due_subscription_invoices(&conn);
    Ok(Json(load_invoice_detail(&conn, invoice_id, authed.id)?))
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

async fn invoice_html(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(invoice_id): Path<i64>,
) -> Result<Html<String>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let detail = load_invoice_detail(&conn, invoice_id, authed.id)?;
    let paid = detail.amount_paid_cents;
    let balance = (detail.amount_cents - paid).max(0);
    let number = detail
        .invoice_number
        .clone()
        .unwrap_or_else(|| format!("INV-{:04}", detail.id));
    let money = |cents: i64| format!("{} {:.2}", detail.currency.to_uppercase(), cents as f64 / 100.0);
    let format_rate = |rate: f64| {
        if (rate - rate.round()).abs() < 0.0001 {
            format!("{}", rate.round() as i64)
        } else {
            format!("{}", rate)
        }
    };
    let multiline = |value: &str| {
        html_escape(value)
            .replace("\r\n", "\n")
            .replace('\n', "<br/>")
    };
    let tax_configured = detail.tax_cents != 0
        || detail.tax_rate_percent > 0.0
        || detail
            .tax_label
            .as_deref()
            .map(|l| !l.trim().is_empty())
            .unwrap_or(false);
    let tax_label = detail
        .tax_label
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .unwrap_or("Tax");
    let rate_text = format_rate(detail.tax_rate_percent);

    let line_items = if detail.line_items.is_empty() {
        vec![InvoiceLineItemRow {
            id: 0,
            description: detail
                .description
                .clone()
                .or_else(|| detail.plan_name.clone())
                .unwrap_or_else(|| "Coaching".to_string()),
            quantity: 1.0,
            unit_amount_cents: detail.subtotal_cents,
            amount_cents: detail.subtotal_cents,
            kind: "ad_hoc".to_string(),
        }]
    } else {
        detail.line_items.clone()
    };
    let item_rows = line_items
        .iter()
        .map(|li| {
            let qty = if (li.quantity - li.quantity.round()).abs() < 0.0001 {
                format!("{}", li.quantity.round() as i64)
            } else {
                format!("{:.2}", li.quantity)
            };
            let line_tax = if detail.tax_rate_percent > 0.0 && li.kind != "discount" && li.amount_cents > 0 {
                format!("{rate_text}%")
            } else {
                "—".to_string()
            };
            format!(
                "<tr><td>{}</td><td class='num'>{}</td><td class='num'>{}</td><td class='num'>{}</td><td class='num'>{}</td></tr>",
                html_escape(&li.description),
                html_escape(&qty),
                html_escape(&money(li.unit_amount_cents)),
                html_escape(&line_tax),
                html_escape(&money(li.amount_cents))
            )
        })
        .collect::<Vec<_>>()
        .join("");
    let payment_rows = detail
        .payments
        .iter()
        .map(|p| {
            format!(
                "<tr><td>{}</td><td>{}</td><td class='num'>{}</td><td>{}</td></tr>",
                html_escape(&format_datetime_display(&p.paid_at)),
                html_escape(&p.method),
                html_escape(&money(p.amount_cents)),
                html_escape(p.note.as_deref().unwrap_or(""))
            )
        })
        .collect::<Vec<_>>()
        .join("");
    let tax_line = if tax_configured {
        format!(
            "<tr><td>{} ({}%, {})</td><td class='num'>{}</td></tr>",
            html_escape(tax_label),
            html_escape(&rate_text),
            if detail.tax_inclusive { "included" } else { "added" },
            html_escape(&money(detail.tax_cents))
        )
    } else {
        String::new()
    };
    let discount_line = if detail.discount_cents != 0 {
        format!(
            "<tr><td>Discount</td><td class='num'>-{}</td></tr>",
            html_escape(&money(detail.discount_cents))
        )
    } else {
        String::new()
    };
    let paid_line = if paid > 0 {
        format!(
            "<tr><td>Amount paid</td><td class='num'>{}</td></tr>",
            html_escape(&money(paid))
        )
    } else {
        String::new()
    };
    let seller_contact = [
        detail.trainer_email.clone(),
        detail.trainer_phone.clone(),
    ]
    .into_iter()
    .filter(|s| !s.trim().is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let seller_lines = [
        (!detail.trainer_address.trim().is_empty())
            .then(|| format!("<div class='small'>{}</div>", multiline(detail.trainer_address.trim()))),
        (!seller_contact.is_empty())
            .then(|| format!("<div class='small'>{}</div>", html_escape(&seller_contact))),
        detail
            .tax_number
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| format!("<div class='small muted'>Tax no. {}</div>", html_escape(t))),
    ]
    .into_iter()
    .flatten()
    .collect::<String>();
    let client_contact = [
        (!detail.client_email.trim().is_empty()).then(|| html_escape(detail.client_email.trim())),
        (!detail.client_phone.trim().is_empty()).then(|| html_escape(detail.client_phone.trim())),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let client_lines = [
        (!client_contact.is_empty()).then(|| format!("<div class='small'>{client_contact}</div>")),
        (!detail.client_address.trim().is_empty())
            .then(|| format!("<div class='small'>{}</div>", multiline(detail.client_address.trim()))),
    ]
    .into_iter()
    .flatten()
    .collect::<String>();
    let status_class = detail.status.to_lowercase().replace(' ', "-");
    let period_line = match (&detail.period_start, &detail.period_end) {
        (Some(start), Some(end)) => format!(
            "<div class='meta-row'><span>Service period</span><span>{} – {}</span></div>",
            html_escape(start),
            html_escape(end)
        ),
        (Some(start), None) => format!(
            "<div class='meta-row'><span>Service period</span><span>from {}</span></div>",
            html_escape(start)
        ),
        _ => String::new(),
    };
    let notes_section = detail
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| {
            format!(
                "<div class='notes'><div class='label'>Notes</div><div>{}</div></div>",
                multiline(n)
            )
        })
        .unwrap_or_default();
    let payments_section = if payment_rows.is_empty() {
        String::new()
    } else {
        format!(
            "<div class='payments'><div class='label'>Payments applied</div><table class='items'><thead><tr><th>Date</th><th>Method</th><th class='num'>Amount</th><th>Note</th></tr></thead><tbody>{payment_rows}</tbody></table></div>"
        )
    };
    let description_line = detail
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(|d| format!("<div class='desc'>{}</div>", multiline(d)))
        .unwrap_or_default();

    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>Invoice {number}</title>
<style>
  * {{ box-sizing: border-box; }}
  body {{ font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif; color: #0f172a; background: #f1f5f9; margin: 0; padding: 24px; }}
  .sheet {{ max-width: 820px; margin: 0 auto; background: #fff; padding: 40px 44px; border-radius: 8px; box-shadow: 0 1px 3px rgba(15, 23, 42, 0.12); }}
  .top {{ display: flex; justify-content: space-between; gap: 24px; align-items: flex-start; padding-bottom: 24px; border-bottom: 2px solid #0f172a; }}
  .seller-name {{ font-size: 20px; font-weight: 700; margin-bottom: 4px; }}
  .doc-title {{ text-align: right; }}
  .doc-title h1 {{ margin: 0; font-size: 32px; letter-spacing: 0.08em; text-transform: uppercase; color: #0f172a; }}
  .badge {{ display: inline-block; margin-top: 8px; padding: 3px 10px; border-radius: 999px; font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.06em; border: 1px solid #cbd5e1; color: #334155; }}
  .badge.paid {{ background: #dcfce7; border-color: #86efac; color: #166534; }}
  .badge.overdue {{ background: #fee2e2; border-color: #fca5a5; color: #991b1b; }}
  .badge.partial {{ background: #fef3c7; border-color: #fcd34d; color: #92400e; }}
  .parties {{ display: flex; justify-content: space-between; gap: 32px; margin-top: 24px; flex-wrap: wrap; }}
  .party {{ min-width: 220px; }}
  .party.meta {{ margin-left: auto; min-width: 260px; }}
  .label {{ font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.08em; color: #64748b; margin-bottom: 6px; }}
  .party-name {{ font-size: 16px; font-weight: 700; margin-bottom: 2px; }}
  .small {{ font-size: 13px; color: #334155; line-height: 1.45; }}
  .muted {{ color: #64748b; }}
  .meta-row {{ display: flex; justify-content: space-between; gap: 16px; font-size: 13px; padding: 4px 0; border-bottom: 1px solid #e2e8f0; }}
  .meta-row span:first-child {{ color: #64748b; }}
  .meta-row span:last-child {{ font-weight: 600; text-align: right; }}
  .desc {{ margin-top: 20px; font-size: 13px; color: #334155; }}
  table.items {{ width: 100%; border-collapse: collapse; margin-top: 20px; font-size: 13px; }}
  table.items th {{ background: #f8fafc; border-bottom: 2px solid #0f172a; padding: 9px 8px; text-align: left; font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; color: #475569; }}
  table.items td {{ border-bottom: 1px solid #e2e8f0; padding: 9px 8px; vertical-align: top; }}
  table.items .num {{ text-align: right; white-space: nowrap; }}
  .summary-wrap {{ display: flex; justify-content: flex-end; margin-top: 16px; }}
  .summary {{ width: 320px; max-width: 100%; font-size: 13px; }}
  .summary tr td {{ padding: 6px 4px; }}
  .summary tr td:last-child {{ text-align: right; white-space: nowrap; }}
  .summary .total td {{ border-top: 2px solid #0f172a; font-weight: 700; font-size: 15px; padding-top: 10px; }}
  .summary .balance td {{ border-top: 1px solid #cbd5e1; font-weight: 700; color: #1d4ed8; }}
  .notes, .payments {{ margin-top: 28px; font-size: 13px; color: #334155; }}
  .footer {{ margin-top: 36px; padding-top: 16px; border-top: 1px solid #e2e8f0; font-size: 12px; color: #64748b; text-align: center; }}
  @page {{ size: auto; margin: 14mm; }}
  @media print {{
    body {{ background: #fff; padding: 0; }}
    .sheet {{ box-shadow: none; max-width: none; padding: 0; border-radius: 0; }}
  }}
</style>
</head>
<body>
<div class="sheet">
  <div class="top">
    <div>
      <div class="seller-name">{seller_name}</div>
      {seller_lines}
    </div>
    <div class="doc-title">
      <h1>Invoice</h1>
      <span class="badge {status_class}">{status}</span>
    </div>
  </div>

  <div class="parties">
    <div class="party">
      <div class="label">Bill to</div>
      <div class="party-name">{client_name}</div>
      {client_lines}
    </div>
    <div class="party meta">
      <div class="meta-row"><span>Invoice number</span><span>{number}</span></div>
      <div class="meta-row"><span>Issue date</span><span>{issued}</span></div>
      <div class="meta-row"><span>Due date</span><span>{due}</span></div>
      {period_line}
      {paid_line_meta}
    </div>
  </div>

  {description}
  <table class="items">
    <thead>
      <tr><th>Description</th><th class="num">Qty</th><th class="num">Unit price</th><th class="num">Tax</th><th class="num">Amount</th></tr>
    </thead>
    <tbody>{item_rows}</tbody>
  </table>

  <div class="summary-wrap">
    <table class="summary">
      <tbody>
        <tr><td>Subtotal</td><td>{subtotal}</td></tr>
        {discount_line}
        {tax_line}
        <tr class="total"><td>Total</td><td>{total}</td></tr>
        {paid_line}
        <tr class="balance"><td>Amount due</td><td>{balance}</td></tr>
      </tbody>
    </table>
  </div>

  {notes_section}
  {payments_section}

  <div class="footer">
    Thank you for your business{seller_footer}
  </div>
</div>
</body>
</html>"#,
        number = html_escape(&number),
        seller_name = html_escape(&detail.trainer_name),
        seller_lines = seller_lines,
        status_class = html_escape(&status_class),
        status = html_escape(&detail.status),
        client_name = html_escape(&detail.client_name),
        client_lines = client_lines,
        issued = html_escape(&format_datetime_display(&detail.created_at)),
        due = html_escape(detail.due_date.as_deref().unwrap_or("—")),
        period_line = period_line,
        paid_line_meta = detail
            .paid_at
            .as_ref()
            .map(|p| format!(
                "<div class='meta-row'><span>Paid on</span><span>{}</span></div>",
                html_escape(&format_datetime_display(p))
            ))
            .unwrap_or_default(),
        description = description_line,
        item_rows = item_rows,
        subtotal = html_escape(&money(detail.subtotal_cents)),
        discount_line = discount_line,
        tax_line = tax_line,
        total = html_escape(&money(detail.amount_cents)),
        paid_line = paid_line,
        balance = html_escape(&money(balance)),
        notes_section = notes_section,
        payments_section = payments_section,
        seller_footer = if seller_contact.is_empty() {
            String::new()
        } else {
            format!(" · {}", html_escape(&seller_contact))
        },
    );
    Ok(Html(html))
}

fn format_datetime_display(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.len() >= 16 {
        format!("{} {}", &trimmed[..10], &trimmed[11..16])
    } else {
        trimmed.to_string()
    }
}

// ---------------------------------------------------------------------------
// Client goals
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct ClientGoalResponse {
    id: i64,
    workspace_id: i64,
    client_id: i64,
    created_by: Option<i64>,
    title: String,
    category: String,
    metric_type: String,
    exercise_id: Option<i64>,
    exercise_name: Option<String>,
    rep_target: Option<i64>,
    start_value: Option<f64>,
    target_value: Option<f64>,
    range_low: Option<f64>,
    range_high: Option<f64>,
    tolerance_percent: f64,
    unit: Option<String>,
    start_date: Option<String>,
    target_date: Option<String>,
    status: String,
    completed_at: Option<String>,
    achieved_value: Option<f64>,
    notes: Option<String>,
    created_at: String,
    updated_at: String,
    current_value: Option<f64>,
    progress_percent: Option<f64>,
    remaining: Option<f64>,
    milestones_reached: Vec<i64>,
    days_left: Option<i64>,
    overdue: bool,
    at_risk: bool,
    direction: String,
    expected_percent: Option<f64>,
    pace_status: Option<String>,
    behind_percent: Option<f64>,
    projected_date: Option<String>,
    projection_possible: bool,
}

struct GoalRow {
    id: i64,
    workspace_id: i64,
    client_id: i64,
    created_by: Option<i64>,
    title: String,
    category: String,
    metric_type: String,
    exercise_id: Option<i64>,
    exercise_name: Option<String>,
    rep_target: Option<i64>,
    start_value: Option<f64>,
    target_value: Option<f64>,
    range_low: Option<f64>,
    range_high: Option<f64>,
    tolerance_percent: f64,
    unit: Option<String>,
    start_date: Option<String>,
    target_date: Option<String>,
    status: String,
    completed_at: Option<String>,
    achieved_value: Option<f64>,
    notes: Option<String>,
    created_at: String,
    updated_at: String,
}

const GOAL_COLUMNS: &str = "id, workspace_id, client_id, created_by, title, category, metric_type, exercise_id, exercise_name, rep_target, start_value, target_value, range_low, range_high, tolerance_percent, unit, start_date, target_date, status, completed_at, achieved_value, notes, created_at, updated_at";

fn goal_row_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<GoalRow> {
    Ok(GoalRow {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        client_id: row.get(2)?,
        created_by: row.get(3)?,
        title: row.get(4)?,
        category: row.get(5)?,
        metric_type: row.get(6)?,
        exercise_id: row.get(7)?,
        exercise_name: row.get(8)?,
        rep_target: row.get(9)?,
        start_value: row.get(10)?,
        target_value: row.get(11)?,
        range_low: row.get(12)?,
        range_high: row.get(13)?,
        tolerance_percent: row.get::<_, Option<f64>>(14)?.unwrap_or(10.0),
        unit: row.get(15)?,
        start_date: row.get(16)?,
        target_date: row.get(17)?,
        status: row.get(18)?,
        completed_at: row.get(19)?,
        achieved_value: row.get(20)?,
        notes: row.get(21)?,
        created_at: row.get(22)?,
        updated_at: row.get(23)?,
    })
}

fn is_exercise_metric(metric_type: &str) -> bool {
    matches!(
        metric_type,
        "exercise_max_weight"
            | "exercise_e1rm"
            | "exercise_1rm"
            | "exercise_nrm"
            | "exercise_volume"
            | "exercise_reps"
    )
}

fn valid_goal_metric(metric_type: &str) -> bool {
    matches!(
        metric_type,
        "exercise_max_weight"
            | "exercise_e1rm"
            | "exercise_1rm"
            | "exercise_nrm"
            | "exercise_volume"
            | "exercise_reps"
            | "body_weight"
            | "body_fat"
            | "dexa_lean_mass"
            | "dexa_fat_mass"
            | "dexa_vat"
            | "dexa_bone_density"
            | "custom"
    )
}

fn compute_goal_current_value(
    conn: &rusqlite::Connection,
    goal: &GoalRow,
) -> Result<Option<f64>, StatusCode> {
    let unit = goal.unit.as_deref().unwrap_or("lb");
    match goal.metric_type.as_str() {
        "exercise_max_weight"
        | "exercise_e1rm"
        | "exercise_1rm"
        | "exercise_nrm"
        | "exercise_volume"
        | "exercise_reps" => {
            let ex_name = goal.exercise_name.clone().unwrap_or_default();
            let mut stmt = conn
                .prepare(
                    "SELECT st.weight, st.reps, b.weight_unit, s.id FROM sets st
                     JOIN blocks b ON b.id = st.block_id
                     JOIN sessions s ON s.id = b.session_id
                     WHERE s.user_id = ?1 AND s.archived_at IS NULL AND b.archived_at IS NULL
                       AND st.completed = 1 AND COALESCE(st.set_type, 'working') != 'warmup'
                       AND st.weight IS NOT NULL
                       AND ((?2 IS NOT NULL AND b.exercise_id = ?2)
                            OR (?2 IS NULL AND lower(b.exercise_name) = lower(?3)))",
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let rows = stmt
                .query_map((goal.client_id, goal.exercise_id, &ex_name), |r| {
                    Ok((
                        r.get::<_, f64>(0)?,
                        r.get::<_, Option<i64>>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                })
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let mut best: Option<f64> = None;
            let mut per_session: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
            for row in rows.flatten() {
                let (raw_w, reps, row_unit, session_id) = row;
                let w = convert_weight(raw_w, &row_unit, unit);
                let reps_n = reps.unwrap_or(0).max(0) as f64;
                match goal.metric_type.as_str() {
                    "exercise_max_weight" => {
                        best = Some(best.map_or(w, |b| b.max(w)));
                    }
                    "exercise_1rm" => {
                        if reps == Some(1) {
                            best = Some(best.map_or(w, |b| b.max(w)));
                        }
                    }
                    "exercise_nrm" => {
                        let target_reps = goal.rep_target.unwrap_or(0);
                        if target_reps > 0 && (reps.unwrap_or(0) as i64) >= target_reps {
                            best = Some(best.map_or(w, |b| b.max(w)));
                        }
                    }
                    "exercise_e1rm" => {
                        if reps_n > 0.0 {
                            let e1rm = round_1(w * (1.0 + reps_n / 30.0));
                            best = Some(best.map_or(e1rm, |b| b.max(e1rm)));
                        }
                    }
                    "exercise_reps" => {
                        best = Some(best.map_or(reps_n, |b| b.max(reps_n)));
                    }
                    "exercise_volume" => {
                        if reps_n > 0.0 {
                            *per_session.entry(session_id).or_insert(0.0) += w * reps_n;
                        }
                    }
                    _ => {}
                }
            }
            if goal.metric_type == "exercise_volume" {
                best = per_session.values().cloned().reduce(f64::max);
                best = best.map(round_1);
            }
            Ok(best.map(round_1))
        }
        "dexa_lean_mass" | "dexa_fat_mass" | "dexa_vat" | "dexa_bone_density" => {
            let col = match goal.metric_type.as_str() {
                "dexa_lean_mass" => "lean_mass",
                "dexa_fat_mass" => "fat_mass",
                "dexa_vat" => "visceral_fat",
                _ => "bone_density",
            };
            let row: Option<(Option<f64>, String)> = conn
                .query_row(
                    &format!(
                        "SELECT {col}, mass_unit FROM dexa_scans WHERE user_id = ?1 ORDER BY scan_date DESC, id DESC LIMIT 1"
                    ),
                    [goal.client_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            match row {
                Some((Some(v), scan_unit)) => {
                    if matches!(goal.metric_type.as_str(), "dexa_lean_mass" | "dexa_fat_mass")
                        && matches!(goal.unit.as_deref(), Some("lb") | Some("kg"))
                    {
                        Ok(Some(round_1(convert_weight(
                            v,
                            &scan_unit,
                            goal.unit.as_deref().unwrap_or(&scan_unit),
                        ))))
                    } else {
                        Ok(Some(round_1(v)))
                    }
                }
                _ => Ok(None),
            }
        }
        "body_weight" | "body_fat" => {
            let value: Option<f64> = conn
                .query_row(
                    "SELECT CASE WHEN ?2 = 'body_fat' THEN body_fat ELSE weight END
                     FROM body_metrics WHERE user_id = ?1 ORDER BY recorded_on DESC, id DESC LIMIT 1",
                    (goal.client_id, &goal.metric_type),
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                .flatten();
            if goal.metric_type == "body_weight" {
                if let Some(w) = value {
                    let row_unit: Option<String> = conn
                        .query_row(
                            "SELECT weight_unit FROM body_metrics WHERE user_id = ?1 ORDER BY recorded_on DESC, id DESC LIMIT 1",
                            [goal.client_id],
                            |r| r.get(0),
                        )
                        .optional()
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    let from = row_unit.as_deref().unwrap_or("lb");
                    return Ok(Some(round_1(convert_weight(w, from, unit))));
                }
            }
            Ok(value.map(round_1))
        }
        _ => Ok(goal.achieved_value),
    }
}

fn goal_has_range(row: &GoalRow) -> Option<(f64, f64)> {
    match (row.range_low, row.range_high) {
        (Some(lo), Some(hi)) if hi > lo => Some((lo, hi)),
        _ => None,
    }
}

fn goal_direction(row: &GoalRow) -> &'static str {
    if let Some((lo, hi)) = goal_has_range(row) {
        if let Some(start) = row.start_value {
            if start < lo {
                return "increase";
            }
            if start > hi {
                return "decrease";
            }
        }
        return "range";
    }
    if let (Some(start), Some(target)) = (row.start_value, row.target_value) {
        if target < start {
            return "decrease";
        }
    }
    "increase"
}

/// Returns (progress_percent, remaining, met) for a goal given its current value.
fn goal_progress(row: &GoalRow, current: Option<f64>) -> (Option<f64>, Option<f64>, bool) {
    let Some(current) = current else {
        return (None, None, false);
    };
    if let Some((lo, hi)) = goal_has_range(row) {
        let inside = current >= lo && current <= hi;
        let Some(start) = row.start_value else {
            return (None, None, inside || row.status == "completed");
        };
        if start < lo {
            let span = lo - start;
            let pct = if span.abs() < 0.0001 { 100.0 } else { (((current - start) / span) * 100.0).clamp(0.0, 100.0) };
            let rem = if inside { 0.0 } else { round_1(lo - current) };
            return (Some(round_1(pct)), Some(rem), inside || row.status == "completed");
        }
        if start > hi {
            let span = start - hi;
            let pct = if span.abs() < 0.0001 { 100.0 } else { (((start - current) / span) * 100.0).clamp(0.0, 100.0) };
            let rem = if inside { 0.0 } else { round_1(current - hi) };
            return (Some(round_1(pct)), Some(rem), inside || row.status == "completed");
        }
        // Started inside the range: met while still inside.
        let dist = if current < lo { lo - current } else if current > hi { current - hi } else { 0.0 };
        return (Some(if inside { 100.0 } else { 0.0 }), Some(round_1(dist)), inside || row.status == "completed");
    }
    let Some(target) = row.target_value else {
        return (None, None, false);
    };
    let remaining = Some(round_1(target - current));
    let start = row.start_value.unwrap_or(0.0);
    let span = target - start;
    let met = if span >= 0.0 { current >= target } else { current <= target };
    let pct = if span.abs() < 0.0001 {
        if (current - target).abs() < 0.0001 || row.status == "completed" { 100.0 } else { 0.0 }
    } else {
        (((current - start) / span) * 100.0).clamp(0.0, 100.0)
    };
    (Some(round_1(pct)), remaining, met || row.status == "completed")
}

#[derive(Default)]
struct GoalPace {
    expected_percent: Option<f64>,
    pace_status: Option<String>,
    behind_percent: Option<f64>,
    projected_date: Option<String>,
    projection_possible: bool,
}

fn compute_goal_pace(
    conn: &rusqlite::Connection,
    row: &GoalRow,
    current: Option<f64>,
    progress: Option<f64>,
    met: bool,
) -> Result<GoalPace, StatusCode> {
    let mut out = GoalPace::default();
    if row.status == "completed" || met {
        out.pace_status = Some("met".to_string());
        return Ok(out);
    }
    let Some(start) = row.start_value else {
        out.pace_status = Some("needs_baseline".to_string());
        return Ok(out);
    };
    let Some(target_date) = row.target_date.as_deref() else {
        out.pace_status = Some("no_deadline".to_string());
        return Ok(out);
    };
    let baseline_date = row
        .start_date
        .clone()
        .filter(|d| is_valid_date(d))
        .unwrap_or_else(|| {
            row.created_at
                .get(0..10)
                .unwrap_or("")
                .to_string()
        });
    if !is_valid_date(&baseline_date) {
        out.pace_status = Some("needs_baseline".to_string());
        return Ok(out);
    }
    let (elapsed_days, total_days, overdue): (f64, f64, bool) = conn
        .query_row(
            "SELECT CAST(julianday(date('now')) - julianday(?1) AS REAL),
                    CAST(julianday(?2) - julianday(?1) AS REAL),
                    date('now') > ?2",
            (&baseline_date, target_date),
            |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if total_days <= 0.0 {
        out.expected_percent = Some(100.0);
        out.pace_status = Some(if overdue { "missed" } else { "off_pace" }.to_string());
        return Ok(out);
    }
    let expected = ((elapsed_days / total_days) * 100.0).clamp(0.0, 100.0);
    out.expected_percent = Some(round_1(expected));
    let actual = progress.unwrap_or(0.0);
    let tolerance = row.tolerance_percent.clamp(0.0, 100.0);
    out.behind_percent = Some(round_1((expected - actual).max(0.0)));
    if overdue {
        out.pace_status = Some("missed".to_string());
        return Ok(out);
    }
    out.pace_status = Some(if actual + tolerance >= expected { "on_pace" } else { "off_pace" }.to_string());

    // Projected date from linear baseline->current rate to target (or range boundary).
    if let Some(cur) = current {
        if elapsed_days > 0.0 {
            let goal_boundary = if let Some((lo, hi)) = goal_has_range(row) {
                if start < lo { Some(lo) } else if start > hi { Some(hi) } else { None }
            } else {
                row.target_value
            };
            if let Some(boundary) = goal_boundary {
                let needed = boundary - start;
                let done = cur - start;
                if needed.abs() > 0.0001 && done.abs() > 0.0001 && needed * done > 0.0 && done.abs() < needed.abs() {
                    let rate = done / elapsed_days;
                    let rem = needed - done;
                    let days_more = rem / rate;
                    if days_more.is_finite() && days_more > 0.0 && days_more <= 3650.0 {
                        let projected: Option<String> = conn
                            .query_row(
                                "SELECT date('now', ?1)",
                                [format!("+{} days", days_more.round() as i64)],
                                |r| r.get(0),
                            )
                            .optional()
                            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                        if projected.is_some() {
                            out.projected_date = projected;
                            out.projection_possible = true;
                        }
                    }
                }
            }
        }
    }
    if out.pace_status.as_deref() == Some("on_pace") {
        if let (Some(projected), Some(target)) =
            (out.projected_date.as_deref(), row.target_date.as_deref())
        {
            if projected > target {
                out.pace_status = Some("off_pace".to_string());
            }
        }
    }
    Ok(out)
}

fn goal_to_response(
    conn: &rusqlite::Connection,
    row: GoalRow,
    include_pace: bool,
) -> Result<ClientGoalResponse, StatusCode> {
    let current_value = compute_goal_current_value(conn, &row)?;
    let (progress_percent, remaining, met) = goal_progress(&row, current_value);
    let mut milestones_reached = Vec::new();
    if let Some(pct) = progress_percent {
        for threshold in [50, 75, 90, 100] {
            if pct >= threshold as f64 {
                milestones_reached.push(threshold);
            }
        }
    }
    let days_left: Option<i64> = match row.target_date.as_deref() {
        Some(date) => conn
            .query_row(
                "SELECT CAST(julianday(?1) - julianday(date('now')) AS INTEGER)",
                [date],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        None => None,
    };
    let overdue = row.status == "active" && days_left.is_some_and(|d| d < 0);
    let at_risk = row.status == "active"
        && !overdue
        && days_left.is_some_and(|d| d <= 7)
        && progress_percent.unwrap_or(0.0) < 75.0;
    let pace = if include_pace {
        compute_goal_pace(conn, &row, current_value, progress_percent, met)?
    } else {
        GoalPace::default()
    };
    let direction = goal_direction(&row).to_string();
    Ok(ClientGoalResponse {
        id: row.id,
        workspace_id: row.workspace_id,
        client_id: row.client_id,
        created_by: row.created_by,
        title: row.title,
        category: row.category,
        metric_type: row.metric_type,
        exercise_id: row.exercise_id,
        exercise_name: row.exercise_name,
        rep_target: row.rep_target,
        start_value: row.start_value,
        target_value: row.target_value,
        range_low: row.range_low,
        range_high: row.range_high,
        tolerance_percent: row.tolerance_percent,
        unit: row.unit,
        start_date: row.start_date,
        target_date: row.target_date,
        status: row.status,
        completed_at: row.completed_at,
        achieved_value: row.achieved_value,
        notes: row.notes,
        created_at: row.created_at,
        updated_at: row.updated_at,
        current_value,
        progress_percent,
        remaining,
        milestones_reached,
        days_left,
        overdue,
        at_risk,
        direction,
        expected_percent: pace.expected_percent,
        pace_status: pace.pace_status,
        behind_percent: pace.behind_percent,
        projected_date: pace.projected_date,
        projection_possible: pace.projection_possible,
    })
}

fn load_goal(
    conn: &rusqlite::Connection,
    workspace_id: Option<i64>,
    client_id: i64,
    goal_id: i64,
) -> Result<Option<GoalRow>, StatusCode> {
    let sql = if workspace_id.is_some() {
        format!("SELECT {GOAL_COLUMNS} FROM client_goals WHERE id = ?1 AND workspace_id = ?2 AND client_id = ?3")
    } else {
        format!("SELECT {GOAL_COLUMNS} FROM client_goals WHERE id = ?1 AND client_id = ?2")
    };
    let row = if let Some(ws) = workspace_id {
        conn.query_row(&sql, (goal_id, ws, client_id), goal_row_from_row)
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    } else {
        conn.query_row(&sql, (goal_id, client_id), goal_row_from_row)
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    };
    Ok(row)
}

fn goal_recipients(goal: &GoalRow) -> Vec<i64> {
    let mut out = vec![goal.client_id];
    if let Some(creator) = goal.created_by {
        if creator != goal.client_id {
            out.push(creator);
        }
    }
    out
}

/// Recompute active client goals affected by a set/body-metric change; record
/// newly reached milestones (50/75/90/100), auto-complete at 100%, and notify.
fn check_goal_events(
    state: &AppState,
    conn: &rusqlite::Connection,
    client_id: i64,
    _actor_id: Option<i64>,
    exercise_id: Option<i64>,
    exercise_name: Option<&str>,
    body_only: bool,
) -> Result<(), StatusCode> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {GOAL_COLUMNS} FROM client_goals WHERE client_id = ?1 AND status = 'active'"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let goals = stmt
        .query_map([client_id], goal_row_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    drop(stmt);
    for goal in goals {
        let metric_type = goal.metric_type.clone();
        if body_only {
            if !matches!(
                metric_type.as_str(),
                "body_weight"
                    | "body_fat"
                    | "dexa_lean_mass"
                    | "dexa_fat_mass"
                    | "dexa_vat"
                    | "dexa_bone_density"
            ) {
                continue;
            }
        } else if is_exercise_metric(&metric_type) {
            let matches_id = goal.exercise_id.is_some() && goal.exercise_id == exercise_id;
            let matches_name = match (goal.exercise_name.as_deref(), exercise_name) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => false,
            };
            if !matches_id && !matches_name {
                continue;
            }
        } else {
            continue;
        }
        let Some(current) = compute_goal_current_value(conn, &goal)? else {
            continue;
        };
        if goal.target_value.is_none() && goal_has_range(&goal).is_none() {
            continue;
        }
        let (pct_opt, _, met) = goal_progress(&goal, Some(current));
        let Some(pct) = pct_opt else {
            continue;
        };
        let mut reached: Vec<i64> = Vec::new();
        {
            let mut mstmt = conn
                .prepare("SELECT milestone FROM goal_milestones WHERE goal_id = ?1")
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let existing = mstmt
                .query_map([goal.id], |r| r.get::<_, i64>(0))
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            for threshold in [50_i64, 75, 90, 100] {
                if pct >= threshold as f64 && !existing.contains(&threshold) {
                    reached.push(threshold);
                }
            }
        }
        if reached.is_empty() {
            continue;
        }
        let unit = goal.unit.as_deref().unwrap_or("");
        let target = goal
            .target_value
            .or(goal.range_low)
            .unwrap_or(current);
        let mut completed_now = false;
        if met || pct >= 100.0 {
            completed_now = true;
            conn.execute(
                "UPDATE client_goals SET status = 'completed', completed_at = datetime('now'), achieved_value = ?1, updated_at = datetime('now') WHERE id = ?2",
                (current, goal.id),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        for threshold in reached {
            let _ = conn.execute(
                "INSERT OR IGNORE INTO goal_milestones (goal_id, milestone) VALUES (?1, ?2)",
                (goal.id, threshold),
            );
            if completed_now && threshold == 100 {
                continue;
            }
            let client_name = user_name(conn, goal.client_id);
            for recipient in goal_recipients(&goal) {
                let (title, body) = if recipient == goal.client_id {
                    (
                        format!("You reached {}% on \"{}\"", threshold, goal.title),
                        format!("Current {} {unit} / target {} {unit}", current, target),
                    )
                } else {
                    (
                        format!("{} reached {}% on \"{}\"", client_name, threshold, goal.title),
                        format!("{}: current {} {unit} / target {} {unit}", client_name, current, target),
                    )
                };
                notify_user(
                    state,
                    conn,
                    recipient,
                    None,
                    Some(goal.workspace_id),
                    None,
                    "goal_milestone",
                    &title,
                    &body,
                );
            }
        }
        if completed_now {
            let client_name = user_name(conn, goal.client_id);
            for recipient in goal_recipients(&goal) {
                let (title, body) = if recipient == goal.client_id {
                    (
                        format!("You achieved your goal: \"{}\"", goal.title),
                        format!("Reached {} {unit} / target {} {unit}", current, target),
                    )
                } else {
                    (
                        format!("{} achieved goal: \"{}\"", client_name, goal.title),
                        format!("{} reached {} {unit} / target {} {unit}", client_name, current, target),
                    )
                };
                notify_user(
                    state,
                    conn,
                    recipient,
                    None,
                    Some(goal.workspace_id),
                    None,
                    "goal_completed",
                    &title,
                    &body,
                );
            }
        }
    }
    Ok(())
}

async fn list_client_goals(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
) -> Result<Json<Vec<ClientGoalResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {GOAL_COLUMNS} FROM client_goals
             WHERE workspace_id = ?1 AND client_id = ?2
             ORDER BY CASE status WHEN 'active' THEN 0 WHEN 'completed' THEN 1 ELSE 2 END, id DESC"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map((workspace_id, client_id), goal_row_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(goal_to_response(&conn, row, true)?);
    }
    Ok(Json(out))
}

#[derive(Serialize)]
struct WorkspaceGoalResponse {
    client_id: i64,
    client_name: String,
    client_email: String,
    goal: ClientGoalResponse,
}

async fn workspace_goals(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(workspace_id): Path<i64>,
) -> Result<Json<Vec<WorkspaceGoalResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !can_manage_workspace(&conn, workspace_id, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut stmt = conn
        .prepare(
            "SELECT g.id, g.workspace_id, g.client_id, g.created_by, g.title, g.category, g.metric_type,
                    g.exercise_id, g.exercise_name, g.rep_target, g.start_value, g.target_value, g.range_low,
                    g.range_high, g.tolerance_percent, g.unit, g.start_date,
                    g.target_date, g.status, g.completed_at, g.achieved_value, g.notes, g.created_at,
                    g.updated_at, u.name, u.email
             FROM client_goals g
             JOIN users u ON u.id = g.client_id
             JOIN workspace_members m ON m.workspace_id = g.workspace_id AND m.user_id = g.client_id
                  AND m.role = 'client' AND m.status = 'active'
             WHERE g.workspace_id = ?1 AND g.status = 'active'
             ORDER BY g.client_id, g.id DESC",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows: Vec<(GoalRow, String, String)> = stmt
        .query_map([workspace_id], |row| {
            Ok((
                GoalRow {
                    id: row.get(0)?,
                    workspace_id: row.get(1)?,
                    client_id: row.get(2)?,
                    created_by: row.get(3)?,
                    title: row.get(4)?,
                    category: row.get(5)?,
                    metric_type: row.get(6)?,
                    exercise_id: row.get(7)?,
                    exercise_name: row.get(8)?,
                    rep_target: row.get(9)?,
                    start_value: row.get(10)?,
                    target_value: row.get(11)?,
                    range_low: row.get(12)?,
                    range_high: row.get(13)?,
                    tolerance_percent: row.get::<_, Option<f64>>(14)?.unwrap_or(10.0),
                    unit: row.get(15)?,
                    start_date: row.get(16)?,
                    target_date: row.get(17)?,
                    status: row.get(18)?,
                    completed_at: row.get(19)?,
                    achieved_value: row.get(20)?,
                    notes: row.get(21)?,
                    created_at: row.get(22)?,
                    updated_at: row.get(23)?,
                },
                row.get::<_, String>(24)?,
                row.get::<_, String>(25)?,
            ))
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut out = Vec::with_capacity(rows.len());
    for (goal_row, client_name, client_email) in rows {
        let goal = goal_to_response(&conn, goal_row, true)?;
        out.push(WorkspaceGoalResponse {
            client_id: goal.client_id,
            client_name,
            client_email,
            goal,
        });
    }
    Ok(Json(out))
}

async fn list_my_goals(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<ClientGoalResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {GOAL_COLUMNS} FROM client_goals
             WHERE client_id = ?1 AND status != 'archived'
             ORDER BY CASE status WHEN 'active' THEN 0 WHEN 'completed' THEN 1 ELSE 2 END, id DESC"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([authed.id], goal_row_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(goal_to_response(&conn, row, false)?);
    }
    Ok(Json(out))
}

fn client_goal_workspace(conn: &rusqlite::Connection, user_id: i64) -> Result<i64, StatusCode> {
    if let Some(id) = conn
        .query_row(
            "SELECT w.id FROM workspaces w
             JOIN workspace_members m ON m.workspace_id = w.id
             WHERE m.user_id = ?1 AND m.role = 'client' AND m.status = 'active' AND w.kind != 'personal'
             ORDER BY w.id LIMIT 1",
            [user_id],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        return Ok(id);
    }
    ensure_personal_workspace(conn, user_id)
}

async fn create_my_goal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateClientGoalRequest>,
) -> Result<(StatusCode, Json<ClientGoalResponse>), StatusCode> {
    let title = payload.title.trim();
    if title.is_empty() || title.len() > 200 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let category = payload.category.as_deref().unwrap_or("custom");
    if !matches!(category, "strength" | "body" | "habit" | "custom") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let metric_type = payload.metric_type.trim();
    if !valid_goal_metric(metric_type) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut exercise_name = clean_opt(payload.exercise_name.clone());
    let start_date = payload.start_date.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let target_date = payload.target_date.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(d) = start_date {
        if !is_valid_date(d) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(d) = target_date {
        if !is_valid_date(d) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let (Some(s), Some(t)) = (start_date, target_date) {
        if s > t {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if payload.target_value.is_some_and(|v| !v.is_finite())
        || payload.start_value.is_some_and(|v| !v.is_finite())
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if payload.range_low.is_some() != payload.range_high.is_some() {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let (Some(lo), Some(hi)) = (payload.range_low, payload.range_high) {
        if !lo.is_finite() || !hi.is_finite() || lo >= hi {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let has_range = payload.range_low.is_some() && payload.range_high.is_some();
    if payload.target_value.is_none() && !has_range && metric_type != "custom" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let tolerance_percent = payload.tolerance_percent.unwrap_or(10.0);
    if !tolerance_percent.is_finite() || !(0.0..=100.0).contains(&tolerance_percent) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if metric_type == "exercise_nrm" {
        let rt = payload.rep_target.unwrap_or(0);
        if !(1..=20).contains(&rt) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let workspace_id = client_goal_workspace(&conn, authed.id)?;
    let mut exercise_id = payload.exercise_id;
    if is_exercise_metric(metric_type) {
        if let Some(ex_id) = exercise_id {
            let name: Option<String> = conn
                .query_row("SELECT name FROM exercises WHERE id = ?1", [ex_id], |r| r.get(0))
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if name.is_none() {
                return Err(StatusCode::NOT_FOUND);
            }
            if exercise_name.is_none() {
                exercise_name = name;
            }
        } else if exercise_name.as_deref().map(str::trim).filter(|s| !s.is_empty()).is_none() {
            return Err(StatusCode::BAD_REQUEST);
        } else {
            exercise_id = exercise_name.as_deref().and_then(|name| {
                conn.query_row(
                    "SELECT id FROM exercises WHERE lower(name) = lower(?1) LIMIT 1",
                    [name],
                    |r| r.get::<_, i64>(0),
                )
                .optional()
                .ok()
                .flatten()
            });
        }
    }
    let unit = clean_opt(payload.unit.clone());
    let notes = clean_opt(payload.notes.clone());
    let mut start_value = payload.start_value;
    if start_value.is_none() && metric_type != "custom" {
        let probe = GoalRow {
            id: 0,
            workspace_id,
            client_id: authed.id,
            created_by: Some(authed.id),
            title: title.to_string(),
            category: category.to_string(),
            metric_type: metric_type.to_string(),
            exercise_id,
            exercise_name: exercise_name.clone(),
            rep_target: payload.rep_target,
            start_value: None,
            target_value: payload.target_value,
            range_low: payload.range_low,
            range_high: payload.range_high,
            tolerance_percent,
            unit: unit.clone(),
            start_date: start_date.map(str::to_string),
            target_date: target_date.map(str::to_string),
            status: "active".to_string(),
            completed_at: None,
            achieved_value: None,
            notes: notes.clone(),
            created_at: String::new(),
            updated_at: String::new(),
        };
        match compute_goal_current_value(&conn, &probe)? {
            Some(v) => start_value = Some(v),
            None => return Err(StatusCode::BAD_REQUEST),
        }
    }
    let start_date_value = match start_date {
        Some(d) => d.to_string(),
        None => conn
            .query_row("SELECT date('now')", [], |r| r.get(0))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
    };
    conn.execute(
        "INSERT INTO client_goals (workspace_id, client_id, created_by, title, category, metric_type, exercise_id, exercise_name, rep_target, start_value, target_value, range_low, range_high, tolerance_percent, unit, start_date, target_date, notes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        rusqlite::params![
            workspace_id,
            authed.id,
            authed.id,
            title,
            category,
            metric_type,
            exercise_id,
            &exercise_name,
            payload.rep_target,
            start_value,
            payload.target_value,
            payload.range_low,
            payload.range_high,
            tolerance_percent,
            &unit,
            &start_date_value,
            target_date,
            &notes,
        ],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let id = conn.last_insert_rowid();
    let row = load_goal(&conn, Some(workspace_id), authed.id, id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(goal_to_response(&conn, row, false)?)))
}

async fn update_my_goal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(goal_id): Path<i64>,
    Json(payload): Json<UpdateClientGoalRequest>,
) -> Result<Json<ClientGoalResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let Some(mut row) = load_goal(&conn, None, authed.id, goal_id)? else {
        return Err(StatusCode::NOT_FOUND);
    };
    if let Some(title) = payload.title.as_deref() {
        let title = title.trim();
        if title.is_empty() || title.len() > 200 {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.title = title.to_string();
    }
    if let Some(v) = payload.start_value {
        if !v.is_finite() {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.start_value = Some(v);
    }
    if let Some(v) = payload.target_value {
        if !v.is_finite() {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.target_value = Some(v);
    }
    if let Some(v) = payload.range_low {
        if !v.is_finite() {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.range_low = Some(v);
    }
    if let Some(v) = payload.range_high {
        if !v.is_finite() {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.range_high = Some(v);
    }
    if row.range_low.is_some() != row.range_high.is_some()
        || matches!((row.range_low, row.range_high), (Some(lo), Some(hi)) if lo >= hi)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(tol) = payload.tolerance_percent {
        if !tol.is_finite() || !(0.0..=100.0).contains(&tol) {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.tolerance_percent = tol;
    }
    if let Some(unit) = payload.unit {
        row.unit = clean_opt(Some(unit));
    }
    if let Some(date) = payload.start_date {
        let trimmed = date.trim();
        if !trimmed.is_empty() && !is_valid_date(trimmed) {
            return Err(StatusCode::BAD_REQUEST);
        }
        if !trimmed.is_empty() {
            row.start_date = Some(trimmed.to_string());
        }
    }
    if let Some(date) = payload.target_date {
        let trimmed = date.trim();
        if !trimmed.is_empty() && !is_valid_date(trimmed) {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.target_date = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
    }
    if let Some(notes) = payload.notes {
        row.notes = clean_opt(Some(notes));
    }
    if let Some(status) = payload.status.as_deref() {
        if !matches!(status, "active" | "completed" | "abandoned" | "archived") {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.status = status.to_string();
        if status == "completed" {
            let current = compute_goal_current_value(&conn, &row)?;
            row.achieved_value = current;
            row.completed_at = Some(
                conn.query_row("SELECT datetime('now')", [], |r| r.get::<_, String>(0))
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            );
        } else if status == "active" {
            row.completed_at = None;
            row.achieved_value = None;
        }
    }
    conn.execute(
        "UPDATE client_goals SET title=?1, start_value=?2, target_value=?3, range_low=?4, range_high=?5, tolerance_percent=?6, unit=?7, start_date=?8, target_date=?9, status=?10, completed_at=?11, achieved_value=?12, notes=?13, updated_at=datetime('now') WHERE id=?14",
        (
            &row.title,
            row.start_value,
            row.target_value,
            row.range_low,
            row.range_high,
            row.tolerance_percent,
            &row.unit,
            &row.start_date,
            &row.target_date,
            &row.status,
            &row.completed_at,
            row.achieved_value,
            &row.notes,
            row.id,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let updated = load_goal(&conn, None, authed.id, goal_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(goal_to_response(&conn, updated, false)?))
}

async fn delete_my_goal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(goal_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let changed = conn
        .execute("DELETE FROM client_goals WHERE id = ?1 AND client_id = ?2", (goal_id, authed.id))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if changed == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct GoalCurrentQuery {
    metric_type: String,
    exercise_id: Option<i64>,
    exercise_name: Option<String>,
    unit: Option<String>,
    rep_target: Option<i64>,
}

#[derive(Serialize)]
struct GoalCurrentResponse {
    current_value: Option<f64>,
}

async fn client_goal_current(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
    Query(query): Query<GoalCurrentQuery>,
) -> Result<Json<GoalCurrentResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let metric_type = query.metric_type.trim();
    if !valid_goal_metric(metric_type) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let unit = query.unit.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("lb");
    let probe = GoalRow {
        id: 0,
        workspace_id,
        client_id,
        created_by: Some(authed.id),
        title: String::new(),
        category: "custom".to_string(),
        metric_type: metric_type.to_string(),
        exercise_id: query.exercise_id,
        exercise_name: clean_opt(query.exercise_name.clone()),
        rep_target: query.rep_target,
        start_value: None,
        target_value: None,
        range_low: None,
        range_high: None,
        tolerance_percent: 10.0,
        unit: Some(unit.to_string()),
        start_date: None,
        target_date: None,
        status: "active".to_string(),
        completed_at: None,
        achieved_value: None,
        notes: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    let current_value = compute_goal_current_value(&conn, &probe)?;
    Ok(Json(GoalCurrentResponse { current_value }))
}

#[derive(Deserialize)]
struct CreateClientGoalRequest {
    title: String,
    category: Option<String>,
    metric_type: String,
    exercise_id: Option<i64>,
    exercise_name: Option<String>,
    rep_target: Option<i64>,
    start_value: Option<f64>,
    target_value: Option<f64>,
    range_low: Option<f64>,
    range_high: Option<f64>,
    tolerance_percent: Option<f64>,
    unit: Option<String>,
    start_date: Option<String>,
    target_date: Option<String>,
    notes: Option<String>,
}

async fn create_client_goal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
    Json(payload): Json<CreateClientGoalRequest>,
) -> Result<(StatusCode, Json<ClientGoalResponse>), StatusCode> {
    let title = payload.title.trim();
    if title.is_empty() || title.len() > 200 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let category = payload.category.as_deref().unwrap_or("custom");
    if !matches!(category, "strength" | "body" | "habit" | "custom") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let metric_type = payload.metric_type.trim();
    if !valid_goal_metric(metric_type) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut exercise_name = clean_opt(payload.exercise_name.clone());
    if is_exercise_metric(metric_type) {
        if let Some(ex_id) = payload.exercise_id {
            let name: Option<String> = conn_exercise_name(&state, ex_id).await;
            if name.is_none() {
                return Err(StatusCode::NOT_FOUND);
            }
            if exercise_name.is_none() {
                exercise_name = name;
            }
        } else if exercise_name.as_deref().map(str::trim).filter(|s| !s.is_empty()).is_none() {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let start_date = payload.start_date.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let target_date = payload.target_date.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(d) = start_date {
        if !is_valid_date(d) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(d) = target_date {
        if !is_valid_date(d) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let (Some(s), Some(t)) = (start_date, target_date) {
        if s > t {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(v) = payload.start_value {
        if !v.is_finite() {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(v) = payload.target_value {
        if !v.is_finite() {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if payload.range_low.is_some() != payload.range_high.is_some() {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let (Some(lo), Some(hi)) = (payload.range_low, payload.range_high) {
        if !lo.is_finite() || !hi.is_finite() || lo >= hi {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let has_range = payload.range_low.is_some() && payload.range_high.is_some();
    if payload.target_value.is_none() && !has_range && metric_type != "custom" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let tolerance_percent = payload.tolerance_percent.unwrap_or(10.0);
    if !tolerance_percent.is_finite() || !(0.0..=100.0).contains(&tolerance_percent) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if metric_type == "exercise_nrm" {
        let rt = payload.rep_target.unwrap_or(0);
        if !(1..=20).contains(&rt) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let unit = clean_opt(payload.unit.clone());
    let notes = clean_opt(payload.notes.clone());
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let exercise_id = if payload.exercise_id.is_some() {
        payload.exercise_id
    } else if is_exercise_metric(metric_type) {
        exercise_name.as_deref().and_then(|name| {
            conn.query_row(
                "SELECT id FROM exercises WHERE lower(name) = lower(?1) LIMIT 1",
                [name],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .ok()
            .flatten()
        })
    } else {
        None
    };
    let mut start_value = payload.start_value;
    if start_value.is_none() && metric_type != "custom" {
        let probe = GoalRow {
            id: 0,
            workspace_id,
            client_id,
            created_by: Some(authed.id),
            title: title.to_string(),
            category: category.to_string(),
            metric_type: metric_type.to_string(),
            exercise_id,
            exercise_name: exercise_name.clone(),
            rep_target: payload.rep_target,
            start_value: None,
            target_value: payload.target_value,
            range_low: payload.range_low,
            range_high: payload.range_high,
            tolerance_percent,
            unit: unit.clone(),
            start_date: start_date.map(str::to_string),
            target_date: target_date.map(str::to_string),
            status: "active".to_string(),
            completed_at: None,
            achieved_value: None,
            notes: notes.clone(),
            created_at: String::new(),
            updated_at: String::new(),
        };
        let current = compute_goal_current_value(&conn, &probe)?;
        match current {
            Some(v) => start_value = Some(v),
            None => return Err(StatusCode::BAD_REQUEST),
        }
    }
    let start_date_value: String = match start_date {
        Some(d) => d.to_string(),
        None => conn
            .query_row("SELECT date('now')", [], |r| r.get(0))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
    };
    conn.execute(
        "INSERT INTO client_goals (workspace_id, client_id, created_by, title, category, metric_type, exercise_id, exercise_name, rep_target, start_value, target_value, range_low, range_high, tolerance_percent, unit, start_date, target_date, notes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        rusqlite::params![
            workspace_id,
            client_id,
            authed.id,
            title,
            category,
            metric_type,
            exercise_id,
            &exercise_name,
            payload.rep_target,
            start_value,
            payload.target_value,
            payload.range_low,
            payload.range_high,
            tolerance_percent,
            &unit,
            &start_date_value,
            target_date,
            &notes,
        ],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let id = conn.last_insert_rowid();
    let row = load_goal(&conn, Some(workspace_id), client_id, id)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(goal_to_response(&conn, row, true)?)))
}

async fn conn_exercise_name(state: &AppState, exercise_id: i64) -> Option<String> {
    let conn = state.db.lock().await;
    conn.query_row("SELECT name FROM exercises WHERE id = ?1", [exercise_id], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
}

#[derive(Deserialize)]
struct UpdateClientGoalRequest {
    title: Option<String>,
    start_value: Option<f64>,
    target_value: Option<f64>,
    range_low: Option<f64>,
    range_high: Option<f64>,
    tolerance_percent: Option<f64>,
    unit: Option<String>,
    start_date: Option<String>,
    target_date: Option<String>,
    status: Option<String>,
    notes: Option<String>,
}

async fn update_client_goal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id, goal_id)): Path<(i64, i64, i64)>,
    Json(payload): Json<UpdateClientGoalRequest>,
) -> Result<Json<ClientGoalResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let Some(mut row) = load_goal(&conn, Some(workspace_id), client_id, goal_id)? else {
        return Err(StatusCode::NOT_FOUND);
    };
    if let Some(title) = payload.title.as_deref() {
        let title = title.trim();
        if title.is_empty() || title.len() > 200 {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.title = title.to_string();
    }
    if let Some(v) = payload.start_value {
        if !v.is_finite() {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.start_value = Some(v);
    }
    if let Some(v) = payload.target_value {
        if !v.is_finite() {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.target_value = Some(v);
    }
    if let Some(v) = payload.range_low {
        if !v.is_finite() {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.range_low = Some(v);
    }
    if let Some(v) = payload.range_high {
        if !v.is_finite() {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.range_high = Some(v);
    }
    if (row.range_low.is_some() != row.range_high.is_some())
        || matches!((row.range_low, row.range_high), (Some(lo), Some(hi)) if lo >= hi)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(tol) = payload.tolerance_percent {
        if !tol.is_finite() || !(0.0..=100.0).contains(&tol) {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.tolerance_percent = tol;
    }
    if let Some(date) = payload.start_date {
        let trimmed = date.trim();
        if !trimmed.is_empty() && !is_valid_date(trimmed) {
            return Err(StatusCode::BAD_REQUEST);
        }
        if !trimmed.is_empty() {
            row.start_date = Some(trimmed.to_string());
        }
    }
    if let Some(unit) = payload.unit {
        row.unit = clean_opt(Some(unit));
    }
    if let Some(date) = payload.target_date {
        let trimmed = date.trim();
        if !trimmed.is_empty() && !is_valid_date(trimmed) {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.target_date = if trimmed.is_empty() { None } else { Some(trimmed.to_string()) };
    }
    if let Some(notes) = payload.notes {
        row.notes = clean_opt(Some(notes));
    }
    if let Some(status) = payload.status.as_deref() {
        if !matches!(status, "active" | "completed" | "abandoned" | "archived") {
            return Err(StatusCode::BAD_REQUEST);
        }
        row.status = status.to_string();
        if status == "completed" {
            let current = compute_goal_current_value(&conn, &row)?;
            row.achieved_value = current;
            row.completed_at = Some(
                conn.query_row("SELECT datetime('now')", [], |r| r.get::<_, String>(0))
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            );
        } else if status == "active" {
            row.completed_at = None;
            row.achieved_value = None;
        }
    }
    conn.execute(
        "UPDATE client_goals SET title=?1, start_value=?2, target_value=?3, range_low=?4, range_high=?5, tolerance_percent=?6, unit=?7, start_date=?8, target_date=?9, status=?10, completed_at=?11, achieved_value=?12, notes=?13, updated_at=datetime('now') WHERE id=?14",
        (
            &row.title,
            row.start_value,
            row.target_value,
            row.range_low,
            row.range_high,
            row.tolerance_percent,
            &row.unit,
            &row.start_date,
            &row.target_date,
            &row.status,
            &row.completed_at,
            row.achieved_value,
            &row.notes,
            row.id,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let updated = load_goal(&conn, Some(workspace_id), client_id, goal_id)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(goal_to_response(&conn, updated, true)?))
}

async fn delete_client_goal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id, goal_id)): Path<(i64, i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    let changed = conn
        .execute(
            "DELETE FROM client_goals WHERE id = ?1 AND workspace_id = ?2 AND client_id = ?3",
            (goal_id, workspace_id, client_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if changed == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Weekly check-ins (client form + coach review)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct WeeklyCheckinRequest {
    week_start: Option<String>,
    weight: Option<f64>,
    body_fat: Option<f64>,
    energy: Option<i64>,
    sleep: Option<i64>,
    wins: Option<String>,
    blockers: Option<String>,
    notes: Option<String>,
}

#[derive(Serialize)]
struct WeeklyCheckinResponse {
    id: i64,
    user_id: i64,
    week_start: String,
    weight: Option<f64>,
    body_fat: Option<f64>,
    energy: Option<i64>,
    sleep: Option<i64>,
    wins: Option<String>,
    blockers: Option<String>,
    notes: Option<String>,
    created_at: String,
    updated_at: String,
}

const WEEKLY_CHECKIN_COLS: &str = "id, user_id, week_start, weight, body_fat, energy, sleep, wins, blockers, notes, created_at, updated_at";

fn weekly_checkin_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WeeklyCheckinResponse> {
    Ok(WeeklyCheckinResponse {
        id: row.get(0)?,
        user_id: row.get(1)?,
        week_start: row.get(2)?,
        weight: row.get(3)?,
        body_fat: row.get(4)?,
        energy: row.get(5)?,
        sleep: row.get(6)?,
        wins: row.get(7)?,
        blockers: row.get(8)?,
        notes: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

fn list_weekly_checkins_for(conn: &rusqlite::Connection, user_id: i64) -> Result<Vec<WeeklyCheckinResponse>, StatusCode> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {WEEKLY_CHECKIN_COLS} FROM weekly_checkins WHERE user_id = ?1 ORDER BY week_start DESC LIMIT 52"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([user_id], weekly_checkin_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(rows)
}

async fn list_my_weekly_checkins(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<WeeklyCheckinResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    Ok(Json(list_weekly_checkins_for(&conn, authed.id)?))
}

async fn save_my_weekly_checkin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<WeeklyCheckinRequest>,
) -> Result<(StatusCode, Json<WeeklyCheckinResponse>), ApiError> {
    let conn = state.db.lock().await;
    let authed = extract_auth_user(&headers, &conn)
        .map_err(|_| db_error())?
        .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let week_start = match payload.week_start.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => {
            if !is_valid_date(d) {
                return Err(api_error(StatusCode::BAD_REQUEST, "week_start must be YYYY-MM-DD"));
            }
            d.to_string()
        }
        None => conn.query_row("SELECT date('now')", [], |r| r.get::<_, String>(0)).map_err(|_| db_error())?,
    };
    for v in [payload.weight, payload.body_fat].into_iter().flatten() {
        if !v.is_finite() {
            return Err(api_error(StatusCode::BAD_REQUEST, "Values must be finite numbers"));
        }
    }
    for v in [payload.energy, payload.sleep].into_iter().flatten() {
        if !(1..=5).contains(&v) {
            return Err(api_error(StatusCode::BAD_REQUEST, "energy/sleep must be 1-5"));
        }
    }
    let wins = clean_opt(payload.wins);
    let blockers = clean_opt(payload.blockers);
    let notes = clean_opt(payload.notes);
    if payload.weight.is_none()
        && payload.body_fat.is_none()
        && payload.energy.is_none()
        && payload.sleep.is_none()
        && wins.is_none()
        && blockers.is_none()
        && notes.is_none()
    {
        return Err(api_error(StatusCode::BAD_REQUEST, "Add at least one check-in field"));
    }
    conn.execute(
        "INSERT INTO weekly_checkins (user_id, week_start, weight, body_fat, energy, sleep, wins, blockers, notes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(user_id, week_start) DO UPDATE SET
            weight = excluded.weight, body_fat = excluded.body_fat,
            energy = excluded.energy, sleep = excluded.sleep,
            wins = excluded.wins, blockers = excluded.blockers,
            notes = excluded.notes, updated_at = datetime('now')",
        rusqlite::params![
            authed.id,
            &week_start,
            payload.weight,
            payload.body_fat,
            payload.energy,
            payload.sleep,
            &wins,
            &blockers,
            &notes,
        ],
    )
    .map_err(|_| db_error())?;
    let row = conn
        .query_row(
            &format!("SELECT {WEEKLY_CHECKIN_COLS} FROM weekly_checkins WHERE user_id = ?1 AND week_start = ?2"),
            (authed.id, &week_start),
            weekly_checkin_from_row,
        )
        .map_err(|_| db_error())?;
    Ok((StatusCode::CREATED, Json(row)))
}

async fn list_client_weekly_checkins(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
) -> Result<Json<Vec<WeeklyCheckinResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    Ok(Json(list_weekly_checkins_for(&conn, client_id)?))
}

// ---------------------------------------------------------------------------
// Behavioral consistency scorecard (client actions: showing up, finishing, logging)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ConsistencyQuery {
    start: Option<String>,
    end: Option<String>,
    user_id: Option<i64>,
}

#[derive(Serialize)]
struct ConsistencyDay {
    date: String,
    sessions: i64,
    completed_sets: i64,
}

#[derive(Serialize)]
struct ConsistencyResponse {
    start_date: String,
    end_date: String,
    workout_days: i64,
    active_weeks: i64,
    total_weeks: i64,
    sessions_logged: i64,
    sessions_finished: i64,
    assigned_total: i64,
    assigned_completed: i64,
    blocks_total: i64,
    blocks_done: i64,
    sets_total: i64,
    sets_completed: i64,
    sets_filled: i64,
    notes_sessions: i64,
    checkin_sessions: i64,
    metrics_entries: i64,
    weeks_with_metrics: i64,
    target_reps_total: i64,
    target_reps_hit: i64,
    target_weight_total: i64,
    target_weight_hit: i64,
    days: Vec<ConsistencyDay>,
}

fn parse_target_range(raw: &str) -> Option<(f64, f64, bool)> {
    let lower = raw.trim().to_lowercase();
    if lower.is_empty() || lower.contains("rpe") || lower.contains('%') {
        return None;
    }
    let nums: Vec<f64> = lower
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    if nums.is_empty() {
        return None;
    }
    let is_seconds = (lower.contains('s') || lower.contains("sec")) && !lower.contains("rep");
    let lo = nums[0];
    let hi = nums.get(1).copied().unwrap_or(lo);
    Some((lo.min(hi), lo.max(hi), is_seconds))
}

fn parse_target_weight_range(raw: &str) -> Option<(f64, f64)> {
    let lower = raw.trim().to_lowercase();
    if lower.is_empty() || lower.contains("rpe") || lower.contains('%') || lower.contains("bodyweight") {
        return None;
    }
    let nums: Vec<f64> = lower
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    if nums.is_empty() {
        return None;
    }
    let lo = nums[0];
    let hi = nums.get(1).copied().unwrap_or(lo);
    Some((lo.min(hi), lo.max(hi)))
}

fn compute_consistency(
    conn: &rusqlite::Connection,
    target_user_id: i64,
    start: &str,
    end: &str,
) -> Result<ConsistencyResponse, StatusCode> {
    let mut sessions_logged = 0i64;
    let mut sessions_finished = 0i64;
    let mut notes_sessions = 0i64;
    let mut checkin_sessions = 0i64;
    let mut day_map: std::collections::BTreeMap<String, (i64, i64)> = std::collections::BTreeMap::new();
    let mut earliest_session: Option<String> = None;
    {
        let mut stmt = conn
            .prepare(
                "SELECT s.id, s.session_date, s.finished_at, s.notes, s.readiness_sleep, s.readiness_energy,
                        s.readiness_stress, s.readiness_mood, s.goal
                 FROM sessions s
                 WHERE s.user_id = ?1 AND s.archived_at IS NULL
                   AND s.session_date IS NOT NULL AND s.session_date >= ?2 AND s.session_date <= ?3
                 ORDER BY s.session_date, s.id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((target_user_id, start, end), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        for row in rows {
            let (_id, date, finished, notes, sleep, energy, stress, mood, goal) =
                row.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            sessions_logged += 1;
            if finished.is_some() {
                sessions_finished += 1;
            }
            if notes.as_deref().map(str::trim).is_some_and(|n| !n.is_empty()) {
                notes_sessions += 1;
            }
            if sleep.is_some() || energy.is_some() || stress.is_some() || mood.is_some() || goal.is_some() {
                checkin_sessions += 1;
            }
            if earliest_session.as_deref().map_or(true, |d| date.as_str() < d) {
                earliest_session = Some(date.clone());
            }
            let entry = day_map.entry(date).or_insert((0, 0));
            entry.0 += 1;
        }
        let mut completed_stmt = conn
            .prepare(
                "SELECT s.session_date, COUNT(*)
                 FROM sets st
                 JOIN blocks b ON b.id = st.block_id
                 JOIN sessions s ON s.id = b.session_id
                 WHERE s.user_id = ?1 AND s.archived_at IS NULL AND b.archived_at IS NULL
                   AND COALESCE(st.completed,0) = 1
                   AND s.session_date IS NOT NULL AND s.session_date >= ?2 AND s.session_date <= ?3
                 GROUP BY s.session_date",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let counts = completed_stmt
            .query_map((target_user_id, start, end), |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        for row in counts {
            let (date, completed_sets) = row.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let entry = day_map.entry(date).or_insert((0, 0));
            entry.1 += completed_sets;
        }
    }

    let mut blocks_total = 0i64;
    let mut blocks_done = 0i64;
    let mut sets_total = 0i64;
    let mut sets_completed = 0i64;
    let mut sets_filled = 0i64;
    let mut target_reps_total = 0i64;
    let mut target_reps_hit = 0i64;
    let mut target_weight_total = 0i64;
    let mut target_weight_hit = 0i64;
    {
        let mut stmt = conn
            .prepare(
                "SELECT b.id, b.target_reps, b.target_weight,
                        st.id, st.completed, st.weight, st.reps, st.duration_sec, st.distance_m, st.calories
                 FROM blocks b
                 JOIN sessions s ON s.id = b.session_id
                 LEFT JOIN sets st ON st.block_id = b.id
                 WHERE s.user_id = ?1 AND s.archived_at IS NULL AND b.archived_at IS NULL
                   AND s.session_date IS NOT NULL AND s.session_date >= ?2 AND s.session_date <= ?3
                 ORDER BY b.id, st.id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((target_user_id, start, end), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<f64>>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                    r.get::<_, Option<f64>>(8)?,
                    r.get::<_, Option<f64>>(9)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let mut current_block: Option<i64> = None;
        let mut rep_target: Option<(f64, f64, bool)> = None;
        let mut weight_target: Option<(f64, f64)> = None;
        let mut block_had_completed = false;

        for row in rows {
            let (
                block_id,
                target_reps_raw,
                target_weight_raw,
                set_id,
                completed,
                weight,
                reps,
                duration,
                distance,
                calories,
            ) = row.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if current_block != Some(block_id) {
                if current_block.is_some() && block_had_completed {
                    blocks_done += 1;
                }
                current_block = Some(block_id);
                block_had_completed = false;
                blocks_total += 1;
                rep_target = target_reps_raw.as_deref().and_then(parse_target_range);
                weight_target = target_weight_raw.as_deref().and_then(parse_target_weight_range);
            }
            if set_id.is_none() {
                continue;
            }
            sets_total += 1;
            let is_completed = completed.unwrap_or(0) == 1;
            if !is_completed {
                continue;
            }
            sets_completed += 1;
            block_had_completed = true;
            let is_filled = weight.is_some_and(|w| w > 0.0)
                || reps.is_some_and(|r| r > 0)
                || duration.is_some()
                || distance.is_some()
                || calories.is_some();
            if is_filled {
                sets_filled += 1;
            }
            if let Some((lo, hi, is_seconds)) = rep_target {
                target_reps_total += 1;
                let hit = if is_seconds {
                    duration.map(|d| d as f64 >= lo && d as f64 <= hi).unwrap_or(false)
                } else {
                    reps.map(|r| r as f64 >= lo && r as f64 <= hi).unwrap_or(false)
                };
                if hit {
                    target_reps_hit += 1;
                }
            }
            if let Some((lo, hi)) = weight_target {
                target_weight_total += 1;
                if weight.is_some_and(|w| w >= lo - 0.01 && w <= hi + 0.01) {
                    target_weight_hit += 1;
                }
            }
        }
        if current_block.is_some() && block_had_completed {
            blocks_done += 1;
        }
    }

    // Assignments scheduled in the period.
    let mut assigned_total = 0i64;
    let mut assigned_completed = 0i64;
    {
        let mut stmt = conn
            .prepare("SELECT scheduled_date, start_date, end_date, completed_at FROM workout_assignments WHERE client_id = ?1 AND archived_at IS NULL")
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([target_user_id], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        for (scheduled, start_d, end_d, completed_at) in rows {
            let in_period = if let Some(d) = scheduled.as_deref() {
                d >= start && d <= end
            } else if let Some(sd) = start_d.as_deref() {
                let ed = end_d.as_deref().unwrap_or(sd);
                sd <= end && ed >= start
            } else {
                false
            };
            if in_period {
                assigned_total += 1;
                if completed_at.is_some() {
                    assigned_completed += 1;
                }
            }
        }
    }

    // Body metric logging consistency.
    let mut metrics_entries = 0i64;
    let mut weeks_with_metrics_set: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut earliest_metric: Option<String> = None;
    {
        let mut stmt = conn
            .prepare(
                "SELECT recorded_on, strftime('%Y-%W', recorded_on)
                 FROM body_metrics WHERE user_id = ?1 AND recorded_on >= ?2 AND recorded_on <= ?3",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((target_user_id, start, end), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        for row in rows {
            let (date, week) = row.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            metrics_entries += 1;
            if earliest_metric.as_deref().map_or(true, |d| date.as_str() < d) {
                earliest_metric = Some(date.clone());
            }
            if date.len() >= 10 {
                if let Some(week) = week {
                    weeks_with_metrics_set.insert(week);
                }
            }
        }
    }

    let workout_days = day_map.len() as i64;
    // Active weeks from session days.
    let mut active_weeks_set: std::collections::HashSet<String> = std::collections::HashSet::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT strftime('%Y-%W', s.session_date)
                 FROM sessions s
                 WHERE s.user_id = ?1 AND s.archived_at IS NULL
                   AND s.session_date IS NOT NULL AND s.session_date >= ?2 AND s.session_date <= ?3",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((target_user_id, start, end), |r| r.get::<_, Option<String>>(0))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        for row in rows {
            if let Some(week) = row.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)? {
                active_weeks_set.insert(week);
            }
        }
    }
    let earliest_activity = match (&earliest_session, &earliest_metric) {
        (Some(a), Some(b)) => Some(if a <= b { a.clone() } else { b.clone() }),
        (Some(a), None) => Some(a.clone()),
        (None, Some(b)) => Some(b.clone()),
        (None, None) => None,
    };
    let total_weeks: i64 = if sessions_logged == 0 && metrics_entries == 0 {
        0
    } else {
        let eff_start = earliest_activity.as_deref().unwrap_or(start).max(start);
        conn.query_row(
            "SELECT MAX(1, CAST((julianday(?2) - julianday(?1)) / 7.0 AS INTEGER) + 1)",
            (eff_start, end),
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .unwrap_or(0)
    };

    let days: Vec<ConsistencyDay> = day_map
        .into_iter()
        .map(|(date, (sessions, completed_sets))| ConsistencyDay {
            date,
            sessions,
            completed_sets,
        })
        .collect();

    Ok(ConsistencyResponse {
        start_date: start.to_string(),
        end_date: end.to_string(),
        workout_days,
        active_weeks: active_weeks_set.len() as i64,
        total_weeks,
        sessions_logged,
        sessions_finished,
        assigned_total,
        assigned_completed,
        blocks_total,
        blocks_done,
        sets_total,
        sets_completed,
        sets_filled,
        notes_sessions,
        checkin_sessions,
        metrics_entries,
        weeks_with_metrics: weeks_with_metrics_set.len() as i64,
        target_reps_total,
        target_reps_hit,
        target_weight_total,
        target_weight_hit,
        days,
    })
}

async fn my_consistency(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ConsistencyQuery>,
) -> Result<Json<ConsistencyResponse>, ApiError> {
    let start = query.start.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("1970-01-01");
    let end = query.end.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("");
    if !is_valid_date(start) || (!end.is_empty() && !is_valid_date(end)) {
        return Err(api_error(StatusCode::BAD_REQUEST, "start and end must be YYYY-MM-DD"));
    }
    let conn = state.db.lock().await;
    let user = extract_auth_user(&headers, &conn)
        .map_err(|_| db_error())?
        .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let end_date = if end.is_empty() {
        conn.query_row("SELECT date('now')", [], |r| r.get::<_, String>(0))
            .map_err(|_| db_error())?
    } else {
        end.to_string()
    };
    let target = user.id;
    let resp = compute_consistency(&conn, target, start, &end_date).map_err(|_| db_error())?;
    Ok(Json(resp))
}

async fn client_consistency(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
    Query(query): Query<ConsistencyQuery>,
) -> Result<Json<ConsistencyResponse>, ApiError> {
    let start = query.start.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("1970-01-01");
    let end = query.end.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("");
    if !is_valid_date(start) || (!end.is_empty() && !is_valid_date(end)) {
        return Err(api_error(StatusCode::BAD_REQUEST, "start and end must be YYYY-MM-DD"));
    }
    let conn = state.db.lock().await;
    let user = extract_auth_user(&headers, &conn)
        .map_err(|_| db_error())?
        .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    require_workspace_client(&conn, workspace_id, client_id, user.id).map_err(|s| {
        if s == StatusCode::FORBIDDEN {
            api_error(StatusCode::FORBIDDEN, "Not allowed to view this client")
        } else {
            db_error()
        }
    })?;
    let end_date = if end.is_empty() {
        conn.query_row("SELECT date('now')", [], |r| r.get::<_, String>(0))
            .map_err(|_| db_error())?
    } else {
        end.to_string()
    };
    let resp = compute_consistency(&conn, client_id, start, &end_date).map_err(|_| db_error())?;
    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// DEXA scan import (generic CSV parse + private scan records)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Default)]
struct DexaScanDraft {
    scan_date: Option<String>,
    weight: Option<f64>,
    body_fat_pct: Option<f64>,
    lean_mass: Option<f64>,
    fat_mass: Option<f64>,
    bmc: Option<f64>,
    visceral_fat: Option<f64>,
    visceral_fat_unit: Option<String>,
    bone_density: Option<f64>,
    t_score: Option<f64>,
    z_score: Option<f64>,
    mass_unit: Option<String>,
    source: Option<String>,
    raw_filename: Option<String>,
    notes: Option<String>,
}

#[derive(Serialize)]
struct DexaParseResponse {
    scans: Vec<DexaScanDraft>,
    headers: Vec<String>,
    mapped_fields: Vec<String>,
}

fn dexa_normalize_header(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn dexa_field_for_header(norm: &str) -> Option<&'static str> {
    let aliases: &[(&str, &[&str])] = &[
        ("scan_date", &["scan date", "date", "test date", "scan date time", "measurement date", "exam date", "scan date yyyy mm dd", "date of scan"]),
        ("weight", &["weight", "total mass", "total body mass", "total weight", "body mass", "weight lb", "weight kg", "total mass lb", "total mass kg"]),
        ("body_fat_pct", &["body fat", "body fat pct", "body fat percent", "percent body fat", "fat percent", "fat pct", "pbf", "body fat percentage", "total body fat", "body fat total"]),
        ("lean_mass", &["lean mass", "total lean mass", "lean tissue", "lean body mass", "lean mass lb", "lean mass kg", "total lean tissue"]),
        ("fat_mass", &["fat mass", "total fat mass", "fat tissue", "fat mass lb", "fat mass kg", "total fat tissue"]),
        ("bmc", &["bmc", "bone mineral content", "bone mass", "total bmc"]),
        ("visceral_fat", &["visceral fat", "visceral adipose tissue", "vat", "vat mass", "visceral fat mass", "visceral fat area", "visceral adipose tissue mass", "visceral fat volume", "vat volume", "vat area"]),
        ("bone_density", &["bone density", "bmd", "bone mineral density", "total bmd", "total body bmd"]),
        ("t_score", &["t score", "t score total", "total t score"]),
        ("z_score", &["z score", "z score total", "total z score"]),
    ];
    for (field, names) in aliases {
        if names.iter().any(|n| *n == norm) {
            return Some(field);
        }
    }
    if norm.starts_with("weight") && (norm.contains("lb") || norm.contains("kg") || norm == "weight") {
        return Some("weight");
    }
    if norm.contains("body fat") && (norm.contains("%") || norm.contains("percent") || norm.contains("pct")) {
        return Some("body_fat_pct");
    }
    if norm == "vat" || norm.starts_with("vat ") || (norm.contains("visceral") && (norm.contains("fat") || norm.contains("adipose"))) {
        return Some("visceral_fat");
    }
    if norm.contains("lean") && norm.contains("mass") {
        return Some("lean_mass");
    }
    if norm.contains("fat") && norm.contains("mass") {
        return Some("fat_mass");
    }
    if norm.contains("bone") && norm.contains("density") {
        return Some("bone_density");
    }
    if norm == "bmd" {
        return Some("bone_density");
    }
    None
}

fn parse_loose_number(raw: &str) -> Option<f64> {
    let cleaned = raw.trim().replace(',', "");
    if cleaned.is_empty() {
        return None;
    }
    let chars: Vec<char> = cleaned.chars().collect();
    let mut start: Option<usize> = None;
    let mut end = 0usize;
    for (i, c) in chars.iter().enumerate() {
        let ok = c.is_ascii_digit() || *c == '.' || (*c == '-' && start.is_none());
        if ok {
            if start.is_none() {
                start = Some(i);
            }
            end = i + 1;
        } else if start.is_some() {
            break;
        }
    }
    start.and_then(|s| chars[s..end].iter().collect::<String>().parse::<f64>().ok())
}

fn normalize_dexa_date(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    for fmt in ["%Y-%m-%d", "%Y/%m/%d", "%m/%d/%Y", "%d/%m/%Y", "%d-%m-%Y", "%m-%d-%Y", "%b %d, %Y", "%B %d, %Y"] {
        if let Ok(d) = chrono::NaiveDate::parse_from_str(t, fmt) {
            return Some(d.format("%Y-%m-%d").to_string());
        }
    }
    if let Some(first) = t.split_whitespace().next() {
        if let Ok(d) = chrono::NaiveDate::parse_from_str(first, "%Y-%m-%d") {
            return Some(d.format("%Y-%m-%d").to_string());
        }
    }
    None
}

fn dexa_set_field(draft: &mut DexaScanDraft, field: &str, value: &str) {
    let v = value.trim();
    if v.is_empty() {
        return;
    }
    match field {
        "scan_date" => {
            if let Some(d) = normalize_dexa_date(v) {
                draft.scan_date = Some(d);
            }
        }
        "weight" => draft.weight = parse_loose_number(v),
        "body_fat_pct" => draft.body_fat_pct = parse_loose_number(v),
        "lean_mass" => draft.lean_mass = parse_loose_number(v),
        "fat_mass" => draft.fat_mass = parse_loose_number(v),
        "bmc" => draft.bmc = parse_loose_number(v),
        "visceral_fat" => {
            draft.visceral_fat = parse_loose_number(v);
            let lower = v.to_lowercase();
            if lower.contains("cm") {
                draft.visceral_fat_unit = Some("cm²".to_string());
            } else if lower.contains("g") && !lower.contains("kg") {
                draft.visceral_fat_unit = Some("g".to_string());
            } else if lower.contains("kg") {
                draft.visceral_fat_unit = Some("kg".to_string());
            } else if lower.contains("lb") {
                draft.visceral_fat_unit = Some("lb".to_string());
            }
        }
        "bone_density" => draft.bone_density = parse_loose_number(v),
        "t_score" => draft.t_score = parse_loose_number(v),
        "z_score" => draft.z_score = parse_loose_number(v),
        _ => {}
    }
}

fn parse_dexa_csv(text: &str, raw_filename: Option<&str>) -> Result<DexaParseResponse, ApiError> {
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(api_error(StatusCode::BAD_REQUEST, "CSV file is empty"));
    }
    let first_line = trimmed.lines().next().unwrap_or("");
    let delimiter = if first_line.matches('\t').count() > first_line.matches(',').count() {
        b'\t'
    } else if first_line.matches(';').count() > first_line.matches(',').count() {
        b';'
    } else {
        b','
    };
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(trimmed.as_bytes());
    let headers_raw: Vec<String> = reader
        .headers()
        .map_err(|e| api_error(StatusCode::BAD_REQUEST, &format!("Invalid CSV header: {e}")))?
        .iter()
        .map(|h| h.trim().to_string())
        .collect();
    let headers_norm: Vec<String> = headers_raw.iter().map(|h| dexa_normalize_header(h)).collect();
    let mapped: Vec<Option<&'static str>> = headers_norm.iter().map(|h| dexa_field_for_header(h)).collect();
    let mut mapped_fields: Vec<String> = mapped.iter().flatten().map(|s| s.to_string()).collect();
    mapped_fields.sort();
    mapped_fields.dedup();

    let records: Vec<csv::StringRecord> = reader
        .records()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| api_error(StatusCode::BAD_REQUEST, &format!("Invalid CSV row: {e}")))?;
    if records.is_empty() {
        return Err(api_error(StatusCode::BAD_REQUEST, "CSV has no data rows"));
    }
    let mut unit_kg = false;
    let mut unit_lb = false;
    for (i, h) in headers_norm.iter().enumerate() {
        if mapped.get(i).copied().flatten().is_some_and(|f| matches!(f, "weight" | "lean_mass" | "fat_mass" | "bmc")) {
            if h.contains("kg") {
                unit_kg = true;
            }
            if h.contains("lb") || h.contains("pound") {
                unit_lb = true;
            }
        }
    }
    let mass_unit = if unit_kg && !unit_lb { "kg" } else { "lb" }.to_string();

    let mut scans: Vec<DexaScanDraft> = Vec::new();
    for rec in &records {
        let mut draft = DexaScanDraft {
            mass_unit: Some(mass_unit.clone()),
            source: Some("CSV".to_string()),
            raw_filename: raw_filename.map(|s| s.to_string()),
            ..Default::default()
        };
        for (i, field) in mapped.iter().enumerate() {
            if let Some(field) = field {
                if let Some(cell) = rec.get(i) {
                    dexa_set_field(&mut draft, field, cell);
                }
            }
        }
        let has_metric = draft.scan_date.is_some()
            || draft.weight.is_some()
            || draft.body_fat_pct.is_some()
            || draft.lean_mass.is_some()
            || draft.fat_mass.is_some()
            || draft.bmc.is_some()
            || draft.visceral_fat.is_some()
            || draft.bone_density.is_some()
            || draft.t_score.is_some()
            || draft.z_score.is_some();
        if has_metric {
            scans.push(draft);
        }
    }

    // Fallback: metric/value vertical export (rows like "Body Fat %, 20.5").
    if scans.is_empty() && headers_raw.len() >= 2 {
        let mut draft = DexaScanDraft {
            mass_unit: Some(mass_unit.clone()),
            source: Some("CSV".to_string()),
            raw_filename: raw_filename.map(|s| s.to_string()),
            ..Default::default()
        };
        let mut any = false;
        for rec in &records {
            let key = rec.get(0).unwrap_or("").trim().to_string();
            let val = rec.get(1).unwrap_or("").trim().to_string();
            if key.is_empty() || val.is_empty() {
                continue;
            }
            let norm = dexa_normalize_header(&key);
            if let Some(field) = dexa_field_for_header(&norm) {
                dexa_set_field(&mut draft, field, &val);
                any = true;
                if !mapped_fields.iter().any(|f| f == field) {
                    mapped_fields.push(field.to_string());
                }
            }
        }
        if any {
            mapped_fields.sort();
            mapped_fields.dedup();
            scans.push(draft);
        }
    }

    if mapped_fields.is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "No recognized DEXA fields in this CSV. Expected headers like date, weight, body fat %, lean mass, fat mass, VAT, bone density.",
        ));
    }
    if scans.is_empty() {
        return Err(api_error(StatusCode::BAD_REQUEST, "No DEXA scan rows found in CSV"));
    }
    Ok(DexaParseResponse {
        scans,
        headers: headers_raw,
        mapped_fields,
    })
}

async fn parse_my_dexa_csv(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<StdQuery>,
    body: String,
) -> Result<Json<DexaParseResponse>, ApiError> {
    enforce_rate_limit(&state, &headers, "dexa_parse", 20)?;
    {
        let conn = state.db.lock().await;
        extract_auth_user(&headers, &conn)
            .map_err(|_| db_error())?
            .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    }
    let filename = query.name.as_deref().map(str::trim).filter(|s| !s.is_empty());
    Ok(Json(parse_dexa_csv(&body, filename)?))
}

#[derive(Deserialize)]
struct StdQuery {
    name: Option<String>,
}

#[derive(Deserialize)]
struct CreateDexaScansRequest {
    scans: Vec<DexaScanDraft>,
}

#[derive(Serialize)]
struct DexaScanResponse {
    id: i64,
    scan_date: String,
    weight: Option<f64>,
    body_fat_pct: Option<f64>,
    lean_mass: Option<f64>,
    fat_mass: Option<f64>,
    bmc: Option<f64>,
    visceral_fat: Option<f64>,
    visceral_fat_unit: Option<String>,
    bone_density: Option<f64>,
    t_score: Option<f64>,
    z_score: Option<f64>,
    mass_unit: String,
    source: Option<String>,
    raw_filename: Option<String>,
    notes: Option<String>,
    created_at: String,
}

const DEXA_SCAN_COLUMNS: &str = "id, scan_date, weight, body_fat_pct, lean_mass, fat_mass, bmc, visceral_fat, visceral_fat_unit, bone_density, t_score, z_score, mass_unit, source, raw_filename, notes, created_at";

fn dexa_scan_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DexaScanResponse> {
    Ok(DexaScanResponse {
        id: row.get(0)?,
        scan_date: row.get(1)?,
        weight: row.get(2)?,
        body_fat_pct: row.get(3)?,
        lean_mass: row.get(4)?,
        fat_mass: row.get(5)?,
        bmc: row.get(6)?,
        visceral_fat: row.get(7)?,
        visceral_fat_unit: row.get(8)?,
        bone_density: row.get(9)?,
        t_score: row.get(10)?,
        z_score: row.get(11)?,
        mass_unit: row.get(12)?,
        source: row.get(13)?,
        raw_filename: row.get(14)?,
        notes: row.get(15)?,
        created_at: row.get(16)?,
    })
}

fn list_dexa_scans_for(conn: &rusqlite::Connection, user_id: i64) -> Result<Vec<DexaScanResponse>, StatusCode> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {DEXA_SCAN_COLUMNS} FROM dexa_scans WHERE user_id = ?1 ORDER BY scan_date DESC, id DESC"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([user_id], dexa_scan_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(rows)
}

async fn list_my_dexa_scans(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<DexaScanResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    Ok(Json(list_dexa_scans_for(&conn, authed.id)?))
}

async fn create_my_dexa_scans(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateDexaScansRequest>,
) -> Result<(StatusCode, Json<Vec<DexaScanResponse>>), ApiError> {
    if payload.scans.is_empty() {
        return Err(api_error(StatusCode::BAD_REQUEST, "No scans to save"));
    }
    let authed = {
        let conn = state.db.lock().await;
        extract_auth_user(&headers, &conn)
            .map_err(|_| db_error())?
            .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?
    };
    let today: String = {
        let conn = state.db.lock().await;
        conn.query_row("SELECT date('now')", [], |r| r.get(0))
            .map_err(|_| db_error())?
    };
    let mut saved_ids: Vec<i64> = Vec::new();
    {
        let conn = state.db.lock().await;
        for scan in payload.scans {
            let scan_date = scan
                .scan_date
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&today)
                .to_string();
            if !is_valid_date(&scan_date) {
                return Err(api_error(StatusCode::BAD_REQUEST, "scan_date must be YYYY-MM-DD"));
            }
            let unit = scan.mass_unit.as_deref().unwrap_or("lb").trim().to_lowercase();
            if unit != "lb" && unit != "kg" {
                return Err(api_error(StatusCode::BAD_REQUEST, "mass_unit must be lb or kg"));
            }
            let nums = [
                scan.weight,
                scan.body_fat_pct,
                scan.lean_mass,
                scan.fat_mass,
                scan.bmc,
                scan.visceral_fat,
                scan.bone_density,
                scan.t_score,
                scan.z_score,
            ];
            if nums.iter().flatten().any(|v| !v.is_finite()) {
                return Err(api_error(StatusCode::BAD_REQUEST, "All metric values must be finite numbers"));
            }
            if nums.iter().all(|v| v.is_none()) {
                return Err(api_error(StatusCode::BAD_REQUEST, "A scan needs at least one metric value"));
            }
            conn.execute(
                "INSERT INTO dexa_scans (user_id, scan_date, weight, body_fat_pct, lean_mass, fat_mass, bmc, visceral_fat, visceral_fat_unit, bone_density, t_score, z_score, mass_unit, source, raw_filename, notes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                rusqlite::params![
                    authed.id,
                    &scan_date,
                    scan.weight,
                    scan.body_fat_pct,
                    scan.lean_mass,
                    scan.fat_mass,
                    scan.bmc,
                    scan.visceral_fat,
                    scan.visceral_fat_unit.as_deref(),
                    scan.bone_density,
                    scan.t_score,
                    scan.z_score,
                    unit,
                    scan.source.as_deref().unwrap_or("CSV"),
                    scan.raw_filename.as_deref(),
                    scan.notes.as_deref(),
                ],
            )
            .map_err(|_| db_error())?;
            saved_ids.push(conn.last_insert_rowid());
        }
        let _ = check_goal_events(&state, &conn, authed.id, Some(authed.id), None, None, true);
    }
    let conn = state.db.lock().await;
    let all = list_dexa_scans_for(&conn, authed.id).map_err(|_| db_error())?;
    let saved: Vec<DexaScanResponse> = all.into_iter().filter(|s| saved_ids.contains(&s.id)).collect();
    Ok((StatusCode::CREATED, Json(saved)))
}

async fn delete_my_dexa_scan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let changed = conn
        .execute("DELETE FROM dexa_scans WHERE id = ?1 AND user_id = ?2", (id, authed.id))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if changed == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn list_client_dexa_scans(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((workspace_id, client_id)): Path<(i64, i64)>,
) -> Result<Json<Vec<DexaScanResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    require_workspace_client(&conn, workspace_id, client_id, authed.id)?;
    Ok(Json(list_dexa_scans_for(&conn, client_id)?))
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
    session_type: String,
    group_size: i64,
    currency: String,
}

#[derive(Deserialize)]
struct CreateTrainerPlanRequest {
    name: String,
    sessions_per_week: i64,
    price_cents: i64,
    billing_interval: Option<String>,
    session_type: Option<String>,
    group_size: Option<i64>,
}

#[derive(Deserialize)]
struct UpdateTrainerPlanRequest {
    name: Option<String>,
    sessions_per_week: Option<i64>,
    price_cents: Option<i64>,
    billing_interval: Option<String>,
    session_type: Option<String>,
    group_size: Option<i64>,
    active: Option<bool>,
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
    stripe_customer_id: Option<String>,
    stripe_subscription_id: Option<String>,
    stripe_checkout_session_id: Option<String>,
    cancel_at_period_end: bool,
    current_period_end: Option<String>,
    billing_method: String,
    currency: String,
    billing_period_start: Option<String>,
    billing_period_end: Option<String>,
    next_invoice_date: Option<String>,
}

#[derive(Deserialize)]
struct CreateSubscriptionRequest {
    plan_id: i64,
    client_id: i64,
    discount_percent: Option<f64>,
    discount_cents: Option<i64>,
    ends_at: Option<String>,
    billing_method: Option<String>,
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

fn add_billing_period(date: NaiveDate, interval: &str) -> NaiveDate {
    if interval == "weekly" {
        date + chrono::Duration::days(7)
    } else {
        date.checked_add_months(chrono::Months::new(1))
            .unwrap_or_else(|| date + chrono::Duration::days(30))
    }
}

#[derive(Serialize, Clone)]
struct TaxSettingsResponse {
    tax_label: String,
    tax_rate_percent: f64,
    tax_inclusive: bool,
    tax_number: String,
    business_name: String,
    business_email: String,
    business_phone: String,
    business_address: String,
}

#[derive(Deserialize)]
struct UpdateTaxSettingsRequest {
    tax_label: Option<String>,
    tax_rate_percent: Option<f64>,
    tax_inclusive: Option<bool>,
    tax_number: Option<String>,
    business_name: Option<String>,
    business_email: Option<String>,
    business_phone: Option<String>,
    business_address: Option<String>,
}

fn load_tax_settings(conn: &rusqlite::Connection, trainer_id: i64) -> TaxSettingsResponse {
    conn.query_row(
        "SELECT COALESCE(ts.tax_label, ''), COALESCE(ts.tax_rate_percent, 0),
                COALESCE(ts.tax_inclusive, 0), COALESCE(ts.tax_number, ''),
                COALESCE(NULLIF(ts.business_name, ''), u.name, ''),
                COALESCE(NULLIF(ts.business_email, ''), u.email, ''),
                COALESCE(NULLIF(ts.business_phone, ''), COALESCE(u.phone, ''), ''),
                COALESCE(ts.business_address, '')
         FROM users u LEFT JOIN trainer_tax_settings ts ON ts.trainer_id = u.id
         WHERE u.id = ?1",
        [trainer_id],
        |r| {
            Ok(TaxSettingsResponse {
                tax_label: r.get(0)?,
                tax_rate_percent: r.get(1)?,
                tax_inclusive: r.get::<_, i64>(2)? != 0,
                tax_number: r.get(3)?,
                business_name: r.get(4)?,
                business_email: r.get(5)?,
                business_phone: r.get(6)?,
                business_address: r.get(7)?,
            })
        },
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or(TaxSettingsResponse {
        tax_label: String::new(),
        tax_rate_percent: 0.0,
        tax_inclusive: false,
        tax_number: String::new(),
        business_name: String::new(),
        business_email: String::new(),
        business_phone: String::new(),
        business_address: String::new(),
    })
}

async fn get_tax_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<TaxSettingsResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !user_is_coach(&conn, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(Json(load_tax_settings(&conn, authed.id)))
}

async fn update_tax_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateTaxSettingsRequest>,
) -> Result<Json<TaxSettingsResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !user_is_coach(&conn, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut current = load_tax_settings(&conn, authed.id);
    if let Some(v) = payload.tax_label {
        current.tax_label = v.trim().to_string();
    }
    if let Some(v) = payload.tax_rate_percent {
        if !v.is_finite() || !(0.0..=100.0).contains(&v) {
            return Err(StatusCode::BAD_REQUEST);
        }
        current.tax_rate_percent = v;
    }
    if let Some(v) = payload.tax_inclusive {
        current.tax_inclusive = v;
    }
    if let Some(v) = payload.tax_number {
        current.tax_number = v.trim().to_string();
    }
    if let Some(v) = payload.business_name {
        current.business_name = v.trim().to_string();
    }
    if let Some(v) = payload.business_email {
        current.business_email = v.trim().to_string();
    }
    if let Some(v) = payload.business_phone {
        current.business_phone = v.trim().to_string();
    }
    if let Some(v) = payload.business_address {
        current.business_address = v.trim().to_string();
    }
    conn.execute(
        "INSERT INTO trainer_tax_settings
            (trainer_id, tax_label, tax_rate_percent, tax_inclusive, tax_number,
             business_name, business_email, business_phone, business_address, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, datetime('now'))
         ON CONFLICT(trainer_id) DO UPDATE SET
            tax_label = excluded.tax_label,
            tax_rate_percent = excluded.tax_rate_percent,
            tax_inclusive = excluded.tax_inclusive,
            tax_number = excluded.tax_number,
            business_name = excluded.business_name,
            business_email = excluded.business_email,
            business_phone = excluded.business_phone,
            business_address = excluded.business_address,
            updated_at = datetime('now')",
        rusqlite::params![
            authed.id,
            &current.tax_label,
            current.tax_rate_percent,
            if current.tax_inclusive { 1 } else { 0 },
            &current.tax_number,
            &current.business_name,
            &current.business_email,
            &current.business_phone,
            &current.business_address,
        ],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(load_tax_settings(&conn, authed.id)))
}

#[derive(Serialize)]
struct ApplyTaxResponse {
    updated: i64,
    tax_cents_added: i64,
}

async fn apply_tax_to_open_invoices(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApplyTaxResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    if !user_is_coach(&conn, authed.id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
    {
        return Err(api_error(StatusCode::FORBIDDEN, "Only trainers can update invoices"));
    }
    let tax = load_tax_settings(&conn, authed.id);
    if !tax.tax_rate_percent.is_finite() || !(0.0..=100.0).contains(&tax.tax_rate_percent) {
        return Err(api_error(StatusCode::BAD_REQUEST, "Tax rate must be 0-100%"));
    }
    let rows: Vec<(i64, i64, i64, i64, Option<String>)> = {
        let mut stmt = conn
            .prepare(
                "SELECT id, subtotal_cents, discount_cents, amount_paid_cents, due_date
                 FROM billing_invoices
                 WHERE trainer_id = ?1 AND status IN ('unpaid', 'partial', 'overdue', 'open')
                 ORDER BY id",
            )
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        let rows = stmt
            .query_map([authed.id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        rows
    };
    let mut updated = 0i64;
    let mut tax_cents_added = 0i64;
    for (id, subtotal, discount, paid, due_date) in rows {
        let taxable = (subtotal - discount).max(0);
        if taxable <= 0 {
            continue;
        }
        let (tax_cents, total) =
            compute_tax_cents(taxable, tax.tax_rate_percent, tax.tax_inclusive);
        let status = manual_invoice_status(total, paid, due_date.as_deref());
        conn.execute(
            "UPDATE billing_invoices
             SET amount_cents = ?1, tax_rate_percent = ?2, tax_label = ?3, tax_number = ?4,
                 tax_inclusive = ?5, tax_cents = ?6, status = ?7,
                 seller_name = ?8, seller_email = ?9, seller_phone = ?10, seller_address = ?11
             WHERE id = ?12",
            rusqlite::params![
                total,
                tax.tax_rate_percent,
                if tax.tax_label.is_empty() { None } else { Some(tax.tax_label.as_str()) },
                if tax.tax_number.is_empty() { None } else { Some(tax.tax_number.as_str()) },
                if tax.tax_inclusive { 1 } else { 0 },
                tax_cents,
                status,
                if tax.business_name.is_empty() { None } else { Some(tax.business_name.as_str()) },
                if tax.business_email.is_empty() { None } else { Some(tax.business_email.as_str()) },
                if tax.business_phone.is_empty() { None } else { Some(tax.business_phone.as_str()) },
                if tax.business_address.is_empty() { None } else { Some(tax.business_address.as_str()) },
                id,
            ],
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        updated += 1;
        tax_cents_added += tax_cents;
    }
    Ok(Json(ApplyTaxResponse {
        updated,
        tax_cents_added,
    }))
}

fn compute_tax_cents(taxable_cents: i64, rate_percent: f64, inclusive: bool) -> (i64, i64) {
    if rate_percent <= 0.0 {
        return (0, taxable_cents);
    }
    if inclusive {
        let tax = ((taxable_cents as f64) * rate_percent / (100.0 + rate_percent)).round() as i64;
        (tax, taxable_cents)
    } else {
        let tax = ((taxable_cents as f64) * rate_percent / 100.0).round() as i64;
        (tax, taxable_cents + tax)
    }
}

fn insert_invoice_line_item(
    conn: &rusqlite::Connection,
    invoice_id: i64,
    description: &str,
    quantity: f64,
    unit_amount_cents: i64,
    amount_cents: i64,
    kind: &str,
) -> Result<(), StatusCode> {
    conn.execute(
        "INSERT INTO invoice_line_items
            (invoice_id, description, quantity, unit_amount_cents, amount_cents, kind)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (
            invoice_id,
            description,
            quantity,
            unit_amount_cents,
            amount_cents,
            kind,
        ),
    )
    .map(|_| ())
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn create_cycle_invoice(
    conn: &rusqlite::Connection,
    subscription_id: i64,
    plan_name: &str,
    period_start: &str,
    period_end: &str,
    currency: &str,
    due_date: &str,
) -> Result<Option<i64>, StatusCode> {
    let reference = format!("sub-{subscription_id}-{period_start}");
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM billing_invoices WHERE stripe_invoice_id = ?1",
            [&reference],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if existing.is_some() {
        return Ok(None);
    }
    let sub_row: Option<(i64, i64, i64, i64, f64)> = conn
        .query_row(
            "SELECT trainer_id, client_id, base_price_cents, final_price_cents, discount_percent
             FROM subscriptions WHERE id = ?1",
            [subscription_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((trainer_id, client_id, base_price_cents, final_price_cents, discount_percent)) = sub_row
    else {
        return Ok(None);
    };
    let subtotal_cents = base_price_cents.max(final_price_cents);
    let discount_cents = (subtotal_cents - final_price_cents).max(0);
    let taxable_cents = final_price_cents;
    let tax = load_tax_settings(conn, trainer_id);
    let (tax_cents, total_cents) =
        compute_tax_cents(taxable_cents, tax.tax_rate_percent, tax.tax_inclusive);
    let description = format!("{plan_name} ({period_start} to {period_end})");
    conn.execute(
        "INSERT INTO billing_invoices
            (trainer_id, client_id, subscription_id, stripe_invoice_id, amount_cents, currency,
             status, due_date, description, kind, period_start, period_end, amount_paid_cents,
             subtotal_cents, discount_cents, tax_rate_percent, tax_label, tax_number, tax_inclusive, tax_cents,
             seller_name, seller_email, seller_phone, seller_address)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'unpaid', ?7, ?8, 'subscription', ?9, ?10, 0,
                 ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
        rusqlite::params![
            trainer_id,
            client_id,
            subscription_id,
            &reference,
            total_cents,
            currency,
            due_date,
            &description,
            period_start,
            period_end,
            subtotal_cents,
            discount_cents,
            tax.tax_rate_percent,
            if tax.tax_label.is_empty() { None } else { Some(tax.tax_label.as_str()) },
            if tax.tax_number.is_empty() { None } else { Some(tax.tax_number.as_str()) },
            if tax.tax_inclusive { 1 } else { 0 },
            tax_cents,
            if tax.business_name.is_empty() { None } else { Some(tax.business_name.as_str()) },
            if tax.business_email.is_empty() { None } else { Some(tax.business_email.as_str()) },
            if tax.business_phone.is_empty() { None } else { Some(tax.business_phone.as_str()) },
            if tax.business_address.is_empty() { None } else { Some(tax.business_address.as_str()) },
        ],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let invoice_id = conn.last_insert_rowid();
    let number = format!("INV-{invoice_id:04}");
    conn.execute(
        "UPDATE billing_invoices SET invoice_number = ?1 WHERE id = ?2",
        (&number, invoice_id),
    )
    .ok();
    insert_invoice_line_item(
        conn,
        invoice_id,
        &description,
        1.0,
        subtotal_cents,
        subtotal_cents,
        "plan",
    )?;
    if discount_cents > 0 {
        let label = if discount_percent > 0.0 {
            format!("Discount ({}%)", discount_percent)
        } else {
            "Discount".to_string()
        };
        insert_invoice_line_item(
            conn,
            invoice_id,
            &label,
            1.0,
            -discount_cents,
            -discount_cents,
            "discount",
        )?;
    }
    let _ = apply_client_credit(conn, trainer_id, client_id);
    Ok(Some(invoice_id))
}

fn roll_due_subscription_invoices(conn: &rusqlite::Connection) -> Result<(), StatusCode> {
    let rows: Vec<(
        i64,
        i64,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        i64,
        String,
        String,
        Option<String>,
    )> = {
        let mut stmt = conn
            .prepare(
                "SELECT s.id, s.trainer_id, s.billing_interval, s.started_at,
                        s.billing_period_start, s.billing_period_end, s.next_invoice_date,
                        s.final_price_cents, s.currency, p.name, s.ends_at
                 FROM subscriptions s JOIN trainer_plans p ON p.id = s.plan_id
                 WHERE s.status IN ('active', 'paused') ORDER BY s.id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    for (
        sub_id,
        trainer_id,
        interval,
        started_at,
        cur_start,
        cur_end,
        next_invoice,
        amount,
        currency,
        plan_name,
        ends_at,
    ) in rows
    {
        let tz = user_timezone(conn, trainer_id);
        let today = local_today_for_tz(tz);
        let parse_opt_date = |value: Option<String>| {
            value.and_then(|s| {
                let slice = s.get(..10).unwrap_or(s.as_str());
                NaiveDate::parse_from_str(slice, "%Y-%m-%d").ok()
            })
        };
        let _ = &started_at;
        let mut period_start = parse_opt_date(cur_start).unwrap_or(today);
        let mut period_end = parse_opt_date(cur_end)
            .unwrap_or_else(|| add_billing_period(period_start, &interval));
        let mut next_date = next_invoice
            .unwrap_or_else(|| period_end.format("%Y-%m-%d").to_string());
        let _ = conn.execute(
            "UPDATE subscriptions SET billing_period_start = ?1, billing_period_end = ?2,
                    next_invoice_date = ?3
             WHERE id = ?4 AND (billing_period_start IS NULL OR billing_period_end IS NULL OR next_invoice_date IS NULL)",
            (
                period_start.format("%Y-%m-%d").to_string(),
                period_end.format("%Y-%m-%d").to_string(),
                &next_date,
                sub_id,
            ),
        );
        let active: String = conn
            .query_row("SELECT status FROM subscriptions WHERE id = ?1", [sub_id], |r| r.get(0))
            .unwrap_or_else(|_| "active".to_string());
        if active != "active" {
            continue;
        }
        let _ = create_cycle_invoice(
            conn,
            sub_id,
            &plan_name,
            &period_start.format("%Y-%m-%d").to_string(),
            &period_end.format("%Y-%m-%d").to_string(),
            &currency,
            &period_start.format("%Y-%m-%d").to_string(),
        );
        let end_limit = ends_at
            .as_deref()
            .and_then(|d| NaiveDate::parse_from_str(d.get(..10).unwrap_or(d), "%Y-%m-%d").ok());
        let mut guard = 0;
        while next_date.as_str() <= today.format("%Y-%m-%d").to_string().as_str() && guard < 24 {
            guard += 1;
            if let Some(limit) = end_limit {
                if next_date.as_str() > limit.format("%Y-%m-%d").to_string().as_str() {
                    break;
                }
            }
            period_start = add_billing_period(period_start, &interval);
            period_end = add_billing_period(period_end, &interval);
            next_date = period_end.format("%Y-%m-%d").to_string();
            let _ = conn.execute(
                "UPDATE subscriptions SET billing_period_start = ?1, billing_period_end = ?2,
                        next_invoice_date = ?3 WHERE id = ?4",
                (
                    period_start.format("%Y-%m-%d").to_string(),
                    period_end.format("%Y-%m-%d").to_string(),
                    &next_date,
                    sub_id,
                ),
            );
            let _ = create_cycle_invoice(
                conn,
                sub_id,
                &plan_name,
                &period_start.format("%Y-%m-%d").to_string(),
                &period_end.format("%Y-%m-%d").to_string(),
                &currency,
                &period_start.format("%Y-%m-%d").to_string(),
            );
        }
    }
    Ok(())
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
        session_type: row.get(8)?,
        group_size: row.get(9)?,
        currency: row.get(10)?,
    })
}

const TRAINER_PLAN_COLUMNS: &str =
    "id, trainer_id, name, sessions_per_week, price_cents, billing_interval, active, created_at, session_type, group_size, currency";

async fn create_trainer_plan(
    State(state): State<AppState>,
    Path(trainer_id): Path<i64>,
    Json(payload): Json<CreateTrainerPlanRequest>,
) -> Result<(StatusCode, Json<TrainerPlanResponse>), StatusCode> {
    let name = payload.name.trim();
    let billing_interval = payload.billing_interval.as_deref().unwrap_or("monthly");
    let session_type = payload.session_type.as_deref().unwrap_or("one_on_one");
    let group_size = payload.group_size.unwrap_or(1);

    if name.is_empty()
        || payload.sessions_per_week <= 0
        || payload.price_cents < 0
        || (billing_interval != "weekly" && billing_interval != "monthly")
        || (session_type != "one_on_one" && session_type != "group")
        || !(1..=50).contains(&group_size)
    {
        return Err(StatusCode::BAD_REQUEST);
    }

    let conn = state.db.lock().await;
    require_role(&conn, trainer_id, "trainer")?;

    let currency = user_currency(&conn, trainer_id).to_lowercase();
    conn.execute(
        "INSERT INTO trainer_plans (trainer_id, name, sessions_per_week, price_cents, billing_interval, session_type, group_size, currency) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        (trainer_id, name, payload.sessions_per_week, payload.price_cents, billing_interval, session_type, group_size, &currency),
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

async fn update_trainer_plan(
    State(state): State<AppState>,
    Path(plan_id): Path<i64>,
    Json(payload): Json<UpdateTrainerPlanRequest>,
) -> Result<Json<TrainerPlanResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let existing = conn
        .query_row(
            &format!("SELECT {TRAINER_PLAN_COLUMNS} FROM trainer_plans WHERE id = ?1"),
            [plan_id],
            trainer_plan_from_row,
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let name = payload.name.unwrap_or(existing.name);
    let sessions_per_week = payload.sessions_per_week.unwrap_or(existing.sessions_per_week);
    let price_cents = payload.price_cents.unwrap_or(existing.price_cents);
    let billing_interval = payload.billing_interval.unwrap_or(existing.billing_interval);
    let session_type = payload.session_type.unwrap_or(existing.session_type);
    let group_size = payload.group_size.unwrap_or(existing.group_size);
    let active = payload.active.unwrap_or(existing.active);
    if name.trim().is_empty()
        || sessions_per_week <= 0
        || price_cents < 0
        || (billing_interval != "weekly" && billing_interval != "monthly")
        || (session_type != "one_on_one" && session_type != "group")
        || !(1..=50).contains(&group_size)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    conn.execute(
        "UPDATE trainer_plans SET name = ?1, sessions_per_week = ?2, price_cents = ?3,
                billing_interval = ?4, session_type = ?5, group_size = ?6, active = ?7
         WHERE id = ?8",
        (
            name.trim(),
            sessions_per_week,
            price_cents,
            &billing_interval,
            &session_type,
            group_size,
            if active { 1 } else { 0 },
            plan_id,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let updated = conn
        .query_row(
            &format!("SELECT {TRAINER_PLAN_COLUMNS} FROM trainer_plans WHERE id = ?1"),
            [plan_id],
            trainer_plan_from_row,
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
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
               AND strftime('%Y-%W', w.created_at) = strftime('%Y-%W', 'now')) AS used_this_week,
           s.stripe_customer_id, s.stripe_subscription_id, s.stripe_checkout_session_id,
           s.cancel_at_period_end, s.current_period_end, s.billing_method, s.currency,
           s.billing_period_start, s.billing_period_end, s.next_invoice_date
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
        stripe_customer_id: row.get(14)?,
        stripe_subscription_id: row.get(15)?,
        stripe_checkout_session_id: row.get(16)?,
        cancel_at_period_end: row.get::<_, i64>(17)? != 0,
        current_period_end: row.get(18)?,
        billing_method: row.get(19)?,
        currency: row.get(20)?,
        billing_period_start: row.get(21)?,
        billing_period_end: row.get(22)?,
        next_invoice_date: row.get(23)?,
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
    let plan: Option<(i64, i64, i64, String, i64, String)> = conn
        .query_row(
            "SELECT trainer_id, sessions_per_week, price_cents, billing_interval, active, currency FROM trainer_plans WHERE id = ?1",
            [payload.plan_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((trainer_id, sessions_per_week, base_price_cents, billing_interval, active, plan_currency)) = plan
    else {
        return Err(StatusCode::NOT_FOUND);
    };
    if active == 0 {
        return Err(StatusCode::BAD_REQUEST);
    }

    // Client must exist and be actively coached by the plan's trainer.
    if !user_exists(&conn, payload.client_id)? {
        return Err(StatusCode::NOT_FOUND);
    }
    let can_assign = can_coach_user(&conn, trainer_id, payload.client_id)?
        || conn
            .query_row(
                "SELECT 1 FROM workspace_members c
                 JOIN workspace_members t ON t.workspace_id = c.workspace_id
                 JOIN workspaces w ON w.id = c.workspace_id
                 WHERE c.user_id = ?2 AND c.role = 'client' AND c.status IN ('pending', 'active')
                   AND t.user_id = ?1 AND t.role IN ('owner', 'coach') AND t.status = 'active'
                   AND w.kind IN ('coaching', 'gym') LIMIT 1",
                (trainer_id, payload.client_id),
                |_| Ok(()),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .is_some();
    if !can_assign {
        return Err(StatusCode::FORBIDDEN);
    }

    let final_price_cents =
        compute_final_price_cents(base_price_cents, discount_percent, discount_cents)?;

    let ends_at = payload
        .ends_at
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty());
    let billing_method = payload.billing_method.as_deref().unwrap_or("cash");
    if !matches!(billing_method, "stripe" | "cash" | "etransfer" | "other") {
        return Err(StatusCode::BAD_REQUEST);
    }

    conn.execute(
        "INSERT INTO subscriptions (plan_id, trainer_id, client_id, sessions_per_week, base_price_cents, discount_percent, discount_cents, final_price_cents, billing_interval, status, ends_at, billing_method, currency)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'active', ?10, ?11, ?12)",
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
            billing_method,
            &plan_currency,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let subscription_id = conn.last_insert_rowid();
    let trainer_tz = user_timezone(&conn, trainer_id);
    let cycle_start = local_today_for_tz(trainer_tz);
    let cycle_end = add_billing_period(cycle_start, &billing_interval);
    let cycle_start_str = cycle_start.format("%Y-%m-%d").to_string();
    let cycle_end_str = cycle_end.format("%Y-%m-%d").to_string();
    conn.execute(
        "UPDATE subscriptions SET billing_period_start = ?1, billing_period_end = ?2,
                next_invoice_date = ?3 WHERE id = ?4",
        (&cycle_start_str, &cycle_end_str, &cycle_end_str, subscription_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let plan_name: String = conn
        .query_row(
            "SELECT name FROM trainer_plans WHERE id = ?1",
            [payload.plan_id],
            |r| r.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = create_cycle_invoice(
        &conn,
        subscription_id,
        &plan_name,
        &cycle_start_str,
        &cycle_end_str,
        &plan_currency,
        &cycle_start_str,
    )?;
    let created = load_subscription(&conn, subscription_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((StatusCode::CREATED, Json(created)))
}

async fn list_subscriptions(
    State(state): State<AppState>,
    Query(query): Query<ListSubscriptionsQuery>,
) -> Result<Json<Vec<SubscriptionResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let _ = roll_due_subscription_invoices(&conn);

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

// --- Trainer-connected Stripe billing (Trainerize-style) --------------------

#[derive(Serialize)]
struct PaymentSettingsResponse {
    configured: bool,
    publishable_key: String,
    secret_key_last4: String,
    webhook_configured: bool,
}

#[derive(Deserialize)]
struct UpdatePaymentSettingsRequest {
    stripe_secret_key: Option<String>,
    stripe_publishable_key: Option<String>,
    stripe_webhook_secret: Option<String>,
}

fn load_payment_settings(
    conn: &rusqlite::Connection,
    trainer_id: i64,
) -> (String, String, String) {
    conn.query_row(
        "SELECT stripe_secret_key, stripe_publishable_key, stripe_webhook_secret
         FROM trainer_payment_settings WHERE trainer_id = ?1",
        [trainer_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or_default()
}

fn payment_settings_response(secret: &str, publishable: &str, webhook: &str) -> PaymentSettingsResponse {
    let last4 = if secret.len() > 4 {
        secret[secret.len() - 4..].to_string()
    } else if secret.is_empty() {
        String::new()
    } else {
        secret.to_string()
    };
    PaymentSettingsResponse {
        configured: !secret.trim().is_empty(),
        publishable_key: publishable.to_string(),
        secret_key_last4: last4,
        webhook_configured: !webhook.trim().is_empty(),
    }
}

async fn get_payment_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<PaymentSettingsResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !user_is_coach(&conn, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let (secret, publishable, webhook) = load_payment_settings(&conn, authed.id);
    Ok(Json(payment_settings_response(&secret, &publishable, &webhook)))
}

async fn update_payment_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UpdatePaymentSettingsRequest>,
) -> Result<Json<PaymentSettingsResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !user_is_coach(&conn, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let (mut secret, mut publishable, mut webhook) = load_payment_settings(&conn, authed.id);
    if let Some(v) = payload.stripe_secret_key {
        secret = v.trim().to_string();
    }
    if let Some(v) = payload.stripe_publishable_key {
        publishable = v.trim().to_string();
    }
    if let Some(v) = payload.stripe_webhook_secret {
        webhook = v.trim().to_string();
    }
    conn.execute(
        "INSERT INTO trainer_payment_settings
            (trainer_id, stripe_secret_key, stripe_publishable_key, stripe_webhook_secret, updated_at)
         VALUES (?1, ?2, ?3, ?4, datetime('now'))
         ON CONFLICT(trainer_id) DO UPDATE SET
            stripe_secret_key = excluded.stripe_secret_key,
            stripe_publishable_key = excluded.stripe_publishable_key,
            stripe_webhook_secret = excluded.stripe_webhook_secret,
            updated_at = datetime('now')",
        (authed.id, &secret, &publishable, &webhook),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(payment_settings_response(&secret, &publishable, &webhook)))
}

fn stripe_encode(params: &[(&str, String)]) -> String {
    let mut serializer = form_urlencoded::Serializer::new(String::new());
    for (key, value) in params {
        serializer.append_pair(key, value);
    }
    serializer.finish()
}

async fn stripe_request(
    method: reqwest::Method,
    secret_key: &str,
    path: &str,
    params: Option<&[(&str, String)]>,
) -> Result<serde_json::Value, String> {
    let client = reqwest::Client::new();
    let url = format!("https://api.stripe.com/v1{path}");
    let mut req = client.request(method, url).basic_auth(secret_key, Some(""));
    if let Some(params) = params {
        let body = stripe_encode(params);
        req = req
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let json: serde_json::Value =
        serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    if !status.is_success() {
        let msg = json
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|v| v.as_str())
            .unwrap_or(&text)
            .to_string();
        return Err(msg);
    }
    Ok(json)
}

fn unix_to_stored_datetime(value: i64) -> Option<String> {
    Utc.timestamp_opt(value, 0)
        .single()
        .map(|dt| dt.naive_utc().format("%Y-%m-%dT%H:%M:%S").to_string())
}

#[derive(Deserialize)]
struct BillingRedirectRequest {
    success_url: Option<String>,
    cancel_url: Option<String>,
    return_url: Option<String>,
    session_id: Option<String>,
}

#[derive(Serialize)]
struct CheckoutSessionResponse {
    url: String,
    session_id: String,
}

async fn create_subscription_checkout(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(subscription_id): Path<i64>,
    Json(payload): Json<BillingRedirectRequest>,
) -> Result<Json<CheckoutSessionResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn).map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let sub: Option<(i64, i64, i64, i64, String, String)> = conn
        .query_row(
            "SELECT s.trainer_id, s.client_id, s.final_price_cents, s.id, s.billing_interval, p.name
             FROM subscriptions s JOIN trainer_plans p ON p.id = s.plan_id WHERE s.id = ?1",
            [subscription_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let Some((trainer_id, client_id, final_price_cents, _, billing_interval, plan_name)) = sub else {
        return Err(api_error(StatusCode::NOT_FOUND, "Subscription not found"));
    };
    if authed.id != trainer_id && authed.id != client_id {
        return Err(api_error(StatusCode::FORBIDDEN, "Not allowed"));
    }
    let (secret, _, _) = load_payment_settings(&conn, trainer_id);
    if secret.trim().is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Trainer has not connected Stripe yet (Settings → Payments).",
        ));
    }
    let client_email: String = conn
        .query_row("SELECT email FROM users WHERE id = ?1", [client_id], |r| r.get(0))
        .unwrap_or_default();
    let base = std::env::var("GYM_NOTE_PUBLIC_URL").unwrap_or_else(|_| "http://localhost:3000".to_string());
    let success_url = payload.success_url.unwrap_or_else(|| base.clone());
    let cancel_url = payload.cancel_url.unwrap_or_else(|| base.clone());
    let plan_name_for_stripe = plan_name.clone();
    let base_url = "";
    let _ = base_url;
    let params = vec![
        ("mode", "subscription".to_string()),
        ("success_url", success_url),
        ("cancel_url", cancel_url),
        ("client_reference_id", subscription_id.to_string()),
        ("customer_email", client_email),
        ("metadata[subscription_id]", subscription_id.to_string()),
        ("subscription_data[metadata][subscription_id]", subscription_id.to_string()),
        ("line_items[0][quantity]", "1".to_string()),
        ("line_items[0][price_data][currency]", user_currency(&conn, trainer_id).to_lowercase()),
        ("line_items[0][price_data][unit_amount]", final_price_cents.to_string()),
        ("line_items[0][price_data][product_data][name]", plan_name_for_stripe),
        (
            "line_items[0][price_data][recurring][interval]",
            if billing_interval == "weekly" { "week".to_string() } else { "month".to_string() },
        ),
    ];
    let created = stripe_request(reqwest::Method::POST, &secret, "/checkout/sessions", Some(&params))
        .await
        .map_err(|msg| api_error(StatusCode::BAD_REQUEST, &format!("Stripe error: {msg}")))?;
    let session_id = created
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let url = created
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    if url.is_empty() || session_id.is_empty() {
        return Err(api_error(StatusCode::BAD_GATEWAY, "Stripe did not return a checkout URL"));
    }
    conn.execute(
        "UPDATE subscriptions SET stripe_checkout_session_id = ?1 WHERE id = ?2",
        (&session_id, subscription_id),
    )
    .ok();
    Ok(Json(CheckoutSessionResponse { url, session_id }))
}

async fn create_subscription_portal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(subscription_id): Path<i64>,
    Json(payload): Json<BillingRedirectRequest>,
) -> Result<Json<CheckoutSessionResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn).map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let sub: Option<(i64, i64, Option<String>)> = conn
        .query_row(
            "SELECT trainer_id, client_id, stripe_customer_id FROM subscriptions WHERE id = ?1",
            [subscription_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let Some((trainer_id, client_id, customer_id)) = sub else {
        return Err(api_error(StatusCode::NOT_FOUND, "Subscription not found"));
    };
    if authed.id != trainer_id && authed.id != client_id {
        return Err(api_error(StatusCode::FORBIDDEN, "Not allowed"));
    }
    let Some(customer_id) = customer_id.filter(|c| !c.is_empty()) else {
        return Err(api_error(StatusCode::BAD_REQUEST, "Client has not completed Stripe checkout yet."));
    };
    let (secret, _, _) = load_payment_settings(&conn, trainer_id);
    if secret.trim().is_empty() {
        return Err(api_error(StatusCode::BAD_REQUEST, "Trainer has not connected Stripe yet."));
    }
    let base = std::env::var("GYM_NOTE_PUBLIC_URL").unwrap_or_else(|_| "http://localhost:3000".to_string());
    let return_url = payload.return_url.unwrap_or(base);
    let params = vec![("customer", customer_id), ("return_url", return_url)];
    let created = stripe_request(reqwest::Method::POST, &secret, "/billing_portal/sessions", Some(&params))
        .await
        .map_err(|msg| api_error(StatusCode::BAD_REQUEST, &format!("Stripe error: {msg}")))?;
    let url = created.get("url").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    Ok(Json(CheckoutSessionResponse { url, session_id: String::new() }))
}

fn apply_stripe_subscription_object(
    conn: &rusqlite::Connection,
    subscription_id: i64,
    object: &serde_json::Value,
) {
    let stripe_status = object.get("status").and_then(|v| v.as_str()).unwrap_or("active");
    let mapped = match stripe_status {
        "active" | "trialing" => "active",
        "canceled" | "incomplete_expired" => "canceled",
        _ => "paused",
    };
    let cancel_at_period_end = object
        .get("cancel_at_period_end")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let period_end = object
        .get("current_period_end")
        .and_then(|v| v.as_i64())
        .and_then(unix_to_stored_datetime);
    let customer = object.get("customer").and_then(|v| v.as_str()).map(str::to_string);
    let stripe_sub = object.get("id").and_then(|v| v.as_str()).map(str::to_string);
    let _ = conn.execute(
        "UPDATE subscriptions SET status = ?1, cancel_at_period_end = ?2,
                current_period_end = COALESCE(?3, current_period_end),
                stripe_customer_id = COALESCE(?4, stripe_customer_id),
                stripe_subscription_id = COALESCE(?5, stripe_subscription_id)
         WHERE id = ?6",
        (
            mapped,
            if cancel_at_period_end { 1 } else { 0 },
            period_end,
            customer,
            stripe_sub,
            subscription_id,
        ),
    );
}

fn manual_invoice_status(amount: i64, paid: i64, due_date: Option<&str>) -> &'static str {
    if paid >= amount {
        "paid"
    } else {
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let overdue = due_date.is_some_and(|d| !d.is_empty() && d < today.as_str());
        if overdue {
            "overdue"
        } else if paid > 0 {
            "partial"
        } else {
            "unpaid"
        }
    }
}

fn load_billing_invoice_row(
    conn: &rusqlite::Connection,
    invoice_id: i64,
) -> Result<Option<BillingInvoiceRow>, StatusCode> {
    conn.query_row(
        "SELECT id, subscription_id, stripe_invoice_id, amount_cents, currency, status,
                hosted_invoice_url, pdf_url, period_start, period_end, paid_at, created_at,
                kind, invoice_number, due_date, description, notes, amount_paid_cents,
                subtotal_cents, discount_cents, tax_rate_percent, tax_label, tax_number,
                tax_inclusive, tax_cents
         FROM billing_invoices WHERE id = ?1",
        [invoice_id],
        |row| {
            Ok(BillingInvoiceRow {
                id: row.get(0)?,
                subscription_id: row.get(1)?,
                stripe_invoice_id: row.get(2)?,
                amount_cents: row.get(3)?,
                currency: row.get(4)?,
                status: row.get(5)?,
                hosted_invoice_url: row.get(6)?,
                pdf_url: row.get(7)?,
                period_start: row.get(8)?,
                period_end: row.get(9)?,
                paid_at: row.get(10)?,
                created_at: row.get(11)?,
                kind: row.get(12)?,
                invoice_number: row.get(13)?,
                due_date: row.get(14)?,
                description: row.get(15)?,
                notes: row.get(16)?,
                amount_paid_cents: row.get(17)?,
                subtotal_cents: row.get(18)?,
                discount_cents: row.get(19)?,
                tax_rate_percent: row.get(20)?,
                tax_label: row.get(21)?,
                tax_number: row.get(22)?,
                tax_inclusive: row.get::<_, i64>(23)? != 0,
                tax_cents: row.get(24)?,
            })
        },
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn can_assign_plan_to_client(
    conn: &rusqlite::Connection,
    trainer_id: i64,
    client_id: i64,
) -> Result<bool, StatusCode> {
    Ok(can_coach_user(conn, trainer_id, client_id)?
        || conn
            .query_row(
                "SELECT 1 FROM workspace_members c
                 JOIN workspace_members t ON t.workspace_id = c.workspace_id
                 JOIN workspaces w ON w.id = c.workspace_id
                 WHERE c.user_id = ?2 AND c.role = 'client' AND c.status IN ('pending', 'active')
                   AND t.user_id = ?1 AND t.role IN ('owner', 'coach') AND t.status = 'active'
                   AND w.kind IN ('coaching', 'gym') LIMIT 1",
                (trainer_id, client_id),
                |_| Ok(()),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .is_some())
}

#[derive(Deserialize)]
struct CreateInvoiceLineInput {
    description: String,
    quantity: Option<f64>,
    unit_amount_cents: Option<i64>,
    amount_cents: Option<i64>,
    kind: Option<String>,
}

#[derive(Deserialize)]
struct CreateManualInvoiceRequest {
    client_id: i64,
    subscription_id: Option<i64>,
    amount_cents: Option<i64>,
    description: Option<String>,
    notes: Option<String>,
    due_date: Option<String>,
    line_items: Option<Vec<CreateInvoiceLineInput>>,
    tax_rate_percent: Option<f64>,
    tax_label: Option<String>,
    tax_inclusive: Option<bool>,
}

async fn create_manual_invoice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateManualInvoiceRequest>,
) -> Result<Json<BillingInvoiceRow>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    if !user_is_coach(&conn, authed.id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
    {
        return Err(api_error(StatusCode::FORBIDDEN, "Only trainers can create invoices"));
    }
    if !user_exists(&conn, payload.client_id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
    {
        return Err(api_error(StatusCode::NOT_FOUND, "Client not found"));
    }
    let assignable = can_assign_plan_to_client(&conn, authed.id, payload.client_id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    if !assignable {
        return Err(api_error(StatusCode::FORBIDDEN, "Client is not connected to this trainer"));
    }
    if let Some(sub_id) = payload.subscription_id {
        let ok: Option<i64> = conn
            .query_row(
                "SELECT id FROM subscriptions WHERE id = ?1 AND trainer_id = ?2 AND client_id = ?3",
                (sub_id, authed.id, payload.client_id),
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        if ok.is_none() {
            return Err(api_error(StatusCode::BAD_REQUEST, "Subscription does not belong to this client/trainer"));
        }
    }
    let due_date = payload
        .due_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(d) = due_date.as_deref() {
        if !is_valid_date(d) {
            return Err(api_error(StatusCode::BAD_REQUEST, "due_date must be YYYY-MM-DD"));
        }
    }
    let due_date = due_date.or_else(|| {
        conn.query_row("SELECT date('now', '+7 days')", [], |r| r.get::<_, String>(0))
            .ok()
    });
    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let notes = payload
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut lines: Vec<(String, f64, i64, i64, String)> = Vec::new();
    if let Some(input_lines) = payload.line_items.as_ref().filter(|l| !l.is_empty()) {
        for line in input_lines {
            let desc = line.description.trim();
            if desc.is_empty() {
                return Err(api_error(StatusCode::BAD_REQUEST, "Line item description is required"));
            }
            let qty = line.quantity.unwrap_or(1.0);
            if !qty.is_finite() || qty <= 0.0 {
                return Err(api_error(StatusCode::BAD_REQUEST, "Line item quantity must be positive"));
            }
            let (unit, amount) = match (line.unit_amount_cents, line.amount_cents) {
                (Some(unit), _) => (unit, (qty * unit as f64).round() as i64),
                (None, Some(amount)) => ( ((amount as f64) / qty).round() as i64, amount),
                (None, None) => {
                    return Err(api_error(StatusCode::BAD_REQUEST, "Line item needs a unit price or amount"));
                }
            };
            let kind = line
                .kind
                .as_deref()
                .filter(|k| !k.trim().is_empty())
                .unwrap_or(if amount < 0 { "discount" } else { "ad_hoc" })
                .trim()
                .to_string();
            lines.push((desc.to_string(), qty, unit, amount, kind));
        }
    } else {
        let Some(amount) = payload.amount_cents else {
            return Err(api_error(StatusCode::BAD_REQUEST, "Amount or line items required"));
        };
        if amount <= 0 {
            return Err(api_error(StatusCode::BAD_REQUEST, "Amount must be positive"));
        }
        lines.push((
            description.clone().unwrap_or_else(|| "Coaching".to_string()),
            1.0,
            amount,
            amount,
            "ad_hoc".to_string(),
        ));
    }
    let subtotal_cents: i64 = lines.iter().map(|l| l.3.max(0)).sum();
    let discount_cents: i64 = lines.iter().map(|l| (-l.3).max(0)).sum();
    let taxable_cents = subtotal_cents - discount_cents;
    if taxable_cents <= 0 {
        return Err(api_error(StatusCode::BAD_REQUEST, "Invoice total must be positive"));
    }
    let mut tax = load_tax_settings(&conn, authed.id);
    if let Some(v) = payload.tax_rate_percent {
        if !v.is_finite() || !(0.0..=100.0).contains(&v) {
            return Err(api_error(StatusCode::BAD_REQUEST, "tax_rate_percent must be 0-100"));
        }
        tax.tax_rate_percent = v;
    }
    if let Some(v) = payload.tax_label {
        tax.tax_label = v.trim().to_string();
    }
    if let Some(v) = payload.tax_inclusive {
        tax.tax_inclusive = v;
    }
    let (tax_cents, total_cents) =
        compute_tax_cents(taxable_cents, tax.tax_rate_percent, tax.tax_inclusive);
    let manual_ref = format!("manual-{}", &generate_token()[..16]);
    let currency = user_currency(&conn, authed.id).to_lowercase();
    let invoice_description = description.or_else(|| Some(
        lines
            .iter()
            .map(|l| l.0.clone())
            .collect::<Vec<_>>()
            .join(", "),
    ));
    conn.execute(
        "INSERT INTO billing_invoices
            (trainer_id, client_id, subscription_id, stripe_invoice_id, amount_cents, currency,
             status, due_date, description, notes, kind, amount_paid_cents,
             subtotal_cents, discount_cents, tax_rate_percent, tax_label, tax_number, tax_inclusive, tax_cents,
             seller_name, seller_email, seller_phone, seller_address)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'unpaid', ?7, ?8, ?9, 'manual', 0,
                 ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
        rusqlite::params![
            authed.id,
            payload.client_id,
            payload.subscription_id,
            &manual_ref,
            total_cents,
            &currency,
            due_date.as_deref(),
            invoice_description.as_deref(),
            notes.as_deref(),
            subtotal_cents,
            discount_cents,
            tax.tax_rate_percent,
            if tax.tax_label.is_empty() { None } else { Some(tax.tax_label.as_str()) },
            if tax.tax_number.is_empty() { None } else { Some(tax.tax_number.as_str()) },
            if tax.tax_inclusive { 1 } else { 0 },
            tax_cents,
            if tax.business_name.is_empty() { None } else { Some(tax.business_name.as_str()) },
            if tax.business_email.is_empty() { None } else { Some(tax.business_email.as_str()) },
            if tax.business_phone.is_empty() { None } else { Some(tax.business_phone.as_str()) },
            if tax.business_address.is_empty() { None } else { Some(tax.business_address.as_str()) },
        ],
    )
    .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let invoice_id = conn.last_insert_rowid();
    let number = format!("INV-{invoice_id:04}");
    conn.execute(
        "UPDATE billing_invoices SET invoice_number = ?1 WHERE id = ?2",
        (&number, invoice_id),
    )
    .ok();
    for (desc, qty, unit, amount, kind) in lines {
        insert_invoice_line_item(&conn, invoice_id, &desc, qty, unit, amount, &kind)
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    }
    apply_client_credit(&conn, authed.id, payload.client_id)?;
    let created = load_billing_invoice_row(&conn, invoice_id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .ok_or_else(|| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    Ok(Json(created))
}

#[derive(Deserialize)]
struct RecordManualPaymentRequest {
    client_id: i64,
    subscription_id: Option<i64>,
    invoice_id: Option<i64>,
    amount_cents: i64,
    method: String,
    note: Option<String>,
    paid_at: Option<String>,
}

#[derive(Serialize)]
struct ManualPaymentResult {
    allocated_cents: i64,
    unallocated_cents: i64,
}

fn normalize_billing_datetime(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(dt) = parse_stored_datetime(trimmed) {
        return Some(dt.format("%Y-%m-%d %H:%M:%S").to_string());
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Some(format!("{} 12:00:00", date.format("%Y-%m-%d")));
    }
    None
}

fn apply_client_credit(
    conn: &rusqlite::Connection,
    trainer_id: i64,
    client_id: i64,
) -> Result<i64, ApiError> {
    let mut total_allocated = 0i64;
    loop {
        let pay: Option<(i64, i64, Option<i64>, String, String, Option<String>, String)> = conn
            .query_row(
                "SELECT id, amount_cents, subscription_id, currency, method, note, paid_at
                 FROM billing_payments
                 WHERE trainer_id = ?1 AND client_id = ?2 AND invoice_id IS NULL AND amount_cents > 0
                 ORDER BY id LIMIT 1",
                (trainer_id, client_id),
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        let Some((pay_id, pay_amount, pay_sub, currency, method, note, pay_paid_at)) = pay else {
            break;
        };
        let inv: Option<(i64, i64, i64, Option<String>, Option<i64>)> = conn
            .query_row(
                "SELECT id, amount_cents, amount_paid_cents, due_date, subscription_id
                 FROM billing_invoices
                 WHERE trainer_id = ?1 AND client_id = ?2
                   AND kind IN ('manual', 'subscription')
                   AND amount_paid_cents < amount_cents AND status != 'void'
                 ORDER BY COALESCE(due_date, '9999-12-31'), id LIMIT 1",
                (trainer_id, client_id),
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        let Some((inv_id, inv_amount, inv_paid, due_date, inv_sub)) = inv else {
            break;
        };
        let due_remaining = (inv_amount - inv_paid).max(0);
        if due_remaining == 0 {
            break;
        }
        let alloc = pay_amount.min(due_remaining);
        if pay_amount > alloc {
            conn.execute(
                "UPDATE billing_payments SET amount_cents = amount_cents - ?1 WHERE id = ?2",
                (alloc, pay_id),
            )
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
            conn.execute(
                "INSERT INTO billing_payments
                    (trainer_id, client_id, subscription_id, invoice_id, amount_cents, currency, method, note, paid_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![
                    trainer_id,
                    client_id,
                    inv_sub.or(pay_sub),
                    inv_id,
                    alloc,
                    &currency,
                    &method,
                    note.as_deref(),
                    &pay_paid_at,
                ],
            )
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        } else {
            conn.execute(
                "UPDATE billing_payments
                 SET invoice_id = ?1, subscription_id = COALESCE(?2, subscription_id)
                 WHERE id = ?3",
                (inv_id, inv_sub, pay_id),
            )
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        }
        let new_paid = inv_paid + alloc;
        let status = manual_invoice_status(inv_amount, new_paid, due_date.as_deref());
        let paid_at = if status == "paid" {
            Some(pay_paid_at.clone())
        } else {
            None
        };
        conn.execute(
            "UPDATE billing_invoices
             SET amount_paid_cents = ?1, status = ?2, paid_at = COALESCE(?3, paid_at)
             WHERE id = ?4",
            (new_paid, status, paid_at, inv_id),
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        if let Some(sub_id) = inv_sub.or(pay_sub) {
            conn.execute(
                "UPDATE subscriptions SET status = 'active' WHERE id = ?1 AND trainer_id = ?2",
                (sub_id, trainer_id),
            )
            .ok();
        }
        total_allocated += alloc;
    }
    Ok(total_allocated)
}

#[derive(Deserialize)]
struct ApplyCreditRequest {
    client_id: Option<i64>,
}

#[derive(Serialize)]
struct ApplyCreditResponse {
    allocated_cents: i64,
}

async fn apply_credit_endpoint(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<ApplyCreditRequest>,
) -> Result<Json<ApplyCreditResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    if !user_is_coach(&conn, authed.id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
    {
        return Err(api_error(StatusCode::FORBIDDEN, "Only trainers can apply credit"));
    }
    if let Some(client_id) = payload.client_id {
        let allowed = can_assign_plan_to_client(&conn, authed.id, client_id)
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        if !allowed {
            return Err(api_error(StatusCode::FORBIDDEN, "Client is not connected to this trainer"));
        }
        let allocated_cents = apply_client_credit(&conn, authed.id, client_id)?;
        return Ok(Json(ApplyCreditResponse { allocated_cents }));
    }
    let clients: Vec<i64> = {
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT client_id FROM billing_payments
                 WHERE trainer_id = ?1 AND invoice_id IS NULL AND amount_cents > 0
                 ORDER BY client_id",
            )
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        let rows = stmt
            .query_map([authed.id], |r| r.get::<_, i64>(0))
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        rows
    };
    let mut allocated_cents = 0i64;
    for client_id in clients {
        allocated_cents += apply_client_credit(&conn, authed.id, client_id)?;
    }
    Ok(Json(ApplyCreditResponse { allocated_cents }))
}

fn allocate_manual_payment(
    conn: &rusqlite::Connection,
    trainer_id: i64,
    client_id: i64,
    subscription_id: Option<i64>,
    invoice_id: Option<i64>,
    amount_cents: i64,
    method: &str,
    note: Option<&str>,
    paid_at: Option<&str>,
) -> Result<(i64, i64), ApiError> {
    let currency = user_currency(conn, trainer_id).to_lowercase();
    let payment_time = paid_at
        .filter(|s| !s.trim().is_empty())
        .and_then(normalize_billing_datetime)
        .unwrap_or_else(|| Utc::now().format("%Y-%m-%d %H:%M:%S").to_string());
    let mut remaining = amount_cents;
    let mut allocated = 0i64;
    let mut subscription_to_activate = subscription_id;
    let mut targets: Vec<i64> = Vec::new();
    if let Some(inv_id) = invoice_id {
        let inv: Option<(i64, i64, Option<i64>, String)> = conn
            .query_row(
                "SELECT trainer_id, client_id, subscription_id, kind FROM billing_invoices WHERE id = ?1",
                [inv_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        let Some((t_id, c_id, sub_id, kind)) = inv else {
            return Err(api_error(StatusCode::NOT_FOUND, "Invoice not found"));
        };
        if t_id != trainer_id || c_id != client_id {
            return Err(api_error(StatusCode::FORBIDDEN, "Invoice does not belong to this client"));
        }
        if kind != "manual" && kind != "subscription" {
            return Err(api_error(StatusCode::BAD_REQUEST, "This invoice does not accept offline payments"));
        }
        if subscription_to_activate.is_none() {
            subscription_to_activate = sub_id;
        }
        targets.push(inv_id);
    } else {
        let mut stmt = conn
            .prepare(
                "SELECT id, subscription_id FROM billing_invoices
                 WHERE trainer_id = ?1 AND client_id = ?2 AND kind IN ('manual', 'subscription')
                   AND amount_paid_cents < amount_cents AND status != 'void'
                 ORDER BY COALESCE(due_date, '9999-12-31'), id",
            )
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        let rows = stmt
            .query_map((trainer_id, client_id), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?)))
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        for (inv_id, sub_id) in rows {
            if subscription_to_activate.is_none() {
                subscription_to_activate = sub_id;
            }
            targets.push(inv_id);
        }
    }
    for inv_id in targets {
        if remaining <= 0 {
            break;
        }
        let (amount, paid, due): (i64, i64, Option<String>) = conn
            .query_row(
                "SELECT amount_cents, amount_paid_cents, due_date FROM billing_invoices WHERE id = ?1",
                [inv_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
            .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Invoice not found"))?;
        let due_remaining = (amount - paid).max(0);
        if due_remaining == 0 {
            continue;
        }
        let alloc = remaining.min(due_remaining);
        conn.execute(
            "INSERT INTO billing_payments
                (trainer_id, client_id, subscription_id, invoice_id, amount_cents, currency, method, note, paid_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            (
                trainer_id,
                client_id,
                subscription_id,
                inv_id,
                alloc,
                &currency,
                method,
                note,
                &payment_time,
            ),
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        let new_paid = paid + alloc;
        let status = manual_invoice_status(amount, new_paid, due.as_deref());
        let paid_at = if status == "paid" {
            Some(payment_time.clone())
        } else {
            None
        };
        conn.execute(
            "UPDATE billing_invoices SET amount_paid_cents = ?1, status = ?2,
                    paid_at = COALESCE(?3, paid_at) WHERE id = ?4",
            (new_paid, status, paid_at, inv_id),
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        remaining -= alloc;
        allocated += alloc;
    }
    if remaining > 0 {
        conn.execute(
            "INSERT INTO billing_payments
                (trainer_id, client_id, subscription_id, invoice_id, amount_cents, currency, method, note, paid_at)
             VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?6, ?7, ?8)",
            (
                trainer_id,
                client_id,
                subscription_id,
                remaining,
                &currency,
                method,
                note,
                &payment_time,
            ),
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    }
    if let Some(sub_id) = subscription_to_activate {
        conn.execute(
            "UPDATE subscriptions SET status = 'active' WHERE id = ?1 AND trainer_id = ?2",
            (sub_id, trainer_id),
        )
        .ok();
    }
    let _ = apply_client_credit(conn, trainer_id, client_id);
    Ok((allocated, remaining))
}

async fn record_tracked_manual_payment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<RecordManualPaymentRequest>,
) -> Result<Json<ManualPaymentResult>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    if !user_is_coach(&conn, authed.id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
    {
        return Err(api_error(StatusCode::FORBIDDEN, "Only trainers can record payments"));
    }
    let method = payload.method.trim().to_lowercase();
    if !matches!(method.as_str(), "cash" | "etransfer" | "other") {
        return Err(api_error(StatusCode::BAD_REQUEST, "method must be cash, etransfer, or other"));
    }
    if payload.amount_cents <= 0 {
        return Err(api_error(StatusCode::BAD_REQUEST, "Amount must be positive"));
    }
    if !user_exists(&conn, payload.client_id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
    {
        return Err(api_error(StatusCode::NOT_FOUND, "Client not found"));
    }
    let assignable = can_assign_plan_to_client(&conn, authed.id, payload.client_id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    if !assignable {
        return Err(api_error(StatusCode::FORBIDDEN, "Client is not connected to this trainer"));
    }
    let note = payload
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(paid_at) = payload.paid_at.as_deref() {
        if !paid_at.trim().is_empty() && normalize_billing_datetime(paid_at).is_none() {
            return Err(api_error(StatusCode::BAD_REQUEST, "paid_at must be a valid date/time"));
        }
    }
    let (allocated, unallocated) = allocate_manual_payment(
        &conn,
        authed.id,
        payload.client_id,
        payload.subscription_id,
        payload.invoice_id,
        payload.amount_cents,
        &method,
        note,
        payload.paid_at.as_deref(),
    )?;
    Ok(Json(ManualPaymentResult {
        allocated_cents: allocated,
        unallocated_cents: unallocated,
    }))
}

#[derive(Deserialize)]
struct ManualPaymentRequest {
    method: String,
    amount_cents: Option<i64>,
    note: Option<String>,
    invoice_id: Option<i64>,
    paid_at: Option<String>,
}

async fn record_manual_payment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(subscription_id): Path<i64>,
    Json(payload): Json<ManualPaymentRequest>,
) -> Result<Json<SubscriptionResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let method = payload.method.trim().to_lowercase();
    if !matches!(method.as_str(), "cash" | "etransfer" | "other") {
        return Err(api_error(StatusCode::BAD_REQUEST, "method must be cash, etransfer, or other"));
    }
    let sub = load_subscription(&conn, subscription_id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Subscription not found"))?;
    if authed.id != sub.trainer_id {
        return Err(api_error(StatusCode::FORBIDDEN, "Only the trainer can record payments"));
    }
    let amount = payload.amount_cents.unwrap_or(sub.final_price_cents);
    if amount < 0 {
        return Err(api_error(StatusCode::BAD_REQUEST, "Amount must be non-negative"));
    }
    let note = payload
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    allocate_manual_payment(
        &conn,
        sub.trainer_id,
        sub.client_id,
        Some(subscription_id),
        payload.invoice_id,
        amount,
        &method,
        note.as_deref(),
        payload.paid_at.as_deref(),
    )?;
    let updated = load_subscription(&conn, subscription_id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .ok_or_else(|| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    Ok(Json(updated))
}

async fn confirm_subscription_checkout(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(subscription_id): Path<i64>,
    Json(payload): Json<BillingRedirectRequest>,
) -> Result<Json<SubscriptionResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn).map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let sub = load_subscription(&conn, subscription_id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Subscription not found"))?;
    if authed.id != sub.trainer_id && authed.id != sub.client_id {
        return Err(api_error(StatusCode::FORBIDDEN, "Not allowed"));
    }
    let (secret, _, _) = load_payment_settings(&conn, sub.trainer_id);
    if secret.trim().is_empty() {
        return Err(api_error(StatusCode::BAD_REQUEST, "Stripe not configured"));
    }
    let session_id = payload
        .session_id
        .or(sub.stripe_checkout_session_id.clone())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "Missing checkout session id"))?;
    let session = stripe_request(
        reqwest::Method::GET,
        &secret,
        &format!("/checkout/sessions/{session_id}"),
        None,
    )
    .await
    .map_err(|msg| api_error(StatusCode::BAD_REQUEST, &format!("Stripe error: {msg}")))?;
    let paid = session.get("payment_status").and_then(|v| v.as_str()) == Some("paid")
        || session.get("status").and_then(|v| v.as_str()) == Some("complete");
    if !paid {
        return Err(api_error(StatusCode::BAD_REQUEST, "Checkout is not completed yet"));
    }
    let customer = session.get("customer").and_then(|v| v.as_str()).map(str::to_string);
    let stripe_sub_id = session.get("subscription").and_then(|v| v.as_str()).map(str::to_string);
    conn.execute(
        "UPDATE subscriptions SET status = 'active',
                stripe_customer_id = COALESCE(?1, stripe_customer_id),
                stripe_subscription_id = COALESCE(?2, stripe_subscription_id)
         WHERE id = ?3",
        (&customer, &stripe_sub_id, subscription_id),
    )
    .ok();
    if let Some(stripe_sub_id) = stripe_sub_id {
        if let Ok(obj) = stripe_request(
            reqwest::Method::GET,
            &secret,
            &format!("/subscriptions/{stripe_sub_id}"),
            None,
        )
        .await
        {
            apply_stripe_subscription_object(&conn, subscription_id, &obj);
        }
    }
    let updated = load_subscription(&conn, subscription_id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .ok_or_else(|| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    Ok(Json(updated))
}

async fn stripe_webhook(
    State(state): State<AppState>,
    Path(trainer_id): Path<i64>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    let conn = state.db.lock().await;
    let (secret_key, _, webhook_secret) = load_payment_settings(&conn, trainer_id);
    if webhook_secret.trim().is_empty() {
        return Err(api_error(StatusCode::BAD_REQUEST, "Webhook secret not configured"));
    }
    let sig_header = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let mut timestamp = "";
    let mut signatures: Vec<String> = Vec::new();
    for part in sig_header.split(',') {
        if let Some(v) = part.strip_prefix("t=") {
            timestamp = v;
        } else if let Some(v) = part.strip_prefix("v1=") {
            signatures.push(v.to_string());
        }
    }
    if timestamp.is_empty() || signatures.is_empty() {
        return Err(api_error(StatusCode::BAD_REQUEST, "Missing Stripe signature"));
    }
    use hmac::{Hmac, Mac};
    type HmacSha256 = Hmac<sha2::Sha256>;
    let mut mac = HmacSha256::new_from_slice(webhook_secret.as_bytes())
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Invalid webhook secret"))?;
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(&body);
    let expected = hex::encode(mac.finalize().into_bytes());
    if !signatures.iter().any(|s| s == &expected) {
        return Err(api_error(StatusCode::BAD_REQUEST, "Invalid Stripe signature"));
    }
    let event: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|_| api_error(StatusCode::BAD_REQUEST, "Invalid JSON"))?;
    let event_type = event.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let object = event.get("data").and_then(|d| d.get("object")).unwrap_or(&event);
    let metadata_sub_id = object
        .get("metadata")
        .and_then(|m| m.get("subscription_id"))
        .and_then(|v| v.as_str())
        .and_then(|v| v.parse::<i64>().ok());

    match event_type {
        "checkout.session.completed" => {
            let sub_id = metadata_sub_id.or_else(|| {
                object
                    .get("client_reference_id")
                    .and_then(|v| v.as_str())
                    .and_then(|v| v.parse::<i64>().ok())
            });
            if let Some(sub_id) = sub_id {
                let customer = object.get("customer").and_then(|v| v.as_str()).map(str::to_string);
                let stripe_sub_id = object.get("subscription").and_then(|v| v.as_str()).map(str::to_string);
                let _ = conn.execute(
                    "UPDATE subscriptions SET status = 'active',
                            stripe_customer_id = COALESCE(?1, stripe_customer_id),
                            stripe_subscription_id = COALESCE(?2, stripe_subscription_id)
                     WHERE id = ?3",
                    (customer, &stripe_sub_id, sub_id),
                );
                if let (Some(stripe_sub_id), false) = (stripe_sub_id, secret_key.trim().is_empty()) {
                    if let Ok(obj) = stripe_request(
                        reqwest::Method::GET,
                        &secret_key,
                        &format!("/subscriptions/{stripe_sub_id}"),
                        None,
                    )
                    .await
                    {
                        apply_stripe_subscription_object(&conn, sub_id, &obj);
                    }
                }
            }
        }
        "customer.subscription.created" | "customer.subscription.updated" | "customer.subscription.deleted" => {
            let stripe_sub_id = object.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let sub_id = metadata_sub_id.or_else(|| {
                conn.query_row(
                    "SELECT id FROM subscriptions WHERE stripe_subscription_id = ?1 LIMIT 1",
                    [stripe_sub_id],
                    |r| r.get(0),
                )
                .optional()
                .ok()
                .flatten()
            });
            if let Some(sub_id) = sub_id {
                apply_stripe_subscription_object(&conn, sub_id, object);
                if event_type == "customer.subscription.deleted" {
                    let _ = conn.execute(
                        "UPDATE subscriptions SET status = 'canceled' WHERE id = ?1",
                        [sub_id],
                    );
                }
            }
        }
        "invoice.paid" | "invoice.payment_failed" => {
            let stripe_sub_id = object.get("subscription").and_then(|v| v.as_str()).map(str::to_string);
            let sub_id = metadata_sub_id.or_else(|| {
                stripe_sub_id.as_ref().and_then(|sid| {
                    conn.query_row(
                        "SELECT id FROM subscriptions WHERE stripe_subscription_id = ?1 LIMIT 1",
                        [sid],
                        |r| r.get(0),
                    )
                    .optional()
                    .ok()
                    .flatten()
                })
            });
            let stripe_invoice_id = object.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(sub_id) = sub_id {
                let sub: Option<(i64, i64, String)> = conn
                    .query_row(
                        "SELECT trainer_id, client_id, billing_interval FROM subscriptions WHERE id = ?1",
                        [sub_id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()
                    .ok()
                    .flatten();
                if let Some((trainer_id, client_id, _)) = sub {
                    let amount = object
                        .get("amount_paid")
                        .and_then(|v| v.as_i64())
                        .or_else(|| object.get("amount_due").and_then(|v| v.as_i64()))
                        .unwrap_or(0);
                    let currency = object.get("currency").and_then(|v| v.as_str()).unwrap_or("usd");
                    let status = if event_type == "invoice.paid" { "paid" } else { "failed" };
                    let hosted_url = object.get("hosted_invoice_url").and_then(|v| v.as_str());
                    let pdf_url = object.get("invoice_pdf").and_then(|v| v.as_str());
                    let period_start = object.get("period_start").and_then(|v| v.as_i64()).and_then(unix_to_stored_datetime);
                    let period_end = object.get("period_end").and_then(|v| v.as_i64()).and_then(unix_to_stored_datetime);
                    let paid_at = if event_type == "invoice.paid" {
                        object.get("status_transitions").and_then(|t| t.get("paid_at")).and_then(|v| v.as_i64()).and_then(unix_to_stored_datetime).or_else(|| Some(now_utc_naive_string()))
                    } else { None };
                    let _ = conn.execute(
                        "INSERT INTO billing_invoices
                            (trainer_id, client_id, subscription_id, stripe_invoice_id, amount_cents,
                             currency, status, hosted_invoice_url, pdf_url, period_start, period_end, paid_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                         ON CONFLICT(stripe_invoice_id) DO UPDATE SET
                            status = excluded.status, amount_cents = excluded.amount_cents,
                            hosted_invoice_url = excluded.hosted_invoice_url,
                            pdf_url = excluded.pdf_url, paid_at = excluded.paid_at",
                        (
                            trainer_id,
                            client_id,
                            sub_id,
                            stripe_invoice_id,
                            amount,
                            currency,
                            status,
                            hosted_url,
                            pdf_url,
                            period_start,
                            period_end,
                            paid_at,
                        ),
                    );
                    let new_status = if event_type == "invoice.paid" { "active" } else { "paused" };
                    let _ = conn.execute(
                        "UPDATE subscriptions SET status = ?1 WHERE id = ?2",
                        (new_status, sub_id),
                    );
                }
            }
        }
        _ => {}
    }
    Ok(Json(serde_json::json!({ "received": true })))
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
            "SELECT id, user_id, created_by, subscription_id, title, notes, created_at, session_date, weight_unit, readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal, post_rpe, post_feeling, duration_seconds, finished_at, reviewed_at FROM sessions WHERE id = ?1",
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
    let mut extras_touched = false;
    if let Some(v) = payload.readiness_fatigue {
        session.readiness_fatigue = sanitize_readiness(Some(v));
        extras_touched = true;
    }
    if let Some(v) = payload.readiness_work_stress {
        session.readiness_work_stress = sanitize_readiness(Some(v));
        extras_touched = true;
    }
    if let Some(v) = payload.readiness_pain {
        session.readiness_pain = sanitize_readiness(Some(v));
        extras_touched = true;
    }
    if let Some(p) = payload.pain_location {
        session.pain_location = if p.trim().is_empty() { None } else { Some(p.trim().to_string()) };
        extras_touched = true;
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

    if extras_touched {
        save_checkin_extras(
            &conn,
            session_id,
            session.readiness_fatigue,
            session.readiness_work_stress,
            session.readiness_pain,
            session.pain_location.as_deref(),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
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
    let exact = conn
        .query_row(
            "SELECT id, name, muscle_group FROM exercises WHERE name = ?1 COLLATE NOCASE",
            [name],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if exact.is_some() {
        return Ok(exact);
    }
    let norm = db::normalize_exercise_key(name);
    let alias = conn
        .query_row(
            "SELECT e.id, e.name, e.muscle_group
             FROM exercise_aliases a JOIN exercises e ON e.id = a.exercise_id
             WHERE a.alias = ?1 COLLATE NOCASE OR a.alias_norm = ?2
             LIMIT 1",
            (name, &norm),
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if alias.is_some() {
        return Ok(alias);
    }
    // Fallback: compare compact alphanumeric keys (handles "Kettle Bell Swing" vs
    // "Kettlebell Swing" without applying name mappings).
    let compact = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect()
    };
    let qkey = compact(name);
    if qkey.len() >= 4 {
        let mut stmt = conn
            .prepare("SELECT id, name, muscle_group FROM exercises")
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        for row in rows {
            let (id, ex_name, mg) = row.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if compact(&ex_name) == qkey {
                return Ok(Some((id, ex_name, mg)));
            }
        }
    }
    Ok(None)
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
    if completed {
        if let Some((session_id, owner_id, exercise_id, exercise_name)) = conn
            .query_row(
                "SELECT b.session_id, s.user_id, b.exercise_id, b.exercise_name FROM blocks b JOIN sessions s ON s.id = b.session_id WHERE b.id = ?1",
                [block_id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, String>(3)?)),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        {
            let _ = session_id;
            check_goal_events(&state, &conn, owner_id, Some(authed.id), exercise_id, Some(&exercise_name), false)?;
        }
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
    if set.completed {
        if let Some((owner_id, exercise_id, exercise_name)) = conn
            .query_row(
                "SELECT s.user_id, b.exercise_id, b.exercise_name FROM sets st JOIN blocks b ON b.id = st.block_id JOIN sessions s ON s.id = b.session_id WHERE st.id = ?1",
                [set_id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, String>(2)?)),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        {
            check_goal_events(&state, &conn, owner_id, Some(authed.id), exercise_id, Some(&exercise_name), false)?;
        }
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
    if let Some((owner_id, exercise_id, exercise_name)) = conn
        .query_row(
            "SELECT s.user_id, b.exercise_id, b.exercise_name FROM blocks b JOIN sessions s ON s.id = b.session_id WHERE b.id = ?1",
            [block_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, String>(2)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        let _ = check_goal_events(&state, &conn, owner_id, Some(authed.id), exercise_id, Some(&exercise_name), false);
    }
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
    reschedule_scope: String,
    recurring_booking_id: Option<i64>,
    cancel_reason: Option<String>,
    canceled_by: Option<i64>,
    late_cancel: bool,
    cancel_scope: String,
    reschedule_from_starts_at: Option<String>,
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
    scope: Option<String>,
}

#[derive(Deserialize)]
struct BookingActionRequest {
    action: String,
    actor_id: i64,
    reason: Option<String>,
    scope: Option<String>,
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
        reschedule_scope: row.get(6)?,
        recurring_booking_id: row.get(7)?,
        cancel_reason: row.get(8)?,
        canceled_by: row.get(9)?,
        late_cancel: row.get::<_, i64>(10)? != 0,
        cancel_scope: row.get(11)?,
        reschedule_from_starts_at: row.get(12)?,
        created_at: row.get(13)?,
    })
}

const SLOT_BOOKING_COLUMNS: &str =
    "id, slot_id, client_id, subscription_id, status, reschedule_from_booking_id, reschedule_scope, recurring_booking_id, cancel_reason, canceled_by, late_cancel, cancel_scope, (SELECT ts.starts_at FROM slot_bookings rb JOIN trainer_slots ts ON ts.id = rb.slot_id WHERE rb.id = slot_bookings.reschedule_from_booking_id), created_at";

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
fn localize_booking(mut booking: SlotBookingResponse, tz: Tz) -> SlotBookingResponse {
    booking.reschedule_from_starts_at =
        convert_utc_opt_to_local(booking.reschedule_from_starts_at, tz);
    booking
}

fn slot_view(
    conn: &rusqlite::Connection,
    slot: SlotRow,
    viewer_client: Option<i64>,
    viewer_tz: Tz,
) -> Result<TrainerSlotResponse, StatusCode> {
    let confirmed_count = count_bookings(conn, slot.id, "confirmed")?;
    let spots_remaining = (slot.capacity - confirmed_count).max(0);
    let available = slot.status == "open" && spots_remaining > 0;

    let (pending_count, bookings, my_booking) = match viewer_client {
        None => {
            let pending = count_bookings(conn, slot.id, "pending_approval")?;
            let bookings = slot_bookings_where(
                conn,
                "WHERE slot_id = ?1 AND status IN ('pending_approval', 'confirmed', 'cancel_requested') ORDER BY id",
                [slot.id],
            )?
            .into_iter()
            .map(|b| localize_booking(b, viewer_tz))
            .collect();
            (Some(pending), Some(bookings), None)
        }
        Some(client_id) => {
            let mine = slot_bookings_where(
                conn,
                "WHERE slot_id = ?1 AND client_id = ?2 AND status IN ('pending_approval', 'confirmed', 'cancel_requested') ORDER BY id DESC LIMIT 1",
                (slot.id, client_id),
            )?
            .into_iter()
            .next()
            .map(|b| localize_booking(b, viewer_tz));
            (None, None, mine)
        }
    };

    Ok(TrainerSlotResponse {
        id: slot.id,
        trainer_id: slot.trainer_id,
        starts_at: utc_naive_to_local_string(&slot.starts_at, viewer_tz),
        ends_at: utc_naive_to_local_string(&slot.ends_at, viewer_tz),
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
        "SELECT cm.status, cm.calendar_shared
         FROM workspace_members cm
         JOIN workspace_members tm ON tm.workspace_id = cm.workspace_id
              AND tm.user_id = ?1 AND tm.role IN ('owner', 'coach') AND tm.status = 'active'
         JOIN workspaces w ON w.id = cm.workspace_id
         WHERE cm.user_id = ?2 AND cm.role = 'client' AND w.kind IN ('coaching', 'gym')
         ORDER BY cm.id LIMIT 1",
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
    let tz = user_timezone(&conn, trainer_id);
    let date_part = starts_at.get(..10).unwrap_or(starts_at);
    let start_time_part = starts_at.get(11..).unwrap_or("");
    let end_date_part = ends_at.get(..10).unwrap_or(ends_at);
    let end_time_part = ends_at.get(11..).unwrap_or("");
    let Some(starts_utc) = local_wall_to_utc_naive(date_part, start_time_part, tz) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let Some(ends_utc) = local_wall_to_utc_naive(end_date_part, end_time_part, tz) else {
        return Err(StatusCode::BAD_REQUEST);
    };

    conn.execute(
        "INSERT INTO trainer_slots (trainer_id, starts_at, ends_at, capacity) VALUES (?1, ?2, ?3, ?4)",
        (trainer_id, &starts_utc, &ends_utc, capacity),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let slot_id = conn.last_insert_rowid();
    let slot = load_slot(&conn, slot_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(slot_view(&conn, slot, None, user_timezone(&conn, trainer_id))?)))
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
        let tz = match viewer_client {
            Some(client_id) => user_timezone(&conn, client_id),
            None => user_timezone(&conn, trainer_id),
        };
        out.push(slot_view(&conn, slot, viewer_client, tz)?);
    }
    Ok(Json(out))
}

// --- recurring usual times & week generation --------------------------------

fn recurring_booking_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RecurringBookingResponse> {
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
}

async fn list_recurring_bookings(
    State(state): State<AppState>,
    Path(trainer_id): Path<i64>,
) -> Result<Json<Vec<RecurringBookingResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    require_role(&conn, trainer_id, "trainer")?;
    let mut stmt = conn
        .prepare(
            "SELECT id, trainer_id, client_id, subscription_id, day_of_week, start_time, duration_min, active, created_at
             FROM recurring_bookings
             WHERE trainer_id = ?1 AND active = 1
             ORDER BY day_of_week, start_time, id",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([trainer_id], recurring_booking_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

async fn delete_recurring_booking(
    State(state): State<AppState>,
    Path((trainer_id, recurring_id)): Path<(i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    require_role(&conn, trainer_id, "trainer")?;
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM recurring_bookings WHERE id = ?1 AND trainer_id = ?2 AND active = 1",
            (recurring_id, trainer_id),
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if existing.is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    conn.execute(
        "UPDATE recurring_bookings SET active = 0 WHERE id = ?1",
        [recurring_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn cancel_trainer_slot(
    State(state): State<AppState>,
    Path((trainer_id, slot_id)): Path<(i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    let mut conn = state.db.lock().await;
    require_role(&conn, trainer_id, "trainer")?;
    let slot = load_slot(&conn, slot_id)?.ok_or(StatusCode::NOT_FOUND)?;
    if slot.trainer_id != trainer_id {
        return Err(StatusCode::NOT_FOUND);
    }
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute(
        "UPDATE trainer_slots SET status = 'canceled' WHERE id = ?1",
        [slot_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute(
        "UPDATE slot_bookings SET status = 'canceled'
         WHERE slot_id = ?1 AND status IN ('pending_approval', 'confirmed', 'cancel_requested')",
        [slot_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct UpdateSlotRequest {
    capacity: i64,
}

async fn update_trainer_slot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((trainer_id, slot_id)): Path<(i64, i64)>,
    Json(payload): Json<UpdateSlotRequest>,
) -> Result<Json<TrainerSlotResponse>, StatusCode> {
    if !(1..=50).contains(&payload.capacity) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    let slot = load_slot(&conn, slot_id)?.ok_or(StatusCode::NOT_FOUND)?;
    if slot.trainer_id != trainer_id {
        return Err(StatusCode::NOT_FOUND);
    }
    let confirmed: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM slot_bookings WHERE slot_id = ?1 AND status = 'confirmed'",
            [slot_id],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if payload.capacity < confirmed {
        return Err(StatusCode::BAD_REQUEST);
    }
    conn.execute(
        "UPDATE trainer_slots SET capacity = ?1 WHERE id = ?2",
        (payload.capacity, slot_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let updated = load_slot(&conn, slot_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(slot_view(&conn, updated, None, user_timezone(&conn, trainer_id))?))
}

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
            recurring_booking_from_row,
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
    let trainer_tz = user_timezone(&conn, trainer_id);

    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let recurring: Vec<(i64, i64, Option<i64>, i64, String, i64)> = {
        let mut stmt = tx
            .prepare(
                "SELECT rb.id, rb.client_id, rb.subscription_id, rb.day_of_week, rb.start_time, rb.duration_min
                 FROM recurring_bookings rb
                 WHERE rb.trainer_id = ?1 AND rb.active = 1
                   AND EXISTS (
                       SELECT 1 FROM workspace_members cm
                       JOIN workspace_members tm ON tm.workspace_id = cm.workspace_id
                            AND tm.user_id = rb.trainer_id AND tm.role IN ('owner', 'coach') AND tm.status = 'active'
                       JOIN workspaces w ON w.id = cm.workspace_id
                       WHERE cm.user_id = rb.client_id AND cm.role = 'client' AND cm.status = 'active'
                         AND w.kind IN ('coaching', 'gym')
                   )
                 ORDER BY rb.day_of_week, rb.start_time, rb.id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([trainer_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };

    let mut slots_created = 0;
    let mut bookings_created = 0;
    let mut slot_ids: Vec<i64> = Vec::new();

    for (recurring_id, client_id, subscription_id, day_of_week, start_time, duration_min) in recurring {
        let Some(start_min) = parse_hhmm(&start_time) else {
            continue;
        };
        let day = week_start_day + day_of_week;
        let local_start = format_datetime(day, start_min);
        let local_end = format_datetime(day, start_min + duration_min);
        let Some(starts_at) =
            local_wall_to_utc_naive(&local_start[..10], &local_start[11..], trainer_tz)
        else {
            continue;
        };
        let Some(ends_at) =
            local_wall_to_utc_naive(&local_end[..10], &local_end[11..], trainer_tz)
        else {
            continue;
        };

        let blocked: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM trainer_time_off
                 WHERE trainer_id = ?1
                   AND replace(starts_at, 'T', ' ') < replace(?3, 'T', ' ')
                   AND replace(ends_at, 'T', ' ') > replace(?2, 'T', ' ')",
                (trainer_id, &starts_at, &ends_at),
                |row| row.get(0),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if blocked > 0 {
            continue;
        }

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
            "INSERT INTO slot_bookings (slot_id, client_id, subscription_id, status, recurring_booking_id) VALUES (?1, ?2, ?3, 'confirmed', ?4)",
            (slot_id, client_id, subscription_id, recurring_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        bookings_created += 1;
    }

    let (series_slots, series_bookings) =
        generate_series_for_range(&tx, trainer_id, week_start_day, week_start_day + 6)?;
    slots_created += series_slots;
    bookings_created += series_bookings;

    let mut slots = Vec::with_capacity(slot_ids.len());
    for slot_id in slot_ids {
        let slot = load_slot(&tx, slot_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
        slots.push(slot_view(&tx, slot, None, trainer_tz)?);
    }
    slots.sort_by(|a, b| a.starts_at.cmp(&b.starts_at).then(a.id.cmp(&b.id)));

    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(GenerateScheduleResponse {
        slots_created,
        bookings_created,
        slots,
    }))
}

// --- trainer availability (working hours, breaks, time off) -----------------

#[derive(Serialize)]
struct AvailabilityRuleResponse {
    id: i64,
    trainer_id: i64,
    day_of_week: i64,
    start_time: String,
    end_time: String,
    slot_minutes: i64,
    capacity: i64,
}

fn availability_rule_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AvailabilityRuleResponse> {
    Ok(AvailabilityRuleResponse {
        id: row.get(0)?,
        trainer_id: row.get(1)?,
        day_of_week: row.get(2)?,
        start_time: row.get(3)?,
        end_time: row.get(4)?,
        slot_minutes: row.get(5)?,
        capacity: row.get(6)?,
    })
}

fn require_self_trainer(
    conn: &rusqlite::Connection,
    headers: &HeaderMap,
    trainer_id: i64,
) -> Result<i64, StatusCode> {
    let authed = require_auth(headers, conn)?;
    if authed.id != trainer_id || !user_is_coach(conn, trainer_id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(authed.id)
}

fn normalize_hhmm(s: &str) -> Option<String> {
    let minutes = parse_hhmm(s.trim())?;
    Some(format!("{:02}:{:02}", minutes / 60, minutes % 60))
}

fn normalize_local_datetime(conn: &rusqlite::Connection, s: &str) -> Option<String> {
    let s = s.trim();
    if !s.contains('T') {
        return None;
    }
    conn.query_row(
        "SELECT CASE WHEN datetime(replace(?1, 'T', ' ')) IS NOT NULL
                THEN strftime('%Y-%m-%dT%H:%M:00', replace(?1, 'T', ' ')) END",
        [s],
        |row| row.get::<_, Option<String>>(0),
    )
    .optional()
    .ok()
    .flatten()
    .flatten()
}

async fn list_trainer_availability(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(trainer_id): Path<i64>,
) -> Result<Json<Vec<AvailabilityRuleResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, trainer_id, day_of_week, start_time, end_time, slot_minutes, capacity
             FROM trainer_availability WHERE trainer_id = ?1
             ORDER BY day_of_week, start_time, id",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rules = stmt
        .query_map([trainer_id], availability_rule_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rules))
}

#[derive(Deserialize)]
struct CreateAvailabilityRequest {
    day_of_week: i64,
    start_time: String,
    end_time: String,
    slot_minutes: Option<i64>,
    capacity: Option<i64>,
}

async fn create_trainer_availability(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(trainer_id): Path<i64>,
    Json(payload): Json<CreateAvailabilityRequest>,
) -> Result<(StatusCode, Json<AvailabilityRuleResponse>), StatusCode> {
    if !(0..=6).contains(&payload.day_of_week) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let Some(start_time) = normalize_hhmm(&payload.start_time) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let Some(end_time) = normalize_hhmm(&payload.end_time) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let Some(start_min) = parse_hhmm(&start_time) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let Some(end_min) = parse_hhmm(&end_time) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    if end_min <= start_min {
        return Err(StatusCode::BAD_REQUEST);
    }
    let slot_minutes = payload.slot_minutes.unwrap_or(60);
    if !(5..=480).contains(&slot_minutes) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let capacity = payload.capacity.unwrap_or(4);
    if !(1..=50).contains(&capacity) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    conn.execute(
        "INSERT INTO trainer_availability
            (trainer_id, day_of_week, start_time, end_time, slot_minutes, capacity)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (
            trainer_id,
            payload.day_of_week,
            &start_time,
            &end_time,
            slot_minutes,
            capacity,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let id = conn.last_insert_rowid();
    let rule = conn
        .query_row(
            "SELECT id, trainer_id, day_of_week, start_time, end_time, slot_minutes, capacity
             FROM trainer_availability WHERE id = ?1",
            [id],
            availability_rule_from_row,
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(rule)))
}

async fn delete_trainer_availability(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((trainer_id, rule_id)): Path<(i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    let changed = conn
        .execute(
            "DELETE FROM trainer_availability WHERE id = ?1 AND trainer_id = ?2",
            (rule_id, trainer_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if changed == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SyncAvailabilityRequest {
    from: String,
    to: String,
}

#[derive(Serialize)]
struct SyncAvailabilityResponse {
    slots_created: i64,
    slots_removed: i64,
}

async fn sync_trainer_availability(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(trainer_id): Path<i64>,
    Json(payload): Json<SyncAvailabilityRequest>,
) -> Result<Json<SyncAvailabilityResponse>, StatusCode> {
    let Some((fy, fm, fd)) = parse_date(payload.from.trim()) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let Some((ty, tm, td)) = parse_date(payload.to.trim()) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    if (fy, fm, fd) > (ty, tm, td) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let from_day = days_from_civil(fy, fm, fd);
    let to_day = days_from_civil(ty, tm, td);
    if to_day - from_day > 92 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    let tz = user_timezone(&conn, trainer_id);

    let rules: Vec<(i64, i64, i64, i64, i64)> = {
        let mut stmt = conn
            .prepare(
                "SELECT day_of_week, start_time, end_time, slot_minutes, capacity
                 FROM trainer_availability WHERE trainer_id = ?1 ORDER BY id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([trainer_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows.into_iter()
            .filter_map(|(dow, st, en, slot, cap)| {
                Some((dow, parse_hhmm(&st)?, parse_hhmm(&en)?, slot, cap))
            })
            .collect()
    };
    let time_off: Vec<(String, String)> = {
        let mut stmt = conn
            .prepare(
                "SELECT starts_at, ends_at FROM trainer_time_off WHERE trainer_id = ?1",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([trainer_id], |row| {
                Ok((
                    row.get::<_, String>(0)?.replace('T', " "),
                    row.get::<_, String>(1)?.replace('T', " "),
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };

    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut expected: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut slots_created = 0i64;

    let now_utc = now_utc_naive_string();
    for z in from_day..=to_day {
        let weekday = (z + 3).rem_euclid(7);
        let (dy, dm, dd) = civil_from_days(z);
        let local_date = format!("{dy:04}-{dm:02}-{dd:02}");
        for (dow, start_min, end_min, slot_len, cap) in &rules {
            if *dow != weekday || *slot_len <= 0 || *end_min <= *start_min {
                continue;
            }
            let mut s = *start_min;
            while s + *slot_len <= *end_min {
                let e = s + *slot_len;
                let slot_start = s;
                s += *slot_len;
                let Some(starts_at) = local_wall_to_utc_naive(
                    &local_date,
                    &format_hhmm_from_minutes(slot_start),
                    tz,
                ) else {
                    continue;
                };
                let Some(ends_at) =
                    local_wall_to_utc_naive(&local_date, &format_hhmm_from_minutes(e), tz)
                else {
                    continue;
                };
                let norm_start = starts_at.replace('T', " ");
                let norm_end = ends_at.replace('T', " ");
                if time_off
                    .iter()
                    .any(|(ts, te)| ts.as_str() < norm_end.as_str() && te.as_str() > norm_start.as_str())
                {
                    continue;
                }
                if starts_at.as_str() <= now_utc.as_str() {
                    continue;
                }
                expected.insert(format!("{starts_at}|{ends_at}"));
                let existing: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM trainer_slots
                         WHERE trainer_id = ?1 AND starts_at = ?2 AND ends_at = ?3 AND status = 'open'
                         LIMIT 1",
                        (trainer_id, &starts_at, &ends_at),
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                if existing.is_none() {
                    tx.execute(
                        "INSERT INTO trainer_slots (trainer_id, starts_at, ends_at, capacity, source)
                         VALUES (?1, ?2, ?3, ?4, 'availability')",
                        (trainer_id, &starts_at, &ends_at, *cap),
                    )
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    slots_created += 1;
                }
            }
        }
    }

    let mut slots_removed = 0i64;
    let from_date = format!("{fy:04}-{fm:02}-{fd:02}");
    let (ny, nm, nd) = civil_from_days(to_day + 1);
    let to_next_date = format!("{ny:04}-{nm:02}-{nd:02}");
    let range_start = local_wall_to_utc_naive(&from_date, "00:00", tz)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let range_end = local_wall_to_utc_naive(&to_next_date, "00:00", tz)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let stale: Vec<(i64, String, String)> = {
        let mut stmt = tx
            .prepare(
                "SELECT s.id, s.starts_at, s.ends_at FROM trainer_slots s
                 WHERE s.trainer_id = ?1 AND s.source = 'availability' AND s.status = 'open'
                   AND s.starts_at >= ?2 AND s.starts_at < ?3
                   AND replace(s.starts_at, 'T', ' ') > datetime('now')
                   AND NOT EXISTS (
                       SELECT 1 FROM slot_bookings b WHERE b.slot_id = s.id
                         AND b.status IN ('pending_approval', 'confirmed', 'cancel_requested')
                   )",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((trainer_id, &range_start, &range_end), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    for (id, starts_at, ends_at) in stale {
        if !expected.contains(&format!("{starts_at}|{ends_at}")) {
            tx.execute("DELETE FROM trainer_slots WHERE id = ?1", [id])
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            slots_removed += 1;
        }
    }

    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(SyncAvailabilityResponse {
        slots_created,
        slots_removed,
    }))
}

#[derive(Serialize)]
struct TimeOffResponse {
    id: i64,
    trainer_id: i64,
    starts_at: String,
    ends_at: String,
    reason: Option<String>,
}

fn time_off_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TimeOffResponse> {
    Ok(TimeOffResponse {
        id: row.get(0)?,
        trainer_id: row.get(1)?,
        starts_at: row.get(2)?,
        ends_at: row.get(3)?,
        reason: row.get(4)?,
    })
}

#[derive(Serialize)]
struct TimeOffConflict {
    slot_id: i64,
    starts_at: String,
    ends_at: String,
    booking_id: i64,
    client_id: i64,
    client_name: String,
    status: String,
}

#[derive(Serialize)]
struct TimeOffMutationResponse {
    time_off: TimeOffResponse,
    conflicts: Vec<TimeOffConflict>,
    cancelled_conflicts: i64,
}

async fn list_trainer_time_off(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(trainer_id): Path<i64>,
) -> Result<Json<Vec<TimeOffResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, trainer_id, starts_at, ends_at, reason FROM trainer_time_off
             WHERE trainer_id = ?1 ORDER BY starts_at DESC, id DESC",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([trainer_id], time_off_from_row)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct CreateTimeOffRequest {
    starts_at: String,
    ends_at: String,
    reason: Option<String>,
    cancel_conflicts: Option<bool>,
}

async fn create_trainer_time_off(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(trainer_id): Path<i64>,
    Json(payload): Json<CreateTimeOffRequest>,
) -> Result<(StatusCode, Json<TimeOffMutationResponse>), StatusCode> {
    let mut conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    let tz = user_timezone(&conn, trainer_id);
    let Some(starts_at) = local_datetime_to_utc_naive(&payload.starts_at, tz) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let Some(ends_at) = local_datetime_to_utc_naive(&payload.ends_at, tz) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    if starts_at >= ends_at {
        return Err(StatusCode::BAD_REQUEST);
    }
    let reason = payload
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let cancel_conflicts = payload.cancel_conflicts.unwrap_or(false);
    let norm_start = starts_at.replace('T', " ");
    let norm_end = ends_at.replace('T', " ");
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let conflicts: Vec<TimeOffConflict> = {
        let mut stmt = tx
            .prepare(
                "SELECT s.id, s.starts_at, s.ends_at, b.id, b.client_id, u.name, b.status
                 FROM trainer_slots s
                 JOIN slot_bookings b ON b.slot_id = s.id
                   AND b.status IN ('pending_approval', 'confirmed', 'cancel_requested')
                 JOIN users u ON u.id = b.client_id
                 WHERE s.trainer_id = ?1 AND s.status = 'open'
                   AND replace(s.starts_at, 'T', ' ') < ?3
                   AND replace(s.ends_at, 'T', ' ') > ?2
                 ORDER BY s.starts_at, b.id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((trainer_id, &norm_start, &norm_end), |row| {
                Ok(TimeOffConflict {
                    slot_id: row.get(0)?,
                    starts_at: row.get(1)?,
                    ends_at: row.get(2)?,
                    booking_id: row.get(3)?,
                    client_id: row.get(4)?,
                    client_name: row.get(5)?,
                    status: row.get(6)?,
                })
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    };

    let mut cancelled_conflicts = 0i64;
    if cancel_conflicts && !conflicts.is_empty() {
        for conflict in &conflicts {
            tx.execute(
                "UPDATE slot_bookings SET status = 'canceled', canceled_by = ?2,
                        cancel_reason = COALESCE(?3, 'Time off')
                 WHERE slot_id = ?1 AND status IN ('pending_approval', 'confirmed', 'cancel_requested')",
                (conflict.slot_id, trainer_id, reason.as_deref()),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            tx.execute(
                "UPDATE trainer_slots SET status = 'canceled' WHERE id = ?1",
                [conflict.slot_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            cancelled_conflicts += 1;
        }
    }

    // Remove empty auto-generated slots inside the blocked period.
    tx.execute(
        "DELETE FROM trainer_slots
         WHERE trainer_id = ?1 AND source = 'availability' AND status = 'open'
           AND replace(starts_at, 'T', ' ') < ?3
           AND replace(ends_at, 'T', ' ') > ?2
           AND NOT EXISTS (
               SELECT 1 FROM slot_bookings b WHERE b.slot_id = trainer_slots.id
                 AND b.status IN ('pending_approval', 'confirmed', 'cancel_requested')
           )",
        (trainer_id, &norm_start, &norm_end),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    tx.execute(
        "INSERT INTO trainer_time_off (trainer_id, starts_at, ends_at, reason) VALUES (?1, ?2, ?3, ?4)",
        (trainer_id, &starts_at, &ends_at, reason.as_deref()),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let id = tx.last_insert_rowid();
    let time_off = tx
        .query_row(
            "SELECT id, trainer_id, starts_at, ends_at, reason FROM trainer_time_off WHERE id = ?1",
            [id],
            time_off_from_row,
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let remaining_conflicts = if cancel_conflicts { Vec::new() } else { conflicts };
    Ok((
        StatusCode::CREATED,
        Json(TimeOffMutationResponse {
            time_off,
            conflicts: remaining_conflicts,
            cancelled_conflicts,
        }),
    ))
}

async fn delete_trainer_time_off(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((trainer_id, time_off_id)): Path<(i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    let changed = conn
        .execute(
            "DELETE FROM trainer_time_off WHERE id = ?1 AND trainer_id = ?2",
            (time_off_id, trainer_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if changed == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}

// --- recurring series (multi-slot schedule with participants/spots) ----------

#[derive(Serialize)]
struct RecurringSeriesParticipantResponse {
    client_id: i64,
    client_name: String,
    subscription_id: Option<i64>,
}

#[derive(Serialize)]
struct RecurringSeriesResponse {
    id: i64,
    trainer_id: i64,
    day_of_week: i64,
    start_time: String,
    duration_min: i64,
    capacity: i64,
    start_date: Option<String>,
    end_date: Option<String>,
    active: bool,
    participants: Vec<RecurringSeriesParticipantResponse>,
}

fn load_recurring_series_response(
    conn: &rusqlite::Connection,
    series_id: i64,
) -> Result<Option<RecurringSeriesResponse>, StatusCode> {
    let base: Option<(i64, i64, i64, String, i64, i64, Option<String>, Option<String>, i64)> = conn
        .query_row(
            "SELECT id, trainer_id, day_of_week, start_time, duration_min, capacity,
                    start_date, end_date, active
             FROM recurring_series WHERE id = ?1",
            [series_id],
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
                ))
            },
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((id, trainer_id, day_of_week, start_time, duration_min, capacity, start_date, end_date, active)) = base else {
        return Ok(None);
    };
    let participants = load_recurring_series_participants(conn, series_id)?;
    Ok(Some(RecurringSeriesResponse {
        id,
        trainer_id,
        day_of_week,
        start_time,
        duration_min,
        capacity,
        start_date,
        end_date,
        active: active != 0,
        participants,
    }))
}

fn load_recurring_series_participants(
    conn: &rusqlite::Connection,
    series_id: i64,
) -> Result<Vec<RecurringSeriesParticipantResponse>, StatusCode> {
    let mut stmt = conn
        .prepare(
            "SELECT p.client_id, u.name, p.subscription_id
             FROM recurring_series_participants p
             JOIN users u ON u.id = p.client_id
             WHERE p.series_id = ?1
             ORDER BY p.id",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([series_id], |row| {
            Ok(RecurringSeriesParticipantResponse {
                client_id: row.get(0)?,
                client_name: row.get(1)?,
                subscription_id: row.get(2)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(rows)
}

fn generate_series_for_range(
    conn: &rusqlite::Connection,
    trainer_id: i64,
    from_day: i64,
    to_day: i64,
) -> Result<(i64, i64), StatusCode> {
    let trainer_tz = user_timezone(conn, trainer_id);
    let series: Vec<(i64, i64, String, i64, i64, Option<String>, Option<String>)> = {
        let mut stmt = conn
            .prepare(
                "SELECT id, day_of_week, start_time, duration_min, capacity, start_date, end_date
                 FROM recurring_series WHERE trainer_id = ?1 AND active = 1 ORDER BY id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([trainer_id], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let mut slots_created = 0i64;
    let mut bookings_created = 0i64;
    for (series_id, day_of_week, start_time, duration_min, capacity, start_date, end_date) in series {
        let Some(start_min) = parse_hhmm(&start_time) else {
            continue;
        };
        let participants = load_recurring_series_participants(conn, series_id)?;
        if participants.is_empty() {
            continue;
        }
        let desired_capacity = capacity.max(participants.len() as i64).max(1);
        for z in from_day..=to_day {
            let weekday = (z + 3).rem_euclid(7);
            if weekday != day_of_week {
                continue;
            }
            let (y, m, d) = civil_from_days(z);
            let date_str = format!("{y:04}-{m:02}-{d:02}");
            if let Some(sd) = start_date.as_deref() {
                if date_str.as_str() < sd {
                    continue;
                }
            }
            if let Some(ed) = end_date.as_deref() {
                if date_str.as_str() > ed {
                    continue;
                }
            }
            let local_start = format_datetime(z, start_min);
            let local_end = format_datetime(z, start_min + duration_min);
            let Some(starts_at) =
                local_wall_to_utc_naive(&local_start[..10], &local_start[11..], trainer_tz)
            else {
                continue;
            };
            let Some(ends_at) =
                local_wall_to_utc_naive(&local_end[..10], &local_end[11..], trainer_tz)
            else {
                continue;
            };
            if starts_at.as_str() <= now_utc_naive_string().as_str() {
                continue;
            }
            let existing: Option<(i64, i64)> = conn
                .query_row(
                    "SELECT id, capacity FROM trainer_slots
                     WHERE trainer_id = ?1 AND starts_at = ?2 AND ends_at = ?3 AND status = 'open'
                     ORDER BY id LIMIT 1",
                    (trainer_id, &starts_at, &ends_at),
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let slot_id = match existing {
                Some((id, existing_cap)) => {
                    let confirmed: i64 = conn
                        .query_row(
                            "SELECT COUNT(*) FROM slot_bookings WHERE slot_id = ?1 AND status = 'confirmed'",
                            [id],
                            |row| row.get(0),
                        )
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    let cap = desired_capacity.max(confirmed).max(existing_cap.min(desired_capacity));
                    conn.execute(
                        "UPDATE trainer_slots SET capacity = ?1,
                                recurring_series_id = COALESCE(recurring_series_id, ?2),
                                source = CASE WHEN source = 'availability' THEN 'recurring' ELSE source END
                         WHERE id = ?3",
                        (cap, series_id, id),
                    )
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    id
                }
                None => {
                    conn.execute(
                        "INSERT INTO trainer_slots (trainer_id, starts_at, ends_at, capacity, source, recurring_series_id)
                         VALUES (?1, ?2, ?3, ?4, 'recurring', ?5)",
                        (trainer_id, &starts_at, &ends_at, desired_capacity, series_id),
                    )
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    slots_created += 1;
                    conn.last_insert_rowid()
                }
            };
            for p in &participants {
                let existing_booking: Option<i64> = conn
                    .query_row(
                        "SELECT id FROM slot_bookings
                         WHERE slot_id = ?1 AND client_id = ?2
                           AND status IN ('pending_approval', 'confirmed', 'cancel_requested')
                         LIMIT 1",
                        (slot_id, p.client_id),
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                if existing_booking.is_some() {
                    continue;
                }
                conn.execute(
                    "INSERT INTO slot_bookings
                        (slot_id, client_id, subscription_id, status, recurring_series_id)
                     VALUES (?1, ?2, ?3, 'confirmed', ?4)",
                    (slot_id, p.client_id, p.subscription_id, series_id),
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                bookings_created += 1;
            }
        }
    }
    Ok((slots_created, bookings_created))
}

async fn list_recurring_series(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(trainer_id): Path<i64>,
) -> Result<Json<Vec<RecurringSeriesResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    let ids: Vec<i64> = {
        let mut stmt = conn
            .prepare(
                "SELECT id FROM recurring_series WHERE trainer_id = ?1 AND active = 1
                 ORDER BY day_of_week, start_time, id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([trainer_id], |row| row.get(0))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(series) = load_recurring_series_response(&conn, id)? {
            out.push(series);
        }
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
struct RecurringSeriesInput {
    day_of_week: i64,
    start_time: String,
    duration_min: i64,
    capacity: Option<i64>,
    client_ids: Vec<i64>,
    start_date: Option<String>,
    end_date: Option<String>,
}

fn validate_series_input(
    day_of_week: i64,
    start_time: &str,
    duration_min: i64,
    capacity: i64,
    client_ids: &[i64],
    start_date: Option<&str>,
    end_date: Option<&str>,
) -> Result<String, StatusCode> {
    if !(0..=6).contains(&day_of_week)
        || !(5..=480).contains(&duration_min)
        || !(1..=50).contains(&capacity)
        || client_ids.is_empty()
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let Some(start_norm) = normalize_hhmm(start_time) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let unique: std::collections::HashSet<i64> = client_ids.iter().copied().collect();
    if capacity < unique.len() as i64 {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(sd) = start_date {
        if !sd.is_empty() && !is_valid_date(sd) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(ed) = end_date {
        if !ed.is_empty() && !is_valid_date(ed) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let (Some(sd), Some(ed)) = (start_date, end_date) {
        if !sd.is_empty() && !ed.is_empty() && sd > ed {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    Ok(start_norm)
}

async fn create_recurring_series(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(trainer_id): Path<i64>,
    Json(payload): Json<RecurringSeriesInput>,
) -> Result<(StatusCode, Json<RecurringSeriesResponse>), StatusCode> {
    let mut conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    let capacity = payload.capacity.unwrap_or(1);
    let start_date = payload
        .start_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let end_date = payload
        .end_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let start_time = validate_series_input(
        payload.day_of_week,
        &payload.start_time,
        payload.duration_min,
        capacity,
        &payload.client_ids,
        start_date.as_deref(),
        end_date.as_deref(),
    )?;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut seen = std::collections::HashSet::new();
    for client_id in &payload.client_ids {
        if !seen.insert(*client_id) {
            continue;
        }
        let _ = require_active_link(&tx, trainer_id, *client_id)?;
    }
    tx.execute(
        "INSERT INTO recurring_series
            (trainer_id, day_of_week, start_time, duration_min, capacity, start_date, end_date)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            trainer_id,
            payload.day_of_week,
            &start_time,
            payload.duration_min,
            capacity,
            start_date.as_deref(),
            end_date.as_deref(),
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let series_id = tx.last_insert_rowid();
    for client_id in &payload.client_ids {
        tx.execute(
            "INSERT OR IGNORE INTO recurring_series_participants (series_id, client_id) VALUES (?1, ?2)",
            (series_id, client_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    let trainer_tz = user_timezone(&tx, trainer_id);
    let today = local_today_for_tz(trainer_tz);
    let today_day = days_from_civil(today.year() as i64, today.month() as i64, today.day() as i64);
    generate_series_for_range(&tx, trainer_id, today_day, today_day + 56)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let created = load_recurring_series_response(&conn, series_id)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}

#[derive(Deserialize)]
struct UpdateRecurringSeriesInput {
    day_of_week: Option<i64>,
    start_time: Option<String>,
    duration_min: Option<i64>,
    capacity: Option<i64>,
    client_ids: Option<Vec<i64>>,
    start_date: Option<String>,
    end_date: Option<String>,
}

async fn update_recurring_series(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((trainer_id, series_id)): Path<(i64, i64)>,
    Json(payload): Json<UpdateRecurringSeriesInput>,
) -> Result<Json<RecurringSeriesResponse>, StatusCode> {
    let mut conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    let current = load_recurring_series_response(&conn, series_id)?
        .filter(|s| s.trainer_id == trainer_id && s.active)
        .ok_or(StatusCode::NOT_FOUND)?;
    let day_of_week = payload.day_of_week.unwrap_or(current.day_of_week);
    let start_time_raw = payload.start_time.clone().unwrap_or(current.start_time.clone());
    let duration_min = payload.duration_min.unwrap_or(current.duration_min);
    let capacity = payload.capacity.unwrap_or(current.capacity);
    let client_ids: Vec<i64> = payload
        .client_ids
        .unwrap_or_else(|| current.participants.iter().map(|p| p.client_id).collect());
    let start_date = payload
        .start_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let end_date = payload
        .end_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let start_time = validate_series_input(
        day_of_week,
        &start_time_raw,
        duration_min,
        capacity,
        &client_ids,
        start_date.as_deref(),
        end_date.as_deref(),
    )?;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    for client_id in &client_ids {
        let _ = require_active_link(&tx, trainer_id, *client_id)?;
    }
    // Cancel/remove future generated occurrences for this series and regenerate below.
    tx.execute(
        "UPDATE slot_bookings SET status = 'canceled', cancel_reason = 'Recurring schedule updated',
                canceled_by = ?2
         WHERE recurring_series_id = ?1
           AND status IN ('pending_approval', 'confirmed', 'cancel_requested')
           AND slot_id IN (SELECT id FROM trainer_slots WHERE replace(starts_at, 'T', ' ') > datetime('now'))",
        (series_id, trainer_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute(
        "DELETE FROM trainer_slots
         WHERE recurring_series_id = ?1
           AND replace(starts_at, 'T', ' ') > datetime('now')
           AND NOT EXISTS (
               SELECT 1 FROM slot_bookings b WHERE b.slot_id = trainer_slots.id
                 AND b.status IN ('pending_approval', 'confirmed', 'cancel_requested')
           )",
        [series_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute(
        "UPDATE recurring_series SET day_of_week = ?1, start_time = ?2, duration_min = ?3,
                capacity = ?4, start_date = ?5, end_date = ?6
         WHERE id = ?7 AND trainer_id = ?8",
        (
            day_of_week,
            &start_time,
            duration_min,
            capacity,
            start_date.as_deref(),
            end_date.as_deref(),
            series_id,
            trainer_id,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute(
        "DELETE FROM recurring_series_participants WHERE series_id = ?1",
        [series_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    for client_id in &client_ids {
        tx.execute(
            "INSERT OR IGNORE INTO recurring_series_participants (series_id, client_id) VALUES (?1, ?2)",
            (series_id, client_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    let trainer_tz = user_timezone(&tx, trainer_id);
    let today = local_today_for_tz(trainer_tz);
    let today_day = days_from_civil(today.year() as i64, today.month() as i64, today.day() as i64);
    generate_series_for_range(&tx, trainer_id, today_day, today_day + 56)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let updated = load_recurring_series_response(&conn, series_id)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

async fn delete_recurring_series(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((trainer_id, series_id)): Path<(i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    let mut conn = state.db.lock().await;
    require_self_trainer(&conn, &headers, trainer_id)?;
    let exists: Option<i64> = conn
        .query_row(
            "SELECT id FROM recurring_series WHERE id = ?1 AND trainer_id = ?2 AND active = 1",
            (series_id, trainer_id),
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if exists.is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute(
        "UPDATE slot_bookings SET status = 'canceled', cancel_reason = 'Recurring schedule removed',
                canceled_by = ?2
         WHERE recurring_series_id = ?1
           AND status IN ('pending_approval', 'confirmed', 'cancel_requested')
           AND slot_id IN (SELECT id FROM trainer_slots WHERE replace(starts_at, 'T', ' ') > datetime('now'))",
        (series_id, trainer_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute(
        "DELETE FROM trainer_slots
         WHERE recurring_series_id = ?1
           AND replace(starts_at, 'T', ' ') > datetime('now')
           AND NOT EXISTS (
               SELECT 1 FROM slot_bookings b WHERE b.slot_id = trainer_slots.id
                 AND b.status IN ('pending_approval', 'confirmed', 'cancel_requested')
           )",
        [series_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute(
        "UPDATE recurring_series SET active = 0 WHERE id = ?1",
        [series_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

// --- bookings, reschedules, approvals --------------------------------------

fn trainer_cutoff_hours(conn: &rusqlite::Connection, trainer_id: i64) -> i64 {
    conn.query_row(
        "SELECT COALESCE(cancel_cutoff_hours, 24) FROM users WHERE id = ?1",
        [trainer_id],
        |row| row.get(0),
    )
    .unwrap_or(24)
}

fn trainer_advance_days(conn: &rusqlite::Connection, trainer_id: i64) -> i64 {
    conn.query_row(
        "SELECT COALESCE(advance_booking_days, 365) FROM users WHERE id = ?1",
        [trainer_id],
        |row| row.get(0),
    )
    .unwrap_or(365)
}

fn within_advance_window(conn: &rusqlite::Connection, starts_at: &str, trainer_id: i64) -> bool {
    let days = trainer_advance_days(conn, trainer_id);
    conn.query_row(
        "SELECT replace(?1, 'T', ' ') <= datetime('now', printf('+%d days', ?2))",
        (starts_at, days),
        |row| row.get::<_, i64>(0),
    )
    .unwrap_or(0)
        != 0
}

fn hours_until_starts(conn: &rusqlite::Connection, starts_at: &str) -> f64 {
    conn.query_row(
        "SELECT (julianday(replace(?1, 'T', ' ')) - julianday('now')) * 24.0",
        [starts_at],
        |row| row.get::<_, Option<f64>>(0),
    )
    .optional()
    .ok()
    .flatten()
    .flatten()
    .unwrap_or(0.0)
}

#[derive(Serialize)]
struct BookingPolicyResponse {
    cancel_cutoff_hours: i64,
    advance_booking_days: i64,
}

async fn get_my_booking_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<BookingPolicyResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    Ok(Json(BookingPolicyResponse {
        cancel_cutoff_hours: trainer_cutoff_hours(&conn, authed.id),
        advance_booking_days: trainer_advance_days(&conn, authed.id),
    }))
}

async fn get_trainer_booking_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(trainer_id): Path<i64>,
) -> Result<Json<BookingPolicyResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let _authed = require_auth(&headers, &conn)?;
    if !user_exists(&conn, trainer_id)? {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Json(BookingPolicyResponse {
        cancel_cutoff_hours: trainer_cutoff_hours(&conn, trainer_id),
        advance_booking_days: trainer_advance_days(&conn, trainer_id),
    }))
}

#[derive(Deserialize)]
struct UpdateBookingPolicyRequest {
    cancel_cutoff_hours: Option<i64>,
    advance_booking_days: Option<i64>,
}

async fn update_my_booking_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateBookingPolicyRequest>,
) -> Result<Json<BookingPolicyResponse>, StatusCode> {
    if let Some(hours) = payload.cancel_cutoff_hours {
        if !(0..=336).contains(&hours) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(days) = payload.advance_booking_days {
        if !(0..=365).contains(&days) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !user_is_coach(&conn, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let cutoff = payload
        .cancel_cutoff_hours
        .unwrap_or_else(|| trainer_cutoff_hours(&conn, authed.id));
    let advance = payload
        .advance_booking_days
        .unwrap_or_else(|| trainer_advance_days(&conn, authed.id));
    conn.execute(
        "UPDATE users SET cancel_cutoff_hours = ?1, advance_booking_days = ?2 WHERE id = ?3",
        (cutoff, advance, authed.id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(BookingPolicyResponse {
        cancel_cutoff_hours: cutoff,
        advance_booking_days: advance,
    }))
}

#[derive(Serialize)]
struct ClientBookingRow {
    booking_id: i64,
    slot_id: i64,
    status: String,
    starts_at: String,
    ends_at: String,
    trainer_id: i64,
    trainer_name: String,
    cancel_reason: Option<String>,
    late_cancel: bool,
    recurring_booking_id: Option<i64>,
    reschedule_from_starts_at: Option<String>,
    cancel_scope: String,
    reschedule_scope: String,
}

#[derive(Serialize)]
struct ClientAvailableSlot {
    slot_id: i64,
    trainer_id: i64,
    trainer_name: String,
    starts_at: String,
    ends_at: String,
    spots_remaining: i64,
    cancel_cutoff_hours: i64,
}

#[derive(Serialize)]
struct ClientTrainerSummary {
    trainer_id: i64,
    name: String,
    calendar_shared: bool,
    cancel_cutoff_hours: i64,
    advance_booking_days: i64,
}

#[derive(Serialize)]
struct ClientWeeklyScheduleRow {
    series_id: i64,
    trainer_id: i64,
    trainer_name: String,
    day_of_week: i64,
    start_time: String,
    duration_min: i64,
    capacity: i64,
    participants_count: i64,
}

#[derive(Serialize)]
struct MySessionsResponse {
    bookings: Vec<ClientBookingRow>,
    available_slots: Vec<ClientAvailableSlot>,
    trainers: Vec<ClientTrainerSummary>,
    weekly_schedule: Vec<ClientWeeklyScheduleRow>,
}

#[derive(Deserialize)]
struct MySessionsQuery {
    from: Option<String>,
    to: Option<String>,
}

async fn my_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<MySessionsQuery>,
) -> Result<Json<MySessionsResponse>, StatusCode> {
    let from = query.from.filter(|s| !s.trim().is_empty());
    let to = query.to.filter(|s| !s.trim().is_empty());
    if let Some(s) = from.as_deref() {
        if !is_valid_date(s) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let Some(s) = to.as_deref() {
        if !is_valid_date(s) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    if let (Some(f), Some(t)) = (from.as_deref(), to.as_deref()) {
        if f > t {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let tz = user_timezone(&conn, authed.id);
    let from_bound = from
        .as_deref()
        .and_then(|f| local_wall_to_utc_naive(f, "00:00", tz));
    let to_bound = to
        .as_deref()
        .and_then(|t| local_wall_to_utc_naive(t, "23:59:59", tz));
    let bookings: Vec<ClientBookingRow> = {
        let mut stmt = conn
            .prepare(
                "SELECT b.id, s.id, b.status, s.starts_at, s.ends_at, s.trainer_id, u.name,
                        b.cancel_reason, b.late_cancel, b.recurring_booking_id,
                        (SELECT ts.starts_at FROM slot_bookings rb JOIN trainer_slots ts ON ts.id = rb.slot_id WHERE rb.id = b.reschedule_from_booking_id),
                        b.cancel_scope, b.reschedule_scope
                 FROM slot_bookings b
                 JOIN trainer_slots s ON s.id = b.slot_id
                 JOIN users u ON u.id = s.trainer_id
                 WHERE b.client_id = ?1
                   AND b.status IN ('pending_approval', 'confirmed', 'cancel_requested')
                   AND replace(s.ends_at, 'T', ' ') > datetime('now')
                 ORDER BY s.starts_at",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([authed.id], |row| {
                Ok(ClientBookingRow {
                    booking_id: row.get(0)?,
                    slot_id: row.get(1)?,
                    status: row.get(2)?,
                    starts_at: row.get(3)?,
                    ends_at: row.get(4)?,
                    trainer_id: row.get(5)?,
                    trainer_name: row.get(6)?,
                    cancel_reason: row.get(7)?,
                    late_cancel: row.get::<_, i64>(8)? != 0,
                    recurring_booking_id: row.get(9)?,
                    reschedule_from_starts_at: row.get(10)?,
                    cancel_scope: row.get(11)?,
                    reschedule_scope: row.get(12)?,
                })
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows.into_iter()
            .map(|mut row| {
                row.starts_at = utc_naive_to_local_string(&row.starts_at, tz);
                row.ends_at = utc_naive_to_local_string(&row.ends_at, tz);
                row.reschedule_from_starts_at =
                    convert_utc_opt_to_local(row.reschedule_from_starts_at, tz);
                row
            })
            .collect()
    };
    let available_slots: Vec<ClientAvailableSlot> = {
        let mut stmt = conn
            .prepare(
                "SELECT s.id, s.trainer_id, u.name, s.starts_at, s.ends_at,
                        s.capacity - (SELECT COUNT(*) FROM slot_bookings sb WHERE sb.slot_id = s.id AND sb.status = 'confirmed')
                 FROM workspace_members cm
                 JOIN workspace_members tm ON tm.workspace_id = cm.workspace_id
                      AND tm.role IN ('owner', 'coach') AND tm.status = 'active'
                 JOIN workspaces w ON w.id = cm.workspace_id AND w.kind IN ('coaching', 'gym')
                 JOIN users u ON u.id = tm.user_id
                 JOIN trainer_slots s ON s.trainer_id = tm.user_id AND s.status = 'open'
                 WHERE cm.user_id = ?1 AND cm.role = 'client' AND cm.status = 'active' AND cm.calendar_shared = 1
                   AND replace(s.starts_at, 'T', ' ') > datetime('now')
                   AND replace(s.starts_at, 'T', ' ') <= datetime('now', printf('+%d days', COALESCE(u.advance_booking_days, 365)))
                   AND (?2 IS NULL OR s.starts_at >= ?2)
                   AND (?3 IS NULL OR s.starts_at <= ?3)
                   AND s.capacity > (SELECT COUNT(*) FROM slot_bookings sb WHERE sb.slot_id = s.id AND sb.status = 'confirmed')
                 GROUP BY s.id
                 ORDER BY s.starts_at LIMIT 500",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map(rusqlite::params![authed.id, from_bound, to_bound], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows.into_iter()
            .map(|(slot_id, trainer_id, trainer_name, starts_at, ends_at, spots_remaining)| {
                let cut = trainer_cutoff_hours(&conn, trainer_id);
                ClientAvailableSlot {
                    slot_id,
                    trainer_id,
                    trainer_name,
                    starts_at: utc_naive_to_local_string(&starts_at, tz),
                    ends_at: utc_naive_to_local_string(&ends_at, tz),
                    spots_remaining,
                    cancel_cutoff_hours: cut,
                }
            })
            .collect()
    };
    let trainers: Vec<ClientTrainerSummary> = {
        let mut stmt = conn
            .prepare(
                "SELECT tm.user_id, u.name, MAX(cm.calendar_shared), MAX(COALESCE(u.advance_booking_days, 365))
                 FROM workspace_members cm
                 JOIN workspace_members tm ON tm.workspace_id = cm.workspace_id
                      AND tm.role IN ('owner', 'coach') AND tm.status = 'active'
                 JOIN workspaces w ON w.id = cm.workspace_id AND w.kind IN ('coaching', 'gym')
                 JOIN users u ON u.id = tm.user_id
                 WHERE cm.user_id = ?1 AND cm.role = 'client' AND cm.status = 'active'
                   AND tm.user_id != ?1
                 GROUP BY tm.user_id, u.name
                 ORDER BY u.name",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([authed.id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows.into_iter()
            .map(|(trainer_id, name, shared, advance_days)| ClientTrainerSummary {
                trainer_id,
                name,
                calendar_shared: shared != 0,
                cancel_cutoff_hours: trainer_cutoff_hours(&conn, trainer_id),
                advance_booking_days: advance_days,
            })
            .collect()
    };
    let weekly_schedule: Vec<ClientWeeklyScheduleRow> = {
        let mut stmt = conn
            .prepare(
                "SELECT rs.id, rs.trainer_id, u.name, rs.day_of_week, rs.start_time,
                        rs.duration_min, rs.capacity,
                        (SELECT COUNT(*) FROM recurring_series_participants p2 WHERE p2.series_id = rs.id)
                 FROM recurring_series rs
                 JOIN recurring_series_participants p ON p.series_id = rs.id AND p.client_id = ?1
                 JOIN users u ON u.id = rs.trainer_id
                 WHERE rs.active = 1
                 ORDER BY rs.day_of_week, rs.start_time, rs.id",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map([authed.id], |row| {
                Ok(ClientWeeklyScheduleRow {
                    series_id: row.get(0)?,
                    trainer_id: row.get(1)?,
                    trainer_name: row.get(2)?,
                    day_of_week: row.get(3)?,
                    start_time: row.get(4)?,
                    duration_min: row.get(5)?,
                    capacity: row.get(6)?,
                    participants_count: row.get(7)?,
                })
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows.into_iter()
            .map(|mut row| {
                let trainer_tz = user_timezone(&conn, row.trainer_id);
                if let Some((dow, time)) = next_wall_occurrence_in_viewer(
                    row.day_of_week,
                    &row.start_time,
                    trainer_tz,
                    tz,
                ) {
                    row.day_of_week = dow;
                    row.start_time = time;
                }
                row
            })
            .collect()
    };
    Ok(Json(MySessionsResponse {
        bookings,
        available_slots,
        trainers,
        weekly_schedule,
    }))
}

fn shift_datetime(conn: &rusqlite::Connection, dt: &str, delta_min: i64) -> Result<String, StatusCode> {
    conn.query_row(
        "SELECT strftime('%Y-%m-%dT%H:%M:00', replace(?1, 'T', ' '), ?2)",
        (dt, format!("{delta_min} minutes")),
        |r| r.get(0),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn apply_series_reschedule(
    conn: &rusqlite::Connection,
    recurring_id: i64,
    old_slot: &SlotRow,
    new_slot: &SlotRow,
    skip_ids: &[i64],
    actor_id: i64,
) -> Result<(), StatusCode> {
    let delta_min: i64 = conn
        .query_row(
            "SELECT CAST(ROUND((julianday(replace(?1, 'T', ' ')) - julianday(replace(?2, 'T', ' '))) * 1440) AS INTEGER)",
            (&new_slot.starts_at, &old_slot.starts_at),
            |r| r.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    // Update recurring template to the new weekday/time/duration in trainer-local wall time.
    let trainer_tz = user_timezone(conn, new_slot.trainer_id);
    let local_new_start = utc_naive_to_local_string(&new_slot.starts_at, trainer_tz);
    let weekday: i64 = NaiveDate::parse_from_str(&local_new_start[..10], "%Y-%m-%d")
        .map(|d| d.weekday().num_days_from_monday() as i64)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let duration_min: i64 = conn
        .query_row(
            "SELECT CAST(ROUND((julianday(replace(?2, 'T', ' ')) - julianday(replace(?1, 'T', ' '))) * 1440) AS INTEGER)",
            (&new_slot.starts_at, &new_slot.ends_at),
            |r| r.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    conn.execute(
        "UPDATE recurring_bookings SET day_of_week = ?1, start_time = ?2, duration_min = ?3 WHERE id = ?4",
        (weekday, &local_new_start[11..16], duration_min, recurring_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut stmt = conn
        .prepare(
            "SELECT b.id, b.slot_id, s.starts_at, s.ends_at, s.capacity, b.client_id, b.subscription_id
             FROM slot_bookings b JOIN trainer_slots s ON s.id = b.slot_id
             WHERE b.recurring_booking_id = ?1
               AND b.status IN ('confirmed', 'pending_approval')
               AND replace(s.starts_at, 'T', ' ') > datetime('now')",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([recurring_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, Option<i64>>(6)?,
            ))
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    drop(stmt);
    for (bid, _old_slot_id, starts, ends, capacity, client_id, sub_id) in rows {
        if skip_ids.contains(&bid) {
            continue;
        }
        let new_starts = shift_datetime(conn, &starts, delta_min)?;
        let new_ends = shift_datetime(conn, &ends, delta_min)?;
        let existing: Option<i64> = conn
            .query_row(
                "SELECT s.id FROM trainer_slots s
                 WHERE s.trainer_id = ?1 AND s.starts_at = ?2 AND s.ends_at = ?3 AND s.status = 'open'
                   AND s.capacity > (SELECT COUNT(*) FROM slot_bookings b WHERE b.slot_id = s.id AND b.status = 'confirmed')
                 ORDER BY s.id LIMIT 1",
                (new_slot.trainer_id, &new_starts, &new_ends),
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let target_slot = match existing {
            Some(id) => id,
            None => {
                conn.execute(
                    "INSERT INTO trainer_slots (trainer_id, starts_at, ends_at, capacity) VALUES (?1, ?2, ?3, ?4)",
                    (new_slot.trainer_id, &new_starts, &new_ends, capacity.max(1)),
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                conn.last_insert_rowid()
            }
        };
        conn.execute(
            "UPDATE slot_bookings SET status = 'canceled', cancel_reason = 'Rescheduled (series)', canceled_by = ?2 WHERE id = ?1",
            (bid, actor_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        conn.execute(
            "INSERT INTO slot_bookings (slot_id, client_id, subscription_id, status, reschedule_from_booking_id, reschedule_scope, recurring_booking_id)
             VALUES (?1, ?2, ?3, 'confirmed', ?4, 'future', ?5)",
            (target_slot, client_id, sub_id, bid, recurring_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    Ok(())
}

fn apply_series_cancel_future(
    conn: &rusqlite::Connection,
    recurring_id: i64,
    actor_id: i64,
    reason: Option<&str>,
    late: bool,
) -> Result<(), StatusCode> {
    conn.execute(
        "UPDATE recurring_bookings SET active = 0 WHERE id = ?1",
        [recurring_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    conn.execute(
        "UPDATE slot_bookings SET status = 'canceled', cancel_reason = COALESCE(?1, cancel_reason),
                canceled_by = ?2, late_cancel = ?3, cancel_scope = 'future'
         WHERE recurring_booking_id = ?4 AND status IN ('pending_approval', 'confirmed', 'cancel_requested')
           AND slot_id IN (SELECT id FROM trainer_slots WHERE replace(starts_at, 'T', ' ') > datetime('now'))",
        (reason, actor_id, if late { 1 } else { 0 }, recurring_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(())
}

enum BookingError {
    Status(StatusCode),
    Message(StatusCode, String),
}

impl From<StatusCode> for BookingError {
    fn from(status: StatusCode) -> Self {
        BookingError::Status(status)
    }
}

impl IntoResponse for BookingError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            BookingError::Status(status) => (
                status,
                status.canonical_reason().unwrap_or("Request failed").to_string(),
            ),
            BookingError::Message(status, message) => (status, message),
        };
        (status, Json(serde_json::json!({ "error": message }))).into_response()
    }
}

fn check_booking_entitlement(
    conn: &rusqlite::Connection,
    trainer_id: i64,
    client_id: i64,
    slot_starts_at: &str,
) -> Result<Option<i64>, BookingError> {
    let active_plans: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM trainer_plans WHERE trainer_id = ?1 AND active = 1",
            [trainer_id],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if active_plans == 0 {
        return Ok(None);
    }
    let sub: Option<(i64, i64)> = conn
        .query_row(
            "SELECT id, sessions_per_week FROM subscriptions
             WHERE trainer_id = ?1 AND client_id = ?2 AND status = 'active'
               AND (ends_at IS NULL OR ends_at = '' OR ends_at >= date('now', 'localtime'))
             ORDER BY id DESC LIMIT 1",
            (trainer_id, client_id),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((sub_id, per_week)) = sub else {
        return Err(BookingError::Message(
            StatusCode::BAD_REQUEST,
            "No active coaching subscription for this trainer.".to_string(),
        ));
    };
    if per_week <= 0 {
        return Ok(Some(sub_id));
    }
    let tz = user_timezone(conn, trainer_id);
    let local_start = utc_naive_to_local_string(slot_starts_at, tz);
    let Ok(date) = NaiveDate::parse_from_str(&local_start[..10], "%Y-%m-%d") else {
        return Ok(Some(sub_id));
    };
    let dow = date.weekday().num_days_from_monday() as i64;
    let monday = date - chrono::Duration::days(dow);
    let sunday_next = monday + chrono::Duration::days(7);
    let week_start_utc = local_wall_to_utc_naive(&monday.format("%Y-%m-%d").to_string(), "00:00", tz)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let week_end_utc = local_wall_to_utc_naive(&sunday_next.format("%Y-%m-%d").to_string(), "00:00", tz)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let booked: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM slot_bookings b
             JOIN trainer_slots s ON s.id = b.slot_id
             WHERE b.client_id = ?1 AND s.trainer_id = ?2
               AND b.status = 'confirmed'
               AND s.starts_at >= ?3 AND s.starts_at < ?4",
            (client_id, trainer_id, &week_start_utc, &week_end_utc),
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if booked >= per_week {
        return Err(BookingError::Message(
            StatusCode::BAD_REQUEST,
            format!("Weekly session limit reached ({booked} of {per_week} confirmed for this week)."),
        ));
    }
    Ok(Some(sub_id))
}

async fn create_slot_booking(
    State(state): State<AppState>,
    Path(slot_id): Path<i64>,
    Json(payload): Json<CreateSlotBookingRequest>,
) -> Result<(StatusCode, Json<SlotBookingResponse>), BookingError> {
    let scope = match payload.scope.as_deref() {
        None | Some("this") => "this",
        Some("future") => "future",
        _ => return Err(BookingError::from(StatusCode::BAD_REQUEST)),
    };
    let mut conn = state.db.lock().await;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some(slot) = load_slot(&tx, slot_id)? else {
        return Err(BookingError::from(StatusCode::NOT_FOUND));
    };
    if slot.status != "open" {
        return Err(BookingError::from(StatusCode::BAD_REQUEST));
    }
    let calendar_shared = require_active_link(&tx, slot.trainer_id, payload.client_id)?;
    check_subscription_for(&tx, payload.subscription_id, slot.trainer_id, payload.client_id)?;

    let is_trainer_booking = payload.booked_by == Some(slot.trainer_id);
    if !is_trainer_booking && !calendar_shared {
        return Err(BookingError::from(StatusCode::FORBIDDEN));
    }
    if !is_trainer_booking {
        let slot_is_past: i64 = tx
            .query_row(
                "SELECT replace(?1, 'T', ' ') <= datetime('now')",
                [&slot.starts_at],
                |row| row.get(0),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if slot_is_past != 0 {
            return Err(BookingError::from(StatusCode::BAD_REQUEST));
        }
    }
    if !is_trainer_booking && !within_advance_window(&tx, &slot.starts_at, slot.trainer_id) {
        return Err(BookingError::from(StatusCode::BAD_REQUEST));
    }
    let mut effective_subscription_id = payload.subscription_id;
    if !is_trainer_booking && payload.reschedule_from_booking_id.is_none() {
        if let Some(sub_id) =
            check_booking_entitlement(&tx, slot.trainer_id, payload.client_id, &slot.starts_at)?
        {
            if effective_subscription_id.is_none() {
                effective_subscription_id = Some(sub_id);
            }
        }
    }

    let mut old_info: Option<(i64, i64, Option<i64>, String, String)> = None;
    if let Some(old_id) = payload.reschedule_from_booking_id {
        let old: Option<(i64, i64, String, i64, Option<i64>, String, String)> = tx
            .query_row(
                "SELECT b.client_id, b.slot_id, b.status, s.trainer_id, b.recurring_booking_id, s.starts_at, s.ends_at
                 FROM slot_bookings b JOIN trainer_slots s ON s.id = b.slot_id WHERE b.id = ?1",
                [old_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?)),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let Some((old_client, old_slot, old_status, old_trainer, rec_id, old_starts, old_ends)) = old else {
            return Err(BookingError::from(StatusCode::NOT_FOUND));
        };
        if old_client != payload.client_id {
            return Err(BookingError::from(StatusCode::FORBIDDEN));
        }
        if old_trainer != slot.trainer_id {
            return Err(BookingError::from(StatusCode::FORBIDDEN));
        }
        if old_status != "confirmed" {
            return Err(BookingError::from(StatusCode::BAD_REQUEST));
        }
        if old_slot == slot_id {
            return Err(BookingError::from(StatusCode::BAD_REQUEST));
        }
        old_info = Some((old_slot, old_id, rec_id, old_starts, old_ends));
    }

    let cutoff = trainer_cutoff_hours(&tx, slot.trainer_id);
    let within_policy = match old_info.as_ref() {
        Some((_, _, _, old_starts, _)) => hours_until_starts(&tx, old_starts) >= cutoff as f64,
        None => true,
    };
    if old_info.is_some() && !is_trainer_booking && !within_policy {
        return Err(BookingError::from(StatusCode::BAD_REQUEST));
    }
    let status = if is_trainer_booking || old_info.is_some() {
        "confirmed"
    } else {
        "pending_approval"
    };

    let duplicate: Option<i64> = tx
        .query_row(
            "SELECT id FROM slot_bookings WHERE slot_id = ?1 AND client_id = ?2 AND status IN ('pending_approval', 'confirmed') LIMIT 1",
            (slot_id, payload.client_id),
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if duplicate.is_some() {
        return Err(BookingError::from(StatusCode::CONFLICT));
    }

    let overlapping: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM slot_bookings b
             JOIN trainer_slots s ON s.id = b.slot_id
             WHERE b.client_id = ?1
               AND b.status IN ('pending_approval', 'confirmed', 'cancel_requested')
               AND (?2 IS NULL OR b.id != ?2)
               AND replace(s.starts_at, 'T', ' ') < replace(?3, 'T', ' ')
               AND replace(s.ends_at, 'T', ' ') > replace(?4, 'T', ' ')",
            rusqlite::params![
                payload.client_id,
                payload.reschedule_from_booking_id,
                &slot.ends_at,
                &slot.starts_at
            ],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if overlapping > 0 {
        return Err(BookingError::from(StatusCode::CONFLICT));
    }

    let confirmed: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM slot_bookings WHERE slot_id = ?1 AND status = 'confirmed'",
            [slot_id],
            |row| row.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if confirmed >= slot.capacity {
        return Err(BookingError::from(StatusCode::CONFLICT));
    }
    let recurring_id = old_info.as_ref().and_then(|x| x.2);
    tx.execute(
        "INSERT INTO slot_bookings (slot_id, client_id, subscription_id, status, reschedule_from_booking_id, reschedule_scope, recurring_booking_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            slot_id,
            payload.client_id,
            effective_subscription_id,
            status,
            payload.reschedule_from_booking_id,
            if old_info.is_some() { scope } else { "this" },
            recurring_id,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let booking_id = tx.last_insert_rowid();

    let actor_id = payload.booked_by.unwrap_or(payload.client_id);
    let moved_immediately = old_info.is_some() && (is_trainer_booking || within_policy);
    if moved_immediately {
        if let Some((old_slot_id, old_id, rec_id, _, _)) = old_info.as_ref() {
            if scope == "future" {
                if let Some(rec_id) = rec_id {
                    let old_slot_row = load_slot(&tx, *old_slot_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
                    apply_series_reschedule(&tx, *rec_id, &old_slot_row, &slot, &[*old_id, booking_id], actor_id)?;
                }
            }
            tx.execute(
                "UPDATE slot_bookings SET status = 'canceled', cancel_reason = 'Rescheduled', canceled_by = ?2, late_cancel = 0 WHERE id = ?1 AND status = 'confirmed'",
                (*old_id, actor_id),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
    }

    let created = load_slot_booking(&tx, booking_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let slot_time = slot.starts_at.replace('T', " ");
    let ws = shared_workspace_id(&conn, slot.trainer_id, payload.client_id).ok().flatten();
    let client_name = user_name(&conn, payload.client_id);
    let trainer_name = user_name(&conn, slot.trainer_id);
    let scope_note = if scope == "future" { " (all future sessions)" } else { "" };
    if let Some((_, _, _, old_starts, _)) = &old_info {
        let old_time = old_starts.replace('T', " ");
        if is_trainer_booking {
            notify_user(
                &state,
                &conn,
                payload.client_id,
                Some(slot.trainer_id),
                ws,
                None,
                "booking_rescheduled",
                &format!("{} moved your session", trainer_name),
                &format!("{} → {}{}", old_time, slot_time, scope_note),
            );
        } else if within_policy {
            notify_user(
                &state,
                &conn,
                slot.trainer_id,
                Some(payload.client_id),
                ws,
                None,
                "booking_rescheduled",
                &format!("{} rescheduled a session", client_name),
                &format!("{} → {}{}", old_time, slot_time, scope_note),
            );
            notify_user(
                &state,
                &conn,
                payload.client_id,
                None,
                ws,
                None,
                "booking_rescheduled",
                "Session rescheduled",
                &format!("{} → {} with {}", old_time, slot_time, trainer_name),
            );
        } else {
            notify_user(
                &state,
                &conn,
                slot.trainer_id,
                Some(payload.client_id),
                ws,
                None,
                "reschedule_request",
                "Reschedule request",
                &format!("{} requested {} → {}{}", client_name, old_time, slot_time, scope_note),
            );
        }
    } else if is_trainer_booking {
        notify_user(
            &state,
            &conn,
            payload.client_id,
            Some(slot.trainer_id),
            ws,
            None,
            "booking_confirmed",
            "Session booked",
            &format!("{} booked your session for {}", trainer_name, slot_time),
        );
    } else {
        notify_user(
            &state,
            &conn,
            slot.trainer_id,
            Some(payload.client_id),
            ws,
            None,
            "booking_request",
            "Booking request",
            &format!("{} requested a session for {}", client_name, slot_time),
        );
    }

    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_booking(
    State(state): State<AppState>,
    Path(booking_id): Path<i64>,
    Json(payload): Json<BookingActionRequest>,
) -> Result<Json<SlotBookingResponse>, BookingError> {
    if payload.action != "approve" && payload.action != "decline" && payload.action != "cancel" {
        return Err(BookingError::from(StatusCode::BAD_REQUEST));
    }
    let scope = match payload.scope.as_deref() {
        None | Some("this") => "this",
        Some("future") => "future",
        _ => return Err(BookingError::from(StatusCode::BAD_REQUEST)),
    };
    let reason = clean_opt(payload.reason.clone());
    let mut conn = state.db.lock().await;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let booking = load_slot_booking(&tx, booking_id)?.ok_or(StatusCode::NOT_FOUND)?;
    let slot = load_slot(&tx, booking.slot_id)?.ok_or(StatusCode::NOT_FOUND)?;
    let original_status = booking.status.clone();
    let mut old_time_opt: Option<String> = None;
    let mut result_kind = String::new();
    let mut late_flag = false;
    let mut scope_used = scope.to_string();

    match payload.action.as_str() {
        "approve" => {
            if payload.actor_id != slot.trainer_id {
                return Err(BookingError::from(StatusCode::FORBIDDEN));
            }
            if original_status == "pending_approval" {
                if slot.status != "open" {
                    return Err(BookingError::from(StatusCode::BAD_REQUEST));
                }
                let confirmed: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM slot_bookings WHERE slot_id = ?1 AND status = 'confirmed'",
                        [slot.id],
                        |row| row.get(0),
                    )
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                if confirmed >= slot.capacity {
                    return Err(BookingError::from(StatusCode::CONFLICT));
                }
                if let Some(sub_id) =
                    check_booking_entitlement(&tx, slot.trainer_id, booking.client_id, &slot.starts_at)?
                {
                    if booking.subscription_id.is_none() {
                        tx.execute(
                            "UPDATE slot_bookings SET subscription_id = ?2 WHERE id = ?1",
                            (booking_id, sub_id),
                        )
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    }
                }
                tx.execute(
                    "UPDATE slot_bookings SET status = 'confirmed' WHERE id = ?1",
                    [booking_id],
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                if let Some(old_id) = booking.reschedule_from_booking_id {
                    let old: Option<(String, Option<i64>, String)> = tx
                        .query_row(
                            "SELECT b.status, b.recurring_booking_id, s.starts_at FROM slot_bookings b JOIN trainer_slots s ON s.id = b.slot_id WHERE b.id = ?1",
                            [old_id],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                        )
                        .optional()
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    if let Some((old_status, rec_id, old_starts)) = old {
                        old_time_opt = Some(old_starts.replace('T', " "));
                        if booking.reschedule_scope == "future" {
                            if let (Some(rec_id), Some(old_slot_id)) = (rec_id, {
                                tx.query_row("SELECT slot_id FROM slot_bookings WHERE id = ?1", [old_id], |r| r.get::<_, i64>(0)).optional().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                            }) {
                                if let Some(old_slot_row) = load_slot(&tx, old_slot_id)? {
                                    apply_series_reschedule(&tx, rec_id, &old_slot_row, &slot, &[old_id, booking_id], payload.actor_id)?;
                                }
                            }
                        }
                        tx.execute(
                            "UPDATE slot_bookings SET status = 'canceled', cancel_reason = 'Rescheduled', canceled_by = ?2, late_cancel = 0 WHERE id = ?1 AND status = ?3",
                            (old_id, payload.actor_id, &old_status),
                        )
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    }
                    result_kind = "reschedule_approved".to_string();
                } else {
                    result_kind = "approved".to_string();
                }
            } else if original_status == "cancel_requested" {
                late_flag = booking.late_cancel;
                if booking.cancel_scope == "future" {
                    if let Some(rec_id) = booking.recurring_booking_id {
                        apply_series_cancel_future(&tx, rec_id, booking.canceled_by.unwrap_or(payload.actor_id), booking.cancel_reason.as_deref(), true)?;
                    }
                }
                tx.execute(
                    "UPDATE slot_bookings SET status = 'canceled' WHERE id = ?1",
                    [booking_id],
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                result_kind = "cancel_approved".to_string();
            } else {
                return Err(BookingError::from(StatusCode::BAD_REQUEST));
            }
        }
        "decline" => {
            if payload.actor_id != slot.trainer_id {
                return Err(BookingError::from(StatusCode::FORBIDDEN));
            }
            if original_status == "pending_approval" {
                tx.execute(
                    "UPDATE slot_bookings SET status = 'declined' WHERE id = ?1",
                    [booking_id],
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                if let Some(old_id) = booking.reschedule_from_booking_id {
                    if let Some(old_starts) = tx
                        .query_row(
                            "SELECT s.starts_at FROM slot_bookings b JOIN trainer_slots s ON s.id = b.slot_id WHERE b.id = ?1",
                            [old_id],
                            |r| r.get::<_, String>(0),
                        )
                        .optional()
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                    {
                        old_time_opt = Some(old_starts.replace('T', " "));
                    }
                    result_kind = "reschedule_declined".to_string();
                } else {
                    result_kind = "declined".to_string();
                }
            } else if original_status == "cancel_requested" {
                late_flag = true;
                tx.execute(
                    "UPDATE slot_bookings SET status = 'confirmed', cancel_reason = NULL, canceled_by = NULL, late_cancel = 0, cancel_scope = 'this' WHERE id = ?1",
                    [booking_id],
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                result_kind = "cancel_declined".to_string();
            } else {
                return Err(BookingError::from(StatusCode::BAD_REQUEST));
            }
        }
        _ => {
            if payload.actor_id != booking.client_id && payload.actor_id != slot.trainer_id {
                return Err(BookingError::from(StatusCode::FORBIDDEN));
            }
            if payload.actor_id == slot.trainer_id {
                if !matches!(original_status.as_str(), "pending_approval" | "confirmed" | "cancel_requested") {
                    return Err(BookingError::from(StatusCode::BAD_REQUEST));
                }
                if scope == "future" {
                    if let Some(rec_id) = booking.recurring_booking_id {
                        apply_series_cancel_future(&tx, rec_id, payload.actor_id, reason.as_deref(), false)?;
                    }
                }
                tx.execute(
                    "UPDATE slot_bookings SET status = 'canceled', cancel_reason = ?2, canceled_by = ?3, late_cancel = 0, cancel_scope = ?4 WHERE id = ?1",
                    (booking_id, &reason, payload.actor_id, scope),
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                result_kind = "canceled_by_trainer".to_string();
                scope_used = scope.to_string();
            } else {
                if original_status != "pending_approval" && original_status != "confirmed" {
                    return Err(BookingError::from(StatusCode::BAD_REQUEST));
                }
                if original_status == "pending_approval" {
                    if scope == "future" {
                        if let Some(rec_id) = booking.recurring_booking_id {
                            apply_series_cancel_future(&tx, rec_id, payload.actor_id, reason.as_deref(), false)?;
                        }
                    }
                    tx.execute(
                        "UPDATE slot_bookings SET status = 'canceled', cancel_reason = ?2, canceled_by = ?3, late_cancel = 0, cancel_scope = ?4 WHERE id = ?1",
                        (booking_id, &reason, payload.actor_id, scope),
                    )
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    result_kind = "canceled_by_client".to_string();
                    scope_used = scope.to_string();
                } else {
                    let cutoff = trainer_cutoff_hours(&tx, slot.trainer_id);
                    let within = hours_until_starts(&tx, &slot.starts_at) >= cutoff as f64;
                    if !within {
                        return Err(BookingError::from(StatusCode::BAD_REQUEST));
                    }
                    if scope == "future" {
                        if let Some(rec_id) = booking.recurring_booking_id {
                            apply_series_cancel_future(&tx, rec_id, payload.actor_id, reason.as_deref(), false)?;
                        }
                    }
                    tx.execute(
                        "UPDATE slot_bookings SET status = 'canceled', cancel_reason = ?2, canceled_by = ?3, late_cancel = 0, cancel_scope = ?4 WHERE id = ?1",
                        (booking_id, &reason, payload.actor_id, scope),
                    )
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    result_kind = "canceled_by_client".to_string();
                    scope_used = scope.to_string();
                }
            }
        }
    }

    let updated = load_slot_booking(&tx, booking_id)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let slot_time = slot.starts_at.replace('T', " ");
    let new_time = updated
        .reschedule_from_starts_at
        .as_deref()
        .map(|s| s.replace('T', " "))
        .unwrap_or_else(|| slot_time.clone());
    let _ = new_time;
    let ws = shared_workspace_id(&conn, slot.trainer_id, booking.client_id).ok().flatten();
    let client_name = user_name(&conn, booking.client_id);
    let trainer_name = user_name(&conn, slot.trainer_id);
    let reason_text = booking
        .cancel_reason
        .as_deref()
        .map(|r| format!(" Reason: {}", r))
        .unwrap_or_default();
    let scope_text = if scope_used == "future" { " (all future sessions)" } else { "" };
    match result_kind.as_str() {
        "approved" => {
            notify_user(
                &state,
                &conn,
                booking.client_id,
                Some(slot.trainer_id),
                ws,
                None,
                "booking_approved",
                "Booking approved",
                &format!("{} approved your session for {}", trainer_name, slot_time),
            );
        }
        "declined" => {
            notify_user(
                &state,
                &conn,
                booking.client_id,
                Some(slot.trainer_id),
                ws,
                None,
                "booking_declined",
                "Booking declined",
                &format!("{} declined your request for {}", trainer_name, slot_time),
            );
        }
        "reschedule_approved" => {
            let old_time = old_time_opt.unwrap_or_else(|| "original time".to_string());
            notify_user(
                &state,
                &conn,
                booking.client_id,
                Some(slot.trainer_id),
                ws,
                None,
                "booking_rescheduled",
                "Reschedule approved",
                &format!("{} moved your session {} → {}{}", trainer_name, old_time, slot_time, scope_text),
            );
        }
        "reschedule_declined" => {
            let old_time = old_time_opt.unwrap_or_else(|| "original time".to_string());
            notify_user(
                &state,
                &conn,
                booking.client_id,
                Some(slot.trainer_id),
                ws,
                None,
                "reschedule_declined",
                "Reschedule declined",
                &format!("{} declined the move to {}; original session {} remains.", trainer_name, slot_time, old_time),
            );
        }
        "cancel_approved" => {
            notify_user(
                &state,
                &conn,
                booking.client_id,
                Some(slot.trainer_id),
                ws,
                None,
                "cancel_approved",
                "Cancellation approved",
                &format!("{} approved your late cancellation for {}{}", trainer_name, slot_time, scope_text),
            );
        }
        "cancel_declined" => {
            notify_user(
                &state,
                &conn,
                booking.client_id,
                Some(slot.trainer_id),
                ws,
                None,
                "cancel_declined",
                "Cancellation declined",
                &format!("{} declined your cancellation — session {} remains confirmed.", trainer_name, slot_time),
            );
        }
        "canceled_by_trainer" => {
            notify_user(
                &state,
                &conn,
                booking.client_id,
                Some(slot.trainer_id),
                ws,
                None,
                "booking_canceled",
                "Session canceled by trainer",
                &format!("{} canceled your session {}{}{}", trainer_name, slot_time, scope_text, reason_text),
            );
        }
        "canceled_by_client" => {
            notify_user(
                &state,
                &conn,
                slot.trainer_id,
                Some(booking.client_id),
                ws,
                None,
                "booking_canceled",
                "Session canceled",
                &format!("{} canceled the session {}{}{}", client_name, slot_time, scope_text, reason_text),
            );
        }
        "cancel_requested" => {
            let _ = late_flag;
            notify_user(
                &state,
                &conn,
                slot.trainer_id,
                Some(booking.client_id),
                ws,
                None,
                "cancel_request",
                "Late cancellation request",
                &format!("{} requested to cancel {}{}{}", client_name, slot_time, scope_text, reason_text),
            );
            notify_user(
                &state,
                &conn,
                booking.client_id,
                None,
                ws,
                None,
                "cancel_requested",
                "Cancellation requested",
                &format!("Your late cancellation request for {} was sent to {} for approval.", slot_time, trainer_name),
            );
        }
        _ => {}
    }
    Ok(Json(updated))
}

// ---------------------------------------------------------------------------
// Exercise library & recovery check
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone)]
struct ExerciseResponse {
    id: i64,
    name: String,
    muscle_group: String,
    equipment: Option<String>,
    is_custom: bool,
    created_at: String,
    description: String,
    cues: String,
    keywords: String,
    secondary_muscles: String,
    created_by: Option<i64>,
    is_favorite: bool,
}

#[derive(Deserialize)]
struct ListExercisesQuery {
    muscle_group: Option<String>,
    q: Option<String>,
    equipment: Option<String>,
    favorites: Option<bool>,
}

#[derive(Deserialize)]
struct CreateExerciseRequest {
    name: String,
    muscle_group: String,
    equipment: Option<String>,
    description: Option<String>,
    cues: Option<String>,
    keywords: Option<String>,
    secondary_muscles: Option<String>,
}

#[derive(Deserialize)]
struct UpdateExerciseRequest {
    name: Option<String>,
    muscle_group: Option<String>,
    equipment: Option<String>,
    description: Option<String>,
    cues: Option<String>,
    keywords: Option<String>,
    secondary_muscles: Option<String>,
}

#[derive(Serialize)]
struct FavoriteResponse {
    favorite: bool,
}

#[derive(Serialize)]
struct ExerciseRecentSession {
    session_id: i64,
    session_date: String,
    title: String,
}

#[derive(Serialize)]
struct ExerciseHistoryResponse {
    total_sessions: i64,
    last_performed: Option<String>,
    best_weight: Option<f64>,
    best_weight_unit: String,
    best_weight_reps: Option<i64>,
    best_weight_date: Option<String>,
    recent_sessions: Vec<ExerciseRecentSession>,
}

#[derive(Serialize)]
struct ExerciseMediaRow {
    id: i64,
    kind: String,
    url: String,
    thumbnail_url: Option<String>,
    source: String,
    license: String,
    attribution: String,
    demo_only: bool,
    sort_order: i64,
}

#[derive(Serialize)]
struct ExerciseDetailResponse {
    #[serde(flatten)]
    exercise: ExerciseResponse,
    history: ExerciseHistoryResponse,
    media: Vec<ExerciseMediaRow>,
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

const EXERCISE_COLUMNS: &str = "e.id, e.name, e.muscle_group, e.equipment, e.is_custom, e.created_at, e.description, e.cues, e.keywords, e.secondary_muscles, e.created_by, CASE WHEN f.exercise_id IS NOT NULL THEN 1 ELSE 0 END";

fn exercise_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ExerciseResponse> {
    Ok(ExerciseResponse {
        id: row.get(0)?,
        name: row.get(1)?,
        muscle_group: row.get(2)?,
        equipment: row.get(3)?,
        is_custom: row.get::<_, i64>(4)? != 0,
        created_at: row.get(5)?,
        description: row.get(6)?,
        cues: row.get(7)?,
        keywords: row.get(8)?,
        secondary_muscles: row.get(9)?,
        created_by: row.get(10)?,
        is_favorite: row.get::<_, i64>(11)? != 0,
    })
}

fn normalize_text_field(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_string())
}

fn query_search_tokens(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

fn exercise_matches_search(
    ex: &ExerciseResponse,
    aliases: &[String],
    tokens: &[String],
) -> Option<u32> {
    if tokens.is_empty() {
        return Some(0);
    }
    let name_tokens: Vec<String> = ex
        .name
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect();
    let name_join = name_tokens.join(" ");
    let query_join = tokens.join(" ");
    let mut parts = vec![
        ex.name.clone(),
        ex.muscle_group.clone(),
        ex.equipment.clone().unwrap_or_default(),
        ex.description.clone(),
        ex.cues.clone(),
        ex.keywords.clone(),
        ex.secondary_muscles.clone(),
    ];
    parts.extend(aliases.iter().cloned());
    if let Some(eq) = ex.equipment.as_deref() {
        match eq.to_lowercase().as_str() {
            "dumbbell" => parts.push("db dumbbells".to_string()),
            "barbell" => parts.push("bb barbells".to_string()),
            "kettlebell" => parts.push("kb kettlebells kettle bell".to_string()),
            "bodyweight" => parts.push("bw".to_string()),
            _ => {}
        }
    }
    let haystack = parts.join(" ").to_lowercase();
    if !tokens.iter().all(|t| haystack.contains(t)) {
        return None;
    }
    let alias_blob = aliases.join(" ").to_lowercase();
    let keyword_blob = format!(
        "{} {} {}",
        ex.keywords.to_lowercase(),
        ex.secondary_muscles.to_lowercase(),
        ex.equipment.clone().unwrap_or_default().to_lowercase()
    );
    let context_blob = format!(
        "{} {} {}",
        ex.description.to_lowercase(),
        ex.cues.to_lowercase(),
        ex.muscle_group.to_lowercase()
    );
    let mut score: u32 = 100;
    if name_join == query_join {
        score = 1000;
    } else if name_join.starts_with(&query_join) {
        score = 850;
    } else if name_join.contains(&query_join) {
        score = 800;
    } else if tokens.iter().all(|t| name_join.contains(t)) {
        score = 700;
    } else if tokens.iter().all(|t| alias_blob.contains(t)) {
        score = 500;
    } else if tokens.iter().all(|t| keyword_blob.contains(t)) {
        score = 400;
    } else if tokens.iter().all(|t| context_blob.contains(t)) {
        score = 300;
    }
    let name_hits = tokens.iter().filter(|t| name_join.contains(*t)).count() as u32;
    score += name_hits * 15;
    let extra_tokens = name_tokens.len().saturating_sub(tokens.len()) as u32;
    score = score.saturating_sub(extra_tokens.min(30));
    Some(score)
}

async fn list_exercises(
    State(state): State<AppState>,
    headers: HeaderMap,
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
    let equipment = query
        .equipment
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(str::to_lowercase);
    let favorites_only = query.favorites.unwrap_or(false);
    let search_tokens = query
        .q
        .as_deref()
        .map(query_search_tokens)
        .unwrap_or_default();

    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {EXERCISE_COLUMNS}
             FROM exercises e
             LEFT JOIN user_exercise_favorites f
               ON f.exercise_id = e.id AND f.user_id = ?1
             WHERE (?2 IS NULL OR e.muscle_group = ?2)
               AND (?3 IS NULL OR LOWER(COALESCE(e.equipment, '')) = ?3)
               AND (?4 = 0 OR f.exercise_id IS NOT NULL)
             ORDER BY e.muscle_group, e.name COLLATE NOCASE"
        ))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut exercises = stmt
        .query_map(
            (
                authed.id,
                muscle_group.as_deref(),
                equipment.as_deref(),
                if favorites_only { 1 } else { 0 },
            ),
            exercise_from_row,
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if !search_tokens.is_empty() {
        let mut alias_map: std::collections::HashMap<i64, Vec<String>> =
            std::collections::HashMap::new();
        {
            let mut alias_stmt = conn
                .prepare("SELECT exercise_id, alias FROM exercise_aliases")
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let rows = alias_stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            for row in rows {
                let (eid, alias) = row.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                alias_map.entry(eid).or_default().push(alias);
            }
        }
        let empty: Vec<String> = Vec::new();
        let mut scored: Vec<(u32, ExerciseResponse)> = exercises
            .into_iter()
            .filter_map(|ex| {
                let aliases = alias_map.get(&ex.id).unwrap_or(&empty);
                exercise_matches_search(&ex, aliases, &search_tokens).map(|s| (s, ex))
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.muscle_group.cmp(&b.1.muscle_group))
                .then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()))
        });
        exercises = scored.into_iter().map(|(_, ex)| ex).collect();
    }

    Ok(Json(exercises))
}

fn load_exercise_response(
    conn: &rusqlite::Connection,
    user_id: i64,
    exercise_id: i64,
) -> Result<Option<ExerciseResponse>, StatusCode> {
    conn.query_row(
        &format!(
            "SELECT {EXERCISE_COLUMNS}
             FROM exercises e
             LEFT JOIN user_exercise_favorites f
               ON f.exercise_id = e.id AND f.user_id = ?2
             WHERE e.id = ?1"
        ),
        (exercise_id, user_id),
        exercise_from_row,
    )
    .optional()
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn create_exercise(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateExerciseRequest>,
) -> Result<(StatusCode, Json<ExerciseResponse>), StatusCode> {
    let name = payload.name.trim().to_string();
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
    let description = normalize_text_field(payload.description).unwrap_or_default();
    let cues = normalize_text_field(payload.cues).unwrap_or_default();
    let keywords = normalize_text_field(payload.keywords).unwrap_or_default();
    let secondary_muscles = normalize_text_field(payload.secondary_muscles).unwrap_or_default();

    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;

    // Duplicate check: exact name, aliases, and normalized/compact keys.
    if find_exercise_by_name(&conn, &name)?.is_some() {
        return Err(StatusCode::CONFLICT);
    }

    if let Err(err) = conn.execute(
        "INSERT INTO exercises
            (name, muscle_group, equipment, is_custom, description, cues, keywords, secondary_muscles, created_by)
         VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7, ?8)",
        (
            &name,
            &muscle_group,
            equipment.as_deref(),
            &description,
            &cues,
            &keywords,
            &secondary_muscles,
            authed.id,
        ),
    ) {
        return Err(if is_constraint_violation(&err) {
            StatusCode::CONFLICT
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        });
    }

    let id = conn.last_insert_rowid();
    let created = load_exercise_response(&conn, authed.id, id)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn get_exercise(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(exercise_id): Path<i64>,
) -> Result<Json<ExerciseDetailResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let exercise = load_exercise_response(&conn, authed.id, exercise_id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Exercise not found"))?;

    let preferred_unit: String = conn
        .query_row(
            "SELECT default_weight_unit FROM users WHERE id = ?1",
            [authed.id],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "lb".to_string());
    let preferred_unit = if preferred_unit == "kg" { "kg" } else { "lb" };

    let mut stmt = conn
        .prepare(
            "SELECT s.id, COALESCE(NULLIF(s.session_date, ''), substr(s.created_at, 1, 10)),
                    s.title, b.weight_unit, st.weight, st.reps, st.completed
             FROM sets st
             JOIN blocks b ON b.id = st.block_id
             JOIN sessions s ON s.id = b.session_id
             WHERE s.user_id = ?1 AND s.archived_at IS NULL AND b.archived_at IS NULL
               AND (b.exercise_id = ?2 OR LOWER(b.exercise_name) = LOWER(?3))
             ORDER BY s.session_date DESC, s.id DESC, st.set_number ASC",
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let rows = stmt
        .query_map(
            (authed.id, exercise_id, &exercise.name),
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<f64>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, i64>(6)? != 0,
                ))
            },
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;

    let mut seen_sessions: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut recent_sessions: Vec<ExerciseRecentSession> = Vec::new();
    let mut best_weight: Option<f64> = None;
    let mut best_weight_reps: Option<i64> = None;
    let mut best_weight_date: Option<String> = None;
    for (sid, date, title, set_unit, weight, reps, completed) in rows {
        if seen_sessions.insert(sid) {
            if recent_sessions.len() < 5 {
                recent_sessions.push(ExerciseRecentSession {
                    session_id: sid,
                    session_date: date.clone(),
                    title,
                });
            }
        }
        let Some(w) = weight else { continue };
        if !completed && reps.is_none() {
            continue;
        }
        let converted = if preferred_unit == "lb" && set_unit == "kg" {
            w * 2.204_622_621_848_758_6
        } else if preferred_unit == "kg" && set_unit == "lb" {
            w / 2.204_622_621_848_758_6
        } else {
            w
        };
        let better = match best_weight {
            None => true,
            Some(best) => converted > best,
        };
        if better {
            best_weight = Some((converted * 100.0).round() / 100.0);
            best_weight_reps = reps;
            best_weight_date = Some(date);
        }
    }
    let total_sessions = seen_sessions.len() as i64;
    let last_performed = recent_sessions.first().map(|s| s.session_date.clone());

    let media = {
        let mut mstmt = conn
            .prepare(
                "SELECT id, kind, url, thumbnail_url, source, license, attribution, demo_only, sort_order
                 FROM exercise_media WHERE exercise_id = ?1 ORDER BY sort_order, id",
            )
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        let rows = mstmt
            .query_map([exercise_id], |r| {
                Ok(ExerciseMediaRow {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    url: r.get(2)?,
                    thumbnail_url: r.get(3)?,
                    source: r.get(4)?,
                    license: r.get(5)?,
                    attribution: r.get(6)?,
                    demo_only: r.get::<_, i64>(7)? != 0,
                    sort_order: r.get(8)?,
                })
            })
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
    };

    Ok(Json(ExerciseDetailResponse {
        exercise,
        history: ExerciseHistoryResponse {
            total_sessions,
            last_performed,
            best_weight,
            best_weight_unit: preferred_unit.to_string(),
            best_weight_reps,
            best_weight_date,
            recent_sessions,
        },
        media,
    }))
}

async fn update_exercise(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(exercise_id): Path<i64>,
    Json(payload): Json<UpdateExerciseRequest>,
) -> Result<Json<ExerciseResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let existing: Option<(String, String, Option<String>, i64, Option<i64>)> = conn
        .query_row(
            "SELECT name, muscle_group, equipment, is_custom, created_by FROM exercises WHERE id = ?1",
            [exercise_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let Some((name, muscle_group, equipment, is_custom, created_by)) = existing else {
        return Err(api_error(StatusCode::NOT_FOUND, "Exercise not found"));
    };
    if is_custom == 0 || created_by != Some(authed.id) {
        return Err(api_error(StatusCode::FORBIDDEN, "You can only edit your own custom exercises"));
    }

    let mut new_name = name.clone();
    if let Some(n) = payload.name.as_deref().map(str::trim) {
        if n.is_empty() {
            return Err(api_error(StatusCode::BAD_REQUEST, "Name cannot be empty"));
        }
        if !n.eq_ignore_ascii_case(&name) {
            if let Some((other_id, _, _)) = find_exercise_by_name(&conn, n)
                .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
            {
                if other_id != exercise_id {
                    return Err(api_error(StatusCode::CONFLICT, "An exercise with that name already exists"));
                }
            }
        }
        new_name = n.to_string();
    }
    let mut new_muscle = muscle_group.clone();
    if let Some(m) = payload.muscle_group.as_deref().map(str::trim) {
        let m = m.to_lowercase();
        if !is_valid_muscle_group(&m) {
            return Err(api_error(StatusCode::BAD_REQUEST, "Invalid muscle group"));
        }
        new_muscle = m;
    }
    let new_equipment = if let Some(eq) = payload.equipment {
        let trimmed = eq.trim().to_lowercase();
        if trimmed.is_empty() { None } else { Some(trimmed) }
    } else {
        equipment
    };
    let description = payload.description;
    let cues = payload.cues;
    let keywords = payload.keywords;
    let secondary_muscles = payload.secondary_muscles;
    conn.execute(
        "UPDATE exercises SET
            name = ?1, muscle_group = ?2, equipment = ?3,
            description = COALESCE(?4, description),
            cues = COALESCE(?5, cues),
            keywords = COALESCE(?6, keywords),
            secondary_muscles = COALESCE(?7, secondary_muscles)
         WHERE id = ?8",
        rusqlite::params![
            &new_name,
            &new_muscle,
            new_equipment.as_deref(),
            description.map(|s| s.trim().to_string()),
            cues.map(|s| s.trim().to_string()),
            keywords.map(|s| s.trim().to_string()),
            secondary_muscles.map(|s| s.trim().to_string()),
            exercise_id,
        ],
    )
    .map_err(|err| {
        if is_constraint_violation(&err) {
            api_error(StatusCode::CONFLICT, "An exercise with that name already exists")
        } else {
            api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error")
        }
    })?;
    let updated = load_exercise_response(&conn, authed.id, exercise_id)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .ok_or_else(|| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    Ok(Json(updated))
}

async fn delete_exercise(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(exercise_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let existing: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT is_custom, created_by FROM exercises WHERE id = ?1",
            [exercise_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    let Some((is_custom, created_by)) = existing else {
        return Err(api_error(StatusCode::NOT_FOUND, "Exercise not found"));
    };
    if is_custom == 0 || created_by != Some(authed.id) {
        return Err(api_error(StatusCode::FORBIDDEN, "You can only delete your own custom exercises"));
    }
    conn.execute("UPDATE blocks SET exercise_id = NULL WHERE exercise_id = ?1", [exercise_id])
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    conn.execute("UPDATE template_blocks SET exercise_id = NULL WHERE exercise_id = ?1", [exercise_id])
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    conn.execute("UPDATE client_goals SET exercise_id = NULL WHERE exercise_id = ?1", [exercise_id])
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    conn.execute("DELETE FROM exercises WHERE id = ?1", [exercise_id])
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn toggle_exercise_favorite(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(exercise_id): Path<i64>,
) -> Result<Json<FavoriteResponse>, ApiError> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;
    let exists = conn
        .query_row("SELECT 1 FROM exercises WHERE id = ?1", [exercise_id], |_| Ok(()))
        .optional()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
    if exists.is_none() {
        return Err(api_error(StatusCode::NOT_FOUND, "Exercise not found"));
    }
    let already = conn
        .query_row(
            "SELECT 1 FROM user_exercise_favorites WHERE user_id = ?1 AND exercise_id = ?2",
            (authed.id, exercise_id),
            |_| Ok(()),
        )
        .optional()
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?
        .is_some();
    let favorite = if already {
        conn.execute(
            "DELETE FROM user_exercise_favorites WHERE user_id = ?1 AND exercise_id = ?2",
            (authed.id, exercise_id),
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        false
    } else {
        conn.execute(
            "INSERT OR IGNORE INTO user_exercise_favorites (user_id, exercise_id) VALUES (?1, ?2)",
            (authed.id, exercise_id),
        )
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "Database error"))?;
        true
    };
    Ok(Json(FavoriteResponse { favorite }))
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
    target_reps: String,
    rest_sec: Option<i64>,
    target_weight: String,
    notes: String,
    superset_group: Option<i64>,
}

#[derive(Serialize)]
struct TemplateResponse {
    id: i64,
    user_id: Option<i64>,
    workspace_id: Option<i64>,
    name: String,
    goal: String,
    is_builtin: bool,
    created_at: String,
    description: String,
    duration_min: Option<i64>,
    level: String,
    tags: String,
    assigned_count: i64,
    blocks: Vec<TemplateBlockResponse>,
}

#[derive(Deserialize)]
struct ListTemplatesQuery {
    goal: Option<String>,
    user_id: Option<i64>,
    workspace_id: Option<i64>,
}

#[derive(Deserialize)]
struct CreateTemplateBlockRequest {
    exercise_id: Option<i64>,
    exercise_name: Option<String>,
    muscle_group: Option<String>,
    block_type: Option<String>,
    default_sets: Option<i64>,
    target_reps: Option<String>,
    rest_sec: Option<i64>,
    target_weight: Option<String>,
    notes: Option<String>,
    superset_group: Option<i64>,
}

#[derive(Deserialize)]
struct CreateTemplateRequest {
    name: String,
    goal: Option<String>,
    user_id: Option<i64>,
    workspace_id: Option<i64>,
    description: Option<String>,
    duration_min: Option<i64>,
    level: Option<String>,
    tags: Option<String>,
    blocks: Option<Vec<CreateTemplateBlockRequest>>,
}

#[derive(Deserialize)]
struct UpdateTemplateRequest {
    name: Option<String>,
    goal: Option<String>,
    description: Option<String>,
    duration_min: Option<i64>,
    level: Option<String>,
    tags: Option<String>,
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
            "SELECT id, user_id, name, goal, is_builtin, created_at, workspace_id,
                    description, duration_min, level, tags,
                    (SELECT COUNT(DISTINCT client_id) FROM workout_assignments
                     WHERE template_id = workout_templates.id AND archived_at IS NULL)
             FROM workout_templates WHERE id = ?1",
            [template_id],
            |row| {
                Ok(TemplateResponse {
                    id: row.get(0)?,
                    user_id: row.get(1)?,
                    name: row.get(2)?,
                    goal: row.get(3)?,
                    is_builtin: row.get::<_, i64>(4)? != 0,
                    created_at: row.get(5)?,
                    workspace_id: row.get(6)?,
                    description: row.get(7)?,
                    duration_min: row.get(8)?,
                    level: row.get(9)?,
                    tags: row.get(10)?,
                    assigned_count: row.get(11)?,
                    blocks: vec![],
                })
            },
        )
        .optional()?;
    let Some(mut template) = template else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(
        "SELECT id, exercise_id, exercise_name, muscle_group, block_type, default_sets, sort_order,
                target_reps, rest_sec, target_weight, notes, superset_group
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
                target_reps: row.get(7)?,
                rest_sec: row.get(8)?,
                target_weight: row.get(9)?,
                notes: row.get(10)?,
                superset_group: row.get(11)?,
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
    if let Some(workspace_id) = query.workspace_id {
        if workspace_membership(&conn, workspace_id, authed.id)?.is_none() {
            return Err(StatusCode::FORBIDDEN);
        }
    }
    let target = query.user_id.unwrap_or(authed.id);
    if target != authed.id && !can_access_user(&conn, target, &authed)? {
        return Err(StatusCode::FORBIDDEN);
    }
    // Built-ins plus the target user's templates, and workspace templates when scoped.
    query.user_id = Some(target);
    let ids: Vec<i64> = {
        let mut stmt = conn
            .prepare(
                "SELECT id FROM workout_templates
                 WHERE archived_at IS NULL
                   AND (is_builtin = 1 OR user_id = ?1
                        OR (?2 IS NOT NULL AND (
                              workspace_id = ?2
                              OR user_id IN (SELECT user_id FROM workspace_members
                                             WHERE workspace_id = ?2 AND role IN ('owner', 'coach') AND status = 'active')
                        )))
                   AND (?3 IS NULL OR goal = ?3)
                 ORDER BY is_builtin DESC, id ASC",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt
            .query_map((query.user_id, query.workspace_id, goal), |row| row.get(0))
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
    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    if let Some(d) = payload.duration_min {
        if !(0..=1440).contains(&d) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let level = payload
        .level
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_lowercase();
    if !matches!(level.as_str(), "" | "beginner" | "intermediate" | "advanced") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let tags = payload.tags.as_deref().map(str::trim).unwrap_or("").to_string();

    // Validate blocks up front.
    struct PlannedBlock {
        exercise_id: Option<i64>,
        exercise_name: Option<String>,
        muscle_group: Option<String>,
        block_type: String,
        default_sets: i64,
        target_reps: String,
        rest_sec: Option<i64>,
        target_weight: String,
        notes: String,
        superset_group: Option<i64>,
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
        if let Some(rest) = b.rest_sec {
            if !(0..=7200).contains(&rest) {
                return Err(StatusCode::BAD_REQUEST);
            }
        }
        if let Some(group) = b.superset_group {
            if !(0..=20).contains(&group) {
                return Err(StatusCode::BAD_REQUEST);
            }
        }
        planned.push(PlannedBlock {
            exercise_id: b.exercise_id,
            exercise_name,
            muscle_group,
            block_type,
            default_sets,
            target_reps: b.target_reps.as_deref().map(str::trim).unwrap_or("").to_string(),
            rest_sec: b.rest_sec.filter(|r| *r > 0),
            target_weight: b.target_weight.as_deref().map(str::trim).unwrap_or("").to_string(),
            notes: b.notes.as_deref().map(str::trim).unwrap_or("").to_string(),
            superset_group: b.superset_group.filter(|g| *g > 0),
        });
    }

    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if let Some(workspace_id) = payload.workspace_id {
        if !can_manage_workspace(&conn, workspace_id, authed.id)? {
            return Err(StatusCode::FORBIDDEN);
        }
    }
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
        "INSERT INTO workout_templates
            (user_id, workspace_id, name, goal, is_builtin, description, duration_min, level, tags)
         VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, ?7, ?8)",
        (
            owner,
            payload.workspace_id,
            &name,
            &goal,
            &description,
            payload.duration_min,
            &level,
            &tags,
        ),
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
            "INSERT INTO template_blocks
                (template_id, exercise_id, exercise_name, muscle_group, block_type, default_sets, sort_order,
                 target_reps, rest_sec, target_weight, notes, superset_group)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            (
                template_id,
                lib.as_ref().map(|l| l.0),
                &exercise_name,
                &muscle_group,
                &block_type,
                b.default_sets,
                (index + 1) as i64,
                &b.target_reps,
                b.rest_sec,
                &b.target_weight,
                &b.notes,
                b.superset_group,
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
    if let Some(d) = payload.duration_min {
        if !(0..=1440).contains(&d) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let level = payload.level.as_deref().map(str::trim).map(str::to_lowercase);
    if let Some(l) = level.as_deref() {
        if !matches!(l, "" | "beginner" | "intermediate" | "advanced") {
            return Err(StatusCode::BAD_REQUEST);
        }
    }

    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let existing: Option<(Option<i64>, bool, Option<i64>)> = conn
        .query_row(
            "SELECT user_id, is_builtin, workspace_id FROM workout_templates WHERE id = ?1 AND archived_at IS NULL",
            [template_id],
            |row| Ok((row.get(0)?, row.get::<_, i64>(1)? != 0, row.get(2)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((owner_id, is_builtin, workspace_id)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    if is_builtin {
        return Err(StatusCode::FORBIDDEN);
    }
    let owner_id = owner_id.ok_or(StatusCode::FORBIDDEN)?;
    let workspace_allowed = match workspace_id {
        Some(workspace_id) => can_manage_workspace(&conn, workspace_id, authed.id)?,
        None => false,
    };
    if owner_id != authed.id && !workspace_allowed && !can_access_user(&conn, owner_id, &authed)? {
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
    if let Some(description) = payload.description.as_deref().map(str::trim) {
        tx.execute(
            "UPDATE workout_templates SET description = ?1 WHERE id = ?2",
            (description, template_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(duration_min) = payload.duration_min {
        tx.execute(
            "UPDATE workout_templates SET duration_min = ?1 WHERE id = ?2",
            (duration_min, template_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(level) = level.as_deref() {
        tx.execute(
            "UPDATE workout_templates SET level = ?1 WHERE id = ?2",
            (level, template_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(tags) = payload.tags.as_deref().map(str::trim) {
        tx.execute(
            "UPDATE workout_templates SET tags = ?1 WHERE id = ?2",
            (tags, template_id),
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
            target_reps: String,
            rest_sec: Option<i64>,
            target_weight: String,
            notes: String,
            superset_group: Option<i64>,
        }
        let mut planned = Vec::new();
        for b in blocks {
            let default_sets = b.default_sets.unwrap_or(3);
            if !(0..=50).contains(&default_sets) {
                return Err(StatusCode::BAD_REQUEST);
            }
            if let Some(rest) = b.rest_sec {
                if !(0..=7200).contains(&rest) {
                    return Err(StatusCode::BAD_REQUEST);
                }
            }
            if let Some(group) = b.superset_group {
                if !(0..=20).contains(&group) {
                    return Err(StatusCode::BAD_REQUEST);
                }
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
                target_reps: b.target_reps.as_deref().map(str::trim).unwrap_or("").to_string(),
                rest_sec: b.rest_sec.filter(|r| *r > 0),
                target_weight: b.target_weight.as_deref().map(str::trim).unwrap_or("").to_string(),
                notes: b.notes.as_deref().map(str::trim).unwrap_or("").to_string(),
                superset_group: b.superset_group.filter(|g| *g > 0),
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
                "INSERT INTO template_blocks
                    (template_id, exercise_id, exercise_name, muscle_group, block_type, default_sets, sort_order,
                     target_reps, rest_sec, target_weight, notes, superset_group)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                (
                    template_id,
                    lib.as_ref().map(|l| l.0),
                    &exercise_name,
                    &muscle_group,
                    &block_type,
                    b.default_sets,
                    (index + 1) as i64,
                    &b.target_reps,
                    b.rest_sec,
                    &b.target_weight,
                    &b.notes,
                    b.superset_group,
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
    let existing: Option<(Option<i64>, bool, Option<i64>)> = conn
        .query_row(
            "SELECT user_id, is_builtin, workspace_id FROM workout_templates WHERE id = ?1 AND archived_at IS NULL",
            [template_id],
            |row| Ok((row.get(0)?, row.get::<_, i64>(1)? != 0, row.get(2)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((owner_id, is_builtin, workspace_id)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    if is_builtin {
        return Err(StatusCode::FORBIDDEN);
    }
    let owner_id = owner_id.ok_or(StatusCode::FORBIDDEN)?;
    let workspace_allowed = match workspace_id {
        Some(workspace_id) => can_manage_workspace(&conn, workspace_id, authed.id)?,
        None => false,
    };
    if owner_id != authed.id && !workspace_allowed && !can_access_user(&conn, owner_id, &authed)? {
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
// Multi-week programs: Program -> Week -> Day -> Template
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct ProgramDayResponse {
    id: i64,
    day_of_week: i64,
    template_id: Option<i64>,
    notes: String,
    sort_order: i64,
}

#[derive(Serialize)]
struct ProgramWeekResponse {
    id: i64,
    week_number: i64,
    title: String,
    phase: String,
    notes: String,
    days: Vec<ProgramDayResponse>,
}

#[derive(Serialize)]
struct ProgramResponse {
    id: i64,
    workspace_id: Option<i64>,
    trainer_id: i64,
    name: String,
    description: String,
    goal: String,
    level: String,
    duration_weeks: i64,
    tags: String,
    created_at: String,
    assigned_count: i64,
    weeks: Vec<ProgramWeekResponse>,
}

#[derive(Deserialize)]
struct ProgramDayInput {
    day_of_week: i64,
    template_id: Option<i64>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct ProgramWeekInput {
    title: Option<String>,
    phase: Option<String>,
    notes: Option<String>,
    days: Option<Vec<ProgramDayInput>>,
}

#[derive(Deserialize)]
struct CreateProgramRequest {
    name: String,
    workspace_id: Option<i64>,
    description: Option<String>,
    goal: Option<String>,
    level: Option<String>,
    duration_weeks: Option<i64>,
    tags: Option<String>,
    weeks: Option<Vec<ProgramWeekInput>>,
}

#[derive(Deserialize)]
struct UpdateProgramRequest {
    name: Option<String>,
    description: Option<String>,
    goal: Option<String>,
    level: Option<String>,
    duration_weeks: Option<i64>,
    tags: Option<String>,
    weeks: Option<Vec<ProgramWeekInput>>,
}

#[derive(Deserialize)]
struct AssignProgramRequest {
    client_ids: Vec<i64>,
    workspace_id: Option<i64>,
    start_date: String,
    notes: Option<String>,
}

#[derive(Serialize)]
struct AssignProgramResponse {
    assignments_created: i64,
    assignments_skipped: i64,
}

struct PlannedProgramDay {
    day_of_week: i64,
    template_id: Option<i64>,
    notes: String,
}

struct PlannedProgramWeek {
    title: String,
    phase: String,
    notes: String,
    days: Vec<PlannedProgramDay>,
}

fn validate_program_weeks(
    conn: &rusqlite::Connection,
    weeks: Vec<ProgramWeekInput>,
) -> Result<Vec<PlannedProgramWeek>, StatusCode> {
    if weeks.len() > 104 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut planned = Vec::new();
    for w in weeks {
        let mut days = Vec::new();
        for d in w.days.unwrap_or_default() {
            if !(0..=6).contains(&d.day_of_week) {
                return Err(StatusCode::BAD_REQUEST);
            }
            if let Some(tid) = d.template_id {
                let exists: Option<i64> = conn
                    .query_row(
                        "SELECT id FROM workout_templates WHERE id = ?1 AND archived_at IS NULL",
                        [tid],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                if exists.is_none() {
                    return Err(StatusCode::BAD_REQUEST);
                }
            }
            days.push(PlannedProgramDay {
                day_of_week: d.day_of_week,
                template_id: d.template_id,
                notes: d.notes.as_deref().map(str::trim).unwrap_or("").to_string(),
            });
        }
        planned.push(PlannedProgramWeek {
            title: w.title.as_deref().map(str::trim).unwrap_or("").to_string(),
            phase: w.phase.as_deref().map(str::trim).unwrap_or("").to_string(),
            notes: w.notes.as_deref().map(str::trim).unwrap_or("").to_string(),
            days,
        });
    }
    Ok(planned)
}

fn insert_program_weeks(
    conn: &rusqlite::Connection,
    program_id: i64,
    weeks: &[PlannedProgramWeek],
) -> Result<(), StatusCode> {
    for (w_idx, week) in weeks.iter().enumerate() {
        conn.execute(
            "INSERT INTO program_weeks (program_id, week_number, title, phase, notes)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            (program_id, (w_idx + 1) as i64, &week.title, &week.phase, &week.notes),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let week_id = conn.last_insert_rowid();
        for (d_idx, day) in week.days.iter().enumerate() {
            conn.execute(
                "INSERT INTO program_days (week_id, day_of_week, template_id, notes, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (week_id, day.day_of_week, day.template_id, &day.notes, (d_idx + 1) as i64),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
    }
    Ok(())
}

fn load_program(
    conn: &rusqlite::Connection,
    program_id: i64,
) -> rusqlite::Result<Option<ProgramResponse>> {
    let program = conn
        .query_row(
            "SELECT p.id, p.workspace_id, p.trainer_id, p.name, p.description, p.goal, p.level,
                    p.duration_weeks, p.tags, p.created_at,
                    (SELECT COUNT(DISTINCT client_id) FROM workout_assignments
                     WHERE program_id = p.id AND archived_at IS NULL)
             FROM programs p WHERE p.id = ?1 AND p.archived_at IS NULL",
            [program_id],
            |r| {
                Ok(ProgramResponse {
                    id: r.get(0)?,
                    workspace_id: r.get(1)?,
                    trainer_id: r.get(2)?,
                    name: r.get(3)?,
                    description: r.get(4)?,
                    goal: r.get(5)?,
                    level: r.get(6)?,
                    duration_weeks: r.get(7)?,
                    tags: r.get(8)?,
                    created_at: r.get(9)?,
                    assigned_count: r.get(10)?,
                    weeks: vec![],
                })
            },
        )
        .optional()?;
    let Some(mut program) = program else {
        return Ok(None);
    };
    let mut wstmt = conn.prepare(
        "SELECT id, week_number, title, phase, notes FROM program_weeks
         WHERE program_id = ?1 ORDER BY week_number, id",
    )?;
    let week_rows: Vec<(i64, i64, String, String, String)> = wstmt
        .query_map([program_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut dstmt = conn.prepare(
        "SELECT id, day_of_week, template_id, notes, sort_order FROM program_days
         WHERE week_id = ?1 ORDER BY day_of_week, sort_order, id",
    )?;
    for (wid, week_number, title, phase, notes) in week_rows {
        let days = dstmt
            .query_map([wid], |r| {
                Ok(ProgramDayResponse {
                    id: r.get(0)?,
                    day_of_week: r.get(1)?,
                    template_id: r.get(2)?,
                    notes: r.get(3)?,
                    sort_order: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        program.weeks.push(ProgramWeekResponse {
            id: wid,
            week_number,
            title,
            phase,
            notes,
            days,
        });
    }
    Ok(Some(program))
}

async fn list_programs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListTemplatesQuery>,
) -> Result<Json<Vec<ProgramResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if let Some(workspace_id) = query.workspace_id {
        if workspace_membership(&conn, workspace_id, authed.id)?.is_none() {
            return Err(StatusCode::FORBIDDEN);
        }
    }
    let ids: Vec<i64> = {
        let sql = if query.workspace_id.is_some() {
            "SELECT id FROM programs WHERE archived_at IS NULL AND workspace_id = ?1 ORDER BY id DESC"
        } else {
            "SELECT id FROM programs WHERE archived_at IS NULL AND workspace_id IS NULL AND trainer_id = ?1 ORDER BY id DESC"
        };
        let mut stmt = conn.prepare(sql).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let arg = query.workspace_id.unwrap_or(authed.id);
        let rows = stmt
            .query_map([arg], |r| r.get(0))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        rows
    };
    let mut out = Vec::new();
    for id in ids {
        if let Some(p) = load_program(&conn, id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)? {
            out.push(p);
        }
    }
    Ok(Json(out))
}

async fn get_program(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(program_id): Path<i64>,
) -> Result<Json<ProgramResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let program = load_program(&conn, program_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if program.trainer_id != authed.id {
        match program.workspace_id {
            Some(ws) if workspace_membership(&conn, ws, authed.id)?.is_some() => {}
            _ => return Err(StatusCode::FORBIDDEN),
        }
    }
    Ok(Json(program))
}

async fn create_program(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateProgramRequest>,
) -> Result<(StatusCode, Json<ProgramResponse>), StatusCode> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let goal = payload.goal.as_deref().map(str::trim).unwrap_or("custom").to_string();
    if !is_valid_goal(&goal) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let level = payload.level.as_deref().map(str::trim).unwrap_or("").to_lowercase();
    if !matches!(level.as_str(), "" | "beginner" | "intermediate" | "advanced") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let description = payload.description.as_deref().map(str::trim).unwrap_or("").to_string();
    let tags = payload.tags.as_deref().map(str::trim).unwrap_or("").to_string();
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if let Some(ws) = payload.workspace_id {
        if !can_manage_workspace(&conn, ws, authed.id)? {
            return Err(StatusCode::FORBIDDEN);
        }
    }
    let weeks_input = payload.weeks.unwrap_or_default();
    let planned_weeks = validate_program_weeks(&conn, weeks_input)?;
    let duration_weeks = if !planned_weeks.is_empty() {
        planned_weeks.len() as i64
    } else {
        payload.duration_weeks.unwrap_or(1)
    };
    if !(1..=104).contains(&duration_weeks) {
        return Err(StatusCode::BAD_REQUEST);
    }
    conn.execute(
        "INSERT INTO programs
            (workspace_id, trainer_id, name, description, goal, level, duration_weeks, tags)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        (
            payload.workspace_id,
            authed.id,
            &name,
            &description,
            &goal,
            &level,
            duration_weeks,
            &tags,
        ),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let program_id = conn.last_insert_rowid();
    insert_program_weeks(&conn, program_id, &planned_weeks)?;
    let created = load_program(&conn, program_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_program(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(program_id): Path<i64>,
    Json(payload): Json<UpdateProgramRequest>,
) -> Result<Json<ProgramResponse>, StatusCode> {
    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let existing: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT trainer_id, workspace_id FROM programs WHERE id = ?1 AND archived_at IS NULL",
            [program_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((trainer_id, workspace_id)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    let allowed = trainer_id == authed.id
        || match workspace_id {
            Some(ws) => can_manage_workspace(&conn, ws, authed.id)?,
            None => false,
        };
    if !allowed {
        return Err(StatusCode::FORBIDDEN);
    }
    if let Some(name) = payload.name.as_deref().map(str::trim) {
        if name.is_empty() {
            return Err(StatusCode::BAD_REQUEST);
        }
        conn.execute(
            "UPDATE programs SET name = ?1 WHERE id = ?2",
            (name, program_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(desc) = payload.description.as_deref().map(str::trim) {
        conn.execute(
            "UPDATE programs SET description = ?1 WHERE id = ?2",
            (desc, program_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(goal) = payload.goal.as_deref().map(str::trim) {
        if !is_valid_goal(goal) {
            return Err(StatusCode::BAD_REQUEST);
        }
        conn.execute("UPDATE programs SET goal = ?1 WHERE id = ?2", (goal, program_id))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(level) = payload.level.as_deref().map(str::trim) {
        let l = level.to_lowercase();
        if !matches!(l.as_str(), "" | "beginner" | "intermediate" | "advanced") {
            return Err(StatusCode::BAD_REQUEST);
        }
        conn.execute("UPDATE programs SET level = ?1 WHERE id = ?2", (&l, program_id))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(tags) = payload.tags.as_deref().map(str::trim) {
        conn.execute("UPDATE programs SET tags = ?1 WHERE id = ?2", (tags, program_id))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(dw) = payload.duration_weeks {
        if !(1..=104).contains(&dw) {
            return Err(StatusCode::BAD_REQUEST);
        }
        conn.execute(
            "UPDATE programs SET duration_weeks = ?1 WHERE id = ?2",
            (dw, program_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(weeks) = payload.weeks {
        let planned = validate_program_weeks(&conn, weeks)?;
        // Capture each client's schedule anchor (Monday of their start week) so the
        // existing assignments can be regenerated against the edited program.
        let mut anchors: Vec<(i64, NaiveDate)> = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT client_id, MIN(scheduled_date) FROM workout_assignments
                     WHERE program_id = ?1 AND archived_at IS NULL AND scheduled_date IS NOT NULL
                     GROUP BY client_id",
                )
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let rows = stmt
                .query_map([program_id], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            for (client_id, min_date) in rows {
                if let Ok(d) = NaiveDate::parse_from_str(min_date.trim(), "%Y-%m-%d") {
                    let monday = d - chrono::Duration::days(d.weekday().num_days_from_monday() as i64);
                    anchors.push((client_id, monday));
                }
            }
        }
        let today = chrono::Utc::now().date_naive();
        let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        tx.execute("DELETE FROM program_weeks WHERE program_id = ?1", [program_id])
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        insert_program_weeks(&tx, program_id, &planned)?;
        if !planned.is_empty() {
            tx.execute(
                "UPDATE programs SET duration_weeks = ?1 WHERE id = ?2",
                (planned.len() as i64, program_id),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        }
        let updated_program = load_program(&tx, program_id)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
        if let (Some(ws), true) = (workspace_id, !anchors.is_empty()) {
            tx.execute(
                "DELETE FROM workout_assignments
                 WHERE program_id = ?1 AND archived_at IS NULL
                   AND completed_at IS NULL AND completed_session_id IS NULL
                   AND (scheduled_date IS NULL OR scheduled_date >= date('now'))",
                [program_id],
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            for (client_id, monday) in anchors {
                schedule_program_assignments(
                    &tx,
                    authed.id,
                    client_id,
                    ws,
                    &updated_program,
                    monday,
                    "",
                    Some(today),
                )?;
            }
        }
        tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    let updated = load_program(&conn, program_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

async fn delete_program(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(program_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let existing: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT trainer_id, workspace_id FROM programs WHERE id = ?1 AND archived_at IS NULL",
            [program_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((trainer_id, workspace_id)) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    let allowed = trainer_id == authed.id
        || match workspace_id {
            Some(ws) => can_manage_workspace(&conn, ws, authed.id)?,
            None => false,
        };
    if !allowed {
        return Err(StatusCode::FORBIDDEN);
    }
    conn.execute(
        "UPDATE programs SET archived_at = datetime('now') WHERE id = ?1",
        [program_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

fn schedule_program_assignments(
    conn: &rusqlite::Connection,
    trainer_id: i64,
    client_id: i64,
    workspace_id: i64,
    program: &ProgramResponse,
    monday: NaiveDate,
    assign_notes: &str,
    from_date: Option<NaiveDate>,
) -> Result<(i64, i64), StatusCode> {
    let mut created = 0i64;
    let mut skipped = 0i64;
    for week in &program.weeks {
        for day in &week.days {
            let Some(template_id) = day.template_id else { continue };
            let days_offset = (week.week_number - 1) * 7 + day.day_of_week;
            let scheduled = monday + chrono::Duration::days(days_offset);
            if let Some(from) = from_date {
                if scheduled < from {
                    continue;
                }
            }
            let date_str = scheduled.format("%Y-%m-%d").to_string();
            let existing: Option<i64> = conn
                .query_row(
                    "SELECT id FROM workout_assignments
                     WHERE trainer_id = ?1 AND client_id = ?2 AND template_id = ?3
                       AND scheduled_date = ?4 AND archived_at IS NULL LIMIT 1",
                    (trainer_id, client_id, template_id, &date_str),
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if existing.is_some() {
                skipped += 1;
                continue;
            }
            let notes = if !day.notes.trim().is_empty() {
                day.notes.trim().to_string()
            } else {
                assign_notes.to_string()
            };
            let notes_opt = if notes.is_empty() { None } else { Some(notes.as_str()) };
            let label = if !week.title.trim().is_empty() {
                format!("{} · W{} {}", program.name, week.week_number, week.title.trim())
            } else if !week.phase.trim().is_empty() {
                format!("{} · W{} {}", program.name, week.week_number, week.phase.trim())
            } else {
                format!("{} · Week {}", program.name, week.week_number)
            };
            let full_notes = match notes_opt {
                Some(n) => format!("{} · {}", label, n),
                None => label,
            };
            conn.execute(
                "INSERT INTO workout_assignments
                    (trainer_id, client_id, template_id, scheduled_date, notes, workspace_id, program_id, program_day_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                (
                    trainer_id,
                    client_id,
                    template_id,
                    &date_str,
                    &full_notes,
                    workspace_id,
                    program.id,
                    day.id,
                ),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            created += 1;
        }
    }
    Ok((created, skipped))
}

async fn assign_program(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(program_id): Path<i64>,
    Json(payload): Json<AssignProgramRequest>,
) -> Result<Json<AssignProgramResponse>, StatusCode> {
    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if payload.client_ids.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let program = load_program(&conn, program_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let workspace_id = payload
        .workspace_id
        .or(program.workspace_id)
        .ok_or(StatusCode::BAD_REQUEST)?;
    if !can_manage_workspace(&conn, workspace_id, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let start = NaiveDate::parse_from_str(payload.start_date.trim(), "%Y-%m-%d")
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let monday = start - chrono::Duration::days(start.weekday().num_days_from_monday() as i64);
    let assign_notes = payload.notes.as_deref().map(str::trim).unwrap_or("").to_string();

    let mut created = 0i64;
    let mut skipped = 0i64;
    let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    for client_id in &payload.client_ids {
        if !can_coach_user(&tx, authed.id, *client_id)? {
            return Err(StatusCode::FORBIDDEN);
        }
        let client_member = matches!(
            workspace_membership(&tx, workspace_id, *client_id)?,
            Some((_, role, status, _)) if role == "client" && status == "active"
        );
        if !client_member {
            return Err(StatusCode::FORBIDDEN);
        }
        let (c, s) = schedule_program_assignments(
            &tx,
            authed.id,
            *client_id,
            workspace_id,
            &program,
            monday,
            &assign_notes,
            None,
        )?;
        created += c;
        skipped += s;
    }
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(AssignProgramResponse {
        assignments_created: created,
        assignments_skipped: skipped,
    }))
}

#[derive(Deserialize)]
struct ProgressionQuery {
    client_id: i64,
    percent_1rm: Option<f64>,
}

#[derive(Serialize)]
struct ProgressionSuggestion {
    block_id: i64,
    exercise_id: Option<i64>,
    exercise_name: String,
    suggested_weight: Option<String>,
    suggested_reps: Option<String>,
    last_weight: Option<f64>,
    last_reps: Option<i64>,
    estimated_1rm: Option<f64>,
    basis: String,
}

fn parse_rep_range(target: &str) -> Option<(i64, i64)> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return None;
    }
    let nums: Vec<i64> = trimmed
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|s| s.parse::<i64>().ok())
        .collect();
    match nums.as_slice() {
        [a] => Some((*a, *a)),
        [a, b, ..] => Some((*a, (*b).max(*a))),
        [] => None,
    }
}

fn round_to_increment(weight: f64, unit_is_lb: bool) -> f64 {
    let inc = if unit_is_lb { 5.0 } else { 2.5 };
    (weight / inc).round() * inc
}

fn format_weight_number(weight: f64) -> String {
    if (weight.fract()).abs() < 0.001 {
        format!("{}", weight.round() as i64)
    } else {
        format!("{:.1}", weight)
    }
}

async fn template_progression_suggestions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(template_id): Path<i64>,
    Query(query): Query<ProgressionQuery>,
) -> Result<Json<Vec<ProgressionSuggestion>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let template = load_template(&conn, template_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let allowed = authed.id == query.client_id || can_coach_user(&conn, authed.id, query.client_id)?;
    if !allowed {
        return Err(StatusCode::FORBIDDEN);
    }
    if let Some(ws) = template.workspace_id {
        if !can_manage_workspace(&conn, ws, authed.id)? && authed.id != query.client_id {
            return Err(StatusCode::FORBIDDEN);
        }
    }
    let percent = query.percent_1rm.filter(|p| *p > 0.0 && *p <= 100.0);
    let unit_is_lb = conn
        .query_row(
            "SELECT default_weight_unit FROM users WHERE id = ?1",
            [query.client_id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(|u| u.eq_ignore_ascii_case("lb"))
        .unwrap_or(false);
    let mut out = Vec::new();
    for block in &template.blocks {
        // Most recent session that logged working sets for this exercise.
        let mut stmt = conn
            .prepare(
                "SELECT st.weight, st.reps
                 FROM sessions s
                 JOIN blocks b ON b.session_id = s.id
                 JOIN sets st ON st.block_id = b.id
                 WHERE s.user_id = ?1
                   AND b.exercise_name = ?2 COLLATE NOCASE
                   AND st.completed = 1
                   AND (st.reps IS NOT NULL OR st.weight IS NOT NULL)
                   AND st.set_type = 'working'
                   AND s.archived_at IS NULL
                   AND b.archived_at IS NULL
                 ORDER BY s.session_date DESC, s.id DESC, st.set_number DESC
                 LIMIT 20",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows: Vec<(Option<f64>, Option<i64>)> = stmt
            .query_map((query.client_id, &block.exercise_name), |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let weights: Vec<f64> = rows.iter().filter_map(|(w, _)| *w).filter(|w| *w > 0.0).collect();
        let reps_list: Vec<i64> = rows.iter().filter_map(|(_, r)| *r).collect();
        let last_weight = weights.iter().cloned().fold(None, |a, b| Some(a.map_or(b, |x: f64| x.max(b))));
        let last_reps = reps_list.first().copied();
        let estimated_1rm = last_weight.map(|w| {
            let reps = last_reps.unwrap_or(1).max(1) as f64;
            w * (1.0 + reps / 30.0)
        });
        let target_range = parse_rep_range(&block.target_reps);
        let (mut suggested_weight, mut suggested_reps, basis) = if let Some(pct) = percent {
            match estimated_1rm {
                Some(orm) => {
                    let w = round_to_increment(orm * pct / 100.0, unit_is_lb);
                    (
                        Some(w),
                        target_range.map(|(lo, _)| lo.to_string()).or_else(|| last_reps.map(|r| r.to_string())),
                        format!("{}% of estimated 1RM ({:.0})", pct, orm),
                    )
                }
                None => (None, None, "No completed history for this exercise yet".to_string()),
            }
        } else {
            match (last_weight, last_reps) {
                (Some(w), Some(prev_reps)) => {
                    let (lo, hi) = target_range.unwrap_or((prev_reps, prev_reps.max(8)));
                    let top_reps = reps_list.first().copied().unwrap_or(prev_reps);
                    let hit_top = reps_list.first().map(|_| top_reps >= hi).unwrap_or(false);
                    if hit_top && w > 0.0 {
                        let inc = if unit_is_lb { 5.0 } else { 2.5 };
                        (
                            Some(round_to_increment(w + inc, unit_is_lb)),
                            Some(lo.to_string()),
                            format!("Hit {} reps at {} — add load, reset to {} reps", hi, format_weight_number(w), lo),
                        )
                    } else {
                        (
                            Some(w),
                            Some(hi.to_string()),
                            format!("Keep {} and build toward {} reps", format_weight_number(w), hi),
                        )
                    }
                }
                _ => (None, None, "No completed history for this exercise yet".to_string()),
            }
        };
        if suggested_weight.is_none() && suggested_reps.is_none() && percent.is_none() {
            suggested_weight = None;
            suggested_reps = None;
        }
        out.push(ProgressionSuggestion {
            block_id: block.id,
            exercise_id: block.exercise_id,
            exercise_name: block.exercise_name.clone(),
            suggested_weight: suggested_weight.map(format_weight_number),
            suggested_reps,
            last_weight,
            last_reps,
            estimated_1rm,
            basis,
        });
    }
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// Intake / PAR-Q / waiver / consent forms
// ---------------------------------------------------------------------------

fn intake_kind_valid(kind: &str) -> bool {
    matches!(kind, "intake" | "parq" | "waiver" | "consent" | "custom")
}

fn intake_question_type_valid(qt: &str) -> bool {
    matches!(
        qt,
        "text" | "textarea" | "yes_no" | "single_choice" | "multi_choice"
            | "checkbox" | "signature" | "date" | "number"
    )
}

#[derive(Serialize)]
struct IntakeQuestionResponse {
    id: i64,
    label: String,
    question_type: String,
    options: String,
    required: bool,
    help_text: String,
    sort_order: i64,
}

#[derive(Serialize)]
struct IntakeFormResponse {
    id: i64,
    workspace_id: i64,
    trainer_id: i64,
    name: String,
    description: String,
    kind: String,
    created_at: String,
    assigned_count: i64,
    pending_count: i64,
    questions: Vec<IntakeQuestionResponse>,
}

#[derive(Deserialize)]
struct IntakeQuestionInput {
    label: String,
    question_type: Option<String>,
    options: Option<String>,
    required: Option<bool>,
    help_text: Option<String>,
}

#[derive(Deserialize)]
struct CreateIntakeFormRequest {
    workspace_id: i64,
    name: String,
    description: Option<String>,
    kind: Option<String>,
    questions: Option<Vec<IntakeQuestionInput>>,
}

#[derive(Deserialize)]
struct UpdateIntakeFormRequest {
    name: Option<String>,
    description: Option<String>,
    kind: Option<String>,
    questions: Option<Vec<IntakeQuestionInput>>,
}

#[derive(Deserialize)]
struct AssignIntakeRequest {
    client_ids: Vec<i64>,
    workspace_id: Option<i64>,
    due_date: Option<String>,
}

#[derive(Serialize)]
struct AssignIntakeResponse {
    assignments_created: i64,
    assignments_skipped: i64,
}

#[derive(Serialize)]
struct IntakeAssignmentSummary {
    id: i64,
    form_id: i64,
    form_name: String,
    form_kind: String,
    workspace_id: i64,
    trainer_id: i64,
    client_id: i64,
    client_name: String,
    status: String,
    due_date: Option<String>,
    assigned_at: String,
    submitted_at: Option<String>,
    reviewed_at: Option<String>,
    reviewed_by: Option<i64>,
    coach_note: String,
    question_count: i64,
    answered_count: i64,
}

#[derive(Serialize)]
struct IntakeAnswerResponse {
    question_id: i64,
    answer: String,
}

#[derive(Serialize)]
struct IntakeAssignmentDetail {
    assignment: IntakeAssignmentSummary,
    form: IntakeFormResponse,
    answers: Vec<IntakeAnswerResponse>,
}

#[derive(Deserialize)]
struct SubmitIntakeAnswerInput {
    question_id: i64,
    answer: Option<String>,
}

#[derive(Deserialize)]
struct SubmitIntakeRequest {
    answers: Vec<SubmitIntakeAnswerInput>,
}

#[derive(Deserialize)]
struct ReviewIntakeRequest {
    coach_note: Option<String>,
}

#[derive(Deserialize)]
struct IntakeFormsQuery {
    workspace_id: i64,
}

#[derive(Deserialize)]
struct IntakeAssignmentsQuery {
    workspace_id: Option<i64>,
    client_id: Option<i64>,
    status: Option<String>,
}

fn insert_intake_questions(
    conn: &rusqlite::Connection,
    form_id: i64,
    questions: &[IntakeQuestionInput],
) -> Result<(), StatusCode> {
    for (idx, q) in questions.iter().enumerate() {
        let label = q.label.trim();
        if label.is_empty() {
            return Err(StatusCode::BAD_REQUEST);
        }
        let qt = q.question_type.as_deref().map(str::trim).unwrap_or("text");
        if !intake_question_type_valid(qt) {
            return Err(StatusCode::BAD_REQUEST);
        }
        let options = q.options.as_deref().map(str::trim).unwrap_or("");
        conn.execute(
            "INSERT INTO intake_form_questions
                (form_id, label, question_type, options, required, help_text, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (
                form_id,
                label,
                qt,
                options,
                if q.required.unwrap_or(false) { 1 } else { 0 },
                q.help_text.as_deref().map(str::trim).unwrap_or(""),
                (idx + 1) as i64,
            ),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    Ok(())
}

fn load_intake_form(
    conn: &rusqlite::Connection,
    form_id: i64,
) -> rusqlite::Result<Option<IntakeFormResponse>> {
    let form = conn
        .query_row(
            "SELECT f.id, f.workspace_id, f.trainer_id, f.name, f.description, f.kind, f.created_at,
                    (SELECT COUNT(*) FROM intake_assignments a WHERE a.form_id = f.id),
                    (SELECT COUNT(*) FROM intake_assignments a WHERE a.form_id = f.id AND a.status = 'pending')
             FROM intake_forms f WHERE f.id = ?1 AND f.archived_at IS NULL",
            [form_id],
            |r| {
                Ok(IntakeFormResponse {
                    id: r.get(0)?,
                    workspace_id: r.get(1)?,
                    trainer_id: r.get(2)?,
                    name: r.get(3)?,
                    description: r.get(4)?,
                    kind: r.get(5)?,
                    created_at: r.get(6)?,
                    assigned_count: r.get(7)?,
                    pending_count: r.get(8)?,
                    questions: vec![],
                })
            },
        )
        .optional()?;
    let Some(mut form) = form else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(
        "SELECT id, label, question_type, options, required, help_text, sort_order
         FROM intake_form_questions WHERE form_id = ?1 ORDER BY sort_order, id",
    )?;
    form.questions = stmt
        .query_map([form_id], |r| {
            Ok(IntakeQuestionResponse {
                id: r.get(0)?,
                label: r.get(1)?,
                question_type: r.get(2)?,
                options: r.get(3)?,
                required: r.get::<_, i64>(4)? != 0,
                help_text: r.get(5)?,
                sort_order: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(form))
}

fn seed_default_intake_forms(
    conn: &rusqlite::Connection,
    workspace_id: i64,
    trainer_id: i64,
) -> Result<(), StatusCode> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM intake_forms WHERE workspace_id = ?1 AND archived_at IS NULL",
            [workspace_id],
            |r| r.get(0),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if count > 0 {
        return Ok(());
    }
    fn q(label: &str, qt: &str, options: &str, required: bool, help: &str) -> IntakeQuestionInput {
        IntakeQuestionInput {
            label: label.to_string(),
            question_type: Some(qt.to_string()),
            options: Some(options.to_string()),
            required: Some(required),
            help_text: Some(help.to_string()),
        }
    }
    let defaults: Vec<(&str, &str, &str, Vec<IntakeQuestionInput>)> = vec![
        (
            "New Client Intake",
            "intake",
            "Background, goals and training preferences.",
            vec![
                q("Full name", "text", "", true, ""),
                q("Date of birth", "date", "", false, ""),
                q("Phone number", "text", "", false, ""),
                q("Emergency contact name and phone", "text", "", true, ""),
                q("Primary fitness goal", "textarea", "", true, ""),
                q("Current or past injuries / medical conditions", "textarea", "", false, ""),
                q("Exercise experience", "single_choice", "Beginner\nIntermediate\nAdvanced", true, ""),
                q("How many days per week can you train?", "single_choice", "2\n3\n4\n5+", true, ""),
                q("Anything else your coach should know?", "textarea", "", false, ""),
            ],
        ),
        (
            "PAR-Q+ Health Screening",
            "parq",
            "Standard physical activity readiness questionnaire.",
            vec![
                q("Has your doctor ever said that you have a heart condition or that you should only do physical activity recommended by a doctor?", "yes_no", "", true, ""),
                q("Do you feel pain in your chest when you do physical activity?", "yes_no", "", true, ""),
                q("In the past month, have you had chest pain when you were not doing physical activity?", "yes_no", "", true, ""),
                q("Do you lose your balance because of dizziness, or do you ever lose consciousness?", "yes_no", "", true, ""),
                q("Do you have a bone or joint problem that could be made worse by a change in your physical activity?", "yes_no", "", true, ""),
                q("Is your doctor currently prescribing drugs for your blood pressure or a heart condition?", "yes_no", "", true, ""),
                q("Do you know of any other reason why you should not do physical activity?", "yes_no", "", true, ""),
                q("If you answered YES to any question, please explain.", "textarea", "", false, ""),
            ],
        ),
        (
            "Liability Waiver & Consent",
            "waiver",
            "Informed consent and acknowledgment of exercise risk.",
            vec![
                q("I confirm the information I have provided is accurate and complete.", "checkbox", "", true, ""),
                q("I understand that exercise involves risks and I voluntarily accept them.", "checkbox", "", true, ""),
                q("I consent to participate in a fitness program and to receive coaching.", "checkbox", "", true, ""),
                q("Signature (type your full name)", "signature", "", true, ""),
                q("Date", "date", "", true, ""),
            ],
        ),
    ];
    for (name, kind, description, questions) in defaults {
        conn.execute(
            "INSERT INTO intake_forms (workspace_id, trainer_id, name, description, kind)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            (workspace_id, trainer_id, name, description, kind),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let form_id = conn.last_insert_rowid();
        insert_intake_questions(conn, form_id, &questions)?;
    }
    Ok(())
}

async fn list_intake_forms(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<IntakeFormsQuery>,
) -> Result<Json<Vec<IntakeFormResponse>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if workspace_membership(&conn, query.workspace_id, authed.id)?.is_none() {
        return Err(StatusCode::FORBIDDEN);
    }
    if can_manage_workspace(&conn, query.workspace_id, authed.id)? {
        seed_default_intake_forms(&conn, query.workspace_id, authed.id)?;
    }
    let mut stmt = conn
        .prepare(
            "SELECT id FROM intake_forms
             WHERE workspace_id = ?1 AND archived_at IS NULL ORDER BY id",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let ids: Vec<i64> = stmt
        .query_map([query.workspace_id], |r| r.get(0))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut out = Vec::new();
    for id in ids {
        if let Some(f) = load_intake_form(&conn, id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)? {
            out.push(f);
        }
    }
    Ok(Json(out))
}

async fn get_intake_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(form_id): Path<i64>,
) -> Result<Json<IntakeFormResponse>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let form = load_intake_form(&conn, form_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if workspace_membership(&conn, form.workspace_id, authed.id)?.is_none() {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(Json(form))
}

async fn create_intake_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateIntakeFormRequest>,
) -> Result<(StatusCode, Json<IntakeFormResponse>), StatusCode> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let kind = payload.kind.as_deref().map(str::trim).unwrap_or("custom");
    if !intake_kind_valid(kind) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let description = payload.description.as_deref().map(str::trim).unwrap_or("").to_string();
    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    if !can_manage_workspace(&conn, payload.workspace_id, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute(
        "INSERT INTO intake_forms (workspace_id, trainer_id, name, description, kind)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        (payload.workspace_id, authed.id, &name, &description, kind),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let form_id = tx.last_insert_rowid();
    insert_intake_questions(&tx, form_id, &payload.questions.unwrap_or_default())?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let created = load_intake_form(&conn, form_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_intake_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(form_id): Path<i64>,
    Json(payload): Json<UpdateIntakeFormRequest>,
) -> Result<Json<IntakeFormResponse>, StatusCode> {
    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let (workspace_id, _): (i64, i64) = conn
        .query_row(
            "SELECT workspace_id, trainer_id FROM intake_forms
             WHERE id = ?1 AND archived_at IS NULL",
            [form_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if !can_manage_workspace(&conn, workspace_id, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    if let Some(name) = payload.name.as_deref().map(str::trim) {
        if name.is_empty() {
            return Err(StatusCode::BAD_REQUEST);
        }
        conn.execute("UPDATE intake_forms SET name = ?1 WHERE id = ?2", (name, form_id))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(desc) = payload.description.as_deref().map(str::trim) {
        conn.execute(
            "UPDATE intake_forms SET description = ?1 WHERE id = ?2",
            (desc, form_id),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(kind) = payload.kind.as_deref().map(str::trim) {
        if !intake_kind_valid(kind) {
            return Err(StatusCode::BAD_REQUEST);
        }
        conn.execute("UPDATE intake_forms SET kind = ?1 WHERE id = ?2", (kind, form_id))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    if let Some(questions) = payload.questions {
        let assigned: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM intake_assignments WHERE form_id = ?1",
                [form_id],
                |r| r.get(0),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if assigned > 0 {
            return Err(StatusCode::BAD_REQUEST);
        }
        let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        tx.execute("DELETE FROM intake_form_questions WHERE form_id = ?1", [form_id])
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        insert_intake_questions(&tx, form_id, &questions)?;
        tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    let updated = load_intake_form(&conn, form_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(updated))
}

async fn delete_intake_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(form_id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let workspace_id: i64 = conn
        .query_row(
            "SELECT workspace_id FROM intake_forms WHERE id = ?1 AND archived_at IS NULL",
            [form_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if !can_manage_workspace(&conn, workspace_id, authed.id)? {
        return Err(StatusCode::FORBIDDEN);
    }
    conn.execute(
        "UPDATE intake_forms SET archived_at = datetime('now') WHERE id = ?1",
        [form_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn assign_intake_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(form_id): Path<i64>,
    Json(payload): Json<AssignIntakeRequest>,
) -> Result<Json<AssignIntakeResponse>, StatusCode> {
    if payload.client_ids.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let due_date = match payload.due_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => {
            NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| StatusCode::BAD_REQUEST)?;
            Some(d.to_string())
        }
        None => None,
    };
    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let form = load_intake_form(&conn, form_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let workspace_id = payload.workspace_id.unwrap_or(form.workspace_id);
    if workspace_id != form.workspace_id
        || !can_manage_workspace(&conn, workspace_id, authed.id)?
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut created = 0i64;
    let mut skipped = 0i64;
    let mut pending_notifications: Vec<i64> = Vec::new();
    let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    for client_id in &payload.client_ids {
        if !can_coach_user(&tx, authed.id, *client_id)? {
            return Err(StatusCode::FORBIDDEN);
        }
        let client_member = matches!(
            workspace_membership(&tx, workspace_id, *client_id)?,
            Some((_, role, status, _)) if role == "client" && status == "active"
        );
        if !client_member {
            return Err(StatusCode::FORBIDDEN);
        }
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM intake_assignments
                 WHERE form_id = ?1 AND client_id = ?2
                   AND status IN ('pending', 'submitted') LIMIT 1",
                (form_id, *client_id),
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if existing.is_some() {
            skipped += 1;
            continue;
        }
        tx.execute(
            "INSERT INTO intake_assignments
                (form_id, trainer_id, client_id, workspace_id, due_date)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            (form_id, authed.id, *client_id, workspace_id, &due_date),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        created += 1;
        pending_notifications.push(*client_id);
    }
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    for client_id in pending_notifications {
        notify_user(
            &state,
            &conn,
            client_id,
            Some(authed.id),
            Some(workspace_id),
            None,
            "intake_assigned",
            &format!("New form: {}", form.name),
            "Please complete this form for your coach.",
        );
    }
    Ok(Json(AssignIntakeResponse {
        assignments_created: created,
        assignments_skipped: skipped,
    }))
}

fn load_intake_assignment_summary(
    conn: &rusqlite::Connection,
    assignment_id: i64,
) -> rusqlite::Result<Option<IntakeAssignmentSummary>> {
    conn.query_row(
        "SELECT a.id, a.form_id, f.name, f.kind, a.workspace_id, a.trainer_id, a.client_id,
                u.name, a.status, a.due_date, a.assigned_at, a.submitted_at, a.reviewed_at,
                a.reviewed_by, a.coach_note,
                (SELECT COUNT(*) FROM intake_form_questions q WHERE q.form_id = f.id),
                (SELECT COUNT(*) FROM intake_answers ans WHERE ans.assignment_id = a.id)
         FROM intake_assignments a
         JOIN intake_forms f ON f.id = a.form_id
         JOIN users u ON u.id = a.client_id
         WHERE a.id = ?1",
        [assignment_id],
        |r| {
            Ok(IntakeAssignmentSummary {
                id: r.get(0)?,
                form_id: r.get(1)?,
                form_name: r.get(2)?,
                form_kind: r.get(3)?,
                workspace_id: r.get(4)?,
                trainer_id: r.get(5)?,
                client_id: r.get(6)?,
                client_name: r.get(7)?,
                status: r.get(8)?,
                due_date: r.get(9)?,
                assigned_at: r.get(10)?,
                submitted_at: r.get(11)?,
                reviewed_at: r.get(12)?,
                reviewed_by: r.get(13)?,
                coach_note: r.get(14)?,
                question_count: r.get(15)?,
                answered_count: r.get(16)?,
            })
        },
    )
    .optional()
}

fn load_intake_assignment_detail(
    conn: &rusqlite::Connection,
    assignment_id: i64,
) -> Result<IntakeAssignmentDetail, StatusCode> {
    let assignment = load_intake_assignment_summary(conn, assignment_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let form = load_intake_form(conn, assignment.form_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut stmt = conn
        .prepare(
            "SELECT question_id, answer FROM intake_answers
             WHERE assignment_id = ?1 ORDER BY question_id",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let answers = stmt
        .query_map([assignment_id], |r| {
            Ok(IntakeAnswerResponse {
                question_id: r.get(0)?,
                answer: r.get(1)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(IntakeAssignmentDetail {
        assignment,
        form,
        answers,
    })
}

async fn list_intake_assignments(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<IntakeAssignmentsQuery>,
) -> Result<Json<Vec<IntakeAssignmentSummary>>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let mut filter_client: Option<i64> = None;
    let mut filter_workspace: Option<i64> = None;
    if let Some(ws) = query.workspace_id {
        let membership = workspace_membership(&conn, ws, authed.id)?.ok_or(StatusCode::FORBIDDEN)?;
        if membership.1 == "client" {
            filter_client = Some(authed.id);
        }
        filter_workspace = Some(ws);
        if let Some(cid) = query.client_id {
            if cid != authed.id && !can_coach_user(&conn, authed.id, cid)? {
                return Err(StatusCode::FORBIDDEN);
            }
            filter_client = Some(cid);
        }
    } else if let Some(cid) = query.client_id {
        if cid != authed.id && !can_coach_user(&conn, authed.id, cid)? {
            return Err(StatusCode::FORBIDDEN);
        }
        filter_client = Some(cid);
    } else {
        filter_client = Some(authed.id);
    }
    let mut sql = String::from(
        "SELECT a.id, a.form_id, f.name, f.kind, a.workspace_id, a.trainer_id, a.client_id,
                u.name, a.status, a.due_date, a.assigned_at, a.submitted_at, a.reviewed_at,
                a.reviewed_by, a.coach_note,
                (SELECT COUNT(*) FROM intake_form_questions q WHERE q.form_id = f.id),
                (SELECT COUNT(*) FROM intake_answers ans WHERE ans.assignment_id = a.id)
         FROM intake_assignments a
         JOIN intake_forms f ON f.id = a.form_id
         JOIN users u ON u.id = a.client_id
         WHERE 1=1",
    );
    let mut params: Vec<i64> = Vec::new();
    let mut status_filter: Option<String> = None;
    if let Some(ws) = filter_workspace {
        sql.push_str(" AND a.workspace_id = ?");
        params.push(ws);
    }
    if let Some(cid) = filter_client {
        sql.push_str(" AND a.client_id = ?");
        params.push(cid);
    }
    if let Some(status) = query.status.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !matches!(status, "pending" | "submitted" | "reviewed") {
            return Err(StatusCode::BAD_REQUEST);
        }
        sql.push_str(" AND a.status = ?");
        status_filter = Some(status.to_string());
    }
    sql.push_str(" ORDER BY a.id DESC");
    let mut stmt = conn.prepare(&sql).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut bound: Vec<Box<dyn rusqlite::ToSql>> = params.into_iter().map(|v| Box::new(v) as Box<dyn rusqlite::ToSql>).collect();
    if let Some(status) = status_filter {
        bound.push(Box::new(status));
    }
    let rows = stmt
        .query_map(rusqlite::params_from_iter(bound.iter().map(|b| b.as_ref())), |r| {
            Ok(IntakeAssignmentSummary {
                id: r.get(0)?,
                form_id: r.get(1)?,
                form_name: r.get(2)?,
                form_kind: r.get(3)?,
                workspace_id: r.get(4)?,
                trainer_id: r.get(5)?,
                client_id: r.get(6)?,
                client_name: r.get(7)?,
                status: r.get(8)?,
                due_date: r.get(9)?,
                assigned_at: r.get(10)?,
                submitted_at: r.get(11)?,
                reviewed_at: r.get(12)?,
                reviewed_by: r.get(13)?,
                coach_note: r.get(14)?,
                question_count: r.get(15)?,
                answered_count: r.get(16)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

async fn get_intake_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(assignment_id): Path<i64>,
) -> Result<Json<IntakeAssignmentDetail>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let assignment = load_intake_assignment_summary(&conn, assignment_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let allowed = authed.id == assignment.client_id
        || can_coach_user(&conn, authed.id, assignment.client_id)?
        || can_manage_workspace(&conn, assignment.workspace_id, authed.id)?;
    if !allowed {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(Json(load_intake_assignment_detail(&conn, assignment_id)?))
}

async fn submit_intake_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(assignment_id): Path<i64>,
    Json(payload): Json<SubmitIntakeRequest>,
) -> Result<Json<IntakeAssignmentDetail>, StatusCode> {
    let mut conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let assignment = load_intake_assignment_summary(&conn, assignment_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if authed.id != assignment.client_id {
        return Err(StatusCode::FORBIDDEN);
    }
    if assignment.status != "pending" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let form = load_intake_form(&conn, assignment.form_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut answer_map: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
    for a in payload.answers {
        answer_map.insert(a.question_id, a.answer.unwrap_or_default().trim().to_string());
    }
    for q in &form.questions {
        if q.required {
            let val = answer_map.get(&q.id).map(String::as_str).unwrap_or("");
            if val.trim().is_empty() {
                return Err(StatusCode::BAD_REQUEST);
            }
        }
    }
    let question_ids: std::collections::HashSet<i64> =
        form.questions.iter().map(|q| q.id).collect();
    let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.execute("DELETE FROM intake_answers WHERE assignment_id = ?1", [assignment_id])
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    for (qid, answer) in &answer_map {
        if !question_ids.contains(qid) {
            continue;
        }
        tx.execute(
            "INSERT INTO intake_answers (assignment_id, question_id, answer)
             VALUES (?1, ?2, ?3)",
            (assignment_id, *qid, answer),
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    tx.execute(
        "UPDATE intake_assignments
         SET status = 'submitted', submitted_at = datetime('now'), reviewed_at = NULL, reviewed_by = NULL
         WHERE id = ?1",
        [assignment_id],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut recipients = coach_recipients(&conn, assignment.client_id);
    recipients.push((assignment.trainer_id, Some(assignment.workspace_id)));
    let mut seen = std::collections::HashSet::new();
    for (coach_id, ws) in recipients {
        if !seen.insert(coach_id) || coach_id == authed.id {
            continue;
        }
        notify_user(
            &state,
            &conn,
            coach_id,
            Some(authed.id),
            ws,
            None,
            "intake_submitted",
            &format!("{} submitted {}", assignment.client_name, assignment.form_name),
            "Review the submitted form in Intake.",
        );
    }
    Ok(Json(load_intake_assignment_detail(&conn, assignment_id)?))
}

async fn review_intake_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(assignment_id): Path<i64>,
    Json(payload): Json<ReviewIntakeRequest>,
) -> Result<Json<IntakeAssignmentDetail>, StatusCode> {
    let conn = state.db.lock().await;
    let authed = require_auth(&headers, &conn)?;
    let assignment = load_intake_assignment_summary(&conn, assignment_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let allowed = can_coach_user(&conn, authed.id, assignment.client_id)?
        || can_manage_workspace(&conn, assignment.workspace_id, authed.id)?;
    if !allowed {
        return Err(StatusCode::FORBIDDEN);
    }
    if assignment.status == "pending" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let note = payload
        .coach_note
        .as_deref()
        .map(str::trim)
        .map(str::to_string)
        .unwrap_or(assignment.coach_note);
    conn.execute(
        "UPDATE intake_assignments
         SET status = 'reviewed', reviewed_at = datetime('now'), reviewed_by = ?1, coach_note = ?2
         WHERE id = ?3",
        (authed.id, &note, assignment_id),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(load_intake_assignment_detail(&conn, assignment_id)?))
}

// ---------------------------------------------------------------------------
// Email + password auth (Argon2id hashes, opaque tokens stored as SHA-256)
// ---------------------------------------------------------------------------

const AUTH_COOKIE: &str = "gym_note_session";
/// Sessions stay logged in for phones/PWAs; idle expiry slides 90 days on activity.
const SESSION_TTL_DAYS: i64 = 90;
/// Cookie lifetime (400 days is the browser maximum).
const SESSION_COOKIE_MAX_AGE_SECS: i64 = 400 * 24 * 60 * 60;

#[derive(Serialize, Clone, Debug)]
struct WorkspaceSummary {
    id: i64,
    member_id: i64,
    name: String,
    kind: String,
    owner_id: i64,
    role: String,
    status: String,
    calendar_shared: bool,
    invited_by_name: Option<String>,
    review_scope: String,
    created_at: String,
}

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
    timezone: String,
    currency: String,
    theme: String,
    workspaces: Vec<WorkspaceSummary>,
}

#[derive(Deserialize)]
struct RegisterRequest {
    name: String,
    email: String,
    password: String,
    phone: Option<String>,
    role: Option<String>,
    invite_code: Option<String>,
    challenge_id: Option<String>,
    solution: Option<String>,
}

#[derive(Deserialize)]
struct LoginRequest {
    email: String,
    password: String,
    challenge_id: Option<String>,
    solution: Option<String>,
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
    timezone: Option<String>,
    currency: Option<String>,
    theme: Option<String>,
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
    let user = db
        .query_row(
            "SELECT u.id, u.name, u.email, u.phone, u.role, u.is_admin,
                    u.default_weight_unit, u.default_rest_sec, u.warn_minutes, u.timezone, u.currency, u.theme
             FROM auth_sessions a JOIN users u ON u.id = a.user_id
             WHERE a.token_hash = ?1 AND a.expires_at > datetime('now')",
            [&token_hash],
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
                    timezone: row.get(9)?,
                    currency: row.get(10)?,
                    theme: row.get(11)?,
                    workspaces: vec![],
                })
            },
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match user {
        Some(mut user) => {
            let _ = db.execute(
                &format!(
                    "UPDATE auth_sessions SET last_seen_at = datetime('now'), expires_at = datetime('now', '+{} days') WHERE token_hash = ?1",
                    SESSION_TTL_DAYS
                ),
                [&token_hash],
            );
            user.workspaces = load_user_workspaces(db, user.id)?;
            Ok(Some(user))
        }
        None => Ok(None),
    }
}

/// Creates a login token row and returns the raw token.
fn create_auth_session(db: &rusqlite::Connection, user_id: i64) -> Result<String, ApiError> {
    let token = generate_token();
    db.execute(
        &format!(
            "INSERT INTO auth_sessions (token_hash, user_id, expires_at, last_seen_at) VALUES (?1, ?2, datetime('now', '+{} days'), datetime('now'))",
            SESSION_TTL_DAYS
        ),
        (sha256_hex(&token), user_id),
    )
    .map_err(|_| db_error())?;
    Ok(token)
}

fn session_cookie(token: &str) -> HeaderValue {
    HeaderValue::from_str(&format!(
        "{AUTH_COOKIE}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={SESSION_COOKIE_MAX_AGE_SECS}"
    ))
    .expect("cookie header is valid ascii")
}

fn clear_cookie() -> HeaderValue {
    HeaderValue::from_static("gym_note_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0")
}

fn load_user_summary(db: &rusqlite::Connection, user_id: i64) -> Result<Option<UserSummary>, ApiError> {
    let user = db
        .query_row(
            "SELECT id, name, email, phone, role, is_admin,
                    default_weight_unit, default_rest_sec, warn_minutes, timezone, currency, theme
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
                    timezone: row.get(9)?,
                    currency: row.get(10)?,
                    theme: row.get(11)?,
                    workspaces: vec![],
                })
            },
        )
        .optional()
        .map_err(|_| db_error())?;
    match user {
        Some(mut user) => {
            user.workspaces = load_user_workspaces(db, user.id).map_err(|_| db_error())?;
            Ok(Some(user))
        }
        None => Ok(None),
    }
}

async fn auth_register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<RegisterRequest>,
) -> Result<(StatusCode, [(HeaderName, HeaderValue); 1], Json<UserSummary>), ApiError> {
    enforce_rate_limit(&state, &headers, "register", 5)?;
    verify_pow(&state, &headers, payload.challenge_id.as_deref(), payload.solution.as_deref())?;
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
    ensure_personal_workspace(&tx, user_id).map_err(|_| db_error())?;
    if role == "trainer" {
        ensure_coaching_workspace(&tx, user_id).map_err(|_| db_error())?;
    }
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
    let client_ip = request_client_ip(&headers, None);
    let ts = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    println!(
        "AUTH ts={} event=register_ok user_id={} email=\"{}\" ip={} bootstrap={}",
        ts,
        user_id,
        sanitize_log_value(&email, 200),
        client_ip,
        bootstrap
    );
    Ok((
        StatusCode::CREATED,
        [(header::SET_COOKIE, session_cookie(&token))],
        Json(user),
    ))
}

const POW_DIFFICULTY: usize = 4;
const POW_TTL_SECS: i64 = 180;

fn random_hex(bytes: usize) -> String {
    use rand::RngCore;
    let mut buf = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    hex::encode(buf)
}

async fn auth_challenge(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    enforce_rate_limit(&state, &headers, "challenge", 120)?;
    let ip = request_client_ip(&headers, None);
    let now = chrono::Utc::now().timestamp();
    let id = random_hex(16);
    let nonce = random_hex(16);
    {
        let mut map = state.challenges.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, c| c.expires_at > now);
        if map.len() > 5000 {
            // Bound memory under flood: drop expired/all if huge.
            map.retain(|_, c| c.expires_at > now + POW_TTL_SECS / 2);
            if map.len() > 5000 {
                return Err(api_error(StatusCode::TOO_MANY_REQUESTS, "Too many pending security checks"));
            }
        }
        map.insert(
            id.clone(),
            AuthChallenge {
                nonce: nonce.clone(),
                difficulty: POW_DIFFICULTY,
                expires_at: now + POW_TTL_SECS,
                ip,
            },
        );
    }
    Ok(Json(serde_json::json!({
        "challenge_id": id,
        "nonce": nonce,
        "difficulty": POW_DIFFICULTY,
        "expires_in": POW_TTL_SECS,
    })))
}

/// Verifies and consumes a one-time proof-of-work challenge. Binds to client IP and short TTL.
fn verify_pow(
    state: &AppState,
    headers: &HeaderMap,
    challenge_id: Option<&str>,
    solution: Option<&str>,
) -> Result<(), ApiError> {
    let ip = request_client_ip(headers, None);
    let fail = |reason: &str| -> ApiError {
        println!(
            "AUTH ts={} event=challenge_failed ip={} reason={}",
            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            ip,
            reason
        );
        api_error(StatusCode::BAD_REQUEST, "Security check failed. Please refresh and try again.")
    };
    let Some(id) = challenge_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(fail("missing_challenge"));
    };
    let Some(sol) = solution.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(fail("missing_solution"));
    };
    let entry = {
        let mut map = state.challenges.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(id)
    };
    let Some(ch) = entry else {
        return Err(fail("unknown_or_used_challenge"));
    };
    let now = chrono::Utc::now().timestamp();
    if ch.expires_at < now {
        return Err(fail("expired"));
    }
    if ch.ip != ip {
        return Err(fail("ip_mismatch"));
    }
    let prefix = "0".repeat(ch.difficulty);
    let digest = sha256_hex(&format!("{}:{}", ch.nonce, sol));
    if !digest.starts_with(&prefix) {
        return Err(fail("bad_solution"));
    }
    Ok(())
}

async fn auth_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> Result<(StatusCode, [(HeaderName, HeaderValue); 1], Json<UserSummary>), ApiError> {
    let client_ip = request_client_ip(&headers, None);
    let ts = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let login_email = sanitize_log_value(&normalize_email(&payload.email), 200);
    enforce_rate_limit(&state, &headers, "login", 15).map_err(|e| {
        println!("AUTH ts={} event=login_rate_limited email=\"{}\" ip={}", ts, login_email, client_ip);
        e
    })?;
    verify_pow(&state, &headers, payload.challenge_id.as_deref(), payload.solution.as_deref())?;
    let email = normalize_email(&payload.email);
    let invalid = || {
        println!("AUTH ts={} event=login_failed email=\"{}\" ip={} reason=invalid_credentials", ts, login_email, client_ip);
        api_error(StatusCode::UNAUTHORIZED, "Invalid email or password")
    };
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
    println!(
        "AUTH ts={} event=login_ok user_id={} email=\"{}\" ip={}",
        ts, user_id, login_email, client_ip
    );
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
    let client_ip = request_client_ip(&headers, None);
    let ts = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    if let Some(token) = extract_token(&headers) {
        let conn = state.db.lock().await;
        let _ = conn.execute("DELETE FROM auth_sessions WHERE token_hash = ?1", [sha256_hex(&token)]);
        println!("AUTH ts={} event=logout ip={}", ts, client_ip);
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
    if let Some(tz) = payload.timezone.as_deref().map(str::trim) {
        if tz.len() > 64
            || !tz
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
        {
            return Err(api_error(StatusCode::BAD_REQUEST, "Timezone must be a valid IANA name"));
        }
        conn.execute(
            "UPDATE users SET timezone = ?1 WHERE id = ?2",
            (tz, user.id),
        )
        .map_err(|_| db_error())?;
    }
    if let Some(currency) = payload.currency.as_deref().map(str::trim) {
        let upper = currency.to_uppercase();
        if upper.len() != 3 || !upper.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(api_error(StatusCode::BAD_REQUEST, "Currency must be a 3-letter code"));
        }
        conn.execute(
            "UPDATE users SET currency = ?1 WHERE id = ?2",
            (&upper, user.id),
        )
        .map_err(|_| db_error())?;
    }
    if let Some(theme) = payload.theme.as_deref().map(str::trim) {
        if !matches!(
            theme,
            "slate" | "warm" | "nord" | "dark" | "rose" | "everforest" | "catppuccin" | "tokyo"
        ) {
            return Err(api_error(
                StatusCode::BAD_REQUEST,
                "theme must be slate, warm, nord, dark, rose, everforest, catppuccin, or tokyo",
            ));
        }
        conn.execute(
            "UPDATE users SET theme = ?1 WHERE id = ?2",
            (theme, user.id),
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

/// True if 'authed' is the target user or an active coach of them in a shared workspace.
fn can_access_user(
    db: &rusqlite::Connection,
    target_user_id: i64,
    authed: &UserSummary,
) -> Result<bool, StatusCode> {
    if target_user_id == authed.id {
        return Ok(true);
    }
    can_coach_user(db, authed.id, target_user_id)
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
    let refresh_cookie = req.uri().path() == "/api/auth/me" && extract_token(req.headers()).is_some();
    let token = if refresh_cookie { extract_token(req.headers()) } else { None };
    let conn = state.db.lock().await;
    let authed = extract_auth_user(req.headers(), &conn);
    drop(conn);
    match authed {
        Ok(Some(_)) => {
            let mut response = next.run(req).await;
            if let Some(token) = token {
                response.headers_mut().insert(header::SET_COOKIE, session_cookie(&token));
            }
            response
        }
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

fn is_local_or_tailnet_ip(raw: &str) -> bool {
    let raw = raw.trim();
    if raw.is_empty() || raw == "-" {
        return true;
    }
    let ip: std::net::IpAddr = match raw.parse() {
        Ok(ip) => ip,
        Err(_) => return false,
    };
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || (o[0] == 100 && (64..=127).contains(&o[1]))
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return v4.is_loopback() || v4.is_private() || v4.is_link_local();
            }
            let first = v6.segments()[0];
            v6.is_loopback()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
        }
    }
}

fn auth_status_is_trusted(req: &Request) -> bool {
    let peer = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0);
    let client_ip = request_client_ip(req.headers(), peer);
    is_local_or_tailnet_ip(&client_ip)
}

async fn auth_status(State(state): State<AppState>, req: Request) -> Result<Json<serde_json::Value>, ApiError> {
    let trusted = auth_status_is_trusted(&req);
    let conn = state.db.lock().await;
    let needs = needs_setup(&conn)?;
    let visible = if trusted { needs } else { false };
    Ok(Json(serde_json::json!({ "needs_setup": visible })))
}

async fn health(State(state): State<AppState>) -> (StatusCode, Json<serde_json::Value>) {
    let db_ok = {
        let conn = state.db.lock().await;
        conn.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
            .is_ok()
    };
    let status = if db_ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (
        status,
        Json(serde_json::json!({
            "status": if db_ok { "ok" } else { "degraded" },
            "db": db_ok,
        })),
    )
}

#[derive(Deserialize)]
struct RequestAccessBody {
    email: String,
    website: Option<String>,
    challenge_id: Option<String>,
    solution: Option<String>,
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
    verify_pow(&state, &headers, payload.challenge_id.as_deref(), payload.solution.as_deref())?;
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

    // Build exercise lookup maps (exact name, aliases, normalized keys) once per batch.
    type ExInfo = (i64, String, String);
    let mut exact_map: std::collections::HashMap<String, ExInfo> = std::collections::HashMap::new();
    let mut norm_map: std::collections::HashMap<String, ExInfo> = std::collections::HashMap::new();
    {
        let mut stmt = tx
            .prepare("SELECT id, name, muscle_group FROM exercises")
            .map_err(|_| db_error())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })
            .map_err(|_| db_error())?;
        for row in rows {
            let (id, name, mg) = row.map_err(|_| db_error())?;
            exact_map.insert(name.trim().to_lowercase(), (id, name.clone(), mg.clone()));
            norm_map
                .entry(db::normalize_exercise_key(&name))
                .or_insert((id, name, mg));
        }
    }
    let mut alias_map: std::collections::HashMap<String, ExInfo> = std::collections::HashMap::new();
    let mut alias_norm_map: std::collections::HashMap<String, ExInfo> = std::collections::HashMap::new();
    {
        let mut stmt = tx
            .prepare(
                "SELECT a.alias, a.alias_norm, e.id, e.name, e.muscle_group
                 FROM exercise_aliases a JOIN exercises e ON e.id = a.exercise_id",
            )
            .map_err(|_| db_error())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(|_| db_error())?;
        for row in rows {
            let (alias, alias_norm, id, name, mg) = row.map_err(|_| db_error())?;
            let info = (id, name, mg);
            alias_map.insert(alias.trim().to_lowercase(), info.clone());
            alias_norm_map.insert(alias_norm, info);
        }
    }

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
            let raw_name = block.exercise_name.clone();
            let lower_name = raw_name.trim().to_lowercase();
            let norm_name = db::normalize_exercise_key(&raw_name);
            let resolved = exact_map
                .get(&lower_name)
                .or_else(|| alias_map.get(&lower_name))
                .or_else(|| alias_norm_map.get(&norm_name))
                .or_else(|| norm_map.get(&norm_name))
                .cloned();

            let (exercise_id, canonical_name, muscle_group) = match resolved {
                Some((id, name, mg)) => (id, name, mg),
                None => {
                    let default_mg = "conditioning".to_string();
                    tx.execute(
                        "INSERT INTO exercises (name, muscle_group, equipment, is_custom, created_by) VALUES (?1, ?2, '', 1, ?3)",
                        (&raw_name, &default_mg, user.id),
                    )
                    .map_err(|_| db_error())?;
                    (tx.last_insert_rowid(), raw_name.clone(), default_mg)
                }
            };

            let b_type = if block.block_type == "conditioning" {
                "conditioning"
            } else {
                "strength"
            };
            let b_unit = if block.weight_unit == "kg" { "kg" } else { "lb" };
            let source_name = if raw_name.trim() != canonical_name.trim() {
                Some(raw_name.as_str())
            } else {
                None
            };

            tx.execute(
                "INSERT INTO blocks (session_id, exercise_name, block_type, notes, sort_order, exercise_id, muscle_group, weight_unit, source_exercise_name)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                (
                    session_id,
                    &canonical_name,
                    b_type,
                    &block.notes,
                    idx as i32,
                    exercise_id,
                    &muscle_group,
                    b_unit,
                    source_name,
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


#[derive(Deserialize)]
struct CalendarSummaryQuery {
    start: Option<String>,
    end: Option<String>,
    user_id: Option<i64>,
}

async fn calendar_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<CalendarSummaryQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let conn = state.db.lock().await;
    let user = extract_auth_user(&headers, &conn)
        .map_err(|_| db_error())?
        .ok_or_else(|| api_error(StatusCode::UNAUTHORIZED, "Not logged in"))?;

    let start = query
        .start
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "start is required"))?;
    let end = query
        .end
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "end is required"))?;
    if !is_valid_date(start) || !is_valid_date(end) {
        return Err(api_error(StatusCode::BAD_REQUEST, "start and end must be YYYY-MM-DD"));
    }

    let target_user_id = match query.user_id {
        None => user.id,
        Some(uid) if uid == user.id => user.id,
        Some(uid) if can_access_user(&conn, uid, &user).map_err(|_| db_error())? => uid,
        Some(_) => return Err(api_error(StatusCode::FORBIDDEN, "Not allowed to view this user")),
    };

    #[derive(Default)]
    struct DayAgg {
        session_count: i64,
        titles: Vec<String>,
        notes: Vec<String>,
        set_count: i64,
        rep_count: i64,
        volume: f64,
        duration_seconds: i64,
        max_rpe: Option<i64>,
        best_exercise: Option<String>,
        best_weight: Option<f64>,
        unit: Option<String>,
    }

    let mut days: std::collections::BTreeMap<String, DayAgg> = std::collections::BTreeMap::new();

    {
        let mut stmt = conn
            .prepare(
                "SELECT session_date, title, notes, COALESCE(duration_seconds, 0), post_rpe, weight_unit
                 FROM sessions
                 WHERE user_id = ?1 AND archived_at IS NULL
                   AND session_date IS NOT NULL AND session_date >= ?2 AND session_date <= ?3
                 ORDER BY session_date ASC, id ASC",
            )
            .map_err(|_| db_error())?;
        let rows = stmt
            .query_map((target_user_id, start, end), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })
            .map_err(|_| db_error())?;
        for row in rows {
            let (date, title, notes, duration, rpe, unit) = row.map_err(|_| db_error())?;
            let agg = days.entry(date).or_default();
            agg.session_count += 1;
            agg.titles.push(title);
            if let Some(n) = notes.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
                agg.notes.push(n);
            }
            agg.duration_seconds += duration;
            if let Some(r) = rpe {
                agg.max_rpe = Some(agg.max_rpe.map_or(r, |cur| cur.max(r)));
            }
            if agg.unit.is_none() {
                agg.unit = Some(unit);
            }
        }
    }

    // Per-day set stats in range.
    {
        let mut stmt = conn
            .prepare(
                "SELECT s.session_date, b.exercise_name, st.weight, st.reps
                 FROM sets st
                 JOIN blocks b ON b.id = st.block_id
                 JOIN sessions s ON s.id = b.session_id
                 WHERE s.user_id = ?1 AND s.archived_at IS NULL AND b.archived_at IS NULL
                   AND COALESCE(st.completed, 0) = 1
                   AND s.session_date IS NOT NULL AND s.session_date >= ?2 AND s.session_date <= ?3",
            )
            .map_err(|_| db_error())?;
        let rows = stmt
            .query_map((target_user_id, start, end), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<f64>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                ))
            })
            .map_err(|_| db_error())?;
        for row in rows {
            let (date, exercise, weight, reps) = row.map_err(|_| db_error())?;
            let agg = days.entry(date).or_default();
            agg.set_count += 1;
            if let Some(rp) = reps {
                if rp > 0 {
                    agg.rep_count += rp;
                }
            }
            if let (Some(w), Some(rp)) = (weight, reps) {
                if w > 0.0 && rp > 0 {
                    agg.volume += w * rp as f64;
                }
            }
            if let Some(w) = weight {
                if w > 0.0 && agg.best_weight.map_or(true, |b| w > b) {
                    agg.best_weight = Some(w);
                    agg.best_exercise = Some(exercise);
                }
            }
        }
    }

    // PRs: completed working sets that beat the previous best weight for that exercise.
    let mut prs_by_date: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let mut running_max: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT s.session_date,
                        COALESCE(CAST(b.exercise_id AS TEXT), lower(trim(b.exercise_name))) AS ex_key,
                        COALESCE(e.name, b.exercise_name) AS ex_name,
                        st.weight
                 FROM sets st
                 JOIN blocks b ON b.id = st.block_id
                 JOIN sessions s ON s.id = b.session_id
                 LEFT JOIN exercises e ON e.id = b.exercise_id
                 WHERE s.user_id = ?1 AND s.archived_at IS NULL AND b.archived_at IS NULL
                   AND COALESCE(st.completed, 0) = 1
                   AND st.weight IS NOT NULL AND st.weight > 0
                   AND COALESCE(st.set_type, 'working') != 'warmup'
                   AND s.session_date IS NOT NULL
                 ORDER BY s.session_date ASC, s.id ASC, b.sort_order ASC, st.set_number ASC",
            )
            .map_err(|_| db_error())?;
        let rows = stmt
            .query_map([target_user_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, f64>(3)?,
                ))
            })
            .map_err(|_| db_error())?;
        for row in rows {
            let (date, key, name, weight) = row.map_err(|_| db_error())?;
            let is_pr = match running_max.get(&key) {
                Some(prev) => weight > *prev,
                None => false,
            };
            if is_pr {
                let list = prs_by_date.entry(date).or_default();
                if !list.iter().any(|n| n == &name) {
                    list.push(name);
                }
            }
            let entry = running_max.entry(key).or_insert(0.0);
            if weight > *entry {
                *entry = weight;
            }
        }
    }

    let out: Vec<serde_json::Value> = days
        .into_iter()
        .map(|(date, agg)| {
            let prs = prs_by_date.remove(&date).unwrap_or_default();
            serde_json::json!({
                "date": date,
                "session_count": agg.session_count,
                "titles": agg.titles,
                "notes": agg.notes,
                "set_count": agg.set_count,
                "total_reps": agg.rep_count,
                "volume": (agg.volume * 10.0).round() / 10.0,
                "unit": agg.unit.unwrap_or_else(|| "lb".to_string()),
                "duration_min": if agg.duration_seconds > 0 { Some((agg.duration_seconds + 30) / 60) } else { None },
                "max_rpe": agg.max_rpe,
                "best_exercise": agg.best_exercise,
                "best_weight": agg.best_weight,
                "prs": prs,
            })
        })
        .collect();

    Ok(Json(serde_json::json!({ "days": out })))
}

pub fn create_app(db_path: &str) -> rusqlite::Result<Router> {
    create_app_with_web(db_path, None)
}

pub fn create_app_with_web(db_path: &str, web_dir: Option<&str>) -> rusqlite::Result<Router> {
    let conn = db::init_db(db_path)?;

    // Apply any pre-existing unapplied payments/credit to open invoices.
    {
        let pairs: Vec<(i64, i64)> = conn
            .prepare(
                "SELECT DISTINCT trainer_id, client_id FROM billing_payments
                 WHERE invoice_id IS NULL AND amount_cents > 0",
            )
            .and_then(|mut stmt| {
                stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
                    .collect::<Result<Vec<_>, _>>()
            })
            .unwrap_or_default();
        for (trainer_id, client_id) in pairs {
            let _ = apply_client_credit(&conn, trainer_id, client_id);
        }
    }

    let state = AppState {
        db: Arc::new(Mutex::new(conn)),
        rate_limiter: Arc::new(RateLimiter::default()),
        challenges: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
    };

    let exercise_media_dir = std::env::var("GYM_NOTE_EXERCISE_MEDIA_DIR")
        .unwrap_or_else(|_| "uploads/exercises".to_string());
    let public = Router::new()
        .nest_service("/exercise-images", ServeDir::new(exercise_media_dir))
        .route("/api/auth/register", post(auth_register))
        .route("/api/auth/login", post(auth_login))
        .route("/api/auth/logout", post(auth_logout))
        .route("/api/auth/me", get(auth_me).patch(auth_update_me))
        .route("/api/auth/status", get(auth_status))
        .route("/api/auth/challenge", get(auth_challenge))
        .route("/api/health", get(health))
        .route("/api/auth/request-access", post(auth_request_access))
        .route("/api/admin/signup-requests", get(admin_list_signup_requests))
        .route("/api/admin/signup-requests/purge-flagged", post(admin_purge_flagged))
        .route("/api/admin/signup-requests/{id}", delete(admin_delete_signup_request))
        .route("/api/admin/signup-requests/{id}/approve", post(admin_approve_signup_request))
        .route("/api/admin/signup-requests/{id}/reject", post(admin_reject_signup_request))
        .route("/api/payments/stripe/webhook/{trainer_id}", post(stripe_webhook));

    let protected = Router::new()
        .route("/api/me/metrics", get(list_my_metrics).post(create_my_metric))
        .route("/api/me/metrics/{id}", delete(delete_my_metric))
        .route(
            "/api/me/photos",
            get(list_my_photos)
                .post(upload_my_photo)
                .layer(DefaultBodyLimit::max(15 * 1024 * 1024)),
        )
        .route("/api/me/photos/{id}", get(get_my_photo).delete(delete_my_photo))
        .route("/api/sessions/calendar-summary", get(calendar_summary))
        .route("/api/sessions", get(list_sessions).post(create_session))
        .route("/api/sessions/{id}", get(get_session).patch(update_session).delete(delete_session))
        .route("/api/users", get(list_users).post(create_user))
        .route("/api/exercises", get(list_exercises).post(create_exercise))
        .route(
            "/api/exercises/{id}",
            get(get_exercise).patch(update_exercise).delete(delete_exercise),
        )
        .route("/api/exercises/{id}/favorite", post(toggle_exercise_favorite))
        .route("/api/recovery-check", get(recovery_check))
        .route("/api/stats", get(get_stats))
        .route("/api/trainer-clients", post(create_trainer_client))
        .route("/api/trainer-clients/{id}", patch(update_trainer_client))
        .route("/api/trainer-clients/{id}/{action}", post(respond_coach_link))
        .route("/api/trainer/clients", get(trainer_roster).post(add_roster_client))
        .route("/api/coach-links", get(my_coach_links))
        .route("/api/workspaces", get(list_workspaces).post(create_workspace))
        .route("/api/workspaces/{id}", patch(update_workspace))
        .route("/api/workspaces/{id}/members", get(list_workspace_members))
        .route("/api/workspaces/{id}/clients", get(workspace_clients).post(invite_workspace_client))
        .route("/api/workspaces/{id}/clients/{client_id}/profile", get(get_client_profile).put(update_client_profile))
        .route("/api/workspaces/{id}/clients/{client_id}/notes", get(list_client_notes).post(create_client_note))
        .route("/api/workspaces/{id}/clients/{client_id}/notes/{note_id}", delete(delete_client_note))
        .route("/api/workspaces/{id}/clients/{client_id}/metrics", get(list_body_metrics).post(create_body_metric))
        .route("/api/workspaces/{id}/clients/{client_id}/metrics/{metric_id}", delete(delete_body_metric))
        .route(
            "/api/workspaces/{id}/clients/{client_id}/photos",
            get(list_progress_photos)
                .post(upload_progress_photo)
                .layer(DefaultBodyLimit::max(15 * 1024 * 1024)),
        )
        .route(
            "/api/workspaces/{id}/clients/{client_id}/photos/{photo_id}",
            get(get_progress_photo).delete(delete_progress_photo),
        )
        .route("/api/workspaces/{id}/clients/{client_id}/report", get(client_report))
        .route("/api/workspaces/{id}/clients/{client_id}/billing", get(client_billing))
        .route("/api/workspaces/{id}/clients/{client_id}/goals", get(list_client_goals).post(create_client_goal))
        .route("/api/workspaces/{id}/clients/{client_id}/goal-current", get(client_goal_current))
        .route(
            "/api/workspaces/{id}/clients/{client_id}/goals/{goal_id}",
            patch(update_client_goal).delete(delete_client_goal),
        )
        .route("/api/me/goals", get(list_my_goals).post(create_my_goal))
        .route("/api/me/consistency", get(my_consistency))
        .route("/api/me/weekly-checkins", get(list_my_weekly_checkins).post(save_my_weekly_checkin))
        .route(
            "/api/workspaces/{id}/clients/{client_id}/weekly-checkins",
            get(list_client_weekly_checkins),
        )
        .route(
            "/api/workspaces/{id}/clients/{client_id}/consistency",
            get(client_consistency),
        )
        .route("/api/me/goals/{id}", patch(update_my_goal).delete(delete_my_goal))
        .route("/api/me/dexa/parse", post(parse_my_dexa_csv))
        .route("/api/me/dexa/scans", get(list_my_dexa_scans).post(create_my_dexa_scans))
        .route("/api/me/dexa/scans/{id}", delete(delete_my_dexa_scan))
        .route(
            "/api/workspaces/{id}/clients/{client_id}/dexa-scans",
            get(list_client_dexa_scans),
        )
        .route("/api/me/profile", get(get_my_profile).put(update_my_profile))
        .route("/api/workspaces/{id}/dashboard", get(workspace_dashboard))
        .route("/api/workspaces/{id}/reviews", get(workspace_reviews))
        .route("/api/workspaces/{id}/goals", get(workspace_goals))
        .route("/api/notifications", get(list_notifications))
        .route("/api/notifications/read-all", patch(mark_all_notifications_read))
        .route("/api/notifications/{id}/read", patch(mark_notification_read))
        .route("/api/push/public-key", get(push_public_key))
        .route("/api/push/subscribe", post(push_subscribe))
        .route("/api/push/unsubscribe", post(push_unsubscribe))
        .route("/api/workspaces/{id}/coaches", post(invite_workspace_coach))
        .route("/api/assignments", get(list_assignments).post(create_assignment))
        .route("/api/assignments/{id}", patch(update_assignment).delete(delete_assignment))
        .route("/api/sessions/{id}/comments", get(get_session_feedback).post(create_session_comment))
        .route("/api/sessions/{id}/review", patch(review_session))
        .route("/api/sessions/{id}/item-comments", get(list_item_comments).post(create_item_comment))
        .route(
            "/api/session-comments/{id}",
            patch(update_session_comment).delete(delete_session_comment),
        )
        .route("/api/trainers/{id}/slots", post(create_trainer_slot))
        .route(
            "/api/trainers/{id}/slots/{slot_id}",
            delete(cancel_trainer_slot).patch(update_trainer_slot),
        )
        .route("/api/trainers/{id}/calendar", get(get_trainer_calendar))
        .route(
            "/api/trainers/{id}/availability",
            get(list_trainer_availability).post(create_trainer_availability),
        )
        .route(
            "/api/trainers/{id}/availability/sync",
            post(sync_trainer_availability),
        )
        .route(
            "/api/trainers/{id}/availability/{rule_id}",
            delete(delete_trainer_availability),
        )
        .route(
            "/api/trainers/{id}/time-off",
            get(list_trainer_time_off).post(create_trainer_time_off),
        )
        .route(
            "/api/trainers/{id}/time-off/{time_off_id}",
            delete(delete_trainer_time_off),
        )
        .route(
            "/api/trainers/{id}/recurring-bookings",
            get(list_recurring_bookings).post(create_recurring_booking),
        )
        .route(
            "/api/trainers/{id}/recurring-bookings/{recurring_id}",
            delete(delete_recurring_booking),
        )
        .route(
            "/api/trainers/{id}/recurring-series",
            get(list_recurring_series).post(create_recurring_series),
        )
        .route(
            "/api/trainers/{id}/recurring-series/{series_id}",
            patch(update_recurring_series).delete(delete_recurring_series),
        )
        .route("/api/trainers/{id}/schedule/generate", post(generate_schedule))
        .route("/api/me/sessions", get(my_sessions))
        .route("/api/me/booking-policy", get(get_my_booking_policy).patch(update_my_booking_policy))
        .route("/api/trainers/{id}/booking-policy", get(get_trainer_booking_policy))
        .route("/api/slots/{id}/bookings", post(create_slot_booking))
        .route("/api/bookings/{id}", patch(update_booking))
        .route("/api/trainers/{id}/clients", get(list_trainer_clients))
        .route("/api/clients/{id}/trainers", get(list_client_trainers))
        .route("/api/trainers/{id}/plans", get(list_trainer_plans).post(create_trainer_plan))
        .route("/api/trainer-plans/{plan_id}", patch(update_trainer_plan))
        .route("/api/me/payment-settings", get(get_payment_settings).put(update_payment_settings))
        .route("/api/me/billing", get(my_billing))
        .route("/api/me/trainer-billing", get(trainer_billing))
        .route("/api/me/tax-settings", get(get_tax_settings).put(update_tax_settings))
        .route("/api/trainer/invoices/apply-tax", post(apply_tax_to_open_invoices))
        .route("/api/trainer/credit/apply", post(apply_credit_endpoint))
        .route("/api/me/invoices", get(my_invoices_list))
        .route("/api/trainer/invoices", get(trainer_invoices_list))
        .route("/api/invoices/{id}", get(invoice_detail))
        .route("/api/invoices/{id}/html", get(invoice_html))
        .route("/api/subscriptions", get(list_subscriptions).post(create_subscription))
        .route("/api/subscriptions/{id}", patch(update_subscription))
        .route("/api/subscriptions/{id}/checkout", post(create_subscription_checkout))
        .route("/api/subscriptions/{id}/portal", post(create_subscription_portal))
        .route("/api/subscriptions/{id}/confirm", post(confirm_subscription_checkout))
        .route("/api/subscriptions/{id}/manual-payment", post(record_manual_payment))
        .route("/api/manual-invoices", post(create_manual_invoice))
        .route("/api/manual-payments", post(record_tracked_manual_payment))
        .route("/api/sessions/{id}/blocks", post(create_block))
        .route("/api/templates", get(list_templates).post(create_template))
        .route("/api/templates/{id}", patch(update_template).delete(delete_template))
        .route("/api/programs", get(list_programs).post(create_program))
        .route(
            "/api/programs/{id}",
            get(get_program).patch(update_program).delete(delete_program),
        )
        .route("/api/programs/{id}/assign", post(assign_program))
        .route(
            "/api/templates/{id}/progression",
            get(template_progression_suggestions),
        )
        .route("/api/intake/forms", get(list_intake_forms).post(create_intake_form))
        .route(
            "/api/intake/forms/{id}",
            get(get_intake_form).patch(update_intake_form).delete(delete_intake_form),
        )
        .route("/api/intake/forms/{id}/assign", post(assign_intake_form))
        .route("/api/intake/assignments", get(list_intake_assignments))
        .route("/api/intake/assignments/{id}", get(get_intake_assignment))
        .route("/api/intake/assignments/{id}/submit", post(submit_intake_assignment))
        .route("/api/intake/assignments/{id}/review", patch(review_intake_assignment))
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

    let app = app
        .layer(middleware::from_fn(frontend_cache_headers))
        .layer(middleware::from_fn(log_requests))
        .layer(middleware::from_fn(block_scanner_probes));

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

/// Prevents stale SPA shells and missing hashed assets from breaking startup:
/// missing `/assets/*` returns 404 (not index.html), hashed assets are immutable,
/// and the shell/service worker are revalidated.
async fn frontend_cache_headers(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let mut response = next.run(req).await;
    let is_hashed_asset = path.starts_with("/assets/") || path.starts_with("/workbox-");
    if path.starts_with("/exercise-images/") {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=604800"),
        );
    }
    if is_hashed_asset {
        let is_html = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/html"));
        if is_html {
            return (
                StatusCode::NOT_FOUND,
                [(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"))],
                "Not Found",
            )
                .into_response();
        }
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    } else if matches!(path.as_str(), "/" | "/index.html" | "/sw.js" | "/registerSW.js")
        || path.ends_with(".webmanifest")
    {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    response
}

fn sanitize_log_value(raw: &str, max_len: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_len));
    for ch in raw.chars() {
        if out.len() >= max_len {
            out.push('…');
            break;
        }
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' | '\t' => out.push(' '),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Real client IP: proxy headers first (Tailscale/Cloudflare/reverse proxies), then peer socket.
fn request_client_ip(headers: &HeaderMap, peer: Option<std::net::SocketAddr>) -> String {
    for name in [
        header::HeaderName::from_static("x-forwarded-for"),
        header::HeaderName::from_static("cf-connecting-ip"),
        header::HeaderName::from_static("x-real-ip"),
        header::HeaderName::from_static("fly-client-ip"),
    ] {
        if let Some(v) = headers.get(&name).and_then(|v| v.to_str().ok()) {
            let first = v.split(',').next().unwrap_or("").trim();
            if !first.is_empty() {
                return sanitize_log_value(first, 64);
            }
        }
    }
    match peer {
        Some(addr) => addr.ip().to_string(),
        None => "-".to_string(),
    }
}

fn is_scanner_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("/api/")
        && !lower.starts_with("/api/.env")
        && !lower.starts_with("/api/graphql")
        && !lower.starts_with("/api/gql")
    {
        // API routes are guarded by the router; only block obvious non-API probes here.
        return false;
    }
    if lower.contains("%e2%80%a8")
        || lower.contains("%e2%80%a9")
        || lower.contains("nemesiis")
        || lower.contains("/ssssss")
        || lower.contains("../")
        || lower.contains("..%2f")
        || lower.contains("etc/passwd")
        || lower.contains("etc/shadow")
        || lower.contains("root/.aws")
        || lower.contains("~/.aws")
        || lower.contains("~/.ssh")
        || lower.contains("/proc/self")
        || lower.contains("rest_route=")
        || lower.contains("file_name=")
        || lower.contains("cmd=cat")
        || lower.contains("module=logging")
    {
        return true;
    }
    if lower.contains(".php")
        || lower.contains("/vendor/phpunit")
        || lower.contains("/phpunit")
        || lower.contains("/eval-stdin")
        || lower.contains("/.env")
        || lower.starts_with("/.env")
        || lower.contains("/wp-")
        || lower.starts_with("/wp-")
        || lower.contains("xmlrpc")
        || lower.contains("/actuator")
        || lower.contains("/_profiler")
        || lower.contains("/___proxy_subdomain")
        || lower.contains("/v2/_catalog")
        || lower.contains("/ecp/")
        || lower.contains("/login.action")
        || lower.contains("/server-status")
        || lower.contains("/console")
        || lower.contains("/phpinfo")
        || lower.contains("/php_info")
        || lower.contains("/config.json")
        || lower.contains("/config.yml")
        || lower.contains("/config.yaml")
        || lower.contains("/config.xml")
        || lower.contains("/config.js")
        || lower.contains("/secrets.json")
        || lower.contains("/credentials.json")
        || lower.contains("/.npmrc")
        || lower.contains("/.pypirc")
        || lower.contains("/.dockercfg")
        || lower.contains("/.bash_history")
        || lower.contains("/.zsh_history")
        || lower.contains("/id_rsa")
        || lower.contains("/id_ed25519")
        || lower.contains("/terraform.tfstate")
        || lower.contains(".tfstate")
        || lower.contains("/key.json")
        || lower.contains("/service-account.json")
        || lower.contains("/openapi.json")
        || lower.contains("/backup.")
        || lower.contains("/dump.sql")
        || lower.contains("/database.sql")
        || lower.contains("/mysqldump.sql")
        || lower.contains("/db.sql")
        || lower.contains("/.git")
        || lower.contains("/.svn")
        || lower.contains("/.hg")
        || lower.contains("/.bzr")
        || lower.contains("/.docker")
        || lower.contains("/.aws")
        || lower.contains("/.ssh")
        || lower.contains("/.vscode")
        || lower.contains("/.github")
        || lower.contains("/.netrc")
        || lower.contains("/.pgpass")
        || lower.contains("/.htpasswd")
        || lower.contains("/.s3cfg")
        || lower.contains("/.my.cnf")
        || lower.contains("/.msmtprc")
        || lower.contains("/.ds_store")
        || lower.contains("/trace.axd")
        || lower.contains("/telescope/")
        || lower.contains("/debug/default")
        || lower.contains("/@vite/")
        || lower.contains("/@fs/")
        || lower.contains("/auth/realms/")
        || lower.contains("/_ignition")
        || lower.contains("/cgi-bin/")
        || lower.contains("/_next/static/")
        || lower.contains("/owa/")
        || lower.contains("/autodiscover")
        || lower == "/graphql"
        || lower.starts_with("/graphql/")
        || lower.starts_with("/api/graphql")
        || lower.starts_with("/api/gql")
    {
        return true;
    }
    // Block generic repo/config probe filenames.
    let blocked_segments = [
        ".env", ".git", ".svn", ".hg", ".bzr", ".docker", ".aws", ".ssh", ".vscode",
        ".github", ".netrc", ".pgpass", ".htpasswd", ".s3cfg", ".my.cnf", ".msmtprc",
        "wp-admin", "wp-content", "wp-includes", "actuator",
    ];
    for seg in lower.split('/').filter(|s| !s.is_empty()) {
        if blocked_segments.iter().any(|b| seg == *b || seg.starts_with(&format!("{b}."))) {
            return true;
        }
    }
    false
}

fn is_scanner_user_agent(ua: &str) -> bool {
    let lower = ua.to_ascii_lowercase();
    [
        "nemesiis", "cms-checker", "recordedfuture", "chatgpt-user", "gptbot",
        "claudebot", "anthropic-ai", "ccbot", "bytespider", "perplexitybot",
        "dataforseo", "ahrefsbot", "semrushbot", "mj12bot", "dotbot",
        "leakix", "l9scan", "forestengine", "oai-searchbot", "go-http-client",
        "censys", "shodan", "internetmeasurement", "netsystemsresearch", "zgrab",
        "masscan", "nmap", "nikto", "sqlmap", "nuclei", "dirbuster", "gobuster",
        "feroxbuster", "wpscan", "bitdiscovery", "qualys", "nessus", "binaryedge",
        "criminalip", "cyble", "shadowserver", "securityresearch", "paloalto",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

async fn block_scanner_probes(req: Request, next: Next) -> Response {
    let path = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str().to_string())
        .unwrap_or_default();
    let ua = req
        .headers()
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if is_scanner_path(&path) || is_scanner_user_agent(ua) {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    next.run(req).await
}

async fn log_requests(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let version = req.version();
    let headers = req.headers().clone();
    let peer = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0);
    let client_ip = request_client_ip(&headers, peer);
    let peer_str = peer
        .map(|a| a.to_string())
        .unwrap_or_else(|| "-".to_string());
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|v| sanitize_log_value(v, 300))
        .unwrap_or_else(|| "-".to_string());
    let referer = headers
        .get(header::REFERER)
        .and_then(|v| v.to_str().ok())
        .map(|v| sanitize_log_value(v, 300))
        .unwrap_or_else(|| "-".to_string());
    let forwarded_proto = headers
        .get(header::HeaderName::from_static("x-forwarded-proto"))
        .and_then(|v| v.to_str().ok())
        .map(|v| sanitize_log_value(v, 16))
        .unwrap_or_else(|| "-".to_string());

    let start = Instant::now();
    let response = next.run(req).await;
    let ms = start.elapsed().as_secs_f64() * 1000.0;

    let status = response.status();
    let bytes = response
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .map(|n| n.to_string())
        .unwrap_or_else(|| "-".to_string());
    let ts = chrono::Local::now().format("%d/%b/%Y:%H:%M:%S %z");
    let version_str = match version {
        axum::http::Version::HTTP_09 => "HTTP/0.9",
        axum::http::Version::HTTP_10 => "HTTP/1.0",
        axum::http::Version::HTTP_11 => "HTTP/1.1",
        axum::http::Version::HTTP_2 => "HTTP/2.0",
        axum::http::Version::HTTP_3 => "HTTP/3.0",
        _ => "HTTP/1.1",
    };
    // Classic Apache Combined Log Format:
    // %h %l %u %t "%r" %>s %b "%{Referer}i" "%{User-Agent}i"
    println!(
        "{} - - [{}] \"{} {} {}\" {} {} \"{}\" \"{}\"",
        client_ip,
        ts,
        method,
        sanitize_log_value(&uri.to_string(), 2048),
        version_str,
        status.as_u16(),
        bytes,
        referer,
        ua
    );
    let _ = (peer_str, forwarded_proto, ms);
    response
}

#[cfg(test)]
mod scanner_probe_tests {
    use super::{is_scanner_path, is_scanner_user_agent};

    #[test]
    fn blocks_scanner_paths_and_query_probes() {
        assert!(is_scanner_path("/.env"));
        assert!(is_scanner_path("/vendor/phpunit/phpunit/src/Util/PHP/eval-stdin.php.bak"));
        assert!(is_scanner_path(
            "/pms?module=logging&file_name=../../../../../../~/.aws/credentials&number_of_lines=10000"
        ));
        assert!(is_scanner_path("/admin/config?cmd=cat+/root/.aws/credentials"));
        assert!(is_scanner_path("/?rest_route=/wp/v2/users/"));
        assert!(is_scanner_path("/terraform.tfstate"));
        assert!(is_scanner_path("/api/.env"));
    }

    #[test]
    fn allows_normal_paths_and_api_routes() {
        assert!(!is_scanner_path("/"));
        assert!(!is_scanner_path("/api/health"));
        assert!(!is_scanner_path("/api/sessions?user_id=3"));
        assert!(!is_scanner_path("/assets/index-BgiDMWwu.js"));
        assert!(!is_scanner_path("/favicon.svg"));
    }

    #[test]
    fn blocks_scanner_user_agents() {
        assert!(is_scanner_user_agent("Mozilla/5.0 (l9scan/2.0; +https://leakix.net)"));
        assert!(is_scanner_user_agent("Mozilla/5.0 (compatible; ForestEngine/1.0)"));
        assert!(is_scanner_user_agent("Go-http-client/2.0"));
        assert!(!is_scanner_user_agent("Mozilla/5.0 (X11; Linux x86_64; rv:154.0) Gecko/20100101 Firefox/154.0"));
    }
}
