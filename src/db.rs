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
            status                     TEXT NOT NULL DEFAULT 'pending_approval' CHECK(status IN ('pending_approval', 'confirmed', 'canceled', 'declined', 'cancel_requested')),
            reschedule_from_booking_id INTEGER,
            reschedule_scope           TEXT NOT NULL DEFAULT 'this',
            recurring_booking_id       INTEGER REFERENCES recurring_bookings(id) ON DELETE SET NULL,
            cancel_reason              TEXT,
            canceled_by                INTEGER REFERENCES users(id) ON DELETE SET NULL,
            late_cancel                INTEGER NOT NULL DEFAULT 0,
            cancel_scope               TEXT NOT NULL DEFAULT 'this',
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
    migrate_program_builder(&conn)?;
    migrate_programs_v2(&conn)?;
    migrate_session_review_extras(&conn)?;
    migrate_notifications(&conn)?;
    migrate_scheduling_v2(&mut conn)?;
    migrate_trainer_availability(&conn)?;
    migrate_recurring_series(&conn)?;
    migrate_client_profiles(&conn)?;
    migrate_trainer_notes_session(&conn)?;
    migrate_client_goals(&conn)?;
    migrate_client_goals_v2(&mut conn)?;
    migrate_goal_milestones(&conn)?;
    migrate_goal_ranges(&conn)?;
    migrate_session_checkin_extras(&conn)?;
    migrate_block_targets(&conn)?;
    migrate_weekly_checkins(&conn)?;
    migrate_performance_indexes(&conn)?;
    migrate_dexa_scans(&conn)?;
    migrate_client_goals_v3(&mut conn)?;
    migrate_workspaces(&mut conn)?;
    migrate_workspace_member_declined(&mut conn)?;
    migrate_billing_v2(&conn)?;
    migrate_exercises_v2(&conn)?;
    migrate_exercises_context(&conn)?;
    migrate_intake_forms(&conn)?;

    Ok(conn)
}

/// Intake, PAR-Q, waiver and consent forms assigned to clients.
fn migrate_intake_forms(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS intake_forms (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            trainer_id   INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            name         TEXT NOT NULL,
            description  TEXT NOT NULL DEFAULT '',
            kind         TEXT NOT NULL DEFAULT 'custom',
            created_at   TEXT NOT NULL DEFAULT (datetime('now')),
            archived_at  TEXT
        );
        CREATE TABLE IF NOT EXISTS intake_form_questions (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            form_id       INTEGER NOT NULL REFERENCES intake_forms(id) ON DELETE CASCADE,
            label         TEXT NOT NULL,
            question_type TEXT NOT NULL DEFAULT 'text',
            options       TEXT NOT NULL DEFAULT '',
            required      INTEGER NOT NULL DEFAULT 0,
            help_text     TEXT NOT NULL DEFAULT '',
            sort_order    INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS intake_assignments (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            form_id      INTEGER NOT NULL REFERENCES intake_forms(id) ON DELETE CASCADE,
            trainer_id   INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            client_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            workspace_id INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            status       TEXT NOT NULL DEFAULT 'pending',
            due_date     TEXT,
            assigned_at  TEXT NOT NULL DEFAULT (datetime('now')),
            submitted_at TEXT,
            reviewed_at  TEXT,
            reviewed_by  INTEGER,
            coach_note   TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS intake_answers (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            assignment_id INTEGER NOT NULL REFERENCES intake_assignments(id) ON DELETE CASCADE,
            question_id   INTEGER NOT NULL REFERENCES intake_form_questions(id) ON DELETE CASCADE,
            answer        TEXT NOT NULL DEFAULT '',
            UNIQUE(assignment_id, question_id)
        );
        CREATE INDEX IF NOT EXISTS idx_intake_forms_workspace ON intake_forms(workspace_id, archived_at);
        CREATE INDEX IF NOT EXISTS idx_intake_questions_form ON intake_form_questions(form_id, sort_order);
        CREATE INDEX IF NOT EXISTS idx_intake_assignments_workspace ON intake_assignments(workspace_id, status);
        CREATE INDEX IF NOT EXISTS idx_intake_assignments_client ON intake_assignments(client_id, status);
        CREATE INDEX IF NOT EXISTS idx_intake_answers_assignment ON intake_answers(assignment_id);
        ",
    )?;
    Ok(())
}

/// Trainer-connected Stripe billing (Trainerize-style): plan session type/size,
/// Stripe IDs on subscriptions, payment settings, and invoice ledger.
fn migrate_billing_v2(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "trainer_plans", "session_type")? {
        conn.execute_batch(
            "ALTER TABLE trainer_plans ADD COLUMN session_type TEXT NOT NULL DEFAULT 'one_on_one';",
        )?;
    }
    if !has_column(conn, "trainer_plans", "group_size")? {
        conn.execute_batch(
            "ALTER TABLE trainer_plans ADD COLUMN group_size INTEGER NOT NULL DEFAULT 1;",
        )?;
    }
    for (col, decl) in [
        ("stripe_customer_id", "TEXT"),
        ("stripe_subscription_id", "TEXT"),
        ("stripe_checkout_session_id", "TEXT"),
        ("current_period_end", "TEXT"),
    ] {
        if !has_column(conn, "subscriptions", col)? {
            conn.execute_batch(&format!("ALTER TABLE subscriptions ADD COLUMN {col} {decl};"))?;
        }
    }
    if !has_column(conn, "subscriptions", "cancel_at_period_end")? {
        conn.execute_batch(
            "ALTER TABLE subscriptions ADD COLUMN cancel_at_period_end INTEGER NOT NULL DEFAULT 0;",
        )?;
    }
    if !has_column(conn, "subscriptions", "billing_method")? {
        conn.execute_batch(
            "ALTER TABLE subscriptions ADD COLUMN billing_method TEXT NOT NULL DEFAULT 'stripe';",
        )?;
    }
    if !has_column(conn, "subscriptions", "currency")? {
        conn.execute_batch(
            "ALTER TABLE subscriptions ADD COLUMN currency TEXT NOT NULL DEFAULT 'usd';",
        )?;
    }
    if !has_column(conn, "trainer_plans", "currency")? {
        conn.execute_batch(
            "ALTER TABLE trainer_plans ADD COLUMN currency TEXT NOT NULL DEFAULT 'usd';",
        )?;
    }
    for (col, decl) in [
        ("billing_period_start", "TEXT"),
        ("billing_period_end", "TEXT"),
        ("next_invoice_date", "TEXT"),
    ] {
        if !has_column(conn, "subscriptions", col)? {
            conn.execute_batch(&format!("ALTER TABLE subscriptions ADD COLUMN {col} {decl};"))?;
        }
    }
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS trainer_payment_settings (
            trainer_id            INTEGER PRIMARY KEY,
            stripe_secret_key     TEXT NOT NULL DEFAULT '',
            stripe_publishable_key TEXT NOT NULL DEFAULT '',
            stripe_webhook_secret TEXT NOT NULL DEFAULT '',
            updated_at            TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS billing_invoices (
            id                  INTEGER PRIMARY KEY AUTOINCREMENT,
            trainer_id          INTEGER NOT NULL,
            client_id           INTEGER NOT NULL,
            subscription_id     INTEGER,
            stripe_invoice_id   TEXT NOT NULL UNIQUE,
            amount_cents        INTEGER NOT NULL DEFAULT 0,
            currency            TEXT NOT NULL DEFAULT 'usd',
            status              TEXT NOT NULL DEFAULT 'open',
            hosted_invoice_url  TEXT,
            pdf_url             TEXT,
            period_start        TEXT,
            period_end          TEXT,
            paid_at             TEXT,
            created_at          TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE,
            FOREIGN KEY (client_id) REFERENCES users(id) ON DELETE CASCADE,
            FOREIGN KEY (subscription_id) REFERENCES subscriptions(id) ON DELETE SET NULL
        );
        CREATE INDEX IF NOT EXISTS idx_billing_invoices_client ON billing_invoices (client_id, trainer_id);

        CREATE TABLE IF NOT EXISTS billing_payments (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            trainer_id      INTEGER NOT NULL,
            client_id       INTEGER NOT NULL,
            subscription_id INTEGER,
            amount_cents    INTEGER NOT NULL CHECK(amount_cents >= 0),
            currency        TEXT NOT NULL DEFAULT 'usd',
            method          TEXT NOT NULL CHECK(method IN ('cash', 'etransfer', 'other')),
            note            TEXT,
            paid_at         TEXT NOT NULL DEFAULT (datetime('now')),
            created_at      TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE,
            FOREIGN KEY (client_id) REFERENCES users(id) ON DELETE CASCADE,
            FOREIGN KEY (subscription_id) REFERENCES subscriptions(id) ON DELETE SET NULL
        );
        CREATE INDEX IF NOT EXISTS idx_billing_payments_client ON billing_payments (client_id, trainer_id);
        CREATE INDEX IF NOT EXISTS idx_billing_payments_trainer ON billing_payments (trainer_id);
        ",
    )?;
    for (col, decl) in [
        ("kind", "TEXT NOT NULL DEFAULT 'stripe'"),
        ("invoice_number", "TEXT"),
        ("due_date", "TEXT"),
        ("notes", "TEXT"),
        ("description", "TEXT"),
        ("amount_paid_cents", "INTEGER NOT NULL DEFAULT 0"),
        ("subtotal_cents", "INTEGER NOT NULL DEFAULT 0"),
        ("discount_cents", "INTEGER NOT NULL DEFAULT 0"),
        ("tax_rate_percent", "REAL NOT NULL DEFAULT 0"),
        ("tax_label", "TEXT"),
        ("tax_number", "TEXT"),
        ("tax_inclusive", "INTEGER NOT NULL DEFAULT 0"),
        ("tax_cents", "INTEGER NOT NULL DEFAULT 0"),
        ("seller_name", "TEXT"),
        ("seller_email", "TEXT"),
        ("seller_phone", "TEXT"),
        ("seller_address", "TEXT"),
    ] {
        if !has_column(conn, "billing_invoices", col)? {
            conn.execute_batch(&format!("ALTER TABLE billing_invoices ADD COLUMN {col} {decl};"))?;
        }
    }
    if !has_column(conn, "billing_payments", "invoice_id")? {
        conn.execute_batch("ALTER TABLE billing_payments ADD COLUMN invoice_id INTEGER;")?;
    }
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS invoice_line_items (
            id                INTEGER PRIMARY KEY AUTOINCREMENT,
            invoice_id        INTEGER NOT NULL,
            description       TEXT NOT NULL,
            quantity          REAL NOT NULL DEFAULT 1,
            unit_amount_cents INTEGER NOT NULL DEFAULT 0,
            amount_cents      INTEGER NOT NULL DEFAULT 0,
            kind              TEXT NOT NULL DEFAULT 'ad_hoc',
            FOREIGN KEY (invoice_id) REFERENCES billing_invoices(id) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS idx_invoice_line_items_invoice ON invoice_line_items (invoice_id);

        CREATE TABLE IF NOT EXISTS trainer_tax_settings (
            trainer_id        INTEGER PRIMARY KEY,
            tax_label         TEXT NOT NULL DEFAULT '',
            tax_rate_percent  REAL NOT NULL DEFAULT 0,
            tax_inclusive     INTEGER NOT NULL DEFAULT 0,
            tax_number        TEXT NOT NULL DEFAULT '',
            business_name     TEXT NOT NULL DEFAULT '',
            business_email    TEXT NOT NULL DEFAULT '',
            business_phone    TEXT NOT NULL DEFAULT '',
            business_address  TEXT NOT NULL DEFAULT '',
            updated_at        TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE
        );
        ",
    )?;
    for (col, decl) in [
        ("business_name", "TEXT NOT NULL DEFAULT ''"),
        ("business_email", "TEXT NOT NULL DEFAULT ''"),
        ("business_phone", "TEXT NOT NULL DEFAULT ''"),
        ("business_address", "TEXT NOT NULL DEFAULT ''"),
    ] {
        if !has_column(conn, "trainer_tax_settings", col)? {
            conn.execute_batch(&format!(
                "ALTER TABLE trainer_tax_settings ADD COLUMN {col} {decl};"
            ))?;
        }
    }
    // Backfill legacy single-amount invoices with subtotal + one line item.
    conn.execute_batch(
        "UPDATE billing_invoices SET subtotal_cents = amount_cents
         WHERE subtotal_cents = 0 AND amount_cents > 0;
         INSERT INTO invoice_line_items (invoice_id, description, quantity, unit_amount_cents, amount_cents, kind)
         SELECT i.id, COALESCE(NULLIF(i.description, ''), 'Coaching'), 1,
                CASE WHEN i.subtotal_cents > 0 THEN i.subtotal_cents ELSE i.amount_cents END,
                CASE WHEN i.subtotal_cents > 0 THEN i.subtotal_cents ELSE i.amount_cents END,
                CASE WHEN i.kind = 'subscription' THEN 'plan' ELSE 'ad_hoc' END
         FROM billing_invoices i
         WHERE NOT EXISTS (SELECT 1 FROM invoice_line_items li WHERE li.invoice_id = i.id);",
    )?;
    Ok(())
}

