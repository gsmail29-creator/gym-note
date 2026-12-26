# Low-Level Design: Scheduling and Bookings

## Behavior

- **Slot**: trainer availability block (`starts_at`, `ends_at` local naive `YYYY-MM-DDTHH:MM:SS`, `capacity` >0 default 1, `status open|canceled`). Cancel slot sets canceled and cancels active bookings.
- **Calendar view**: trainer sees all slots (filter from/to) with confirmed/pending counts and all pending/confirmed bookings; client needs active coach link with `calendar_shared` and sees only `my_booking`, not other clients.
- **Booking**: `booked_by = trainer_id` → `confirmed`; client self-booking requires `calendar_shared` → `pending_approval`. Reject canceled/full slot (confirmed count ≥ capacity) and duplicate active booking for same client/slot. Concurrency-safe (IMMEDIATE transactions).
- **Booking policy**: per-trainer `users.cancel_cutoff_hours` (default 24, valid 0–336) and `users.advance_booking_days` (default 365, valid 0–365), editable together via Settings; exposed to clients per trainer. Cancellation: within cutoff = at least `cancel_cutoff_hours` before start; late = less. Advance window: clients only see/book/reschedule into slots whose start is within `advance_booking_days` from now (trainer direct bookings are exempt).
- **Actions**: trainer approve pending → confirmed only if slot open and capacity remains; decline → declined; cancel allowed for client or trainer on pending/confirmed. Direct trainer booking cancels old booking immediately when rescheduling.
- **Self-service booking/cancel/reschedule**:
  - Client books an open `calendar_shared` slot within the trainer's advance window → `pending_approval` (trainer booking or within-policy reschedule → `confirmed`); beyond the window → 400 and excluded from `/api/me/sessions` available slots. Reject with 409 if the same client already has an overlapping-time booking (`pending_approval`/`confirmed`/`cancel_requested`) across any coach, excluding the source booking of a reschedule; adjacent times are allowed.
  - Client cancels `pending_approval` immediately; `confirmed` bookings cancel immediately within policy, else the request is rejected (400) and UI hides Cancel/Reschedule with a "changes locked" note. Trainer can still cancel bookings at any time.
  - Client reschedule moves own confirmed booking to another slot: new booking references old via `reschedule_from_booking_id`; allowed only within policy (confirmed immediately, old canceled atomically). Late reschedule is rejected (400) and old remains confirmed. Approval of legacy pending reschedules still confirms new + cancels old, or 409 keeping old if full.
  - Trainer canceling on calendar clears/declines `cancel_requested` (legacy) as well as pending/confirmed.
  - `scope` = `this` (default) or `future`: reschedule moves the recurring template (`recurring_bookings` weekday/time/duration) and all future active occurrences to shifted slots (reusing matching open slots or creating them); cancel-future deactivates the recurring template and cancels all future occurrences. Series moves/cancels record `reschedule_scope`/`cancel_scope`.
  - Contextual in-app/push notifications for booking requests, approvals/declines, self-reschedules, cancellation requests/approvals, trainer cancellations, with old→new times, scope note, and reason.
