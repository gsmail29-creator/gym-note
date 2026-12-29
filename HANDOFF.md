# GymNote Handoff

**Last commit:** `ba99ee5` on `main` — `feat: session-linked trainer notes, richer chart overlays, notification deep links and scanner blocking` (previous: `4cfd54d`).

**Working tree:** clean. §8/§9 and consistency/check-in work were committed in `0f2572c`/`0701d46`/`4cfd54d`; this commit adds session-linked notes, chart overlays, notification deep links and scanner blocking. See §11.

**Verification (last run):**
- `cargo test` → **117 passed, 0 failed**
- `npm --prefix web run build` → passes
- DB: 52 tables, 297 exercises, 297 with description/cues/equipment, 614 free-exercise-db demo image links, 17 templates, 3 multi-week programs, 126 workout assignments.

**Design docs:** `.kiro/HIGH_LEVEL_DESIGN.md` + `.kiro/designs/<area>.md` (low-level designs). See `.kiro/README.md`.

---

## 1. Architecture & Key Files

- **Rust Backend (`src/`):**
  - [src/main.rs](src/main.rs): serves `web/dist`; env `GYM_NOTE_DB`, `GYM_NOTE_PORT`, `GYM_NOTE_WEB_DIR`; listens `0.0.0.0:3000`; `GYM_NOTE_EXERCISE_MEDIA_DIR` (default `uploads/exercises`) served at `/exercise-images`.
  - [src/db.rs](src/db.rs): SQLite schema + idempotent migrations. 52 tables. Key recent migrations: `migrate_user_settings` (timezone/currency/theme), `migrate_billing_v2` (tax/invoice line items/seller snapshot), `migrate_workspaces`, `migrate_exercises_v2` (aliases, duplicate merges, block source names), `migrate_exercises_context` (context/favorites/media/equipment + starter text), `migrate_program_builder` (template metadata + block prescription fields).
  - [src/lib.rs](src/lib.rs): Axum routes; auth cookie/Bearer, 30-min idle timeout, invite-only signup, rate limits.
    - **Workspaces/coaching:** workspace CRUD/members/roster, dashboard/reviews, client profile tabs, goals/milestones, item/session comments, grading/feedback share, notifications/web push.
    - **Scheduling:** working hours → auto slots, spots/group capacity, recurring series, trainer slots/bookings, cutoffs/advance window, UTC storage + per-user IANA timezone localization, FullCalendar v7.
    - **Billing:** offline-first subscription cycles/invoices; Business & tax settings (business name/email/phone/address, tax label/rate/inclusive/number); subscription/manual invoice generation with line items, discounts, tax snapshot, seller snapshot; tax-inclusive/exclusive calc; apply-tax-to-open endpoint (`/api/trainer/invoices/apply-tax`, UI disabled when no open invoices need changes); standard HTML invoice document `/api/invoices/{id}/html`; partial/offline payments, waterfall allocation, unapplied credit auto-applied on payment/invoice creation + startup backfill (`apply_client_credit`); trainer credit endpoint kept as safety; Stripe backend dormant.
    - **Exercises:** library CRUD with ownership (`created_by`), context fields (`description`, `cues`, `keywords`, `secondary_muscles`), favorites (`user_exercise_favorites`), `exercise_aliases` + normalized/compact matching, `exercise_media` (local demo images at `/exercise-images/flat/...` or external demo links), detail endpoint with personal usage history (sessions/last performed/best set), context-aware token search with relevance ranking (name > alias > keywords > context), equipment filter, favorites filter; alias-aware duplicate guard; `blocks.source_exercise_name` provenance.
    - **Templates/Programs:** templates with metadata (`description`, `duration_min`, `level`, `tags`, `archived_at`, computed `assigned_count`), blocks with `default_sets`, `block_type`, `target_reps`, `rest_sec`, `target_weight`, `notes`, `superset_group`; exercise library picker; duplicate/archive/preview; assign endpoint (`/api/assignments`) reused from Programs UI for one/many clients by date or weekday range; client-context builder loads client goals/notes/sessions and saves a **separate template copy** (`POST /api/templates`).
    - **Other:** sessions/blocks/sets/PR/last-time/videos/reset/copy/archive, stats, TrainHeroic CSV import (`import_trainheroic_parse`/`batch` with alias/normalized exercise resolution), Whisper transcribe proxy, legacy endpoints remain.
