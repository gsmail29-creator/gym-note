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
  readiness_fatigue: number | null; // 1..=5
  readiness_work_stress: number | null; // 1..=5
  readiness_pain: number | null; // 1..=5
  pain_location: string | null;
  goal: Goal | null;
  post_rpe: number | null; // 1..=10
  post_feeling: number | null; // 1..=5
  duration_seconds: number | null;
  finished_at: string | null;
  reviewed_at: string | null;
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
export interface RepMaxBest {
  reps: number;
  weight: number;
}

export interface ExercisePrBest {
  best_weight: number | null;
  best_e1rm: number | null;
  best_volume: number | null;
  rep_maxes?: RepMaxBest[];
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
  readiness_fatigue?: number;
  readiness_work_stress?: number;
  readiness_pain?: number;
  pain_location?: string;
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
  readiness_fatigue?: number;
  readiness_work_stress?: number;
  readiness_pain?: number;
  pain_location?: string;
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
  target_reps: string;
  rest_sec: number | null;
  target_weight: string;
  notes: string;
  superset_group: number | null;
}

/** Mirrors Rust: TemplateResponse. */
export interface WorkoutTemplate {
  id: number;
  user_id: number | null;
  workspace_id?: number | null;
  name: string;
  goal: Goal;
  is_builtin: boolean;
  created_at: string;
  description: string;
  duration_min: number | null;
  level: string;
  tags: string;
  assigned_count: number;
  blocks: TemplateBlock[];
}

export interface TemplateBlockInput {
  exercise_id?: number;
  exercise_name?: string;
  muscle_group?: string;
  block_type?: BlockType;
  default_sets?: number;
  target_reps?: string;
  rest_sec?: number;
  target_weight?: string;
  notes?: string;
  superset_group?: number;
}

export interface CreateTemplateRequest {
  name: string;
  goal?: Goal;
  user_id?: number;
  workspace_id?: number;
  description?: string;
  duration_min?: number;
  level?: string;
  tags?: string;
  blocks?: TemplateBlockInput[];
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
  description: string;
  cues: string;
  keywords: string;
  secondary_muscles: string;
  created_by: number | null;
  is_favorite: boolean;
}

export interface ExerciseRecentSession {
  session_id: number;
  session_date: string;
  title: string;
}

export interface ExerciseHistory {
  total_sessions: number;
  last_performed: string | null;
  best_weight: number | null;
  best_weight_unit: string;
  best_weight_reps: number | null;
  best_weight_date: string | null;
  recent_sessions: ExerciseRecentSession[];
}

export interface ExerciseMedia {
  id: number;
  kind: string;
  url: string;
  thumbnail_url: string | null;
  source: string;
  license: string;
  attribution: string;
  demo_only: boolean;
  sort_order: number;
}

export interface ExerciseDetail extends Exercise {
  history: ExerciseHistory;
  media: ExerciseMedia[];
}

/** Mirrors Rust: CreateExerciseRequest. */
export interface CreateExerciseRequest {
  name: string;
  muscle_group: MuscleGroup;
  equipment?: string;
  description?: string;
  cues?: string;
  keywords?: string;
  secondary_muscles?: string;
}

