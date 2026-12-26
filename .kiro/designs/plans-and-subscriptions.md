# Low-Level Design: Plans and Subscriptions

## Behavior

- **Plan** (trainer): name, `sessions_per_week` >0, `price_cents` ≥0, `billing_interval` `weekly|monthly` (default monthly), `active`. List requires coach; create validates inputs.
- **Subscription**: requires existing active plan + active coach-client relationship. Snapshots plan sessions/price/interval; computes `final_price_cents`: apply percentage discount (finite 0–100, rounded to cent) then flat `discount_cents` ≥0, floor at 0. Default status `active`; optional `ends_at`.
- **Update**: status `active|paused|canceled`, discount fields (recompute final price), `ends_at`.
- **Quota**: `sessions_used_this_week` counts non-archived sessions with matching `subscription_id` in current Monday-based week; `sessions_remaining_this_week = max(0, sessions_per_week - used)`. Solo sessions don't count.
- **Supervised sessions**: creating a session with `subscription_id` requires active subscription, matching trainer/client, and valid coach relation.

## Data

- `trainer_plans(id, trainer_id, name, sessions_per_week, price_cents, billing_interval, active, created_at)`
- `subscriptions(id, plan_id, trainer_id, client_id, sessions_per_week, base_price_cents, discount_percent, discount_cents, final_price_cents, billing_interval, status, started_at, ends_at)`

## API / UI

- `/api/trainers/{id}/plans` GET/POST; `/api/subscriptions` GET (filters client_id/trainer_id), POST; `/api/subscriptions/{id}` PATCH.
- Types/wrappers exist in `web/src/api.ts`; no dedicated plans/subscriptions screens yet.

## Tests

`create_and_list_trainer_plans`, `trainer_plan_validation`, `reusable_plan_with_various_discounts`, `subscription_validation`, `patch_subscription_discount_and_status`, `supervised_sessions_consume_weekly_quota_solo_sessions_do_not`, `supervised_session_validation`, `sessions_older_than_this_week_do_not_count`, `concurrent_supervised_sessions_and_subscription_updates`.

## Gaps

No payment processor, checkout, invoices, refunds, proration, dunning, or tax; no plan deactivate/delete API; cancellation/proration flow not built (see `HANDOFF.md`).
