// API client for the gym-note Rust backend.
//
// The TypeScript types below mirror the serde structs in src/lib.rs exactly
// (same field names, same nullability). Rust's Option<T> becomes "T | null"
// in responses, and optional request fields can simply be left out.

// ---------- Types ----------

export type WeightUnit = "lb" | "kg";

export const GOALS = ["full_body", "specific_day", "cardio", "custom"] as const;
export type Goal = (typeof GOALS)[number];

export const GOAL_LABELS: Record<Goal, string> = {
  full_body: "Full Body",
  specific_day: "Specific Day",
  cardio: "Cardio & Conditioning",
  custom: "Custom",
};

export const MUSCLE_GROUPS = [
  "chest",
  "back",
  "legs",
  "shoulders",
  "biceps",
  "triceps",
  "core",
  "conditioning",
] as const;
export type MuscleGroup = (typeof MUSCLE_GROUPS)[number];

/** Mirrors Rust: SessionSummary (GET /api/sessions, POST/PATCH /api/sessions...). */
export interface SessionSummary {
  id: number;
  user_id: number;
  created_by: number | null;
  subscription_id: number | null;
  supervised: boolean;
  title: string;
  notes: string | null;
  created_at: string; // SQLite datetime, UTC: "YYYY-MM-DD HH:MM:SS"
  session_date: string; // "YYYY-MM-DD"
  weight_unit: WeightUnit;
  readiness_sleep: number | null; // 1..=5
  readiness_energy: number | null; // 1..=5
  readiness_stress: number | null; // 1..=5 (lower = calmer)
  readiness_mood: number | null; // 1..=5
  goal: Goal | null;
  post_rpe: number | null; // 1..=10
  post_feeling: number | null; // 1..=5
  duration_seconds: number | null;
  finished_at: string | null;
}

export type SetType = "working" | "warmup" | "drop" | "failure";

/** Mirrors Rust: SetResponse. */
export interface WorkoutSet {
  id: number;
  set_number: number;
  weight: number | null;
  reps: number | null;
  completed: boolean;
  notes: string | null;
  set_type: SetType;
  has_video?: boolean;
}

/** Mirrors Rust: ExercisePrBest. */
export interface ExercisePrBest {
  best_weight: number | null;
  best_e1rm: number | null;
  best_volume: number | null;
}

/** Mirrors Rust: LastTimeBlock (the most recent earlier time this exercise was done). */
export interface LastTimeBlock {
  session_id: number;
  session_date: string; // "YYYY-MM-DD"
  session_title: string;
  weight_unit: WeightUnit;
  notes: string | null;
  sets: WorkoutSet[];
}

/** Mirrors Rust: BlockResponse. */
export interface Block {
  id: number;
  exercise_name: string;
  block_type: string; // "strength" | "conditioning"
  exercise_id: number | null;
  muscle_group: string | null;
  weight_unit: WeightUnit; // per-exercise unit ("lb" | "kg")
  notes: string | null; // overall exercise note (auto-syncs set notes)
  superset_group: string | null;
  sets: WorkoutSet[];
  last_time: LastTimeBlock | null;
  pr_best: ExercisePrBest | null;
}

/** Mirrors Rust: SessionResponse (GET /api/sessions/{id}). */
export interface SessionDetail extends SessionSummary {
  blocks: Block[];
}

/** Mirrors Rust: CreateSessionRequest. Only "title" is required. */
export interface CreateSessionRequest {
  title: string;
  notes?: string;
  user_id?: number; // omitted -> backend uses the first (default) user
  created_by?: number;
  subscription_id?: number;
  session_date?: string; // "YYYY-MM-DD", omitted -> today
  weight_unit?: WeightUnit; // omitted -> "lb"
  readiness_sleep?: number;
  readiness_energy?: number;
  readiness_stress?: number;
  readiness_mood?: number;
  goal?: Goal;
  template_id?: number; // pre-populate from a template (not with copy_from_session_id)
  copy_from_session_id?: number; // repeat a past session's exercises with empty sets
  assignment_id?: number; // marks an assigned workout completed when started
}

