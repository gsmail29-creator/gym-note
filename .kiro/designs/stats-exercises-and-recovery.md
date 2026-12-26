# Low-Level Design: Stats, Exercises, and Recovery

## Behavior

- **Stats** (`GET /api/stats`): requires auth; targets self unless authorized coach passes client `user_id`. Excludes archived sessions. Returns `unit`, totals/week/month, weekly streak, completed sets, best weights, weekly/monthly/yearly activity, muscle groups, exercise list, selected progression exercise + points (max weight, e1RM, volume, best reps, sets). Query options: `unit`, `date`, `exercise`, `start_date`, `end_date`, `user_id`.
- **Exercise library**: seeded starter exercises (chest/back/legs/shoulders/arms/core/conditioning + equipment). List filter by `muscle_group` and text `q`. Create custom validates non-empty unique name (case-insensitive), valid muscle group, optional equipment, marks custom. Blocks link/infer exercise by id/name.
- **Recovery check** (`GET /api/recovery-check`): given date/exercise_name/muscle_group/user_id returns recent training dates for same exercise/muscle and optional warning; scoped to user (or authorized coach client).
- **UI HistoryScreen**: period/date-range filters, summary stat cards, progression/consistency/monthly/muscle charts, session list open/restore; coach client detail tab reuses it scoped to client.
- **UI ExercisesScreen**: list/filter + create custom; `ExercisePicker`/`CustomExerciseForm` in logging.

## Data

- `exercises(name UNIQUE COLLATE NOCASE, muscle_group, equipment, is_custom, created_at)`; stats derived from `sessions`/`blocks`/`sets`.

## API / UI

- `/api/stats`, `/api/exercises` (GET/POST), `/api/recovery-check`.
- Frontend components: `HistoryScreen`, `ProgressionChart`, `ActivityConsistencyChart`, `MonthlyStatsCard`, `MuscleBalanceCard`, `ExercisesScreen`, `ExercisePicker`, `CustomExerciseForm`.

## Tests

`stats_requires_login_and_counts_per_user`, `exercise_library_is_seeded_and_filterable`, `custom_exercises_can_be_created_with_validation`, `blocks_link_to_library_by_id_or_name`, `recovery_check_warns_about_recent_training`, `recovery_check_is_scoped_to_user`, session date/month/filter tests.

## Gaps

No per-client adherence/compliance %, body metrics/weight charts, progress photos, export/reports, or exercise demo media.