/// Recurring schedule series (multi-participant, spots) for trainers.

/// Normalizes an exercise name for alias matching: lowercase, punctuation/whitespace
/// cleanup, and common abbreviation expansion (DB/BB/KB/SA/SL/OH/RDL/OHP).
pub fn normalize_exercise_key(input: &str) -> String {
    let mut s = input.trim().to_lowercase();
    s = s
        .replace('’', "'")
        .replace('–', "-")
        .replace('—', "-")
        .replace("w/o", "without ")
        .replace("w/", "with ")
        .replace('&', " and ")
        .replace('_', " ")
        .replace('-', " ")
        .replace('/', " ")
        .replace('\'', "");
    let expanded: Vec<String> = s
        .split_whitespace()
        .map(|w| match w {
            "db" => "dumbbell".to_string(),
            "bb" => "barbell".to_string(),
            "kb" => "kettlebell".to_string(),
            "sa" => "single arm".to_string(),
            "sl" => "single leg".to_string(),
            "oh" => "overhead".to_string(),
            "rdl" => "romanian deadlift".to_string(),
            "ohp" => "overhead press".to_string(),
            _ => w.to_string(),
        })
        .collect();
    expanded.join(" ")
}

fn find_exercise_id(conn: &Connection, name: &str) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT id FROM exercises WHERE LOWER(name) = LOWER(?1) LIMIT 1",
        [name],
        |r| r.get(0),
    )
    .optional()
}

fn upsert_exercise_alias(
    conn: &Connection,
    alias: &str,
    exercise_id: i64,
    canonical_name: &str,
    source: &str,
) -> rusqlite::Result<()> {
    let norm = normalize_exercise_key(alias);
    if norm.is_empty() || norm == normalize_exercise_key(canonical_name) {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO exercise_aliases (alias, alias_norm, exercise_id, source)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(alias_norm) DO UPDATE SET
            alias = excluded.alias,
            exercise_id = excluded.exercise_id,
            source = excluded.source",
        rusqlite::params![alias, norm, exercise_id, source],
    )?;
    Ok(())
}

/// Repoints existing blocks/templates/goals named after an alias to the canonical exercise.
fn repoint_exercise_references(
    conn: &Connection,
    alias: &str,
    alias_id: Option<i64>,
    canonical_id: i64,
    canonical_name: &str,
) -> rusqlite::Result<()> {
    match alias_id {
        Some(old_id) if old_id != canonical_id => {
            conn.execute(
                "UPDATE blocks
                 SET source_exercise_name = COALESCE(source_exercise_name, exercise_name),
                     exercise_id = ?1, exercise_name = ?2
                 WHERE exercise_id = ?3 OR LOWER(exercise_name) = LOWER(?4)",
                rusqlite::params![canonical_id, canonical_name, old_id, alias],
            )?;
            conn.execute(
                "UPDATE template_blocks
                 SET exercise_id = ?1, exercise_name = ?2
                 WHERE exercise_id = ?3 OR LOWER(exercise_name) = LOWER(?4)",
                rusqlite::params![canonical_id, canonical_name, old_id, alias],
            )?;
            conn.execute(
                "UPDATE client_goals
                 SET exercise_id = ?1, exercise_name = ?2
                 WHERE exercise_id = ?3 OR LOWER(exercise_name) = LOWER(?4)",
                rusqlite::params![canonical_id, canonical_name, old_id, alias],
            )?;
        }
        _ => {
            conn.execute(
                "UPDATE blocks
                 SET source_exercise_name = COALESCE(source_exercise_name, exercise_name),
                     exercise_id = ?1, exercise_name = ?2
                 WHERE LOWER(exercise_name) = LOWER(?3)
                   AND (exercise_id IS NULL OR exercise_id != ?1)",
                rusqlite::params![canonical_id, canonical_name, alias],
            )?;
            conn.execute(
                "UPDATE template_blocks
                 SET exercise_id = ?1, exercise_name = ?2
                 WHERE LOWER(exercise_name) = LOWER(?3)
                   AND (exercise_id IS NULL OR exercise_id != ?1)",
                rusqlite::params![canonical_id, canonical_name, alias],
            )?;
            conn.execute(
                "UPDATE client_goals
                 SET exercise_id = ?1, exercise_name = ?2
                 WHERE LOWER(exercise_name) = LOWER(?3)
                   AND (exercise_id IS NULL OR exercise_id != ?1)",
                rusqlite::params![canonical_id, canonical_name, alias],
            )?;
        }
    }
    Ok(())
}

