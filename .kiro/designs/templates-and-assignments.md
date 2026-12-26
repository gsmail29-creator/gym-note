# Low-Level Design: Templates and Assignments

## Behavior

- Templates: 8 seeded built-ins (`is_builtin=1, user_id NULL`), custom user templates, and workspace templates (`workspace_id`) visible to workspace members.
- Template blocks: exercise name/id, muscle group, `block_type`, `default_sets`, `sort_order`.
- Save session as template copies blocks. Delete template cascades blocks.
- Weekday template schedule: at most one template per (user, `day_of_week` 0=Mon..6=Sun); set/clear via PUT.
- Assignments: require template + client; either `scheduled_date` OR `day_of_week` with optional `start_date`/`end_date` + notes; workspace-scoped when applicable; only authorized coach/client relationship allowed.
- Client day view matches assignments by exact date or matching weekday within date range; starting session with `assignment_id` marks assignment complete. Repeating weekday assignments store only one completion (limitation).

## Data

- `workout_templates(user_id, workspace_id, name, goal, is_builtin, archived_at?)`
- `template_blocks(template_id, exercise_id, exercise_name, muscle_group, block_type, default_sets, sort_order)`
- `template_schedule(user_id, day_of_week, template_id)`
- `workout_assignments(trainer_id, client_id, template_id, workspace_id, scheduled_date, day_of_week, start_date, end_date, notes, archived_at, completed_session_id, completed_at)`

## API / UI

- `/api/templates` GET/POST, `/api/templates/{id}` PATCH/DELETE, `/api/sessions/{id}/save-template`, `/api/template-schedule` GET, `/api/template-schedule/{day}` PUT, `/api/assignments` GET/POST, `/api/assignments/{id}` PATCH/DELETE.
- Frontend: `TemplatesScreen` (weekly split + template list), `TrainerProgramsScreen` (workspace program builder), `ClientProgramPanel` (assignment CRUD, completion), client day view assigned card + "Start assigned workout", `PreSessionWizard`.

## Tests

`builtin_templates_are_seeded_and_filterable_by_goal`, `template_schedule_assign_clear_and_isolate`, `session_with_readiness_goal_and_template`, `session_copied_from_past_session_has_empty_sets_and_last_time`, `session_can_be_saved_as_template`, workspace template/assignment coverage.

## Gaps

Flat templates only: no multi-week/periodized program structures, per-exercise rest/tempo/rep targets in templates, auto-progression, or per-occurrence completion for recurring assignments.