- **Frontend (`web/`):**
  - `vite.config.ts`: React + Vite PWA (autoUpdate, Workbox, `push-sw.js`, `/api` proxy, allowedHosts).
  - `src/offline.ts`: localStorage cache + mutation outbox.
  - `src/App.tsx` / `src/styles.css`:
    - Mobile-first responsive UI; fluid wide layout (`max-width: clamp(1040px, 88vw, 1800px)`), fixed settings 960/invoice 1000 caps; no horizontal overflow at 390–2560.
    - **8 themes** stored in `users.theme`: Slate (default), Warm, Nordic, Rosé Pine, Everforest, Dark, Catppuccin, Tokyo Night. Semantic CSS tokens + theme blocks; FullCalendar `--fc-classic-*` palette mapped to tokens; print forces light invoice colors; Settings → Color scheme swatch picker (persisted via `PATCH /api/auth/me`).
    - **Accessibility:** focus-visible outlines, skip link, reduced-motion support, touch targets, ARIA labels on controls/modals/menus.
    - Navigation: Settings lives in top-right user dropdown (Account, Settings, Admin, Log out) — removed from left nav; Currency lives in Business → Business & tax settings; personal nav Today/Sessions/Templates/History & Stats/Exercises/Billing; coach nav Dashboard/Clients/Invites/Reviews/Calendar/Programs/Business/Exercises.
    - **Programs UI:** generic template library (workspace goals card removed), card metadata/badges/Assigned count, Preview/Duplicate/Assign/Archive overflow; metadata + block prescription editor modal; searchable exercise picker modal; Assign modal (multi-client, specific date or weekly range); “Design for client” and “Customize for client” with client context panel (active goals + Add, recent notes, recent sessions); saves as separate template copy named `<Template> — <Client>`.
    - **Exercises UI:** card grid with equipment grouping (`Equipment not set` section at bottom), favorites, filters, context-aware debounced search, detail modal (RepDB/free-exercise-db demo photos + demo/attribution notes, description, numbered cues list, keywords, usage history, edit/delete owned custom), custom exercise modal with context fields.
    - **Billing/invoices:** standard invoice document page + HTML download/print (prints clean server-rendered invoice via hidden iframe; print CSS isolated/always light), Business & tax settings, client billing tab, invoices tabs, payments/unapplied credit list (auto-apply message), tax override fields on ad-hoc invoice forms.
    - Invites page split into **Pending invites** and **Invite history** (row shows inviter).
    - Other: reviews, sessions, calendars, notifications bell, voice FAB, offline banner, mobile carousel, goals, etc.
  - **Exercise data scripts:** `scripts/import_free_exercise_db.py` (public-domain text; optional demo-only hotlinked photos; flags: `--fill-fuzzy-context`, `--reset-fuzzy-context`) and `scripts/import_repdb.py` (RepDB free tier text + local 512px WebP images with attribution; currently RepDB in-app media is switched off in favor of free-exercise-db demo photos).
- **Systemd helpers (`scripts/`):** `gymnote-backend.service`, `gymnote-tunnel.service`, `install-systemd-user.sh`, `restart-server.sh`, `restart-frontend.sh`, `tunnel-url.sh`, `systemd-user.md`.
- **Hosting/deploy (`scripts/`, added in `cd0716d`):** `setup-gymnote-host.sh` (Ubuntu x86_64/ARM host provisioning: user, `/opt/gymnote`, native release build, systemd units, optional Tailscale/Funnel; `GYMNOTE_IDLE_GUARD=0` skips the idle-guard timer), `deploy-to-minipc.sh` (laptop → mini PC: build web locally, sync, build Rust on host, install + restart; `--with-data` snapshots DB/uploads; fast update when already installed, `--full` re-provisions), `deploy-to-vm.sh` (laptop → host tar deploy, optional `--with-data`), `backup-gymnote.sh` (SQLite `.backup` + integrity check + optional AES-256 encryption + optional rclone offsite + retention), `idle-guard-gymnote.sh` (Oracle idle-reclamation guard: `/api/health` + CPU/memory burst), `scripts/systemd/gymnote.service`, `gymnote-backup.{service,timer}`, `gymnote-idle-guard.{service,timer}`.
- **Health endpoint:** `GET /api/health` (unauthenticated) returns `{status, db}`; test `health_endpoint_reports_ok_without_auth`.
- **Uploads:** `uploads/` ignored by git; current demo exercise images in `uploads/exercises/flat/` (RepDB unused after switching back); session set videos in `uploads/videos`; progress photos in `uploads/photos`.

