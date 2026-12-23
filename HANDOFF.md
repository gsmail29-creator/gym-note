# GymNote Handoff

**Last commit:** `b65d6d3` on `main` (`feat: mobile PWA, swipeable day carousel, drag-drop reorder, offline sync, and local Whisper voice logging`)

**Working tree:** large uncommitted feature set (see §4). Nothing staged/committed yet.

---

## 1. Architecture & Key Files

- **Rust Backend (`src/`):**
  - [src/main.rs](src/main.rs): Serves `web/dist` automatically when present (configurable via `GYM_NOTE_DB`, `GYM_NOTE_PORT`, `GYM_NOTE_WEB_DIR`), listening on `0.0.0.0:3000`. Video uploads stored under `GYM_NOTE_UPLOAD_DIR` (default `uploads/videos`).
  - [src/db.rs](src/db.rs): SQLite schema + migrations. `migrate_blocks_archive` runs **after** table creation (fresh-DB fix). New migrations: `migrate_blocks_superset`, `migrate_sets_type`, `migrate_sets_video`, trainer coaching tables (links, assignments, session comments/review).
  - [src/lib.rs](src/lib.rs): Axum API routes including:
    - `PATCH /api/sessions/{id}`: supports clearing `goal` (`""`) and readiness scores (`0`), plus post-workout fields (`post_rpe`, `post_feeling`, `duration_seconds`, `finished_at`).
    - `POST /api/sessions/{id}/reset`: clears logged sets/checkmarks/notes, check-in readiness/goal, and post-workout checkout while keeping exercise blocks and set rows.
    - `PATCH /api/blocks/{id}`: supports `sort_order` reordering and `superset_group` (normalized uppercase, max 4 chars; `""` clears).
    - `PATCH` & `DELETE /api/sets/{id}`: supports `set_number` reordering, `set_type` (`working` | `warmup` | `drop` | `failure`), and set deletion with automatic `1..N` renumbering.
    - `GET/POST/DELETE /api/sets/{id}/video`: per-set video upload/download/delete (100 MB limit, auth-checked, served with range support).
    - Session responses include `pr_best` per block (best weight, Epley e1RM, best volume from prior non-warmup completed sets).
    - `POST /api/voice/transcribe`: proxies audio to local Whisper (`GYM_NOTE_WHISPER_ADDR`, default `127.0.0.1:3001`).
    - Trainer coaching endpoints:
      - `GET/POST /api/trainer/clients`: trainer roster (with `last_session_date`, `total_sessions`, `unreviewed_sessions`, `sessions_this_week`) and invite a client by email.
      - `GET /api/coach-links`: current user's trainer links (pending/active/ended).
      - `POST /api/trainer-clients/{id}/{accept|decline|end}`: client accepts/declines or either side ends a link.
      - `GET/POST /api/assignments`, `PATCH/DELETE /api/assignments/{id}`: assign a template to a client by specific date or repeating weekday (`start_date`/`end_date`), with completion tracking (`completed_session_id`/`completed_at`).
      - `GET/POST /api/sessions/{id}/comments`, `PATCH/DELETE /api/session-comments/{id}`, `PATCH /api/sessions/{id}/review`: session feedback thread and reviewed/unreviewed workflow.
      - Earlier trainer APIs also present/tested: users & trainer-client links, trainer plans, subscriptions/supervised quota, scheduling (slots, bookings, approvals, recurring generation).
  - [src/db.rs](src/db.rs) schema also tracks users/roles, sessions, templates, plans, subscriptions, schedule slots/bookings.

