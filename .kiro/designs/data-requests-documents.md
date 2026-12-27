# Low-Level Design: Coach Data Requests & Private Client Documents

Status: draft / design only (no implementation yet).
Related: `workspaces-and-coaching.md`, `coach-dashboard-and-reviews.md`, `stats-goals.md`.

## Goal

Let a coach request specific client-provided data (body measurements, progress photos, DEXA scans, blood/lab reports, other documents/notes) and let the client upload them with explicit consent — while treating sensitive health data with strict privacy/access controls. Distinct from public exercise media and normal session uploads.

## Behavior

### Coach side
- From client profile (Treatment/Overview), coach creates a **data request**:
  - `kind`: `measurement` | `photo` | `dexa` | `blood_report` | `document` | `other`
  - title/instructions, due date (optional), request note, scope (coaching workspace only)
  - optional structured fields hint (e.g., weight/body fat) for `measurement`
- Request states: `pending` → `submitted` → `reviewed` (coach marks reviewed, optional note) / `canceled` / `expired`.
- Client profile shows **Documents & requests** list: requested items, submitted files, review status, upload date; coach can view/download; coach cannot browse client files not explicitly shared via submitted/consented requests.
- Coach can manually mark reviewed/request changes (reopen), cancel pending requests; cannot delete client files (client owns documents; coach may hide from own view).
- Notifications to client on request; to coach on submission.

### Client side
- Client sees a **Data requests** panel (in Forms or Progress → Body/Documents): request details, why/purpose, due date, privacy note; upload file or enter measurements.
- Upload requires explicit **“Share with my coach”** consent checkbox (default off? recommend must check; for self-upload, client can also keep private). Upload is tied to the request (`request_id`), workspace/coach relationship.
- Client can view/download own documents, replace/delete before/after submission (delete removes from coach view + storage unless retained by policy), revoke a share (coach loses access immediately).
- Uploads validated: type (PDF, JPEG/PNG/WebP, CSV for DEXA/blood data; maybe HEIC convert/reject), max size (e.g., 20–50MB), max count; reject executable/HTML/SVG; scan/virus consideration.
- Client is told: don't upload unless comfortable; only share what's needed; can ask questions in-person.

### Privacy / access control
- Access only:
  - owner client (always),
  - coach with active coach/owner role in the same workspace AND only for documents attached to a request shared to that workspace/coach (or explicitly granted).
- End coaching/reassignment/removal: coach access revoked; client keeps data.
- Every upload/download/view/delete logged (audit: user, action, document id, timestamp, IP) — no document contents in logs.
- No public/static serving: **do not** mount `uploads/medical` under `ServeDir`; serve only through authenticated endpoint.
- Storage hierarchy: `uploads/medical/<workspace_id>/<client_user_id>/<random_uuid>.<ext>` with random opaque filenames; original filename only in DB metadata (sanitized); never served by path.
- Encryption: HTTPS in transit; at rest rely on encrypted volume + optionally app-level encryption (per-user key) for sensitive files; backups encrypted/offsite.
- Retention: keep while coaching active + configurable retention after end (e.g., 90/365 days) or until client deletes; account deletion removes files + rows; support client data export (list + download links/zip).
- Consent record: store `consent_at`, `consent_text_version`, `shared_with_workspace_id`; client can withdraw consent (revoke).
- Privacy notice in UI + link to privacy policy; collect minimum data; blood reports optional and never required for app use.

## Data

Proposed tables (new migration):
- `data_requests(id, workspace_id, trainer_id, client_id, kind, title, instructions, due_date, status pending|submitted|reviewed|canceled|expired, coach_note, created_at, submitted_at, reviewed_at, reviewed_by)`
- `client_documents(id, client_id, workspace_id, request_id NULL, kind, title, notes, file_path, original_name, mime_type, size_bytes, sha256, shared_with_coach INTEGER, consent_at, consent_version, uploaded_at, deleted_at NULL)`
- Structured measurement entries can still go to `body_metrics` (with `request_id`/source optional) rather than files; DEXA upload stores file + later parsed fields in `dexa_scans` referencing document.
- `document_access_log(id, document_id, actor_id, action upload|view|download|delete|revoke|review, created_at, ip)`.

