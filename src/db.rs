use rusqlite::{Connection, OptionalExtension};

pub fn init_db(path: &str) -> rusqlite::Result<Connection> {
    let mut conn = Connection::open(path)?;

    // Enforce FOREIGN KEY constraints (off by default in SQLite).
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS users (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            name        TEXT NOT NULL,
            email       TEXT NOT NULL UNIQUE,
            phone       TEXT,
            role        TEXT NOT NULL CHECK(role IN ('client', 'trainer')),
            created_at  TEXT NOT NULL DEFAULT (datetime('now')),
            password_hash TEXT,
            is_admin    INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS trainer_clients (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            trainer_id  INTEGER NOT NULL,
            client_id   INTEGER NOT NULL,
            status      TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('pending', 'active', 'ended')),
            calendar_shared INTEGER NOT NULL DEFAULT 0,
            created_at  TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE(trainer_id, client_id),
            CHECK(trainer_id != client_id),
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE,
            FOREIGN KEY (client_id) REFERENCES users(id) ON DELETE CASCADE
        );
        ",
    )?;

    migrate_users_phone(&conn)?;

    migrate_auth(&conn)?;
    migrate_invites(&conn)?;
    migrate_user_settings(&conn)?;

    migrate_trainer_clients_calendar_shared(&conn)?;

    migrate_sessions(&mut conn)?;

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS trainer_plans (
            id                INTEGER PRIMARY KEY AUTOINCREMENT,
            trainer_id        INTEGER NOT NULL,
            name              TEXT NOT NULL,
            sessions_per_week INTEGER NOT NULL CHECK(sessions_per_week > 0),
            price_cents       INTEGER NOT NULL CHECK(price_cents >= 0),
            billing_interval  TEXT NOT NULL DEFAULT 'monthly' CHECK(billing_interval IN ('weekly', 'monthly')),
            active            INTEGER NOT NULL DEFAULT 1,
            created_at        TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS subscriptions (
            id                INTEGER PRIMARY KEY AUTOINCREMENT,
            plan_id           INTEGER NOT NULL,
            trainer_id        INTEGER NOT NULL,
            client_id         INTEGER NOT NULL,
            sessions_per_week INTEGER NOT NULL CHECK(sessions_per_week > 0),
            base_price_cents  INTEGER NOT NULL CHECK(base_price_cents >= 0),
            discount_percent  REAL NOT NULL DEFAULT 0 CHECK(discount_percent >= 0 AND discount_percent <= 100),
            discount_cents    INTEGER NOT NULL DEFAULT 0 CHECK(discount_cents >= 0),
            final_price_cents INTEGER NOT NULL CHECK(final_price_cents >= 0),
            billing_interval  TEXT NOT NULL CHECK(billing_interval IN ('weekly', 'monthly')),
            status            TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active', 'paused', 'canceled')),
            started_at        TEXT NOT NULL DEFAULT (datetime('now')),
            ends_at           TEXT,
            CHECK(trainer_id != client_id),
            FOREIGN KEY (plan_id) REFERENCES trainer_plans(id) ON DELETE RESTRICT,
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE,
            FOREIGN KEY (client_id) REFERENCES users(id) ON DELETE CASCADE
        );
        ",
    )?;

    migrate_sessions_subscription_id(&conn)?;
    migrate_sessions_post_survey(&conn)?;

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS blocks (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id      INTEGER NOT NULL,
            exercise_name   TEXT NOT NULL,
            block_type      TEXT NOT NULL CHECK(block_type IN ('strength', 'conditioning')),
            notes           TEXT,
            sort_order      INTEGER NOT NULL DEFAULT 0,
            FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS sets (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            block_id        INTEGER NOT NULL,
            set_number      INTEGER NOT NULL,
            weight          REAL,
            reps            INTEGER,
            duration_sec    INTEGER,
            distance_m      REAL,
            calories        INTEGER,
            completed       INTEGER NOT NULL DEFAULT 0,
            FOREIGN KEY (block_id) REFERENCES blocks(id) ON DELETE CASCADE
        );
        ",
    )?;

    migrate_blocks_archive(&conn)?;
    migrate_blocks_superset(&conn)?;
    migrate_sets_type(&conn)?;
    migrate_sets_video(&conn)?;

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS trainer_slots (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            trainer_id  INTEGER NOT NULL,
            starts_at   TEXT NOT NULL,
            ends_at     TEXT NOT NULL,
            capacity    INTEGER NOT NULL DEFAULT 1 CHECK(capacity > 0),
            status      TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open', 'canceled')),
            created_at  TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS recurring_bookings (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            trainer_id      INTEGER NOT NULL,
            client_id       INTEGER NOT NULL,
            subscription_id INTEGER,
            day_of_week     INTEGER NOT NULL CHECK(day_of_week >= 0 AND day_of_week <= 6), -- 0=Mon..6=Sun
            start_time      TEXT NOT NULL, -- 'HH:MM'
            duration_min    INTEGER NOT NULL CHECK(duration_min > 0),
            active          INTEGER NOT NULL DEFAULT 1,
            created_at      TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE,
            FOREIGN KEY (client_id) REFERENCES users(id) ON DELETE CASCADE,
            FOREIGN KEY (subscription_id) REFERENCES subscriptions(id) ON DELETE SET NULL
        );

        CREATE TABLE IF NOT EXISTS slot_bookings (
            id                         INTEGER PRIMARY KEY AUTOINCREMENT,
            slot_id                    INTEGER NOT NULL,
            client_id                  INTEGER NOT NULL,
            subscription_id            INTEGER,
            status                     TEXT NOT NULL DEFAULT 'pending_approval' CHECK(status IN ('pending_approval', 'confirmed', 'canceled', 'declined')),
            reschedule_from_booking_id INTEGER,
            created_at                 TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (slot_id) REFERENCES trainer_slots(id) ON DELETE CASCADE,
            FOREIGN KEY (client_id) REFERENCES users(id) ON DELETE CASCADE,
            FOREIGN KEY (subscription_id) REFERENCES subscriptions(id) ON DELETE SET NULL,
            FOREIGN KEY (reschedule_from_booking_id) REFERENCES slot_bookings(id) ON DELETE SET NULL
        );

        CREATE INDEX IF NOT EXISTS idx_trainer_slots_trainer_start ON trainer_slots (trainer_id, starts_at);
        CREATE INDEX IF NOT EXISTS idx_slot_bookings_slot ON slot_bookings (slot_id);
        ",
    )?;


    // Iteration 2: exercise library + session dates/units + block/set extras.
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS exercises (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            name         TEXT NOT NULL UNIQUE COLLATE NOCASE,
            muscle_group TEXT NOT NULL,
            equipment    TEXT,
            is_custom    INTEGER NOT NULL DEFAULT 0,
            created_at   TEXT NOT NULL DEFAULT (datetime('now'))
        );

        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Back Squat', 'legs', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Front Squat', 'legs', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Goblet Squat', 'legs', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Leg Press', 'legs', 'machine', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Romanian Deadlift', 'legs', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Deadlift', 'back', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Walking Lunge', 'legs', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Bulgarian Split Squat', 'legs', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Leg Extension', 'legs', 'machine', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Leg Curl', 'legs', 'machine', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Hip Thrust', 'legs', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Standing Calf Raise', 'legs', 'machine', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Bench Press', 'chest', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Incline Bench Press', 'chest', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Dumbbell Bench Press', 'chest', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Incline Dumbbell Press', 'chest', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Cable Fly', 'chest', 'cable', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Push-Up', 'chest', 'bodyweight', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Chest Dip', 'chest', 'bodyweight', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Barbell Row', 'back', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Dumbbell Row', 'back', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Pull-Up', 'back', 'bodyweight', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Chin-Up', 'back', 'bodyweight', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Lat Pulldown', 'back', 'cable', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Seated Cable Row', 'back', 'cable', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Face Pull', 'back', 'cable', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Overhead Press', 'shoulders', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Seated Dumbbell Shoulder Press', 'shoulders', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Lateral Raise', 'shoulders', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Rear Delt Fly', 'shoulders', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Arnold Press', 'shoulders', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Barbell Curl', 'biceps', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Dumbbell Curl', 'biceps', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Hammer Curl', 'biceps', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Preacher Curl', 'biceps', 'machine', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Triceps Pushdown', 'triceps', 'cable', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Skull Crusher', 'triceps', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Overhead Triceps Extension', 'triceps', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Close-Grip Bench Press', 'triceps', 'barbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Plank', 'core', 'bodyweight', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Hanging Leg Raise', 'core', 'bodyweight', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Cable Crunch', 'core', 'cable', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Ab Wheel Rollout', 'core', 'bodyweight', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Treadmill Run', 'conditioning', 'machine', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Stationary Bike', 'conditioning', 'machine', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Rowing Machine', 'conditioning', 'machine', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Jump Rope', 'conditioning', 'bodyweight', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Assault Bike', 'conditioning', 'machine', 0);
        ",
    )?;

    migrate_iteration2_columns(&conn)?;

    seed(&mut conn)?;

    // Link blocks (including freshly seeded ones) to library exercises by name.
    link_blocks_to_exercises(&conn)?;

    // Pre-session flow: readiness + goal on sessions, workout templates.
    migrate_templates(&mut conn)?;

    // Weekly template assignments (0=Mon..6=Sun).
    migrate_template_schedule(&conn)?;
    migrate_coaching(&conn)?;

    Ok(conn)
}