---

## 2. Running Locally

1. Backend: `./scripts/restart-server.sh` (build + restart systemd). If `AddrInUse`, kill stray `target/debug/gym_note`.
2. Frontend prod: `./scripts/restart-frontend.sh` (builds `web/dist`; backend serves it).
3. Frontend dev: `cd web && npm run dev` → `:5173`.
4. Whisper (optional): `~/.local/share/gym-note-whisper/bin/python scripts/whisper_server.py`.
5. Public tunnel: `./scripts/tunnel-url.sh`; keep awake with `systemd-inhibit --what=idle:sleep --why="GymNote tunnel" sleep 10800`.

**Test accounts (local DB):** Test Trainer `trainer@test.local` / `password123` (admin, owns Test Trainer's Log + Test Trainer's Coaching); Test Client `client@test.local` / `password123`; demo clients `@demo.local` (Alice/Bob/Priya/Marcus active, Eva/Sofia pending, Zoe ended); Coach Alex `alex@demo.local` separate coaching workspace with Test Client as shared client. Trainers' themes default `slate`; timezones `America/Denver` / currency `CAD` (trainer) / `USD` others. Exercises library currently **297 rows** (duplicates merged; aliases preserved; all have equipment, descriptions, cues/instructions, and demo images; ~108 have precise free-exercise-db instructions, rest use closest fallback mappings).

---

## 3. Product Gap Analysis (updated)

Benchmarked against Trainerize/TrueCoach/TrainHeroic/Everfit/PT Distinction.

Done recently: workspaces, scheduling/timezones/recurring series/spots, Billing/Tax/invoices/standard invoice docs/partial payments/unapplied credit auto-apply, notifications/web push, client profiles/goals/notes/metrics/photos, session timeout, exercise context/favorites/detail/search ranking/media/dedupe/alias mapping, program template builder v1 (metadata/prescription/exercise picker/clone/archive/preview/assign/client-context separate copy), themes/accessibility/responsive wide layout.

Still missing / next:
1. **Programs v2:** core multi-week Program → Week → Day → Template structure, phases, week duplicate/reorder, session-style preview, multi-client assignment date generation done; still pending auto-progression/%1RM suggestions, editing program syncing existing assignments, program calendar view.
2. **Messaging:** no general coach↔client chat (only session/item comments and session-linked trainer notes); notifications now deep-link to the related session; notifications in-app+push only.
3. **Onboarding/intake:** no intake forms/PAR-Q/waivers/consent.
4. **Check-ins/nutrition:** body metrics/photos, weekly self check-ins and consistency scoring exist; still no scheduled coach-review check-in forms, habit/task tracking, nutrition/macros/meal plans.
5. **Payments:** offline-first cycles/invoices/tax/payments done; still missing trials/coupons, refunds/credit notes, proration, dunning, package credits, encrypted Stripe secrets, cancellation/offboarding flow, email delivery; Stripe dormant.
6. **Exercises:** real instructions for all are mapped approximations for niche variants; curated per-exercise media licensing decision pending (free-exercise-db images demo-only/unclear; RepDB free tier requires attribution/no dataset redistribution; Kinetic MIT offers text/YouTube links); substitutions, upload media per exercise, instructions editing for built-ins, exercise history per client from coach view.
7. **Scheduling polish:** drag-to-reschedule, external calendar sync, reminders, waitlist, location/video-call links, availability templates.
8. **Analytics/ops:** adherence %, churn/retention, revenue reports, payouts/commissions, granular roles, client reassignment, audit log; reports lightweight HTML/print.
9. **Branding/delivery:** custom logo/colors/domain, onboarding automation, program autoflows.
10. **Account/security:** email verification/password reset/2FA, GDPR export/delete, upload quotas/backups; push requires HTTPS and DB VAPID key.
11. **Mobile:** PWA web push over HTTPS works; no native app/background timers; offline editing limited to logging.
12. **DB/architecture (deferred):** single global `Arc<Mutex<Connection>>` serializes requests; plan WAL/pool/`spawn_blocking` or Postgres when multi-tenant concurrency arrives; use JSON columns for evolving context instead of new tables; prune legacy tables only via deprecation/telemetry (`trainer_clients`, `trainer_time_off`, `recurring_bookings`, `template_schedule`, etc.); dashboards/stats should use rollups/read models before scaling.