## API

Protected (`require_auth_middleware` + relationship checks):
- `GET /api/workspaces/{id}/clients/{client_id}/data-requests` — coach list for client
- `POST /api/workspaces/{id}/clients/{client_id}/data-requests` — create request
- `PATCH /api/data-requests/{id}` — cancel/reopen/mark reviewed (`status`, `coach_note`)
- `GET /api/me/data-requests` — client's requests + submitted docs
- `POST /api/me/documents` (multipart or upload endpoint) — upload for self / request (`request_id`, `consent_to_share`, metadata); body limit; authenticated
- `GET /api/me/documents` / `GET /api/me/documents/{id}/download` — owner download
- `DELETE /api/me/documents/{id}` — client delete/revoke
- `GET /api/workspaces/{id}/clients/{client_id}/documents` — coach list (only shared+active relationship)
- `GET /api/documents/{id}/download` — authenticated stream; checks owner or active coach with consent/shared; logs access
- `PATCH /api/me/documents/{id}` — revoke sharing / edit notes

No public static route for medical files. Downloads set `Content-Disposition: attachment`, `Content-Type` from stored metadata, `Cache-Control: private, no-store`, `X-Content-Type-Options: nosniff`.

## UI

- **Coach client profile tab “Documents”** (or under Overview): requests list (pending/submitted/reviewed), “Request data” modal (kind, instructions, due date), submitted files with preview/download, mark reviewed + note, cancel; client measurements timeline; blood/DEXA documents grouped; clear privacy/no-public-access note.
- **Client “Forms” page** (or Progress → Documents/Requests tab): pending requests cards with purpose/due date, upload/enter values, explicit share consent checkbox + privacy note, submitted docs list with download/delete/revoke; notifications.
- **DEXA upload** can feed the stats-goals Body tab (parsed preview → confirm → save scan record) later; file remains private document.
- Empty states, upload progress, file size/type errors, confirmation on delete/revoke.

## Tests

- Coach creates request → client sees → uploads with consent → coach can list/download; audit log entries.
- Without consent/active relationship: coach cannot list/download (403/404); revoked consent denies access.
- Client can delete/revoke; file removed/unlinked; own access works.
- Validation: mime/size/extension rejection, path traversal/original filename sanitization, no public URL serving.
- Workspace isolation: coach in another workspace cannot access.
- Structured measurement request updates `body_metrics`; request status transitions.

## Phased plan

1. Schema/migration + request create/list/update + client list + notifications.
2. Private document storage + authenticated upload/download/delete + access checks + logging.
3. Coach/client UI (Requests modal, Documents lists, consent/revoke flows).
4. DEXA/body metric integration (parse upload → preview → scan record/body_metrics).
5. Privacy polish: retention job, export/delete integration, encrypted backups docs, policy text.

## Decisions

- **Storage:** local private disk under `uploads/medical/...` now, behind a small storage abstraction so it can later move to private object storage (R2/S3) with authenticated/signed access; never publicly served.
- **Reports/exports:** private documents are never embedded/linked in client reports or exports; they stay only in the Documents/Requests area.
- **Legal/product text:** add a minimal in-app privacy notice now (what data is collected, why, who can see it, how to delete/contact); full ToS/privacy policy/breach process deferred for later before onboarding real clients.
- **Consent UX:** consent once per request — client checks "Share with my coach <name> for this request" on the request; that consent covers uploads for that request and is recorded with timestamp + consent text version; client can revoke/delete anytime.
- **Upload safety:** type/size/count limits; reject HTML/SVG/executables; images preview only via authenticated endpoint; PDFs served only as attachment download (`Content-Disposition: attachment`, `no-store`, `nosniff`), no inline rendering; no ClamAV/PDF sanitization for now.
- **Encryption at rest:** app-level AES-256 per uploaded medical file with a server key from env/config (not in DB); decrypt only when streaming to authorized user; plus encrypted host volume and encrypted offsite backups. Key rotation/backup documented.

## Gaps / open questions
- Retention / post-coaching access/delete/revoke policy + GDPR (export/erasure/retention): **deferred for later**; revisit before onboarding real clients.