/** Mirrors Rust: UpdateSessionRequest (PATCH /api/sessions/{id}). */
export interface UpdateSessionRequest {
  title?: string;
  notes?: string;
  session_date?: string;
  weight_unit?: WeightUnit;
  readiness_sleep?: number;
  readiness_energy?: number;
  readiness_stress?: number;
  readiness_mood?: number;
  goal?: Goal | "";
  post_rpe?: number;
  post_feeling?: number;
  duration_seconds?: number;
  finished_at?: string;
}

/** Mirrors Rust: TemplateBlockResponse. */
export interface TemplateBlock {
  id: number;
  exercise_id: number | null;
  exercise_name: string;
  muscle_group: string | null;
  block_type: string;
  default_sets: number;
  sort_order: number;
}

/** Mirrors Rust: TemplateResponse. */
export interface WorkoutTemplate {
  id: number;
  user_id: number | null;
  name: string;
  goal: Goal;
  is_builtin: boolean;
  created_at: string;
  blocks: TemplateBlock[];
}

export interface CreateTemplateRequest {
  name: string;
  goal?: Goal;
  user_id?: number;
  blocks?: {
    exercise_id?: number;
    exercise_name?: string;
    muscle_group?: string;
    block_type?: BlockType;
    default_sets?: number;
  }[];
}

export type BlockType = "strength" | "conditioning";

/** Mirrors Rust: CreateBlockRequest. Send exercise_name and/or exercise_id. */
export interface CreateBlockRequest {
  exercise_name?: string;
  exercise_id?: number;
  muscle_group?: string;
  block_type: BlockType;
  notes?: string;
  sort_order?: number;
  weight_unit?: WeightUnit; // omitted -> "lb"
  superset_group?: string;
}

/** Mirrors Rust: UpdateBlockRequest (PATCH /api/blocks/{id}). notes: "" clears. */
export interface UpdateBlockRequest {
  weight_unit?: WeightUnit;
  convert_weights?: boolean; // when true and the unit changes, convert every set weight
  notes?: string;
  exercise_id?: number;
  exercise_name?: string;
  muscle_group?: string;
  block_type?: string;
  sort_order?: number;
  superset_group?: string;
}

/** Mirrors Rust: CreateSetRequest. */
export interface CreateSetRequest {
  set_number?: number;
  weight?: number;
  reps?: number;
  completed?: boolean;
  notes?: string;
  set_type?: SetType;
}

/** Mirrors Rust: UpdateSetRequest. notes: "" clears the note. */
export interface UpdateSetRequest {
  weight?: number;
  reps?: number;
  completed?: boolean;
  notes?: string;
  set_number?: number;
  set_type?: SetType;
}

/** Mirrors Rust: ExerciseResponse. */
export interface Exercise {
  id: number;
  name: string;
  muscle_group: MuscleGroup;
  equipment: string | null;
  is_custom: boolean;
  created_at: string;
}

/** Mirrors Rust: CreateExerciseRequest. */
export interface CreateExerciseRequest {
  name: string;
  muscle_group: MuscleGroup;
  equipment?: string;
}

/** Mirrors Rust: RecoveryCheckResponse. */
export interface RecoveryCheck {
  same_exercise_dates: string[];
  same_muscle_dates: string[];
  warning: string | null;
}

// ---------- Errors ----------

/** A failed API call. status is 0 when the backend could not be reached at all. */
export class ApiError extends Error {
  status: number;

  constructor(message: string, status: number) {
    super(message);
    this.name = "ApiError";
    this.status = status;
  }

  /** True when the request never got a response from the Rust server. */
  get isNetworkError(): boolean {
    return this.status === 0;
  }
}

// ---------- Low-level request helper ----------

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      headers: body === undefined ? undefined : { "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
      // Send the HttpOnly session cookie with every request (incl. through the Vite proxy).
      credentials: "include",
    });
  } catch {
    // fetch() only throws when the server can't be reached (or the dev proxy
    // couldn't connect to it).
    throw new ApiError("Could not reach the gym-note backend.", 0);
  }

  if (!response.ok) {
    // Vite's proxy answers 500/502/504 when the backend on port 3000 is down.
    if ([500, 502, 503, 504].includes(response.status)) {
      throw new ApiError(
        "The gym-note backend returned a server error (is it running on port 3000?).",
        response.status,
      );
    }
    // Auth endpoints return { "error": "..." }; show that message when present.
    const text = await response.text().catch(() => "");
    let message = "";
    try {
      const parsed = text ? JSON.parse(text) : null;
      if (parsed && typeof parsed.error === "string") message = parsed.error;
    } catch {
      // Not JSON: fall back to the generic message.
    }
    if (message) throw new ApiError(message, response.status);
    if (response.status === 401) {
      throw new ApiError("Please sign in again.", 401);
    }
    if (response.status === 409) {
      throw new ApiError("That already exists (duplicate).", 409);
    }
    throw new ApiError("Request failed (" + response.status + " " + response.statusText + ").", response.status);
  }

  // 204 No Content (e.g. DELETE) has no body to parse.
  if (response.status === 204) {
    return undefined as T;
  }
  const text = await response.text();
  return (text === "" ? undefined : JSON.parse(text)) as T;
}