fn merge_exercise_rows(conn: &Connection, canonical: &str, aliases: &[&str]) -> rusqlite::Result<()> {
    let mut canonical_id = find_exercise_id(conn, canonical)?;
    if canonical_id.is_none() {
        // If only an alias row exists (fresh/variant DB), promote it to canonical.
        for alias in aliases {
            if let Some(alias_id) = find_exercise_id(conn, alias)? {
                conn.execute(
                    "UPDATE exercises SET name = ?1 WHERE id = ?2",
                    rusqlite::params![canonical, alias_id],
                )?;
                canonical_id = Some(alias_id);
                break;
            }
        }
    }
    let Some(canonical_id) = canonical_id else {
        return Ok(());
    };
    for alias in aliases {
        let alias_id = find_exercise_id(conn, alias)?;
        repoint_exercise_references(conn, alias, alias_id, canonical_id, canonical)?;
        upsert_exercise_alias(conn, alias, canonical_id, canonical, "merge")?;
        if let Some(alias_id) = alias_id {
            if alias_id != canonical_id {
                conn.execute("DELETE FROM exercises WHERE id = ?1", [alias_id])?;
            }
        }
    }
    Ok(())
}

/// Exercise library cleanup: alias table, duplicate merges, multi-muscle normalization,
/// and canonical metadata fixes. Idempotent.
fn migrate_exercises_v2(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS exercise_aliases (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            alias       TEXT NOT NULL,
            alias_norm  TEXT NOT NULL UNIQUE,
            exercise_id INTEGER NOT NULL REFERENCES exercises(id) ON DELETE CASCADE,
            source      TEXT NOT NULL DEFAULT 'manual',
            created_at  TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_exercise_aliases_exercise ON exercise_aliases(exercise_id);
        ",
    )?;
    if !has_column(conn, "blocks", "source_exercise_name")? {
        conn.execute_batch("ALTER TABLE blocks ADD COLUMN source_exercise_name TEXT;")?;
    }

    // Normalize legacy comma-separated muscle strings ("legs,quads,glutes" -> "legs").
    conn.execute_batch(
        "UPDATE exercises
         SET muscle_group = TRIM(SUBSTR(muscle_group, 1, INSTR(muscle_group, ',') - 1))
         WHERE INSTR(muscle_group, ',') > 0;",
    )?;

    let merges: &[(&str, &[&str])] = &[
        ("Close-Grip Bench Press", &["Close Grip Bench Press"]),
        ("Dumbbell Bench Press", &["DB Bench Press"]),
        (
            "Romanian Deadlift",
            &["RDL", "Romanian Deadlift (RDL)"],
        ),
        ("Weighted Push-Up", &["Weighted Push Up"]),
        (
            "Seated Dumbbell Shoulder Press",
            &["DB Seated Shoulder Press", "Seated DB Press"],
        ),
        (
            "Bent Over Row",
            &["Bent Over Rows", "Barbell Row", "Bent Over Barbell Row"],
        ),
        ("Walking Lunge", &["Walking Lunges", "Lunge Walk"]),
        ("Skull Crusher", &["Skull Crushers", "EZ Bar Skull Crusher"]),
        ("Paused Back Squat", &["Pause Back Squat"]),
        ("Triceps Pushdown", &["Tricep Pushdown"]),
        ("Banded Tricep Pushdown", &["Band Tricep Push Down"]),
        ("Barbell Curl", &["Barbell Bicep Curl"]),
        ("Rear Delt Fly", &["Rear Delt Flyes"]),
        ("Seated Cable Row", &["Seated Cable Machine Row"]),
        ("Lat Pulldown", &["Seated Lat Pulldown"]),
        ("Seated Incline DB Curls", &["Seated Incline DB Bicep Curls"]),
        ("Back Squat", &["Barbell Back Squat"]),
        ("Deadlift", &["Barbell Deadlift"]),
        ("Overhead Press", &["Barbell Overhead Press"]),
        ("Incline Bench Press", &["Barbell Incline Bench Press"]),
        ("Hip Thrust", &["Barbell Hip Thrust"]),
        ("Kettlebell Swing", &["KB swings"]),
        ("Face Pull", &["Cable Facepull"]),
        ("Lateral Raise", &["DB Lateral Raise"]),
        ("Dumbbell Curl", &["DB Bicep Curls"]),
        (
            "Overhead Triceps Extension",
            &["DB Overhead Tricep Extension"],
        ),
        ("Incline Dumbbell Press", &["Incline DB Bench Press"]),
        ("Arnold Press", &["Seated Arnold DB Press"]),
        ("Farmers Carry", &["DB Farmer's Walk"]),
        ("Rowing Machine", &["Rowing"]),
    ];
    for (canonical, aliases) in merges {
        merge_exercise_rows(conn, canonical, aliases)?;
    }

    // Canonical metadata fixes (equipment + corrected muscle groups).
    let metadata: &[(&str, &str, &str)] = &[
        ("Bench Press", "chest", "barbell"),
        ("Back Squat", "legs", "barbell"),
        ("Deadlift", "legs", "barbell"),
        ("Romanian Deadlift", "legs", "barbell"),
        ("Overhead Press", "shoulders", "barbell"),
        ("Incline Bench Press", "chest", "barbell"),
        ("Close-Grip Bench Press", "triceps", "barbell"),
        ("Dumbbell Bench Press", "chest", "dumbbell"),
        ("Incline Dumbbell Press", "chest", "dumbbell"),
        ("Bent Over Row", "back", "barbell"),
        ("Barbell Curl", "biceps", "barbell"),
        ("Skull Crusher", "triceps", "barbell"),
        ("Paused Back Squat", "legs", "barbell"),
        ("Dumbbell Curl", "biceps", "dumbbell"),
        ("Seated Dumbbell Shoulder Press", "shoulders", "dumbbell"),
        ("Arnold Press", "shoulders", "dumbbell"),
        ("Lateral Raise", "shoulders", "dumbbell"),
        ("Rear Delt Fly", "shoulders", "dumbbell"),
        ("Face Pull", "shoulders", "cable"),
        ("Seated Cable Row", "back", "cable"),
        ("Lat Pulldown", "back", "cable"),
        ("Triceps Pushdown", "triceps", "cable"),
        ("Banded Tricep Pushdown", "triceps", "band"),
        ("Overhead Triceps Extension", "triceps", "dumbbell"),
        ("Seated Incline DB Curls", "biceps", "dumbbell"),
        ("Kettlebell Swing", "conditioning", "kettlebell"),
        ("Hip Thrust", "legs", "barbell"),
        ("Weighted Push-Up", "chest", "bodyweight"),
        ("Rowing Machine", "conditioning", "machine"),
        ("Farmers Carry", "conditioning", "dumbbell"),
        ("Tricep Rope Pulldowns", "triceps", "cable"),
        ("GHD Hip Extension", "legs", "bodyweight"),
    ];
    for (name, muscle, equipment) in metadata {
        conn.execute(
            "UPDATE exercises
             SET muscle_group = ?1,
                 equipment = COALESCE(NULLIF(equipment, ''), ?2)
             WHERE LOWER(name) = LOWER(?3)",
            rusqlite::params![muscle, equipment, name],
        )?;
    }

    // Additional TrainHeroic import aliases (names not present in the library).
    let import_aliases: &[(&str, &str)] = &[
        ("Barbell Bench Press", "Bench Press"),
        ("Flat Bench Press", "Bench Press"),
        ("OHP", "Overhead Press"),
        ("Military Press", "Overhead Press"),
        ("Standing Overhead Press", "Overhead Press"),
        ("Romanian Deadlifts", "Romanian Deadlift"),
        ("Barbell RDL", "Romanian Deadlift"),
        ("Trap Bar Deadlift", "Hex Bar Deadlift"),
        ("Push Up", "Push-Up"),
        ("Pull Up", "Pull-Up"),
        ("Pull Ups", "Pull-Up"),
        ("Pullups", "Pull-Up"),
        ("Chin Up", "Chin-Up"),
        ("Chin Ups", "Chin-Up"),
        ("Chinups", "Chin-Up"),
        ("Dumbbell Bench", "Dumbbell Bench Press"),
        ("DB Curl", "Dumbbell Curl"),
        ("Cable Tricep Pushdown", "Triceps Pushdown"),
        ("Leg Press Calf Raise", "Calf Raise off Leg Press"),
        ("DB Row", "1-Arm DB Row"),
        ("One-Arm Dumbbell Row", "1-Arm DB Row"),
        ("One Arm DB Row", "1-Arm DB Row"),
        ("Incline Press", "Incline Bench Press"),
    ];
    for (alias, canonical) in import_aliases {
        if let Some(canonical_id) = find_exercise_id(conn, canonical)? {
            repoint_exercise_references(conn, alias, find_exercise_id(conn, alias)?, canonical_id, canonical)?;
            upsert_exercise_alias(conn, alias, canonical_id, canonical, "import")?;
        }
    }
    Ok(())
}