/// Trainer-centric online programming & review: template archiving, client
/// workout assignments, session feedback comments, and review tracking.
fn migrate_coaching(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "workout_templates", "archived_at")? {
        conn.execute_batch("ALTER TABLE workout_templates ADD COLUMN archived_at TEXT;")?;
    }
    if !has_column(conn, "sessions", "reviewed_at")? {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN reviewed_at TEXT;")?;
    }
    if !has_column(conn, "sessions", "reviewed_by")? {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN reviewed_by INTEGER;")?;
    }
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS workout_assignments (
            id             INTEGER PRIMARY KEY AUTOINCREMENT,
            trainer_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            client_id      INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            template_id    INTEGER NOT NULL REFERENCES workout_templates(id) ON DELETE CASCADE,
            scheduled_date TEXT,
            day_of_week    INTEGER CHECK(day_of_week IS NULL OR (day_of_week >= 0 AND day_of_week <= 6)),
            start_date     TEXT,
            end_date       TEXT,
            notes          TEXT,
            created_at     TEXT NOT NULL DEFAULT (datetime('now')),
            archived_at    TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_workout_assignments_client ON workout_assignments (client_id, archived_at);
        CREATE INDEX IF NOT EXISTS idx_workout_assignments_trainer ON workout_assignments (trainer_id, archived_at);

        CREATE TABLE IF NOT EXISTS session_comments (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            author_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            body       TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_session_comments_session ON session_comments (session_id, id);
        ",
    )?;
    if !has_column(conn, "workout_assignments", "completed_session_id")? {
        conn.execute_batch("ALTER TABLE workout_assignments ADD COLUMN completed_session_id INTEGER;")?;
    }
    if !has_column(conn, "workout_assignments", "completed_at")? {
        conn.execute_batch("ALTER TABLE workout_assignments ADD COLUMN completed_at TEXT;")?;
    }
    Ok(())
}