- **Frontend (`web/`):**
  - [web/vite.config.ts](web/vite.config.ts): `vite-plugin-pwa` manifest + service worker (`devOptions.enabled: false`), `allowedHosts: true` for Cloudflare Tunnel, `/api` proxy to `127.0.0.1:3000`.
  - [web/src/offline.ts](web/src/offline.ts): `localStorage` cache (`gymnote:cache:v1:<userId>`) + mutation outbox (`gymnote:outbox:v1`) with auto-flush on `online` / focus / 10s sync.
  - [web/src/App.tsx](web/src/App.tsx) & [web/src/styles.css](web/src/styles.css):
    - Mobile-first layout (`16px` inputs to prevent iOS zoom, single-row sets grid, progressive-disclosure per-set & exercise notes).
    - Topbar compact timer chips (`⏱` Session, `⏳` Rest) with popovers.
    - 3-panel GPU paper-slide day carousel (`[Yesterday | Today | Tomorrow]`), centered date stepper, directional `← Today` / `Today →`, pull-to-refresh (`↻`), and 10s background sync.
    - Pre-session check-in editor, gentle check-in + auto-start timer prompt on first log, past/future edit warning banners, `Finish Workout` + post-workout checkout modal, and overtime (`warnMinutes`) prompt.
    - Press-and-hold marching-ants edit mode on exercise cards (click/tap outside saves & exits), pointer drag-and-drop reordering for both exercise cards and set rows with edge auto-scroll.
    - Superset grouping UI (`A1`/`A2` labels, group picker) and per-set type badges/selector (`working`/`warmup`/`drop`/`failure`) with warmup-set generation.
    - PR celebration banner/toast (weight, e1RM, volume PRs) and finish-workout PR summary.
    - Per-set video attach/record/preview.
    - Session reset action.
    - Floating `🎤` voice-log button with `MediaRecorder` + auto-silence detection + exercise soft-selection; expanded commands: `log`, `multi_log`, `add_sets`, `delta`, `same`, `done`, `delete`, `note`, `exercise_note`, `set_type`, `rest` (start/pause/reset), `switch` (next/prev), `encourage`; handles hundreds/ordinals/decimals.
    - Trainer-centric views (current active work):
      - Trainer nav when `role === "trainer"`: Clients, Programs, Today, Templates, History & Stats, Exercises (default screen = Clients).
      - `TrainerClientsScreen`: roster grouped Pending/Active/Ended, add client by email, search, per-client stats and unreviewed badge, End coaching action, Open client.
      - `TrainerClientScreen` tabs: **Overview** (stats + recent sessions + assignment counts), **Sessions** (full `SessionView` read/write + `SessionFeedbackPanel`), **Stats & History** (`HistoryScreen` scoped to client), **Program** (`ClientProgramPanel` assignment CRUD); header `+ Start session` launches `PreSessionWizard` for the client.
      - `TrainerProgramsScreen`: custom template CRUD (name, goal, ordered blocks with exercise/sets/type).
      - `SessionFeedbackPanel`: comment thread with Coach badge, add/edit/delete comments, mark reviewed/unreviewed.
      - Client side: pending/active coach links banner (`accept`/`decline`/`end`), assigned workouts shown on day view, feedback panel on own sessions.
      - Settings modal has a role toggle ("Trainer mode" Enable/Disable via `PATCH /api/me`).
  - [web/src/api.ts](web/src/api.ts): mirrors new types (`SetType`, `ExercisePrBest`, `superset_group`, `set_type`, `has_video`, `RosterClient`, `CoachLink`, `Assignment`, `SessionFeedback`, etc.) and endpoints (`resetSession`, `uploadSetVideo`, `deleteSetVideo`, trainer roster/links, assignments, comments/review).
- **Local Whisper Server (`scripts/`):**
  - [scripts/whisper_server.py](scripts/whisper_server.py): Persistent HTTP server on `127.0.0.1:3001` using `faster-whisper` (`base.en`, `cpu`, `int8`, `av==15.1.0` in `~/.local/share/gym-note-whisper`).
- **Systemd user services + helper scripts (`scripts/`, untracked):**
  - [scripts/systemd/gymnote-backend.service](scripts/systemd/gymnote-backend.service), [scripts/systemd/gymnote-tunnel.service](scripts/systemd/gymnote-tunnel.service)
  - [scripts/install-systemd-user.sh](scripts/install-systemd-user.sh), [scripts/restart-server.sh](scripts/restart-server.sh) (cargo build + restart backend), [scripts/restart-frontend.sh](scripts/restart-frontend.sh) (npm build into `web/dist`), [scripts/tunnel-url.sh](scripts/tunnel-url.sh), [scripts/systemd-user.md](scripts/systemd-user.md).

---

## 2. Running the Stack Locally

Current machine state (last verified): backend runs via `gymnote-backend.service` on port `3000` (latest binary), Vite dev server runs on `127.0.0.1:5173`, Cloudflare tunnel via `gymnote-tunnel.service`.