/// Exercise context fields, favorites, ownership, basic equipment inference, and a
/// small starter set of curated context for common lifts. Idempotent.
fn migrate_exercises_context(conn: &Connection) -> rusqlite::Result<()> {
    for (col, decl) in [
        ("description", "TEXT NOT NULL DEFAULT ''"),
        ("cues", "TEXT NOT NULL DEFAULT ''"),
        ("keywords", "TEXT NOT NULL DEFAULT ''"),
        ("secondary_muscles", "TEXT NOT NULL DEFAULT ''"),
        ("created_by", "INTEGER"),
    ] {
        if !has_column(conn, "exercises", col)? {
            conn.execute_batch(&format!("ALTER TABLE exercises ADD COLUMN {col} {decl};"))?;
        }
    }
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS user_exercise_favorites (
            user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            exercise_id INTEGER NOT NULL REFERENCES exercises(id) ON DELETE CASCADE,
            created_at  TEXT NOT NULL DEFAULT (datetime('now')),
            PRIMARY KEY (user_id, exercise_id)
        );
        CREATE INDEX IF NOT EXISTS idx_exercise_favorites_exercise ON user_exercise_favorites(exercise_id);

        CREATE TABLE IF NOT EXISTS exercise_media (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            exercise_id   INTEGER NOT NULL REFERENCES exercises(id) ON DELETE CASCADE,
            kind          TEXT NOT NULL DEFAULT 'image',
            url           TEXT NOT NULL,
            thumbnail_url TEXT,
            source        TEXT NOT NULL DEFAULT '',
            license       TEXT NOT NULL DEFAULT '',
            attribution   TEXT NOT NULL DEFAULT '',
            demo_only     INTEGER NOT NULL DEFAULT 0,
            sort_order    INTEGER NOT NULL DEFAULT 0,
            created_at    TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE(exercise_id, url)
        );
        CREATE INDEX IF NOT EXISTS idx_exercise_media_exercise ON exercise_media(exercise_id);
        ",
    )?;

    // Basic equipment inference from common name prefixes/tokens when blank.
    conn.execute_batch(
        "
        UPDATE exercises SET equipment = 'dumbbell'
         WHERE COALESCE(equipment, '') = ''
           AND (INSTR(' ' || LOWER(name) || ' ', ' db ') > 0
                OR LOWER(name) LIKE 'dumbbell%' OR LOWER(name) LIKE '% dumbbell%');
        UPDATE exercises SET equipment = 'barbell'
         WHERE COALESCE(equipment, '') = ''
           AND (INSTR(' ' || LOWER(name) || ' ', ' bb ') > 0
                OR LOWER(name) LIKE 'barbell%' OR LOWER(name) LIKE '% barbell%'
                OR LOWER(name) LIKE 'ez bar%');
        UPDATE exercises SET equipment = 'kettlebell'
         WHERE COALESCE(equipment, '') = ''
           AND (INSTR(' ' || LOWER(name) || ' ', ' kb ') > 0
                OR LOWER(name) LIKE 'kettlebell%' OR LOWER(name) LIKE '% kettlebell%');
        UPDATE exercises SET equipment = 'cable'
         WHERE COALESCE(equipment, '') = ''
           AND INSTR(LOWER(name), 'cable') > 0;
        UPDATE exercises SET equipment = 'machine'
         WHERE COALESCE(equipment, '') = ''
           AND INSTR(LOWER(name), 'machine') > 0;
        ",
    )?;

    // Starter context for common lifts (only fills empty fields so user edits persist).
    let seeds: &[(&str, &str, &str, &str, &str)] = &[
        (
            "Back Squat",
            "Barbell back squat for lower-body strength.",
            "Brace core, sit between your hips, knees track over toes, drive through mid-foot.",
            "squat, bb squat, barbell squat, high bar, low bar",
            "glutes, hamstrings, core",
        ),
        (
            "Bench Press",
            "Flat barbell bench press for chest and triceps.",
            "Retract shoulder blades, touch bar to mid-chest, press up and slightly back.",
            "bench, bp, flat bench, barbell bench",
            "triceps, shoulders",
        ),
        (
            "Deadlift",
            "Conventional barbell deadlift from the floor.",
            "Bar over mid-foot, hinge hips, keep spine neutral, push the floor away.",
            "deadlift, dl, conventional deadlift, bb deadlift",
            "hamstrings, glutes, back",
        ),
        (
            "Overhead Press",
            "Standing barbell overhead press.",
            "Brace, bar at collarbone, press overhead keeping ribs down.",
            "ohp, military press, shoulder press, standing press, bb press",
            "triceps, core",
        ),
        (
            "Romanian Deadlift",
            "Barbell Romanian deadlift for hamstrings and glutes.",
            "Soft knees, hinge hips until hamstrings stretch, squeeze glutes to stand.",
            "rdl, hinge, stiff leg deadlift, bb rdl",
            "glutes, back",
        ),
        (
            "Pull-Up",
            "Upper-body pulling strength using bodyweight or added load.",
            "Full hang, pull elbows down and back, chin over bar, control the lowering.",
            "pullup, pull ups, pull up, chin over bar",
            "biceps, shoulders",
        ),
        (
            "Chin-Up",
            "Supinated-grip pull-up.",
            "Palms facing you, drive elbows down, control the lowering.",
            "chinup, chin ups, chin up",
            "biceps, back",
        ),
        (
            "Dumbbell Bench Press",
            "Flat dumbbell bench press.",
            "Keep wrists stacked over elbows, lower with control, press together.",
            "db bench, db press, dumbbell bench, dumbbell press",
            "triceps, shoulders",
        ),
        (
            "Kettlebell Swing",
            "Hip-hinge kettlebell swing for power and conditioning.",
            "Hike the bell back, snap hips, bell floats to chest height, guide it down.",
            "kb swing, kb, kettlebell, kettle bell, bell, swing",
            "legs, back, grip",
        ),
        (
            "Lat Pulldown",
            "Vertical pulling on a cable machine.",
            "Chest tall, pull elbows to ribs, control the stretch at the top.",
            "pulldown, lat pull down, cable pulldown",
            "biceps, shoulders",
        ),
        (
            "Seated Cable Row",
            "Seated horizontal cable row.",
            "Tall torso, pull handle to torso, squeeze shoulder blades, control return.",
            "cable row, seated row, machine row",
            "biceps, shoulders",
        ),
        (
            "Plank",
            "Anti-extension core hold.",
            "Elbows under shoulders, squeeze glutes, ribs down, straight line head to heels.",
            "front plank, core hold",
            "shoulders, glutes",
        ),
    ];
    for (name, description, cues, keywords, secondary) in seeds {
        conn.execute(
            "UPDATE exercises
             SET description = CASE WHEN description = '' THEN ?1 ELSE description END,
                 cues = CASE WHEN cues = '' THEN ?2 ELSE cues END,
                 keywords = CASE WHEN keywords = '' THEN ?3 ELSE keywords END,
                 secondary_muscles = CASE WHEN secondary_muscles = '' THEN ?4 ELSE secondary_muscles END
             WHERE LOWER(name) = LOWER(?5)",
            rusqlite::params![description, cues, keywords, secondary, name],
        )?;
    }

    // Rules-based equipment backfill for rows still blank.
    conn.execute_batch(
        "
        UPDATE exercises SET equipment = 'machine'
         WHERE equipment = 'belt squat';
        UPDATE exercises SET equipment = 'band'
         WHERE COALESCE(equipment, '') = ''
           AND (LOWER(name) LIKE '%band%' OR LOWER(name) LIKE '%banded%');
        UPDATE exercises SET equipment = 'bodyweight'
         WHERE COALESCE(equipment, '') = ''
           AND (LOWER(name) LIKE '%push up%' OR LOWER(name) LIKE '%push-up%'
                OR LOWER(name) LIKE '%pushup%' OR LOWER(name) LIKE '%plank%'
                OR LOWER(name) LIKE '%sit-up%' OR LOWER(name) LIKE '%sit up%'
                OR LOWER(name) LIKE '%crunch%' OR LOWER(name) LIKE '%dead bug%'
                OR LOWER(name) LIKE '%glute bridge%' OR LOWER(name) LIKE '%leg raise%'
                OR LOWER(name) LIKE '%leg lower%' OR LOWER(name) LIKE '%jump%'
                OR LOWER(name) LIKE '%bodyweight%' OR LOWER(name) LIKE '%cmj%'
                OR LOWER(name) LIKE '%burpee%' OR LOWER(name) LIKE '%hollow%'
                OR LOWER(name) LIKE '%back extension off floor%');
        UPDATE exercises SET equipment = 'machine'
         WHERE COALESCE(equipment, '') = ''
           AND (LOWER(name) LIKE '%belt squat%' OR LOWER(name) LIKE '%ghd%'
                OR LOWER(name) LIKE '%glute ham%' OR LOWER(name) LIKE '%glute-ham%'
                OR LOWER(name) LIKE '%hack squat%' OR LOWER(name) LIKE '%leg press%'
                OR LOWER(name) LIKE '%preacher%' OR LOWER(name) LIKE '%pec deck%'
                OR LOWER(name) LIKE '%reverse hyper%' OR LOWER(name) LIKE '%sled%');
        UPDATE exercises SET equipment = 'kettlebell'
         WHERE COALESCE(equipment, '') = ''
           AND (INSTR(' ' || LOWER(name) || ' ', ' kb ') > 0
                OR LOWER(name) LIKE '%kettlebell%');
        UPDATE exercises SET equipment = 'dumbbell'
         WHERE COALESCE(equipment, '') = ''
           AND (INSTR(' ' || LOWER(name) || ' ', ' db ') > 0
                OR LOWER(name) LIKE '%dumbbell%');
        UPDATE exercises SET equipment = 'barbell'
         WHERE COALESCE(equipment, '') = ''
           AND (INSTR(' ' || LOWER(name) || ' ', ' bb ') > 0
                OR LOWER(name) LIKE '%barbell%' OR LOWER(name) LIKE '%ez bar%'
                OR LOWER(name) LIKE '%landmine%');
        UPDATE exercises SET equipment = 'cable'
         WHERE COALESCE(equipment, '') = ''
           AND (LOWER(name) LIKE '%cable%' OR LOWER(name) LIKE '%pulldown%'
                OR LOWER(name) LIKE '%pushdown%');
        UPDATE exercises SET equipment = 'bodyweight'
         WHERE COALESCE(equipment, '') = ''
           AND (LOWER(name) LIKE '%chin-up%' OR LOWER(name) LIKE '%chin up%'
                OR LOWER(name) LIKE '%pull-up%' OR LOWER(name) LIKE '%pull up%'
                OR LOWER(name) LIKE '%dip%');
        UPDATE exercises SET equipment = 'barbell'
         WHERE COALESCE(equipment, '') = ''
           AND (LOWER(name) LIKE '%deadlift%' OR LOWER(name) LIKE '%hex bar%');
        UPDATE exercises SET equipment = 'dumbbell'
         WHERE COALESCE(equipment, '') = ''
           AND LOWER(name) LIKE '%rear delt%';
        UPDATE exercises SET equipment = 'medicine ball'
         WHERE COALESCE(equipment, '') = ''
           AND (LOWER(name) LIKE '%med ball%' OR LOWER(name) LIKE '%medicine ball%'
                OR LOWER(name) LIKE 'mb %');
        ",
    )?;
    Ok(())
}