/// Readiness/goal columns, template tables, and built-in starter templates.
/// Idempotent: safe on fresh and existing databases.
fn migrate_templates(conn: &mut Connection) -> rusqlite::Result<()> {
    for column in [
        "readiness_sleep",
        "readiness_energy",
        "readiness_stress",
        "readiness_mood",
    ] {
        if !has_column(conn, "sessions", column)? {
            conn.execute_batch(&format!(
                "ALTER TABLE sessions ADD COLUMN {column} INTEGER;"
            ))?;
        }
    }
    if !has_column(conn, "sessions", "goal")? {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN goal TEXT;")?;
    }

    // Soft-archive: NULL = active, timestamp = archived.
    if !has_column(conn, "sessions", "archived_at")? {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN archived_at TEXT;")?;
    }

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS workout_templates (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id     INTEGER REFERENCES users(id),
            name        TEXT NOT NULL,
            goal        TEXT NOT NULL DEFAULT 'custom',
            is_builtin  INTEGER NOT NULL DEFAULT 0,
            created_at  TEXT NOT NULL DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS template_blocks (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            template_id   INTEGER NOT NULL REFERENCES workout_templates(id) ON DELETE CASCADE,
            exercise_id   INTEGER REFERENCES exercises(id),
            exercise_name TEXT NOT NULL,
            muscle_group  TEXT,
            block_type    TEXT NOT NULL DEFAULT 'strength',
            default_sets  INTEGER NOT NULL DEFAULT 3,
            sort_order    INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_template_blocks_template ON template_blocks (template_id, sort_order);
        ",
    )?;

    // A few template exercises that were not in the original library.
    conn.execute_batch(
        "
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Dumbbell Fly', 'chest', 'dumbbell', 0);
        INSERT OR IGNORE INTO exercises (name, muscle_group, equipment, is_custom) VALUES ('Kettlebell Swing', 'conditioning', 'kettlebell', 0);
        ",
    )?;

    seed_builtin_templates(conn)
}

type BuiltinTemplate = (&'static str, &'static str, &'static [(&'static str, i64)]);

