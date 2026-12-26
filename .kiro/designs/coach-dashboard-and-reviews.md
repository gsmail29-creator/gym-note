# Low-Level Design: Coach Dashboard and Reviews

## Behavior

- Coach nav: Dashboard (default), Today, Clients, Reviews, Calendar, Programs, Exercises.
- **Dashboard** (`GET /api/workspaces/{id}/dashboard`): aggregate-only counts `clients_active`, `clients_pending`, `unreviewed_count`, `sessions_left_this_week`. No per-session lists. UI cards are clickable: Active clients / Pending invites → Clients, Needs review → Reviews, Next up (this week) → Today agenda. No header shortcut buttons.
- `sessions_left_this_week`: caller's upcoming `confirmed|pending_approval` bookings on open slots, from now through end of current Monday–Sunday week (local time).
- **Today agenda**: today's open slots sorted by time with client names + booking status; past slots muted/shaded, current slot highlighted, pending-approval slots amber; past pending hide Approve/Decline; future pending have inline Approve/Decline. Upcoming this week: summarized list for remaining days through Sunday (day/date, session count, compact time+client list, pending count); clicking a day opens Calendar at that date.
- **Reviews** (`GET /api/workspaces/{id}/reviews`): pending queue of reviewable sessions (unreviewed, limit 50, newest first) + recently reviewed (limit 20, ordered `reviewed_at` desc) + counts.
- **Reviewable session**: active workspace client, non-archived, `finished_at IS NOT NULL`, effective date (session_date or created_at date) ≤ today. Unfinished/future sessions are excluded from queues/counts and `PATCH /api/sessions/{id}/review` returns 400.
- **Review screen**: reuses `SessionView` in review mode with edits locked by default and an `Enable edits` toggle; no Finish Workout, session header options, ExercisePicker, or session actions. Top `SessionFeedbackPanel`: overall feedback thread, Mark reviewed/unreviewed, grade selector (Excellent/Good/Needs Improvement), Share overall feedback & grade with client toggle. Per-set (`set_id`) and per-exercise (`block_id`) comment threads appear inline and are visible to both client and coach.
- **Client visibility**: overall session feedback thread + grade are hidden from the client (API filters comments to client-authored only and nulls grade) until `feedback_shared = true`; per-set/exercise comments are always visible. `sessions.grade`, `sessions.feedback_shared`, `session_item_comments` back this. `PATCH /api/sessions/{id}/review` accepts optional `reviewed`/`grade`/`feedback_shared`; coach-only, finished/non-future only.
- Comments: non-empty ≤4000 chars; thread ordered oldest→newest with author name/role; authors can edit/delete own; clients can reply on their sessions but not review.

## Data

- Uses `sessions(reviewed_at, reviewed_by, finished_at, session_date)`, `session_comments(session_id, author_id, body, created_at)`, `workspace_members`, `trainer_slots`/`slot_bookings`.
- Unreviewed counts everywhere share: non-archived + finished + date ≤ today + `reviewed_at IS NULL`.

## API / UI

- Endpoints: `/api/workspaces/{id}/dashboard`, `/api/workspaces/{id}/reviews`, `/api/sessions/{id}/comments`, `/api/session-comments/{id}`, `/api/sessions/{id}/review`, `/api/sessions/{id}/item-comments`.
- Frontend: `TrainerDashboardScreen`, `TrainerAgendaScreen`, `TrainerReviewsScreen`, `TrainerReviewScreen`, `SessionFeedbackPanel`; client detail session clicks open review screen instead of embedded editable `SessionView`.

## Tests

`workspace_lifecycle_and_scoped_coaching` covers dashboard counts/no lists, unfinished/future review 400, queue filtering, coach comment auto-review, recently reviewed counts, non-member 403.

## Gaps

Review queue includes both self-logged and coach-led sessions; scope setting is drafted in `coach-review-scope.md`. Missing today's bookings widget on dashboard (Today page exists), activity feed, at-risk clients, review-duration rules.

## Client profile & billing (companion)

- `client_profiles`, `trainer_client_notes`, `body_metrics`, `progress_photos` tables. Endpoints under `/api/workspaces/{id}/clients/{client_id}/`: `profile` (GET/PUT), `notes` (GET/POST + DELETE `/{note_id}`), `metrics` (GET/POST + DELETE), `photos` (GET/POST raw image + GET/DELETE `/{photo_id}`), `report` (date-range summary/volume/grades/assignments/metrics), `billing` (trainer's subscriptions + placeholder invoices/payments).
- Frontend: Clients page cards split Current/Past; client profile tabs Overview/Training/Growth/Notes/Reports/Billing; report Download (HTML) + Print; billing shows plan/status/price/quota/dates and placeholder invoice/payment sections.
- Tests: `client_profile_notes_metrics_photos_report_and_billing`.

## Goals (phase 1)

- `client_goals(id, workspace_id, client_id, created_by, title, category, metric_type, exercise_id, exercise_name, start_value, target_value, unit, start_date, target_date, status active|completed|abandoned|archived, completed_at, achieved_value, notes)`. Progress computed on read: exercise metrics from completed non-warmup sets (unit conversion), body metrics from latest `body_metrics`; returns current_value/progress_percent/remaining/milestones_reached. Completing snapshots achieved value. Endpoints `/api/workspaces/{id}/clients/{client_id}/goals*`, `/api/me/goals`. Coach UI in client Overview; client "My goals" panel in History & Stats. Phase 2: `goal_milestones(goal_id, milestone, notified_at)`; set/body-metric mutations trigger milestone/auto-complete checks and notify client + goal creator; response flags days_left/overdue/at_risk; client goal toast after set-logged. Phase 3: workspace goals endpoint, program/assignment goal focus (starred templates, goal exercise datalist), review page client goals, progression chart target line. Tests: `client_goals_crud_progress_milestones_and_self_visibility`, `goal_milestones_complete_on_set_and_overdue_flags`.
