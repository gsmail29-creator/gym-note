# Low-Level Design: Auth and Accounts

## Behavior

- First registered user (no admin password exists) bootstraps as admin without invite code.
- Later signup is invite-only: request access (honeypot, disposable-email flagging, rate limit) → admin approves (generates hashed one-time code with expiry) → register with code. Approval becomes `used` on signup; reject/delete/expire blocks code.
- Password auth via Argon2. Register/login sets HttpOnly `gym_note_session` cookie (SameSite=Lax, Path=/, Max-Age 30 days); Bearer tokens also accepted. Logout deletes session and clears cookie.
- Idle timeout: 30 minutes. Backend `auth_sessions.last_seen_at` (migration backfilled from `created_at`) rejects idle tokens with 401 and slides on authenticated requests. Frontend tracks user interaction in `localStorage` `gymnote:last-activity:v1` (ignores background sync), checks on interval/visibility/mount, calls logout at timeout.
- Profile: update name/phone; change password requires current password + ≥8 chars; settings unit `lb|kg`, rest ≥5s, warn ≥1min.
- Admin endpoints under `/api/admin/signup-requests*` require `is_admin` (403 otherwise, 401 unauth).
- Legacy `GET/POST /api/users` remain for compatibility; role `trainer` creation ensures a coaching workspace.

## Data

- `users(name, email UNIQUE, phone, role, password_hash, is_admin, default_weight_unit, default_rest_sec, warn_minutes)`
- `auth_sessions(token_hash PK, user_id, created_at, expires_at, last_seen_at)`
- `signup_requests(email UNIQUE, status pending|approved|rejected|used, code_hash, expires_at, flagged_reason, created_at)`

## API / UI

- `/api/auth/register|login|logout|me|status|request-access`
- `/api/admin/signup-requests` (list), `/{id}/approve|reject`, `/{id}` delete, `/purge-flagged`
- Frontend: `AuthScreen` (signin/setup/request/code), `AdminModal`, `AccountModal` (profile, password, CSV import, Coaches), idle watcher in `WorkoutApp`.

## Tests

`auth_register_sets_cookie_and_me_returns_user`, `auth_login_logout_flow`, `auth_update_profile_and_password`, `auth_sessions_are_isolated_per_user`, `idle_session_expires_after_30_minutes`, invite/admin tests.

## Gaps

No email sending/password reset, email verification, 2FA, or account deletion/export.