fn migrate_recurring_series(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS recurring_series (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            trainer_id    INTEGER NOT NULL,
            day_of_week   INTEGER NOT NULL CHECK(day_of_week >= 0 AND day_of_week <= 6),
            start_time    TEXT NOT NULL,
            duration_min  INTEGER NOT NULL CHECK(duration_min > 0),
            capacity      INTEGER NOT NULL DEFAULT 1 CHECK(capacity > 0),
            start_date    TEXT,
            end_date      TEXT,
            active        INTEGER NOT NULL DEFAULT 1,
            created_at    TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS recurring_series_participants (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            series_id       INTEGER NOT NULL,
            client_id       INTEGER NOT NULL,
            subscription_id INTEGER,
            created_at      TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE(series_id, client_id),
            FOREIGN KEY (series_id) REFERENCES recurring_series(id) ON DELETE CASCADE,
            FOREIGN KEY (client_id) REFERENCES users(id) ON DELETE CASCADE,
            FOREIGN KEY (subscription_id) REFERENCES subscriptions(id) ON DELETE SET NULL
        );

        CREATE INDEX IF NOT EXISTS idx_recurring_series_trainer ON recurring_series (trainer_id, active, day_of_week);
        CREATE INDEX IF NOT EXISTS idx_recurring_series_participants_series ON recurring_series_participants (series_id);
        CREATE INDEX IF NOT EXISTS idx_recurring_series_participants_client ON recurring_series_participants (client_id);
        ",
    )?;
    if !has_column(conn, "trainer_slots", "recurring_series_id")? {
        conn.execute_batch("ALTER TABLE trainer_slots ADD COLUMN recurring_series_id INTEGER;")?;
    }
    if !has_column(conn, "slot_bookings", "recurring_series_id")? {
        conn.execute_batch("ALTER TABLE slot_bookings ADD COLUMN recurring_series_id INTEGER;")?;
    }
    Ok(())
}

/// Working hours, recurring breaks, and time-off blocks for trainer calendars.
fn migrate_trainer_availability(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS trainer_availability (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            trainer_id    INTEGER NOT NULL,
            day_of_week   INTEGER NOT NULL CHECK(day_of_week >= 0 AND day_of_week <= 6),
            start_time    TEXT NOT NULL,
            end_time      TEXT NOT NULL,
            slot_minutes  INTEGER NOT NULL DEFAULT 60 CHECK(slot_minutes > 0),
            capacity      INTEGER NOT NULL DEFAULT 1 CHECK(capacity > 0),
            break_start   TEXT,
            break_end     TEXT,
            created_at    TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS trainer_time_off (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            trainer_id  INTEGER NOT NULL,
            starts_at   TEXT NOT NULL,
            ends_at     TEXT NOT NULL,
            reason      TEXT,
            created_at  TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (trainer_id) REFERENCES users(id) ON DELETE CASCADE
        );

        CREATE INDEX IF NOT EXISTS idx_trainer_availability_trainer ON trainer_availability (trainer_id, day_of_week);
        CREATE INDEX IF NOT EXISTS idx_trainer_time_off_trainer ON trainer_time_off (trainer_id, starts_at, ends_at);
        ",
    )?;
    if !has_column(conn, "trainer_slots", "source")? {
        conn.execute_batch(
            "ALTER TABLE trainer_slots ADD COLUMN source TEXT NOT NULL DEFAULT 'manual';",
        )?;
    }
    Ok(())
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

/// Session review extras: grade, feedback sharing, and per-set/exercise comments.
fn migrate_session_review_extras(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "sessions", "grade")? {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN grade TEXT;")?;
    }
    if !has_column(conn, "sessions", "feedback_shared")? {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN feedback_shared INTEGER NOT NULL DEFAULT 0;")?;
    }
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS session_item_comments (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            set_id     INTEGER REFERENCES sets(id) ON DELETE CASCADE,
            block_id   INTEGER REFERENCES blocks(id) ON DELETE CASCADE,
            author_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            body       TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            CHECK ((set_id IS NOT NULL) <> (block_id IS NOT NULL))
        );
        CREATE INDEX IF NOT EXISTS idx_session_item_comments_session ON session_item_comments (session_id, id);
        ",
    )?;
    Ok(())
}