Priority suggestion: Programs v2 → messaging/chat → exercise media/licensing + instructions curation → check-ins/nutrition → payments/offboarding → calendar sync/analytics.

---

## 4. Session Timeout & Auth

- 30-min idle timeout: backend `auth_sessions.last_seen_at` checked/slid per request; frontend activity tracking + logout; test `idle_session_expires_after_30_minutes`.
- Auth: Argon2 passwords, HttpOnly cookie `gym_note_session` (SameSite=Lax, 30d) or Bearer, invite-only signup, admin signup requests.
- Themes persist in `users.theme` via `PATCH /api/auth/me` (`slate|warm|nord|dark|rose|everforest|catppuccin|tokyo`); validated in backend and test.

---

## 5. Known Issues / Next Steps

- **Programs v2 pending:** multi-week programs/phases/day scheduling; template copies currently stored as independent templates (no source link).
- **Exercise data cleanup:** `Calf Raise` block remains unmatched; instructions for fuzzy-matched variants are approximate; duplicate detection should continue reviewing descriptions/cues.
- **Exercise media licensing:** current popup photos hotlinked from free-exercise-db (README warns images not clearly public domain; flagged `demo_only=1`); RepDB free images were tried (local WebP + attribution) but visuals disliked; before production replace with owned/trainer media or clearly licensed source; YouTube embeds free but can show ads.
- **Legacy/compat endpoints:** `/api/trainer-clients*`, `/api/trainer/clients`, `/api/coach-links`, `/api/users`, `users.role` remain; decide keep/remove with deprecation plan.
- **Push delivery:** real push requires HTTPS tunnel + browser permission; no delivery tests.
- **Uploads persistence:** `uploads/` gitignored; back up/persist on deploy.
- **Invoice print:** uses hidden iframe of `/api/invoices/{id}/html` and print isolation; direct Ctrl+P forced light tokens.
- **24/7 hosting:** single binary + persistent volume for `gym-note.db` + `uploads/`. Decided target: **home mini PC** (Ubuntu x86_64) behind **Tailscale Funnel**; Oracle Always Free ARM VM / GCP `e2-micro` as fallback; see §10.

---

## 6. Latest Feature Summary (this commit, `ba99ee5`)

- **Session-linked trainer notes:** `trainer_client_notes.session_id` migration (`migrate_trainer_notes_session`); note create/list return `session_id` and validate the session belongs to the client; `ClientNotesPanel` can link a note to a session and open the linked session; note actions menu.
- **Charts/stats:** `ProgressionChart` and `ClientBodyTrendsChart` upgraded — `ChartPicker` (searchable metric/exercise picker with active-goal marker), persisted exercise/metric selection via `usePersistedString`, overlay toggles (goal line/band, pace line, projection, deadline, projected meet, milestones), goal summary/progress %, clickable point-detail popups with notes, key-date labels, show/hide recorded entries; "Ahead of pace" badge; growth/consistency panel polish; balanced trainer client header.
- **Goal pace:** `compute_goal_pace` now marks `off_pace` when the projected date is later than the target date even if the raw status was `on_pace`.
- **Notifications:** clicking a notification marks it read and deep-links to the linked session (coach workspace → Reviews; client → session on Today, fetching if needed).
- **Security:** `/api/auth/status` only exposes `needs_setup` to local/tailnet/private peer IPs; `block_scanner_probes` middleware returns 404 for common exploit/config probe paths and scraper user agents.
- **Tests:** 117 passing; web build passes.

