# Low-Level Design: Workspaces and Coaching

## Behavior

- Every user has a personal workspace. Legacy trainer-role users get a coaching workspace; new coaching workspaces are created lazily on invite/ensure.
- `GET /api/workspaces` and `auth/me.workspaces` return workspaces where membership role is **not** `client` and status != `ended` (client coaching is exposed via `/api/coach-links` / Account → Coaches).
- `POST /api/workspaces` creates `coaching|gym` (name non-empty ≤120, duplicate name per owner case-insensitive → 409).
- Invites: active owner/coach invites client email; active owner invites coach email. Existing pending/active → 409; ended/declined → re-invited as pending (200); self → 400; unknown email → 404; personal workspace → 400. DB `UNIQUE(workspace_id,user_id)` + constraint→409.
- Accept/decline/end via `POST /api/trainer-clients/{membership_id}/{action}`: invitee can accept pending or declined (accept again); decline pending sets `declined`; invitee, workspace owner, or manager can `end` (sets `ended`). Ended links cannot be self-accepted.
- Coach-side Invites page lists only invites sent by the signed-in user (`invited_by`) — Open invites (pending) and Invite history (accepted/declined/ended); declined client invites appear under Account → Coaches with Accept again; declined coach workspace invites appear in Workspace invitations with Accept again.
- Active coach/owner sees workspace roster (status, last session, total/this-week/unreviewed counts) and members; multi-coach gym shares clients/templates/assignments/reviews.
- Legacy `/api/trainer-clients*`, `/api/trainer/clients`, `/api/coach-links` remain mapped to membership rows.

## Data

- `workspaces(name, kind personal|coaching|gym, owner_id)`
- `workspace_members(workspace_id, user_id, role owner|coach|client, status pending|active|ended|declined, calendar_shared, invited_by)` unique `(workspace_id,user_id)`; table rebuilt via migration to extend status CHECK.
- `workout_templates.workspace_id`, `workout_assignments.workspace_id`; migration `migrate_workspaces` backfills personal/coaching workspaces and legacy links.

## API / UI

- Helpers: `load_user_workspaces`, `user_is_coach`, `can_manage_workspace`, `can_coach_user`, `shared_workspace_id`, `ensure_personal_workspace`, `ensure_coaching_workspace`.
- Endpoints: `/api/workspaces`, `/{id}/members`, `/{id}/clients`, `/{id}/coaches`, `/api/coach-links`, legacy trainer routes.
- Frontend: sidebar workspace switcher (`gymnote:workspace:v1:<userId>`), coach nav gated by `kind != personal && role owner|coach`, workspace invitations card (pending coach role), `AccountModal` coaches list, Settings modal workspace members + owner invite-coach form. No manual workspace creation UI.

## Tests

`workspace_lifecycle_and_scoped_coaching`, `multi_coach_gym_membership_and_visibility`, legacy link tests, duplicate-invite concurrency tests.

## Gaps

Legacy routes still exist; no workspace rename/archive/delete UI/API, no granular permissions beyond owner/coach/client, no client reassignment, bare End/Leave cancellation flow.