function query(params: Record<string, string | number | boolean | undefined>): string {
  const q = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined && value !== "") q.set(key, String(value));
  }
  const s = q.toString();
  return s ? "?" + s : "";
}

// ---------- Sessions ----------

/** GET /api/sessions -> newest first. Optional filters: user_id, date, month, archived. */
export function listSessions(
  filters: { user_id?: number; date?: string; month?: string; archived?: boolean } = {},
): Promise<SessionSummary[]> {
  return request<SessionSummary[]>("GET", "/api/sessions" + query(filters));
}

/** POST /api/sessions -> 201 + the created session. user_id is optional. */
export function createSession(body: CreateSessionRequest): Promise<SessionSummary> {
  return request<SessionSummary>("POST", "/api/sessions", body);
}

/** GET /api/sessions/{id} -> session with its blocks and sets. */
export function getSession(sessionId: number): Promise<SessionDetail> {
  return request<SessionDetail>("GET", "/api/sessions/" + sessionId);
}

/** DELETE /api/sessions/{id} -> 204 No Content. Soft-archives the session (data is kept). */
export function deleteSession(sessionId: number): Promise<void> {
  return request<void>("DELETE", "/api/sessions/" + sessionId);
}

/** POST /api/sessions/{id}/restore -> 200 + the restored session summary. */
export function restoreSession(sessionId: number): Promise<SessionSummary> {
  return request<SessionSummary>("POST", "/api/sessions/" + sessionId + "/restore", {});
}

/** POST /api/sessions/{id}/reset -> hard-resets all logged sets/notes/survey while keeping exercises. */
export function resetSession(sessionId: number): Promise<SessionDetail> {
  return request<SessionDetail>("POST", "/api/sessions/" + sessionId + "/reset", {});
}

export interface CopySessionRequest {
  title: string;
  session_date: string;
  as_fresh?: boolean;
}

/** POST /api/sessions/{id}/copy -> 201 + the copied session with blocks/sets. */
export function copySession(sessionId: number, body: CopySessionRequest): Promise<SessionDetail> {
  return request<SessionDetail>("POST", "/api/sessions/" + sessionId + "/copy", body);
}

/** PATCH /api/sessions/{id} -> updated session summary. */
export function updateSession(sessionId: number, body: UpdateSessionRequest): Promise<SessionSummary> {
  return request<SessionSummary>("PATCH", "/api/sessions/" + sessionId, body);
}

// ---------- Blocks & sets ----------

/** POST /api/sessions/{id}/blocks -> 201 + the new block (sets: []). */
export function createBlock(sessionId: number, body: CreateBlockRequest): Promise<Block> {
  return request<Block>("POST", "/api/sessions/" + sessionId + "/blocks", body);
}

/** PATCH /api/blocks/{id} -> the updated block (with its sets). */
export function updateBlock(blockId: number, body: UpdateBlockRequest): Promise<Block> {
  return request<Block>("PATCH", "/api/blocks/" + blockId, body);
}

/** DELETE /api/blocks/{id} -> 204; soft-archives the exercise block. */
export function deleteBlock(blockId: number): Promise<void> {
  return request<void>("DELETE", "/api/blocks/" + blockId);
}

/** POST /api/blocks/{id}/restore -> unarchives a soft-archived exercise block. */
export function restoreBlock(blockId: number): Promise<Block> {
  return request<Block>("POST", "/api/blocks/" + blockId + "/restore", {});
}