/// In-app notifications, web-push subscriptions, and server config (VAPID key).
fn migrate_notifications(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS notifications (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id      INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            actor_id     INTEGER REFERENCES users(id) ON DELETE SET NULL,
            workspace_id INTEGER REFERENCES workspaces(id) ON DELETE SET NULL,
            session_id   INTEGER,
            kind         TEXT NOT NULL,
            title        TEXT NOT NULL,
            body         TEXT NOT NULL DEFAULT '',
            read_at      TEXT,
            created_at   TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_notifications_user ON notifications (user_id, read_at, id);

        CREATE TABLE IF NOT EXISTS push_subscriptions (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            endpoint   TEXT NOT NULL UNIQUE,
            p256dh     TEXT NOT NULL,
            auth       TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_push_subscriptions_user ON push_subscriptions (user_id);

        CREATE TABLE IF NOT EXISTS server_config (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        ",
    )?;
    Ok(())
}

/// Scheduling v2: cancellation/reschedule policy metadata on slot bookings.
fn migrate_scheduling_v2(conn: &mut Connection) -> rusqlite::Result<()> {
    let sql: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='slot_bookings'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let Some(sql) = sql else {
        return Ok(());
    };
    if sql.contains("cancel_requested") && sql.contains("cancel_reason") {
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = (|| -> rusqlite::Result<()> {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "
            CREATE TABLE slot_bookings_new (
                id                         INTEGER PRIMARY KEY AUTOINCREMENT,
                slot_id                    INTEGER NOT NULL,
                client_id                  INTEGER NOT NULL,
                subscription_id            INTEGER,
                status                     TEXT NOT NULL DEFAULT 'pending_approval'
                                           CHECK(status IN ('pending_approval', 'confirmed', 'canceled', 'declined', 'cancel_requested')),
                reschedule_from_booking_id INTEGER,
                reschedule_scope           TEXT NOT NULL DEFAULT 'this',
                recurring_booking_id       INTEGER REFERENCES recurring_bookings(id) ON DELETE SET NULL,
                cancel_reason              TEXT,
                canceled_by                INTEGER REFERENCES users(id) ON DELETE SET NULL,
                late_cancel                INTEGER NOT NULL DEFAULT 0,
                cancel_scope               TEXT NOT NULL DEFAULT 'this',
                created_at                 TEXT NOT NULL DEFAULT (datetime('now')),
                FOREIGN KEY (slot_id) REFERENCES trainer_slots(id) ON DELETE CASCADE,
                FOREIGN KEY (client_id) REFERENCES users(id) ON DELETE CASCADE,
                FOREIGN KEY (subscription_id) REFERENCES subscriptions(id) ON DELETE SET NULL,
                FOREIGN KEY (reschedule_from_booking_id) REFERENCES slot_bookings(id) ON DELETE SET NULL
            );
            INSERT INTO slot_bookings_new (id, slot_id, client_id, subscription_id, status, reschedule_from_booking_id, created_at)
                SELECT id, slot_id, client_id, subscription_id, status, reschedule_from_booking_id, created_at FROM slot_bookings;
            DROP TABLE slot_bookings;
            ALTER TABLE slot_bookings_new RENAME TO slot_bookings;
            CREATE INDEX IF NOT EXISTS idx_slot_bookings_slot ON slot_bookings (slot_id);
            ",
        )?;
        tx.commit()
    })();
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    result
}

/// Richer client profile: details/goals/tags, private trainer notes, body metrics, progress photos.
fn migrate_trainer_notes_session(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "trainer_client_notes", "session_id")? {
        conn.execute_batch("ALTER TABLE trainer_client_notes ADD COLUMN session_id INTEGER;")?;
    }
    Ok(())
}

fn migrate_client_profiles(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS client_profiles (
            user_id                 INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
            date_of_birth           TEXT,
            address                 TEXT,
            emergency_contact_name  TEXT,
            emergency_contact_phone TEXT,
            goals                   TEXT,
            tags                    TEXT,
            updated_at              TEXT NOT NULL DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS trainer_client_notes (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            client_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            author_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            body         TEXT NOT NULL,
            created_at   TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_trainer_client_notes ON trainer_client_notes (workspace_id, client_id, id);

        CREATE TABLE IF NOT EXISTS body_metrics (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            recorded_on TEXT NOT NULL,
            weight      REAL,
            weight_unit TEXT NOT NULL DEFAULT 'lb',
            body_fat    REAL,
            notes       TEXT,
            created_by  INTEGER REFERENCES users(id) ON DELETE SET NULL,
            created_at  TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_body_metrics_user ON body_metrics (user_id, recorded_on DESC, id DESC);

        CREATE TABLE IF NOT EXISTS progress_photos (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id      INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            taken_on     TEXT NOT NULL,
            file_path    TEXT NOT NULL,
            content_type TEXT NOT NULL DEFAULT 'image/jpeg',
            notes        TEXT,
            uploaded_by  INTEGER REFERENCES users(id) ON DELETE SET NULL,
            created_at   TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_progress_photos_user ON progress_photos (user_id, taken_on DESC, id DESC);
        ",
    )?;
    Ok(())
}

/// Client goals linked to exercises/body metrics with start/target tracking.
fn migrate_client_goals(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS client_goals (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id  INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            client_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            created_by    INTEGER REFERENCES users(id) ON DELETE SET NULL,
            title         TEXT NOT NULL,
            category      TEXT NOT NULL DEFAULT 'custom'
                          CHECK(category IN ('strength', 'body', 'habit', 'custom')),
            metric_type   TEXT NOT NULL
                          CHECK(metric_type IN ('exercise_max_weight', 'exercise_e1rm', 'exercise_1rm', 'exercise_nrm',
                                                'exercise_volume', 'exercise_reps', 'body_weight', 'body_fat', 'custom')),
            exercise_id   INTEGER REFERENCES exercises(id) ON DELETE SET NULL,
            exercise_name TEXT,
            rep_target    INTEGER,
            start_value   REAL,
            target_value  REAL,
            unit          TEXT,
            start_date    TEXT,
            target_date   TEXT,
            status        TEXT NOT NULL DEFAULT 'active'
                          CHECK(status IN ('active', 'completed', 'abandoned', 'archived')),
            completed_at  TEXT,
            achieved_value REAL,
            notes         TEXT,
            created_at    TEXT NOT NULL DEFAULT (datetime('now')),
            updated_at    TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_client_goals_client ON client_goals (client_id, status, id);
        CREATE INDEX IF NOT EXISTS idx_client_goals_workspace ON client_goals (workspace_id, client_id, status);
        ",
    )?;
    Ok(())
}

/// Extends client_goals with rep_target + standard 1RM/nRM metric types (rebuilds CHECK).
fn migrate_client_goals_v2(conn: &mut Connection) -> rusqlite::Result<()> {
    let sql: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='client_goals'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let Some(sql) = sql else {
        return Ok(());
    };
    if sql.contains("'exercise_1rm'") && sql.contains("rep_target") {
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = (|| -> rusqlite::Result<()> {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "
            CREATE TABLE client_goals_new (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_id  INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
                client_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                created_by    INTEGER REFERENCES users(id) ON DELETE SET NULL,
                title         TEXT NOT NULL,
                category      TEXT NOT NULL DEFAULT 'custom'
                              CHECK(category IN ('strength', 'body', 'habit', 'custom')),
                metric_type   TEXT NOT NULL
                              CHECK(metric_type IN ('exercise_max_weight', 'exercise_e1rm', 'exercise_1rm', 'exercise_nrm',
                                                    'exercise_volume', 'exercise_reps', 'body_weight', 'body_fat', 'custom')),
                exercise_id   INTEGER REFERENCES exercises(id) ON DELETE SET NULL,
                exercise_name TEXT,
                rep_target    INTEGER,
                start_value   REAL,
                target_value  REAL,
                unit          TEXT,
                start_date    TEXT,
                target_date   TEXT,
                status        TEXT NOT NULL DEFAULT 'active'
                              CHECK(status IN ('active', 'completed', 'abandoned', 'archived')),
                completed_at  TEXT,
                achieved_value REAL,
                notes         TEXT,
                created_at    TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at    TEXT NOT NULL DEFAULT (datetime('now'))
            );
            INSERT INTO client_goals_new (id, workspace_id, client_id, created_by, title, category, metric_type,
                exercise_id, exercise_name, rep_target, start_value, target_value, unit, start_date, target_date,
                status, completed_at, achieved_value, notes, created_at, updated_at)
            SELECT id, workspace_id, client_id, created_by, title, category, metric_type,
                exercise_id, exercise_name, NULL, start_value, target_value, unit, start_date, target_date,
                status, completed_at, achieved_value, notes, created_at, updated_at FROM client_goals;
            DROP TABLE client_goals;
            ALTER TABLE client_goals_new RENAME TO client_goals;
            CREATE INDEX IF NOT EXISTS idx_client_goals_client ON client_goals (client_id, status, id);
            CREATE INDEX IF NOT EXISTS idx_client_goals_workspace ON client_goals (workspace_id, client_id, status);
            ",
        )?;
        tx.commit()
    })();
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    result
}

/// Tracks which goal progress milestones (50/75/90/100) have been notified.
fn migrate_goal_milestones(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS goal_milestones (
            goal_id     INTEGER NOT NULL REFERENCES client_goals(id) ON DELETE CASCADE,
            milestone   INTEGER NOT NULL,
            notified_at TEXT NOT NULL DEFAULT (datetime('now')),
            PRIMARY KEY (goal_id, milestone)
        );
        ",
    )?;
    Ok(())
}

/// Adds target range + pace tolerance to goals and backfills a baseline start date.
fn migrate_goal_ranges(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "client_goals", "range_low")? {
        conn.execute_batch("ALTER TABLE client_goals ADD COLUMN range_low REAL;")?;
    }
    if !has_column(conn, "client_goals", "range_high")? {
        conn.execute_batch("ALTER TABLE client_goals ADD COLUMN range_high REAL;")?;
    }
    if !has_column(conn, "client_goals", "tolerance_percent")? {
        conn.execute_batch(
            "ALTER TABLE client_goals ADD COLUMN tolerance_percent REAL NOT NULL DEFAULT 10;",
        )?;
    }
    conn.execute_batch(
        "UPDATE client_goals
         SET start_date = date(created_at)
         WHERE start_date IS NULL OR trim(start_date) = '';",
    )?;
    Ok(())
}

/// Copies template target reps/weight onto session blocks for consistency checks.
fn migrate_block_targets(conn: &Connection) -> rusqlite::Result<()> {
    if !has_column(conn, "blocks", "target_reps")? {
        conn.execute_batch("ALTER TABLE blocks ADD COLUMN target_reps TEXT;")?;
    }
    if !has_column(conn, "blocks", "target_weight")? {
        conn.execute_batch("ALTER TABLE blocks ADD COLUMN target_weight TEXT;")?;
    }
    Ok(())
}

/// Weekly client check-ins (optional reflection/measurements).
fn migrate_weekly_checkins(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS weekly_checkins (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            week_start  TEXT NOT NULL,
            weight      REAL,
            body_fat    REAL,
            energy      INTEGER CHECK(energy IS NULL OR (energy >= 1 AND energy <= 5)),
            sleep       INTEGER CHECK(sleep IS NULL OR (sleep >= 1 AND sleep <= 5)),
            wins        TEXT,
            blockers    TEXT,
            notes       TEXT,
            created_at  TEXT NOT NULL DEFAULT (datetime('now')),
            updated_at  TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE(user_id, week_start)
        );
        CREATE INDEX IF NOT EXISTS idx_weekly_checkins_user ON weekly_checkins (user_id, week_start DESC);
        ",
    )?;
    Ok(())
}

/// Indexes used by stats/consistency aggregations.
fn migrate_performance_indexes(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_sets_block ON sets (block_id);
        CREATE INDEX IF NOT EXISTS idx_blocks_session ON blocks (session_id);
        CREATE INDEX IF NOT EXISTS idx_sessions_user_date ON sessions (user_id, session_date);
        ",
    )?;
    Ok(())
}

