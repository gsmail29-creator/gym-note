# Low-Level Design: Coach Review Scope (Draft)

## Status

Implemented (2026-12-24): workspace `review_scope` setting + filtered queues/counts + Settings selector + integration test `workspace_review_scope_filters_queues_and_counts`.

## Behavior

- Workspace setting `review_scope`: `all` (default) | `coach_only` | `self_only`.
- Active owner/coach can update via `PATCH /api/workspaces/{id}`; validate value, reject personal workspace 400, non-manager 403. Include `review_scope` in `WorkspaceSummary`/`auth/me.workspaces`.
- Settings workspace section gets "Reviews include" selector (All sessions / Only with trainer / Only self-logged), persists and refreshes workspaces.
- Apply scope to: dashboard `unreviewed_count`, Reviews `pending`/`recently_reviewed`/`reviewed_count`, roster `unreviewed_sessions` (and legacy trainer roster).
  - `coach_only`: `((created_by IS NOT NULL AND created_by != user_id) OR subscription_id IS NOT NULL)`
  - `self_only`: `(created_by IS NULL OR created_by = user_id) AND subscription_id IS NULL`

## Data

- Add `workspaces.review_scope TEXT NOT NULL DEFAULT 'all' CHECK(...)` via idempotent migration.

## API / UI

- Backend: `review_scope_clause(scope)` helper applied to relevant SQL; update workspace endpoint/handler and `load_user_workspaces`; frontend type + `updateWorkspace` wrapper + SettingsModal select.

## Tests (to add)

- Validation/authz (invalid scope 400, personal 400, stranger 403).
- Self vs coach-led session creation/filtering: default `all` shows both; changing scope filters queue/counts for dashboard/reviews/roster; changes reflect immediately.

## Open questions

- Should `PATCH /api/sessions/{id}/review` also reject out-of-scope sessions for strictness?
- Should scope be per-workspace (proposed) or per-coach membership?