/** POST /api/blocks/{id}/sets -> 201 + the new set. */
export function createSet(blockId: number, body: CreateSetRequest): Promise<WorkoutSet> {
  return request<WorkoutSet>("POST", "/api/blocks/" + blockId + "/sets", body);
}

/** PATCH /api/sets/{id} -> the updated set. Only the fields you send change. */
export function updateSet(setId: number, body: UpdateSetRequest): Promise<WorkoutSet> {
  return request<WorkoutSet>("PATCH", "/api/sets/" + setId, body);
}

/** DELETE /api/sets/{id} -> 204 No Content. Removes the set and renumbers remaining sets. */
export function deleteSet(setId: number): Promise<void> {
  return request<void>("DELETE", "/api/sets/" + setId);
}

/** POST /api/sets/{id}/video -> 200 + updated WorkoutSet with has_video=true. */
export async function uploadSetVideo(setId: number, file: File): Promise<WorkoutSet> {
  const res = await fetch("/api/sets/" + setId + "/video", {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": file.type || "video/mp4" },
    body: file,
  });
  if (!res.ok) {
    const body = await res.text();
    throw new ApiError(body || "Video upload failed", res.status);
  }
  return (await res.json()) as WorkoutSet;
}

/** DELETE /api/sets/{id}/video -> 204 No Content. */
export function deleteSetVideo(setId: number): Promise<void> {
  return request<void>("DELETE", "/api/sets/" + setId + "/video");
}

/** POST /api/voice/transcribe -> { text } via local Whisper server. */
export async function transcribeAudio(blob: Blob): Promise<{ text: string }> {
  const res = await fetch("/api/voice/transcribe", {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": blob.type || "audio/webm" },
    body: blob,
  });
  if (!res.ok) {
    const text = await res.text();
    const msg = text.trim().startsWith("<") ? `Transcription failed (${res.status})` : text || `Transcription failed (${res.status})`;
    throw new ApiError(msg, res.status);
  }
  return (await res.json()) as { text: string };
}

// ---------- Exercise library & recovery ----------

/** GET /api/exercises -> ordered by muscle_group, name. */
export function listExercises(filters: { muscle_group?: string; q?: string } = {}): Promise<Exercise[]> {
  return request<Exercise[]>("GET", "/api/exercises" + query(filters));
}

/** POST /api/exercises -> 201 + custom exercise (409 if the name already exists). */
export function createExercise(body: CreateExerciseRequest): Promise<Exercise> {
  return request<Exercise>("POST", "/api/exercises", body);
}

/** GET /api/recovery-check -> recent same-exercise / same-muscle dates + warning. */
export function recoveryCheck(params: {
  date?: string;
  exercise_name?: string;
  muscle_group?: string;
  user_id?: number;
}): Promise<RecoveryCheck> {
  return request<RecoveryCheck>("GET", "/api/recovery-check" + query(params));
}

// ---------- Workout templates ----------

/** GET /api/templates -> built-in templates first, then saved ones. */
export function listTemplates(filters: { goal?: Goal; user_id?: number } = {}): Promise<WorkoutTemplate[]> {
  return request<WorkoutTemplate[]>("GET", "/api/templates" + query(filters));
}

/** POST /api/templates -> 201 + the created custom template. */
export function createTemplate(body: CreateTemplateRequest): Promise<WorkoutTemplate> {
  return request<WorkoutTemplate>("POST", "/api/templates", body);
}

export interface UpdateTemplateRequest {
  name?: string;
  goal?: Goal;
  blocks?: CreateTemplateRequest["blocks"];
}

/** PATCH /api/templates/{id} -> updated template. */
export function updateTemplate(templateId: number, body: UpdateTemplateRequest): Promise<WorkoutTemplate> {
  return request<WorkoutTemplate>("PATCH", "/api/templates/" + templateId, body);
}

/** DELETE /api/templates/{id} -> 204 (soft-archives a custom template). */
export function deleteTemplate(templateId: number): Promise<void> {
  return request<void>("DELETE", "/api/templates/" + templateId);
}

/** POST /api/sessions/{id}/save-template -> 201 + template built from the session's blocks. */
export function saveSessionAsTemplate(
  sessionId: number,
  body: { name?: string; goal?: Goal } = {},
): Promise<WorkoutTemplate> {
  return request<WorkoutTemplate>("POST", "/api/sessions/" + sessionId + "/save-template", body);
}