const BUILTIN_TEMPLATES: [BuiltinTemplate; 8] = [
    (
        "Full Body A",
        "full_body",
        &[
            ("Back Squat", 3),
            ("Bench Press", 3),
            ("Barbell Row", 3),
            ("Overhead Press", 3),
            ("Plank", 3),
        ],
    ),
    (
        "Push Day",
        "specific_day",
        &[
            ("Bench Press", 4),
            ("Incline Dumbbell Press", 3),
            ("Overhead Press", 3),
            ("Lateral Raise", 3),
            ("Triceps Pushdown", 3),
        ],
    ),
    (
        "Pull Day",
        "specific_day",
        &[
            ("Deadlift", 3),
            ("Pull-Up", 3),
            ("Barbell Row", 3),
            ("Face Pull", 3),
            ("Barbell Curl", 3),
        ],
    ),
    (
        "Leg Day",
        "specific_day",
        &[
            ("Back Squat", 4),
            ("Romanian Deadlift", 3),
            ("Leg Press", 3),
            ("Leg Curl", 3),
            ("Standing Calf Raise", 4),
        ],
    ),
    (
        "Chest Day (Bro Split)",
        "specific_day",
        &[
            ("Bench Press", 4),
            ("Incline Dumbbell Press", 3),
            ("Cable Fly", 3),
            ("Dumbbell Fly", 3),
            ("Chest Dip", 3),
        ],
    ),
    (
        "Back Day (Bro Split)",
        "specific_day",
        &[
            ("Pull-Up", 4),
            ("Barbell Row", 4),
            ("Lat Pulldown", 3),
            ("Seated Cable Row", 3),
            ("Face Pull", 3),
        ],
    ),
    (
        "Arms & Shoulders",
        "specific_day",
        &[
            ("Overhead Press", 4),
            ("Lateral Raise", 3),
            ("Barbell Curl", 3),
            ("Hammer Curl", 3),
            ("Triceps Pushdown", 3),
            ("Skull Crusher", 3),
        ],
    ),
    (
        "Cardio & Conditioning",
        "cardio",
        &[
            ("Treadmill Run", 1),
            ("Rowing Machine", 3),
            ("Kettlebell Swing", 4),
            ("Assault Bike", 3),
        ],
    ),
];

