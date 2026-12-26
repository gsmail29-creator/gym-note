# Low-Level Design: Workout Logging

## Behavior

- Session: title required; date `YYYY-MM-DD` (default today), unit `lb|kg`; readiness 1..5 (PATCH `0` clears), goal `full_body|specific_day|cardio|custom` (PATCH `""` clears); post-workout `post_rpe` 1..10, `post_feeling` 1..5, `duration_seconds` ≥0, `finished_at`.
- Create options: `template_id` (copy blocks) XOR `copy_from_session_id` (copy blocks with empty sets); `assignment_id` completes assignment (`completed_session_id`, `completed_at`).
- Archive sets `archived_at`; restore clears it. Reset clears logged set values/checkmarks/set notes, notes, readiness/goal, post-workout while keeping blocks/sets. Delete removes session.
- Blocks: `strength|conditioning`, ordering (`sort_order`), per-block unit (toggling converts set weights), notes, exercise link/muscle group, `superset_group` uppercase max 4 chars (`""` clears), archive/restore.
- Sets: sequential numbering per block, weight/reps/completed/notes, `set_type` `working|warmup|drop|failure` (default working); delete renumbers `1..N`; patch can reorder `set_number`.
- Per-block responses include `last_time` (latest earlier session same exercise, unit-converted) and `pr_best` (best weight / Epley e1RM / volume from prior completed non-warmup sets, unit-converted).
- Per-set video: upload ≤100 MB to `GYM_NOTE_UPLOAD_DIR` (default `uploads/videos`), stream with range, delete removes file + flag.

## Data

- `sessions`, `blocks`, `sets`; archive/unit/superset/set-type/video columns via idempotent migrations in `src/db.rs`.

## API / UI

- `/api/sessions` (GET/POST), `/api/sessions/{id}` (GET/PATCH/DELETE), `/reset`, `/restore`, `/copy`, `/save-template`, `/blocks`, `/api/blocks/{id}` (+`/restore`), `/api/blocks/{id}/sets`, `/api/sets/{id}`, `/api/sets/{id}/video`.
- Access: owner or active coach of owner via workspace membership.
- Frontend: `WorkoutApp` → day carousel (`SessionView`, `BlockCard`, `SetRow`), `TimersBar`/`SessionTimer`/`RestTimer`, check-in/post-workout modals (`PreSessionWizard`, `PostWorkoutModal`, `SessionSurveyEditor`), drag/drop edit mode, superset/set-type/warmup UI, PR celebration (`computeSetPr`), video controls, `ResetSessionButton`/`DeleteSessionButton`.

## Tests

`full_logging_workflow_persists_state`, ordering/concurrency tests, ownership (`auth_required_and_block_set_ownership_enforced`), unit conversion, notes, last-time, readiness/template/copy/archive/restore/save-template.

## Gaps

Reset, per-set video endpoints, and offline/UI flows lack automated tests. Concurrency/self-sync edge cases rely on integration tests.
