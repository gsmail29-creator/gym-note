# GymNote High-Level Design

## Purpose

GymNote is a mobile-first workout logging and coaching app: clients log strength workouts (sets, PRs, videos, offline, voice), coaches build templates/programs, assign workouts, schedule sessions, and review client workouts in workspaces.

## Architecture

- **Backend:** Rust + Axum + SQLite (`src/main.rs`, `src/lib.rs`, `src/db.rs`). Serves JSON API under `/api/*` and the built frontend from `web/dist`. Port 3000 by default.
- **Frontend:** React + TypeScript + Vite PWA (`web/src/App.tsx`, `api.ts`, `offline.ts`, `styles.css`). Same-origin cookie auth, offline localStorage cache/outbox, optional voice logging via local Whisper proxy.
- **Storage:** SQLite (`gym-note.db`), local `uploads/videos` for per-set videos, localStorage for offline cache/outbox.
- **Ops:** systemd `--user` services for backend + Cloudflare quick tunnel (`scripts/`).

## Core domain model

- **User** — identity/password/admin flag/UI settings (`default_weight_unit`, `default_rest_sec`, `warn_minutes`). `role` is legacy signup preference only.
- **Workspace** — `personal` (private log), `coaching`, or `gym`. **Membership** links a user to a workspace as `owner`/`coach`/`client` with status `pending`/`active`/`ended`. Coaching authorization derives from active membership.
- **Session** → **Blocks** → **Sets** — workout log hierarchy with set types, supersets, PR/last-time computation, check-in/post-workout fields, archive/restore, per-set video, feedback/review flags.
- **Template** → **Template blocks** — built-in starters, user templates, workspace templates; weekday **template schedule**.
- **Assignment** — coach assigns a template to a client for a date or repeating weekday range; completion links to a session.
- **Slot / Booking** — trainer availability and client bookings (`pending_approval` → `confirmed`/`declined`/`canceled`); recurring usual times generate weeks.
- **Plan / Subscription** — trainer pricing/quota bookkeeping (no payment processor): plan price/sessions-per-week, subscription price snapshot/discounts/status, supervised-session weekly quota.

## Feature areas (low-level designs)

| Area | Design doc |
|---|---|
| Auth, invites, admin, profile, idle timeout | `designs/auth-and-accounts.md` |
| Session/block/set logging, PRs, videos, offline UI | `designs/workout-logging.md` |
| Templates, weekday schedule, assignments | `designs/templates-and-assignments.md` |
| Workspaces, memberships, coach roster/links | `designs/workspaces-and-coaching.md` |
| Coach dashboard, Today agenda, Reviews | `designs/coach-dashboard-and-reviews.md` |
| Slots, bookings, approvals, recurring, calendar | `designs/scheduling-and-bookings.md` |
| Plans, subscriptions, supervised quota | `designs/plans-and-subscriptions.md` |
| Stats/history, exercise library, recovery check | `designs/stats-exercises-and-recovery.md` |
| TrainHeroic import, Whisper voice, offline/PWA | `designs/imports-voice-and-offline.md` |
| Review-scope setting (draft, not implemented) | `designs/coach-review-scope.md` |

## Global rules & conventions

- Auth: `gym_note_session` HttpOnly cookie (30-day expiry) or `Authorization: Bearer`; `auth_sessions.last_seen_at` enforces **30-minute idle timeout**; frontend mirrors idle logout.
- First registered user bootstraps admin; later registrations require admin-approved invite codes.
- API JSON field names mirror Rust serde structs; `web/src/api.ts` mirrors types manually.
- SQLite migrations are idempotent functions in `src/db.rs` run on startup; use `has_column` before adding columns.
- Authz: workspace membership helpers (`user_is_coach`, `can_manage_workspace`, `can_coach_user`, `shared_workspace_id`); legacy `/api/trainer*` endpoints map to memberships.
- Archived records use `archived_at`; list/detail queries exclude archived unless explicitly requested.
- Frontend verification is `tsc --noEmit` + `vite build`; backend via `cargo test` (integration tests in `tests/api_integration.rs`).
- No code comments unless needed; keep specs/designs updated with features.

## Known gaps

Payments/billing gateway, cancellation flow, messaging/notifications, client intake/check-ins/photos, nutrition/habits, multi-week periodization, exercise media, calendar sync/reminders, branding, granular gym roles/business reporting. See `HANDOFF.md` §3.