/// Inserts any built-in template whose name is missing (is_builtin = 1).
fn seed_builtin_templates(conn: &mut Connection) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    for (name, goal, blocks) in BUILTIN_TEMPLATES.iter() {
        let exists: bool = tx
            .query_row(
                "SELECT 1 FROM workout_templates WHERE is_builtin = 1 AND name = ?1",
                [name],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if exists {
            continue;
        }
        tx.execute(
            "INSERT INTO workout_templates (user_id, name, goal, is_builtin) VALUES (NULL, ?1, ?2, 1)",
            (name, goal),
        )?;
        let template_id = tx.last_insert_rowid();
        for (index, (exercise_name, default_sets)) in blocks.iter().enumerate() {
            let lib: Option<(i64, String)> = tx
                .query_row(
                    "SELECT id, muscle_group FROM exercises WHERE name = ?1 COLLATE NOCASE",
                    [exercise_name],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let (exercise_id, muscle_group) = match lib {
                Some((id, muscle)) => (Some(id), Some(muscle)),
                None => (None, None),
            };
            let block_type = if muscle_group.as_deref() == Some("conditioning") {
                "conditioning"
            } else {
                "strength"
            };
            tx.execute(
                "INSERT INTO template_blocks (template_id, exercise_id, exercise_name, muscle_group, block_type, default_sets, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                (
                    template_id,
                    exercise_id,
                    exercise_name,
                    &muscle_group,
                    block_type,
                    default_sets,
                    (index + 1) as i64,
                ),
            )?;
        }
    }
    tx.commit()
}


/// True if 'table' has a column named 'column'.
fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    Ok(conn
        .query_row(
            &format!("SELECT 1 FROM pragma_table_info('{table}') WHERE name = ?1"),
            [column],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Iteration 2 columns. Each step is idempotent (only adds a column if missing),
/// so it is safe on fresh and existing databases alike.
///
/// - sessions.session_date: added, then existing rows are backfilled from the
///   date part of created_at.
/// - sessions.weight_unit: 'lb' (default) or 'kg'.
/// - blocks.exercise_id / blocks.muscle_group: linked to the exercise library
///   by case-insensitive name where possible.
/// - sets.notes: optional per-set note.
fn migrate_iteration2_columns(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "sessions", "session_date")? {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN session_date TEXT;")?;
    }
    conn.execute_batch(
        "UPDATE sessions SET session_date = substr(created_at, 1, 10) WHERE session_date IS NULL OR session_date = '';",
    )?;

    if !has_column(conn, "sessions", "weight_unit")? {
        conn.execute_batch(
            "ALTER TABLE sessions ADD COLUMN weight_unit TEXT NOT NULL DEFAULT 'lb' CHECK(weight_unit IN ('lb', 'kg'));",
        )?;
    }

    if !has_column(conn, "blocks", "exercise_id")? {
        conn.execute_batch(
            "ALTER TABLE blocks ADD COLUMN exercise_id INTEGER REFERENCES exercises(id);",
        )?;
    }
    if !has_column(conn, "blocks", "muscle_group")? {
        conn.execute_batch("ALTER TABLE blocks ADD COLUMN muscle_group TEXT;")?;
    }

    if !has_column(conn, "sets", "notes")? {
        conn.execute_batch("ALTER TABLE sets ADD COLUMN notes TEXT;")?;
    }

    // Per-exercise weight unit ('lb' default, or 'kg').
    if !has_column(conn, "blocks", "weight_unit")? {
        conn.execute_batch("ALTER TABLE blocks ADD COLUMN weight_unit TEXT NOT NULL DEFAULT 'lb';")?;
    }

    Ok(())
}

/// Auth: users.password_hash (nullable) + auth_sessions (hashed login tokens).
/// Idempotent: safe on fresh and existing databases.
fn migrate_auth(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "users", "password_hash")? {
        conn.execute_batch("ALTER TABLE users ADD COLUMN password_hash TEXT;")?;
    }
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS auth_sessions (
            token_hash TEXT PRIMARY KEY,
            user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            expires_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_auth_sessions_user ON auth_sessions(user_id);
        ",
    )?;
    Ok(())
}