export interface UpdateExerciseRequest {
  name?: string;
  muscle_group?: MuscleGroup;
  equipment?: string;
  description?: string;
  cues?: string;
  keywords?: string;
  secondary_muscles?: string;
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
      throw new ApiError("That conflicts with an existing item (duplicate, overlapping time, or full).", 409);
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
export function listExercises(
  filters: { muscle_group?: string; q?: string; equipment?: string; favorites?: boolean } = {},
): Promise<Exercise[]> {
  return request<Exercise[]>("GET", "/api/exercises" + query(filters as Record<string, string | number | boolean | undefined>));
}

/** POST /api/exercises -> 201 + custom exercise (409 if the name already exists). */
export function createExercise(body: CreateExerciseRequest): Promise<Exercise> {
  return request<Exercise>("POST", "/api/exercises", body);
}

/** GET /api/exercises/{id} -> exercise context + usage history. */
export function getExercise(exerciseId: number): Promise<ExerciseDetail> {
  return request<ExerciseDetail>("GET", `/api/exercises/${exerciseId}`);
}

/** PATCH /api/exercises/{id} -> update an owned custom exercise. */
export function updateExercise(exerciseId: number, body: UpdateExerciseRequest): Promise<Exercise> {
  return request<Exercise>("PATCH", `/api/exercises/${exerciseId}`, body);
}

/** DELETE /api/exercises/{id} -> delete an owned custom exercise. */
export function deleteExercise(exerciseId: number): Promise<void> {
  return request<void>("DELETE", `/api/exercises/${exerciseId}`, {});
}

/** POST /api/exercises/{id}/favorite -> toggle favorite for current user. */
export function toggleExerciseFavorite(exerciseId: number): Promise<{ favorite: boolean }> {
  return request<{ favorite: boolean }>("POST", `/api/exercises/${exerciseId}/favorite`, {});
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
export function listTemplates(
  filters: { goal?: Goal; user_id?: number; workspace_id?: number } = {},
): Promise<WorkoutTemplate[]> {
  return request<WorkoutTemplate[]>("GET", "/api/templates" + query(filters));
}

/** POST /api/templates -> 201 + the created custom template. */
export function createTemplate(body: CreateTemplateRequest): Promise<WorkoutTemplate> {
  return request<WorkoutTemplate>("POST", "/api/templates", body);
}

export interface UpdateTemplateRequest {
  name?: string;
  goal?: Goal;
  description?: string;
  duration_min?: number;
  level?: string;
  tags?: string;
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
// ---------- Multi-week programs ----------

export interface ProgramDay {
  id: number;
  day_of_week: number;
  template_id: number | null;
  notes: string;
  sort_order: number;
}

export interface ProgramWeek {
  id: number;
  week_number: number;
  title: string;
  phase: string;
  notes: string;
  days: ProgramDay[];
}

export interface Program {
  id: number;
  workspace_id: number | null;
  trainer_id: number;
  name: string;
  description: string;
  goal: Goal;
  level: string;
  duration_weeks: number;
  tags: string;
  created_at: string;
  assigned_count: number;
  weeks: ProgramWeek[];
}

export interface ProgramDayInput {
  day_of_week: number;
  template_id?: number | null;
  notes?: string;
}

export interface ProgramWeekInput {
  title?: string;
  phase?: string;
  notes?: string;
  days?: ProgramDayInput[];
}

export interface CreateProgramRequest {
  name: string;
  workspace_id?: number;
  description?: string;
  goal?: Goal;
  level?: string;
  duration_weeks?: number;
  tags?: string;
  weeks?: ProgramWeekInput[];
}

export interface UpdateProgramRequest {
  name?: string;
  description?: string;
  goal?: Goal;
  level?: string;
  duration_weeks?: number;
  tags?: string;
  weeks?: ProgramWeekInput[];
}

export function listPrograms(workspaceId?: number): Promise<Program[]> {
  return request<Program[]>("GET", "/api/programs" + query({ workspace_id: workspaceId }));
}

export function createProgram(body: CreateProgramRequest): Promise<Program> {
  return request<Program>("POST", "/api/programs", body);
}

export function updateProgram(programId: number, body: UpdateProgramRequest): Promise<Program> {
  return request<Program>("PATCH", `/api/programs/${programId}`, body);
}

export function deleteProgram(programId: number): Promise<void> {
  return request<void>("DELETE", `/api/programs/${programId}`);
}

export function assignProgram(
  programId: number,
  body: { client_ids: number[]; workspace_id?: number; start_date: string; notes?: string },
): Promise<{ assignments_created: number; assignments_skipped: number }> {
  return request<{ assignments_created: number; assignments_skipped: number }>(
    "POST",
    `/api/programs/${programId}/assign`,
    body,
  );
}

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

/** Mirrors Rust: WorkspaceSummary. One user can belong to several workspaces. */
export interface WorkspaceSummary {
  id: number;
  member_id: number;
  name: string;
  kind: "personal" | "coaching" | "gym";
  owner_id: number;
  role: "owner" | "coach" | "client";
  status: "pending" | "active" | "ended" | "declined";
  calendar_shared: boolean;
  invited_by_name: string | null;
  review_scope: ReviewScope;
  created_at: string;
}

export type ReviewScope = "all" | "coach_only" | "self_only";

/** Mirrors Rust: UserSummary. Never includes the password hash. */
export interface User {
  id: number;
  name: string;
  email: string;
  phone: string | null;
  role: string; // legacy signup preference; authorization uses workspaces
  is_admin: boolean;
  default_weight_unit: WeightUnit;
  default_rest_sec: number;
  warn_minutes: number;
  timezone: string;
  currency: string;
  theme: ThemeName;
  workspaces: WorkspaceSummary[];
}

export type ThemeName =
  | "slate"
  | "warm"
  | "nord"
  | "dark"
  | "rose"
  | "everforest"
  | "catppuccin"
  | "tokyo";

export interface PowProof {
  challenge_id: string;
  solution: string;
}

export interface AuthChallenge {
  challenge_id: string;
  nonce: string;
  difficulty: number;
  expires_in: number;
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
  timezone?: string;
  currency?: string;
  theme?: ThemeName;
}

/** GET /api/auth/me -> the logged-in user (throws ApiError 401 when not signed in). */
export function getMe(): Promise<User> {
  return request<User>("GET", "/api/auth/me");
}

async function sha256Hex(input: string): Promise<string> {
  const buf = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(input));
  return Array.from(new Uint8Array(buf))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

export async function fetchAuthChallenge(): Promise<AuthChallenge> {
  return request<AuthChallenge>("GET", "/api/auth/challenge");
}

export async function solveAuthChallenge(challenge: AuthChallenge): Promise<string> {
  const prefix = "0".repeat(challenge.difficulty);
  for (let i = 0; ; i++) {
    const hex = await sha256Hex(`${challenge.nonce}:${i}`);
    if (hex.startsWith(prefix)) return String(i);
  }
}

export async function fetchPowProof(): Promise<PowProof> {
  const challenge = await fetchAuthChallenge();
  const solution = await solveAuthChallenge(challenge);
  return { challenge_id: challenge.challenge_id, solution };
}

/** POST /api/auth/register -> 201 + user, and sets the session cookie. */
export function register(body: RegisterRequest & PowProof): Promise<User> {
  return request<User>("POST", "/api/auth/register", body);
}

/** POST /api/auth/login -> 200 + user, and sets the session cookie. */
export function login(body: { email: string; password: string } & PowProof): Promise<User> {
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
export function requestAccess(email: string, website: string, pow: PowProof): Promise<{ message: string }> {
  return request<{ message: string }>("POST", "/api/auth/request-access", { email, website, ...pow });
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
  workspace_id?: number | null;
  workspace_name?: string | null;
  goals?: string | null;
  tags?: string | null;
  invited_by_name?: string | null;
  invited_by?: number | null;
}

export interface WorkspaceMember {
  id: number;
  workspace_id: number;
  user_id: number;
  name: string;
  email: string;
  phone: string | null;
  role: "owner" | "coach" | "client";
  status: "pending" | "active" | "ended" | "declined";
  calendar_shared: boolean;
  created_at: string;
}

export function listWorkspaces(): Promise<WorkspaceSummary[]> {
  return request<WorkspaceSummary[]>("GET", "/api/workspaces");
}

export function createWorkspace(body: { name: string; kind?: "coaching" | "gym" }): Promise<WorkspaceSummary> {
  return request<WorkspaceSummary>("POST", "/api/workspaces", body);
}

export function updateWorkspace(
  workspaceId: number,
  body: { review_scope: ReviewScope },
): Promise<WorkspaceSummary> {
  return request<WorkspaceSummary>("PATCH", "/api/workspaces/" + workspaceId, body);
}

export function listWorkspaceMembers(workspaceId: number): Promise<WorkspaceMember[]> {
  return request<WorkspaceMember[]>("GET", "/api/workspaces/" + workspaceId + "/members");
}

export interface DashboardSessionRow {
  session_id: number;
  client_id: number;
  client_name: string;
  title: string;
  session_date: string;
  created_at: string;
  finished_at: string | null;
  reviewed_at: string | null;
}

export interface DashboardBooking {
  booking_id: number;
  slot_id: number;
  starts_at: string;
  ends_at: string;
  client_id: number;
  client_name: string;
  status: string;
  reschedule_from_starts_at: string | null;
  cancel_reason: string | null;
  late_cancel: boolean;
  recurring_booking_id: number | null;
  cancel_scope: string;
  reschedule_scope: string;
}

export interface DashboardGoalRow {
  client_id: number;
  client_name: string;
  goal: ClientGoal;
}

export interface DashboardInactiveClient {
  client_id: number;
  client_name: string;
  last_session_date: string | null;
  days_inactive: number | null;
}

export interface DashboardRenewal {
  subscription_id: number;
  client_name: string;
  plan_name: string;
  final_price_cents: number;
  billing_interval: string;
  ends_at: string;
}

export interface WorkspaceDashboard {
  workspace_id: number;
  workspace_name: string;
  clients_active: number;
  clients_pending: number;
  unreviewed_count: number;
  sessions_left_this_week: number;
  pending_approvals: number;
  active_goals: number;
  overdue_goals: number;
  at_risk_goals: number;
  missed_assignments: number;
  inactive_clients_count: number;
  today_bookings: DashboardBooking[];
  upcoming_bookings: DashboardBooking[];
  goals_spotlight: DashboardGoalRow[];
  recent_activity: DashboardSessionRow[];
  inactive_clients: DashboardInactiveClient[];
  scheduling_requests: DashboardBooking[];
  scheduling_notifications: AppNotification[];
  business: {
    active_subscriptions: number;
    paused_subscriptions: number;
    canceled_subscriptions: number;
    active_plans: number;
    subscribed_clients: number;
    unsubscribed_active_clients: number;
    mrr_cents: number;
    arr_cents: number;
    avg_revenue_per_subscription_cents: number;
    paused_value_cents: number;
    upcoming_renewals_count: number;
    upcoming_renewals_value_cents: number;
    upcoming_renewals: DashboardRenewal[];
    plan_mix: {
      plan_id: number;
      plan_name: string;
      active_clients: number;
      monthly_revenue_cents: number;
    }[];
    quota_used_sessions: number;
    quota_included_sessions: number;
    quota_utilization_percent: number;
    clients_over_quota: number;
    clients_under_quota: number;
  };
}

export interface WorkspaceReviews {
  workspace_id: number;
  pending_count: number;
  reviewed_count: number;
  pending: DashboardSessionRow[];
  recently_reviewed: DashboardSessionRow[];
}

export function getWorkspaceDashboard(workspaceId: number): Promise<WorkspaceDashboard> {
  return request<WorkspaceDashboard>("GET", "/api/workspaces/" + workspaceId + "/dashboard");
}

export function getWorkspaceReviews(workspaceId: number): Promise<WorkspaceReviews> {
  return request<WorkspaceReviews>("GET", "/api/workspaces/" + workspaceId + "/reviews");
}

export function getWorkspaceClients(workspaceId: number): Promise<RosterClient[]> {
  return request<RosterClient[]>("GET", "/api/workspaces/" + workspaceId + "/clients");
}

export interface ClientProfile {
  user_id: number;
  name: string;
  email: string;
  phone: string | null;
  status: string;
  joined_at: string;
  calendar_shared: boolean;
  date_of_birth: string | null;
  address: string | null;
  emergency_contact_name: string | null;
  emergency_contact_phone: string | null;
  goals: string | null;
  tags: string | null;
}

export function getClientProfile(workspaceId: number, clientId: number): Promise<ClientProfile> {
  return request<ClientProfile>(
    "GET",
    `/api/workspaces/${workspaceId}/clients/${clientId}/profile`,
  );
}

export function updateClientProfile(
  workspaceId: number,
  clientId: number,
  body: Partial<{
    phone: string;
    date_of_birth: string;
    address: string;
    emergency_contact_name: string;
    emergency_contact_phone: string;
    goals: string;
    tags: string;
  }>,
): Promise<ClientProfile> {
  return request<ClientProfile>(
    "PUT",
    `/api/workspaces/${workspaceId}/clients/${clientId}/profile`,
    body,
  );
}

export function getMyProfile(): Promise<ClientProfile> {
  return request<ClientProfile>("GET", "/api/me/profile");
}

export function updateMyProfile(
  body: Partial<{
    date_of_birth: string;
    address: string;
    emergency_contact_name: string;
    emergency_contact_phone: string;
    tags: string;
  }>,
): Promise<ClientProfile> {
  return request<ClientProfile>("PUT", "/api/me/profile", body);
}

export interface ClientNote {
  id: number;
  body: string;
  author_id: number;
  author_name: string;
  created_at: string;
  session_id: number | null;
}

export function listClientNotes(workspaceId: number, clientId: number): Promise<ClientNote[]> {
  return request<ClientNote[]>("GET", `/api/workspaces/${workspaceId}/clients/${clientId}/notes`);
}

export function createClientNote(
  workspaceId: number,
  clientId: number,
  body: string,
  sessionId?: number,
): Promise<ClientNote> {
  return request<ClientNote>(
    "POST",
    `/api/workspaces/${workspaceId}/clients/${clientId}/notes`,
    { body, ...(sessionId != null ? { session_id: sessionId } : {}) },
  );
}

export function deleteClientNote(workspaceId: number, clientId: number, noteId: number): Promise<void> {
  return request<void>(
    "DELETE",
    `/api/workspaces/${workspaceId}/clients/${clientId}/notes/${noteId}`,
  );
}

export interface BodyMetric {
  id: number;
  recorded_on: string;
  weight: number | null;
  weight_unit: WeightUnit;
  body_fat: number | null;
  notes: string | null;
  created_at: string;
}

export function listBodyMetrics(workspaceId: number, clientId: number): Promise<BodyMetric[]> {
  return request<BodyMetric[]>("GET", `/api/workspaces/${workspaceId}/clients/${clientId}/metrics`);
}

export function createBodyMetric(
  workspaceId: number,
  clientId: number,
  body: {
    recorded_on?: string;
    weight?: number;
    weight_unit?: WeightUnit;
    body_fat?: number;
    notes?: string;
  },
): Promise<BodyMetric> {
  return request<BodyMetric>(
    "POST",
    `/api/workspaces/${workspaceId}/clients/${clientId}/metrics`,
    body,
  );
}

export function deleteBodyMetric(workspaceId: number, clientId: number, metricId: number): Promise<void> {
  return request<void>(
    "DELETE",
    `/api/workspaces/${workspaceId}/clients/${clientId}/metrics/${metricId}`,
  );
}

export interface ProgressPhoto {
  id: number;
  taken_on: string;
  notes: string | null;
  content_type: string;
  created_at: string;
}

export function listProgressPhotos(workspaceId: number, clientId: number): Promise<ProgressPhoto[]> {
  return request<ProgressPhoto[]>("GET", `/api/workspaces/${workspaceId}/clients/${clientId}/photos`);
}

export function progressPhotoUrl(workspaceId: number, clientId: number, photoId: number): string {
  return `/api/workspaces/${workspaceId}/clients/${clientId}/photos/${photoId}`;
}

export async function uploadProgressPhoto(
  workspaceId: number,
  clientId: number,
  file: Blob,
  opts: { taken_on?: string; notes?: string } = {},
): Promise<ProgressPhoto> {
  const q = new URLSearchParams();
  if (opts.taken_on) q.set("taken_on", opts.taken_on);
  if (opts.notes) q.set("notes", opts.notes);
  const suffix = q.toString() ? "?" + q.toString() : "";
  const res = await fetch(`/api/workspaces/${workspaceId}/clients/${clientId}/photos${suffix}`, {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": file.type || "image/jpeg" },
    body: file,
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new ApiError(text || "Photo upload failed", res.status);
  }
  return (await res.json()) as ProgressPhoto;
}

export function deleteProgressPhoto(workspaceId: number, clientId: number, photoId: number): Promise<void> {
  return request<void>(
    "DELETE",
    `/api/workspaces/${workspaceId}/clients/${clientId}/photos/${photoId}`,
  );
}

export function listMyMetrics(): Promise<BodyMetric[]> {
  return request<BodyMetric[]>("GET", "/api/me/metrics");
}

export function createMyMetric(body: {
  recorded_on?: string;
  weight?: number;
  weight_unit?: WeightUnit;
  body_fat?: number;
  notes?: string;
}): Promise<BodyMetric> {
  return request<BodyMetric>("POST", "/api/me/metrics", body);
}

export function deleteMyMetric(metricId: number): Promise<void> {
  return request<void>("DELETE", "/api/me/metrics/" + metricId);
}

export function listMyPhotos(): Promise<ProgressPhoto[]> {
  return request<ProgressPhoto[]>("GET", "/api/me/photos");
}

export function myPhotoUrl(photoId: number): string {
  return "/api/me/photos/" + photoId;
}

export async function uploadMyPhoto(
  file: Blob,
  opts: { taken_on?: string; notes?: string } = {},
): Promise<ProgressPhoto> {
  const q = new URLSearchParams();
  if (opts.taken_on) q.set("taken_on", opts.taken_on);
  if (opts.notes) q.set("notes", opts.notes);
  const suffix = q.toString() ? "?" + q.toString() : "";
  const res = await fetch(`/api/me/photos${suffix}`, {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": file.type || "image/jpeg" },
    body: file,
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new ApiError(text || "Photo upload failed", res.status);
  }
  return (await res.json()) as ProgressPhoto;
}

export function deleteMyPhoto(photoId: number): Promise<void> {
  return request<void>("DELETE", "/api/me/photos/" + photoId);
}

export type GoalMetricType =
  | "exercise_max_weight"
  | "exercise_e1rm"
  | "exercise_1rm"
  | "exercise_nrm"
  | "exercise_volume"
  | "exercise_reps"
  | "body_weight"
  | "body_fat"
  | "dexa_lean_mass"
  | "dexa_fat_mass"
  | "dexa_vat"
  | "dexa_bone_density"
  | "custom";

export interface ClientGoal {
  id: number;
  workspace_id: number;
  client_id: number;
  created_by: number | null;
  title: string;
  category: string;
  metric_type: GoalMetricType;
  exercise_id: number | null;
  exercise_name: string | null;
  rep_target: number | null;
  start_value: number | null;
  target_value: number | null;
  range_low: number | null;
  range_high: number | null;
  tolerance_percent: number;
  unit: string | null;
  start_date: string | null;
  target_date: string | null;
  status: string;
  completed_at: string | null;
  achieved_value: number | null;
  notes: string | null;
  created_at: string;
  updated_at: string;
  current_value: number | null;
  progress_percent: number | null;
  remaining: number | null;
  milestones_reached: number[];
  days_left: number | null;
  overdue: boolean;
  at_risk: boolean;
  direction: string;
  expected_percent: number | null;
  pace_status: string | null;
  behind_percent: number | null;
  projected_date: string | null;
  projection_possible: boolean;
}

export function getGoalCurrent(
  workspaceId: number,
  clientId: number,
  params: {
    metric_type: GoalMetricType | string;
    exercise_id?: number;
    exercise_name?: string;
    unit?: string;
    rep_target?: number;
  },
): Promise<{ current_value: number | null }> {
  return request<{ current_value: number | null }>(
    "GET",
    `/api/workspaces/${workspaceId}/clients/${clientId}/goal-current` + query(params),
  );
}

export function listClientGoals(workspaceId: number, clientId: number): Promise<ClientGoal[]> {
  return request<ClientGoal[]>("GET", `/api/workspaces/${workspaceId}/clients/${clientId}/goals`);
}

export function createClientGoal(
  workspaceId: number,
  clientId: number,
  body: {
    title: string;
    category?: string;
    metric_type: GoalMetricType;
    exercise_id?: number;
    exercise_name?: string;
    rep_target?: number;
    start_value?: number;
    target_value?: number;
    range_low?: number;
    range_high?: number;
    tolerance_percent?: number;
    unit?: string;
    start_date?: string;
    target_date?: string;
    notes?: string;
  },
): Promise<ClientGoal> {
  return request<ClientGoal>("POST", `/api/workspaces/${workspaceId}/clients/${clientId}/goals`, body);
}

export function updateClientGoal(
  workspaceId: number,
  clientId: number,
  goalId: number,
  body: Partial<{
    title: string;
    start_value: number;
    target_value: number;
    range_low: number;
    range_high: number;
    tolerance_percent: number;
    unit: string;
    start_date: string;
    target_date: string;
    status: "active" | "completed" | "abandoned" | "archived";
    notes: string;
  }>,
): Promise<ClientGoal> {
  return request<ClientGoal>(
    "PATCH",
    `/api/workspaces/${workspaceId}/clients/${clientId}/goals/${goalId}`,
    body,
  );
}

export function deleteClientGoal(workspaceId: number, clientId: number, goalId: number): Promise<void> {
  return request<void>("DELETE", `/api/workspaces/${workspaceId}/clients/${clientId}/goals/${goalId}`);
}

export function listMyGoals(): Promise<ClientGoal[]> {
  return request<ClientGoal[]>("GET", "/api/me/goals");
}

export function createMyGoal(body: {
  title: string;
  category?: string;
  metric_type: GoalMetricType;
  exercise_id?: number;
  exercise_name?: string;
  rep_target?: number;
  start_value?: number;
  target_value?: number;
  range_low?: number;
  range_high?: number;
  tolerance_percent?: number;
  unit?: string;
  start_date?: string;
  target_date?: string;
  notes?: string;
}): Promise<ClientGoal> {
  return request<ClientGoal>("POST", "/api/me/goals", body);
}

export function updateMyGoal(
  goalId: number,
  body: Partial<{
    title: string;
    start_value: number;
    target_value: number;
    range_low: number;
    range_high: number;
    tolerance_percent: number;
    unit: string;
    start_date: string;
    target_date: string;
    status: "active" | "completed" | "abandoned" | "archived";
    notes: string;
  }>,
): Promise<ClientGoal> {
  return request<ClientGoal>("PATCH", `/api/me/goals/${goalId}`, body);
}

export function deleteMyGoal(goalId: number): Promise<void> {
  return request<void>("DELETE", `/api/me/goals/${goalId}`);
}

export interface WorkspaceGoal {
  client_id: number;
  client_name: string;
  client_email: string;
  goal: ClientGoal;
}

export function listWorkspaceGoals(workspaceId: number): Promise<WorkspaceGoal[]> {
  return request<WorkspaceGoal[]>("GET", `/api/workspaces/${workspaceId}/goals`);
}

export interface ClientReport {
  client_name: string;
  client_email: string;
  start_date: string;
  end_date: string;
  goals: string | null;
  sessions_logged: number;
  finished_sessions: number;
  reviewed_sessions: number;
  completed_sets: number;
  total_volume: number;
  volume_unit: string;
  grades: Record<string, number>;
  assignments_completed: number;
  assignments_total: number;
  recent_metrics: BodyMetric[];
}

export function getClientReport(
  workspaceId: number,
  clientId: number,
  params: { start_date?: string; end_date?: string } = {},
): Promise<ClientReport> {
  return request<ClientReport>(
    "GET",
    `/api/workspaces/${workspaceId}/clients/${clientId}/report` + query(params),
  );
}

export interface TrainerPlan {
  id: number;
  trainer_id: number;
  name: string;
  sessions_per_week: number;
  price_cents: number;
  billing_interval: "weekly" | "monthly" | string;
  active: boolean;
  created_at: string;
  session_type: "one_on_one" | "group" | string;
  group_size: number;
  currency: string;
}

export interface CreateTrainerPlanInput {
  name: string;
  sessions_per_week: number;
  price_cents: number;
  billing_interval?: "weekly" | "monthly";
  session_type?: "one_on_one" | "group";
  group_size?: number;
}

export function listTrainerPlans(trainerId: number): Promise<TrainerPlan[]> {
  return request<TrainerPlan[]>("GET", `/api/trainers/${trainerId}/plans`);
}

export function createTrainerPlan(
  trainerId: number,
  body: CreateTrainerPlanInput,
): Promise<TrainerPlan> {
  return request<TrainerPlan>("POST", `/api/trainers/${trainerId}/plans`, body);
}

export function updateTrainerPlan(
  planId: number,
  body: Partial<CreateTrainerPlanInput> & { active?: boolean },
): Promise<TrainerPlan> {
  return request<TrainerPlan>("PATCH", `/api/trainer-plans/${planId}`, body);
}

export interface PaymentSettings {
  configured: boolean;
  publishable_key: string;
  secret_key_last4: string;
  webhook_configured: boolean;
}

export function getPaymentSettings(): Promise<PaymentSettings> {
  return request<PaymentSettings>("GET", "/api/me/payment-settings");
}

export function updatePaymentSettings(body: {
  stripe_secret_key?: string;
  stripe_publishable_key?: string;
  stripe_webhook_secret?: string;
}): Promise<PaymentSettings> {
  return request<PaymentSettings>("PUT", "/api/me/payment-settings", body);
}

export interface Subscription {
  id: number;
  plan_id: number;
  trainer_id: number;
  client_id: number;
  sessions_per_week: number;
  base_price_cents: number;
  discount_percent: number;
  discount_cents: number;
  final_price_cents: number;
  billing_interval: string;
  status: string;
  started_at: string;
  ends_at: string | null;
  sessions_used_this_week: number;
  sessions_remaining_this_week: number;
  stripe_customer_id: string | null;
  stripe_subscription_id: string | null;
  stripe_checkout_session_id: string | null;
  cancel_at_period_end: boolean;
  current_period_end: string | null;
  billing_method: string;
  currency: string;
  billing_period_start: string | null;
  billing_period_end: string | null;
  next_invoice_date: string | null;
}

export function listSubscriptions(params: {
  client_id?: number;
  trainer_id?: number;
} = {}): Promise<Subscription[]> {
  return request<Subscription[]>("GET", "/api/subscriptions" + query(params));
}

export function createSubscription(body: {
  plan_id: number;
  client_id: number;
  discount_percent?: number;
  discount_cents?: number;
  ends_at?: string;
  billing_method?: "stripe" | "cash" | "etransfer" | "other";
}): Promise<Subscription> {
  return request<Subscription>("POST", "/api/subscriptions", body);
}

export function updateSubscription(
  subscriptionId: number,
  body: {
    status?: "active" | "paused" | "canceled";
    discount_percent?: number;
    discount_cents?: number;
    ends_at?: string;
  },
): Promise<Subscription> {
  return request<Subscription>("PATCH", `/api/subscriptions/${subscriptionId}`, body);
}

export interface CheckoutSessionResponse {
  url: string;
  session_id: string;
}

export function createSubscriptionCheckout(
  subscriptionId: number,
  body: { success_url?: string; cancel_url?: string } = {},
): Promise<CheckoutSessionResponse> {
  return request<CheckoutSessionResponse>(
    "POST",
    `/api/subscriptions/${subscriptionId}/checkout`,
    body,
  );
}

export function createSubscriptionPortal(
  subscriptionId: number,
  body: { return_url?: string } = {},
): Promise<CheckoutSessionResponse> {
  return request<CheckoutSessionResponse>(
    "POST",
    `/api/subscriptions/${subscriptionId}/portal`,
    body,
  );
}

export function confirmSubscriptionCheckout(
  subscriptionId: number,
  body: { session_id?: string } = {},
): Promise<Subscription> {
  return request<Subscription>(
    "POST",
    `/api/subscriptions/${subscriptionId}/confirm`,
    body,
  );
}

export function createManualInvoice(body: {
  client_id: number;
  subscription_id?: number;
  amount_cents?: number;
  description?: string;
  notes?: string;
  due_date?: string;
  tax_rate_percent?: number;
  tax_label?: string;
  tax_inclusive?: boolean;
  line_items?: {
    description: string;
    quantity?: number;
    unit_amount_cents?: number;
    amount_cents?: number;
    kind?: string;
  }[];
}): Promise<BillingInvoice> {
  return request<BillingInvoice>("POST", "/api/manual-invoices", body);
}

export function recordClientManualPayment(body: {
  client_id: number;
  subscription_id?: number;
  invoice_id?: number;
  amount_cents: number;
  method: "cash" | "etransfer" | "other";
  note?: string;
  paid_at?: string;
}): Promise<{ allocated_cents: number; unallocated_cents: number }> {
  return request<{ allocated_cents: number; unallocated_cents: number }>(
    "POST",
    "/api/manual-payments",
    body,
  );
}

export function recordManualPayment(
  subscriptionId: number,
  body: { method: "cash" | "etransfer" | "other"; amount_cents?: number; note?: string; invoice_id?: number; paid_at?: string },
): Promise<Subscription> {
  return request<Subscription>(
    "POST",
    `/api/subscriptions/${subscriptionId}/manual-payment`,
    body,
  );
}

export interface BillingPayment {
  id: number;
  subscription_id: number | null;
  invoice_id: number | null;
  amount_cents: number;
  currency: string;
  method: string;
  note: string | null;
  paid_at: string;
  created_at: string;
}

export interface TrainerBillingPayment {
  id: number;
  subscription_id: number | null;
  invoice_id: number | null;
  client_id: number;
  client_name: string;
  amount_cents: number;
  currency: string;
  method: string;
  note: string | null;
  paid_at: string;
  created_at: string;
}

export interface TrainerBillingInvoice {
  id: number;
  subscription_id: number | null;
  client_id: number;
  client_name: string;
  plan_name: string | null;
  stripe_invoice_id: string;
  amount_cents: number;
  currency: string;
  status: string;
  hosted_invoice_url: string | null;
  pdf_url: string | null;
  period_start: string | null;
  period_end: string | null;
  paid_at: string | null;
  created_at: string;
  kind: string;
  invoice_number: string | null;
  due_date: string | null;
  description: string | null;
  notes: string | null;
  amount_paid_cents: number;
  subtotal_cents: number;
  discount_cents: number;
  tax_rate_percent: number;
  tax_label: string | null;
  tax_number: string | null;
  tax_inclusive: boolean;
  tax_cents: number;
}

export interface TrainerBillingResponse {
  subscriptions: Subscription[];
  invoices: TrainerBillingInvoice[];
  payments: TrainerBillingPayment[];
}

export interface InvoiceListParams {
  status?: "open" | "history" | "all";
  kind?: string;
  client_id?: number;
  from?: string;
  to?: string;
  q?: string;
  page?: number;
  limit?: number;
}

export interface InvoiceListResponse<T> {
  items: T[];
  total: number;
  page: number;
  limit: number;
}

export interface InvoiceDetail {
  id: number;
  invoice_number: string | null;
  kind: string;
  status: string;
  description: string | null;
  notes: string | null;
  due_date: string | null;
  period_start: string | null;
  period_end: string | null;
  created_at: string;
  paid_at: string | null;
  amount_cents: number;
  amount_paid_cents: number;
  currency: string;
  trainer_id: number;
  trainer_name: string;
  trainer_email: string;
  trainer_phone: string;
  trainer_address: string;
  client_id: number;
  client_name: string;
  client_email: string;
  client_phone: string;
  client_address: string;
  plan_name: string | null;
  subscription_id: number | null;
  subtotal_cents: number;
  discount_cents: number;
  tax_rate_percent: number;
  tax_label: string | null;
  tax_number: string | null;
  tax_inclusive: boolean;
  tax_cents: number;
  line_items: InvoiceLineItem[];
  payments: BillingPayment[];
}

export interface InvoiceLineItem {
  id: number;
  description: string;
  quantity: number;
  unit_amount_cents: number;
  amount_cents: number;
  kind: string;
}

export interface TaxSettings {
  tax_label: string;
  tax_rate_percent: number;
  tax_inclusive: boolean;
  tax_number: string;
  business_name: string;
  business_email: string;
  business_phone: string;
  business_address: string;
}

export function getTaxSettings(): Promise<TaxSettings> {
  return request<TaxSettings>("GET", "/api/me/tax-settings");
}

export function updateTaxSettings(body: Partial<TaxSettings>): Promise<TaxSettings> {
  return request<TaxSettings>("PUT", "/api/me/tax-settings", body);
}

export function applyTaxToOpenInvoices(): Promise<{ updated: number; tax_cents_added: number }> {
  return request<{ updated: number; tax_cents_added: number }>(
    "POST",
    "/api/trainer/invoices/apply-tax",
  );
}

export function applyCredit(clientId?: number): Promise<{ allocated_cents: number }> {
  return request<{ allocated_cents: number }>(
    "POST",
    "/api/trainer/credit/apply",
    clientId != null ? { client_id: clientId } : {},
  );
}

export function getMyInvoices(
  params: InvoiceListParams = {},
): Promise<InvoiceListResponse<BillingInvoice>> {
  return request<InvoiceListResponse<BillingInvoice>>(
    "GET",
    "/api/me/invoices" + query(params as Record<string, string | number | undefined>),
  );
}

export function getTrainerInvoices(
  params: InvoiceListParams = {},
): Promise<InvoiceListResponse<TrainerBillingInvoice>> {
  return request<InvoiceListResponse<TrainerBillingInvoice>>(
    "GET",
    "/api/trainer/invoices" + query(params as Record<string, string | number | undefined>),
  );
}

export function getInvoiceDetail(invoiceId: number): Promise<InvoiceDetail> {
  return request<InvoiceDetail>("GET", `/api/invoices/${invoiceId}`);
}

export async function fetchInvoiceHtml(invoiceId: number): Promise<string> {
  const response = await fetch(`/api/invoices/${invoiceId}/html`, { credentials: "include" });
  if (!response.ok) throw new ApiError("Could not load invoice document", response.status);
  return response.text();
}

export function getMyBilling(): Promise<ClientBilling> {
  return request<ClientBilling>("GET", "/api/me/billing");
}

export function getTrainerBilling(): Promise<TrainerBillingResponse> {
  return request<TrainerBillingResponse>("GET", "/api/me/trainer-billing");
}

export interface BillingSubscription {
  id: number;
  plan_id: number;
  plan_name: string;
  trainer_id: number;
  client_id: number;
  sessions_per_week: number;
  base_price_cents: number;
  discount_percent: number;
  discount_cents: number;
  final_price_cents: number;
  billing_interval: string;
  status: string;
  started_at: string;
  ends_at: string | null;
  sessions_used_this_week: number;
  sessions_remaining_this_week: number;
  stripe_customer_id: string | null;
  stripe_subscription_id: string | null;
  stripe_checkout_session_id: string | null;
  cancel_at_period_end: boolean;
  current_period_end: string | null;
  billing_method: string;
  currency: string;
  billing_period_start: string | null;
  billing_period_end: string | null;
  next_invoice_date: string | null;
}

export interface BillingInvoice {
  id: number;
  subscription_id: number | null;
  stripe_invoice_id: string;
  amount_cents: number;
  currency: string;
  status: string;
  hosted_invoice_url: string | null;
  pdf_url: string | null;
  period_start: string | null;
  period_end: string | null;
  paid_at: string | null;
  created_at: string;
  kind: string;
  invoice_number: string | null;
  due_date: string | null;
  description: string | null;
  notes: string | null;
  amount_paid_cents: number;
  subtotal_cents: number;
  discount_cents: number;
  tax_rate_percent: number;
  tax_label: string | null;
  tax_number: string | null;
  tax_inclusive: boolean;
  tax_cents: number;
}

export interface ClientBilling {
  subscriptions: BillingSubscription[];
  invoices: BillingInvoice[];
  payments: BillingPayment[];
}

export function getClientBilling(workspaceId: number, clientId: number): Promise<ClientBilling> {
  return request<ClientBilling>(
    "GET",
    `/api/workspaces/${workspaceId}/clients/${clientId}/billing`,
  );
}

export function inviteWorkspaceClient(workspaceId: number, email: string): Promise<WorkspaceMember> {
  return request<WorkspaceMember>("POST", "/api/workspaces/" + workspaceId + "/clients", { email });
}

export function inviteWorkspaceCoach(workspaceId: number, email: string): Promise<WorkspaceMember> {
  return request<WorkspaceMember>("POST", "/api/workspaces/" + workspaceId + "/coaches", { email });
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
  workspace_id: number | null;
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
  program_id: number | null;
  program_day_id: number | null;
  program_name: string | null;
  template: WorkoutTemplate | null;
}

export interface CreateAssignmentRequest {
  client_id: number;
  template_id: number;
  workspace_id?: number;
  scheduled_date?: string;
  day_of_week?: number;
  start_date?: string;
  end_date?: string;
  notes?: string;
}

export function listAssignments(clientId?: number, workspaceId?: number): Promise<Assignment[]> {
  return request<Assignment[]>(
    "GET",
    "/api/assignments" + query({ client_id: clientId, workspace_id: workspaceId }),
  );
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

// ---------- Trainer scheduling: slots, bookings, recurring times ----------

export interface SlotBooking {
  id: number;
  slot_id: number;
  client_id: number;
  subscription_id: number | null;
  status:
    | "pending_approval"
    | "confirmed"
    | "canceled"
    | "declined"
    | "cancel_requested"
    | string;
  reschedule_from_booking_id: number | null;
  reschedule_scope: "this" | "future" | string;
  recurring_booking_id: number | null;
  cancel_reason: string | null;
  canceled_by: number | null;
  late_cancel: boolean;
  cancel_scope: "this" | "future" | string;
  reschedule_from_starts_at: string | null;
  created_at: string;
}

export interface BookingPolicy {
  cancel_cutoff_hours: number;
  advance_booking_days: number;
}

export function getMyBookingPolicy(): Promise<BookingPolicy> {
  return request<BookingPolicy>("GET", "/api/me/booking-policy");
}

export function updateMyBookingPolicy(update: {
  cancel_cutoff_hours?: number;
  advance_booking_days?: number;
}): Promise<BookingPolicy> {
  return request<BookingPolicy>("PATCH", "/api/me/booking-policy", update);
}

export function getTrainerBookingPolicy(trainerId: number): Promise<BookingPolicy> {
  return request<BookingPolicy>("GET", `/api/trainers/${trainerId}/booking-policy`);
}

export interface ClientBookingRow {
  booking_id: number;
  slot_id: number;
  status: string;
  starts_at: string;
  ends_at: string;
  trainer_id: number;
  trainer_name: string;
  cancel_reason: string | null;
  late_cancel: boolean;
  recurring_booking_id: number | null;
  reschedule_from_starts_at: string | null;
  cancel_scope: string;
  reschedule_scope: string;
}

export interface ClientAvailableSlot {
  slot_id: number;
  trainer_id: number;
  trainer_name: string;
  starts_at: string;
  ends_at: string;
  spots_remaining: number;
  cancel_cutoff_hours: number;
}

export interface ClientTrainerSummary {
  trainer_id: number;
  name: string;
  calendar_shared: boolean;
  cancel_cutoff_hours: number;
  advance_booking_days: number;
}

export interface ClientWeeklyScheduleRow {
  series_id: number;
  trainer_id: number;
  trainer_name: string;
  day_of_week: number;
  start_time: string;
  duration_min: number;
  capacity: number;
  participants_count: number;
}

export interface MySessionsResponse {
  bookings: ClientBookingRow[];
  available_slots: ClientAvailableSlot[];
  trainers: ClientTrainerSummary[];
  weekly_schedule: ClientWeeklyScheduleRow[];
}

export function getMySessions(range?: { from?: string; to?: string }): Promise<MySessionsResponse> {
  const params = new URLSearchParams();
  if (range?.from) params.set("from", range.from);
  if (range?.to) params.set("to", range.to);
  const qs = params.toString();
  return request<MySessionsResponse>("GET", "/api/me/sessions" + (qs ? `?${qs}` : ""));
}

export interface CalendarDaySummary {
  date: string;
  session_count: number;
  titles: string[];
  notes: string[];
  set_count: number;
  total_reps: number;
  volume: number;
  unit: string;
  duration_min: number | null;
  max_rpe: number | null;
  best_exercise: string | null;
  best_weight: number | null;
  prs: string[];
}

export function getCalendarSummary(range: {
  start: string;
  end: string;
  user_id?: number;
}): Promise<{ days: CalendarDaySummary[] }> {
  const params = new URLSearchParams({ start: range.start, end: range.end });
  if (range.user_id != null) params.set("user_id", String(range.user_id));
  return request<{ days: CalendarDaySummary[] }>(
    "GET",
    "/api/sessions/calendar-summary?" + params.toString(),
  );
}

export interface TrainerSlot {
  id: number;
  trainer_id: number;
  starts_at: string;
  ends_at: string;
  capacity: number;
  status: string;
  confirmed_count: number;
  pending_count?: number;
  spots_remaining: number;
  available: boolean;
  bookings?: SlotBooking[];
  my_booking?: SlotBooking;
}

export interface RecurringBooking {
  id: number;
  trainer_id: number;
  client_id: number;
  subscription_id: number | null;
  day_of_week: number;
  start_time: string;
  duration_min: number;
  active: boolean;
  created_at: string;
}

export interface GenerateScheduleResponse {
  slots_created: number;
  bookings_created: number;
  slots: TrainerSlot[];
}

export interface AvailabilityRule {
  id: number;
  trainer_id: number;
  day_of_week: number;
  start_time: string;
  end_time: string;
  slot_minutes: number;
  capacity: number;
}

export interface CreateAvailabilityInput {
  day_of_week: number;
  start_time: string;
  end_time: string;
  slot_minutes?: number;
  capacity?: number;
}

export function listTrainerAvailability(trainerId: number): Promise<AvailabilityRule[]> {
  return request<AvailabilityRule[]>("GET", `/api/trainers/${trainerId}/availability`);
}

export function createTrainerAvailability(
  trainerId: number,
  body: CreateAvailabilityInput,
): Promise<AvailabilityRule> {
  return request<AvailabilityRule>("POST", `/api/trainers/${trainerId}/availability`, body);
}

export function deleteTrainerAvailability(trainerId: number, ruleId: number): Promise<void> {
  return request<void>("DELETE", `/api/trainers/${trainerId}/availability/${ruleId}`);
}

export function syncTrainerAvailability(
  trainerId: number,
  body: { from: string; to: string },
): Promise<{ slots_created: number; slots_removed: number }> {
  return request<{ slots_created: number; slots_removed: number }>(
    "POST",
    `/api/trainers/${trainerId}/availability/sync`,
    body,
  );
}

export interface RecurringSeriesParticipant {
  client_id: number;
  client_name: string;
  subscription_id: number | null;
}

export interface RecurringSeries {
  id: number;
  trainer_id: number;
  day_of_week: number;
  start_time: string;
  duration_min: number;
  capacity: number;
  start_date: string | null;
  end_date: string | null;
  active: boolean;
  participants: RecurringSeriesParticipant[];
}

export interface RecurringSeriesInput {
  day_of_week: number;
  start_time: string;
  duration_min: number;
  capacity?: number;
  client_ids: number[];
  start_date?: string;
  end_date?: string;
}

export function listRecurringSeries(trainerId: number): Promise<RecurringSeries[]> {
  return request<RecurringSeries[]>("GET", `/api/trainers/${trainerId}/recurring-series`);
}

export function createRecurringSeries(
  trainerId: number,
  body: RecurringSeriesInput,
): Promise<RecurringSeries> {
  return request<RecurringSeries>("POST", `/api/trainers/${trainerId}/recurring-series`, body);
}

export function updateRecurringSeries(
  trainerId: number,
  seriesId: number,
  body: Partial<RecurringSeriesInput>,
): Promise<RecurringSeries> {
  return request<RecurringSeries>(
    "PATCH",
    `/api/trainers/${trainerId}/recurring-series/${seriesId}`,
    body,
  );
}

export function deleteRecurringSeries(trainerId: number, seriesId: number): Promise<void> {
  return request<void>("DELETE", `/api/trainers/${trainerId}/recurring-series/${seriesId}`);
}

export interface TrainerTimeOff {
  id: number;
  trainer_id: number;
  starts_at: string;
  ends_at: string;
  reason: string | null;
}

export interface TimeOffConflict {
  slot_id: number;
  starts_at: string;
  ends_at: string;
  booking_id: number;
  client_id: number;
  client_name: string;
  status: string;
}

export interface TimeOffMutationResponse {
  time_off: TrainerTimeOff;
  conflicts: TimeOffConflict[];
  cancelled_conflicts: number;
}

export function listTrainerTimeOff(trainerId: number): Promise<TrainerTimeOff[]> {
  return request<TrainerTimeOff[]>("GET", `/api/trainers/${trainerId}/time-off`);
}

export function createTrainerTimeOff(
  trainerId: number,
  body: { starts_at: string; ends_at: string; reason?: string; cancel_conflicts?: boolean },
): Promise<TimeOffMutationResponse> {
  return request<TimeOffMutationResponse>("POST", `/api/trainers/${trainerId}/time-off`, body);
}

export function deleteTrainerTimeOff(trainerId: number, timeOffId: number): Promise<void> {
  return request<void>("DELETE", `/api/trainers/${trainerId}/time-off/${timeOffId}`);
}

export function getTrainerCalendar(
  trainerId: number,
  params: { from?: string; to?: string; viewer_id?: number } = {},
): Promise<TrainerSlot[]> {
  return request<TrainerSlot[]>("GET", "/api/trainers/" + trainerId + "/calendar" + query(params));
}

export function createTrainerSlot(
  trainerId: number,
  body: { starts_at: string; ends_at: string; capacity?: number },
): Promise<TrainerSlot> {
  return request<TrainerSlot>("POST", "/api/trainers/" + trainerId + "/slots", body);
}

export function cancelTrainerSlot(trainerId: number, slotId: number): Promise<void> {
  return request<void>("DELETE", "/api/trainers/" + trainerId + "/slots/" + slotId);
}

export function updateTrainerSlotCapacity(
  trainerId: number,
  slotId: number,
  capacity: number,
): Promise<TrainerSlot> {
  return request<TrainerSlot>("PATCH", "/api/trainers/" + trainerId + "/slots/" + slotId, {
    capacity,
  });
}

export function createSlotBooking(
  slotId: number,
  body: {
    client_id: number;
    subscription_id?: number;
    booked_by?: number;
    reschedule_from_booking_id?: number;
    scope?: "this" | "future";
  },
): Promise<SlotBooking> {
  return request<SlotBooking>("POST", "/api/slots/" + slotId + "/bookings", body);
}

export function updateBooking(
  bookingId: number,
  action: "approve" | "decline" | "cancel",
  actorId: number,
  opts: { reason?: string; scope?: "this" | "future" } = {},
): Promise<SlotBooking> {
  return request<SlotBooking>("PATCH", "/api/bookings/" + bookingId, {
    action,
    actor_id: actorId,
    reason: opts.reason,
    scope: opts.scope,
  });
}

export function listRecurringBookings(trainerId: number): Promise<RecurringBooking[]> {
  return request<RecurringBooking[]>(
    "GET",
    "/api/trainers/" + trainerId + "/recurring-bookings",
  );
}

export function createRecurringBooking(
  trainerId: number,
  body: {
    client_id: number;
    subscription_id?: number;
    day_of_week: number;
    start_time: string;
    duration_min: number;
  },
): Promise<RecurringBooking> {
  return request<RecurringBooking>(
    "POST",
    "/api/trainers/" + trainerId + "/recurring-bookings",
    body,
  );
}

export function deleteRecurringBooking(trainerId: number, recurringId: number): Promise<void> {
  return request<void>(
    "DELETE",
    "/api/trainers/" + trainerId + "/recurring-bookings/" + recurringId,
  );
}

export function generateSchedule(
  trainerId: number,
  body: { week_start: string; default_capacity?: number },
): Promise<GenerateScheduleResponse> {
  return request<GenerateScheduleResponse>(
    "POST",
    "/api/trainers/" + trainerId + "/schedule/generate",
    body,
  );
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

export type SessionGrade = "excellent" | "good" | "needs_improvement";

export interface SessionFeedback {
  comments: SessionComment[];
  reviewed_at: string | null;
  reviewed_by: number | null;
  grade: SessionGrade | null;
  feedback_shared: boolean;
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

export function updateSessionReview(
  sessionId: number,
  body: { reviewed?: boolean; grade?: SessionGrade | ""; feedback_shared?: boolean },
): Promise<SessionFeedback> {
  return request<SessionFeedback>("PATCH", "/api/sessions/" + sessionId + "/review", body);
}

export interface AppNotification {
  id: number;
  actor_id: number | null;
  workspace_id: number | null;
  session_id: number | null;
  kind: string;
  title: string;
  body: string;
  read_at: string | null;
  created_at: string;
}

export interface NotificationList {
  notifications: AppNotification[];
  unread_count: number;
}

export function listNotifications(): Promise<NotificationList> {
  return request<NotificationList>("GET", "/api/notifications");
}

export function markNotificationRead(notificationId: number): Promise<void> {
  return request<void>("PATCH", "/api/notifications/" + notificationId + "/read");
}

export function markAllNotificationsRead(): Promise<void> {
  return request<void>("PATCH", "/api/notifications/read-all");
}

export function getPushPublicKey(): Promise<{ public_key: string }> {
  return request<{ public_key: string }>("GET", "/api/push/public-key");
}

export function subscribePush(body: {
  endpoint: string;
  keys: { p256dh: string; auth: string };
}): Promise<void> {
  return request<void>("POST", "/api/push/subscribe", body);
}

export function unsubscribePush(endpoint: string): Promise<void> {
  return request<void>("POST", "/api/push/unsubscribe", { endpoint });
}

export interface ItemComment {
  id: number;
  session_id: number;
  set_id: number | null;
  block_id: number | null;
  author_id: number;
  author_name: string;
  author_role: string;
  body: string;
  created_at: string;
}

export function getSessionItemComments(sessionId: number): Promise<ItemComment[]> {
  return request<ItemComment[]>("GET", "/api/sessions/" + sessionId + "/item-comments");
}

export function addSessionItemComment(
  sessionId: number,
  body: { set_id?: number; block_id?: number; body: string },
): Promise<ItemComment> {
  return request<ItemComment>("POST", "/api/sessions/" + sessionId + "/item-comments", body);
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

// ---------- Template progression suggestions ----------

export interface ProgressionSuggestion {
  block_id: number;
  exercise_id: number | null;
  exercise_name: string;
  suggested_weight: string | null;
  suggested_reps: string | null;
  last_weight: number | null;
  last_reps: number | null;
  estimated_1rm: number | null;
  basis: string;
}

export function getTemplateProgression(
  templateId: number,
  clientId: number,
  percent1rm?: number,
): Promise<ProgressionSuggestion[]> {
  return request<ProgressionSuggestion[]>(
    "GET",
    `/api/templates/${templateId}/progression` +
      query({ client_id: clientId, ...(percent1rm ? { percent_1rm: percent1rm } : {}) }),
  );
}

// ---------- Intake / PAR-Q / waiver forms ----------

export type IntakeFormKind = "intake" | "parq" | "waiver" | "consent" | "custom";
export type IntakeQuestionType =
  | "text"
  | "textarea"
  | "yes_no"
  | "single_choice"
  | "multi_choice"
  | "checkbox"
  | "signature"
  | "date"
  | "number";

export interface IntakeQuestion {
  id: number;
  label: string;
  question_type: IntakeQuestionType;
  options: string;
  required: boolean;
  help_text: string;
  sort_order: number;
}

export interface IntakeForm {
  id: number;
  workspace_id: number;
  trainer_id: number;
  name: string;
  description: string;
  kind: IntakeFormKind;
  created_at: string;
  assigned_count: number;
  pending_count: number;
  questions: IntakeQuestion[];
}

export interface IntakeQuestionInput {
  label: string;
  question_type?: IntakeQuestionType;
  options?: string;
  required?: boolean;
  help_text?: string;
}

export interface CreateIntakeFormRequest {
  workspace_id: number;
  name: string;
  description?: string;
  kind?: IntakeFormKind;
  questions?: IntakeQuestionInput[];
}

export interface UpdateIntakeFormRequest {
  name?: string;
  description?: string;
  kind?: IntakeFormKind;
  questions?: IntakeQuestionInput[];
}

export interface IntakeAssignmentSummary {
  id: number;
  form_id: number;
  form_name: string;
  form_kind: IntakeFormKind;
  workspace_id: number;
  trainer_id: number;
  client_id: number;
  client_name: string;
  status: "pending" | "submitted" | "reviewed";
  due_date: string | null;
  assigned_at: string;
  submitted_at: string | null;
  reviewed_at: string | null;
  reviewed_by: number | null;
  coach_note: string;
  question_count: number;
  answered_count: number;
}

export interface IntakeAnswer {
  question_id: number;
  answer: string;
}

export interface IntakeAssignmentDetail {
  assignment: IntakeAssignmentSummary;
  form: IntakeForm;
  answers: IntakeAnswer[];
}

export function listIntakeForms(workspaceId: number): Promise<IntakeForm[]> {
  return request<IntakeForm[]>("GET", "/api/intake/forms" + query({ workspace_id: workspaceId }));
}

export function createIntakeForm(body: CreateIntakeFormRequest): Promise<IntakeForm> {
  return request<IntakeForm>("POST", "/api/intake/forms", body);
}

export function updateIntakeForm(
  formId: number,
  body: UpdateIntakeFormRequest,
): Promise<IntakeForm> {
  return request<IntakeForm>("PATCH", `/api/intake/forms/${formId}`, body);
}

export function deleteIntakeForm(formId: number): Promise<void> {
  return request<void>("DELETE", `/api/intake/forms/${formId}`);
}

export function assignIntakeForm(
  formId: number,
  body: { client_ids: number[]; workspace_id?: number; due_date?: string },
): Promise<{ assignments_created: number; assignments_skipped: number }> {
  return request<{ assignments_created: number; assignments_skipped: number }>(
    "POST",
    `/api/intake/forms/${formId}/assign`,
    body,
  );
}

export function listIntakeAssignments(
  filters: { workspace_id?: number; client_id?: number; status?: string } = {},
): Promise<IntakeAssignmentSummary[]> {
  return request<IntakeAssignmentSummary[]>("GET", "/api/intake/assignments" + query(filters));
}

export function getIntakeAssignment(assignmentId: number): Promise<IntakeAssignmentDetail> {
  return request<IntakeAssignmentDetail>("GET", `/api/intake/assignments/${assignmentId}`);
}

export function submitIntakeAssignment(
  assignmentId: number,
  answers: { question_id: number; answer: string }[],
): Promise<IntakeAssignmentDetail> {
  return request<IntakeAssignmentDetail>("POST", `/api/intake/assignments/${assignmentId}/submit`, {
    answers,
  });
}

export function reviewIntakeAssignment(
  assignmentId: number,
  coachNote: string,
): Promise<IntakeAssignmentDetail> {
  return request<IntakeAssignmentDetail>("PATCH", `/api/intake/assignments/${assignmentId}/review`, {
    coach_note: coachNote,
  });
}


// ---------- DEXA scans ----------

export interface DexaScanDraft {
  scan_date: string | null;
  weight: number | null;
  body_fat_pct: number | null;
  lean_mass: number | null;
  fat_mass: number | null;
  bmc: number | null;
  visceral_fat: number | null;
  visceral_fat_unit: string | null;
  bone_density: number | null;
  t_score: number | null;
  z_score: number | null;
  mass_unit: string | null;
  source?: string | null;
  raw_filename?: string | null;
  notes?: string | null;
}

export interface DexaScan extends DexaScanDraft {
  id: number;
  scan_date: string;
  mass_unit: string;
  created_at: string;
}

export interface DexaParseResponse {
  scans: DexaScanDraft[];
  headers: string[];
  mapped_fields: string[];
}

export async function parseDexaCsv(csvText: string, filename?: string): Promise<DexaParseResponse> {
  const qs = filename ? "?name=" + encodeURIComponent(filename) : "";
  let response: Response;
  try {
    response = await fetch("/api/me/dexa/parse" + qs, {
      method: "POST",
      headers: { "Content-Type": "text/csv" },
      body: csvText,
      credentials: "include",
    });
  } catch {
    throw new ApiError("Could not reach the gym-note backend.", 0);
  }
  if (!response.ok) {
    let message = `Request failed (${response.status})`;
    try {
      const data = await response.json();
      if (data && typeof data.error === "string") message = data.error;
    } catch {
      // ignore
    }
    throw new ApiError(message, response.status);
  }
  return (await response.json()) as DexaParseResponse;
}

export function listMyDexaScans(): Promise<DexaScan[]> {
  return request<DexaScan[]>("GET", "/api/me/dexa/scans");
}

export function createMyDexaScans(scans: DexaScanDraft[]): Promise<DexaScan[]> {
  return request<DexaScan[]>("POST", "/api/me/dexa/scans", { scans });
}

export function deleteMyDexaScan(id: number): Promise<void> {
  return request<void>("DELETE", "/api/me/dexa/scans/" + id);
}

export function listClientDexaScans(workspaceId: number, clientId: number): Promise<DexaScan[]> {
  return request<DexaScan[]>("GET", `/api/workspaces/${workspaceId}/clients/${clientId}/dexa-scans`);
}


// ---------- Behavioral consistency ----------

export interface ConsistencyDay {
  date: string;
  sessions: number;
  completed_sets: number;
}

export interface ConsistencyData {
  start_date: string;
  end_date: string;
  workout_days: number;
  active_weeks: number;
  total_weeks: number;
  sessions_logged: number;
  sessions_finished: number;
  assigned_total: number;
  assigned_completed: number;
  blocks_total: number;
  blocks_done: number;
  sets_total: number;
  sets_completed: number;
  sets_filled: number;
  notes_sessions: number;
  checkin_sessions: number;
  metrics_entries: number;
  weeks_with_metrics: number;
  target_reps_total: number;
  target_reps_hit: number;
  target_weight_total: number;
  target_weight_hit: number;
  days: ConsistencyDay[];
}

export function getMyConsistency(start: string, end: string): Promise<ConsistencyData> {
  return request<ConsistencyData>(
    "GET",
    `/api/me/consistency?start=${encodeURIComponent(start)}&end=${encodeURIComponent(end)}`,
  );
}

export function getClientConsistency(
  workspaceId: number,
  clientId: number,
  start: string,
  end: string,
): Promise<ConsistencyData> {
  return request<ConsistencyData>(
    "GET",
    `/api/workspaces/${workspaceId}/clients/${clientId}/consistency?start=${encodeURIComponent(start)}&end=${encodeURIComponent(end)}`,
  );
}


export interface WeeklyCheckin {
  id: number;
  user_id: number;
  week_start: string;
  weight: number | null;
  body_fat: number | null;
  energy: number | null;
  sleep: number | null;
  wins: string | null;
  blockers: string | null;
  notes: string | null;
  created_at: string;
  updated_at: string;
}

export type WeeklyCheckinBody = {
  week_start?: string;
  weight?: number;
  body_fat?: number;
  energy?: number;
  sleep?: number;
  wins?: string;
  blockers?: string;
  notes?: string;
};

export function listMyWeeklyCheckins(): Promise<WeeklyCheckin[]> {
  return request<WeeklyCheckin[]>("GET", "/api/me/weekly-checkins");
}

export function saveMyWeeklyCheckin(body: WeeklyCheckinBody): Promise<WeeklyCheckin> {
  return request<WeeklyCheckin>("POST", "/api/me/weekly-checkins", body);
}

export function listClientWeeklyCheckins(workspaceId: number, clientId: number): Promise<WeeklyCheckin[]> {
  return request<WeeklyCheckin[]>("GET", `/api/workspaces/${workspaceId}/clients/${clientId}/weekly-checkins`);
}