- **Working hours & availability**:
  - Per-trainer weekly rules `trainer_availability(day_of_week, start_time, end_time, slot_minutes, capacity)` are managed in **Account/Settings → Scheduling → Working hours** (spots default 4, 1–50); rules set once and slots auto-generate in the background with the rule's capacity instead of manually creating every day. `PATCH /api/trainers/{id}/slots/{slot_id}` updates an occurrence's spots (cannot go below confirmed bookings), enabling e.g. a 1:1 slot to become 2 spots when a friend joins that week.
  - `POST /api/trainers/{id}/availability/sync {from,to}` (up to 93 days) generates missing future open slots (`trainer_slots.source='availability'`) for each rule day, skipping time-off overlap, past starts, and existing matching slots; removes stale unbooked auto slots no longer matching rules. Manual slots (`source='manual'`) and recurring-generated slots are never removed and can be added during blocked times/outside hours. Frontend calls sync automatically for the visible day/week/month range whenever availability rules or time off change (Settings changes notify the calendar via `gymnote:availability-changed`).
  - Calendar UI is generic: single-click selects a cell/slot, double-click opens the editor; the New slot modal creates an individual slot with spots, optional client assignment, and "Repeat weekly (private 1:1)" which creates a `recurring_bookings` entry and generates capacity-1 weekly sessions (clients can't self-book those unless spots are bumped manually). Slot detail modal edits spots for that occurrence and manages bookings/cancel. Legacy `trainer_time_off` APIs/tables remain for compatibility but blocked-time UI was removed.
  - Recurring client generation skips occurrences overlapping time off.
- **Recurring series (v2)**: `recurring_series` + `recurring_series_participants` support multi-participant weekly sessions with spots/capacity and optional start/end dates. `GET/POST /api/trainers/{id}/recurring-series`, `PATCH/DELETE .../{series_id}`; create/update generates the next 8 weeks of capacity-bound slots + confirmed participant bookings idempotently; update/delete cancels future series occurrences first. Client weekly schedule is returned in `GET /api/me/sessions` (`weekly_schedule`). Trainer client Overview has a **Weekly schedule** panel (multi-row add, edit spots/participants/dates, remove). New slot modal Repeat weekly creates a 1:1 series.
- **Legacy recurring usual times**: kept for compatibility (`recurring_bookings` endpoints) and still merged into `generate_schedule`; week generation also generates v2 series occurrences.

## Data

- `trainer_slots(trainer_id, starts_at, ends_at, capacity, status open|canceled, source manual|availability)`
- `trainer_availability(trainer_id, day_of_week, start_time, end_time, slot_minutes)` (legacy `capacity`/`break_*` columns unused)
- `trainer_time_off(trainer_id, starts_at, ends_at, reason)`
- `slot_bookings(slot_id, client_id, subscription_id, status pending_approval|confirmed|canceled|declined|cancel_requested, reschedule_from_booking_id, reschedule_scope this|future, recurring_booking_id, cancel_reason, canceled_by, late_cancel, cancel_scope this|future)`
- `recurring_bookings(trainer_id, client_id, day_of_week, start_time, duration_min, active)`
- `users.cancel_cutoff_hours` (default 24), `users.advance_booking_days` (default 365)
- Recurring 1:1 sessions: `recurring_bookings` generate private confirmed bookings on capacity-1 slots; per-occurrence spots can be raised via slot PATCH.

## API / UI

- `/api/trainers/{id}/slots`, `/{slot_id}` DELETE, `/calendar`, `/recurring-bookings`, `/schedule/generate`, `/availability` GET/POST, `/availability/sync` POST, `/availability/{rule_id}` DELETE, `/time-off` GET/POST, `/time-off/{id}` DELETE, `/api/slots/{id}/bookings`, `/api/bookings/{id}` (actions `approve|decline|cancel`, optional `scope`, `reason`).
- Policy: `GET/PATCH /api/me/booking-policy`, `GET /api/trainers/{id}/booking-policy`; client summary `GET /api/me/sessions` (upcoming bookings, available bookable slots within the advance window with spots remaining, trainers with `calendar_shared` + cutoff + advance days). Optional `from`/`to` (`YYYY-MM-DD`) filter `available_slots` for calendar month views (invalid or reversed dates → 400).
- Access via active workspace coach-client membership (`trainer_client_link`), not legacy role.
- Frontend: `TrainerCalendarScreen` now renders **FullCalendar React v7** (`@fullcalendar/react` + daygrid/timegrid/interaction + classic theme) with day/week/month views, Today/prev/next toolbar, `+ Add slot`, color-coded events from slots (open/booked/pending/canceled + past), single-click select / double-click open New slot or slot detail modal (`TrainerSlotCard`), background event for selected cell, right sidebar with actionable Requests queue; working hours managed in Settings; client **Sessions** page (upcoming bookings, book/reschedule/cancel with reason + this/future scope, month calendar marking available vs unavailable days with click-to-open day-slots popup, coach filter chips when multiple coaches, per-coach not-shared note, request booking, trainer policy), working-hours CRUD in Settings, blocked-time events rendered on the calendar grid, booking-policy setting in Settings, Dashboard **Scheduling requests & notifications** card.
- Slots are per trainer, not workspace-scoped; gym workspace calendar shows caller's slots.

## Tests

Calendar sharing/privacy, slot validation, capacity/multi-client, approval/decline/cancel, recurring generation idempotency, reschedule flows, concurrent booking/approval/reschedule/generation invariants, cancel slot cancels bookings, and `scheduling_policy_self_service_cancel_reschedule_and_series` (policy endpoints, client sessions, immediate within-policy cancel/reschedule, late cancel/reschedule rejected with 400, cancel reasons, this/future series update), advance-window filtering/rejection (`booking_policy_advance_window_filters_and_rejects`), slot spots bump/limits (`slot_spots_can_be_bumped_and_respect_confirmed_count`), working hours/time-off blocks/conflicts/sync (`trainer_availability_working_hours_breaks_time_off_and_conflicts`), concurrent booking approvals/calendar reads.

## Gaps

No timezones, external calendar sync, session reminders, waitlist, location/video-call links, or availability templates.