/// Extra client check-in fields (fatigue, work stress, pain + body part).
fn migrate_session_checkin_extras(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS session_checkin_extras (
            session_id   INTEGER PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
            fatigue      INTEGER CHECK(fatigue IS NULL OR (fatigue >= 1 AND fatigue <= 5)),
            work_stress  INTEGER CHECK(work_stress IS NULL OR (work_stress >= 1 AND work_stress <= 5)),
            pain_severity INTEGER CHECK(pain_severity IS NULL OR (pain_severity >= 1 AND pain_severity <= 5)),
            pain_location TEXT,
            updated_at   TEXT NOT NULL DEFAULT (datetime('now'))
        );
        ",
    )?;
    Ok(())
}

/// DEXA scan records imported from clinic CSV/PDF exports.
fn migrate_dexa_scans(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS dexa_scans (
            id                 INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id            INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            scan_date          TEXT NOT NULL,
            weight             REAL,
            body_fat_pct       REAL,
            lean_mass          REAL,
            fat_mass           REAL,
            bmc                REAL,
            visceral_fat       REAL,
            visceral_fat_unit  TEXT,
            bone_density       REAL,
            t_score            REAL,
            z_score            REAL,
            mass_unit          TEXT NOT NULL DEFAULT 'lb' CHECK(mass_unit IN ('lb', 'kg')),
            source             TEXT,
            raw_filename       TEXT,
            notes              TEXT,
            created_at         TEXT NOT NULL DEFAULT (datetime('now')),
            updated_at         TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_dexa_scans_user_date ON dexa_scans (user_id, scan_date);
        ",
    )?;
    Ok(())
}

/// Rebuilds client_goals to allow DEXA metric types (keeps range/tolerance columns).
fn migrate_client_goals_v3(conn: &mut Connection) -> rusqlite::Result<()> {
    let sql: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='client_goals'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let Some(sql) = sql else {
        return Ok(());
    };
    if sql.contains("'dexa_lean_mass'") && sql.contains("tolerance_percent") {
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = (|| -> rusqlite::Result<()> {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "
            CREATE TABLE client_goals_new (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_id  INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
                client_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                created_by    INTEGER REFERENCES users(id) ON DELETE SET NULL,
                title         TEXT NOT NULL,
                category      TEXT NOT NULL DEFAULT 'custom'
                              CHECK(category IN ('strength', 'body', 'habit', 'custom')),
                metric_type   TEXT NOT NULL
                              CHECK(metric_type IN ('exercise_max_weight', 'exercise_e1rm', 'exercise_1rm', 'exercise_nrm',
                                                    'exercise_volume', 'exercise_reps', 'body_weight', 'body_fat',
                                                    'dexa_lean_mass', 'dexa_fat_mass', 'dexa_vat', 'dexa_bone_density',
                                                    'custom')),
                exercise_id   INTEGER REFERENCES exercises(id) ON DELETE SET NULL,
                exercise_name TEXT,
                rep_target    INTEGER,
                start_value   REAL,
                target_value  REAL,
                range_low     REAL,
                range_high    REAL,
                tolerance_percent REAL NOT NULL DEFAULT 10,
                unit          TEXT,
                start_date    TEXT,
                target_date   TEXT,
                status        TEXT NOT NULL DEFAULT 'active'
                              CHECK(status IN ('active', 'completed', 'abandoned', 'archived')),
                completed_at  TEXT,
                achieved_value REAL,
                notes         TEXT,
                created_at    TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at    TEXT NOT NULL DEFAULT (datetime('now'))
            );
            INSERT INTO client_goals_new (id, workspace_id, client_id, created_by, title, category, metric_type,
                exercise_id, exercise_name, rep_target, start_value, target_value, range_low, range_high,
                tolerance_percent, unit, start_date, target_date, status, completed_at, achieved_value, notes,
                created_at, updated_at)
            SELECT id, workspace_id, client_id, created_by, title, category, metric_type,
                exercise_id, exercise_name, rep_target, start_value, target_value, range_low, range_high,
                tolerance_percent, unit, start_date, target_date, status, completed_at, achieved_value, notes,
                created_at, updated_at FROM client_goals;
            DROP TABLE client_goals;
            ALTER TABLE client_goals_new RENAME TO client_goals;
            CREATE INDEX IF NOT EXISTS idx_client_goals_client ON client_goals (client_id, status, id);
            CREATE INDEX IF NOT EXISTS idx_client_goals_workspace ON client_goals (workspace_id, client_id, status);
            ",
        )?;
        tx.commit()
    })();
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    result
}

/// Workspaces + membership model. Identity lives on users; coaching roles live
/// on workspace_members. Also backfills legacy users/trainer_clients data.
fn migrate_workspaces(conn: &mut Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS workspaces (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            name       TEXT NOT NULL,
            kind       TEXT NOT NULL DEFAULT 'personal'
                        CHECK(kind IN ('personal', 'coaching', 'gym')),
            owner_id   INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            review_scope TEXT NOT NULL DEFAULT 'all'
                        CHECK(review_scope IN ('all', 'coach_only', 'self_only')),
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_workspaces_owner ON workspaces (owner_id);

        CREATE TABLE IF NOT EXISTS workspace_members (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id    INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            user_id         INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            role            TEXT NOT NULL CHECK(role IN ('owner', 'coach', 'client')),
            status          TEXT NOT NULL DEFAULT 'active'
                            CHECK(status IN ('pending', 'active', 'ended', 'declined')),
            calendar_shared INTEGER NOT NULL DEFAULT 0,
            invited_by      INTEGER REFERENCES users(id) ON DELETE SET NULL,
            created_at      TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE(workspace_id, user_id)
        );
        CREATE INDEX IF NOT EXISTS idx_workspace_members_user ON workspace_members (user_id, status);
        CREATE INDEX IF NOT EXISTS idx_workspace_members_workspace ON workspace_members (workspace_id, role, status);
        ",
    )?;

    if !has_column(conn, "workspaces", "review_scope")? {
        conn.execute_batch(
            "ALTER TABLE workspaces ADD COLUMN review_scope TEXT NOT NULL DEFAULT 'all'
             CHECK(review_scope IN ('all', 'coach_only', 'self_only'));",
        )?;
    }
    if !has_column(conn, "workout_assignments", "workspace_id")? {
        conn.execute_batch(
            "ALTER TABLE workout_assignments ADD COLUMN workspace_id INTEGER REFERENCES workspaces(id) ON DELETE SET NULL;",
        )?;
    }
    if !has_column(conn, "workout_templates", "workspace_id")? {
        conn.execute_batch(
            "ALTER TABLE workout_templates ADD COLUMN workspace_id INTEGER REFERENCES workspaces(id) ON DELETE SET NULL;",
        )?;
    }

    let tx = conn.transaction()?;

    // 1. Personal workspace for every user.
    let users: Vec<(i64, String)> = {
        let mut stmt = tx.prepare("SELECT id, name FROM users ORDER BY id")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for (user_id, name) in &users {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM workspaces WHERE owner_id = ?1 AND kind = 'personal' LIMIT 1",
                [user_id],
                |row| row.get(0),
            )
            .optional()?;
        let workspace_id = match existing {
            Some(id) => id,
            None => {
                tx.execute(
                    "INSERT INTO workspaces (name, kind, owner_id) VALUES (?1, 'personal', ?2)",
                    (format!("{name}'s Log"), user_id),
                )?;
                tx.last_insert_rowid()
            }
        };
        tx.execute(
            "INSERT OR IGNORE INTO workspace_members (workspace_id, user_id, role, status)
             VALUES (?1, ?2, 'owner', 'active')",
            (workspace_id, user_id),
        )?;
    }

    // 2. Coaching workspaces are created only for legacy trainers who actually
    //    had clients (on demand while migrating links below). Plain trainer-role
    //    users who never coached keep only their personal log.
    let mut coaching_workspaces: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();

    // 3. Migrate legacy trainer_clients links into workspace memberships.
    let links: Vec<(i64, i64, String, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT trainer_id, client_id, status, calendar_shared FROM trainer_clients ORDER BY id",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get::<_, i64>(3)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for (trainer_id, client_id, status, calendar_shared) in links {
        let workspace_id = ensure_legacy_coaching_workspace(&tx, trainer_id, &mut coaching_workspaces)?;
        tx.execute(
            "INSERT INTO workspace_members (workspace_id, user_id, role, status, calendar_shared)
             VALUES (?1, ?2, 'client', ?3, ?4)
             ON CONFLICT(workspace_id, user_id) DO UPDATE SET
                 role = 'client',
                 status = excluded.status,
                 calendar_shared = excluded.calendar_shared",
            (workspace_id, client_id, &status, calendar_shared),
        )?;
    }

    // 4. Attach legacy trainer-owned templates to their coaching workspace.
    for (trainer_id, workspace_id) in &coaching_workspaces {
        tx.execute(
            "UPDATE workout_templates SET workspace_id = ?1
             WHERE user_id = ?2 AND is_builtin = 0 AND workspace_id IS NULL",
            (workspace_id, trainer_id),
        )?;
    }

    // 5. Attach legacy assignments to the trainer's coaching workspace.
    let assignment_trainers: Vec<(i64, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT id, trainer_id FROM workout_assignments WHERE workspace_id IS NULL ORDER BY id",
        )?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for (assignment_id, trainer_id) in assignment_trainers {
        let workspace_id = ensure_legacy_coaching_workspace(&tx, trainer_id, &mut coaching_workspaces)?;
        tx.execute(
            "UPDATE workout_assignments SET workspace_id = ?1 WHERE id = ?2",
            (workspace_id, assignment_id),
        )?;
    }

    tx.commit()
}

