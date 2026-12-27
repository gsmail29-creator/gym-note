# Low-Level Design: Stats, Goals & Progress Dashboards

Status: draft / design exploration (no implementation yet).
Related: `stats-exercises-and-recovery.md`, `coach-dashboard-and-reviews.md`, `workspaces-and-coaching.md`.

## Goal

Turn Stats/Progress into a goal-aware visual dashboard that answers at a glance:
where the client is vs where they were vs where their goals require them to be,
and whether each goal is met / on pace / behind / missed.

Current gaps:
- Stats only aggregate workouts (`sessions`/`blocks`/`sets`); body metrics live separately.
- Only the exercise progression chart has a single goal line (when exercise+metric match an active goal).
- No pace/projection, target bands, milestones, achieved/missed timeline, adherence vs assignments, or goal summary.
- Client and coach Stats share charts but coach lacks compliance/review context.

## Reference patterns (what good apps do)

**Weight / nutrition / health**
- MacroFactor / Carbon: smoothed trend line, target rate, projection cone to goal date, weekly check-in status ("on pace / off pace"), adherence rings.
- Happy Scale / Libra / Withings: moving average vs raw points, goal line, progress %, projected goal date, milestone markers.
- MyFitnessPal / Lose It / Yazio / Noom / WW: goal progress bar, weight chart with goal line, weekly summaries, streaks, red/amber/green states.
- Apple Health / Fitbit / Garmin / Whoop / Oura: baseline/healthy range bands, deltas vs previous period, rings/badges.

**Training / coaching**
- Trainerize / TrueCoach: assigned-vs-completed adherence %, measurement charts vs target, check-ins, goal progress, at-risk flags.
- Hevy / Strong: per-exercise PR + progression charts, volume distribution (weak goal layer — ours should combine both).

**Takeaways to adopt**
1. Target **band/zone** for range goals; dashed line for exact targets.
2. Smoothed **trend line + raw points**.
3. **Pace/trajectory** (required slope from baseline at start date to target at deadline) — actual above/below = ahead/behind; optional ETA.
4. Consistent status semantics/colors everywhere: met, on-track, behind/at-risk, missed.
5. Progress rings/sparklines on goal cards; milestone markers + achieved date + deadline marker.
6. Period comparison deltas ("this week vs last 4-week average").
7. Adherence/consistency grid (calendar heatmap or weekly grid).
8. Weekly check-in summary: 2–3 actionable statuses.
9. Progressive disclosure: Overview → tabs → exercise drilldown; one period control drives everything.
10. Coach layer: same client charts + adherence, check-ins, goal review notes, at-risk flags; roster aggregates.

## Information architecture

Client: Progress page tabs (process-focused; no projections/behind warnings)
- **Overview** — goal vs current (target line/band on chart, current value, progress %, achieved/remaining), **milestones-only feedback** (celebrate hits, no "behind" grading), simplified consistency summary (streak, weekly workouts, **assigned vs completed**), primary trend chart.
- **Strength** — exercise picker + progression graph (max / est. 1RM / volume) with current goal target line/band, PRs/PR list.
- **Body** — weight/body fat (+ later DEXA lean/fat/VAT) graph with target band/line; measurements list/photos link; no pace/projection.
- Clients are not shown detailed projections, ETAs, tolerance/at-risk diagnostics, or milestone analytics; goal status is not graded as on-track/behind.

Coach viewing a client (diagnostic layer): same goal/strength/body charts plus
- **Consistency** — detailed activity bar chart (week/month/year), adherence/compliance breakdown (assigned vs completed), muscle balance, volume distribution, **trend vs required pace, projection/ETA, tolerance/at-risk zones, milestone/deadline markers**, check-in review state, coach notes, at-risk indicator; no revenue in client tab. Coach can also view the plain client-style chart.
Coach dashboard/roster: aggregate active clients, adherence, at-risk clients, upcoming reviews, revenue/MRR.

Global controls (one bar above graphs, self-explanatory pill groups, no headings):
- Period: All / Week / Month / Year / Custom (+ date range).
- Progression metric: Max weight / Est. 1RM / Volume (Strength/Body).
- Activity metric: Workouts / Sets / Volume (coach Consistency view).
- Optional "Goals" overlay toggle when multiple goals could apply (default on for relevant goal).

## Goal model needed

Existing `client_goals`: title, metric_type, exercise name/id, unit, target_value, current_value, status, milestones, percent, overdue/at_risk, target_date (verify exact columns in `src/db.rs`).