/** Mirrors Rust: TemplateScheduleEntry (day_of_week: 0=Mon..6=Sun). */
export interface TemplateScheduleEntry {
  day_of_week: number;
  template_id: number;
  template_name: string;
  goal: Goal;
}

/** GET /api/template-schedule -> logged-in user's assigned templates by weekday. */
export function getTemplateSchedule(): Promise<TemplateScheduleEntry[]> {
  return request<TemplateScheduleEntry[]>("GET", "/api/template-schedule");
}

/** PUT /api/template-schedule/{day} -> assigns a template (or null to clear) and returns the full schedule. */
export function setTemplateScheduleDay(
  dayOfWeek: number,
  templateId: number | null,
): Promise<TemplateScheduleEntry[]> {
  return request<TemplateScheduleEntry[]>("PUT", "/api/template-schedule/" + dayOfWeek, {
    template_id: templateId,
  });
}

// ---------- Auth ----------

/** Mirrors Rust: UserSummary. Never includes the password hash. */
export interface User {
  id: number;
  name: string;
  email: string;
  phone: string | null;
  role: string; // "client" | "trainer"
  is_admin: boolean;
  default_weight_unit: WeightUnit;
  default_rest_sec: number;
  warn_minutes: number;
}

export interface RegisterRequest {
  name: string;
  email: string;
  password: string;
  phone?: string;
  role?: "client" | "trainer";
  invite_code?: string; // required unless this is the first-time admin setup
}

export interface UpdateMeRequest {
  name?: string;
  phone?: string; // "" clears the phone
  current_password?: string;
  new_password?: string;
  default_weight_unit?: WeightUnit;
  default_rest_sec?: number;
  warn_minutes?: number;
  role?: "client" | "trainer";
}

/** GET /api/auth/me -> the logged-in user (throws ApiError 401 when not signed in). */
export function getMe(): Promise<User> {
  return request<User>("GET", "/api/auth/me");
}

/** POST /api/auth/register -> 201 + user, and sets the session cookie. */
export function register(body: RegisterRequest): Promise<User> {
  return request<User>("POST", "/api/auth/register", body);
}

/** POST /api/auth/login -> 200 + user, and sets the session cookie. */
export function login(body: { email: string; password: string }): Promise<User> {
  return request<User>("POST", "/api/auth/login", body);
}

/** POST /api/auth/logout -> 204; clears the session cookie. */
export function logout(): Promise<void> {
  return request<void>("POST", "/api/auth/logout", {});
}

/** PATCH /api/auth/me -> updated user. */
export function updateMe(body: UpdateMeRequest): Promise<User> {
  return request<User>("PATCH", "/api/auth/me", body);
}

// ---------- Invite-only sign-up & admin ----------

export type SignupStatus = "pending" | "approved" | "rejected" | "used";

/** Mirrors Rust: SignupRequestRow. */
export interface SignupRequest {
  id: number;
  email: string;
  status: SignupStatus;
  flagged_reason: string | null;
  expires_at: string | null;
  created_at: string;
}

/** GET /api/auth/status -> whether the first admin account still needs to be created. */
export function getAuthStatus(): Promise<{ needs_setup: boolean }> {
  return request<{ needs_setup: boolean }>("GET", "/api/auth/status");
}

/** POST /api/auth/request-access -> waitlist request. "website" is the hidden honeypot field. */
export function requestAccess(email: string, website = ""): Promise<{ message: string }> {
  return request<{ message: string }>("POST", "/api/auth/request-access", { email, website });
}

/** GET /api/admin/signup-requests -> newest first (admin only). */
export function listSignupRequests(): Promise<SignupRequest[]> {
  return request<SignupRequest[]>("GET", "/api/admin/signup-requests");
}

/** POST /api/admin/signup-requests/{id}/approve -> request + the plain invite code (shown once). */
export function approveSignupRequest(id: number): Promise<{ request: SignupRequest; invite_code: string }> {
  return request<{ request: SignupRequest; invite_code: string }>(
    "POST",
    "/api/admin/signup-requests/" + id + "/approve",
    {},
  );
}