/// Allow the 'declined' membership status (distinct from ended) for invite history
/// and client-side "accept again". Rebuilds the table because SQLite cannot alter CHECKs.
fn migrate_workspace_member_declined(conn: &mut Connection) -> rusqlite::Result<()> {
    let table_sql: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'workspace_members'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let Some(table_sql) = table_sql else {
        return Ok(());
    };
    if table_sql.contains("'declined'") {
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = (|| -> rusqlite::Result<()> {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "
            CREATE TABLE workspace_members_new (
                id              INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_id    INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
                user_id         INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                role            TEXT NOT NULL CHECK(role IN ('owner', 'coach', 'client')),
                status          TEXT NOT NULL DEFAULT 'active'
                                CHECK(status IN ('pending', 'active', 'ended', 'declined')),
                calendar_shared INTEGER NOT NULL DEFAULT 0,
                invited_by      INTEGER REFERENCES users(id) ON DELETE SET NULL,
                created_at      TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(workspace_id, user_id)
            );
            INSERT INTO workspace_members_new (id, workspace_id, user_id, role, status, calendar_shared, invited_by, created_at)
                SELECT id, workspace_id, user_id, role, status, calendar_shared, invited_by, created_at FROM workspace_members;
            DROP TABLE workspace_members;
            ALTER TABLE workspace_members_new RENAME TO workspace_members;
            CREATE INDEX IF NOT EXISTS idx_workspace_members_user ON workspace_members (user_id, status);
            CREATE INDEX IF NOT EXISTS idx_workspace_members_workspace ON workspace_members (workspace_id, role, status);
            ",
        )?;
        tx.commit()
    })();
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    result
}

fn ensure_legacy_coaching_workspace(
    tx: &rusqlite::Transaction<'_>,
    trainer_id: i64,
    cache: &mut std::collections::HashMap<i64, i64>,
) -> rusqlite::Result<i64> {
    if let Some(id) = cache.get(&trainer_id) {
        return Ok(*id);
    }
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM workspaces WHERE owner_id = ?1 AND kind IN ('coaching', 'gym') ORDER BY id LIMIT 1",
            [trainer_id],
            |row| row.get(0),
        )
        .optional()?;
    let workspace_id = match existing {
        Some(id) => id,
        None => {
            let name: String = tx.query_row(
                "SELECT name FROM users WHERE id = ?1",
                [trainer_id],
                |row| row.get(0),
            )?;
            tx.execute(
                "INSERT INTO workspaces (name, kind, owner_id) VALUES (?1, 'coaching', ?2)",
                (format!("{name}'s Coaching"), trainer_id),
            )?;
            tx.last_insert_rowid()
        }
    };
    tx.execute(
        "INSERT OR IGNORE INTO workspace_members (workspace_id, user_id, role, status)
         VALUES (?1, ?2, 'owner', 'active')",
        (workspace_id, trainer_id),
    )?;
    cache.insert(trainer_id, workspace_id);
    Ok(workspace_id)
}

/// Readiness/goal columns, template tables, and built-in starter templates.
/// Idempotent: safe on fresh and existing databases.

/// Template/program builder metadata + per-exercise prescription fields.
fn migrate_program_builder(conn: &Connection) -> rusqlite::Result<()> {
    for (col, decl) in [
        ("description", "TEXT NOT NULL DEFAULT ''"),
        ("duration_min", "INTEGER"),
        ("level", "TEXT NOT NULL DEFAULT ''"),
        ("tags", "TEXT NOT NULL DEFAULT ''"),
    ] {
        if !has_column(conn, "workout_templates", col)? {
            conn.execute_batch(&format!(
                "ALTER TABLE workout_templates ADD COLUMN {col} {decl};"
            ))?;
        }
    }
    for (col, decl) in [
        ("target_reps", "TEXT NOT NULL DEFAULT ''"),
        ("rest_sec", "INTEGER"),
        ("target_weight", "TEXT NOT NULL DEFAULT ''"),
        ("notes", "TEXT NOT NULL DEFAULT ''"),
        ("superset_group", "INTEGER"),
    ] {
        if !has_column(conn, "template_blocks", col)? {
            conn.execute_batch(&format!(
                "ALTER TABLE template_blocks ADD COLUMN {col} {decl};"
            ))?;
        }
    }
    Ok(())
}


/// Multi-week programs: Program -> Week -> Day -> Template.
fn migrate_programs_v2(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS programs (
            id             INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id   INTEGER REFERENCES workspaces(id) ON DELETE CASCADE,
            trainer_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            name           TEXT NOT NULL,
            description    TEXT NOT NULL DEFAULT '',
            goal           TEXT NOT NULL DEFAULT 'custom',
            level          TEXT NOT NULL DEFAULT '',
            duration_weeks INTEGER NOT NULL DEFAULT 1 CHECK(duration_weeks >= 1 AND duration_weeks <= 104),
            tags           TEXT NOT NULL DEFAULT '',
            created_at     TEXT NOT NULL DEFAULT (datetime('now')),
            archived_at    TEXT
        );
        CREATE TABLE IF NOT EXISTS program_weeks (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            program_id  INTEGER NOT NULL REFERENCES programs(id) ON DELETE CASCADE,
            week_number INTEGER NOT NULL,
            title       TEXT NOT NULL DEFAULT '',
            phase       TEXT NOT NULL DEFAULT '',
            notes       TEXT NOT NULL DEFAULT '',
            UNIQUE(program_id, week_number)
        );
        CREATE TABLE IF NOT EXISTS program_days (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            week_id     INTEGER NOT NULL REFERENCES program_weeks(id) ON DELETE CASCADE,
            day_of_week INTEGER NOT NULL CHECK(day_of_week >= 0 AND day_of_week <= 6),
            template_id INTEGER REFERENCES workout_templates(id) ON DELETE SET NULL,
            notes       TEXT NOT NULL DEFAULT '',
            sort_order  INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_program_weeks_program ON program_weeks(program_id, week_number);
        CREATE INDEX IF NOT EXISTS idx_program_days_week ON program_days(week_id, sort_order);
        CREATE INDEX IF NOT EXISTS idx_programs_trainer ON programs(trainer_id, archived_at);
        CREATE INDEX IF NOT EXISTS idx_programs_workspace ON programs(workspace_id, archived_at);
        ",
    )?;
    if !has_column(conn, "workout_assignments", "program_id")? {
        conn.execute_batch("ALTER TABLE workout_assignments ADD COLUMN program_id INTEGER;")?;
    }
    if !has_column(conn, "workout_assignments", "program_day_id")? {
        conn.execute_batch("ALTER TABLE workout_assignments ADD COLUMN program_day_id INTEGER;")?;
    }
    Ok(())
}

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
    if !has_column(conn, "auth_sessions", "last_seen_at")? {
        conn.execute_batch(
            "ALTER TABLE auth_sessions ADD COLUMN last_seen_at TEXT;
             UPDATE auth_sessions SET last_seen_at = created_at WHERE last_seen_at IS NULL;",
        )?;
    }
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
    if !has_column(conn, "users", "cancel_cutoff_hours")? {
        conn.execute_batch(
            "ALTER TABLE users ADD COLUMN cancel_cutoff_hours INTEGER NOT NULL DEFAULT 24;",
        )?;
    }
    if !has_column(conn, "users", "advance_booking_days")? {
        conn.execute_batch(
            "ALTER TABLE users ADD COLUMN advance_booking_days INTEGER NOT NULL DEFAULT 365;",
        )?;
    }
    if !has_column(conn, "users", "timezone")? {
        conn.execute_batch(
            "ALTER TABLE users ADD COLUMN timezone TEXT NOT NULL DEFAULT '';",
        )?;
    }
    if !has_column(conn, "users", "currency")? {
        conn.execute_batch(
            "ALTER TABLE users ADD COLUMN currency TEXT NOT NULL DEFAULT 'USD';",
        )?;
    }
    if !has_column(conn, "users", "theme")? {
        conn.execute_batch(
            "ALTER TABLE users ADD COLUMN theme TEXT NOT NULL DEFAULT 'slate';",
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