Required/verify fields for visual overlays:
- `started_on`/baseline value + date (infer from creation or first metric point if missing).
- `target_date` (deadline) — required for pace/projection; optional for open-ended targets.
- `direction`: increase (strength, volume, reps, lean mass) vs decrease (body fat, weight loss, VAT) vs range (healthy range).
- `range_low` / `range_high` for band goals (body weight, body fat %, weekly volume, sessions/week, adherence %).
- `metric_type` coverage: workouts/week, sessions completed, sets, volume, exercise max/e1RM, body weight, body fat %, DEXA fields (lean/fat mass, VAT, bone density), habit adherence.
- `status` derivation: keep stored status for lifecycle; compute pace status dynamically.

## Status algorithm (proposed)

For each active goal:
- progress % = normalized fraction toward target from baseline (direction-aware).
- expected % at now = elapsed(start → now) / elapsed(start → target_date), clamped 0..1.
- **Met:** current >= target (or within range / crossed threshold) → achieved_at recorded.
- **On track:** progress >= expected − tolerance (default 5–10% or 1 week of pace).
- **Behind / At risk:** progress < expected − tolerance, or deadline within N days and not met (existing `at_risk`/`overdue` semantics aligned).
- **Missed:** target_date passed and not met.
- **Overdue** existing flag kept for coach attention.
- ETA/projection: from recent slope (e.g., 14/28-day linear regression or first-vs-last in period); show only if direction consistent and enough points; otherwise hide rather than guess.
- For open-ended/range goals without target_date: show band + progress against range only; no pace line.

## Chart component spec (shared primitives)

`StatChart` building blocks:
- axes/grid + compact tick labels; responsive SVG; hover/focus tooltips; period label.
- **series:** raw points (dots/bar) + optional smoothed trend line (moving average, window configurable by period).
- **targetLine:** dashed horizontal/step line with label + trophy/check for met.
- **targetBand:** shaded y-range (band goals) with label; starts at goal start date if timed.
- **paceLine:** dashed line from (start_date, baseline) to (target_date, target) for timed goals; optional projection cone shaded from last actual point to target date.
- **milestoneMarkers:** dots on line/time axis for milestone percentages/values, achieved dates.
- **deadlineMarker:** vertical line at target_date.
- **timeWindowShading:** goal active period highlighted.
- **statusColors:** success/on-track, warning/behind, danger/missed, muted/neutral using theme tokens, with accessible labels (not color alone).

`GoalSummaryStrip`:
- Card per active/recent goal: icon/title, metric/unit, current vs target, progress ring/bar, status pill, target date/achieved date, mini sparkline.
- Click: focus matching chart/tab.
- Group achieved/missed goals under a small "Completed / Missed" section or count chip.

`GoalCheckinCard`:
- Weekly/period summary: e.g., "Weight on pace", "2 sessions short of weekly plan", "Sleep below baseline", each with status + delta; generated from goals + adherence + metrics.

## Data/API changes (proposed)

- Extend `/api/stats` or add `/api/progress/summary` to return:
  - existing workout stats,
  - body metric series (weight, body fat %, + DEXA fields when added) for period/date range,
  - goals with computed pace fields (`baseline_value`, `baseline_date`, `expected_percent`, `status_pace`, `projected_date`, `eta_possible`),
  - adherence: assignments scheduled vs completed in period/overall,
  - check-in/readiness summaries (sleep/energy/stress/mood averages/trends) if useful.
- Keep single period (`start_date`/`end_date`/`date`) driving all series.
- Server-side authorization unchanged: self or authorized coach via `can_access_user`; coach roster aggregates separately.
- Goal updates: allow optional `baseline_value`, `started_on`, `target_date`, `range_low/high`, `direction` (migration + UI in goals panel); milestones already exist — ensure achieved milestone timestamps available.
- Body/DEXA: generic `body_metrics` plus future `dexa_scans` feed Body tab and goal overlays (lean/fat/VAT goals).

## Empty / edge states

- No goals: charts show trend only + hint "Add a goal in Goals tab to see target/pacing"; goal strip hidden.
- No matched data for goal metric: card says "No data yet" with how to log it.
- Sparse data: don't draw pace/projection if <2 points or zero elapsed time; avoid misleading straight lines.
- Multiple active goals same metric: show newest/primary on chart + allow selection; list all in strip.
- Units mismatch (kg vs lb goals/sets): convert to display unit consistently, label unit clearly.
- Archived sessions excluded; imported planned/zero-set sessions don't count as completed volume but do count as scheduled/planned if assignments.
- Historical achieved/missed goals remain visible (toggle) but don't overlay unless selected.

## Phased plan