/** POST /api/admin/signup-requests/{id}/reject -> updated request. */
export function rejectSignupRequest(id: number): Promise<SignupRequest> {
  return request<SignupRequest>("POST", "/api/admin/signup-requests/" + id + "/reject", {});
}

/** DELETE /api/admin/signup-requests/{id} -> 204. */
export function deleteSignupRequest(id: number): Promise<void> {
  return request<void>("DELETE", "/api/admin/signup-requests/" + id);
}

/** POST /api/admin/signup-requests/purge-flagged -> { deleted }. */
export function purgeFlaggedRequests(): Promise<{ deleted: number }> {
  return request<{ deleted: number }>("POST", "/api/admin/signup-requests/purge-flagged", {});
}

// ---------- Stats ----------

export interface BestWeight {
  exercise_name: string;
  weight: number;
  unit: WeightUnit;
  reps: number | null;
  session_date: string;
}

export interface WeeklyStat {
  week_start: string; // "YYYY-MM-DD" (Monday)
  workouts: number;
  completed_sets: number;
  volume: number;
}

export interface MonthlyStat {
  month: string; // "YYYY-MM"
  workouts: number;
  completed_sets: number;
  volume: number;
}

export interface YearlyStat {
  year: string; // "YYYY"
  workouts: number;
  completed_sets: number;
  volume: number;
}

export interface MuscleGroupStat {
  muscle_group: string;
  sets: number;
}

export interface ProgressionPoint {
  session_date: string; // "YYYY-MM-DD"
  session_id: number;
  max_weight: number;
  est_1rm: number;
  volume: number;
  best_reps: number | null;
  sets: number;
}

/** Mirrors Rust: StatsResponse (GET /api/stats). Archived sessions are excluded. */
export interface Stats {
  unit: WeightUnit;
  total_workouts: number;
  this_week: number;
  this_month: number;
  weekly_streak: number;
  completed_sets: number;
  best_weights: BestWeight[];
  weekly_activity: WeeklyStat[];
  monthly_activity: MonthlyStat[];
  yearly_activity: YearlyStat[];
  muscle_groups: MuscleGroupStat[];
  exercises: string[];
  progression_exercise: string | null;
  progression: ProgressionPoint[];
}

/** GET /api/stats -> stats for the logged-in user (401 if not signed in). */
export function getStats(
  params: {
    unit?: WeightUnit;
    date?: string;
    exercise?: string;
    start_date?: string;
    end_date?: string;
    user_id?: number;
  } = {},
): Promise<Stats> {
  return request<Stats>("GET", "/api/stats" + query(params));
}

// ---------- Trainer coaching: roster, links, assignments, feedback ----------

export interface TrainerClientLink {
  id: number;
  trainer_id: number;
  client_id: number;
  status: string;
  calendar_shared: boolean;
  created_at: string;
}

export interface RosterClient {
  relationship_id: number;
  status: string;
  calendar_shared: boolean;
  created_at: string;
  id: number;
  name: string;
  email: string;
  phone: string | null;
  last_session_date: string | null;
  total_sessions: number;
  unreviewed_sessions: number;
  sessions_this_week: number;
}

export interface CoachLink {
  relationship_id: number;
  status: string;
  id: number;
  name: string;
  email: string;
  phone: string | null;
  role: string;
  calendar_shared: boolean;
  created_at: string;
}

export function getTrainerRoster(): Promise<RosterClient[]> {
  return request<RosterClient[]>("GET", "/api/trainer/clients");
}

export function addRosterClient(email: string): Promise<TrainerClientLink> {
  return request<TrainerClientLink>("POST", "/api/trainer/clients", { email });
}

export function getCoachLinks(): Promise<CoachLink[]> {
  return request<CoachLink[]>("GET", "/api/coach-links");
}

export function respondCoachLink(
  linkId: number,
  action: "accept" | "decline" | "end",
): Promise<TrainerClientLink> {
  return request<TrainerClientLink>("POST", "/api/trainer-clients/" + linkId + "/" + action, {});
}

export interface Assignment {
  id: number;
  trainer_id: number;
  client_id: number;
  template_id: number;
  template_name: string;
  scheduled_date: string | null;
  day_of_week: number | null;
  start_date: string | null;
  end_date: string | null;
  notes: string | null;
  created_at: string;
  completed_session_id: number | null;
  completed_at: string | null;
  template: WorkoutTemplate | null;
}

