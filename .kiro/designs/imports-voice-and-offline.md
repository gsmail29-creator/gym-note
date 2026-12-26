# Low-Level Design: Imports, Voice, and Offline

## Behavior

- **TrainHeroic import**: authenticated `POST /api/import/trainheroic/parse` (≤15 MB CSV) parses to session/block/set payloads without writing; `POST /api/import/trainheroic/batch` transactionally creates sessions/blocks/sets, skipping duplicates and returning imported/skipped counts. Account modal uploads CSV client-side, batches of 20 with progress/status.
- **Voice**: authenticated `POST /api/voice/transcribe` (audio ≤5 MB) proxies to `GYM_NOTE_WHISPER_ADDR` (default `127.0.0.1:3001`) and returns Whisper JSON; errors 400 empty / 502 upstream. Frontend `VoiceLogFab` records via `MediaRecorder` with auto-silence stop, soft-selects active exercise, parses commands: `log`, `multi_log`, `add_sets`, `delta`, `same`, `done`, `delete`, `note`, `exercise_note`, `set_type`, `rest` start/pause/reset, `switch` next/prev, `encourage` (handles hundreds/ordinals/decimals).
- **Offline**: localStorage cache per user (`gymnote:cache:v1:<userId>` sessions + details) and mutation outbox (`gymnote:outbox:v1`) supporting updateSet/createSet/deleteSet/updateBlock/updateSession with temp IDs. Flush in order on online/focus/visibility/10s visible sync; optimistically update UI; offline banner + pending count; pull-to-refresh triggers sync. Silent background sync skips while an input is focused.
- **PWA/mobile**: VitePWA manifest (standalone) + generated service worker, API navigation denylist; mobile CSS forces 16px inputs (prevent iOS zoom) and hides root horizontal overflow; set videos stored locally.

## Data / files

- `web/src/offline.ts` (cache/outbox helpers, `flushOutbox`, `syncOutbox`); `scripts/whisper_server.py` (faster-whisper base.en CPU int8); `uploads/videos`.

## API / UI

- `/api/import/trainheroic/parse|batch`, `/api/voice/transcribe`, `/api/sets/{id}/video`.
- Frontend: `AccountModal` import UI, `VoiceLogFab` + `parseVoiceCommand`/`matchBlockInTranscript`, offline hooks/sync effects in `WorkoutApp`, `web/vite.config.ts`.

## Tests

Integration tests currently do **not** cover import, voice proxy, or video endpoints; frontend offline/voice flows have no automated browser tests. Verified by build + manual smoke tests. Add backend tests for import parse/batch when modifying.

## Gaps

No true push notifications/background timers, offline program editing/chat, upload quotas/backups, or cloud storage.

## Notifications (in-app + web push)

- Tables: `notifications` (user_id, actor_id, workspace_id, session_id, kind, title, body, read_at, created_at), `push_subscriptions` (user_id, endpoint UNIQUE, p256dh, auth), `server_config` (auto-generated VAPID private key).
- APIs: `GET /api/notifications` `{notifications, unread_count}`, `PATCH /api/notifications/{id}/read`, `PATCH /api/notifications/read-all`, `GET /api/push/public-key`, `POST /api/push/subscribe|unsubscribe`.
- Events: invite/coach invite/invite response, assignment created, per-set/exercise comment (both directions), session comment (coach→client only when `feedback_shared`; client→coaches), review completed, shared overall feedback/grade, booking request/approval/decline/cancel. Self-notifications skipped.
- Push: async `sad-web-push` (pure Rust, hyper/rustls) using stored VAPID key; deletes subscriptions on 404/410. Frontend bell dropdown polls every 15s while visible, marks read/all read, enables push via Notification permission + ServiceWorker `PushManager.subscribe`; `web/public/push-sw.js` handles `push` and `notificationclick`, imported into generated SW via Workbox `importScripts`.
- Tests: `notifications_cover_invites_assignments_reviews_comments_bookings_and_push`; actual push delivery not covered automatically.