1. **Goal data model + status service:** normalize goal fields, pace computation, API additions; unit tests for pace/status edges.
2. **Shared chart primitives:** target line/band, pace line, markers, responsive tooltips; reuse in existing progression/consistency charts.
3. **Client Progress revamp:** Overview (goal strip + KPIs + deltas), Strength (goal overlays), Body (weight/body fat series + goal overlays).
4. **Coach client stats:** Consistency (activity chart, adherence/compliance, muscle balance, volume distribution) + goal/check-in context; roster aggregates.
5. **Later:** DEXA import/scan fields in Body; weekly check-in/habit targets; reports export; baseline smoothing improvements.

## Decisions

- **Goal baseline (required for pace/status):** every goal stores `baseline_value` + `baseline_date`. On goal creation, if no baseline is known/available for that metric, warn and require the user to either enter the baseline now, or log a session/measurement with current values first. Goals without a baseline cannot show pace/on-track status (trend/target only, or blocked until baseline provided).

- **Client celebrations:** stronger celebration — modal/confetti for goal completion, celebratory toast for milestones (with `prefers-reduced-motion` fallback to simple toast/banner).
- **Achieved/missed goals lifecycle:** achieved/missed goals stay inline for **30 days** (celebration/result visible), then move to a collapsed "Completed / Ended" section; can still view/unarchive; achieved/missed dates preserved.
- **Weekly check-in (both):** coach view shows an auto-generated weekly summary from existing data: adherence/assigned-vs-completed, body trend (weight/body fat), **aggregated pre-session readiness** (sleep/energy/stress/mood averages/trends from session check-ins), recent sessions/PRs, last active date. In addition, an optional scheduled **client weekly check-in form** captures weight/measurements/photos, weekly reflection/blockers, wins/scheduling — and asks sleep/energy only if no session check-ins exist that week (no duplication of per-session readiness). Coach reviews submissions like intake forms.
- **Projection/ETA display (coach):** shown in **both** places — goal summary card/strip ("Projected: <date>" / pace status) and on the chart as a dashed projection/pace line crossing the target; with an explicit **show/hide toggle** for projections/pace overlays in coach view.
- **Goal metric coverage v1:** core set — exercise (max weight, est. 1RM, heaviest weight, session volume, max reps), body (weight, body fat %), training (workouts/week, completed sets, volume) — **plus DEXA metrics via generic CSV upload** (lean mass, fat mass, visceral fat, bone density/BMC; flexible column mapping + editable preview; PDF later). DEXA upload/CSV import is in scope alongside the stats revamp.
- **Range goals in v1:** goals support either single target or low/high target range; charts render shaded band; met when current value is inside band; pace computed direction-aware toward the nearest boundary (for decrease goals toward low bound? use target band entry).
- **Pace tolerance:** default **10%** tolerance for all goals; coach can override tolerance per goal (editable field on goal, e.g., 5–25%); client never sees tolerance/pace status.
- **Coach pace status (tolerance bands):** timed goals compute expected progress (elapsed/total time) and actual direction-aware progress from baseline → smoothed current/target. Green/on pace if within tolerance (default ~10%); amber/off pace if below tolerance and deadline not passed (show behind % + projection/ETA when enough points); red/missed if target_date passed unmet; met = target reached (achieved date; late achievement marked "met late"). Open-ended/no target_date goals show target line/band only, no pace color. No baseline → "baseline missing" prompt. Pace colors/statuses are coach-only.
- **Trend smoothing (top-app style):** body metrics (weight/body fat, later DEXA) use a smoothed trend (EMA / ~7-day or last-7-entry moving average) as the primary line with raw entries as optional faint dots; pace/projection computed from smoothed trend. Strength/training uses raw session points (+ PR markers, optional light trend/regression line); projections only with enough points/consistent direction. Consistency/volume shown as aggregated bars.
- **Backfill existing goals without baseline:** automatically set baseline_date = goal created_at and baseline_value = nearest metric value around that date (latest at/before, else first after); editable; if no data point exists, flag "baseline missing" and prompt user to enter baseline or log a measurement/session.
- **Client vs coach detail split:** Clients see simple goal visualization only — chart with the current goal target line/band, actual values, current vs target/progress %, achieved/remaining; no pace lines, projections/ETAs, tolerance diagnostics, or milestone analytics. Coaches see the detailed version: smoothed trend vs required pace, projection/ETA, tolerance/at-risk zones, milestone/deadline markers, adherence, check-ins, notes; coach can also view the plain client-style chart.

- **Adherence / assigned-vs-completed (top-app style):** completion strictly tied to the assigned workout (`workout_assignments.completed_at`; Start assigned workout auto-marks; coach can manually mark complete/waive). Late completion still counts as completed, attributed to the assignment's scheduled period. Denominator = assignments scheduled up to the period end (future assignments excluded). Unlinked logged sessions count as activity/consistency, not assignment compliance; show them separately. Coach sees detailed compliance (per-client + roster); client sees simple assigned-vs-completed + streak.

## Open questions