/// Adds the optional 'phone' column to an existing 'users' table that predates it.
/// Idempotent: does nothing when the column already exists.
fn migrate_users_phone(conn: &Connection) -> rusqlite::Result<()> {
    let has_phone: bool = conn
        .query_row(
            "SELECT 1 FROM pragma_table_info('users') WHERE name = 'phone'",
            [],
            |_| Ok(()),
        )
        .optional()?
        .is_some();

    if !has_phone {
        conn.execute_batch("ALTER TABLE users ADD COLUMN phone TEXT;")?;
    }

    Ok(())
}

const CREATE_SESSIONS_SQL: &str = "
    CREATE TABLE IF NOT EXISTS sessions (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        user_id     INTEGER NOT NULL,
        created_by  INTEGER,
        title       TEXT NOT NULL,
        notes       TEXT,
        created_at  TEXT NOT NULL DEFAULT (datetime('now')),
        subscription_id INTEGER REFERENCES subscriptions(id) ON DELETE SET NULL,
        archived_at TEXT,
        FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
        FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL
    );
";

/// Makes sure 'sessions' exists with 'user_id' / 'created_by'.
///
/// - Fresh database: creates the new 'sessions' table.
/// - Legacy database (a 'sessions' table without 'user_id', from before users
///   existed): rebuilds the table with the new columns, keeping every existing
///   row and id. Legacy rows are assigned to the default solo client.
fn migrate_sessions(conn: &mut Connection) -> rusqlite::Result<()> {
    let table_exists: bool = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sessions'",
            [],
            |_| Ok(()),
        )
        .optional()?
        .is_some();

    if !table_exists {
        conn.execute_batch(CREATE_SESSIONS_SQL)?;
        return Ok(());
    }

    let has_user_id: bool = conn
        .query_row(
            "SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'user_id'",
            [],
            |_| Ok(()),
        )
        .optional()?
        .is_some();

    if has_user_id {
        return Ok(());
    }

    // Legacy schema: rebuild. Foreign keys must be toggled outside a transaction.
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = (|| -> rusqlite::Result<()> {
        let tx = conn.transaction()?;

        tx.execute_batch(
            "
            CREATE TABLE sessions_new (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id     INTEGER NOT NULL,
                created_by  INTEGER,
                title       TEXT NOT NULL,
                notes       TEXT,
                created_at  TEXT NOT NULL DEFAULT (datetime('now')),
                subscription_id INTEGER REFERENCES subscriptions(id) ON DELETE SET NULL,
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
                FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL
            );
            ",
        )?;

        let owner_id = ensure_default_client(&tx)?;

        tx.execute(
            "INSERT INTO sessions_new (id, user_id, created_by, title, notes, created_at)
             SELECT id, ?1, ?1, title, notes, created_at FROM sessions",
            [owner_id],
        )?;

        tx.execute_batch(
            "
            DROP TABLE sessions;
            ALTER TABLE sessions_new RENAME TO sessions;
            ",
        )?;

        tx.commit()
    })();
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    result
}