### Earlier feature summary (`79d4ed4`/`4cfd54d`)
- Billing/Invoices: business/tax settings, invoice HTML page, tax overrides, credit auto-apply, partial payments.
- UI/themes: 8 persisted themes, accessibility/responsive wide layout, Settings in user dropdown, invites Pending/History.
- Exercises: 297 exercises with aliases/context/favorites/media/dedupe/ranked search; import scripts.
- Programs v1/v2: templates, multi-week programs, assignment sync, auto-progression/%1RM, calendar view, session-style previews.
- Client consistency/check-ins: self goals, session check-in extras, weekly check-ins, consistency metrics/heatmap; unified client session view, long-lived sessions, booking quota.


---

## 7. Programs v2 State (committed in `0f2572c`)

**Git:** committed in `0f2572c` (Programs v2), then extras in `0701d46`.

**Programs v2 (multi-week) — implemented:**
- DB migration `migrate_programs_v2`: tables `programs`, `program_weeks`, `program_days`; added `workout_assignments.program_id` / `program_day_id`.
- Backend routes: `GET/POST /api/programs`, `GET/PATCH/DELETE /api/programs/{id}`, `POST /api/programs/{id}/assign`.
  - Program fields: name/description/goal/level/duration_weeks/tags/workspace_id; weeks title/phase/notes; days weekday 0–6 (Mon=0), optional template_id, notes.
  - Assign: `client_ids`, `workspace_id`, `start_date`, `notes`; computes Monday of start week, generates `workout_assignments` for each scheduled day across weeks, skips duplicates, stores `program_id`/`program_day_id`, notes `"<Program> · Week N · <day note>"`; returns created/skipped.