1. **Backend:** `./scripts/restart-server.sh` (or `cargo run` when not using systemd). If the service crash-loops with `AddrInUse`, kill any manually started `./target/debug/gym_note` holding port 3000, then `systemctl --user restart gymnote-backend.service`.
2. **Frontend dev (HMR):** `cd /home/gaurav/gym-note/web && npm run dev` → http://localhost:5173
3. **Production frontend served by backend:** `./scripts/restart-frontend.sh` (builds `web/dist`; no backend restart needed) → http://localhost:3000
4. **Whisper server (optional, for `🎤` voice logging):**
   ```bash
   ~/.local/share/gym-note-whisper/bin/python /home/gaurav/gym-note/scripts/whisper_server.py
   ```
5. **Public HTTPS share:** `./scripts/tunnel-url.sh` prints the current Cloudflare quick tunnel URL (or run `~/.local/bin/cloudflared tunnel --url http://127.0.0.1:3000`).
6. **Keep laptop awake while hosting:**
   ```bash
   systemd-inhibit --what=idle:sleep --why="GymNote tunnel" sleep 10800
   ```

**Seeing trainer views:** sign in → click name pill (top-right) → Settings → Trainer mode → Enable. Nav switches to Clients/Programs. Add a client by email; log in as that account to accept the coach request. (Note: current toggle mutates `users.role`; a separate workspace switch would be more standard.)

---

## 3. Known Issues / Next Steps

- **`cargo test` status:** 79 passed, 1 failed (`session_with_readiness_goal_and_template` at `tests/api_integration.rs:4106` still asserts `readiness_mood: 0` → 400, but `update_session` now treats `0` as "clear" → 200). Update the test to the new clearing contract and add explicit clear-case assertions.
- **No integration tests yet** for the new trainer coaching endpoints: `/api/trainer/clients`, `/api/coach-links`, `/api/trainer-clients/{id}/{action}`, `/api/assignments*`, `/api/sessions/{id}/comments`, `/api/session-comments/{id}`, `/api/sessions/{id}/review`. Add coverage (auth, ownership/active-link enforcement, validation, completion linking).
- **Frontend verification:** `npm --prefix web run build` passes (`tsc --noEmit` + vite build).
- **Trainer UX refactor idea:** replace the Settings role toggle with an explicit workspace/coach view and a dashboard/inbox home (unreviewed sessions, pending invites, today's clients); keep ability to train yourself and coach simultaneously.
- **Uncommitted work:** §4 changes are not committed. Update/verify end-to-end smoke test before committing.
- **24/7 Cloud Hosting:** repo is ready for single-binary VM deploy (Google Cloud `e2-micro` Always Free / Fly.io with persistent volume for `gym-note.db` + `uploads/`), or local via `cloudflared` / Tailscale Funnel.
- **Uploads persistence:** `uploads/` is gitignored; back it up/persist on deploy.
- **Note:** `HANDOFF.md`, `.geminiignore`s, and `scripts/` helpers are untracked; keep or remove before future commits as preferred.

---

## 4. Uncommitted Changes Summary

Modified: `.gitignore`, `src/db.rs`, `src/lib.rs`, `tests/api_integration.rs`, `web/.geminiignore`, `web/src/App.tsx`, `web/src/api.ts`, `web/src/styles.css`.
Untracked: `.geminiignore`, `HANDOFF.md`, `scripts/` (systemd/restart/tunnel helpers).

Added features:
- **Trainer-centric views:** trainer roster + invite flow, coach-link acceptance/ending, client detail with Overview/Sessions/Stats & History/Program tabs, assignment CRUD (specific date or repeating weekday), custom program/template builder, session feedback comments + reviewed tracking, client-side coach requests and assigned-workout display.
- **Trainer backend:** roster/coach-links/assignments/comments/review routes + tables/migrations.
- Superset grouping on blocks (schema, API, UI labels/picker).
- Set types (`working`/`warmup`/`drop`/`failure`) with UI badges/selector and warmup-set generation.
- Exercise PR tracking (`pr_best` in responses, PR detection/celebration, finish summary).
- Per-set video upload/download/delete with auth + filesystem storage under `uploads/videos`.
- Session reset endpoint + UI action.
- Expanded voice command parser and encouragement replies.
- Fresh-DB migration ordering fix plus new column migrations.
- Systemd user service files + helper scripts.