/// Adds 'calendar_shared' to an existing 'trainer_clients' table that predates it.
/// Idempotent: does nothing when the column already exists.
fn migrate_trainer_clients_calendar_shared(conn: &Connection) -> rusqlite::Result<()> {
    let has_column: bool = conn
        .query_row(
            "SELECT 1 FROM pragma_table_info('trainer_clients') WHERE name = 'calendar_shared'",
            [],
            |_| Ok(()),
        )
        .optional()?
        .is_some();

    if !has_column {
        conn.execute_batch(
            "ALTER TABLE trainer_clients ADD COLUMN calendar_shared INTEGER NOT NULL DEFAULT 0;",
        )?;
    }

    Ok(())
}

/// Adds the optional 'subscription_id' column to an existing 'sessions' table
/// that predates coaching subscriptions. Idempotent.
fn migrate_sessions_subscription_id(conn: &Connection) -> rusqlite::Result<()> {
    let has_subscription_id: bool = conn
        .query_row(
            "SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'subscription_id'",
            [],
            |_| Ok(()),
        )
        .optional()?
        .is_some();

    if !has_subscription_id {
        conn.execute_batch(
            "ALTER TABLE sessions ADD COLUMN subscription_id INTEGER REFERENCES subscriptions(id) ON DELETE SET NULL;",
        )?;
    }

    Ok(())
}

fn migrate_sessions_post_survey(conn: &Connection) -> rusqlite::Result<()> {
    for (col, def) in [
        ("post_rpe", "INTEGER CHECK(post_rpe BETWEEN 1 AND 10)"),
        ("post_feeling", "INTEGER CHECK(post_feeling BETWEEN 1 AND 5)"),
        ("duration_seconds", "INTEGER CHECK(duration_seconds >= 0)"),
        ("finished_at", "TEXT"),
    ] {
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM pragma_table_info('sessions') WHERE name = ?1",
                [col],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !exists {
            conn.execute_batch(&format!("ALTER TABLE sessions ADD COLUMN {col} {def};"))?;
        }
    }
    Ok(())
}

/// Returns the id of the default solo client, creating it if 'users' is empty.
fn ensure_default_client(conn: &Connection) -> rusqlite::Result<i64> {
    let user_count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))?;

    if user_count == 0 {
        conn.execute(
            "INSERT INTO users (name, email, role) VALUES ('Default Client', 'client@gymnote.local', 'client')",
            [],
        )?;
    }

    conn.query_row("SELECT id FROM users ORDER BY id LIMIT 1", [], |row| {
        row.get(0)
    })
}

fn seed(conn: &mut Connection) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;

    let default_client_id = ensure_default_client(&tx)?;

    let session_count: i64 = tx.query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))?;

    if session_count == 0 {
        tx.execute(
            "INSERT INTO sessions (user_id, created_by, title, notes) VALUES (?1, ?1, 'Full Body A', 'Seeded starter workout')",
            [default_client_id],
        )?;
        let session_id = tx.last_insert_rowid();

        // 3 strength blocks
        let exercises = [
            ("Back Squat", 135.0, 5),
            ("Bench Press", 95.0, 8),
            ("Barbell Row", 95.0, 8),
        ];

        for (index, (name, weight, reps)) in exercises.iter().enumerate() {
            tx.execute(
                "INSERT INTO blocks (session_id, exercise_name, block_type, sort_order) VALUES (?1, ?2, 'strength', ?3)",
                (session_id, name, (index + 1) as i32),
            )?;
            let block_id = tx.last_insert_rowid();

            for set_number in 1..=3 {
                tx.execute(
                    "INSERT INTO sets (block_id, set_number, weight, reps, completed) VALUES (?1, ?2, ?3, ?4, 0)",
                    (block_id, set_number, weight, reps),
                )?;
            }
        }
    }

    tx.commit()
}