- Programs page now has tabs **Multi-week programs** (default) and **Workout templates**:
  - Program cards: click/Enter opens preview; no inline buttons/menu. Preview modal: week pills + day pills + **session-style WorkoutPreviewView**; footer actions Edit/Assign/Duplicate/Archive.
  - Program editor: metadata; weeks add/remove/reorder/duplicate; per-week title/phase/notes; days weekday + template picker + notes; Add day/week; Save.
  - Assign modal: multi-client checkboxes, start date (Monday week), notes.
  - Template cards clean click-to-preview too; template preview is session-style (header, block cards, sets table with set #, target weight/RPE, target reps, rest, Done checkbox; conditioning summary); footer Edit/Assign/Duplicate/Customize for client/Archive.
- Tests: `multi_week_program_crud_validation_and_assignment_scheduling` (111 total passing).

**Exercise data latest state:**
- 297 exercises (merged `Barbell Row → Bent Over Row`, `Lunge Walk → Walking Lunge`, `EZ Bar Skull Crusher → Skull Crusher`; earlier merges from Table 1).
- All 297 have equipment/description/cues (fuzzy/fallback mapping fills approximate instructions for unmatched variants; context auto-reset then refilled with `--fill-fuzzy-context`); 111 aliases; 614 free-exercise-db demo image links (hotlinked GitHub raw, `demo_only=1`, license disclaimer in popup); RepDB local WebP images remain in `uploads/exercises/flat/` but RepDB media rows were removed when switching back to free-exercise-db photos.
- Search: context-aware tokens + relevance ranking (name > alias > keywords > context). All-images pass fuzzy mappings do NOT add aliases/context except confident/curated; `scripts/import_free_exercise_db.py` supports `--fill-fuzzy-context` / `--reset-fuzzy-context`; `scripts/import_repdb.py` exists.
- Equipment backfill rules in migration; blank group gone to 0.
- Duplicate detection via cues found `Lunge Walk`/`Walking Lunge`, `EZ Bar Skull Crusher`/`Skull Crusher`, `Assault Bike`/`Bicycle Sit-Ups` (fixed mapping); chin-up variants share base cues but kept separate.

**Demo data seeded (`scripts/seed_program_demo.py`, idempotent, already run):**
- 8 templates in workspace 2 (Test Trainer's Coaching, trainer id 1): Strength Foundations, Upper / Lower Power, Lower Body Strength, Push Hypertrophy, Pull Hypertrophy, Leg Hypertrophy, Conditioning & Core, Mobility & Recovery — with descriptions/levels/durations/tags/targets/rest/RPE/notes/supersets.
- 3 programs: **4-Week Strength Foundation** (4 weeks × 3 days; assigned to Test Client starting 2026-12-28 → 12 assignments), **4-Week Push Pull Legs Hypertrophy** (4 weeks × 4 days), **2-Week Beginner Kickstart** (2 weeks × 3 days).
- DB now: 8 custom templates, 3 programs, 20 workout assignments.

**Pending next steps (resume here):**
1. Reminder/notification worker: scheduled upcoming-session reminders, per-user prefs/lead time, notification deep links, billing renewal alerts.
2. External calendar sync: start with tokenized read-only ICS feed; Google one-way push later; two-way sync is a larger project.
3. Messaging/chat, check-ins/nutrition/habits/task tracking.
4. Payments extras: trials/coupons, refunds/credit notes, proration, dunning, package credits, cancellation/offboarding, email delivery.
5. Scheduling polish: drag-to-reschedule, waitlist, location/video-call links, availability templates.
6. Analytics/ops: adherence %, churn/retention, revenue reports, payouts, roles, reassignment, audit log.
7. Exercise media licensing decision + instruction curation; account security (email verify/reset/2FA/GDPR); DB concurrency path (WAL/pool/Postgres); optional trainer-side card styling alignment.


---

## 8. Programs Extras + Intake Forms (committed in `0701d46`)

- **Programs assignment sync:** `PATCH /api/programs/{id}` with `weeks` now regenerates future uncompleted assignments for already-assigned clients from the new weeks/days (past/completed kept; duplicate guard retained). Uses shared `schedule_program_assignments` helper.
- **Auto-progression / %1RM:** `GET /api/templates/{id}/progression?client_id=&percent_1rm=` returns per-block suggestions from that client's latest completed working sets (double progression or % of estimated 1RM). Template editor has an Auto-progression panel (client select + optional %1RM) that fills target weight/reps and shows basis.
- **Program calendar view:** Program preview modal has Workout view / Calendar view toggle (weeks × Mon–Sun grid with template names; clicking a session cell jumps to its workout preview).
- **Intake forms (intake/PAR-Q/waiver/consent):**
  - DB migration `migrate_intake_forms`: `intake_forms`, `intake_form_questions`, `intake_assignments`, `intake_answers`. DB now 49 tables.
  - API: `GET/POST /api/intake/forms`, `GET/PATCH/DELETE /api/intake/forms/{id}`, `POST /api/intake/forms/{id}/assign`, `GET /api/intake/assignments`, `GET /api/intake/assignments/{id}`, `POST /api/intake/assignments/{id}/submit`, `PATCH /api/intake/assignments/{id}/review`. First coach list auto-seeds 3 starter forms (New Client Intake, PAR-Q+, Liability Waiver & Consent). Questions locked once form has assignments. Notifications on assign/submit.
  - Frontend: `IntakeScreen` with coach tabs **Forms** (cards, create/edit builder, assign multi-client + due date, archive) and **Assigned** (filter by status, detail modal with answers, coach note, mark reviewed); client nav **Forms** lists own assignments and fills pending forms (all question types incl. yes/no, choices, checkbox, signature, date/number), read-only after submit.
  - Nav: coach **Intake**, client **Forms**.
- **Tests:** added `template_progression_suggestions_use_client_history` and `intake_forms_seed_assign_submit_and_review`; updated program test for assignment sync. **113 passing**; web build passes; backend restarted on `:3000` (200).
- **Resume:** next roadmap items (reminder worker, messaging/chat, check-ins/nutrition, payments/offboarding, calendar sync, analytics) — see §11.

---

## 9. Client Side Consistency (committed in `0701d46`/`4cfd54d`)

- Assignment API now returns `program_id`, `program_day_id`, `program_name` (`ASSIGNMENT_SELECT` left-joins `programs`; TS `Assignment` updated).
- Client nav: **Today / Training Plan / Sessions / My Templates / History & Stats / Progress / Exercises / Forms / Billing**; hash routes `#/plan`, `#/progress`.
- **Training Plan** (read-only): groups assigned sessions by program with week number, completion progress bar, per-session Start / Open day actions, plus standalone assigned workouts. Uses same card/tab language as trainer Programs.
- **Progress** screen: Goals / Body & Photos tabs moving `MyGoalsPanel` + `SelfBodyMetricsPanel` out of the bottom of History & Stats.
- Client **My Templates** label (same limited personal template screen); trainer authoring/program tools stay coach-only.
- Verified: 113 tests pass, web build passes, backend restarted on `:3000` (200).
- **Consistency pass:** My Templates page retitled/restyled (header row, clean previewable cards, click preview modal with weekday scheduling + Use template, empty-state card); History & Stats header/tabs aligned; Billing title trimmed to "Billing"; Progress tabs aligned to filter-pills.
- **Today header + Progress Profile tab:** Today has standard header with active program context + Training Plan shortcut; Progress adds Profile tab (personal/emergency/goal details) with Edit in Account action; Sessions/Billing inner cards restyled to surface-2/border tiers; Forms tabs unified.

---

## 10. Hosting & Deployment (mini PC live)

Goal: get the first customer (trainer switching from TrainerHeroic) with low friction, adequate reliability, and minimal cost.

**Current deployment:**
- **Host:** home mini PC `node1`, Ubuntu 26.04 LTS x86_64, LAN `192.168.1.235` (SSH key auth for `gaurav`; remote `sudo` password still required per deploy).
- **Install:** `/opt/gymnote` via `scripts/setup-gymnote-host.sh`; systemd system unit `gymnote.service` (active + enabled), backup timer enabled, idle-guard skipped for mini PC.
- **Data:** migrated from laptop via safe SQLite `.backup` snapshot + `uploads/` on first deploy (accounts/exercises/settings carried over). Backups live in `/opt/gymnote/backups`.
- **Tailscale:** mini PC node hostname `gymnote`; laptop renamed `gymnote-laptop`. Funnel `--bg 3000` → **https://gymnote.tail0efeca.ts.net** (verified `/api/health` + `/` 200). Old `gymnote-pc` funnel entry may remain in tailscale serve config; can clean with `sudo tailscale serve reset && sudo tailscale funnel --bg 3000` on the mini PC.
- **Laptop:** `gymnote-backend.service` disabled/stopped; old funnel serve config may linger (`sudo tailscale serve reset` on laptop to clean). Laptop is edit-only now; deploy and test on mini PC via browser.
- **Deploy workflow:** edit on laptop → `./scripts/deploy-to-minipc.sh gaurav@192.168.1.235` (first time had `--with-data`; builds web locally, syncs source, builds Rust on host, installs binary+dist, restarts service, prints health). One sudo prompt per deploy. `--full` re-runs provisioning; `GYMNOTE_IDLE_GUARD=0` default for target.

**Hosting plan notes:**
- **Earlier plan: home mini PC** (Ubuntu x86_64) running `gymnote.service` 24/7 behind Tailscale Funnel, with data migrated from the laptop (SQLite snapshot + `uploads/`). The laptop's `gymnote-backend.service` and Funnel are disabled after cutover.
- **Earlier plan: Oracle Cloud Always Free ARM** (`VM.Standard.A1.Flex`, 1–2 OCPU / 6–12 GB, aarch64, Ubuntu 24.04), home region **US West (San Jose)** preferred for Vancouver (Phoenix fallback; cannot change home region later) — kept as a fallback option.
- **Fallback: GCP Always Free `e2-micro`** (1 GB RAM, US regions, no idle reclamation; caveat ~1 GB/month egress). GCP $300 90-day trial / AWS $200 6-month credits are for dev/demo only; plan migration before expiry.
- **Public URL: Tailscale Funnel** (`tailscale funnel --bg 3000`, HTTPS on `*.ts.net`) rather than Cloudflare. No inbound ports; SSH/admin over tailnet. No managed WAF, so app-level protections matter.
- **Oracle idle reclamation:** in-instance `gymnote-idle-guard.timer` (20-min timer, 180s CPU/memory burst + `/api/health`) plus external uptime monitor on `/api/health`. Laptop-open ping script is optional bonus only — does not cover vacations. (Oracle policy: ~7 days low CPU/network/memory may be reclaimed.)
- **Deploy:** `scripts/deploy-to-vm.sh user@host` builds web, tars source + `web/dist` + scripts to host, runs `sudo bash scripts/setup-gymnote-host.sh` (native release build, x86_64 or aarch64; Tailscale auth key via `TS_AUTHKEY`; `GYMNOTE_IDLE_GUARD=0` skips the Oracle-only idle timer). `--with-data` optionally seeds DB/uploads.
- **Backups:** `gymnote-backup.timer` nightly 03:30 (`gymnote-backup.service`) → `backup-gymnote.sh` (SQLite `.backup` + integrity check, optional AES-256 via `GYMNOTE_BACKUP_PASSPHRASE`, optional rclone offsite via `GYMNOTE_RCLONE_REMOTE`, 14-day local retention).

**Distribution:** Android PWA (trainer has Android) — manifest/icons/service worker already via vite-plugin-pwa; no Play Store/native app for v1. Web push viable on Android later (HTTPS + VAPID).

**Security for v1 (no Cloudflare WAF):** invite-only (no public signup), app-level rate limits, Turnstile on auth/invite, Argon2id + secure cookies + session rotation, admin TOTP 2FA, security headers, body/timeout caps, non-root sandboxed service, 2FA on Oracle/Tailscale/DNS, `cargo audit`/`npm audit`, nightly offsite backups + tested restore, budget alert at ~$1.

**Scope for first customer:** prioritize reliability (health/backups/monitoring), trainer-specific customization, TrainerHeroic import/export + data-export promise, polished UI, cheaper pricing. Defer: CI/CD sophistication, full observability stack, GDPR paperwork/ToS, licence/cost modeling, email deliverability/2FA rollout, VAPID push, versioned migration/Postgres plan, Playwright/load/a11y testing, ops runbooks/DR.

**Oracle fallback blocker (only if needed):** Oracle Free Tier signup stuck on "Please wait while we finish the setup..." — if ever falling back, create A1.Flex and run `scripts/deploy-to-vm.sh ubuntu@<ip>` with `TS_AUTHKEY`; keep idle-guard enabled on Oracle.

**Next steps on mini PC:**
1. Set backup passphrase/offsite in `/etc/gymnote-backup.env`, run a restore drill once; confirm `gymnote-backup.timer`.
2. Clean stale funnel entries (`sudo tailscale serve reset` then re-enable funnel 3000 on mini PC; `sudo tailscale serve reset` on laptop).
3. Confirm PWA install on Android + browser smoke test at https://gymnote.tail0efeca.ts.net.
4. Implement/verify v1 security items (rate limits, Turnstile, headers, invite-only) and trainer import/export flow.

---

## 11. Recent Work (committed in `4cfd54d` and `ba99ee5`)

- **Consistency/check-ins (committed in `4cfd54d`):** `session_checkin_extras` (fatigue/work stress/pain/pain location), `blocks.target_reps`/`target_weight`, `weekly_checkins`; self goals `/api/me/goals`; weekly check-in endpoints; consistency metrics endpoints (`/api/me/consistency`, workspace client consistency); `ConsistencyPanel`, `WeeklyCheckinCard`/`WeeklySummaryCard`, check-in UI, persisted Progress tabs; `scripts/seed_test_accounts.py` (idempotent rich demo seeding, now tracked).
- **Session notes/charts/hardening (committed in `ba99ee5`):** see §6. `migrate_trainer_notes_session` adds `trainer_client_notes.session_id`; notes accept/return session link; chart picker/overlays/point details/persisted selections; goal pace `off_pace` fix; notification click deep-links; trusted-IP-only `needs_setup`; scanner-probe 404 middleware.
- **Verification:** `cargo test` → 117 passed; `npm --prefix web run build` → passes.
- **Next (resume here):** messaging/chat; scheduled coach-review check-in forms + habits/nutrition; payments extras (trials/coupons/refunds/dunning/offboarding/email); reminder worker + calendar sync (ICS); scheduling polish (drag-to-reschedule, waitlist, video links, availability templates); analytics/ops (adherence, churn, revenue, payouts, roles, audit log); exercise media licensing + instruction curation; account security (email verify/reset/2FA/GDPR); DB concurrency path (WAL/pool/Postgres).