export interface CreateAssignmentRequest {
  client_id: number;
  template_id: number;
  scheduled_date?: string;
  day_of_week?: number;
  start_date?: string;
  end_date?: string;
  notes?: string;
}

export function listAssignments(clientId?: number): Promise<Assignment[]> {
  return request<Assignment[]>("GET", "/api/assignments" + query({ client_id: clientId }));
}

export function createAssignment(body: CreateAssignmentRequest): Promise<Assignment> {
  return request<Assignment>("POST", "/api/assignments", body);
}

export function updateAssignment(
  assignmentId: number,
  body: Omit<CreateAssignmentRequest, "client_id">,
): Promise<Assignment> {
  return request<Assignment>("PATCH", "/api/assignments/" + assignmentId, body);
}

export function deleteAssignment(assignmentId: number): Promise<void> {
  return request<void>("DELETE", "/api/assignments/" + assignmentId);
}

export interface SessionComment {
  id: number;
  session_id: number;
  author_id: number;
  author_name: string;
  author_role: string;
  body: string;
  created_at: string;
}

export interface SessionFeedback {
  comments: SessionComment[];
  reviewed_at: string | null;
  reviewed_by: number | null;
}

export function getSessionFeedback(sessionId: number): Promise<SessionFeedback> {
  return request<SessionFeedback>("GET", "/api/sessions/" + sessionId + "/comments");
}

export function addSessionComment(sessionId: number, body: string): Promise<SessionFeedback> {
  return request<SessionFeedback>("POST", "/api/sessions/" + sessionId + "/comments", { body });
}

export function setSessionReviewed(sessionId: number, reviewed: boolean): Promise<SessionFeedback> {
  return request<SessionFeedback>("PATCH", "/api/sessions/" + sessionId + "/review", { reviewed });
}

export function updateSessionComment(commentId: number, body: string): Promise<SessionFeedback> {
  return request<SessionFeedback>("PATCH", "/api/session-comments/" + commentId, { body });
}

export function deleteSessionComment(commentId: number): Promise<void> {
  return request<void>("DELETE", "/api/session-comments/" + commentId);
}

export interface ImportedSet {
  weight: number | null;
  reps: number | null;
  duration_sec: number | null;
  distance_m: number | null;
  calories: number | null;
  completed: boolean;
  notes: string | null;
}

export interface ImportedBlock {
  exercise_name: string;
  block_type: string;
  weight_unit: string;
  notes: string | null;
  sets: ImportedSet[];
}

export interface ImportedSession {
  session_date: string;
  title: string;
  notes: string | null;
  weight_unit: string;
  blocks: ImportedBlock[];
}

export interface ParseTrainHeroicResponse {
  sessions: ImportedSession[];
  total_rows: number;
  total_sets: number;
}

export interface ImportTrainHeroicBatchResponse {
  imported_sessions: number;
  skipped_sessions: number;
  imported_blocks: number;
  imported_sets: number;
}

/** POST /api/import/trainheroic/parse -> parses TrainHeroic CSV into grouped sessions. */
export async function parseTrainHeroicCsv(csvText: string): Promise<ParseTrainHeroicResponse> {
  let response: Response;
  try {
    response = await fetch("/api/import/trainheroic/parse", {
      method: "POST",
      headers: { "Content-Type": "text/plain" },
      body: csvText,
      credentials: "include",
    });
  } catch {
    throw new ApiError("Could not reach the gym-note backend.", 0);
  }
  if (!response.ok) {
    const text = await response.text().catch(() => "");
    let message = "";
    try {
      const parsed = text ? JSON.parse(text) : null;
      if (parsed && typeof parsed.error === "string") message = parsed.error;
    } catch {
      // ignore
    }
    throw new ApiError(message || "Failed to parse TrainHeroic CSV.", response.status);
  }
  return (await response.json()) as ParseTrainHeroicResponse;
}

/** POST /api/import/trainheroic/batch -> imports a batch of parsed sessions. */
export function importTrainHeroicBatch(
  sessions: ImportedSession[],
): Promise<ImportTrainHeroicBatchResponse> {
  return request<ImportTrainHeroicBatchResponse>("POST", "/api/import/trainheroic/batch", {
    sessions,
  });
}