/// Links blocks that have no exercise_id yet to a library exercise with the same
/// name (case-insensitive), and fills in muscle_group from that exercise.
/// Idempotent: only touches blocks whose exercise_id / muscle_group is NULL.
fn link_blocks_to_exercises(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        UPDATE blocks
           SET exercise_id = (SELECT e.id FROM exercises e WHERE e.name = blocks.exercise_name COLLATE NOCASE)
         WHERE exercise_id IS NULL
           AND EXISTS (SELECT 1 FROM exercises e WHERE e.name = blocks.exercise_name COLLATE NOCASE);
        UPDATE blocks
           SET muscle_group = (SELECT e.muscle_group FROM exercises e WHERE e.id = blocks.exercise_id)
         WHERE muscle_group IS NULL AND exercise_id IS NOT NULL;
        ",
    )?;
    Ok(())
}

/// Invite-only sign-up: users.is_admin + signup_requests (waitlist + invite codes).
/// Idempotent: safe on fresh and existing databases.
fn migrate_invites(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "users", "is_admin")? {
        conn.execute_batch("ALTER TABLE users ADD COLUMN is_admin INTEGER NOT NULL DEFAULT 0;")?;
    }
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS signup_requests (
            id             INTEGER PRIMARY KEY AUTOINCREMENT,
            email          TEXT NOT NULL UNIQUE,
            status         TEXT NOT NULL DEFAULT 'pending', -- pending | approved | rejected | used
            code_hash      TEXT,
            expires_at     TEXT,
            flagged_reason TEXT,
            created_at     TEXT NOT NULL DEFAULT (datetime('now'))
        );
        ",
    )?;
    Ok(())
}

/// Weekday template assignments: at most one template per (user, day_of_week).
/// day_of_week follows 0=Mon..6=Sun (same as recurring_bookings).
fn migrate_template_schedule(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS template_schedule (
            user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            day_of_week INTEGER NOT NULL CHECK(day_of_week >= 0 AND day_of_week <= 6),
            template_id INTEGER NOT NULL REFERENCES workout_templates(id) ON DELETE CASCADE,
            PRIMARY KEY (user_id, day_of_week)
        );
        ",
    )?;
    Ok(())
}

/// User-level UI settings: default_weight_unit, default_rest_sec, warn_minutes.
/// Idempotent: safe on fresh and existing databases.
fn migrate_user_settings(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "users", "default_weight_unit")? {
        conn.execute_batch(
            "ALTER TABLE users ADD COLUMN default_weight_unit TEXT NOT NULL DEFAULT 'lb';",
        )?;
    }
    if !has_column(conn, "users", "default_rest_sec")? {
        conn.execute_batch(
            "ALTER TABLE users ADD COLUMN default_rest_sec INTEGER NOT NULL DEFAULT 90;",
        )?;
    }
    if !has_column(conn, "users", "warn_minutes")? {
        conn.execute_batch(
            "ALTER TABLE users ADD COLUMN warn_minutes INTEGER NOT NULL DEFAULT 75;",
        )?;
    }
    Ok(())
}

/// Soft-archive for exercise blocks: blocks.archived_at (NULL = active, timestamp = archived).
/// Idempotent: safe on fresh and existing databases.
fn migrate_blocks_archive(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "blocks", "archived_at")? {
        conn.execute_batch("ALTER TABLE blocks ADD COLUMN archived_at TEXT;")?;
    }
    Ok(())
}

/// Superset/circuit grouping label on blocks (e.g., "A", "B", or NULL).
fn migrate_blocks_superset(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "blocks", "superset_group")? {
        conn.execute_batch("ALTER TABLE blocks ADD COLUMN superset_group TEXT;")?;
    }
    Ok(())
}

/// Set type tag on sets: 'working' (default), 'warmup', 'drop', 'failure'.
fn migrate_sets_type(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "sets", "set_type")? {
        conn.execute_batch(
            "ALTER TABLE sets ADD COLUMN set_type TEXT NOT NULL DEFAULT 'working';",
        )?;
    }
    Ok(())
}

/// Optional attached video file path on sets.
fn migrate_sets_video(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "sets", "video_path")? {
        conn.execute_batch("ALTER TABLE sets ADD COLUMN video_path TEXT;")?;
    }
    Ok(())
}
