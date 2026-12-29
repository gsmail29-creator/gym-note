import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import FullCalendar from "@fullcalendar/react";
import dayGridPlugin from "@fullcalendar/react/daygrid";
import timeGridPlugin from "@fullcalendar/react/timegrid";
import interactionPlugin from "@fullcalendar/react/interaction";
import classicThemePlugin from "@fullcalendar/react/themes/classic";
import "@fullcalendar/react/skeleton.css";
import "@fullcalendar/react/themes/classic/theme.css";
import "@fullcalendar/react/themes/classic/palette.css";
import type { FormEvent, ReactNode } from "react";
import { createPortal } from "react-dom";
import {
  ApiError,
  addRosterClient,
  addSessionComment,
  cancelTrainerSlot,
  copySession,
  createAssignment,
  createBlock,
  createExercise,
  getExercise,
  updateExercise,
  deleteExercise,
  toggleExerciseFavorite,
  createRecurringSeries,
  createSubscription,
  createManualInvoice,
  createTrainerPlan,
  listTrainerPlans,
  updateSubscription,
  updateTrainerPlan,
  createTrainerAvailability,
  createSession,
  createSet,
  createSlotBooking,
  createTemplate,
  listPrograms,
  createProgram,
  updateProgram,
  deleteProgram,
  assignProgram,
  getTemplateProgression,
  listIntakeForms,
  createIntakeForm,
  updateIntakeForm,
  deleteIntakeForm,
  assignIntakeForm,
  listIntakeAssignments,
  getIntakeAssignment,
  submitIntakeAssignment,
  reviewIntakeAssignment,
  createTrainerSlot,
  deleteAssignment,
  deleteBlock,
  deleteTrainerAvailability,
  deleteSession,
  deleteSessionComment,
  deleteTemplate,
  approveSignupRequest,
  deleteSignupRequest,
  getAuthStatus,
  getCoachLinks,
  getMe,
  getSession,
  getSessionFeedback,
  getStats,
  getTemplateSchedule,
  getTrainerCalendar,
  getTrainerRoster,
  getWorkspaceClients,
  getWorkspaceDashboard,
  getClientProfile,
  getMyProfile,
  getMySessions,
  getCalendarSummary,
  getMyBookingPolicy,
  updateMyBookingPolicy,
  updateTrainerSlotCapacity,
  updateMyProfile,
  updateClientProfile,
  listClientNotes,
  createClientNote,
  deleteClientNote,
  listBodyMetrics,
  createBodyMetric,
  deleteBodyMetric,
  listProgressPhotos,
  uploadProgressPhoto,
  deleteProgressPhoto,
  progressPhotoUrl,
  getClientReport,
  getClientBilling,
  getMyBilling,
  getMyInvoices,
  getTrainerInvoices,
  getInvoiceDetail,
  getTaxSettings,
  updateTaxSettings,
  applyTaxToOpenInvoices,
  fetchInvoiceHtml,
  getTrainerBilling,
  recordClientManualPayment,
  listClientGoals,
  getGoalCurrent,
  createClientGoal,
  updateClientGoal,
  deleteClientGoal,
  listMyGoals,
  getMyConsistency,
  getClientConsistency,
  type ConsistencyData,
  listMyWeeklyCheckins,
  saveMyWeeklyCheckin,
  listClientWeeklyCheckins,
  type WeeklyCheckin,
  createMyGoal,
  updateMyGoal,
  deleteMyGoal,
  listMyMetrics,
  createMyMetric,
  parseDexaCsv,
  listMyDexaScans,
  createMyDexaScans,
  deleteMyDexaScan,
  listClientDexaScans,
  deleteMyMetric,
  listMyPhotos,
  uploadMyPhoto,
  deleteMyPhoto,
  myPhotoUrl,
  getWorkspaceReviews,
  importTrainHeroicBatch,
  inviteWorkspaceClient,
  listAssignments,
  generateSchedule,
  listRecurringBookings,
  listRecurringSeries,
  listTrainerAvailability,
  syncTrainerAvailability,
  listSignupRequests,
  listExercises,
  listSessions,
  listTemplates,
  respondCoachLink,
  addSessionItemComment,
  getSessionItemComments,
  updateSessionReview,
  listNotifications,
  markNotificationRead,
  markAllNotificationsRead,
  getPushPublicKey,
  subscribePush,
  unsubscribePush,
  updateTemplate,
  updateWorkspace,
  login,
  logout,
  parseTrainHeroicCsv,
  recoveryCheck,
  purgeFlaggedRequests,
  register,
  rejectSignupRequest,
  requestAccess,
  fetchPowProof,
  type PowProof,
  resetSession,
  saveSessionAsTemplate,
  setTemplateScheduleDay,
  updateAssignment,
  updateBlock,
  updateBooking,
  updateMe,
  updateSession,
  updateSessionComment,
  updateSet,
  deleteSet,
  uploadSetVideo,
  deleteSetVideo,
  transcribeAudio,
} from "./api";
import {
  enqueueOfflineOp,
  flushOutbox,
  getOutbox,
  isNetworkError,
  loadCachedDetails,
  loadCachedSessions,
  saveCachedDetail,
  saveCachedSessions,
} from "./offline";
import type {
  Assignment,
  Block,
  CoachLink,
  Exercise,
  ExerciseDetail,
  ExerciseRecentSession,
  ExercisePrBest,
  MuscleGroup,
  ProgressionPoint,
  RecurringBooking,
  RecurringSeries,
  RosterClient,
  SlotBooking,
  TrainerSlot,
  AvailabilityRule,
  BillingInvoice,
  BillingPayment,
  TrainerPlan,
  TrainerBillingInvoice,
  InvoiceDetail,
  TaxSettings,
  TrainerBillingResponse,
  Subscription,
  SessionFeedback,
  SessionDetail,
  Goal,
  LastTimeBlock,
  MonthlyStat,
  MuscleGroupStat,
  SessionSummary,
  SetType,
  SignupRequest,
  Stats,
  TemplateScheduleEntry,
  WeeklyStat,
  WorkoutTemplate,
  Program,
  ProgramWeekInput,
  IntakeForm,
  IntakeFormKind,
  IntakeQuestion,
  IntakeQuestionInput,
  IntakeQuestionType,
  IntakeAssignmentSummary,
  IntakeAssignmentDetail,
  YearlyStat,
  AppNotification,
  ClientProfile,
  ClientNote,
  BodyMetric,
  DexaScan,
  DexaScanDraft,
  ProgressPhoto,
  ClientReport,
  ClientBilling,
  MySessionsResponse,
  ClientBookingRow,
  ClientAvailableSlot,
  CalendarDaySummary,
  ClientGoal,
  ItemComment,
  UpdateSetRequest,
  User,
  WeightUnit,
  WorkoutSet,
  WorkspaceDashboard,
  WorkspaceReviews,
  WorkspaceSummary,
  ThemeName,
} from "./api";
import { GOAL_LABELS, GOALS, MUSCLE_GROUPS } from "./api";

const SESSION_IDLE_TIMEOUT_MS = 90 * 24 * 60 * 60 * 1000;
const THEME_IDS: ThemeName[] = [
  "slate",
  "warm",
  "nord",
  "dark",
  "rose",
  "everforest",
  "catppuccin",
  "tokyo",
];
function normalizeTheme(theme: string | null | undefined): ThemeName {
  return THEME_IDS.includes(theme as ThemeName) ? (theme as ThemeName) : "slate";
}
const LAST_ACTIVITY_KEY = "gymnote:last-activity:v1";

function clearLastActivity() {
  try {
    localStorage.removeItem(LAST_ACTIVITY_KEY);
  } catch {
    // ignore unavailable storage
  }
}

function urlBase64ToUint8Array(base64String: string): Uint8Array<ArrayBuffer> {
  const padding = "=".repeat((4 - (base64String.length % 4)) % 4);
  const base64 = (base64String + padding).replace(/-/g, "+").replace(/_/g, "/");
  const raw = window.atob(base64);
  const out = new Uint8Array(new ArrayBuffer(raw.length));
  for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
  return out;
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

/** Turns any thrown value into a readable message. */
function errorMessage(err: unknown): string {
  if (err instanceof ApiError) return err.message;
  if (err instanceof Error) return err.message;
  return "Something went wrong.";
}

/** True if the error looks like "the Rust backend isn't running". */
function isBackendDown(err: unknown): boolean {
  return err instanceof ApiError && (err.isNetworkError || err.status >= 500);
}

const BACKEND_HINT =
  "Is the Rust backend running? Start it with `cargo run` in the gym-note folder (it listens on port 3000), then reload.";

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

/** Local date as "YYYY-MM-DD" (not UTC, so late evenings don't jump a day). */
function toIsoDate(d: Date): string {
  return d.getFullYear() + "-" + pad2(d.getMonth() + 1) + "-" + pad2(d.getDate());
}

function todayIso(): string {
  return toIsoDate(new Date());
}

/** Parses "YYYY-MM-DD" as a local date. */
function parseIsoDate(iso: string): Date {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(y, m - 1, d);
}

function shiftIsoDate(iso: string, deltaDays: number): string {
  const d = parseIsoDate(iso);
  d.setDate(d.getDate() + deltaDays);
  return toIsoDate(d);
}

function tzOffsetMs(date: Date, tz: string): number {
  const fmt = new Intl.DateTimeFormat("en-US", {
    timeZone: tz,
    hourCycle: "h23",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
  const parts = fmt.formatToParts(date);
  const get = (type: string) => Number(parts.find((p) => p.type === type)?.value ?? 0);
  const asUTC = Date.UTC(
    get("year"),
    get("month") - 1,
    get("day"),
    get("hour"),
    get("minute"),
    get("second"),
  );
  return asUTC - date.getTime();
}

/** Interpret a naive wall-clock string as being in `tz` and return the real instant. */
function naiveInTzToDate(naive: string, tz: string): Date {
  const normalized = naive.replace(" ", "T");
  const [datePart, timePart = "00:00:00"] = normalized.split("T");
  const [y, m, d] = datePart.split("-").map(Number);
  const [hh = 0, mm = 0, ss = 0] = timePart.split(":").map(Number);
  if (!tz) return new Date(y, m - 1, d, hh, mm, ss);
  const wallUTC = Date.UTC(y, m - 1, d, hh, mm, ss);
  let offset = tzOffsetMs(new Date(wallUTC), tz);
  offset = tzOffsetMs(new Date(wallUTC - offset), tz);
  return new Date(wallUTC - offset);
}

/** Current wall-clock timestamp in `tz` formatted as YYYY-MM-DDTHH:MM:SS. */
function nowNaiveInTimezone(tz: string): string {
  const now = new Date();
  if (!tz) {
    return `${toIsoDate(now)}T${pad2(now.getHours())}:${pad2(now.getMinutes())}:${pad2(now.getSeconds())}`;
  }
  const fmt = new Intl.DateTimeFormat("en-US", {
    timeZone: tz,
    hourCycle: "h23",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
  const parts = fmt.formatToParts(now);
  const get = (type: string) => parts.find((p) => p.type === type)?.value ?? "00";
  return `${get("year")}-${get("month")}-${get("day")}T${get("hour")}:${get("minute")}:${get("second")}`;
}

function todayIsoInTimezone(tz: string): string {
  return nowNaiveInTimezone(tz).slice(0, 10);
}

function nowLocalDateTimeInput(): string {
  const now = new Date();
  return `${toIsoDate(now)}T${pad2(now.getHours())}:${pad2(now.getMinutes())}`;
}

function formatDateTimeShort(value: string | null | undefined): string {
  if (!value) return "—";
  const date = value.slice(0, 10);
  const time = value.slice(11, 16);
  return time ? `${date} ${time}` : date;
}

function formatDayLong(iso: string): string {
  return parseIsoDate(iso).toLocaleDateString(undefined, {
    weekday: "long",
    month: "long",
    day: "numeric",
    year: "numeric",
  });
}

function formatDayCompact(iso: string): string {
  return parseIsoDate(iso).toLocaleDateString(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
  });
}

function capitalize(s: string): string {
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/** Seconds -> "MM:SS" (or "H:MM:SS" past an hour). */
function formatClock(totalSeconds: number): string {
  const s = Math.max(0, Math.floor(totalSeconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return h > 0 ? h + ":" + pad2(m) + ":" + pad2(sec) : pad2(m) + ":" + pad2(sec);
}

/** "2026-12-19" -> "Dec 19". */
function formatShortDate(iso: string): string {
  const safe = safeDate(iso);
  return parseIsoDate(safe).toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

/** "2023-08-11" -> "Aug 11, 2023". */
function formatShortDateWithYear(iso: string): string {
  const safe = safeDate(iso);
  return parseIsoDate(safe).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
  });
}

/** "2023-08-11" -> "Aug 11 '23" (compact for chart x-axis). */
function formatAxisDate(iso: string): string {
  const safe = safeDate(iso);
  const d = parseIsoDate(safe);
  const md = d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
  const yy = String(d.getFullYear()).slice(-2);
  return `${md} '${yy}`;
}

function formatNumber(n: number): string {
  return String(Math.round(n * 10) / 10);
}

type VoiceAction =
  | { kind: "log"; setNumber?: number; weight?: number; reps?: number; setType?: SetType }
  | { kind: "multi_log"; count?: number; weight?: number; repsList: number[]; setType?: SetType }
  | { kind: "add_sets"; count: number; weight?: number; reps?: number; setType?: SetType }
  | { kind: "delta"; setNumber?: number; delta: number }
  | { kind: "same"; setNumber?: number }
  | { kind: "done"; setNumber?: number }
  | { kind: "delete"; setNumber?: number }
  | { kind: "note"; setNumber?: number; text: string }
  | { kind: "exercise_note"; text: string }
  | { kind: "set_type"; setNumber?: number; setType: SetType }
  | { kind: "rest"; mode: "start" | "pause" | "reset"; seconds?: number }
  | { kind: "switch"; direction?: "next" | "prev" }
  | { kind: "encourage" };

interface ParsedVoiceCommand {
  block: Block;
  action: VoiceAction;
}

const ENCOURAGEMENT_REPLIES = [
  "You've got this—take a breath, drop the weight if needed, and just win this next set.",
  "Hard sets are where the growth happens. One rep at a time.",
  "You don't have to be perfect today—showing up and finishing one more set counts.",
  "Shake it out, grab some water, and take 60s. You're stronger than you feel right now.",
  "Fatigue is temporary. Lower the ego, focus on clean form, and finish strong.",
  "Even a tough, messy workout beats skipping. Lock in for just one more set!",
];
const SPOKEN_ONES: Record<string, number> = {
  zero: 0, one: 1, two: 2, three: 3, four: 4, five: 5,
  six: 6, seven: 7, eight: 8, nine: 9, ten: 10,
  eleven: 11, twelve: 12, thirteen: 13, fourteen: 14, fifteen: 15,
  sixteen: 16, seventeen: 17, eighteen: 18, nineteen: 19,
};
const SPOKEN_TENS: Record<string, number> = {
  twenty: 20, thirty: 30, forty: 40, fifty: 50,
  sixty: 60, seventy: 70, eighty: 80, ninety: 90,
};

function normalizeVoiceText(raw: string): string {
  let s = raw.toLowerCase();
  // "one thirty five" / "two twenty five" -> 135 / 225
  s = s.replace(
    /\b(one|two|three|four|five)\s+(twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)(?:\s+(one|two|three|four|five|six|seven|eight|nine))?\b/g,
    (_, h: string, t: string, o?: string) =>
      String((SPOKEN_ONES[h] ?? 0) * 100 + (SPOKEN_TENS[t] ?? 0) + (o ? SPOKEN_ONES[o] ?? 0 : 0)),
  );
  // "twenty five" -> 25
  s = s.replace(
    /\b(twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)(?:[-\s]+(one|two|three|four|five|six|seven|eight|nine))?\b/g,
    (_, t: string, o?: string) => String((SPOKEN_TENS[t] ?? 0) + (o ? SPOKEN_ONES[o] ?? 0 : 0)),
  );
  // Single spoken numbers 0..19
  s = s.replace(
    /\b(zero|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen)\b/g,
    (w) => String(SPOKEN_ONES[w] ?? w),
  );
  // "22 and a half" / "22.5"
  s = s.replace(/(\d+)\s+and\s+a\s+half\b/g, (_, n: string) => `${n}.5`);
  // Ordinals for set numbers: "first set" -> "set 1"
  s = s
    .replace(/\b1st\s+set\b|\bfirst\s+set\b/g, "set 1")
    .replace(/\b2nd\s+set\b|\bsecond\s+set\b/g, "set 2")
    .replace(/\b3rd\s+set\b|\bthird\s+set\b/g, "set 3")
    .replace(/\b4th\s+set\b|\bfourth\s+set\b/g, "set 4")
    .replace(/\b5th\s+set\b|\bfifth\s+set\b/g, "set 5");

  return s
    .replace(/\b(lbs?|pounds?|kilos?|kilograms?|kgs?)\b/g, " ")
    .replace(/(?<!\d)\.(?!\d)|[,!?;:]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function matchBlockInTranscript(text: string, blocks: Block[]): { block: Block | null; rest: string } {
  let best: { block: Block; score: number; rest: string } | null = null;
  for (const b of blocks) {
    const cleanName = b.exercise_name.toLowerCase().replace(/[^a-z0-9\s]/g, " ").trim();
    const words = cleanName.split(/\s+/).filter((w) => w.length >= 3);
    if (words.length === 0) continue;
    let hits = 0;
    let rest = text;
    for (const w of words) {
      const re = new RegExp(`\\b${w}\\b`, "i");
      if (re.test(rest)) {
        hits += 1;
        rest = rest.replace(re, " ").replace(/\s+/g, " ").trim();
      }
    }
    // Also match spaced variants of compound names (e.g. "dead lift" -> "deadlift")
    if (hits === 0 && words.length === 1 && words[0].length >= 6) {
      const w = words[0];
      const spaced = rest.match(/\b([a-z]{3,})\s+([a-z]{2,})\b/g) ?? [];
      for (const pair of spaced) {
        if (pair.replace(/\s+/g, "") === w) {
          hits = 1;
          rest = rest.replace(pair, " ").replace(/\s+/g, " ").trim();
          break;
        }
      }
    }
    if (hits > 0 && (!best || hits > best.score)) {
      best = { block: b, score: hits, rest };
    }
  }
  return best ? { block: best.block, rest: best.rest } : { block: null, rest: text };
}

function parseVoiceCommand(
  raw: string,
  blocks: Block[],
  preferredBlockId?: number | null,
): ParsedVoiceCommand | null {
  if (blocks.length === 0) return null;
  const norm = normalizeVoiceText(raw);

  // Default target: last interacted exercise -> first block with an incomplete set -> last block.
  const preferred =
    preferredBlockId != null ? blocks.find((b) => b.id === preferredBlockId) ?? null : null;
  const defaultBlock =
    preferred ??
    blocks.find((b) => (b.sets ?? []).some((s) => !s.completed)) ??
    blocks[blocks.length - 1];

  // 1. Rest timer commands (global, independent of exercise)
  if (/\b(?:pause|stop)\s+(?:rest|timer)\b/.test(norm)) {
    return { block: defaultBlock, action: { kind: "rest", mode: "pause" } };
  }
  if (/\breset\s+(?:rest|timer)\b/.test(norm)) {
    return { block: defaultBlock, action: { kind: "rest", mode: "reset" } };
  }
  const restMinMatch = norm.match(/\b(?:start\s+)?(?:rest|timer)\s+(?:for\s+)?(\d+(?:\.\d+)?)\s*(?:min|mins|minute|minutes)\b/);
  if (restMinMatch) {
    return {
      block: defaultBlock,
      action: { kind: "rest", mode: "start", seconds: Math.round(Number(restMinMatch[1]) * 60) },
    };
  }
  const restSecMatch = norm.match(/\b(?:start\s+)?(?:rest|timer)(?:\s+(?:for\s+)?(\d+)\s*(?:sec|secs|second|seconds)?)?\b/);
  if (restSecMatch && (restSecMatch[1] || /\b(start\s+rest|start\s+timer|rest\s+timer)\b/.test(norm))) {
    return {
      block: defaultBlock,
      action: { kind: "rest", mode: "start", seconds: restSecMatch[1] ? Number(restSecMatch[1]) : undefined },
    };
  }

  // 2. Switch / next exercise
  if (/\bnext\s+exercise\b/.test(norm)) {
    return { block: defaultBlock, action: { kind: "switch", direction: "next" } };
  }
  if (/\b(?:prev|previous)\s+exercise\b/.test(norm)) {
    return { block: defaultBlock, action: { kind: "switch", direction: "prev" } };
  }

  const { block: matchedBlock, rest: afterEx } = matchBlockInTranscript(norm, blocks);
  const block = matchedBlock ?? defaultBlock;

  if (matchedBlock && (afterEx === "" || /^(?:(?:switch|go|jump|move|select|open|focus|on|to)\s*)+$/.test(afterEx))) {
    return { block, action: { kind: "switch" } };
  }

  let text = afterEx;

  // Detect optional set type tag anywhere in command
  let setType: SetType | undefined;
  if (/\b(?:warm[\s-]?up|warmup)\b/.test(text)) {
    setType = "warmup";
    text = text.replace(/\b(?:warm[\s-]?up|warmup)\b/g, " ").replace(/\s+/g, " ").trim();
  } else if (/\bdrop(?:\s+set)?\b/.test(text)) {
    setType = "drop";
    text = text.replace(/\bdrop(?:\s+set)?\b/g, " ").replace(/\s+/g, " ").trim();
  } else if (/\b(?:to\s+)?failure\b/.test(text)) {
    setType = "failure";
    text = text.replace(/\b(?:to\s+)?failure\b/g, " ").replace(/\s+/g, " ").trim();
  } else if (/\bworking(?:\s+set)?\b/.test(text)) {
    setType = "working";
    text = text.replace(/\bworking(?:\s+set)?\b/g, " ").replace(/\s+/g, " ").trim();
  }

  let setNumber: number | undefined;
  const setMatch = text.match(/\bset\s+(\d+)\b/);
  if (setMatch) {
    setNumber = Number(setMatch[1]);
    text = text.replace(setMatch[0], " ").replace(/\s+/g, " ").trim();
  }

  // Exercise-level note vs set note
  const exNoteMatch = text.match(/\bexercise\s+note\s+(.+)$/);
  if (exNoteMatch && exNoteMatch[1].trim()) {
    return { block, action: { kind: "exercise_note", text: exNoteMatch[1].trim() } };
  }

  const noteMatch = text.match(/\bnote\s+(.+)$/);
  if (noteMatch && noteMatch[1].trim()) {
    return { block, action: { kind: "note", setNumber, text: noteMatch[1].trim() } };
  }

  // Undo / delete set
  if (/\b(?:undo|delete|remove)(?:\s+(?:last\s+)?set)?\b/.test(text)) {
    return { block, action: { kind: "delete", setNumber } };
  }

  if (/\b(same|repeat)\b/.test(text)) {
    return { block, action: { kind: "same", setNumber } };
  }

  // Delta weight: "up 5", "add 10", "increase 5", "minus 5", "lower 10"
  const upMatch = text.match(/\b(?:up|add|plus|increase(?:\s+by)?)\s+(\d+(?:\.\d+)?)\b/);
  if (upMatch && !/\bsets?\b/.test(text)) {
    return { block, action: { kind: "delta", setNumber, delta: Number(upMatch[1]) } };
  }
  const downMatch = text.match(/\b(?:minus|down|lower|decrease(?:\s+by)?)\s+(\d+(?:\.\d+)?)\b/);
  if (downMatch && !/\bsets?\b/.test(text)) {
    return { block, action: { kind: "delta", setNumber, delta: -Number(downMatch[1]) } };
  }

  // Multi-set: "3 sets of 185 for 8" or "add 3 sets"
  const multiSetWithWeight = text.match(
    /\b(\d+)\s+sets?(?:\s+of)?\s+(\d+(?:\.\d+)?)\s*(?:for|x|by|at|times|\*|,)?\s*(\d+)\b/,
  );
  if (multiSetWithWeight) {
    const count = Math.min(10, Math.max(1, Number(multiSetWithWeight[1])));
    const weight = Number(multiSetWithWeight[2]);
    const reps = Math.round(Number(multiSetWithWeight[3]));
    return { block, action: { kind: "add_sets", count, weight, reps, setType } };
  }
  const addSetsOnly = text.match(/\b(?:add\s+)?(\d+)\s+sets?\b/);
  if (addSetsOnly) {
    const count = Math.min(10, Math.max(1, Number(addSetsOnly[1])));
    return { block, action: { kind: "add_sets", count, setType } };
  }

  // Multi-rep list at one weight: "185 for 8, 8, and 7"
  const multiRepList = text.match(
    /^(\d+(?:\.\d+)?)\s*(?:for|at|x)?\s*(\d+(?:\s*(?:,|and)\s*\d+)+)\b/,
  );
  if (multiRepList) {
    const weight = Number(multiRepList[1]);
    const repsList = multiRepList[2]
      .split(/\s*(?:,|and)\s*/)
      .map((n) => Math.round(Number(n)))
      .filter((n) => n > 0 && n <= 50);
    if (repsList.length >= 2) {
      return { block, action: { kind: "multi_log", weight, repsList, setType } };
    }
  }

  // "135 4 8" where "for" was transcribed as "4"
  const threeNumFor = text.match(/^(\d+(?:\.\d+)?)\s+4\s+(\d+)\b/);
  if (threeNumFor) {
    return {
      block,
      action: {
        kind: "log",
        setNumber,
        weight: Number(threeNumFor[1]),
        reps: Math.round(Number(threeNumFor[2])),
        setType,
      },
    };
  }

  // "135 for 8", "135 x 8", "135 by 8", "135 8"
  const wrMatch = text.match(/(\d+(?:\.\d+)?)\s*(?:for|x|by|at|times|\*|,)?\s*(\d+)\s*(?:reps?)?\b/);
  if (wrMatch) {
    const w = Number(wrMatch[1]);
    let r = Math.round(Number(wrMatch[2]));
    // If "for 8" got glued as "48" (e.g. "135 48"), peel off the leading "4"
    if (r >= 41 && r <= 49) {
      r = r - 40;
    }
    if (r > 0 && r <= 50) {
      return {
        block,
        action: {
          kind: "log",
          setNumber,
          weight: w,
          reps: r,
          setType,
        },
      };
    }
  }

  // Glued 5-digit "13548" -> 135 for 8
  const gluedFor = text.match(/^(\d{2,3})4(\d)\b/);
  if (gluedFor) {
    return {
      block,
      action: {
        kind: "log",
        setNumber,
        weight: Number(gluedFor[1]),
        reps: Number(gluedFor[2]),
        setType,
      },
    };
  }

  // "8 reps" or "did 8"
  const repsOnly = text.match(/\b(?:did\s+)?(\d+)\s*reps?\b/) ?? text.match(/\bdid\s+(\d+)\b/);
  if (repsOnly) {
    return {
      block,
      action: { kind: "log", setNumber, reps: Math.round(Number(repsOnly[1])), setType },
    };
  }

  if (/\b(done|check|complete|finished)\b/.test(text)) {
    return { block, action: { kind: "done", setNumber } };
  }

  // Just a set type command (e.g. "mark set 2 warmup" or "warmup")
  if (setType && text.length <= 12) {
    return { block, action: { kind: "set_type", setNumber, setType } };
  }

  // Motivational support for self-doubt, fatigue, or frustration
  if (
    /\b(can'?t do (?:this|it)|cannot do (?:this|it)|can'?t handle|can'?t lift|can'?t keep going|can'?t finish|don'?t (?:want to|wanna|feel like)|not (?:feeling it|in the mood|gonna make it|going to make it)|too hard|so hard|too heavy|so heavy|want to quit|wanna quit|i quit|give up|giving up|exhausted|drained|feeling weak|feel weak|i'?m weak|losing it|mentally|i'?m done|hate this|hate working out|no energy|so tired|i'?m tired|burnt out|burned out|gassed|wiped|cooked|struggling|impossible|skip this)\b/i.test(
      raw,
    )
  ) {
    return { block, action: { kind: "encourage" } };
  }

  return null;
}

/** "135×8 · 135×8 · 145×6 lb", "135 lb", "×8", or "(no sets logged)". */
function formatLastTimeSets(last: LastTimeBlock): string {
  const unit = last.weight_unit === "kg" ? "kg" : "lb";
  const sets = last.sets ?? [];
  if (sets.length === 0) return "(no sets logged)";
  let unitShownInline = false;
  let anyWeightWithReps = false;
  const parts = sets.map((s) => {
    const hasW = s.weight !== null && s.weight !== undefined;
    const hasR = s.reps !== null && s.reps !== undefined;
    if (hasW && hasR) {
      anyWeightWithReps = true;
      return formatNumber(s.weight!) + "×" + s.reps;
    }
    if (hasW) {
      unitShownInline = true;
      return formatNumber(s.weight!) + " " + unit;
    }
    if (hasR) return "×" + s.reps;
    return "—";
  });
  const joined = parts.join(" · ");
  const anyWeight = sets.some((s) => s.weight !== null && s.weight !== undefined);
  return anyWeight && anyWeightWithReps && !unitShownInline ? joined + " " + unit : joined;
}

function browserTimezone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  } catch {
    return "UTC";
  }
}

const TIMEZONE_OPTIONS: string[] = (() => {
  try {
    const supported = (Intl as unknown as { supportedValuesOf?: (key: string) => string[] }).supportedValuesOf;
    if (typeof supported === "function") {
      return supported("timeZone");
    }
  } catch {
    // fall through
  }
  return [
    "UTC",
    "America/Los_Angeles",
    "America/Denver",
    "America/Chicago",
    "America/New_York",
    "Europe/London",
    "Europe/Berlin",
    "Asia/Kolkata",
    "Asia/Singapore",
    "Asia/Tokyo",
    "Australia/Sydney",
  ];
})();

const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const WEEKDAY_LETTERS = ["M", "T", "W", "T", "F", "S", "S"];
const WEEKDAY_NAMES = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/** Local weekday index matching backend convention: 0=Mon .. 6=Sun. */
function weekdayIndex(iso: string): number {
  return (parseIsoDate(iso).getDay() + 6) % 7;
}

const SIDEBAR_OPEN_KEY = "gym-note-sidebar-open";
const NARROW_QUERY = "(max-width: 760px)";

/** True on phone-width screens, where the sidebar overlays the page instead of pushing it. */
function isNarrowScreen(): boolean {
  try {
    return window.matchMedia(NARROW_QUERY).matches;
  } catch {
    return false;
  }
}

/** Saved sidebar state; if never set, open on wide screens and closed on narrow ones. */
function loadSidebarOpen(): boolean {
  try {
    const saved = localStorage.getItem(SIDEBAR_OPEN_KEY);
    if (saved === "open") return true;
    if (saved === "closed") return false;
  } catch {
    // Storage unavailable: fall through to the default.
  }
  return !isNarrowScreen();
}

function saveSidebarOpen(open: boolean) {
  try {
    localStorage.setItem(SIDEBAR_OPEN_KEY, open ? "open" : "closed");
  } catch {
    // Ignore storage errors; the sidebar still works for this visit.
  }
}

/** "YYYY-MM-DD" if valid, otherwise the date part of created_at, otherwise today. */
function safeDate(sessionDate: string | null | undefined, createdAt?: string | null): string {
  if (typeof sessionDate === "string" && /^\d{4}-\d{2}-\d{2}$/.test(sessionDate)) return sessionDate;
  if (typeof createdAt === "string" && /^\d{4}-\d{2}-\d{2}/.test(createdAt)) return createdAt.slice(0, 10);
  return todayIso();
}

const SET_TYPE_ORDER: SetType[] = ["working", "warmup", "drop", "failure"];
const SET_TYPE_META: Record<SetType, { badge: string; label: string }> = {
  working: { badge: "", label: "Working set" },
  warmup: { badge: "W", label: "Warmup set" },
  drop: { badge: "D", label: "Drop set" },
  failure: { badge: "F", label: "To failure" },
};

function nextSetType(current: SetType | undefined): SetType {
  const idx = SET_TYPE_ORDER.indexOf(current ?? "working");
  return SET_TYPE_ORDER[(idx + 1) % SET_TYPE_ORDER.length];
}

function convertWeightClient(w: number, from: WeightUnit, to: WeightUnit): number {
  if (from === to) return w;
  const factor = 2.2046226218;
  const raw = from === "lb" ? w / factor : w * factor;
  return Math.round(raw * 10) / 10;
}

interface PrAchievement {
  label: string;
  current: string;
  previous: string;
}

function computeSetPrAchievements(
  set: WorkoutSet,
  prBest: ExercisePrBest | null | undefined,
  unit: WeightUnit = "lb",
): PrAchievement[] {
  if (!set.completed || set.set_type === "warmup") return [];
  if (set.weight === null || set.reps === null || set.weight <= 0 || set.reps <= 0) return [];
  if (!prBest) return []; // Need prior history to celebrate beating a PR
  const w = set.weight;
  const r = set.reps;
  const e1rm = Math.round(w * (1 + r / 30) * 10) / 10;
  const vol = Math.round(w * r * 10) / 10;
  const out: PrAchievement[] = [];
  const prevRep = (prBest.rep_maxes ?? []).find((x) => x.reps === r)?.weight ?? null;
  if (prevRep !== null && w > prevRep) {
    out.push({
      label: r === 1 ? "1RM PR" : `${r}RM PR`,
      current: `${w} ${unit} × ${r}`,
      previous: `${prevRep} ${unit} × ${r}`,
    });
  }
  if (prBest.best_e1rm !== null && e1rm > prBest.best_e1rm) {
    out.push({
      label: "Est. 1RM PR",
      current: `${e1rm} ${unit} est. 1RM (${w} × ${r})`,
      previous: `${prBest.best_e1rm} ${unit}`,
    });
  }
  if (prBest.best_volume !== null && vol > prBest.best_volume) {
    out.push({
      label: "Volume PR",
      current: `${vol} ${unit} (${w} × ${r})`,
      previous: `${prBest.best_volume} ${unit}`,
    });
  }
  return out;
}

function computeSetPr(
  set: WorkoutSet,
  prBest: ExercisePrBest | null | undefined,
  unit: WeightUnit = "lb",
): string | null {
  return computeSetPrAchievements(set, prBest, unit)[0]?.label ?? null;
}

function isBarbellExercise(name: string): boolean {
  const n = name.toLowerCase();
  if (/barbell/.test(n)) return true;
  const nonBarbell =
    /(dumbbell|\bdb\b|kettlebell|\bkb\b|cable|machine|smith|band|bodyweight|\bbw\b|trx|lunge|push[- ]?up|pull[- ]?up|chin[- ]?up|plank|crunch|sit[- ]?up|leg press|leg extension|leg curl|pulldown|seated row|pec deck|farmer'?s? carry|sled|bike|rower|rowing|cycling|cardio|sprint|walking|hack squat|glute bridge|step[- ]?up|box jump|dip\b)/;
  if (nonBarbell.test(n)) return false;
  return /(back squat|front squat|bench press|deadlift|overhead press|shoulder press|push press|push jerk|bent over row|pendlay row|romanian|\brdl\b|good morning|hip thrust|snatch|clean|jerk|thruster|ez bar|skull crusher|floor press|rack pull)/.test(
    n,
  );
}

function calcPlatesPerSide(targetWeight: number, barWeight: number, unit: WeightUnit): { plates: number[]; remainder: number } {
  const available = unit === "kg" ? [25, 20, 15, 10, 5, 2.5, 1.25] : [45, 35, 25, 10, 5, 2.5];
  let perSide = Math.max(0, (targetWeight - barWeight) / 2);
  const plates: number[] = [];
  for (const p of available) {
    while (perSide + 1e-6 >= p) {
      plates.push(p);
      perSide -= p;
    }
  }
  return { plates, remainder: Math.round(perSide * 2 * 10) / 10 };
}

/** Makes a session safe to render even if the backend omitted fields. */
function normalizeDetail(d: SessionDetail): SessionDetail {
  const blocks = (d.blocks ?? []).map((b) => ({
    ...b,
    weight_unit: b.weight_unit === "kg" ? ("kg" as WeightUnit) : ("lb" as WeightUnit),
    superset_group: b.superset_group ?? null,
    pr_best: b.pr_best ?? null,
    sets: (b.sets ?? []).map((s) => ({ ...s, set_type: (s.set_type ?? "working") as SetType })),
    last_time: b.last_time
      ? {
          ...b.last_time,
          sets: (b.last_time.sets ?? []).map((s) => ({ ...s, set_type: (s.set_type ?? "working") as SetType })),
        }
      : null,
  }));
  return { ...d, session_date: safeDate(d.session_date, d.created_at), blocks };
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------


// ---------------------------------------------------------------------------
// Auth gate: loading -> sign in / create account -> the workout app
// ---------------------------------------------------------------------------

export default function App() {
  const [currentUser, setCurrentUser] = useState<User | null>(null);
  const [checkingAuth, setCheckingAuth] = useState(true);

  useEffect(() => {
    document.documentElement.dataset.theme = normalizeTheme(currentUser?.theme);
  }, [currentUser?.theme]);

  function handleAuthenticated(user: User) {
    try {
      localStorage.setItem(LAST_ACTIVITY_KEY, String(Date.now()));
      // Fresh login always starts at the role default (trainer dashboard / client today).
      localStorage.removeItem(`gymnote:route:v1:${user.id}`);
      window.history.replaceState(null, "", window.location.pathname + window.location.search);
    } catch {
      // ignore unavailable storage
    }
    setCurrentUser(user);
  }

  function handleLoggedOut() {
    clearLastActivity();
    try {
      if (currentUser) localStorage.removeItem(`gymnote:route:v1:${currentUser.id}`);
      window.history.replaceState(null, "", window.location.pathname + window.location.search);
    } catch {
      // ignore history errors
    }
    setCurrentUser(null);
  }

  useEffect(() => {
    let cancelled = false;
    getMe()
      .then((user) => {
        if (!cancelled) setCurrentUser(user);
      })
      .catch(() => {
        // 401 (not signed in) or backend unreachable: show the sign-in screen.
        if (!cancelled) setCurrentUser(null);
      })
      .finally(() => {
        if (!cancelled) setCheckingAuth(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  if (checkingAuth) {
    return (
      <div className="auth-page">
        <p className="muted">Loading…</p>
      </div>
    );
  }

  return (
    <>
      <InstallPromptHost />
      {currentUser === null ? (
        <AuthScreen onAuthenticated={handleAuthenticated} />
      ) : (
        <WorkoutApp
          key={currentUser.id}
          currentUser={currentUser}
          onUserUpdated={setCurrentUser}
          onLoggedOut={handleLoggedOut}
        />
      )}
    </>
  );
}

type AuthMode = "signin" | "setup" | "request" | "code";

type BeforeInstallPromptEvent = Event & {
  prompt: () => Promise<void>;
  userChoice: Promise<{ outcome: "accepted" | "dismissed"; platform: string }>;
};

function isStandalonePwa(): boolean {
  if (typeof window === "undefined") return false;
  const standaloneMatch = window.matchMedia?.("(display-mode: standalone)").matches;
  const iosStandalone = (navigator as Navigator & { standalone?: boolean }).standalone === true;
  return Boolean(standaloneMatch || iosStandalone);
}

function isIosDevice(): boolean {
  if (typeof navigator === "undefined") return false;
  const ua = navigator.userAgent || "";
  if (/iphone|ipad|ipod/i.test(ua)) return true;
  // iPadOS 13+ reports MacIntel with touch support.
  return navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1;
}

type InstallPlatform = "ios" | "android" | "desktop-chromium" | "safari-mac" | "firefox" | "other";

function getInstallPlatform(): InstallPlatform {
  if (isIosDevice()) return "ios";
  const ua = (typeof navigator !== "undefined" && navigator.userAgent) || "";
  const android = /android/i.test(ua);
  if (android) return "android";
  const firefox = /firefox|fxios/i.test(ua);
  const safariMac =
    /macintosh|mac os x/i.test(ua) && /safari/i.test(ua) && !/(chrome|chromium|edg|firefox)/i.test(ua);
  if (safariMac) return "safari-mac";
  if (firefox) return "firefox";
  if (/(chrome|chromium|edg\/|opr\/|brave)/i.test(ua)) return "desktop-chromium";
  return "other";
}

const INSTALL_ICON = (
  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" aria-hidden="true">
    <path
      d="M12 3v11m0 0l-4-4m4 4l4-4M4 17v2a2 2 0 002 2h12a2 2 0 002-2v-2"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
    />
  </svg>
);

/** App-level host: owns beforeinstallprompt + install instructions modal across auth/app. */
function InstallPromptHost() {
  const [deferred, setDeferred] = useState<BeforeInstallPromptEvent | null>(null);
  const [showHelp, setShowHelp] = useState(false);
  const [installed, setInstalled] = useState<boolean>(() => isStandalonePwa());

  useEffect(() => {
    function onBeforeInstall(e: Event) {
      e.preventDefault();
      setDeferred(e as BeforeInstallPromptEvent);
    }
    function onInstalled() {
      setInstalled(true);
      setDeferred(null);
      setShowHelp(false);
    }
    function onOpenHelp() {
      if (isStandalonePwa()) return;
      setShowHelp(true);
    }
    window.addEventListener("beforeinstallprompt", onBeforeInstall);
    window.addEventListener("appinstalled", onInstalled);
    window.addEventListener("gymnote:install-help", onOpenHelp);
    return () => {
      window.removeEventListener("beforeinstallprompt", onBeforeInstall);
      window.removeEventListener("appinstalled", onInstalled);
      window.removeEventListener("gymnote:install-help", onOpenHelp);
    };
  }, []);

  useEffect(() => {
    function onInstallRequest() {
      if (installed || isStandalonePwa()) return;
      if (deferred) {
        void deferred
          .prompt()
          .then(() => deferred.userChoice)
          .then((choice) => {
            if (choice.outcome === "accepted") {
              setInstalled(true);
              setDeferred(null);
            } else {
              setDeferred(null);
            }
          })
          .catch(() => {
            setShowHelp(true);
          });
      } else {
        setShowHelp(true);
      }
    }
    window.addEventListener("gymnote:install-app", onInstallRequest);
    return () => window.removeEventListener("gymnote:install-app", onInstallRequest);
  }, [deferred, installed]);

  useEffect(() => {
    if (!showHelp) return;
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") setShowHelp(false);
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [showHelp]);

  if (!showHelp) return null;
  return createPortal(
    <div
      className="modal-backdrop"
      role="presentation"
      onClick={(e) => e.target === e.currentTarget && setShowHelp(false)}
    >
      <div
        className="card modal install-modal"
        role="dialog"
        aria-modal="true"
        aria-label="Install GymNote"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <div>
            <h3>Install GymNote</h3>
            <p className="muted small" style={{ margin: 0 }}>
              Add it to your home screen or desktop for a full-screen, app-like experience.
            </p>
          </div>
          <button
            type="button"
            className="btn icon"
            onClick={() => setShowHelp(false)}
            aria-label="Close install instructions"
          >
            ✕
          </button>
        </div>
        <div className="install-steps">
          {(() => {
            const platform = getInstallPlatform();
            if (platform === "ios") {
              return (
                <>
                  <div className="install-step">
                    <span className="install-step-num">1</span>
                    <span>
                      Open this page in <strong>Safari</strong> (if you&apos;re not already).
                    </span>
                  </div>
                  <div className="install-step">
                    <span className="install-step-num">2</span>
                    <span>
                      Tap the <strong>Share</strong> button (square with arrow) in the toolbar.
                    </span>
                  </div>
                  <div className="install-step">
                    <span className="install-step-num">3</span>
                    <span>
                      Scroll down and tap <strong>Add to Home Screen</strong>, then <strong>Add</strong>.
                    </span>
                  </div>
                </>
              );
            }
            if (platform === "android") {
              return (
                <>
                  <div className="install-step">
                    <span className="install-step-num">1</span>
                    <span>
                      In <strong>Chrome</strong>: open the menu (⋮) → <strong>Install app</strong> or{" "}
                      <strong>Add to Home screen</strong>.
                    </span>
                  </div>
                  <div className="install-step">
                    <span className="install-step-num">2</span>
                    <span>
                      In <strong>Firefox</strong>: menu (⋮) → <strong>Install</strong> or{" "}
                      <strong>Add to Home screen</strong>.
                    </span>
                  </div>
                  <div className="install-step">
                    <span className="install-step-num">3</span>
                    <span>Confirm — GymNote appears as an app icon on your home screen.</span>
                  </div>
                </>
              );
            }
            if (platform === "safari-mac") {
              return (
                <>
                  <div className="install-step">
                    <span className="install-step-num">1</span>
                    <span>
                      In Safari&apos;s menu bar, choose <strong>File → Add to Dock…</strong>
                    </span>
                  </div>
                  <div className="install-step">
                    <span className="install-step-num">2</span>
                    <span>
                      Click <strong>Add</strong> — GymNote opens from the Dock like a native app.
                    </span>
                  </div>
                </>
              );
            }
            if (platform === "firefox") {
              return (
                <>
                  <div className="install-step">
                    <span className="install-step-num">1</span>
                    <span>
                      Firefox desktop doesn&apos;t support installing PWAs natively. For an app-like
                      install, open this page in <strong>Chrome</strong>, <strong>Edge</strong>, or{" "}
                      <strong>Safari</strong> (macOS).
                    </span>
                  </div>
                  <div className="install-step">
                    <span className="install-step-num">2</span>
                    <span>
                      Or just bookmark this page — everything works in the browser too.
                    </span>
                  </div>
                </>
              );
            }
            if (platform === "desktop-chromium") {
              return (
                <>
                  <div className="install-step">
                    <span className="install-step-num">1</span>
                    <span>
                      Click the <strong>install icon</strong> in the address bar (a screen with a down
                      arrow), or open the browser menu.
                    </span>
                  </div>
                  <div className="install-step">
                    <span className="install-step-num">2</span>
                    <span>
                      <strong>Chrome:</strong> Cast, save, and share → <strong>Install page as app</strong>.
                      <br />
                      <strong>Edge:</strong> Apps → <strong>Install this site as an app</strong>.
                    </span>
                  </div>
                  <div className="install-step">
                    <span className="install-step-num">3</span>
                    <span>Click <strong>Install</strong> — GymNote gets its own window and taskbar icon.</span>
                  </div>
                </>
              );
            }
            return (
              <>
                <div className="install-step">
                  <span className="install-step-num">1</span>
                  <span>
                    On <strong>iPhone/iPad</strong>: Safari → Share → Add to Home Screen.
                  </span>
                </div>
                <div className="install-step">
                  <span className="install-step-num">2</span>
                  <span>
                    On <strong>Android</strong>: Chrome menu (⋮) → Install app / Add to Home screen.
                  </span>
                </div>
                <div className="install-step">
                  <span className="install-step-num">3</span>
                  <span>
                    On <strong>Desktop</strong>: Chrome/Edge address-bar install icon; Safari macOS → File
                    → Add to Dock.
                  </span>
                </div>
              </>
            );
          })()}
        </div>
        <div className="survey-modal-actions">
          <button type="button" className="btn" onClick={() => setShowHelp(false)}>
            Close
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}

function InstallAppButton({
  variant = "topbar",
  onTrigger,
}: {
  variant?: "topbar" | "auth" | "menu";
  onTrigger?: () => void;
}) {
  const [installed, setInstalled] = useState<boolean>(() => isStandalonePwa());
  useEffect(() => {
    function onInstalled() {
      setInstalled(true);
    }
    window.addEventListener("appinstalled", onInstalled);
    return () => window.removeEventListener("appinstalled", onInstalled);
  }, []);
  if (installed || isStandalonePwa()) return null;
  function handleClick() {
    onTrigger?.();
    window.dispatchEvent(new Event("gymnote:install-app"));
  }
  return (
    <button
      type="button"
      className={
        variant === "topbar"
          ? "btn icon install-btn-topbar"
          : variant === "menu"
            ? "install-menu-btn"
            : "btn small install-btn-auth"
      }
      onClick={handleClick}
      aria-label="Install app"
      title="Install app"
    >
      {variant === "topbar" || variant === "menu" ? INSTALL_ICON : "Install app"}
      {variant === "menu" && <span>Install app</span>}
    </button>
  );
}

function AuthScreen({ onAuthenticated }: { onAuthenticated: (user: User) => void }) {
  const [needsSetup, setNeedsSetup] = useState<boolean | null>(null);
  const [mode, setMode] = useState<AuthMode>("signin");
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [phone, setPhone] = useState("");
  const [inviteCode, setInviteCode] = useState("");
  const [website, setWebsite] = useState(""); // honeypot
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [requested, setRequested] = useState<string | null>(null);
  const [powProof, setPowProof] = useState<PowProof | null>(null);
  const [powBusy, setPowBusy] = useState(false);
  const [powError, setPowError] = useState<string | null>(null);
  const powReqRef = useRef(0);

  const loadPow = useCallback(async () => {
    const reqId = ++powReqRef.current;
    setPowBusy(true);
    setPowError(null);
    setPowProof(null);
    try {
      const proof = await fetchPowProof();
      if (reqId !== powReqRef.current) return;
      setPowProof(proof);
    } catch (err) {
      if (reqId !== powReqRef.current) return;
      setPowError(errorMessage(err));
    } finally {
      if (reqId === powReqRef.current) setPowBusy(false);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    getAuthStatus()
      .then((s) => {
        if (cancelled) return;
        setNeedsSetup(s.needs_setup);
        if (s.needs_setup) setMode("setup");
      })
      .catch(() => {
        if (!cancelled) setNeedsSetup(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  function switchMode(next: AuthMode) {
    setMode(next);
    setError(null);
    setRequested(null);
    setPassword("");
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    if (!powProof) {
      setError(powError ?? "Please complete the human verification check below first.");
      return;
    }
    if (mode === "request") {
      setBusy(true);
      try {
        const res = await requestAccess(email.trim(), website, powProof);
        setRequested(res.message);
        setPowProof(null);
      } catch (err) {
        setError(errorMessage(err));
        setPowProof(null);
      } finally {
        setBusy(false);
      }
      return;
    }
    if (mode === "setup" || mode === "code") {
      if (name.trim() === "") {
        setError("Please enter your name.");
        return;
      }
      if (password.length < 8) {
        setError("Password must be at least 8 characters.");
        return;
      }
      if (mode === "code" && inviteCode.trim() === "") {
        setError("Please enter your invite code.");
        return;
      }
    }
    setBusy(true);
    try {
      const user =
        mode === "signin"
          ? await login({ email: email.trim(), password, ...powProof })
          : await register({
              name: name.trim(),
              email: email.trim(),
              password,
              phone: phone.trim() === "" ? undefined : phone.trim(),
              invite_code: mode === "code" ? inviteCode.trim() : undefined,
              ...powProof,
            });
      onAuthenticated(user);
    } catch (err) {
      setError(errorMessage(err));
      setPowProof(null);
    } finally {
      setBusy(false);
    }
  }

  if (needsSetup === null) {
    return (
      <div className="auth-page">
        <p className="muted">Loading…</p>
      </div>
    );
  }

  const tabs: { id: AuthMode; label: string }[] = needsSetup
    ? [
        { id: "signin", label: "Sign In" },
        { id: "setup", label: "Create Admin Account" },
      ]
    : [
        { id: "signin", label: "Sign In" },
        { id: "request", label: "Request Access" },
        { id: "code", label: "Have a Code" },
      ];
  const creating = mode === "setup" || mode === "code";

  return (
    <div className="auth-page">
      <form className="card auth-card" onSubmit={handleSubmit}>
        <div className="auth-head">
          <h1>Gym Note</h1>
          <p className="muted">Log your workouts, simply.</p>
        </div>

        {needsSetup && (
          <p className="setup-banner">First-Time Setup — Create Admin Account</p>
        )}

        <div
          className={"auth-toggle" + (tabs.length === 3 ? " three" : "")}
          role="tablist"
          aria-label="Sign in or request access"
        >
          {tabs.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={mode === t.id}
              className={"auth-toggle-option" + (mode === t.id ? " active" : "")}
              onClick={() => switchMode(t.id)}
            >
              {t.label}
            </button>
          ))}
        </div>

        {!(mode === "request" && requested !== null) && (
          <div className={"pow-widget" + (powProof ? " verified" : "") + (powBusy ? " checking" : "")}>
            <button
              type="button"
              className="pow-check"
              role="checkbox"
              aria-checked={powProof !== null}
              aria-busy={powBusy}
              disabled={powBusy || powProof !== null}
              onClick={() => void loadPow()}
            >
              <span className="pow-box" aria-hidden="true">
                {powProof ? (
                  <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
                    <path
                      d="M5 12.5l4.2 4.2L19 7"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="2.6"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                ) : powBusy ? (
                  <span className="pow-spinner" />
                ) : null}
              </span>
              <span className="pow-label">
                {powProof ? "Verified" : powBusy ? "Verifying…" : "Verify"}
              </span>
            </button>
            <span className="pow-brand">GymNote security</span>
            {powError !== null && (
              <p className="auth-error pow-error" role="alert">
                {powError}{" "}
                <button type="button" className="btn link small" onClick={() => void loadPow()}>
                  Retry
                </button>
              </p>
            )}
          </div>
        )}

        {mode === "request" ? (
          requested !== null ? (
            <p className="auth-ok request-done" role="status">
              {requested}
            </p>
          ) : (
            <>
              <label className="auth-field">
                <span>Email</span>
                <input
                  type="email"
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                  autoComplete="email"
                  required
                />
              </label>
              {/* Honeypot: hidden from people, filled in by bots. */}
              <div className="hp-field" aria-hidden="true">
                <label>
                  Website
                  <input
                    type="text"
                    name="website"
                    value={website}
                    onChange={(e) => setWebsite(e.target.value)}
                    tabIndex={-1}
                    autoComplete="off"
                  />
                </label>
              </div>
              {error !== null && (
                <p className="auth-error" role="alert">
                  {error}
                </p>
              )}
              <button type="submit" className="btn primary auth-submit" disabled={busy || powBusy || !powProof}>
                {busy ? "Please wait…" : "Request Invite"}
              </button>
            </>
          )
        ) : (
          <>
            {mode === "code" && (
              <label className="auth-field">
                <span>Invite Code</span>
                <input
                  value={inviteCode}
                  onChange={(e) => setInviteCode(e.target.value)}
                  placeholder="e.g. ABCD-1234"
                  autoComplete="one-time-code"
                  required
                />
              </label>
            )}

            {creating && (
              <label className="auth-field">
                <span>Name</span>
                <input value={name} onChange={(e) => setName(e.target.value)} autoComplete="name" required />
              </label>
            )}

            <label className="auth-field">
              <span>Email</span>
              <input
                type="email"
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                autoComplete="email"
                required
              />
            </label>

            <label className="auth-field">
              <span>Password</span>
              <input
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete={mode === "signin" ? "current-password" : "new-password"}
                required
              />
              {creating && <span className="muted small">At least 8 characters</span>}
            </label>

            {creating && (
              <label className="auth-field">
                <span>
                  Phone <span className="muted small">(optional)</span>
                </span>
                <input type="tel" value={phone} onChange={(e) => setPhone(e.target.value)} autoComplete="tel" />
              </label>
            )}

            {error !== null && (
              <p className="auth-error" role="alert">
                {error}
              </p>
            )}

            <button type="submit" className="btn primary auth-submit" disabled={busy || powBusy || !powProof}>
              {busy
                ? "Please wait…"
                : mode === "signin"
                  ? "Sign In"
                  : mode === "setup"
                    ? "Create Admin Account"
                    : "Create Account"}
            </button>
          </>
        )}
      </form>
    </div>
  );
}

function AdminModal({ onClose }: { onClose: () => void }) {
  const [rows, setRows] = useState<SignupRequest[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [codes, setCodes] = useState<Record<number, string>>({});
  const [copiedId, setCopiedId] = useState<number | null>(null);
  const [busyId, setBusyId] = useState<number | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const list = await listSignupRequests();
      setRows(Array.isArray(list) ? list : []);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  async function run(id: number | null, action: () => Promise<void>) {
    setBusyId(id ?? -1);
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyId(null);
    }
  }

  const approve = (id: number) =>
    run(id, async () => {
      const res = await approveSignupRequest(id);
      setCodes((c) => ({ ...c, [id]: res.invite_code }));
      setRows((list) => list.map((r) => (r.id === id ? res.request : r)));
    });

  const reject = (id: number) =>
    run(id, async () => {
      const updated = await rejectSignupRequest(id);
      setCodes((c) => {
        const next = { ...c };
        delete next[id];
        return next;
      });
      setRows((list) => list.map((r) => (r.id === id ? updated : r)));
    });

  const remove = (id: number) =>
    run(id, async () => {
      await deleteSignupRequest(id);
      setRows((list) => list.filter((r) => r.id !== id));
    });

  const purge = () =>
    run(null, async () => {
      await purgeFlaggedRequests();
      await load();
    });

  async function copyCode(id: number, code: string) {
    try {
      await navigator.clipboard.writeText(code);
      setCopiedId(id);
      setTimeout(() => setCopiedId((c) => (c === id ? null : c)), 1500);
    } catch {
      setError("Could not copy automatically. Select the code and copy it.");
    }
  }

  const purgeable = rows.some((r) => r.flagged_reason !== null || r.status === "rejected");

  return (
    <div className="wizard-overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="card admin-modal" role="dialog" aria-modal="true" aria-label="Signup requests">
        <div className="account-top">
          <h2>Signup Requests</h2>
          <button type="button" className="btn link" onClick={onClose} aria-label="Close admin panel">
            ✕
          </button>
        </div>
        <div className="admin-toolbar">
          <span className="muted small">
            {rows.length} request{rows.length === 1 ? "" : "s"}
          </span>
          {purgeable && (
            <button type="button" className="btn small-btn" onClick={() => void purge()} disabled={busyId !== null}>
              Purge Flagged &amp; Rejected
            </button>
          )}
        </div>
        {error !== null && <p className="auth-error">{error}</p>}
        {loading && <p className="muted">Loading…</p>}
        {!loading && rows.length === 0 && <p className="muted">No signup requests yet.</p>}
        <ul className="admin-list">
          {rows.map((r) => (
            <li key={r.id} className="admin-row">
              <div className="admin-row-main">
                <span className="admin-email">{r.email}</span>
                <span className={"status-badge status-" + r.status}>{r.status}</span>
                {r.flagged_reason !== null && (
                  <span className="status-badge status-flagged" title={r.flagged_reason}>
                    ⚠ {r.flagged_reason.replace(/_/g, " ")}
                  </span>
                )}
              </div>
              {codes[r.id] !== undefined && (
                <div className="admin-code">
                  <code>{codes[r.id]}</code>
                  <button type="button" className="btn small-btn" onClick={() => void copyCode(r.id, codes[r.id])}>
                    {copiedId === r.id ? "Copied!" : "Copy code"}
                  </button>
                </div>
              )}
              <div className="admin-actions">
                {(r.status === "pending" || r.status === "rejected") && (
                  <button type="button" className="btn small-btn primary" onClick={() => void approve(r.id)} disabled={busyId !== null}>
                    Approve
                  </button>
                )}
                {r.status === "approved" && codes[r.id] === undefined && (
                  <button type="button" className="btn small-btn" onClick={() => void approve(r.id)} disabled={busyId !== null}>
                    New code
                  </button>
                )}
                {(r.status === "pending" || r.status === "approved") && (
                  <button type="button" className="btn small-btn" onClick={() => void reject(r.id)} disabled={busyId !== null}>
                    Reject
                  </button>
                )}
                <button
                  type="button"
                  className="btn small-btn admin-remove"
                  onClick={() => void remove(r.id)}
                  disabled={busyId !== null}
                  aria-label={"Remove request from " + r.email}
                  title="Remove"
                >
                  ×
                </button>
              </div>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

function AccountModal({
  user,
  coachLinks,
  onRespondCoach,
  onClose,
  onUserUpdated,
  onLoggedOut,
  embedded = false,
}: {
  user: User;
  coachLinks: CoachLink[];
  onRespondCoach: (linkId: number, action: "accept" | "decline" | "end") => Promise<void>;
  onClose: () => void;
  onUserUpdated: (user: User) => void;
  onLoggedOut: () => void;
  embedded?: boolean;
}) {
  const pendingCoachLinks = coachLinks.filter((l) => l.status === "pending");
  const activeCoachLinks = coachLinks.filter((l) => l.status === "active");
  const declinedCoachLinks = coachLinks.filter((l) => l.status === "declined");
  const [name, setName] = useState(user.name);
  const [phone, setPhone] = useState(user.phone ?? "");
  const [accountTimezone, setAccountTimezone] = useState(user.timezone || browserTimezone());
  const [profileBusy, setProfileBusy] = useState(false);
  const [profileMsg, setProfileMsg] = useState<string | null>(null);
  const [profileError, setProfileError] = useState<string | null>(null);

  const [details, setDetails] = useState({
    date_of_birth: "",
    address: "",
    emergency_contact_name: "",
    emergency_contact_phone: "",
    tags: "",
  });
  const [detailsLoaded, setDetailsLoaded] = useState(false);
  const [detailsBusy, setDetailsBusy] = useState(false);
  const [detailsMsg, setDetailsMsg] = useState<string | null>(null);
  const [detailsError, setDetailsError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    getMyProfile()
      .then((p) => {
        if (cancelled) return;
        setDetails({
          date_of_birth: p.date_of_birth ?? "",
          address: p.address ?? "",
          emergency_contact_name: p.emergency_contact_name ?? "",
          emergency_contact_phone: p.emergency_contact_phone ?? "",
          tags: p.tags ?? "",
        });
        setDetailsLoaded(true);
      })
      .catch(() => {
        if (!cancelled) setDetailsLoaded(true);
      });
    return () => {
      cancelled = true;
    };
  }, [user.id]);

  async function saveDetails(e: FormEvent) {
    e.preventDefault();
    setDetailsMsg(null);
    setDetailsError(null);
    setDetailsBusy(true);
    try {
      const updated = await updateMyProfile(details);
      setDetails({
        date_of_birth: updated.date_of_birth ?? "",
        address: updated.address ?? "",
        emergency_contact_name: updated.emergency_contact_name ?? "",
        emergency_contact_phone: updated.emergency_contact_phone ?? "",
        tags: updated.tags ?? "",
      });
      setDetailsMsg("Personal details saved.");
    } catch (err) {
      setDetailsError(errorMessage(err));
    } finally {
      setDetailsBusy(false);
    }
  }

  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [pwBusy, setPwBusy] = useState(false);
  const [pwMsg, setPwMsg] = useState<string | null>(null);
  const [pwError, setPwError] = useState<string | null>(null);

  const [importFile, setImportFile] = useState<File | null>(null);
  const [importBusy, setImportBusy] = useState(false);
  const [importStatus, setImportStatus] = useState<string | null>(null);
  const [importProgress, setImportProgress] = useState<{ done: number; total: number } | null>(null);
  const [importMsg, setImportMsg] = useState<string | null>(null);
  const [importError, setImportError] = useState<string | null>(null);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  async function saveProfile(e: FormEvent) {
    e.preventDefault();
    setProfileMsg(null);
    setProfileError(null);
    if (name.trim() === "") {
      setProfileError("Name cannot be empty.");
      return;
    }
    setProfileBusy(true);
    try {
      const updated = await updateMe({
        name: name.trim(),
        phone: phone.trim(),
        timezone: accountTimezone,
      });
      onUserUpdated(updated);
      setProfileMsg("Profile saved.");
    } catch (err) {
      setProfileError(errorMessage(err));
    } finally {
      setProfileBusy(false);
    }
  }

  async function changePassword(e: FormEvent) {
    e.preventDefault();
    setPwMsg(null);
    setPwError(null);
    if (newPassword.length < 8) {
      setPwError("New password must be at least 8 characters.");
      return;
    }
    setPwBusy(true);
    try {
      const updated = await updateMe({ current_password: currentPassword, new_password: newPassword });
      onUserUpdated(updated);
      setCurrentPassword("");
      setNewPassword("");
      setPwMsg("Password updated.");
    } catch (err) {
      setPwError(errorMessage(err));
    } finally {
      setPwBusy(false);
    }
  }

  async function handleLogout() {
    try {
      await logout();
    } catch {
      // Even if the request fails, drop local state and return to sign in.
    }
    onLoggedOut();
  }

  async function handleImportCsv(e: FormEvent) {
    e.preventDefault();
    if (!importFile || importBusy) return;
    setImportBusy(true);
    setImportError(null);
    setImportMsg(null);
    setImportProgress(null);
    setImportStatus("Reading and parsing CSV…");

    try {
      const text = await importFile.text();
      const parsed = await parseTrainHeroicCsv(text);
      const total = parsed.sessions.length;
      if (total === 0) {
        setImportError("No valid workout sessions found in that CSV.");
        return;
      }

      const BATCH_SIZE = 20;
      let done = 0;
      let totalImported = 0;
      let totalSkipped = 0;
      let totalSets = 0;

      setImportProgress({ done: 0, total });
      setImportStatus(`Importing workouts (0 / ${total})…`);

      for (let i = 0; i < total; i += BATCH_SIZE) {
        const batch = parsed.sessions.slice(i, i + BATCH_SIZE);
        const res = await importTrainHeroicBatch(batch);
        done = Math.min(total, i + batch.length);
        totalImported += res.imported_sessions;
        totalSkipped += res.skipped_sessions;
        totalSets += res.imported_sets;
        setImportProgress({ done, total });
        setImportStatus(`Importing workouts (${done} / ${total})…`);
      }

      const parts = [`Imported ${totalImported} workout${totalImported === 1 ? "" : "s"} (${totalSets} sets)`];
      if (totalSkipped > 0) {
        parts.push(`skipped ${totalSkipped} already imported`);
      }
      setImportMsg(parts.join(", ") + ".");
      setImportFile(null);
    } catch (err) {
      setImportError(errorMessage(err));
    } finally {
      setImportBusy(false);
      setImportStatus(null);
    }
  }

  const content = (
      <div className={embedded ? "card account-modal account-page" : "card account-modal"} role={embedded ? undefined : "dialog"} aria-modal={embedded ? undefined : true} aria-label="Account">
        {!embedded && (
          <div className="account-top">
            <h2>Account</h2>
            <button type="button" className="btn link" onClick={onClose} aria-label="Close account">
              ✕
            </button>
          </div>
        )}
        <p className="muted small account-meta">
          {user.email}
        </p>

        <form className="account-section" onSubmit={saveProfile}>
          <h3>Profile</h3>
          <label className="auth-field">
            <span>Name</span>
            <input value={name} onChange={(e) => setName(e.target.value)} autoComplete="name" />
          </label>
          <label className="auth-field">
            <span>Phone</span>
            <input type="tel" value={phone} onChange={(e) => setPhone(e.target.value)} autoComplete="tel" />
          </label>
          <label className="auth-field">
            <span>Timezone</span>
            <select
              value={accountTimezone}
              onChange={(e) => setAccountTimezone(e.target.value)}
              aria-label="Timezone"
            >
              {!TIMEZONE_OPTIONS.includes(accountTimezone) && (
                <option value={accountTimezone}>{accountTimezone}</option>
              )}
              {TIMEZONE_OPTIONS.map((tz) => (
                <option key={tz} value={tz}>
                  {tz}
                </option>
              ))}
            </select>
          </label>
          {profileError !== null && <p className="auth-error">{profileError}</p>}
          {profileMsg !== null && <p className="auth-ok">{profileMsg}</p>}
          <button type="submit" className="btn primary" disabled={profileBusy}>
            {profileBusy ? "Saving…" : "Save Profile"}
          </button>
        </form>

        <form className="account-section" onSubmit={saveDetails}>
          <h3>Personal details</h3>
          <p className="muted small">Shown on your profile and shared with your coach if you have one.</p>
          {detailsLoaded && (
            <>
              <label className="auth-field">
                <span>Date of birth</span>
                <input
                  type="date"
                  value={details.date_of_birth}
                  onChange={(e) => setDetails({ ...details, date_of_birth: e.target.value })}
                />
              </label>
              <label className="auth-field">
                <span>Address</span>
                <input
                  value={details.address}
                  onChange={(e) => setDetails({ ...details, address: e.target.value })}
                />
              </label>
              <label className="auth-field">
                <span>Emergency contact name</span>
                <input
                  value={details.emergency_contact_name}
                  onChange={(e) => setDetails({ ...details, emergency_contact_name: e.target.value })}
                />
              </label>
              <label className="auth-field">
                <span>Emergency contact phone</span>
                <input
                  type="tel"
                  value={details.emergency_contact_phone}
                  onChange={(e) => setDetails({ ...details, emergency_contact_phone: e.target.value })}
                />
              </label>
              <label className="auth-field">
                <span>Tags (comma-separated)</span>
                <input
                  placeholder="e.g. strength, morning, beginner"
                  value={details.tags}
                  onChange={(e) => setDetails({ ...details, tags: e.target.value })}
                />
              </label>
              {detailsError !== null && <p className="auth-error">{detailsError}</p>}
              {detailsMsg !== null && <p className="auth-ok">{detailsMsg}</p>}
              <button type="submit" className="btn primary" disabled={detailsBusy}>
                {detailsBusy ? "Saving…" : "Save Personal Details"}
              </button>
            </>
          )}
        </form>

        <div className="account-section">
          <h3>Coaches</h3>
          {pendingCoachLinks.length === 0 && activeCoachLinks.length === 0 && declinedCoachLinks.length === 0 && (
            <p className="muted small">You are not being coached by anyone.</p>
          )}
          <ul className="coach-link-list">
            {pendingCoachLinks.map((l) => (
              <li key={l.relationship_id}>
                <span>
                  <strong>{l.name}</strong> wants to coach you.
                </span>
                <span className="coach-link-actions">
                  <button type="button" className="btn small primary" onClick={() => void onRespondCoach(l.relationship_id, "accept")}>
                    Accept
                  </button>
                  <button type="button" className="btn small" onClick={() => void onRespondCoach(l.relationship_id, "decline")}>
                    Decline
                  </button>
                </span>
              </li>
            ))}
            {declinedCoachLinks.map((l) => (
              <li key={l.relationship_id}>
                <span>
                  <strong>{l.name}</strong> <span className="muted small">invite declined</span>
                </span>
                <span className="coach-link-actions">
                  <button
                    type="button"
                    className="btn small primary"
                    onClick={() => void onRespondCoach(l.relationship_id, "accept")}
                  >
                    Accept again
                  </button>
                </span>
              </li>
            ))}
            {activeCoachLinks.map((l) => (
              <li key={l.relationship_id}>
                <span>
                  <strong>{l.name}</strong> <span className="muted small">is coaching you</span>
                </span>
                <span className="coach-link-actions">
                  <button
                    type="button"
                    className="btn small danger-outline"
                    onClick={() => {
                      if (window.confirm("Leave " + l.name + " as your coach?")) {
                        void onRespondCoach(l.relationship_id, "end");
                      }
                    }}
                  >
                    Leave
                  </button>
                </span>
              </li>
            ))}
          </ul>
        </div>

        <form className="account-section" onSubmit={handleImportCsv}>
          <h3>Import Training Data</h3>
          <p className="muted small">
            Upload your TrainHeroic <code>training_data.csv</code> export to import workouts into your account.
          </p>
          <div className="import-file-row">
            <input
              type="file"
              accept=".csv,text/csv"
              disabled={importBusy}
              onChange={(e) => {
                setImportFile(e.target.files?.[0] ?? null);
                setImportError(null);
                setImportMsg(null);
                setImportProgress(null);
              }}
            />
          </div>
          {importProgress !== null && (
            <div className="import-progress-wrap" aria-live="polite">
              <div className="import-progress-head">
                <span className="muted small">{importStatus ?? "Importing…"}</span>
                <span className="muted small">
                  {Math.round((importProgress.done / Math.max(1, importProgress.total)) * 100)}%
                </span>
              </div>
              <div
                className="import-progress-track"
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={importProgress.total}
                aria-valuenow={importProgress.done}
              >
                <div
                  className="import-progress-fill"
                  style={{
                    width: `${Math.round((importProgress.done / Math.max(1, importProgress.total)) * 100)}%`,
                  }}
                />
              </div>
            </div>
          )}
          {importBusy && importProgress === null && importStatus && (
            <p className="muted small">{importStatus}</p>
          )}
          {importError !== null && <p className="auth-error">{importError}</p>}
          {importMsg !== null && <p className="auth-ok">{importMsg}</p>}
          <button type="submit" className="btn" disabled={importBusy || !importFile}>
            {importBusy ? "Importing…" : "Import TrainHeroic CSV"}
          </button>
        </form>

        <details className="account-section">
          <summary>Change Password</summary>
          <form className="account-password" onSubmit={changePassword}>
            <label className="auth-field">
              <span>Current password</span>
              <input
                type="password"
                value={currentPassword}
                onChange={(e) => setCurrentPassword(e.target.value)}
                autoComplete="current-password"
                required
              />
            </label>
            <label className="auth-field">
              <span>New password</span>
              <input
                type="password"
                value={newPassword}
                onChange={(e) => setNewPassword(e.target.value)}
                autoComplete="new-password"
                required
              />
              <span className="muted small">At least 8 characters</span>
            </label>
            {pwError !== null && <p className="auth-error">{pwError}</p>}
            {pwMsg !== null && <p className="auth-ok">{pwMsg}</p>}
            <button type="submit" className="btn" disabled={pwBusy}>
              {pwBusy ? "Updating…" : "Update Password"}
            </button>
          </form>
        </details>

        <button type="button" className="btn danger account-logout" onClick={() => void handleLogout()}>
          Log out
        </button>
      </div>
  );
  if (embedded) {
    return (
      <section className="screen settings-screen profile-screen">
        <div className="trainer-client-head">
          <h2 className="screen-title">Profile</h2>
        </div>
        <div className="profile-page">{content}</div>
      </section>
    );
  }
  return (
    <div className="wizard-overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      {content}
    </div>
  );
}

type Screen =
  | "dashboard"
  | "reviews"
  | "review"
  | "invites"
  | "today"
  | "sessions"
  | "templates"
  | "plan"
  | "progress"
  | "history"
  | "exercises"
  | "clients"
  | "client"
  | "programs"
  | "intake"
  | "schedule"
  | "business"
  | "billing"
  | "settings"
  | "profile"
  | "invoice";

type ReviewBack = "reviews" | "clients" | "client";
type ClientTab = "overview" | "training" | "goals" | "growth" | "notes" | "reports" | "billing";

interface RouteState {
  screen: Screen;
  selectedClientId: number | null;
  selectedInvoiceId: number | null;
  reviewSessionId: number | null;
  reviewBackScreen: ReviewBack;
}

function defaultRoute(isCoach: boolean): RouteState {
  return {
    screen: isCoach ? "dashboard" : "today",
    selectedClientId: null,
    selectedInvoiceId: null,
    reviewSessionId: null,
    reviewBackScreen: "reviews",
  };
}

function parseHashRoute(hash: string, isCoach: boolean): RouteState | null {
  const raw = hash.replace(/^#\/?/, "").split("?")[0];
  const parts = raw.split("/").filter(Boolean);
  if (parts.length === 0) return null;
  const base: RouteState = {
    screen: isCoach ? "dashboard" : "today",
    selectedClientId: null,
    selectedInvoiceId: null,
    reviewSessionId: null,
    reviewBackScreen: "reviews",
  };
  switch (parts[0]) {
    case "today":
      return { ...base, screen: isCoach ? "dashboard" : "today" };
    case "dashboard":
      return isCoach ? { ...base, screen: "dashboard" } : null;
    case "intake":
      return { ...base, screen: "intake" };
    case "plan":
      return { ...base, screen: "plan" };
    case "progress":
      return { ...base, screen: "progress" };
    case "invites":
      return isCoach ? { ...base, screen: "invites" } : null;
    case "reviews": {
      if (!isCoach) return null;
      if (parts.length >= 2) {
        const id = Number(parts[1]);
        if (Number.isFinite(id) && id > 0) {
          return { ...base, screen: "review", reviewSessionId: id, reviewBackScreen: "reviews" };
        }
      }
      return { ...base, screen: "reviews" };
    }
    case "clients": {
      if (!isCoach) return null;
      if (parts.length >= 4 && parts[2] === "review") {
        const clientId = Number(parts[1]);
        const sessionId = Number(parts[3]);
        if (Number.isFinite(clientId) && clientId > 0 && Number.isFinite(sessionId) && sessionId > 0) {
          return {
            ...base,
            screen: "review",
            selectedClientId: clientId,
            reviewSessionId: sessionId,
            reviewBackScreen: "client",
          };
        }
      }
      if (parts.length >= 2) {
        const clientId = Number(parts[1]);
        if (Number.isFinite(clientId) && clientId > 0) {
          return { ...base, screen: "client", selectedClientId: clientId };
        }
      }
      return { ...base, screen: "clients" };
    }
    case "calendar":
      return isCoach ? { ...base, screen: "schedule" } : null;
    case "programs":
      return isCoach ? { ...base, screen: "programs" } : null;
    case "business":
      return isCoach ? { ...base, screen: "business" } : null;
    case "billing":
      return !isCoach ? { ...base, screen: "billing" } : null;
    case "invoice": {
      if (parts.length < 2) return null;
      const id = Number(parts[1]);
      if (!Number.isFinite(id) || id <= 0) return null;
      return { ...base, screen: "invoice", selectedInvoiceId: id };
    }
    case "settings":
      return { ...base, screen: "settings" };
    case "profile":
      return { ...base, screen: "profile" };
    case "sessions":
      return !isCoach ? { ...base, screen: "sessions" } : null;
    case "templates":
      return !isCoach ? { ...base, screen: "templates" } : null;
    case "history":
      return !isCoach ? { ...base, screen: "progress" } : null;
    case "exercises":
      return { ...base, screen: "exercises" };
    default:
      return null;
  }
}

function buildHashRoute(route: RouteState, isCoach: boolean): string {
  switch (route.screen) {
    case "client":
      return route.selectedClientId != null ? `#/clients/${route.selectedClientId}` : "#/clients";
    case "review":
      if (route.reviewBackScreen === "client" && route.selectedClientId != null) {
        return `#/clients/${route.selectedClientId}/review/${route.reviewSessionId ?? ""}`;
      }
      return route.reviewSessionId != null ? `#/reviews/${route.reviewSessionId}` : "#/reviews";
    case "dashboard":
      return isCoach ? "#/dashboard" : "#/today";
    case "today":
      return "#/today";
    case "clients":
      return "#/clients";
    case "invites":
      return "#/invites";
    case "reviews":
      return "#/reviews";
    case "schedule":
      return "#/calendar";
    case "programs":
      return "#/programs";
    case "business":
      return "#/business";
    case "billing":
      return "#/billing";
    case "settings":
      return "#/settings";
    case "profile":
      return "#/profile";
    case "invoice":
      return route.selectedInvoiceId != null ? `#/invoice/${route.selectedInvoiceId}` : "#/billing";
    case "sessions":
      return "#/sessions";
    case "templates":
      return "#/templates";
    case "history":
      return "#/progress";
    case "exercises":
      return "#/exercises";
    case "intake":
      return "#/intake";
    case "plan":
      return "#/plan";
    case "progress":
      return "#/progress";
    default:
      return isCoach ? "#/dashboard" : "#/today";
  }
}

function getInitialRoute(isCoach: boolean, userId: number): RouteState {
  const fromHash = parseHashRoute(window.location.hash, isCoach);
  if (fromHash) return fromHash;
  try {
    const saved = localStorage.getItem(`gymnote:route:v1:${userId}`);
    if (saved) {
      const parsed = parseHashRoute(saved, isCoach);
      if (parsed) return parsed;
    }
  } catch {
    // ignore storage errors
  }
  return defaultRoute(isCoach);
}

function useDraftState<T>(key: string, initial: T) {
  const load = (k: string): T => {
    try {
      const raw = localStorage.getItem(k);
      if (raw !== null) return JSON.parse(raw) as T;
    } catch {
      // ignore storage errors
    }
    return initial;
  };
  const [state, setState] = useState<T>(() => load(key));
  const keyRef = useRef(key);
  useEffect(() => {
    if (keyRef.current !== key) {
      keyRef.current = key;
      setState(load(key));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  useEffect(() => {
    try {
      localStorage.setItem(key, JSON.stringify(state));
    } catch {
      // ignore storage errors
    }
  }, [key, state]);
  return [state, setState] as const;
}

function tagStyle(tag: string): React.CSSProperties {
  let hash = 0;
  for (let i = 0; i < tag.length; i++) hash = (hash * 31 + tag.charCodeAt(i)) | 0;
  const hue = Math.abs(hash) % 360;
  return {
    background: `hsl(${hue} 85% 94%)`,
    color: `hsl(${hue} 55% 28%)`,
    borderColor: `hsl(${hue} 70% 80%)`,
  };
}

function sessionStatusBadge(s: SessionSummary) {
  if (!s.finished_at) return <span className="badge muted-badge">In progress</span>;
  if (s.session_date > todayIso()) return <span className="badge muted-badge">Upcoming</span>;
  if (s.reviewed_at) return <span className="badge reviewed-badge">Reviewed</span>;
  return <span className="badge unreviewed">Needs review</span>;
}

function readClientTab(clientId: number): ClientTab {
  try {
    const v = localStorage.getItem(`gymnote:client-tab:v1:${clientId}`);
    if (
      v === "overview" ||
      v === "training" ||
      v === "growth" ||
      v === "notes" ||
      v === "reports" ||
      v === "billing"
    ) {
      return v;
    }
  } catch {
    // ignore storage errors
  }
  return "overview";
}

function usePersistedString(key: string, initial: string) {
  const [value, setValueState] = useState<string>(() => {
    try {
      const saved = localStorage.getItem(key);
      if (saved !== null) return saved;
    } catch {
      // ignore storage errors
    }
    return initial;
  });
  const setValue = (next: string) => {
    setValueState(next);
    try {
      if (next) localStorage.setItem(key, next);
      else localStorage.removeItem(key);
    } catch {
      // ignore storage errors
    }
  };
  return [value, setValue] as const;
}

function usePersistedTab<T extends string>(key: string, initial: T, valid: readonly T[]) {
  const [tab, setTabState] = useState<T>(() => {
    try {
      const saved = localStorage.getItem(key);
      if (saved !== null && (valid as readonly string[]).includes(saved)) return saved as T;
    } catch {
      // ignore storage errors
    }
    return initial;
  });
  const setTab = (next: T) => {
    setTabState(next);
    try {
      localStorage.setItem(key, next);
    } catch {
      // ignore storage errors
    }
  };
  return [tab, setTab] as const;
}

function NavIcon({ name }: { name: Screen }) {
  const common = {
    width: 18,
    height: 18,
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.9,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
    "aria-hidden": true,
  };
  switch (name) {
    case "dashboard":
      return (
        <svg {...common}>
          <rect x="3" y="3" width="7" height="7" rx="1.5" />
          <rect x="14" y="3" width="7" height="7" rx="1.5" />
          <rect x="3" y="14" width="7" height="7" rx="1.5" />
          <rect x="14" y="14" width="7" height="7" rx="1.5" />
        </svg>
      );
    case "clients":
    case "client":
      return (
        <svg {...common}>
          <circle cx="9" cy="8" r="3.2" />
          <path d="M2.5 20c.9-3.4 3.5-5.2 6.5-5.2s5.6 1.8 6.5 5.2" />
          <path d="M16 8.2a2.7 2.7 0 110 5.4M18 14.8c1.9.6 3.1 2.2 3.6 4.4" />
        </svg>
      );
    case "invites":
      return (
        <svg {...common}>
          <path d="M4 6h16v12H4z" rx="2" />
          <path d="M4 7l8 6 8-6" />
        </svg>
      );
    case "reviews":
    case "review":
      return (
        <svg {...common}>
          <path d="M12 3l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.4 6.8 19.1l1-5.8L3.5 9.2l5.9-.9L12 3z" />
        </svg>
      );
    case "schedule":
      return (
        <svg {...common}>
          <rect x="3" y="5" width="18" height="16" rx="2" />
          <path d="M8 3v4M16 3v4M3 10h18" />
        </svg>
      );
    case "programs":
      return (
        <svg {...common}>
          <path d="M4 5h16M4 12h16M4 19h10" />
          <circle cx="19" cy="19" r="2.4" />
        </svg>
      );
    case "intake":
      return (
        <svg {...common}>
          <path d="M7 3h10a2 2 0 012 2v16l-3-2-3 2-3-2-5 2V5a2 2 0 012-2z" />
          <path d="M9 8h6M9 12h6M9 16h3" />
        </svg>
      );
    case "business":
      return (
        <svg {...common}>
          <path d="M4 20V10M10 20V4M16 20v-7M22 20H2" />
        </svg>
      );
    case "exercises":
      return (
        <svg {...common}>
          <path d="M6.5 6.5v11M17.5 6.5v11M3 9v6M21 9v6M6.5 12h11" />
        </svg>
      );
    case "today":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="9" />
          <path d="M12 7v5l3 2" />
        </svg>
      );
    case "plan":
      return (
        <svg {...common}>
          <path d="M5 4h14a1 1 0 011 1v15l-4-2.5L12 20l-4-2.5L4 20V5a1 1 0 011-1z" />
          <path d="M8 8h8M8 12h6" />
        </svg>
      );
    case "sessions":
      return (
        <svg {...common}>
          <path d="M12 21a9 9 0 100-18 9 9 0 000 18z" />
          <path d="M12 8v4l2.5 2.5" />
        </svg>
      );
    case "templates":
      return (
        <svg {...common}>
          <rect x="3" y="4" width="18" height="16" rx="2" />
          <path d="M3 9h18M8 4v16" />
        </svg>
      );
    case "history":
      return (
        <svg {...common}>
          <path d="M3 12a9 9 0 103-6.7L3 8" />
          <path d="M3 3v5h5M12 7v5l3 2" />
        </svg>
      );
    case "progress":
      return (
        <svg {...common}>
          <path d="M4 19V5M4 19h16" />
          <path d="M7 15l4-4 3 2 5-6" />
        </svg>
      );
    case "billing":
      return (
        <svg {...common}>
          <rect x="2.5" y="5" width="19" height="14" rx="2" />
          <path d="M2.5 10h19M6 15h4" />
        </svg>
      );
    default:
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="8" />
        </svg>
      );
  }
}

function WorkoutApp({
  currentUser,
  onUserUpdated,
  onLoggedOut,
}: {
  currentUser: User;
  onUserUpdated: (user: User) => void;
  onLoggedOut: () => void;
}) {
  // All (non-archived) sessions of this user: calendar dots + day tabs.
  const [sessions, setSessions] = useState<SessionSummary[]>(() => loadCachedSessions(currentUser.id));
  const [isOnline, setIsOnline] = useState<boolean>(() => navigator.onLine);
  const [pendingCount, setPendingCount] = useState<number>(() => getOutbox().length);
  const [sessionsLoading, setSessionsLoading] = useState(true);
  const [sessionsError, setSessionsError] = useState<unknown>(null);

  // Weekly template schedule + cached templates so Today and the calendar know the plan.
  const [schedule, setSchedule] = useState<TemplateScheduleEntry[]>([]);
  const [templates, setTemplates] = useState<WorkoutTemplate[]>([]);

  const workspaces = currentUser.workspaces ?? [];
  const activeWorkspaces = workspaces.filter((w) => w.status === "active");
  const pendingWorkspaceInvites = workspaces.filter((w) => w.status === "pending");
  const declinedWorkspaceInvites = workspaces.filter(
    (w) => w.status === "declined" && w.role === "coach",
  );

  function defaultWorkspaceId(list: WorkspaceSummary[], saved?: string | null): number {
    if (saved) {
      const savedId = Number(saved);
      if (list.some((w) => w.id === savedId)) return savedId;
    }
    return list.find((w) => w.kind !== "personal")?.id ?? list[0]?.id ?? 0;
  }

  const [activeWorkspaceId, setActiveWorkspaceId] = useState<number>(() =>
    defaultWorkspaceId(
      activeWorkspaces,
      (() => {
        try {
          return localStorage.getItem("gymnote:workspace:v1:" + currentUser.id);
        } catch {
          return null;
        }
      })(),
    ),
  );
  const activeWorkspace = activeWorkspaces.find((w) => w.id === activeWorkspaceId) ?? activeWorkspaces[0] ?? null;
  const isCoachWorkspace =
    !!activeWorkspace &&
    activeWorkspace.kind !== "personal" &&
    (activeWorkspace.role === "owner" || activeWorkspace.role === "coach");

  const initialRoute = getInitialRoute(isCoachWorkspace, currentUser.id);
  const [screen, setScreen] = useState<Screen>(initialRoute.screen);
  const [selectedClientId, setSelectedClientId] = useState<number | null>(
    initialRoute.selectedClientId,
  );
  const [reviewSessionId, setReviewSessionId] = useState<number | null>(
    initialRoute.reviewSessionId,
  );
  const [selectedInvoiceId, setSelectedInvoiceId] = useState<number | null>(
    initialRoute.selectedInvoiceId,
  );
  const [reviewBackScreen, setReviewBackScreen] = useState<ReviewBack>(
    initialRoute.reviewBackScreen,
  );
  const hashSyncedRef = useRef(false);

  // Keep the URL hash + saved route in sync with navigation, and restore on
  // refresh/back-forward so reloads stay on the same screen/client/session.
  useEffect(() => {
    if (!activeWorkspace) return;
    const hash = buildHashRoute(
      { screen, selectedClientId, selectedInvoiceId, reviewSessionId, reviewBackScreen },
      isCoachWorkspace,
    );
    try {
      localStorage.setItem(`gymnote:route:v1:${currentUser.id}`, hash);
    } catch {
      // ignore storage errors
    }
    if (window.location.hash !== hash) {
      if (hashSyncedRef.current) {
        window.history.pushState(null, "", hash);
      } else {
        window.history.replaceState(null, "", hash);
      }
    }
    hashSyncedRef.current = true;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [screen, selectedClientId, selectedInvoiceId, reviewSessionId, reviewBackScreen, activeWorkspace?.id, isCoachWorkspace]);

  useEffect(() => {
    function applyFromUrl() {
      const route = parseHashRoute(window.location.hash, isCoachWorkspace);
      if (!route) return;
      setScreen(route.screen);
      setSelectedClientId(route.selectedClientId);
      setSelectedInvoiceId(route.selectedInvoiceId);
      setReviewSessionId(route.reviewSessionId);
      setReviewBackScreen(route.reviewBackScreen);
    }
    window.addEventListener("popstate", applyFromUrl);
    window.addEventListener("hashchange", applyFromUrl);
    return () => {
      window.removeEventListener("popstate", applyFromUrl);
      window.removeEventListener("hashchange", applyFromUrl);
    };
  }, [isCoachWorkspace]);
  const [selectedDate, setSelectedDate] = useState<string>(() => {
    try {
      const saved = localStorage.getItem("gymnote:selected-date:v1:" + currentUser.id);
      if (saved && /^\d{4}-\d{2}-\d{2}$/.test(saved)) return saved;
    } catch {
      // ignore storage errors
    }
    return todayIso();
  });
  useEffect(() => {
    try {
      localStorage.setItem("gymnote:selected-date:v1:" + currentUser.id, selectedDate);
    } catch {
      // ignore storage errors
    }
  }, [selectedDate, currentUser.id]);
  const [myAssignments, setMyAssignments] = useState<Assignment[]>([]);
  const [coachLinks, setCoachLinks] = useState<CoachLink[]>([]);
  const [trainerSlots, setTrainerSlots] = useState<TrainerSlot[]>([]);
  const [syncTick, setSyncTick] = useState(0);
  const [startedSessions, setStartedSessions] = useState<Set<number>>(() => {
    try {
      const raw = localStorage.getItem("gymnote:started-sessions:v1:" + currentUser.id);
      const arr = raw ? (JSON.parse(raw) as unknown) : [];
      return new Set(Array.isArray(arr) ? arr.filter((x): x is number => typeof x === "number") : []);
    } catch {
      return new Set();
    }
  });
  const markSessionStarted = useCallback(
    (id: number) => {
      setStartedSessions((prev) => {
        if (prev.has(id)) return prev;
        const next = new Set(prev);
        next.add(id);
        try {
          localStorage.setItem(
            "gymnote:started-sessions:v1:" + currentUser.id,
            JSON.stringify(Array.from(next).slice(-200)),
          );
        } catch {
          // ignore storage errors
        }
        return next;
      });
    },
    [currentUser.id],
  );

  useEffect(() => {
    function onLogged() {
      if (activeIdRef.current !== null) markSessionStarted(activeIdRef.current);
    }
    window.addEventListener("gymnote:set-logged", onLogged);
    window.addEventListener("gymnote:set-completed", onLogged);
    return () => {
      window.removeEventListener("gymnote:set-logged", onLogged);
      window.removeEventListener("gymnote:set-completed", onLogged);
    };
  }, [markSessionStarted]);

  // Which session tab is open on the selected day (null = first one).
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [detail, setDetail] = useState<SessionDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<unknown>(null);

  // Settings (saved to the user's account in the database).
  const [defaultUnit, setDefaultUnit] = useState<WeightUnit>(currentUser.default_weight_unit ?? "lb");
  const [defaultRest, setDefaultRest] = useState<number>(currentUser.default_rest_sec ?? 90);
  const [warnMinutes, setWarnMinutes] = useState<number>(currentUser.warn_minutes ?? 75);
  const [timezone, setTimezone] = useState<string>(currentUser.timezone || browserTimezone());
  const [currency, setCurrency] = useState<string>(currentUser.currency || "USD");
  const [theme, setTheme] = useState<ThemeName>(normalizeTheme(currentUser.theme));

  useEffect(() => {
    setDefaultUnit(currentUser.default_weight_unit ?? "lb");
    setDefaultRest(currentUser.default_rest_sec ?? 90);
    setWarnMinutes(currentUser.warn_minutes ?? 75);
    setTimezone(currentUser.timezone || browserTimezone());
    setCurrency(currentUser.currency || "USD");
    setTheme(normalizeTheme(currentUser.theme));
  }, [currentUser.default_weight_unit, currentUser.default_rest_sec, currentUser.warn_minutes, currentUser.timezone, currentUser.currency, currentUser.theme]);

  // Collapsible sidebar: remembered in this browser; open by default on wide screens,
  // closed by default on narrow (phone) screens.
  const [sidebarOpen, setSidebarOpen] = useState<boolean>(loadSidebarOpen);
  const [narrow, setNarrow] = useState<boolean>(isNarrowScreen);
  const drawerRef = useRef<HTMLElement | null>(null);

  // Pre-session wizard; presetTemplate is set by "Use template".
  const [wizardOpen, setWizardOpen] = useState(false);
  const [presetTemplate, setPresetTemplate] = useState<WorkoutTemplate | null>(null);
  const [presetAssignmentId, setPresetAssignmentId] = useState<number | null>(null);
  const [wizardClientId, setWizardClientId] = useState<number | null>(null);
  const [wizardDate, setWizardDate] = useState<string>(() => todayIso());
  const [wizardClientSessions, setWizardClientSessions] = useState<SessionSummary[]>([]);
  const [clientTrainingRequest, setClientTrainingRequest] = useState<{
    clientId: number;
    date?: string;
    sessionId?: number;
    nonce: number;
  } | null>(null);
  const [timerKick, setTimerKick] = useState(0);

  const [adminOpen, setAdminOpen] = useState(false);

  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const [notifications, setNotifications] = useState<AppNotification[]>([]);
  const [unreadCount, setUnreadCount] = useState(0);
  const [notifOpen, setNotifOpen] = useState(false);
  const notifRef = useRef<HTMLDivElement | null>(null);
  const [pushState, setPushState] = useState<
    "unknown" | "unsupported" | "off" | "on" | "denied" | "busy"
  >("unknown");
  const [pushError, setPushError] = useState<string | null>(null);
  const [goalToast, setGoalToast] = useState<{ title: string; body: string; celebrate: boolean } | null>(
    null,
  );
  const goalToastTimerRef = useRef<number | null>(null);
  const [goalCelebration, setGoalCelebration] = useState<{ title: string; body: string } | null>(null);
  const myGoalsRef = useRef<ClientGoal[]>([]);

  function setSidebar(open: boolean) {
    setSidebarOpen(open);
    saveSidebarOpen(open);
  }

  function toggleSidebar() {
    setSidebar(!sidebarOpen);
  }

  // Track whether the screen is narrow (sidebar overlays) or wide (sidebar pushes content).
  useEffect(() => {
    const mq = window.matchMedia(NARROW_QUERY);
    const onChange = () => setNarrow(mq.matches);
    onChange();
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  // Only on narrow screens, while the sidebar overlays the page, lock background scroll.
  // Escape, nav clicks and page clicks never close the sidebar.
  useEffect(() => {
    if (!sidebarOpen || !narrow) return;
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      document.body.style.overflow = previousOverflow;
    };
  }, [sidebarOpen, narrow]);

  // Keep the closed drawer out of the tab order (inert).
  useEffect(() => {
    const el = drawerRef.current;
    if (!el) return;
    if (sidebarOpen) el.removeAttribute("inert");
    else el.setAttribute("inert", "");
  }, [sidebarOpen]);

  // Close the user menu on outside click or Escape.
  useEffect(() => {
    if (!menuOpen) return;
    function onDown(e: MouseEvent) {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) setMenuOpen(false);
    }
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") setMenuOpen(false);
    }
    document.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [menuOpen]);

  function changeDefaultUnit(unit: WeightUnit) {
    setDefaultUnit(unit);
    void updateMe({ default_weight_unit: unit }).then(onUserUpdated).catch(() => {});
  }

  function changeDefaultRest(seconds: number) {
    setDefaultRest(seconds);
    void updateMe({ default_rest_sec: seconds }).then(onUserUpdated).catch(() => {});
  }

  function changeWarnMinutes(minutes: number) {
    setWarnMinutes(minutes);
    void updateMe({ warn_minutes: minutes }).then(onUserUpdated).catch(() => {});
  }

  function changeTimezone(nextTimezone: string) {
    setTimezone(nextTimezone);
    void updateMe({ timezone: nextTimezone }).then(onUserUpdated).catch(() => {});
  }

  function changeCurrency(nextCurrency: string) {
    setCurrency(nextCurrency);
    void updateMe({ currency: nextCurrency }).then(onUserUpdated).catch(() => {});
  }

  function changeTheme(nextTheme: ThemeName) {
    setTheme(nextTheme);
    document.documentElement.dataset.theme = nextTheme;
    void updateMe({ theme: nextTheme }).then(onUserUpdated).catch(() => {});
  }

  const loadSessions = useCallback(async (silent = false) => {
    if (!silent && sessions.length === 0) {
      setSessionsLoading(true);
    }
    if (!silent) setSessionsError(null);
    try {
      const list = await listSessions({ user_id: currentUser.id });
      const normalized = Array.isArray(list)
        ? list.map((s) => ({ ...s, session_date: safeDate(s.session_date, s.created_at) }))
        : [];
      setSessions(normalized);
      saveCachedSessions(currentUser.id, normalized);
    } catch (err) {
      if (!silent && !isNetworkError(err)) setSessionsError(err);
    } finally {
      if (!silent) setSessionsLoading(false);
    }
  }, [currentUser.id, sessions.length]);

  useEffect(() => {
    void loadSessions();
  }, [loadSessions]);

  const loadScheduleAndTemplates = useCallback(async () => {
    try {
      const [sched, tpls] = await Promise.all([getTemplateSchedule(), listTemplates()]);
      setSchedule(Array.isArray(sched) ? sched : []);
      setTemplates(Array.isArray(tpls) ? tpls : []);
    } catch {
      // Non-blocking: logging still works if schedule fails to load.
    }
  }, []);

  useEffect(() => {
    void loadScheduleAndTemplates();
  }, [loadScheduleAndTemplates]);

  const loadTrainerCalendar = useCallback(async () => {
    if (!isCoachWorkspace) {
      setTrainerSlots([]);
      return;
    }
    try {
      const list = await getTrainerCalendar(currentUser.id);
      setTrainerSlots(Array.isArray(list) ? list : []);
    } catch {
      // Non-blocking: the calendar screen shows its own error on manual retry.
    }
  }, [isCoachWorkspace, currentUser.id]);

  useEffect(() => {
    void loadTrainerCalendar();
  }, [loadTrainerCalendar, activeWorkspaceId]);

  useEffect(() => {
    if (activeWorkspaces.length === 0) return;
    if (!activeWorkspaces.some((w) => w.id === activeWorkspaceId)) {
      setActiveWorkspaceId(defaultWorkspaceId(activeWorkspaces));
    }
  }, [activeWorkspaces, activeWorkspaceId]);

  useEffect(() => {
    listAssignments()
      .then((list) => setMyAssignments(Array.isArray(list) ? list : []))
      .catch(() => {});
    getCoachLinks()
      .then((list) => setCoachLinks(Array.isArray(list) ? list : []))
      .catch(() => {});
  }, [currentUser.id]);

  function selectWorkspace(workspaceId: number, list: WorkspaceSummary[] = activeWorkspaces) {
    setActiveWorkspaceId(workspaceId);
    try {
      localStorage.setItem("gymnote:workspace:v1:" + currentUser.id, String(workspaceId));
    } catch {
      // ignore unavailable storage
    }
    const next = list.find((w) => w.id === workspaceId);
    setScreen(next && next.kind !== "personal" ? "dashboard" : "today");
    setSelectedClientId(null);
    setReviewSessionId(null);
  }

  async function refreshWorkspaces() {
    const updated = await getMe();
    onUserUpdated(updated);
    return updated.workspaces ?? [];
  }

  async function respondCoach(linkId: number, action: "accept" | "decline" | "end") {
    await respondCoachLink(linkId, action);
    setCoachLinks(await getCoachLinks());
    const updatedWorkspaces = await refreshWorkspaces().catch(() => activeWorkspaces);
    if (action === "accept") {
      const accepted = updatedWorkspaces.find((w) => w.member_id === linkId && w.status === "active");
      if (accepted) selectWorkspace(accepted.id, updatedWorkspaces.filter((w) => w.status === "active"));
      await Promise.all([loadSessions(true), loadScheduleAndTemplates()]);
    }
    listAssignments()
      .then((list) => setMyAssignments(Array.isArray(list) ? list : []))
      .catch(() => {});
  }

  const scheduleByDay = useMemo(() => {
    const map = new Map<number, TemplateScheduleEntry>();
    for (const entry of schedule) map.set(entry.day_of_week, entry);
    return map;
  }, [schedule]);

  const sessionsByDate = useMemo(() => {
    const map = new Map<string, SessionSummary[]>();
    for (const s of sessions ?? []) {
      const list = map.get(s.session_date) ?? [];
      list.push(s);
      map.set(s.session_date, list);
    }
    // Oldest first within a day, so tabs read in the order they were logged.
    for (const list of map.values()) list.sort((a, b) => a.id - b.id);
    return map;
  }, [sessions]);

  const daySessions = sessionsByDate.get(selectedDate) ?? [];
  // The open session on the selected day: the chosen tab if it is on that day, else the first.
  const activeId =
    selectedId !== null && daySessions.some((s) => s.id === selectedId)
      ? selectedId
      : daySessions.length > 0
        ? daySessions[0].id
        : null;

  const detailCacheRef = useRef<Map<number, SessionDetail>>(loadCachedDetails(currentUser.id));
  const activeIdRef = useRef<number | null>(activeId);
  activeIdRef.current = activeId;

  const loadDetail = useCallback(async (id: number) => {
    const cached = detailCacheRef.current.get(id);
    if (cached) {
      setDetail(cached);
      setDetailError(null);
      setDetailLoading(false);
    } else {
      setDetailLoading(true);
      setDetailError(null);
    }
    try {
      const fresh = normalizeDetail(await getSession(id));
      detailCacheRef.current.set(id, fresh);
      saveCachedDetail(currentUser.id, fresh);
      if (activeIdRef.current === id) {
        setDetail(fresh);
        setDetailError(null);
      }
    } catch (err) {
      if (!cached && activeIdRef.current === id && !isNetworkError(err)) {
        setDetail(null);
        setDetailError(err);
      }
    } finally {
      if (activeIdRef.current === id) setDetailLoading(false);
    }
  }, [currentUser.id]);

  // Prefetch adjacent days (yesterday & tomorrow) so swiping renders instantly.
  useEffect(() => {
    if (screen !== "today") return;
    for (const delta of [-1, 1]) {
      const neighborDate = shiftIsoDate(selectedDate, delta);
      const neighborSessions = sessionsByDate.get(neighborDate);
      const first = neighborSessions?.[0];
      if (first && !detailCacheRef.current.has(first.id)) {
        void getSession(first.id)
          .then((d) => detailCacheRef.current.set(first.id, normalizeDetail(d)))
          .catch(() => {});
      }
    }
  }, [screen, selectedDate, sessionsByDate]);

  useEffect(() => {
    if (activeId !== null) void loadDetail(activeId);
    else {
      setDetail(null);
      setDetailError(null);
    }
  }, [activeId, loadDetail]);

  const handleSessionNotesSaved = useCallback((sessionId: number, notes: string | null) => {
    setDetail((current) => {
      if (!current || current.id !== sessionId) return current;
      const next = { ...current, notes };
      detailCacheRef.current.set(next.id, next);
      saveCachedDetail(currentUser.id, next);
      return next;
    });
    setSessions((current) => {
      const next = current.map((s) => (s.id === sessionId ? { ...s, notes } : s));
      saveCachedSessions(currentUser.id, next);
      return next;
    });
  }, [currentUser.id]);

  const refreshDetail = useCallback(async () => {
    if (activeId !== null) {
      try {
        const fresh = normalizeDetail(await getSession(activeId));
        detailCacheRef.current.set(activeId, fresh);
        saveCachedDetail(currentUser.id, fresh);
        setDetail(fresh);
      } catch (err) {
        if (!isNetworkError(err)) setDetailError(err);
      }
    }
    void loadSessions(true);
  }, [activeId, currentUser.id, loadSessions]);

  const syncOutbox = useCallback(async () => {
    if (!navigator.onLine) return;
    const before = getOutbox().length;
    if (before === 0) return;
    const { flushed, remaining } = await flushOutbox();
    setPendingCount(remaining);
    if (flushed > 0) {
      await refreshDetail();
    }
  }, [refreshDetail]);

  const silentSync = useCallback(async () => {
    if (document.visibilityState !== "visible" || !navigator.onLine) return;
    const active = document.activeElement as HTMLInputElement | null;
    const tag = active?.tagName;
    if (tag === "TEXTAREA" || tag === "SELECT" || (tag === "INPUT" && active?.type !== "file")) return;
    await syncOutbox();
    await Promise.all([
      loadSessions(true),
      loadTrainerCalendar(),
      listAssignments()
        .then((list) => setMyAssignments(Array.isArray(list) ? list : []))
        .catch(() => {}),
      getCoachLinks()
        .then((list) => setCoachLinks(Array.isArray(list) ? list : []))
        .catch(() => {}),
    ]);
    setSyncTick((t) => t + 1);
    if (activeId !== null && getOutbox().length === 0) {
      try {
        const fresh = normalizeDetail(await getSession(activeId));
        detailCacheRef.current.set(activeId, fresh);
        saveCachedDetail(currentUser.id, fresh);
        setDetail(fresh);
      } catch {
        // Ignore transient background sync errors
      }
    }
  }, [activeId, currentUser.id, loadSessions, loadTrainerCalendar, syncOutbox]);

  useEffect(() => {
    function onOnline() {
      setIsOnline(true);
      void syncOutbox();
    }
    function onOffline() {
      setIsOnline(false);
    }
    function onOutboxChanged() {
      setPendingCount(getOutbox().length);
    }
    window.addEventListener("online", onOnline);
    window.addEventListener("offline", onOffline);
    window.addEventListener("gymnote:outbox-changed", onOutboxChanged);
    return () => {
      window.removeEventListener("online", onOnline);
      window.removeEventListener("offline", onOffline);
      window.removeEventListener("gymnote:outbox-changed", onOutboxChanged);
    };
  }, [syncOutbox]);

  // Auto-refresh on app resume / tab focus and gently every 10s while visible & idle.
  useEffect(() => {
    function onVisible() {
      if (document.visibilityState === "visible") void silentSync();
    }
    function onFocus() {
      void silentSync();
    }
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", onFocus);
    const id = window.setInterval(() => {
      void silentSync();
    }, 10_000);
    return () => {
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", onFocus);
      window.clearInterval(id);
    };
  }, [silentSync]);

  // Pull-to-refresh (swipe down at top of page)
  const pullRef = useRef<{ x: number; y: number; active: boolean } | null>(null);
  const [pullDy, setPullDy] = useState(0);
  const [pullRefreshing, setPullRefreshing] = useState(false);

  // Session timer -> Finish Workout & overtime check-in prompt
  const [stopTimerKick, setStopTimerKick] = useState(0);
  const sessionElapsedRef = useRef(0);
  const [overtimeAsk, setOvertimeAsk] = useState(false);
  const overtimeDismissedForRef = useRef<number | null>(null);
  const [postSurveySession, setPostSurveySession] = useState<SessionDetail | null>(null);
  const [activeBlockId, setActiveBlockId] = useState<number | null>(null);

  useEffect(() => {
    setOvertimeAsk(false);
    setActiveBlockId(null);
  }, [activeId]);

  const replaceSet = useCallback((updated: WorkoutSet) => {
    setDetail((current) => {
      if (!current) return current;
      const next = {
        ...current,
        blocks: (current.blocks ?? []).map((block) => ({
          ...block,
          sets: (block.sets ?? []).map((s) => (s.id === updated.id ? updated : s)),
        })),
      };
      detailCacheRef.current.set(next.id, next);
      saveCachedDetail(currentUser.id, next);
      return next;
    });
  }, [currentUser.id]);

  const replaceBlocksOrder = useCallback((reordered: Block[]) => {
    setDetail((current) => {
      if (!current) return current;
      const next = { ...current, blocks: reordered };
      detailCacheRef.current.set(next.id, next);
      saveCachedDetail(currentUser.id, next);
      return next;
    });
  }, [currentUser.id]);

  const replaceBlock = useCallback((updated: Block) => {
    setDetail((current) => {
      if (!current) return current;
      const safe: Block = {
        ...updated,
        superset_group: updated.superset_group ?? null,
        pr_best: updated.pr_best ?? null,
        sets: (updated.sets ?? []).map((s) => ({ ...s, set_type: (s.set_type ?? "working") as SetType })),
      };
      if (safe.last_time === undefined) {
        safe.last_time = current.blocks?.find((b) => b.id === safe.id)?.last_time ?? null;
      }
      if (safe.pr_best === null) {
        const prevPr = current.blocks?.find((b) => b.id === safe.id)?.pr_best ?? null;
        if (prevPr) safe.pr_best = prevPr;
      }
      const next = {
        ...current,
        blocks: (current.blocks ?? []).map((block) => (block.id === safe.id ? safe : block)),
      };
      detailCacheRef.current.set(next.id, next);
      saveCachedDetail(currentUser.id, next);
      return next;
    });
  }, [currentUser.id]);

  function goToDay(date: string) {
    setSelectedDate(date);
    setSelectedId(null);
    setScreen("today");
  }

  function openSessionOnDay(s: SessionSummary) {
    setSelectedDate(safeDate(s.session_date, s.created_at));
    setSelectedId(s.id);
    setScreen("today");
  }

  function openWizard(template: WorkoutTemplate | null, assignmentId: number | null = null) {
    setWizardClientId(null);
    setPresetTemplate(template);
    setPresetAssignmentId(assignmentId);
    setWizardOpen(true);
  }

  function openWizardForClient(
    clientId: number,
    date: string = todayIso(),
    template: WorkoutTemplate | null = null,
    assignmentId: number | null = null,
  ) {
    setWizardClientId(clientId);
    setWizardDate(date);
    setPresetTemplate(template);
    setPresetAssignmentId(assignmentId);
    setWizardClientSessions([]);
    setWizardOpen(true);
    listSessions({ user_id: clientId })
      .then((list) =>
        setWizardClientSessions(
          Array.isArray(list)
            ? list.map((s) => ({ ...s, session_date: safeDate(s.session_date, s.created_at) }))
            : [],
        ),
      )
      .catch(() => {});
  }

  function openClientTraining(clientId: number, date?: string, sessionId?: number) {
    setClientTrainingRequest({ clientId, date, sessionId, nonce: Date.now() });
    setSelectedClientId(clientId);
    setScreen("client");
  }

  async function handleDeleteSession(session: SessionSummary) {
    await deleteSession(session.id);
    let list: SessionSummary[] = [];
    try {
      const fetched = await listSessions({ user_id: currentUser.id });
      list = Array.isArray(fetched)
        ? fetched.map((s) => ({ ...s, session_date: safeDate(s.session_date, s.created_at) }))
        : [];
    } catch {
      list = sessions.filter((s) => s.id !== session.id);
    }
    setSessions(list);
    if (activeId === session.id) setSelectedId(null);
  }

  async function handleSessionMoved(moved: SessionSummary) {
    const safe = { ...moved, session_date: safeDate(moved.session_date, moved.created_at) };
    setSessions((current) => {
      const exists = current.some((s) => s.id === safe.id);
      const next = exists
        ? current.map((s) => (s.id === safe.id ? { ...s, ...safe } : s))
        : [safe, ...current];
      saveCachedSessions(currentUser.id, next);
      return next;
    });
    setSelectedDate(safe.session_date);
    setSelectedId(safe.id);
    setScreen("today");
    void loadSessions(true);
    await loadDetail(safe.id);
  }

  async function handleClientSessionStarted(created: SessionSummary) {
    const clientId = wizardClientId;
    const safe = { ...created, session_date: safeDate(created.session_date, created.created_at) };
    setWizardOpen(false);
    setWizardClientId(null);
    setWizardClientSessions([]);
    setPresetTemplate(null);
    setPresetAssignmentId(null);
    if (clientId != null) {
      setClientTrainingRequest({
        clientId,
        date: safe.session_date,
        sessionId: created.id,
        nonce: Date.now(),
      });
      setSelectedClientId(clientId);
      setScreen("client");
    }
    void loadTrainerCalendar();
  }

  async function handleSessionStarted(created: SessionSummary) {
    const safe = { ...created, session_date: safeDate(created.session_date, created.created_at) };
    markSessionStarted(created.id);
    setSessions((current) => [safe, ...current.filter((x) => x.id !== safe.id)]);
    setSelectedDate(safe.session_date);
    setSelectedId(created.id);
    setScreen("today");
    setDetailLoading(true);
    setDetailError(null);
    try {
      setDetail(normalizeDetail(await getSession(created.id)));
    } catch (err) {
      setDetailError(err);
    } finally {
      setDetailLoading(false);
    }
    setWizardOpen(false);
    setPresetTemplate(null);
    setPresetAssignmentId(null);
    setTimerKick((k) => k + 1);
    listAssignments()
      .then((list) => setMyAssignments(Array.isArray(list) ? list : []))
      .catch(() => {});
  }

  async function handleLogout() {
    setMenuOpen(false);
    try {
      await logout();
    } catch {
      // Even if the request fails, drop local state and return to sign in.
    }
    onLoggedOut();
  }

  // Long-lived session for phones/PWAs: only sign out after 90 days without
  // user interaction. Background sync does not count as activity.
  useEffect(() => {
    let loggedOut = false;
    let last = Date.now();
    let lastPersist = 0;
    try {
      const stored = Number(localStorage.getItem(LAST_ACTIVITY_KEY));
      if (Number.isFinite(stored) && stored > 0) {
        if (Date.now() - stored >= SESSION_IDLE_TIMEOUT_MS) {
          loggedOut = true;
          clearLastActivity();
          void logout()
            .catch(() => {})
            .finally(() => onLoggedOut());
          return;
        }
        last = stored;
      }
    } catch {
      // ignore unavailable storage
    }

    function expire() {
      if (loggedOut) return;
      loggedOut = true;
      clearLastActivity();
      void logout()
        .catch(() => {})
        .finally(() => onLoggedOut());
    }

    function touch() {
      if (loggedOut) return;
      const now = Date.now();
      last = now;
      if (now - lastPersist > 5000) {
        lastPersist = now;
        try {
          localStorage.setItem(LAST_ACTIVITY_KEY, String(now));
        } catch {
          // ignore unavailable storage
        }
      }
    }

    function onVisibility() {
      if (document.visibilityState === "visible" && Date.now() - last >= SESSION_IDLE_TIMEOUT_MS) {
        expire();
      }
    }

    const events: (keyof DocumentEventMap)[] = ["pointerdown", "keydown", "touchstart", "scroll", "wheel"];
    for (const evt of events) {
      document.addEventListener(evt, touch, { capture: true, passive: true } as AddEventListenerOptions);
    }
    document.addEventListener("visibilitychange", onVisibility);
    const interval = window.setInterval(() => {
      if (Date.now() - last >= SESSION_IDLE_TIMEOUT_MS) expire();
    }, 15_000);
    return () => {
      for (const evt of events) {
        document.removeEventListener(evt, touch, { capture: true } as EventListenerOptions);
      }
      document.removeEventListener("visibilitychange", onVisibility);
      window.clearInterval(interval);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const loadNotifications = useCallback(async () => {
    try {
      const res = await listNotifications();
      setNotifications(Array.isArray(res.notifications) ? res.notifications : []);
      setUnreadCount(res.unread_count ?? 0);
    } catch {
      // Non-blocking; notifications refresh on next poll/open.
    }
  }, []);

  useEffect(() => {
    void loadNotifications();
    function onVisible() {
      if (document.visibilityState === "visible") void loadNotifications();
    }
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", onVisible);
    const id = window.setInterval(() => {
      if (document.visibilityState === "visible") void loadNotifications();
    }, 15_000);
    return () => {
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", onVisible);
      window.clearInterval(id);
    };
  }, [loadNotifications, currentUser.id]);

  useEffect(() => {
    if (!notifOpen) return;
    function onDown(e: MouseEvent) {
      if (notifRef.current && !notifRef.current.contains(e.target as Node)) setNotifOpen(false);
    }
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") setNotifOpen(false);
    }
    document.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [notifOpen]);

  useEffect(() => {
    function refreshPushState() {
      if (
        typeof Notification === "undefined" ||
        !("serviceWorker" in navigator) ||
        !("PushManager" in window)
      ) {
        setPushState("unsupported");
        return;
      }
      if (Notification.permission === "denied") {
        setPushState("denied");
        return;
      }
      navigator.serviceWorker
        .getRegistration()
        .then(async (reg) => {
          if (!reg) {
            setPushState("off");
            return;
          }
          const sub = await reg.pushManager.getSubscription();
          setPushState(sub ? "on" : "off");
        })
        .catch(() => setPushState("off"));
    }
    refreshPushState();
  }, []);

  async function enablePush() {
    if (
      typeof Notification === "undefined" ||
      !("serviceWorker" in navigator) ||
      !("PushManager" in window)
    ) {
      setPushState("unsupported");
      return;
    }
    setPushError(null);
    setPushState("busy");
    try {
      const perm = await Notification.requestPermission();
      if (perm !== "granted") {
        setPushState(perm === "denied" ? "denied" : "off");
        return;
      }
      const reg = await navigator.serviceWorker.ready;
      const { public_key } = await getPushPublicKey();
      const existing = await reg.pushManager.getSubscription();
      const sub =
        existing ??
        (await reg.pushManager.subscribe({
          userVisibleOnly: true,
          applicationServerKey: urlBase64ToUint8Array(public_key),
        }));
      const json = sub.toJSON();
      if (!json.endpoint || !json.keys?.p256dh || !json.keys?.auth) {
        throw new Error("Invalid push subscription.");
      }
      await subscribePush({
        endpoint: json.endpoint,
        keys: { p256dh: json.keys.p256dh, auth: json.keys.auth },
      });
      setPushState("on");
    } catch (err) {
      setPushError(errorMessage(err));
      setPushState("off");
    }
  }

  async function disablePush() {
    setPushError(null);
    try {
      const reg = await navigator.serviceWorker.getRegistration();
      const sub = await reg?.pushManager.getSubscription();
      if (sub) {
        await unsubscribePush(sub.endpoint).catch(() => {});
        await sub.unsubscribe().catch(() => {});
      }
      setPushState("off");
    } catch (err) {
      setPushError(errorMessage(err));
    }
  }

  async function markRead(n: AppNotification) {
    if (n.read_at) return;
    setNotifications((list) =>
      list.map((x) => (x.id === n.id ? { ...x, read_at: new Date().toISOString() } : x)),
    );
    setUnreadCount((c) => Math.max(0, c - 1));
    try {
      await markNotificationRead(n.id);
    } catch {
      void loadNotifications();
    }
  }

  async function openNotification(n: AppNotification) {
    void markRead(n);
    setNotifOpen(false);
    if (n.session_id == null) return;
    if (isCoachWorkspace && activeWorkspace) {
      setReviewSessionId(n.session_id);
      setReviewBackScreen("reviews");
      setScreen("review");
      return;
    }
    const existing = sessions.find((s) => s.id === n.session_id);
    if (existing) {
      openSessionOnDay(existing);
      return;
    }
    try {
      const session = await getSession(n.session_id);
      const safe = { ...session, session_date: safeDate(session.session_date, session.created_at) };
      setSelectedDate(safe.session_date);
      setSelectedId(safe.id);
      setScreen("today");
    } catch {
      // Notification target no longer available.
    }
  }

  async function markAllRead() {
    setNotifications((list) =>
      list.map((x) => (x.read_at ? x : { ...x, read_at: new Date().toISOString() })),
    );
    setUnreadCount(0);
    try {
      await markAllNotificationsRead();
    } catch {
      void loadNotifications();
    }
  }

  const loadMyGoals = useCallback(async (): Promise<ClientGoal[]> => {
    try {
      const rows = await listMyGoals();
      return Array.isArray(rows) ? rows : [];
    } catch {
      return [];
    }
  }, []);

  useEffect(() => {
    void loadMyGoals().then((rows) => {
      myGoalsRef.current = rows;
    });
  }, [loadMyGoals, currentUser.id]);

  useEffect(() => {
    async function onSetLogged() {
      const prev = myGoalsRef.current;
      const rows = await loadMyGoals();
      myGoalsRef.current = rows;
      if (!detail) return;
      const blocks = detail.blocks ?? [];
      const matchesSession = (g: ClientGoal) =>
        blocks.some(
          (b) =>
            (g.exercise_id !== null && b.exercise_id === g.exercise_id) ||
            (g.exercise_name &&
              b.exercise_name.toLowerCase() === g.exercise_name.toLowerCase()),
        );
      const prevById = new Map(prev.map((g) => [g.id, g]));
      const matching = rows.filter(matchesSession);
      const newlyCompleted = matching.find(
        (g) => g.status === "completed" && prevById.get(g.id)?.status !== "completed",
      );
      const newlyMilestone = matching.find((g) => {
        const old = prevById.get(g.id);
        return (g.milestones_reached ?? []).some(
          (m) => !(old?.milestones_reached ?? []).includes(m),
        );
      });
      let toast: { title: string; body: string; celebrate: boolean } | null = null;
      if (newlyCompleted) {
        const unit = newlyCompleted.unit ?? "";
        setGoalCelebration({
          title: newlyCompleted.title,
          body: `Goal achieved! Current ${newlyCompleted.current_value ?? "—"} ${unit}`,
        });
        void loadNotifications();
      } else if (newlyMilestone) {
        const newMs = (newlyMilestone.milestones_reached ?? []).filter(
          (m) => !(prevById.get(newlyMilestone.id)?.milestones_reached ?? []).includes(m),
        );
        const unit = newlyMilestone.unit ?? "";
        toast = {
          title: newlyMilestone.title,
          body: `${Math.max(...newMs)}% milestone reached — ${newlyMilestone.current_value ?? "—"} / ${newlyMilestone.target_value ?? "—"} ${unit}`,
          celebrate: true,
        };
      } else {
        const active = matching.find((g) => g.status === "active");
        if (active) {
          const unit = active.unit ?? "";
          toast = {
            title: active.title,
            body: `${active.current_value ?? "—"} / ${active.target_value ?? "—"} ${unit} (${active.progress_percent ?? 0}%)${active.remaining !== null ? ` · ${active.remaining} ${unit} to go` : ""}`,
            celebrate: false,
          };
        }
      }
      if (toast) {
        setGoalToast(toast);
        if (goalToastTimerRef.current) window.clearTimeout(goalToastTimerRef.current);
        goalToastTimerRef.current = window.setTimeout(() => setGoalToast(null), 6000);
      }
    }
    window.addEventListener("gymnote:set-logged", onSetLogged);
    return () => window.removeEventListener("gymnote:set-logged", onSetLogged);
  }, [detail, loadMyGoals]);

  useEffect(() => {
    return () => {
      if (goalToastTimerRef.current) window.clearTimeout(goalToastTimerRef.current);
    };
  }, []);

  const today = todayIso();
  const showTimers =
    screen === "today" &&
    detail !== null &&
    activeId !== null &&
    detail.id === activeId &&
    (startedSessions.has(detail.id) ||
      (detail.blocks ?? []).some((b) => (b.sets ?? []).some((s) => s.completed))) &&
    !detail.finished_at &&
    detail.session_date <= today;

  // Keep the screen awake during an active workout session (Wake Lock API).
  const timersActive =
    screen === "today" &&
    detail !== null &&
    activeId !== null &&
    detail.id === activeId &&
    startedSessions.has(detail.id) &&
    !detail.finished_at &&
    detail.session_date <= todayIso();
  useEffect(() => {
    type WakeLockNav = Navigator & {
      wakeLock?: { request(type: "screen"): Promise<{ release(): Promise<void> }> };
    };
    const nav = navigator as WakeLockNav;
    if (!timersActive || !nav.wakeLock) return;
    let sentinel: { release(): Promise<void> } | null = null;
    let cancelled = false;
    async function acquire() {
      if (cancelled || document.visibilityState !== "visible") return;
      try {
        sentinel?.release().catch(() => {});
        sentinel = await nav.wakeLock!.request("screen");
        if (cancelled) {
          sentinel.release().catch(() => {});
          sentinel = null;
        }
      } catch {
        // Wake lock unavailable/denied; timers still work.
      }
    }
    void acquire();
    const onVis = () => {
      if (document.visibilityState === "visible") void acquire();
    };
    document.addEventListener("visibilitychange", onVis);
    return () => {
      cancelled = true;
      document.removeEventListener("visibilitychange", onVis);
      sentinel?.release().catch(() => {});
    };
  }, [timersActive]);

  
  const navItems: { id: Screen; label: string }[] = isCoachWorkspace
    ? [
        { id: "dashboard", label: "Dashboard" },
        { id: "clients", label: "Clients" },
        { id: "invites", label: "Invites" },
        { id: "reviews", label: "Reviews" },
        { id: "schedule", label: "Calendar" },
        { id: "programs", label: "Programs" },
        { id: "intake", label: "Forms" },
        { id: "business", label: "Business" },
        { id: "exercises", label: "Exercises" },
      ]
    : [
        { id: "today", label: "Today" },
        { id: "plan", label: "Training Plan" },
        { id: "sessions", label: "Sessions" },
        { id: "templates", label: "My Templates" },
        { id: "progress", label: "Progress" },
        { id: "exercises", label: "Exercises" },
        { id: "intake", label: "Forms" },
        { id: "billing", label: "Billing" },
      ];
  const activeProgramName =
    myAssignments.find(
      (a) => a.program_id != null && !a.completed_at && (a.scheduled_date ?? a.start_date ?? "") >= today,
    )?.program_name ?? null;

  return (
    <div
      className={"app" + (sidebarOpen ? " sidebar-open" : "")}
      onTouchStart={(e) => {
        if (window.scrollY > 2 || e.touches.length !== 1) return;
        const tag = (e.target as HTMLElement).tagName;
        if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
        pullRef.current = { x: e.touches[0].clientX, y: e.touches[0].clientY, active: false };
      }}
      onTouchMove={(e) => {
        const p = pullRef.current;
        if (!p || e.touches.length !== 1) return;
        const dy = e.touches[0].clientY - p.y;
        const dx = e.touches[0].clientX - p.x;
        if (!p.active) {
          if (dy > 14 && dy > Math.abs(dx) * 1.4 && window.scrollY <= 2) {
            p.active = true;
          } else if (Math.abs(dx) > 14 || dy < -10) {
            pullRef.current = null;
            return;
          }
        }
        if (p.active && dy > 0) {
          setPullDy(Math.min(72, dy * 0.45));
        }
      }}
      onTouchEnd={() => {
        const p = pullRef.current;
        pullRef.current = null;
        if (p?.active && pullDy >= 48 && !pullRefreshing) {
          setPullRefreshing(true);
          setPullDy(0);
          void silentSync().finally(() => setPullRefreshing(false));
        } else {
          setPullDy(0);
        }
      }}
      onTouchCancel={() => {
        pullRef.current = null;
        setPullDy(0);
      }}
    >
      {(pullDy > 8 || pullRefreshing) && (
        <div
          className="pull-refresh-pill"
          style={!pullRefreshing ? { transform: `translate(-50%, ${Math.min(18, pullDy * 0.3)}px)` } : undefined}
          role="status"
        >
          <span className={"pull-refresh-icon" + (pullRefreshing ? " spin" : "")}>↻</span>
          <span>{pullRefreshing ? "Refreshing…" : pullDy >= 48 ? "Release to refresh" : "Pull to refresh"}</span>
        </div>
      )}
      <a className="skip-link" href="#main-content">Skip to main content</a>
      <header className="topbar">
        <button
          type="button"
          className="btn icon sidebar-toggle"
          onClick={toggleSidebar}
          aria-label={sidebarOpen ? "Hide sidebar" : "Show sidebar"}
          aria-expanded={sidebarOpen}
          aria-controls="app-drawer"
          title={sidebarOpen ? "Hide sidebar" : "Show sidebar"}
        >
          ☰
        </button>
        <div className="topbar-brand">
          <h1>GymNote</h1>
          <span className="topbar-sub">Workout log</span>
        </div>
        <div className="topbar-right">
        <div className={"timers-slot" + (showTimers ? "" : " timers-slot-hidden")}>
          <TimersBar
            timerKick={timerKick}
            stopTimerKick={stopTimerKick}
            defaultRest={defaultRest}
            warnMinutes={warnMinutes}
            sessionActive={showTimers}
            onElapsedChange={(sec) => {
              sessionElapsedRef.current = sec;
            }}
            onOverThreshold={() => {
              if (activeId !== null && detail && !detail.finished_at && overtimeDismissedForRef.current !== detail.id) {
                setOvertimeAsk(true);
              }
            }}
          />
        </div>
        <div className="notif-menu" ref={notifRef}>
          <button
            type="button"
            className="btn icon notif-bell"
            onClick={() => {
              setNotifOpen((o) => !o);
              void loadNotifications();
            }}
            aria-haspopup="menu"
            aria-expanded={notifOpen}
            aria-label={unreadCount > 0 ? `${unreadCount} unread notifications` : "Notifications"}
            title="Notifications"
          >
            🔔
            {unreadCount > 0 && (
              <span className="notif-badge">{unreadCount > 99 ? "99+" : unreadCount}</span>
            )}
          </button>
          {notifOpen && (
            <div className="notif-dropdown card" role="dialog" aria-label="Notifications">
              <div className="notif-head">
                <strong>Notifications</strong>
                {unreadCount > 0 && (
                  <button type="button" className="btn link small" onClick={() => void markAllRead()}>
                    Mark all read
                  </button>
                )}
              </div>
              <div className="notif-push-row">
                {pushState === "unsupported" && (
                  <span className="muted small">Push notifications aren't supported in this browser.</span>
                )}
                {pushState === "denied" && (
                  <span className="muted small">Push notifications are blocked in browser settings.</span>
                )}
                {pushState === "on" && (
                  <>
                    <span className="muted small">Push notifications are on.</span>
                    <button type="button" className="btn small" onClick={() => void disablePush()}>
                      Turn off
                    </button>
                  </>
                )}
                {(pushState === "off" || pushState === "busy") && (
                  <button
                    type="button"
                    className="btn small primary"
                    disabled={pushState === "busy"}
                    onClick={() => void enablePush()}
                  >
                    {pushState === "busy" ? "Enabling…" : "Enable push notifications"}
                  </button>
                )}
                {pushError && <p className="error-text">{pushError}</p>}
              </div>
              {notifications.length === 0 ? (
                <p className="muted small notif-empty">No notifications yet.</p>
              ) : (
                <ul className="notif-list">
                  {notifications.map((n) => (
                    <li key={n.id}>
                      <button
                        type="button"
                        className={"notif-item" + (n.read_at ? "" : " unread")}
                        onClick={() => void openNotification(n)}
                      >
                        <span className="notif-item-title">{n.title}</span>
                        {n.body && <span className="notif-item-body small muted">{n.body}</span>}
                        <span className="notif-item-time muted small">{n.created_at}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
        </div>
        <div className="user-menu" ref={menuRef}>
          <button
            type="button"
            className="user-pill"
            onClick={() => setMenuOpen((o) => !o)}
            aria-haspopup="menu"
            aria-expanded={menuOpen}
            title="Menu"
          >
            {currentUser.name} <span aria-hidden="true">▾</span>
          </button>
          {menuOpen && (
            <div className="user-dropdown" role="menu">
              <button type="button" role="menuitem" onClick={() => { setMenuOpen(false); setScreen("profile"); }}>
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" aria-hidden="true">
                  <circle cx="12" cy="8" r="4" stroke="currentColor" strokeWidth="2" />
                  <path d="M4 20c1.6-4 4.7-6 8-6s6.4 2 8 6" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
                </svg>
                <span>Profile</span>
              </button>
              <button type="button" role="menuitem" onClick={() => { setMenuOpen(false); setScreen("settings"); }}>
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" aria-hidden="true">
                  <circle cx="12" cy="12" r="3" stroke="currentColor" strokeWidth="2" />
                  <path d="M19.4 15a1.7 1.7 0 00.3 1.9l.1.1a2 2 0 11-2.8 2.8l-.1-.1a1.7 1.7 0 00-1.9-.3 1.7 1.7 0 00-1 1.5V21a2 2 0 11-4 0v-.1a1.7 1.7 0 00-1.1-1.5 1.7 1.7 0 00-1.9.3l-.1.1a2 2 0 11-2.8-2.8l.1-.1a1.7 1.7 0 00.3-1.9 1.7 1.7 0 00-1.5-1H3a2 2 0 110-4h.1a1.7 1.7 0 001.5-1.1 1.7 1.7 0 00-.3-1.9l-.1-.1a2 2 0 112.8-2.8l.1.1a1.7 1.7 0 001.9.3H9a1.7 1.7 0 001-1.5V3a2 2 0 114 0v.1a1.7 1.7 0 001 1.5 1.7 1.7 0 001.9-.3l.1-.1a2 2 0 112.8 2.8l-.1.1a1.7 1.7 0 00-.3 1.9V9a1.7 1.7 0 001.5 1H21a2 2 0 110 4h-.1a1.7 1.7 0 00-1.5 1z" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
                </svg>
                <span>Settings</span>
              </button>
              {currentUser.is_admin && (
                <button type="button" role="menuitem" onClick={() => { setMenuOpen(false); setAdminOpen(true); }}>
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" aria-hidden="true">
                    <path d="M12 3l7 3v5c0 4.5-2.9 8.2-7 10-4.1-1.8-7-5.5-7-10V6l7-3z" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" />
                    <path d="M9.5 12l1.8 1.8 3.4-3.6" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
                  </svg>
                  <span>Admin</span>
                </button>
              )}
              <InstallAppButton variant="menu" onTrigger={() => setMenuOpen(false)} />
              <button type="button" role="menuitem" className="menu-logout" onClick={() => void handleLogout()}>
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" aria-hidden="true">
                  <path d="M10 4H5a2 2 0 00-2 2v12a2 2 0 002 2h5M15 8l4 4-4 4M19 12H9" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
                </svg>
                <span>Log out</span>
              </button>
            </div>
          )}
        </div>
        </div>
      </header>

      {(!isOnline || pendingCount > 0) && (
        <div className={"offline-banner" + (!isOnline ? " is-offline" : "")} role="status">
          <span>
            {!isOnline
              ? `Offline — changes saved locally${pendingCount > 0 ? ` (${pendingCount} pending)` : ""}`
              : `Syncing ${pendingCount} local change${pendingCount === 1 ? "" : "s"}…`}
          </span>
        </div>
      )}

      {goalToast && (
        <div className={"goal-toast" + (goalToast.celebrate ? " celebrate" : "")} role="status">
          <div>
            <strong>{goalToast.celebrate ? "🏆 " : "🎯 "}{goalToast.title}</strong>
            <p className="small">{goalToast.body}</p>
          </div>
          <button type="button" className="btn link small" onClick={() => setGoalToast(null)} aria-label="Dismiss goal update">
            ✕
          </button>
        </div>
      )}
      {goalCelebration &&
        createPortal(
          <div
            className="modal-backdrop celebration-backdrop"
            role="presentation"
            onClick={(e) => e.target === e.currentTarget && setGoalCelebration(null)}
          >
            <div className="confetti-layer" aria-hidden="true">
              {Array.from({ length: 28 }).map((_, i) => (
                <span
                  key={i}
                  className={"confetti-piece confetti-" + (i % 5)}
                  style={{
                    left: `${(i * 37) % 100}%`,
                    animationDelay: `${(i % 7) * 0.18}s`,
                    animationDuration: `${2.2 + (i % 5) * 0.35}s`,
                  }}
                />
              ))}
            </div>
            <div
              className="card modal goal-celebration-modal"
              role="dialog"
              aria-modal="true"
              aria-label="Goal achieved"
            >
              <div className="goal-celebration-emoji" aria-hidden="true">🏆</div>
              <h3>Goal achieved!</h3>
              <p className="goal-celebration-title">{goalCelebration.title}</p>
              <p className="muted">{goalCelebration.body}</p>
              <button type="button" className="btn primary" onClick={() => setGoalCelebration(null)}>
                Awesome
              </button>
            </div>
          </div>,
          document.body,
        )}

      <div
        className={"drawer-backdrop" + (sidebarOpen ? " open" : "")}
        onClick={() => {
          if (narrow) setSidebar(false);
        }}
        aria-hidden="true"
      />
      <aside
        ref={drawerRef}
        id="app-drawer"
        className={"drawer" + (sidebarOpen ? " open" : "")}
        aria-label="Navigation"
        aria-hidden={!sidebarOpen}
      >
        <div className="drawer-header">
          <span className="drawer-title">GymNote</span>
          <button
            type="button"
            className="btn icon drawer-close"
            onClick={() => setSidebar(false)}
            aria-label="Hide sidebar"
            title="Hide sidebar"
          >
            ✕
          </button>
        </div>
        <div className="drawer-body">
            {activeWorkspaces.length > 1 && (
              <label className="card workspace-switcher">
                <span className="muted small">Workspace</span>
                <select
                  className="input"
                  value={activeWorkspace?.id ?? ""}
                  onChange={(e) => selectWorkspace(Number(e.target.value))}
                  aria-label="Active workspace"
                >
                  {activeWorkspaces.map((w) => (
                    <option key={w.id} value={w.id}>
                      {w.name} ({w.kind})
                    </option>
                  ))}
                </select>
              </label>
            )}
            <nav className="card side-nav" aria-label="Main">
              {navItems.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className={"side-nav-item" + (screen === item.id ? " active" : "")}
                  aria-current={screen === item.id ? "page" : undefined}
                  onClick={() => {
                    if (item.id === "today") setSelectedDate(today);
                    setScreen(item.id);
                  }}
                >
                  <NavIcon name={item.id} />
                  <span>{item.label}</span>
                </button>
              ))}
            </nav>
        </div>
      </aside>

      <div className="layout">
        <main className="main" id="main-content">
          {(pendingWorkspaceInvites.filter((w) => w.role === "coach").length > 0 ||
            declinedWorkspaceInvites.length > 0) && (
            <div className="card coach-request-card">
              <h3 className="section-title">Workspace invitations</h3>
              <ul className="coach-link-list">
                {pendingWorkspaceInvites
                  .filter((w) => w.role === "coach")
                  .map((w) => (
                    <li key={w.member_id}>
                      <span>
                        <strong>{w.invited_by_name ?? w.name}</strong> invited you to coach in{" "}
                        <strong>{w.name}</strong>.
                      </span>
                      <span className="coach-link-actions">
                        <button
                          type="button"
                          className="btn small primary"
                          onClick={() => void respondCoach(w.member_id, "accept")}
                        >
                          Accept
                        </button>
                        <button
                          type="button"
                          className="btn small"
                          onClick={() => void respondCoach(w.member_id, "decline")}
                        >
                          Decline
                        </button>
                      </span>
                    </li>
                  ))}
                {declinedWorkspaceInvites.map((w) => (
                  <li key={w.member_id}>
                    <span>
                      You declined to coach in <strong>{w.name}</strong>.
                    </span>
                    <span className="coach-link-actions">
                      <button
                        type="button"
                        className="btn small primary"
                        onClick={() => void respondCoach(w.member_id, "accept")}
                      >
                        Accept again
                      </button>
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          )}


          {screen === "today" && (
            <ClientTodayView
              date={selectedDate}
              onDateChange={goToDay}
              currentUser={currentUser}
              defaultUnit={defaultUnit}
              warnMinutes={warnMinutes}
              sessions={sessions}
              sessionsLoading={sessionsLoading}
              sessionsError={sessionsError}
              onRetrySessions={() => void loadSessions()}
              assignments={myAssignments}
              activeProgramName={activeProgramName}
              scheduleByDay={scheduleByDay}
              templates={templates}
              detailCache={detailCacheRef.current}
              detail={detail}
              activeId={activeId}
              detailLoading={detailLoading}
              detailError={detailError}
              onRetryDetail={() => activeId !== null && void loadDetail(activeId)}
              onSelectSession={setSelectedId}
              onOpenWizard={(template, assignmentId) => openWizard(template, assignmentId ?? null)}
              onDeleteSession={handleDeleteSession}
              onFinishWorkout={(d) => {
                setStopTimerKick((k) => k + 1);
                setOvertimeAsk(false);
                setPostSurveySession(d);
              }}
              overtimeAsk={overtimeAsk}
              onDismissOvertime={() => {
                if (detail) overtimeDismissedForRef.current = detail.id;
                setOvertimeAsk(false);
              }}
              onBlockUpdated={replaceBlock}
              onBlocksReordered={replaceBlocksOrder}
              onSetUpdated={replaceSet}
              onRefreshDetail={refreshDetail}
              onSessionNotesSaved={handleSessionNotesSaved}
              onMoved={handleSessionMoved}
              activeBlockId={activeBlockId}
              onActiveBlockChange={setActiveBlockId}
            />
          )}

          {screen === "today" && detail && detail.id === activeId && !detailLoading && detailError === null && (
            <VoiceLogFab
              blocks={detail.blocks ?? []}
              activeBlockId={activeBlockId}
              onSelectBlock={setActiveBlockId}
              onSetUpdated={replaceSet}
              onChanged={refreshDetail}
              futureLocked={detail.session_date > today}
            />
          )}

          {screen === "schedule" && isCoachWorkspace && activeWorkspace && (
            <TrainerCalendarScreen
              trainerId={currentUser.id}
              timezone={timezone}
              workspaceId={activeWorkspace.id}
              selectedDate={selectedDate}
              onSelectDate={setSelectedDate}
              slots={trainerSlots}
              refreshTick={syncTick}
              onChanged={loadTrainerCalendar}
              onStartClientSession={(clientId, date) => openClientTraining(clientId, date ?? todayIso())}
            />
          )}

          {screen === "business" && isCoachWorkspace && activeWorkspace && (
            <TrainerBusinessScreen trainerId={currentUser.id} workspaceId={activeWorkspace.id} currency={currency} onCurrency={changeCurrency} />
          )}

          {screen === "invoice" && selectedInvoiceId !== null && (
            <InvoiceDetailPage
              invoiceId={selectedInvoiceId}
              mode={isCoachWorkspace ? "trainer" : "client"}
              onBack={() => {
                if (window.history.length > 1) window.history.back();
                else setScreen(isCoachWorkspace ? "business" : "billing");
              }}
              onChanged={() => window.dispatchEvent(new Event("gymnote:billing-changed"))}
            />
          )}

          {screen === "profile" && (
            <AccountModal
              user={currentUser}
              coachLinks={coachLinks}
              onRespondCoach={respondCoach}
              onClose={() => setScreen("today")}
              onUserUpdated={onUserUpdated}
              onLoggedOut={onLoggedOut}
              embedded
            />
          )}

          {screen === "settings" && (
            <SettingsScreen
              defaultUnit={defaultUnit}
              defaultRest={defaultRest}
              warnMinutes={warnMinutes}
              activeWorkspace={activeWorkspace}
              canSetBookingPolicy={currentUser.workspaces.some(
                (w) => w.status === "active" && w.kind !== "personal" && (w.role === "owner" || w.role === "coach"),
              )}
              trainerId={currentUser.id}
              timezone={timezone}
              onTimezone={changeTimezone}
              theme={theme}
              onTheme={changeTheme}
              onRefreshWorkspaces={refreshWorkspaces}
              onUnit={changeDefaultUnit}
              onRest={changeDefaultRest}
              onWarn={changeWarnMinutes}
            />
          )}

          {screen === "billing" && <ClientBillingScreen />}

          {screen === "dashboard" && isCoachWorkspace && activeWorkspace && (
            <TrainerDashboardScreen
              workspaceId={activeWorkspace.id}
              currentUser={currentUser}
              refreshTick={syncTick}
              onOpenClients={() => setScreen("clients")}
              onOpenCalendar={(date) => {
                if (date) setSelectedDate(date);
                else setSelectedDate(todayIso());
                setScreen("schedule");
              }}
              onOpenClient={(clientId) => {
                setClientTrainingRequest(null);
                setSelectedClientId(clientId);
                setScreen("client");
              }}
              onStartClientSession={(clientId, date) => openClientTraining(clientId, date ?? todayIso())}
            />
          )}

          {screen === "reviews" && isCoachWorkspace && activeWorkspace && (
            <TrainerReviewsScreen
              workspaceId={activeWorkspace.id}
              onOpenReview={(sessionId) => {
                setReviewSessionId(sessionId);
                setReviewBackScreen("reviews");
                setScreen("review");
              }}
            />
          )}

          {screen === "review" && isCoachWorkspace && activeWorkspace && reviewSessionId !== null && (
            <TrainerReviewScreen
              sessionId={reviewSessionId}
              workspaceId={activeWorkspace.id}
              currentUser={currentUser}
              defaultUnit={defaultUnit}
              warnMinutes={warnMinutes}
              backLabel={reviewBackScreen === "client" ? "← Back to client" : reviewBackScreen === "clients" ? "← Clients" : "← Reviews"}
              onBack={() => setScreen(reviewBackScreen)}
            />
          )}

          {screen === "invites" && isCoachWorkspace && activeWorkspace && (
            <TrainerInvitesScreen workspaceId={activeWorkspace.id} currentUser={currentUser} />
          )}

          {screen === "clients" && isCoachWorkspace && activeWorkspace && (
            <TrainerClientsScreen
              trainerId={currentUser.id}
              workspaceId={activeWorkspace.id}
              onOpenClient={(c) => {
                setClientTrainingRequest(null);
                setSelectedClientId(c.id);
                setScreen("client");
              }}
            />
          )}

          {screen === "client" && isCoachWorkspace && activeWorkspace && selectedClientId !== null && (
            <TrainerClientScreen
              trainerId={currentUser.id}
              workspaceId={activeWorkspace.id}
              clientId={selectedClientId}
              currentUser={currentUser}
              defaultUnit={defaultUnit}
              warnMinutes={warnMinutes}
              trainingRequest={clientTrainingRequest}
              onBack={() => setScreen("clients")}
              onOpenReview={(sessionId) => {
                setReviewSessionId(sessionId);
                setReviewBackScreen("client");
                setScreen("review");
              }}
              onStartSession={(clientId, date, template, assignmentId) =>
                openWizardForClient(clientId, date ?? todayIso(), template ?? null, assignmentId ?? null)
              }
            />
          )}

          {screen === "programs" && isCoachWorkspace && activeWorkspace && (
            <TrainerProgramsScreen workspaceId={activeWorkspace.id} />
          )}

          {screen === "intake" && (
            <IntakeScreen
              isCoach={isCoachWorkspace && activeWorkspace !== null}
              workspaceId={activeWorkspace?.id ?? null}
            />
          )}

          {screen === "sessions" && (
            <ClientSessionsScreen
              currentUser={currentUser}
              refreshTick={syncTick}
              sessions={sessions}
              onOpenSession={openSessionOnDay}
            />
          )}

          {screen === "templates" && (
            <TemplatesScreen
              schedule={schedule}
              onScheduleUpdated={setSchedule}
              onTemplatesLoaded={setTemplates}
              onUse={(t) => openWizard(t)}
            />
          )}

          {screen === "plan" && (
            <ClientTrainingPlanScreen
              onOpenDay={(date) => {
                setSelectedDate(date);
                setScreen("today");
              }}
              onStart={(template, assignmentId) => openWizard(template, assignmentId)}
            />
          )}

          {screen === "progress" && (
            <ClientProgressScreen currentUserId={currentUser.id} unit={defaultUnit} />
          )}

          {screen === "exercises" && (
            <ExercisesScreen currentUserId={currentUser.id} canManage={isCoachWorkspace} />
          )}
        </main>
      </div>

      {wizardOpen && (
        <PreSessionWizard
          date={wizardClientId != null ? wizardDate : selectedDate}
          defaultUnit={defaultUnit}
          userId={wizardClientId ?? currentUser.id}
          sessions={wizardClientId != null ? wizardClientSessions : sessions}
          createdBy={wizardClientId != null ? currentUser.id : undefined}
          workspaceId={wizardClientId != null ? activeWorkspace?.id : undefined}
          presetTemplate={presetTemplate}
          assignmentId={presetAssignmentId}
          onCancel={() => {
            setWizardOpen(false);
            setWizardClientId(null);
            setWizardClientSessions([]);
            setPresetTemplate(null);
            setPresetAssignmentId(null);
          }}
          onStarted={wizardClientId != null ? handleClientSessionStarted : handleSessionStarted}
        />
      )}

      {postSurveySession && (
        <PostWorkoutModal
          session={postSurveySession}
          initialElapsedSec={sessionElapsedRef.current}
          onClose={() => setPostSurveySession(null)}
          onSaved={async () => {
            await refreshDetail();
          }}
        />
      )}

      {adminOpen && currentUser.is_admin && <AdminModal onClose={() => setAdminOpen(false)} />}

    </div>
  );
}

// ---------------------------------------------------------------------------
// Settings (default unit, default rest, long-session warning)
// ---------------------------------------------------------------------------

function assignmentMatchesDate(a: Assignment, date: string): boolean {
  if (a.scheduled_date) return a.scheduled_date === date;
  if (a.day_of_week === null || a.day_of_week === undefined) return false;
  if (weekdayIndex(date) !== a.day_of_week) return false;
  if (a.start_date && date < a.start_date) return false;
  if (a.end_date && date > a.end_date) return false;
  return true;
}

function ItemCommentThread({
  comments,
  onPost,
  placeholder,
  draftKey,
}: {
  comments: ItemComment[];
  onPost: (body: string) => Promise<void>;
  placeholder: string;
  draftKey: string;
}) {
  const [draft, setDraft] = useDraftState<{ open: boolean; text: string }>(draftKey, {
    open: false,
    text: "",
  });
  const open = draft.open;
  const text = draft.text;
  const setOpen = (v: boolean) => setDraft((d) => ({ ...d, open: v }));
  const setText = (v: string) => setDraft((d) => ({ ...d, text: v }));
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!text.trim()) return;
    setSaving(true);
    setError(null);
    try {
      await onPost(text.trim());
      setDraft({ open: false, text: "" });
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="item-comments">
      {comments.map((c) => (
        <div key={c.id} className={"item-comment" + (c.author_role === "trainer" ? " coach" : "")}>
          <strong>{c.author_name}</strong>
          {c.author_role === "trainer" && <span className="badge"> Coach</span>}
          <span className="muted small"> · {c.created_at}</span>
          <p>{c.body}</p>
        </div>
      ))}
      {open ? (
        <form className="item-comment-form" onSubmit={(e) => void submit(e)}>
          <input
            className="input"
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder={placeholder}
            aria-label={placeholder}
            autoFocus
          />
          <button type="submit" className="btn small primary" disabled={saving || !text.trim()}>
            {saving ? "Posting…" : "Post"}
          </button>
          <button type="button" className="btn small" onClick={() => setOpen(false)}>
            Cancel
          </button>
        </form>
      ) : (
        <button type="button" className="btn link small item-comment-toggle" onClick={() => setOpen(true)}>
          {comments.length > 0 ? "Reply / add comment" : "+ Comment"}
        </button>
      )}
      {error && <p className="error-text">{error}</p>}
    </div>
  );
}

function SessionFeedbackPanel({
  sessionId,
  currentUser,
  canReview = false,
}: {
  sessionId: number;
  currentUser: User;
  canReview?: boolean;
}) {
  const [feedback, setFeedback] = useState<SessionFeedback | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [text, setText] = useDraftState<string>(
    `gymnote:draft:session-feedback:v1:${sessionId}`,
    "",
  );
  const [saving, setSaving] = useState(false);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [editText, setEditText] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setFeedback(await getSessionFeedback(sessionId));
      setError(null);
    } catch (err) {
      setError(err);
    }
  }, [sessionId]);

  useEffect(() => {
    setText("");
    void load();
  }, [load]);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!text.trim()) return;
    setSaving(true);
    setError(null);
    try {
      setFeedback(await addSessionComment(sessionId, text.trim()));
      setText("");
    } catch (err) {
      setError(err);
    } finally {
      setSaving(false);
    }
  }

  async function updateReview(body: { reviewed?: boolean; grade?: "excellent" | "good" | "needs_improvement" | ""; feedback_shared?: boolean }) {
    setBusy(true);
    setError(null);
    try {
      setFeedback(await updateSessionReview(sessionId, body));
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function saveEdit(commentId: number) {
    if (!editText.trim()) return;
    try {
      setFeedback(await updateSessionComment(commentId, editText.trim()));
      setEditingId(null);
      setEditText("");
    } catch (err) {
      setError(err);
    }
  }

  async function removeComment(commentId: number) {
    try {
      await deleteSessionComment(commentId);
      setFeedback(await getSessionFeedback(sessionId));
    } catch (err) {
      setError(err);
    }
  }

  const isTrainer = canReview;
  const comments = feedback?.comments ?? [];
  const gradeLabels: Record<string, string> = {
    excellent: "Excellent",
    good: "Good",
    needs_improvement: "Needs Improvement",
  };

  if (!isTrainer && (!feedback || !feedback.feedback_shared)) return null;

  return (
    <div className="card session-feedback-card">
      <div className="session-feedback-head">
        <h3 className="section-title">{isTrainer ? "Trainer notes & overall feedback" : "Coach Feedback"}</h3>
        {isTrainer ? (
          <button
            type="button"
            className={"btn small" + (feedback?.reviewed_at ? " primary" : "")}
            disabled={busy}
            onClick={() => void updateReview({ reviewed: !feedback?.reviewed_at })}
          >
            {feedback?.reviewed_at ? "✓ Reviewed" : "Mark reviewed"}
          </button>
        ) : feedback?.reviewed_at ? (
          <span className="badge">Reviewed by coach</span>
        ) : null}
      </div>
      {isTrainer && (
        <div className="review-controls">
          <div className="grade-picker" role="group" aria-label="Session grade">
            <span className="muted small">Grade:</span>
            {(["excellent", "good", "needs_improvement"] as const).map((g) => (
              <button
                key={g}
                type="button"
                className={"pill" + (feedback?.grade === g ? " active" : "")}
                disabled={busy}
                onClick={() => void updateReview({ grade: feedback?.grade === g ? "" : g })}
              >
                {gradeLabels[g]}
              </button>
            ))}
          </div>
          <label className="review-share-toggle">
            <input
              type="checkbox"
              checked={feedback?.feedback_shared ?? false}
              disabled={busy}
              onChange={(e) => void updateReview({ feedback_shared: e.target.checked })}
            />
            Share overall feedback &amp; grade with client
          </label>
        </div>
      )}
      {!isTrainer && feedback?.grade && (
        <p className="small review-grade-badge">
          Grade: <span className="badge">{gradeLabels[feedback.grade] ?? feedback.grade}</span>
        </p>
      )}
      {comments.length === 0 && <p className="muted small">No feedback yet.</p>}
      {comments.length > 0 && (
        <ul className="feedback-list">
          {comments.map((c) => (
            <li key={c.id} className={"feedback-item" + (c.author_role === "trainer" ? " coach" : "")}>
              <div className="feedback-meta small">
                <strong>{c.author_name}</strong>
                {c.author_role === "trainer" && <span className="badge">Coach</span>}
                <span className="muted">{c.created_at}</span>
                {c.author_id === currentUser.id && editingId !== c.id && (
                  <span className="coach-link-actions">
                    <button
                      type="button"
                      className="btn small"
                      onClick={() => {
                        setEditingId(c.id);
                        setEditText(c.body);
                      }}
                    >
                      Edit
                    </button>
                    <button type="button" className="btn small danger-outline" onClick={() => void removeComment(c.id)}>
                      Delete
                    </button>
                  </span>
                )}
              </div>
              {editingId === c.id ? (
                <div className="feedback-form">
                  <textarea value={editText} onChange={(e) => setEditText(e.target.value)} rows={2} />
                  <button type="button" className="btn small primary" onClick={() => void saveEdit(c.id)}>
                    Save
                  </button>
                  <button type="button" className="btn small" onClick={() => setEditingId(null)}>
                    Cancel
                  </button>
                </div>
              ) : (
                <p>{c.body}</p>
              )}
            </li>
          ))}
        </ul>
      )}
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      <form className="feedback-form" onSubmit={(e) => void submit(e)}>
        <textarea
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder={isTrainer ? "Add your overall notes/feedback for this session…" : "Reply to your coach…"}
          rows={2}
        />
        <button type="submit" className="btn small primary" disabled={saving || !text.trim()}>
          {saving ? "Saving…" : isTrainer ? "Post note" : "Post"}
        </button>
      </form>
    </div>
  );
}

function slotTimeRange(slot: TrainerSlot): string {
  const startDay = slot.starts_at.slice(0, 10);
  const endDay = slot.ends_at.slice(0, 10);
  const start = slot.starts_at.slice(11, 16);
  const end = slot.ends_at.slice(11, 16);
  return startDay === endDay ? `${start}–${end}` : `${start}–${end} (+1 day)`;
}

function buildSlotDateTimes(
  date: string,
  startTime: string,
  durationMin: number,
): { starts_at: string; ends_at: string } {
  const [hh, mm] = startTime.split(":").map(Number);
  const [y, m, d] = date.split("-").map(Number);
  const start = new Date(y, m - 1, d, hh || 0, mm || 0);
  const end = new Date(start.getTime() + durationMin * 60000);
  const fmt = (dt: Date) =>
    `${toIsoDate(dt)}T${pad2(dt.getHours())}:${pad2(dt.getMinutes())}:00`;
  return { starts_at: fmt(start), ends_at: fmt(end) };
}

function TrainerSlotCard({
  slot,
  trainerId,
  clients,
  timezone = "",
  onChanged,
  onStartSession,
}: {
  slot: TrainerSlot;
  trainerId: number;
  clients: RosterClient[];
  timezone?: string;
  onChanged: () => Promise<void>;
  onStartSession?: (clientId: number, date: string) => void;
}) {
  const [clientId, setClientId] = useState<number | "">("");
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  const [spotsInput, setSpotsInput] = useState(String(slot.capacity));
  const [savingSpots, setSavingSpots] = useState(false);

  useEffect(() => {
    setSpotsInput(String(slot.capacity));
  }, [slot.capacity]);

  async function saveSpots(e: FormEvent) {
    e.preventDefault();
    const next = Number(spotsInput);
    if (!Number.isFinite(next) || next < 1 || next > 50) {
      setError(new Error("Spots must be between 1 and 50."));
      return;
    }
    setSavingSpots(true);
    setError(null);
    try {
      await updateTrainerSlotCapacity(trainerId, slot.id, Math.round(next));
      await onChanged();
    } catch (err) {
      setError(err);
    } finally {
      setSavingSpots(false);
    }
  }

  const clientName = (id: number) =>
    clients.find((c) => c.id === id)?.name ?? `Client #${id}`;
  const bookings = slot.bookings ?? [];
  const activeBookings = bookings.filter(
    (b) =>
      b.status === "pending_approval" ||
      b.status === "confirmed" ||
      b.status === "cancel_requested",
  );
  const bookedIds = new Set(activeBookings.map((b) => b.client_id));
  const availableClients = clients.filter((c) => !bookedIds.has(c.id));
  const isFull = slot.status === "open" && slot.confirmed_count >= slot.capacity;
  const nowStamp = nowNaiveInTimezone(timezone);
  const isPast = slot.starts_at.replace("T", " ") <= nowStamp.replace("T", " ");

  async function run(action: () => Promise<unknown>) {
    setBusy(true);
    setError(null);
    try {
      await action();
      await onChanged();
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function bookClient(e: FormEvent) {
    e.preventDefault();
    if (clientId === "") return;
    setBusy(true);
    setError(null);
    try {
      await createSlotBooking(slot.id, { client_id: Number(clientId), booked_by: trainerId });
      setClientId("");
      await onChanged();
    } catch (err) {
      if (err instanceof ApiError && err.status === 409) {
        setError(
          new Error(
            "Could not book: this slot is full, or this client already has a booking at the same time.",
          ),
        );
      } else {
        setError(err);
      }
    } finally {
      setBusy(false);
    }
  }

  async function cancelSlot() {
    if (!window.confirm("Cancel this slot and all active bookings on it?")) return;
    await run(() => cancelTrainerSlot(trainerId, slot.id));
  }

  return (
    <div className="card schedule-slot-card">
      <div className="schedule-slot-head">
        <div>
          <strong>{slotTimeRange(slot)}</strong>{" "}
          <span className="muted small">
            {slot.confirmed_count}/{slot.capacity} confirmed
            {slot.pending_count ? ` · ${slot.pending_count} pending` : ""}
          </span>
          {slot.status !== "open" && <span className="badge muted-badge"> {slot.status}</span>}
        </div>
        {slot.status === "open" && (
          <button
            type="button"
            className="btn small danger-outline"
            disabled={busy}
            onClick={() => void cancelSlot()}
          >
            Cancel slot
          </button>
        )}
      </div>
      {isPast && (
        <p className="cal-past-warning">
          This slot is in the past — you can still add clients for records/billing, but clients
          cannot self-book it.
        </p>
      )}
      {slot.status === "open" && (
        <form className="schedule-book-form" onSubmit={(e) => void saveSpots(e)}>
          <label className="small">
            Spots
            <input
              type="number"
              min={Math.max(1, slot.confirmed_count)}
              max="50"
              className="input tiny"
              value={spotsInput}
              onChange={(e) => setSpotsInput(e.target.value)}
            />
          </label>
          <button
            type="submit"
            className="btn small"
            disabled={savingSpots || Number(spotsInput) === slot.capacity}
          >
            {savingSpots ? "Saving…" : "Update spots"}
          </button>
        </form>
      )}
      {bookings.length === 0 && <p className="muted small">No bookings yet.</p>}
      {bookings.length > 0 && (
        <ul className="schedule-booking-list">
          {bookings.map((b: SlotBooking) => (
            <li key={b.id} className="schedule-booking-row">
              <span>
                <strong>{clientName(b.client_id)}</strong>{" "}
                <span className={"badge" + (b.status === "cancel_requested" ? " at-risk-badge" : b.status === "pending_approval" ? " pending" : "")}>
                  {b.status === "pending_approval"
                    ? b.reschedule_from_starts_at
                      ? "Reschedule request"
                      : "Pending approval"
                    : b.status === "cancel_requested"
                      ? "Late cancellation request"
                      : capitalize(b.status)}
                </span>
                {b.reschedule_from_starts_at && (
                  <span className="muted small">
                    {" "}· from {formatShortDate(b.reschedule_from_starts_at.slice(0, 10))} {b.reschedule_from_starts_at.slice(11, 16)}
                  </span>
                )}
                {b.cancel_reason && <span className="muted small"> · reason: {b.cancel_reason}</span>}
              </span>
              {slot.status === "open" && (
                <span className="coach-link-actions">
                  {b.status === "pending_approval" && (
                    <>
                      <button
                        type="button"
                        className="btn small primary"
                        disabled={busy}
                        onClick={() => void run(() => updateBooking(b.id, "approve", trainerId))}
                      >
                        Approve
                      </button>
                      <button
                        type="button"
                        className="btn small"
                        disabled={busy}
                        onClick={() => void run(() => updateBooking(b.id, "decline", trainerId))}
                      >
                        Decline
                      </button>
                    </>
                  )}
                  {b.status === "cancel_requested" && (
                    <>
                      <button
                        type="button"
                        className="btn small primary"
                        disabled={busy}
                        onClick={() => void run(() => updateBooking(b.id, "approve", trainerId))}
                      >
                        Approve cancellation
                      </button>
                      <button
                        type="button"
                        className="btn small"
                        disabled={busy}
                        onClick={() => void run(() => updateBooking(b.id, "decline", trainerId))}
                      >
                        Keep session
                      </button>
                    </>
                  )}
                  {b.status === "confirmed" && onStartSession && (
                    <button
                      type="button"
                      className="btn small primary"
                      disabled={busy}
                      onClick={() => onStartSession(b.client_id, slot.starts_at.slice(0, 10))}
                    >
                      Open session
                    </button>
                  )}
                  {(b.status === "confirmed" || b.status === "cancel_requested") && (
                    <button
                      type="button"
                      className="btn small danger-outline"
                      disabled={busy}
                      onClick={() => {
                        const reason = window.prompt("Reason for cancellation (optional)") ?? "";
                        const scope =
                          b.recurring_booking_id !== null &&
                          window.confirm("Also cancel all future sessions in this recurring series?")
                            ? "future"
                            : "this";
                        void run(() => updateBooking(b.id, "cancel", trainerId, { reason, scope }));
                      }}
                    >
                      Cancel
                    </button>
                  )}
                </span>
              )}
            </li>
          ))}
        </ul>
      )}
      {slot.status === "open" && isFull && (
        <p className="muted small">
          Slot is full ({slot.confirmed_count}/{slot.capacity}). Cancel an existing booking first.
        </p>
      )}
      {slot.status === "open" && !isFull && availableClients.length === 0 && (
        <p className="muted small">All active clients already have a booking on this slot.</p>
      )}
      {slot.status === "open" && !isFull && availableClients.length > 0 && (
        <form className="schedule-book-form" onSubmit={(e) => void bookClient(e)}>
          <select
            className="input"
            value={clientId}
            onChange={(e) => setClientId(e.target.value === "" ? "" : Number(e.target.value))}
            aria-label={"Book a client in this slot"}
          >
            <option value="">Add client to slot…</option>
            {availableClients.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </select>
          <button type="submit" className="btn small primary" disabled={busy || clientId === ""}>
            Book
          </button>
        </form>
      )}
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
    </div>
  );
}

function slotMinutes(slot: TrainerSlot): { start: number; end: number } {
  const start = Number(slot.starts_at.slice(11, 13)) * 60 + Number(slot.starts_at.slice(14, 16));
  let end = Number(slot.ends_at.slice(11, 13)) * 60 + Number(slot.ends_at.slice(14, 16));
  if (end <= start) end = start + 60;
  return { start, end };
}

function slotEventClass(slot: TrainerSlot): string {
  const bookings = slot.bookings ?? [];
  if (slot.status !== "open") return "canceled";
  if (bookings.some((b) => b.status === "pending_approval" || b.status === "cancel_requested")) return "pending";
  if (slot.confirmed_count > 0) return "booked";
  return "open";
}

function TrainerCalendarScreen({
  trainerId,
  timezone,
  workspaceId,
  selectedDate,
  onSelectDate,
  slots,
  refreshTick,
  onChanged,
  onStartClientSession,
}: {
  trainerId: number;
  timezone: string;
  workspaceId: number;
  selectedDate: string;
  onSelectDate: (date: string) => void;
  slots: TrainerSlot[];
  refreshTick?: number;
  onChanged: () => Promise<void>;
  onStartClientSession: (clientId: number, date?: string) => void;
}) {
  const [clients, setClients] = useState<RosterClient[]>([]);
  const [error, setError] = useState<unknown>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [viewMode, setViewMode] = useState<"day" | "week" | "month">("week");
  const [selectedSlotId, setSelectedSlotId] = useState<number | null>(null);
  const [slotModalId, setSlotModalId] = useState<number | null>(null);
  const [selectedCell, setSelectedCell] = useState<{ day: string; minutes: number } | null>(null);
  const [busyBooking, setBusyBooking] = useState<number | null>(null);
  const [startTime, setStartTime] = useState("09:00");
  const [duration, setDuration] = useState(60);
  const [spots, setSpots] = useState(1);
  const [newSlotClientId, setNewSlotClientId] = useState<number | "">("");
  const [repeatWeekly, setRepeatWeekly] = useState(false);
  const [addingSlot, setAddingSlot] = useState(false);
  const [newSlotDate, setNewSlotDate] = useState<string | null>(null);
  const [availability, setAvailability] = useState<AvailabilityRule[]>([]);
  const [recurring, setRecurring] = useState<RecurringBooking[]>([]);
  const autoGenWeekRef = useRef("");
  const syncKeyRef = useRef("");
  const calendarRef = useRef<any>(null);
  const lastClickRef = useRef<{ key: string; time: number }>({ key: "", time: 0 });
  const [calTitle, setCalTitle] = useState("");
  const [viewAnchor, setViewAnchor] = useState(selectedDate);
  const [syncRange, setSyncRange] = useState<{ from: string; to: string } | null>(null);

  const loadSupport = useCallback(async () => {
    try {
      const [roster, avail, rec] = await Promise.all([
        getWorkspaceClients(workspaceId),
        listTrainerAvailability(trainerId),
        listRecurringBookings(trainerId),
      ]);
      setClients(Array.isArray(roster) ? roster.filter((c) => c.status === "active") : []);
      setAvailability(Array.isArray(avail) ? avail : []);
      setRecurring(Array.isArray(rec) ? rec : []);
    } catch (err) {
      setError(err);
    }
  }, [workspaceId, trainerId]);

  useEffect(() => {
    function onAvailabilityChanged() {
      syncKeyRef.current = "";
      void loadSupport();
      void onChanged();
    }
    window.addEventListener("gymnote:availability-changed", onAvailabilityChanged);
    return () => window.removeEventListener("gymnote:availability-changed", onAvailabilityChanged);
  }, [loadSupport, onChanged]);

  useEffect(() => {
    void loadSupport();
  }, [loadSupport]);

  useEffect(() => {
    if (!refreshTick) return;
    void loadSupport();
    void onChanged();
  }, [refreshTick, loadSupport, onChanged]);

  const clientName = (id: number) =>
    clients.find((c) => c.id === id)?.name ?? `Client #${id}`;

  const { minHour, maxHour } = useMemo(() => {
    const nowHour = new Date().getHours();
    let min = 7;
    let max = 21;
    for (const slot of slots) {
      const { start, end } = slotMinutes(slot);
      min = Math.min(min, Math.floor(start / 60));
      max = Math.max(max, Math.ceil(end / 60));
    }
    min = Math.min(min, nowHour - 1);
    max = Math.max(max, nowHour + 2);
    min = Math.max(0, min);
    max = Math.min(24, Math.max(max, min + 1));
    return { minHour: min, maxHour: max };
  }, [slots]);

  const nowStamp = nowNaiveInTimezone(timezone);

  const pendingRequests = useMemo(() => {
    const out: { slot: TrainerSlot; booking: SlotBooking }[] = [];
    for (const slot of slots) {
      if (slot.ends_at.replace("T", " ") <= nowStamp.replace("T", " ")) continue;
      for (const booking of slot.bookings ?? []) {
        if (booking.status === "pending_approval" || booking.status === "cancel_requested") {
          out.push({ slot, booking });
        }
      }
    }
    out.sort((a, b) => a.slot.starts_at.localeCompare(b.slot.starts_at));
    return out;
  }, [slots, nowStamp]);

  const selectedSlot =
    slotModalId === null ? null : slots.find((s) => s.id === slotModalId) ?? null;

  function goToday() {
    calendarRef.current?.getApi().today();
  }

  function shiftView(delta: number) {
    const api = calendarRef.current?.getApi();
    if (!api) return;
    if (delta < 0) api.prev();
    else api.next();
  }

  function changeViewMode(mode: "day" | "week" | "month") {
    setViewMode(mode);
    const api = calendarRef.current?.getApi();
    if (!api) return;
    api.changeView(
      mode === "day" ? "timeGridDay" : mode === "month" ? "dayGridMonth" : "timeGridWeek",
    );
  }

  function detectDouble(key: string): boolean {
    const nowMs = Date.now();
    if (lastClickRef.current.key === key && nowMs - lastClickRef.current.time < 400) {
      lastClickRef.current = { key: "", time: 0 };
      return true;
    }
    lastClickRef.current = { key, time: nowMs };
    return false;
  }

  const viewTitle = calTitle;

  async function addSlot(e: FormEvent) {
    e.preventDefault();
    if (!newSlotDate || !startTime || duration <= 0 || spots < 1) return;
    setError(null);
    setMessage(null);
    if (repeatWeekly && newSlotClientId === "") {
      setError("Choose a client for a recurring session.");
      return;
    }
    setAddingSlot(true);
    try {
      const times = buildSlotDateTimes(newSlotDate, startTime, duration);
      if (repeatWeekly) {
        const dow = (parseIsoDate(newSlotDate).getDay() + 6) % 7;
        await createRecurringSeries(trainerId, {
          day_of_week: dow,
          start_time: startTime,
          duration_min: duration,
          capacity: 1,
          client_ids: [Number(newSlotClientId)],
          start_date: newSlotDate,
        });
        autoGenWeekRef.current = "";
        setMessage("Recurring 1:1 session added.");
        await loadSupport();
      } else {
        const created = await createTrainerSlot(trainerId, { ...times, capacity: spots });
        if (newSlotClientId !== "") {
          await createSlotBooking(created.id, {
            client_id: Number(newSlotClientId),
            booked_by: trainerId,
          });
        }
        setMessage(newSlotClientId !== "" ? "Slot created and client booked." : "Slot added.");
      }
      setNewSlotDate(null);
      setNewSlotClientId("");
      setRepeatWeekly(false);
      setSpots(1);
      await onChanged();
    } catch (err) {
      setError(err);
    } finally {
      setAddingSlot(false);
    }
  }

  function openNewSlot(day: string, time = "09:00") {
    setStartTime(time);
    setDuration(60);
    setSpots(1);
    setNewSlotClientId("");
    setRepeatWeekly(false);
    setNewSlotDate(day);
  }

  function timestampIsPast(day: string, time: string): boolean {
    const stamp = `${day}T${time.length === 5 ? `${time}:00` : time}`;
    return stamp.replace("T", " ") <= nowNaiveInTimezone(timezone).replace("T", " ");
  }

  const newSlotIsPast = newSlotDate ? timestampIsPast(newSlotDate, startTime) : false;

  const selectedParsed = parseIsoDate(selectedDate);
  const selDow = (selectedParsed.getDay() + 6) % 7;
  const fallbackFrom =
    viewMode === "month"
      ? toIsoDate(new Date(selectedParsed.getFullYear(), selectedParsed.getMonth(), 1))
      : shiftIsoDate(selectedDate, -selDow);
  const fallbackTo =
    viewMode === "month"
      ? toIsoDate(new Date(selectedParsed.getFullYear(), selectedParsed.getMonth() + 1, 0))
      : shiftIsoDate(selectedDate, 6 - selDow);
  const syncFrom = syncRange?.from ?? fallbackFrom;
  const syncTo = syncRange?.to ?? fallbackTo;

  // Populate/clean auto-generated slots from working hours + breaks + time off.
  useEffect(() => {
    const key = `${trainerId}:${syncFrom}:${syncTo}:${availability.length}`;
    if (syncKeyRef.current === key) return;
    syncKeyRef.current = key;
    let cancelled = false;
    void (async () => {
      try {
        const res = await syncTrainerAvailability(trainerId, { from: syncFrom, to: syncTo });
        if (!cancelled && (res.slots_created > 0 || res.slots_removed > 0)) {
          await onChanged();
        }
      } catch (err) {
        if (!cancelled) setError(err);
      }
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [trainerId, syncFrom, syncTo, availability.length]);

  const viewAnchorDow = (parseIsoDate(viewAnchor).getDay() + 6) % 7;
  const weekStartForView = shiftIsoDate(viewAnchor, -viewAnchorDow);

  // Recurring 1:1 sessions auto-generate each week as private capacity-1 slots.
  useEffect(() => {
    if (recurring.length === 0 || viewMode === "month") return;
    const key = `${trainerId}:${weekStartForView}`;
    if (autoGenWeekRef.current === key) return;
    autoGenWeekRef.current = key;
    let cancelled = false;
    void (async () => {
      try {
        const res = await generateSchedule(trainerId, {
          week_start: weekStartForView,
          default_capacity: 1,
        });
        if (!cancelled && (res.slots_created > 0 || res.bookings_created > 0)) {
          await onChanged();
        }
      } catch (err) {
        if (!cancelled) setError(err);
      }
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [recurring.length, viewMode, weekStartForView, trainerId]);

  async function actOnBooking(bookingId: number, action: "approve" | "decline") {
    setBusyBooking(bookingId);
    setError(null);
    try {
      await updateBooking(bookingId, action, trainerId);
      await onChanged();
    } catch (err) {
      setError(err);
    } finally {
      setBusyBooking(null);
    }
  }

  const fcEvents = useMemo(() => {
    const events: Record<string, unknown>[] = slots.map((slot) => {
      const bookings = (slot.bookings ?? []).filter(
        (b) =>
          b.status === "confirmed" ||
          b.status === "pending_approval" ||
          b.status === "cancel_requested",
      );
      const names = bookings.map((b) => clientName(b.client_id));
      const cls = slotEventClass(slot);
      const isPast = slot.starts_at.replace("T", " ") <= nowStamp.replace("T", " ");
      const title =
        slot.status !== "open"
          ? slot.status
          : names.length > 0
            ? `${names.slice(0, 2).join(", ")}${names.length > 2 ? ` +${names.length - 2}` : ""}`
            : `Open · ${slot.spots_remaining} spot${slot.spots_remaining === 1 ? "" : "s"}`;
      return {
        id: `slot-${slot.id}`,
        start: slot.starts_at,
        end: slot.ends_at,
        title,
        className: [
          "cal-fc-event",
          cls,
          isPast ? "past" : "",
          selectedSlotId === slot.id ? "selected" : "",
        ]
          .filter(Boolean)
          .join(" "),
        extendedProps: { slotId: slot.id, isPast },
      };
    });
    if (selectedCell) {
      const startMinutes = selectedCell.minutes;
      const endMinutes = startMinutes + 60;
      const start = `${selectedCell.day}T${String(Math.floor(startMinutes / 60) % 24).padStart(2, "0")}:${String(startMinutes % 60).padStart(2, "0")}:00`;
      const endDay = toIsoDate(new Date(parseIsoDate(selectedCell.day).getTime() + Math.floor(endMinutes / 1440) * 86400000));
      const end = `${endDay}T${String(Math.floor(endMinutes / 60) % 24).padStart(2, "0")}:${String(endMinutes % 60).padStart(2, "0")}:00`;
      events.push({
        id: "__selected_cell__",
        start,
        end,
        display: "background",
        className: "cal-selected-cell-bg",
        extendedProps: { slotId: null },
      });
    }
    return events;
  }, [slots, clients, nowStamp, selectedSlotId, selectedCell, clientName]);

  return (
    <section className="screen trainer-calendar-screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Calendar</h2>
      </div>
      {error !== null && (
        <div className="error-row">
          <p className="error-text">{errorMessage(error)}</p>
          <button
            type="button"
            className="btn small"
            onClick={() => {
              void onChanged();
              void loadSupport();
            }}
          >
            Retry
          </button>
        </div>
      )}
      {message && <p className="muted small">{message}</p>}

      <div className="cal-toolbar">
        <div className="cal-toolbar-nav">
          <button type="button" className="btn small" onClick={goToday}>
            Today
          </button>
          <button type="button" className="btn icon" onClick={() => shiftView(-1)} aria-label="Previous">
            ‹
          </button>
          <button type="button" className="btn icon" onClick={() => shiftView(1)} aria-label="Next">
            ›
          </button>
          <strong className="cal-toolbar-title">{viewTitle}</strong>
        </div>
        <div className="cal-toolbar-controls">
          <div className="cal-view-toggle" role="group" aria-label="Calendar view">
            {(["day", "week", "month"] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                className={"btn small" + (viewMode === mode ? " primary" : "")}
                onClick={() => changeViewMode(mode)}
              >
                {mode === "day" ? "Day" : mode === "week" ? "Week" : "Month"}
              </button>
            ))}
          </div>
          <button
            type="button"
            className="btn small primary"
            onClick={() => {
              if (selectedCell) {
                const hh = String(Math.floor(selectedCell.minutes / 60) % 24).padStart(2, "0");
                const mm = String(selectedCell.minutes % 60).padStart(2, "0");
                openNewSlot(selectedCell.day, `${hh}:${mm}`);
              } else {
                openNewSlot(selectedDate, "09:00");
              }
            }}
          >
            + Add slot
          </button>
        </div>
      </div>

      <div className="trainer-calendar-layout">
        <div className="cal-main">
          <div className="card cal-fc-card">
            <FullCalendar
              ref={calendarRef}
              plugins={[dayGridPlugin, timeGridPlugin, interactionPlugin, classicThemePlugin]}
              initialView={
                viewMode === "day" ? "timeGridDay" : viewMode === "month" ? "dayGridMonth" : "timeGridWeek"
              }
              initialDate={selectedDate}
              firstDay={1}
              timeZone={timezone || "local"}
              headerToolbar={false}
              height="auto"
              allDaySlot={false}
              nowIndicator={true}
              nowIndicatorLineClass="cal-now-line"
              nowIndicatorDotClass="cal-now-dot"
              slotDuration="00:30:00"
              snapDuration="00:30:00"
              slotMinTime={`${String(minHour).padStart(2, "0")}:00:00`}
              slotMaxTime={`${String(maxHour).padStart(2, "0")}:00:00`}
              scrollTime="08:00:00"
              events={fcEvents}
              datesSet={(arg) => {
                const type = arg.view.type;
                setViewMode(type === "timeGridDay" ? "day" : type === "dayGridMonth" ? "month" : "week");
                setCalTitle(arg.view.title);
                const endDate = new Date(arg.end.getTime() - 86400000);
                const nextFrom = toIsoDate(arg.start);
                const nextTo = toIsoDate(endDate);
                setSyncRange((prev) =>
                  prev && prev.from === nextFrom && prev.to === nextTo
                    ? prev
                    : { from: nextFrom, to: nextTo },
                );
                setViewAnchor(toIsoDate(arg.view.currentStart));
              }}
              dateClick={(arg) => {
                const dateStr = arg.dateStr || "";
                const day = dateStr.length >= 10 ? dateStr.slice(0, 10) : toIsoDate(arg.date);
                const hours = dateStr.length >= 16 ? Number(dateStr.slice(11, 13)) : arg.date.getHours();
                const mins = dateStr.length >= 16 ? Number(dateStr.slice(14, 16)) : arg.date.getMinutes();
                const minutes = hours * 60 + mins;
                const time = `${pad2(hours)}:${pad2(mins)}`;
                if (detectDouble(`cell:${day}:${minutes}`)) {
                  setSelectedSlotId(null);
                  setSelectedCell({ day, minutes });
                  onSelectDate(day);
                  openNewSlot(day, time);
                  return;
                }
                setSelectedSlotId(null);
                setSelectedCell({ day, minutes });
                onSelectDate(day);
                setMessage(
                  timestampIsPast(day, time)
                    ? "That time is in the past — double-click to add it anyway for records/billing."
                    : null,
                );
              }}
              eventClick={(arg) => {
                const slotId = Number((arg.event.extendedProps as { slotId?: number | null }).slotId);
                const slot = slots.find((sl) => sl.id === slotId);
                if (!slot) return;
                const day = slot.starts_at.slice(0, 10);
                setSelectedCell(null);
                setSelectedSlotId(slotId);
                onSelectDate(day);
                setMessage(
                  slot.starts_at.replace("T", " ") <= nowStamp.replace("T", " ")
                    ? "That slot is in the past — double-click to view it or add clients for records/billing."
                    : null,
                );
              }}
              eventDidMount={(arg) => {
                const slotId = Number((arg.event.extendedProps as { slotId?: number | null }).slotId);
                if (!slotId) return;
                const day = (arg.event.startStr || "").slice(0, 10);
                arg.el.addEventListener("dblclick", (e) => {
                  e.stopPropagation();
                  setSelectedCell(null);
                  setSelectedSlotId(slotId);
                  if (day) onSelectDate(day);
                  setSlotModalId(slotId);
                });
              }}
              eventContent={(arg) => {
                const slotId = (arg.event.extendedProps as { slotId?: number | null }).slotId;
                if (!slotId) return null;
                return (
                  <div className="fc-cal-event-inner">
                    <span className="cal-event-time">{arg.timeText}</span>
                    <span className="cal-event-title">{arg.event.title}</span>
                  </div>
                );
              }}
            />
            <p className="muted small cal-week-hint">
              Click a cell to select it; double-click a free cell or slot to add/edit.
            </p>
          </div>
        </div>

        <aside className="cal-side">
          <div className="card dashboard-card cal-side-card">
            <h3 className="section-title">
              Requests{pendingRequests.length > 0 ? ` (${pendingRequests.length})` : ""}
            </h3>
            {pendingRequests.length === 0 ? (
              <p className="muted small">No pending booking requests.</p>
            ) : (
              <ul className="dashboard-list">
                {pendingRequests.map(({ slot, booking }) => (
                  <li key={booking.id} className="dashboard-row pending">
                    <span className="dashboard-row-main">
                      <strong>{clientName(booking.client_id)}</strong> ·{" "}
                      {formatShortDate(slot.starts_at.slice(0, 10))} {slot.starts_at.slice(11, 16)}–{slot.ends_at.slice(11, 16)}{" "}
                      <span className={"badge" + (booking.status === "cancel_requested" ? " at-risk-badge" : " pending")}>
                        {booking.status === "cancel_requested"
                          ? "Late cancellation"
                          : booking.reschedule_from_starts_at
                            ? "Reschedule"
                            : "Booking request"}
                      </span>
                      {booking.reschedule_from_starts_at && (
                        <span className="muted small">
                          {" "}· from {formatShortDate(booking.reschedule_from_starts_at.slice(0, 10))}{" "}
                          {booking.reschedule_from_starts_at.slice(11, 16)}
                        </span>
                      )}
                      {booking.cancel_reason && (
                        <span className="muted small"> · {booking.cancel_reason}</span>
                      )}
                    </span>
                    <span className="coach-link-actions">
                      <button
                        type="button"
                        className="btn small primary"
                        disabled={busyBooking === booking.id}
                        onClick={() => void actOnBooking(booking.id, "approve")}
                      >
                        {booking.status === "cancel_requested" ? "Approve cancel" : "Approve"}
                      </button>
                      <button
                        type="button"
                        className="btn small"
                        disabled={busyBooking === booking.id}
                        onClick={() => void actOnBooking(booking.id, "decline")}
                      >
                        {booking.status === "cancel_requested" ? "Keep session" : "Decline"}
                      </button>
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </div>

        </aside>
      </div>

      {newSlotDate && (
        <div className="modal-backdrop" role="presentation" onClick={() => setNewSlotDate(null)}>
          <div
            className="card modal post-workout-modal calendar-slot-modal"
            role="dialog"
            aria-modal="true"
            aria-label="Add slot"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-head">
              <h3>New slot · {formatDayLong(newSlotDate)}</h3>
              <button
                type="button"
                className="btn icon"
                onClick={() => setNewSlotDate(null)}
                aria-label="Close"
              >
                ✕
              </button>
            </div>
            {newSlotIsPast && (
              <p className="cal-past-warning">
                This time is in the past. You can still add the slot and client for records/billing,
                but clients cannot self-book it.
              </p>
            )}
            <form className="assignment-form" onSubmit={(e) => void addSlot(e)}>
              <div className="assignment-form-grid">
                <label className="small">
                  Start time
                  <input
                    type="time"
                    className="input"
                    value={startTime}
                    onChange={(e) => setStartTime(e.target.value)}
                  />
                </label>
                <label className="small">
                  Duration (min)
                  <input
                    type="number"
                    min="5"
                    step="5"
                    className="input"
                    value={duration}
                    onChange={(e) => setDuration(Number(e.target.value))}
                  />
                </label>
                <label className="small">
                  Spots
                  <input
                    type="number"
                    min="1"
                    max="50"
                    className="input"
                    value={spots}
                    disabled={repeatWeekly}
                    onChange={(e) => setSpots(Number(e.target.value))}
                  />
                </label>
                <label className="small">
                  Client (optional)
                  <select
                    className="input"
                    value={newSlotClientId}
                    onChange={(e) => setNewSlotClientId(e.target.value === "" ? "" : Number(e.target.value))}
                  >
                    <option value="">Open slot (no client)</option>
                    {clients.map((c) => (
                      <option key={c.id} value={c.id}>
                        {c.name}
                      </option>
                    ))}
                  </select>
                </label>
              </div>
              <label className="small checkbox-field">
                <input
                  type="checkbox"
                  className="checkbox"
                  checked={repeatWeekly}
                  onChange={(e) => {
                    setRepeatWeekly(e.target.checked);
                    if (e.target.checked) setSpots(1);
                  }}
                />
                Repeat weekly (private 1:1 for this client)
              </label>
              <p className="muted small">
                Recurring sessions are capacity 1. To bring a friend to a specific week, update spots
                on that calendar occurrence (e.g. 1 → 2).
              </p>
              <div className="survey-actions">
                <button type="submit" className="btn primary" disabled={addingSlot}>
                  {addingSlot ? "Adding…" : "Add slot"}
                </button>
                <button type="button" className="btn" onClick={() => setNewSlotDate(null)}>
                  Cancel
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {selectedSlot && (
        <div className="modal-backdrop" role="presentation" onClick={() => setSlotModalId(null)}>
          <div
            className="card modal post-workout-modal calendar-slot-modal"
            role="dialog"
            aria-modal="true"
            aria-label={`Slot ${slotTimeRange(selectedSlot)}`}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-head">
              <h3>
                {formatDayLong(selectedSlot.starts_at.slice(0, 10))} · {slotTimeRange(selectedSlot)}
              </h3>
              <button
                type="button"
                className="btn icon"
                onClick={() => setSlotModalId(null)}
                aria-label="Close"
              >
                ✕
              </button>
            </div>
            <TrainerSlotCard
              slot={selectedSlot}
              trainerId={trainerId}
              clients={clients}
              timezone={timezone}
              onChanged={onChanged}
              onStartSession={(clientId, date) => {
                setSlotModalId(null);
                onStartClientSession(clientId, date);
              }}
            />
          </div>
        </div>
      )}
    </section>
  );
}

function ClientSessionsScreen({
  currentUser,
  refreshTick,
  sessions,
  onOpenSession,
}: {
  currentUser: User;
  refreshTick?: number;
  sessions: SessionSummary[];
  onOpenSession: (s: SessionSummary) => void;
}) {
  const tabKey = "gymnote:sessions-tab:v1:" + currentUser.id;
  const [tab, setTab] = useState<"bookings" | "history">(() => {
    try {
      return localStorage.getItem(tabKey) === "history" ? "history" : "bookings";
    } catch {
      return "bookings";
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem(tabKey, tab);
    } catch {
      // ignore storage errors
    }
  }, [tab, tabKey]);
  const [data, setData] = useState<MySessionsResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [rescheduleFor, setRescheduleFor] = useState<ClientBookingRow | null>(null);
  const [cancelFor, setCancelFor] = useState<ClientBookingRow | null>(null);
  const [scope, setScope] = useState<"this" | "future">("this");
  const [reason, setReason] = useState("");
  const [calYear, setCalYear] = useState(
    () => parseIsoDate(todayIsoInTimezone(currentUser.timezone ?? "")).getFullYear(),
  );
  const [calMonth, setCalMonth] = useState(
    () => parseIsoDate(todayIsoInTimezone(currentUser.timezone ?? "")).getMonth(),
  );
  const [fcTitle, setFcTitle] = useState("");
  const calRef = useRef<any>(null);
  const [historyView, setHistoryView] = useState<"month" | "week">("month");
  const [historyTitle, setHistoryTitle] = useState("");
  const historyCalRef = useRef<any>(null);
  const [histRange, setHistRange] = useState<{ from: string; to: string } | null>(null);
  const [calendarDays, setCalendarDays] = useState<CalendarDaySummary[]>([]);
  const [historyDay, setHistoryDay] = useState<string | null>(null);
  const [monthSlots, setMonthSlots] = useState<ClientAvailableSlot[]>([]);
  const [calLoading, setCalLoading] = useState(false);
  const [trainerFilter, setTrainerFilter] = useState<number | "all">("all");

  const load = useCallback(async () => {
    try {
      setData(await getMySessions());
      setError(null);
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (!refreshTick) return;
    void load();
  }, [refreshTick, load]);

  const monthStart = toIsoDate(new Date(calYear, calMonth, 1));
  const monthEnd = toIsoDate(new Date(calYear, calMonth + 1, 0));

  const loadMonth = useCallback(async () => {
    setCalLoading(true);
    try {
      const res = await getMySessions({ from: monthStart, to: monthEnd });
      setMonthSlots(res.available_slots);
    } catch (err) {
      setError(err);
    } finally {
      setCalLoading(false);
    }
  }, [monthStart, monthEnd]);

  useEffect(() => {
    void loadMonth();
  }, [loadMonth]);

  useEffect(() => {
    if (!refreshTick) return;
    void loadMonth();
  }, [refreshTick, loadMonth]);

  const filteredMonthSlots = useMemo(
    () =>
      trainerFilter === "all"
        ? monthSlots
        : monthSlots.filter((sl) => sl.trainer_id === trainerFilter),
    [monthSlots, trainerFilter],
  );

  const slotsByDate = useMemo(() => {
    const map = new Map<string, ClientAvailableSlot[]>();
    for (const sl of filteredMonthSlots) {
      const day = sl.starts_at.slice(0, 10);
      const arr = map.get(day);
      if (arr) arr.push(sl);
      else map.set(day, [sl]);
    }
    for (const arr of map.values()) {
      arr.sort((a, b) => a.starts_at.localeCompare(b.starts_at));
    }
    return map;
  }, [filteredMonthSlots]);

  function shiftCalMonth(delta: number) {
    const api = calRef.current?.getApi();
    if (!api) return;
    if (delta < 0) api.prev();
    else api.next();
  }

  function goCalToday() {
    calRef.current?.getApi()?.today();
  }

  const fcBookingEvents = useMemo(
    () =>
      filteredMonthSlots.map((sl) => ({
        id: String(sl.slot_id),
        title: `${sl.starts_at.slice(11, 16)} ${sl.trainer_name}`,
        start: sl.starts_at,
        end: sl.ends_at,
        classNames: ["booking-slot-event"],
        extendedProps: {
          slot_id: sl.slot_id,
          trainer_name: sl.trainer_name,
          spots_remaining: sl.spots_remaining,
        },
      })),
    [filteredMonthSlots],
  );

  const fmtRange = (starts_at: string, ends_at: string) =>
    `${formatDayLong(starts_at.slice(0, 10))} · ${starts_at.slice(11, 16)}–${ends_at.slice(11, 16)}`;
  const hoursUntil = (startsAt: string) =>
    (naiveInTzToDate(startsAt, currentUser.timezone ?? "").getTime() - Date.now()) / 3600000;
  const policyFor = (trainerId: number) =>
    data?.trainers.find((t) => t.trainer_id === trainerId);

  async function book(slot: ClientAvailableSlot) {
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      const res = await createSlotBooking(slot.slot_id, { client_id: currentUser.id });
      setMessage(
        res.status === "confirmed"
          ? `Session booked with ${slot.trainer_name} for ${formatShortDate(slot.starts_at.slice(0, 10))} ${slot.starts_at.slice(11, 16)}.`
          : `Booking request sent to ${slot.trainer_name} for ${formatShortDate(slot.starts_at.slice(0, 10))} ${slot.starts_at.slice(11, 16)}.`,
      );
      await Promise.all([load(), loadMonth()]);
      setSelectedDay(null);
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function submitReschedule(slot: ClientAvailableSlot) {
    if (!rescheduleFor) return;
    const b = rescheduleFor;
    const useScope = b.recurring_booking_id !== null ? scope : "this";
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      const res = await createSlotBooking(slot.slot_id, {
        client_id: currentUser.id,
        reschedule_from_booking_id: b.booking_id,
        scope: useScope,
      });
      setMessage(
        res.status === "confirmed"
          ? `Session moved to ${formatShortDate(slot.starts_at.slice(0, 10))} ${slot.starts_at.slice(11, 16)}${useScope === "future" ? " (and future sessions)" : ""}.`
          : `Reschedule request sent to ${slot.trainer_name} — awaiting approval.`,
      );
      setRescheduleFor(null);
      await Promise.all([load(), loadMonth()]);
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function submitCancel(e: FormEvent) {
    e.preventDefault();
    if (!cancelFor) return;
    const b = cancelFor;
    const useScope = b.recurring_booking_id !== null ? scope : "this";
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      const res = await updateBooking(b.booking_id, "cancel", currentUser.id, {
        reason: reason.trim() || undefined,
        scope: useScope,
      });
      setMessage(
        res.status === "cancel_requested"
          ? `Late cancellation request sent to ${b.trainer_name} — awaiting approval.`
          : res.status === "canceled"
            ? `Session canceled${useScope === "future" ? " (and future sessions)" : ""}.`
            : "Cancellation updated.",
      );
      setCancelFor(null);
      setReason("");
      await Promise.all([load(), loadMonth()]);
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  const rescheduleSlots = rescheduleFor
    ? (data?.available_slots ?? []).filter(
        (sl) =>
          sl.trainer_id === rescheduleFor.trainer_id &&
          sl.slot_id !== rescheduleFor.slot_id,
      )
    : [];

  const statusLabel = (b: ClientBookingRow) => {
    if (b.status === "confirmed") return "Confirmed";
    if (b.status === "pending_approval") return "Awaiting trainer approval";
    if (b.status === "cancel_requested") return "Late cancellation requested";
    return b.status;
  };

  const [selectedDay, setSelectedDay] = useState<string | null>(null);
  const selectedDaySlots = selectedDay ? slotsByDate.get(selectedDay) ?? [] : [];
  const historySessions = useMemo(
    () =>
      [...(sessions ?? [])].sort((a, b) =>
        a.session_date === b.session_date ? b.id - a.id : a.session_date < b.session_date ? 1 : -1,
      ),
    [sessions],
  );
  const [historyDayDetails, setHistoryDayDetails] = useState<Record<number, SessionDetail>>({});
  const [historyDayLoading, setHistoryDayLoading] = useState(false);

  useEffect(() => {
    if (!historyDay) return;
    const daySessions = historySessions.filter((s) => s.session_date === historyDay);
    if (daySessions.length === 0) return;
    let cancelled = false;
    setHistoryDayLoading(true);
    setHistoryDayDetails({});
    Promise.all(
      daySessions.map((s) => getSession(s.id).catch(() => null)),
    )
      .then((rows) => {
        if (cancelled) return;
        const map: Record<number, SessionDetail> = {};
        for (const d of rows) {
          if (d) map[d.id] = d;
        }
        setHistoryDayDetails(map);
      })
      .finally(() => {
        if (!cancelled) setHistoryDayLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [historyDay, historySessions]);

  useEffect(() => {
    if (!histRange) return;
    let cancelled = false;
    getCalendarSummary({ start: histRange.from, end: histRange.to })
      .then((res) => {
        if (!cancelled) setCalendarDays(Array.isArray(res.days) ? res.days : []);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [histRange, refreshTick]);

  const daySummaryByDate = useMemo(
    () => new Map(calendarDays.map((d) => [d.date, d])),
    [calendarDays],
  );
  const historyRangeTotals = useMemo(() => {
    let sessions = 0;
    let sets = 0;
    let reps = 0;
    let volume = 0;
    let prs = 0;
    for (const d of calendarDays) {
      sessions += d.session_count;
      sets += d.set_count;
      reps += d.total_reps ?? 0;
      volume += d.volume;
      prs += d.prs.length;
    }
    return { sessions, sets, reps, volume, prs, unit: calendarDays[0]?.unit ?? "lb" };
  }, [calendarDays]);
  function shiftHistory(delta: number) {
    const api = historyCalRef.current?.getApi();
    if (!api) return;
    if (delta < 0) api.prev();
    else api.next();
  }
  function historyToday() {
    historyCalRef.current?.getApi()?.today();
  }
  function changeHistoryView(mode: "month" | "week") {
    setHistoryView(mode);
    historyCalRef.current?.getApi()?.changeView(mode === "week" ? "dayGridWeek" : "dayGridMonth");
  }
  const noSharedCalendars = data ? data.trainers.length > 0 && data.trainers.every((t) => !t.calendar_shared) : false;
  const sharedTrainers = data ? data.trainers.filter((t) => t.calendar_shared) : [];
  const unsharedTrainers = data ? data.trainers.filter((t) => !t.calendar_shared) : [];

  return (
    <section className="screen client-sessions-screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Sessions</h2>
      </div>
      <div className="filter-pills" role="tablist" aria-label="Sessions sections">
        {(
          [
            ["bookings", "Bookings"],
            ["history", "History"],
          ] as const
        ).map(([key, label]) => (
          <button
            key={key}
            type="button"
            role="tab"
            aria-selected={tab === key}
            className={"pill" + (tab === key ? " active" : "")}
            onClick={() => setTab(key)}
          >
            {label}
            {key === "history" && historySessions.length > 0 ? ` (${historySessions.length})` : ""}
          </button>
        ))}
      </div>
      {tab === "history" && (
        <>
          {historyRangeTotals.sessions > 0 && (
            <div className="stats-grid history-summary-strip">
              <div className="card stat">
                <span className="stat-value">{historyRangeTotals.sessions}</span>
                <span className="muted small">Sessions</span>
              </div>
              <div className="card stat">
                <span className="stat-value">{historyRangeTotals.sets}</span>
                <span className="muted small">Sets</span>
              </div>
              <div className="card stat">
                <span className="stat-value">{formatNumber(historyRangeTotals.reps)}</span>
                <span className="muted small">Reps</span>
              </div>
              <div className="card stat">
                <span className="stat-value">
                  {formatNumber(historyRangeTotals.volume)} {historyRangeTotals.unit}
                </span>
                <span className="muted small">Volume</span>
              </div>
              <div className="card stat">
                <span className="stat-value">{historyRangeTotals.prs}</span>
                <span className="muted small">PRs</span>
              </div>
            </div>
          )}
          <div className="cal-toolbar">
            <div className="cal-toolbar-nav">
              <button type="button" className="btn small" onClick={historyToday}>
                Today
              </button>
              <button type="button" className="btn icon" onClick={() => shiftHistory(-1)} aria-label="Previous">
                ‹
              </button>
              <button type="button" className="btn icon" onClick={() => shiftHistory(1)} aria-label="Next">
                ›
              </button>
              <strong className="cal-toolbar-title">
                {historyTitle || new Date().toLocaleDateString(undefined, { month: "long", year: "numeric" })}
              </strong>
            </div>
            <div className="cal-toolbar-controls">
              <div className="cal-view-toggle" role="group" aria-label="History calendar view">
                {(
                  [
                    ["month", "Month"],
                    ["week", "Week"],
                  ] as const
                ).map(([mode, label]) => (
                  <button
                    key={mode}
                    type="button"
                    className={"btn small" + (historyView === mode ? " primary" : "")}
                    onClick={() => changeHistoryView(mode)}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>
          </div>
          <div className="card cal-fc-card history-calendar-card">
            <FullCalendar
              ref={historyCalRef}
              plugins={[dayGridPlugin, timeGridPlugin, interactionPlugin, classicThemePlugin]}
              initialView="dayGridMonth"
              firstDay={1}
              headerToolbar={false}
              height="auto"
              events={[]}
              datesSet={(arg) => {
                setHistoryTitle(arg.view.title);
                const type = arg.view.type;
                setHistoryView(type === "dayGridWeek" ? "week" : "month");
                const endDate = new Date(arg.end.getTime() - 86400000);
                const from = toIsoDate(arg.start);
                const to = toIsoDate(endDate);
                setHistRange((prev) => (prev && prev.from === from && prev.to === to ? prev : { from, to }));
              }}
              dateClick={(arg) => {
                const day = (arg.dateStr || "").slice(0, 10);
                const daySessions = historySessions.filter((s) => s.session_date === day);
                if (daySessions.length > 0) setHistoryDay(day);
              }}
              dayCellClass={(arg) => {
                const day = toIsoDate(arg.date);
                const has = historySessions.some((s) => s.session_date === day);
                return has ? "history-day-cell has-workouts" : "history-day-cell";
              }}
              dayCellTopClass="history-day-top"
              dayCellInnerClass="history-day-inner"
              dayCellTopContent={(arg) => {
                const date = toIsoDate(arg.date);
                const list = historySessions.filter((s) => s.session_date === date);
                if (list.length === 0) {
                  return <span className="hist-cal-daynum">{arg.dayNumberText}</span>;
                }
                const summary = daySummaryByDate.get(date) ?? null;
                const planned = summary !== null ? summary.set_count === 0 : false;
                const tooltipLines = [
                  ...list.map((s) => s.title),
                  planned
                    ? "Planned workout"
                    : summary && summary.set_count > 0
                      ? `${summary.set_count} sets · ${formatNumber(summary.total_reps ?? 0)} reps` +
                        (summary.volume > 0
                          ? ` · Vol: ${formatNumber(summary.volume)} ${summary.unit}`
                          : "")
                      : null,
                  !planned && summary?.best_exercise && summary.best_weight
                    ? `Top lift: ${summary.best_exercise} ${formatNumber(summary.best_weight)} ${summary.unit}`
                    : null,
                  ...(summary?.prs ?? []).map((name) => `🏆 PR: ${name}`),
                ].filter(Boolean) as string[];
                return (
                  <div className="hist-cal-cell" title={tooltipLines.join("\n")}>
                    <span className="hist-cal-daynum">{arg.dayNumberText}</span>
                    {list.slice(0, 2).map((s) => (
                      <span key={s.id} className="hist-cal-cell-title" title={s.title}>
                        {s.title}
                      </span>
                    ))}
                    {list.length > 2 ? (
                      <span className="hist-cal-cell-meta">+{list.length - 2} more</span>
                    ) : null}
                    {summary?.prs?.map((name) => (
                      <span key={name} className="hist-cal-cell-pr" title={`PR: ${name}`}>
                        <span className="hist-cal-pr-icon">🏆</span>
                        <span className="hist-cal-pr-name"> {name}</span>
                      </span>
                    ))}
                    {planned ? (
                      <span className="hist-cal-cell-meta hist-cal-planned">Planned</span>
                    ) : summary && summary.set_count > 0 ? (
                      <>
                        <span className="hist-cal-cell-meta">
                          {summary.set_count} sets · {formatNumber(summary.total_reps ?? 0)} reps
                        </span>
                        {summary.volume > 0 ? (
                          <span className="hist-cal-cell-meta">
                            <strong>Vol:</strong> {formatNumber(summary.volume)} {summary.unit}
                          </span>
                        ) : null}
                      </>
                    ) : null}
                    {!planned && summary?.best_exercise && summary.best_weight ? (
                      <span className="hist-cal-cell-meta">
                        <strong>Top lift:</strong> {summary.best_exercise} {formatNumber(summary.best_weight)} {summary.unit}
                      </span>
                    ) : null}
                  </div>
                );
              }}
            />
            <p className="muted small cal-week-hint">
              {historySessions.length === 0
                ? "No workout sessions yet."
                : "Click a day to open its workouts. Logged sessions: " + historySessions.length + "."}
            </p>
          </div>
        </>
      )}
      {tab === "bookings" && (
        <>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {message && <p className="auth-ok">{message}</p>}
      {loading && data === null && <p className="muted">Loading sessions…</p>}
      {data && (
        <>
          {data.trainers.length > 0 ? (
            <p className="muted small">
              Cancellation policy:{" "}
              {data.trainers
                .map((t) => `${t.name} ${t.cancel_cutoff_hours}h notice · book up to ${t.advance_booking_days}d ahead${t.calendar_shared ? "" : " (calendar not shared)"}`)
                .join(" · ")}
            </p>
          ) : (
            <div className="card client-empty-state">
              <h3 className="section-title">No bookings yet</h3>
              <p className="muted small" style={{ margin: 0 }}>
                You are not connected to a coach yet. Once a coach shares their calendar, upcoming
                sessions and available booking slots will appear here.
              </p>
            </div>
          )}

          {(data.weekly_schedule ?? []).length > 0 && (
            <div className="card dashboard-card">
              <h3 className="section-title">Weekly schedule</h3>
              <ul className="available-slot-list">
                {(data.weekly_schedule ?? []).map((row) => (
                  <li key={row.series_id}>
                    <span>
                      <strong>{WEEKDAY_NAMES[row.day_of_week] ?? "Day"}</strong>{" "}
                      {row.start_time} · {row.duration_min} min · {row.trainer_name}
                      <span className="muted small">
                        {" "}· {row.participants_count}/{row.capacity} spot
                        {row.capacity === 1 ? "" : "s"}
                      </span>
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          )}

          {(data.trainers ?? []).length > 0 && (
          <div className="card dashboard-card">
            <h3 className="section-title">Upcoming sessions</h3>
            {data.bookings.length === 0 ? (
              <p className="muted small">No upcoming sessions.</p>
            ) : (
              <ul className="session-booking-list">
                {data.bookings.map((b) => {
                  const trainer = policyFor(b.trainer_id);
                  const late = trainer ? hoursUntil(b.starts_at) < trainer.cancel_cutoff_hours : false;
                  return (
                    <li key={b.booking_id} className="card session-booking-card">
                      <div className="session-booking-head">
                        <div>
                          <strong>{b.trainer_name}</strong> · {fmtRange(b.starts_at, b.ends_at)}
                          <div className="muted small">
                            <span className={"badge" + (b.status === "confirmed" ? " reviewed-badge" : b.status === "cancel_requested" ? " at-risk-badge" : " pending")}>
                              {statusLabel(b)}
                            </span>
                            {b.reschedule_from_starts_at && (
                              <span> · moved from {formatShortDate(b.reschedule_from_starts_at.slice(0, 10))} {b.reschedule_from_starts_at.slice(11, 16)}</span>
                            )}
                            {b.cancel_reason && <span> · reason: {b.cancel_reason}</span>}
                            {b.status === "confirmed" && late && (
                              <span> · within {trainer?.cancel_cutoff_hours ?? 24}h cutoff — changes locked</span>
                            )}
                          </div>
                        </div>
                        <span className="coach-link-actions">
                          {b.status === "confirmed" && !late && (
                            <button
                              type="button"
                              className="btn small"
                              onClick={() => {
                                setCancelFor(null);
                                setRescheduleFor(rescheduleFor?.booking_id === b.booking_id ? null : b);
                                setScope("this");
                              }}
                            >
                              {rescheduleFor?.booking_id === b.booking_id ? "Close" : "Reschedule"}
                            </button>
                          )}
                          {(b.status === "pending_approval" || (b.status === "confirmed" && !late)) && (
                            <button
                              type="button"
                              className="btn small danger-outline"
                              onClick={() => {
                                setRescheduleFor(null);
                                setCancelFor(cancelFor?.booking_id === b.booking_id ? null : b);
                                setReason("");
                                setScope("this");
                              }}
                            >
                              {cancelFor?.booking_id === b.booking_id ? "Close" : "Cancel"}
                            </button>
                          )}
                        </span>
                      </div>

                      {rescheduleFor?.booking_id === b.booking_id && (
                        <div className="booking-action-panel">
                          {b.recurring_booking_id !== null && (
                            <div className="booking-scope">
                              <label>
                                <input type="radio" checked={scope === "this"} onChange={() => setScope("this")} /> This session only
                              </label>
                              <label>
                                <input type="radio" checked={scope === "future"} onChange={() => setScope("future")} /> All future sessions
                              </label>
                            </div>
                          )}
                          {rescheduleSlots.length === 0 ? (
                            <p className="muted small">No other open slots available from {b.trainer_name}.</p>
                          ) : (
                            <ul className="available-slot-list">
                              {rescheduleSlots.map((sl) => (
                                <li key={sl.slot_id}>
                                  <span>{formatShortDate(sl.starts_at.slice(0, 10))} · {sl.starts_at.slice(11, 16)}–{sl.ends_at.slice(11, 16)}</span>
                                  <button type="button" className="btn small primary" disabled={busy} onClick={() => void submitReschedule(sl)}>
                                    Move here
                                  </button>
                                </li>
                              ))}
                            </ul>
                          )}
                        </div>
                      )}

                      {cancelFor?.booking_id === b.booking_id && (
                        <form className="booking-action-panel" onSubmit={(e) => void submitCancel(e)}>
                          <p className="small">
                            {b.status === "pending_approval"
                              ? "This pending request will be withdrawn immediately."
                              : `Outside the ${trainer?.cancel_cutoff_hours ?? 24}h cutoff — this will cancel immediately.`}
                          </p>
                          {b.recurring_booking_id !== null && (
                            <div className="booking-scope">
                              <label>
                                <input type="radio" checked={scope === "this"} onChange={() => setScope("this")} /> This session only
                              </label>
                              <label>
                                <input type="radio" checked={scope === "future"} onChange={() => setScope("future")} /> All future sessions
                              </label>
                            </div>
                          )}
                          <input
                            className="input"
                            placeholder="Reason (optional)"
                            value={reason}
                            onChange={(e) => setReason(e.target.value)}
                          />
                          <div className="survey-actions">
                            <button type="submit" className="btn small danger" disabled={busy}>
                              {b.status === "confirmed" && late ? "Request cancellation" : "Confirm cancellation"}
                            </button>
                            <button type="button" className="btn small" onClick={() => setCancelFor(null)}>
                              Keep session
                            </button>
                          </div>
                        </form>
                      )}
                    </li>
                  );
                })}
              </ul>
            )}
          </div>

          )}

          {(data.trainers ?? []).length > 0 && (
          <div className="card dashboard-card">
            <h3 className="section-title">Book a session</h3>
            {noSharedCalendars ? (
              <p className="muted small">Ask your coach to share their calendar to see available days and request a booking.</p>
            ) : (
              <>
                <p className="muted small">
                  Available slots appear as events on the calendar. Click a slot or day to request a booking.
                </p>
                {data.trainers.length > 1 && (
                  <div className="client-coach-filter" role="group" aria-label="Filter by coach">
                    <button
                      type="button"
                      className={"btn small" + (trainerFilter === "all" ? " primary" : "")}
                      onClick={() => {
                        setTrainerFilter("all");
                        setSelectedDay(null);
                      }}
                    >
                      All coaches
                    </button>
                    {sharedTrainers.map((t) => (
                      <button
                        key={t.trainer_id}
                        type="button"
                        className={"btn small" + (trainerFilter === t.trainer_id ? " primary" : "")}
                        onClick={() => {
                          setTrainerFilter(t.trainer_id);
                          setSelectedDay(null);
                        }}
                      >
                        {t.name}
                      </button>
                    ))}
                  </div>
                )}
                {unsharedTrainers.length > 0 && !noSharedCalendars && (
                  <p className="muted small">
                    Calendar not shared by {unsharedTrainers.map((t) => t.name).join(", ")} — ask them to share it to request sessions.
                  </p>
                )}
                <div className="cal-toolbar">
                  <div className="cal-toolbar-nav">
                    <button type="button" className="btn small" onClick={goCalToday}>
                      Today
                    </button>
                    <button type="button" className="btn icon" onClick={() => shiftCalMonth(-1)} aria-label="Previous month">
                      ‹
                    </button>
                    <button type="button" className="btn icon" onClick={() => shiftCalMonth(1)} aria-label="Next month">
                      ›
                    </button>
                    <strong className="cal-toolbar-title">
                      {fcTitle || new Date(calYear, calMonth, 1).toLocaleDateString(undefined, { month: "long", year: "numeric" })}
                    </strong>
                  </div>
                </div>
                <div className="card cal-fc-card client-booking-calendar">
                  <FullCalendar
                    ref={calRef}
                    plugins={[dayGridPlugin, timeGridPlugin, interactionPlugin, classicThemePlugin]}
                    initialView="dayGridMonth"
                    initialDate={`${calYear}-${pad2(calMonth + 1)}-01`}
                    firstDay={1}
                    timeZone={currentUser.timezone || "local"}
                    headerToolbar={false}
                    height="auto"
                    dayMaxEvents={3}
                    events={fcBookingEvents}
                    datesSet={(arg) => {
                      setFcTitle(arg.view.title);
                      const d = arg.view.currentStart;
                      setCalYear(d.getFullYear());
                      setCalMonth(d.getMonth());
                    }}
                    dateClick={(arg) => {
                      const day = (arg.dateStr || "").slice(0, 10);
                      if (day && (slotsByDate.get(day)?.length ?? 0) > 0) setSelectedDay(day);
                    }}
                    eventClick={(arg) => {
                      const day = (arg.event.startStr || "").slice(0, 10);
                      if (day) setSelectedDay(day);
                    }}
                    dayCellClass="booking-day-cell"
                    eventContent={(arg) => {
                      const props = arg.event.extendedProps as {
                        trainer_name?: string;
                        spots_remaining?: number;
                      };
                      return (
                        <div className="booking-slot-chip">
                          <span className="booking-slot-time">
                            {arg.event.startStr.slice(11, 16)}
                          </span>
                          <span className="booking-slot-name">
                            {props.trainer_name ?? ""}
                          </span>
                        </div>
                      );
                    }}
                  />
                  {filteredMonthSlots.length === 0 && (
                    <p className="muted small client-booking-empty">
                      No open slots this month.
                    </p>
                  )}
                </div>
                <p className="muted small">Today is highlighted on the calendar.</p>
                {calLoading && <p className="muted small">Loading availability…</p>}
              </>
            )}
          </div>

          )}

          {selectedDay && (
            <div
              className="modal-backdrop"
              role="presentation"
              onClick={() => setSelectedDay(null)}
            >
              <div
                className="card modal post-workout-modal client-day-modal"
                role="dialog"
                aria-modal="true"
                aria-label={`Available slots on ${formatDayLong(selectedDay)}`}
                onClick={(e) => e.stopPropagation()}
              >
                <div className="modal-head">
                  <h3>{formatDayLong(selectedDay)}</h3>
                  <button
                    type="button"
                    className="btn icon"
                    onClick={() => setSelectedDay(null)}
                    aria-label="Close"
                  >
                    ✕
                  </button>
                </div>
                {error !== null && <p className="error-text">{errorMessage(error)}</p>}
                {selectedDaySlots.length === 0 ? (
                  <p className="muted small">No open slots on this day anymore.</p>
                ) : (
                  <ul className="available-slot-list">
                    {selectedDaySlots.map((sl) => (
                      <li key={sl.slot_id}>
                        <span>
                          <strong>{sl.trainer_name}</strong> · {sl.starts_at.slice(11, 16)}–{sl.ends_at.slice(11, 16)}
                          <span className="muted small"> · {sl.spots_remaining} spot{sl.spots_remaining === 1 ? "" : "s"} left</span>
                        </span>
                        <button
                          type="button"
                          className="btn small primary"
                          disabled={busy}
                          onClick={() => void book(sl)}
                        >
                          Request booking
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </div>
          )}
        </>
      )}
        </>
      )}
      {historyDay && (() => {
        const daySessions = historySessions.filter((s) => s.session_date === historyDay);
        const sum = daySummaryByDate.get(historyDay);
        return (
          <div
            className="modal-backdrop"
            role="presentation"
            onClick={() => setHistoryDay(null)}
          >
            <div
              className="card modal program-modal history-day-modal"
              role="dialog"
              aria-modal="true"
              aria-label={`Workouts on ${formatDayLong(historyDay)}`}
              onClick={(e) => e.stopPropagation()}
            >
              <div className="modal-head">
                <div>
                  <h3>{formatDayLong(historyDay)}</h3>
                  {sum && (
                    <p className="muted small" style={{ margin: 0 }}>
                      {sum.set_count === 0
                        ? "Planned workout — no sets logged yet"
                        : `${sum.set_count} sets · ${formatNumber(sum.total_reps ?? 0)} reps${sum.volume > 0 ? ` · Vol ${formatNumber(sum.volume)} ${sum.unit}` : ""}${sum.duration_min ? ` · ${sum.duration_min} min` : ""}${sum.max_rpe ? ` · RPE ${sum.max_rpe}` : ""}`}
                    </p>
                  )}
                </div>
                <button
                  type="button"
                  className="btn icon"
                  onClick={() => setHistoryDay(null)}
                  aria-label="Close day details"
                >
                  ✕
                </button>
              </div>
              {sum?.best_exercise && sum.best_weight ? (
                <p className="small" style={{ margin: 0 }}>
                  <strong>Top lift:</strong> {sum.best_exercise} {formatNumber(sum.best_weight)} {sum.unit}
                </p>
              ) : null}
              {sum?.prs?.length ? (
                <p className="small hist-cal-pr" style={{ margin: 0 }}>
                  🏆 PR: {sum.prs.join(", ")}
                </p>
              ) : null}
              {sum?.notes?.length ? (
                <div>
                  <h4 className="section-title">Notes</h4>
                  {sum.notes.map((n, i) => (
                    <p key={i} className="small exercise-multiline" style={{ margin: 0 }}>
                      {n}
                    </p>
                  ))}
                </div>
              ) : null}
              <h4 className="section-title">Workouts</h4>
              {historyDayLoading && <p className="muted small">Loading workout details…</p>}
              <ul className="history-day-list">
                {daySessions.map((s) => {
                  const detail = historyDayDetails[s.id];
                  return (
                    <li key={s.id} className="card history-day-item history-day-workout">
                      <div className="history-day-workout-head">
                        <div>
                          <strong>{s.title}</strong>
                          {s.goal ? (
                            <span className="muted small"> · {GOAL_LABELS[s.goal] ?? s.goal}</span>
                          ) : null}
                          {s.post_rpe ? <span className="muted small"> · RPE {s.post_rpe}</span> : null}
                          {s.duration_seconds ? (
                            <span className="muted small"> · {Math.round(s.duration_seconds / 60)} min</span>
                          ) : null}
                        </div>
                        <button
                          type="button"
                          className="btn small primary"
                          onClick={() => {
                            setHistoryDay(null);
                            onOpenSession(s);
                          }}
                        >
                          Open workout
                        </button>
                      </div>
                      {s.notes && <p className="muted small" style={{ margin: 0 }}>{s.notes}</p>}
                      {detail && (
                        <div className="history-day-blocks">
                          {detail.blocks.map((b) => (
                            <div key={b.id} className="history-day-block">
                              <div className="history-day-block-head">
                                <strong>{b.exercise_name}</strong>
                                {b.block_type === "conditioning" && (
                                  <span className="badge">conditioning</span>
                                )}
                              </div>
                              {b.notes && (
                                <p className="muted small" style={{ margin: 0 }}>
                                  {b.notes}
                                </p>
                              )}
                              {b.sets.length === 0 ? (
                                <p className="muted small" style={{ margin: 0 }}>
                                  No sets logged
                                </p>
                              ) : (
                                <div className="history-day-sets">
                                  {b.sets.map((st) => {
                                    const parts: string[] = [];
                                    if (st.weight != null) parts.push(`${formatNumber(st.weight)} ${b.weight_unit}`);
                                    if (st.reps != null) parts.push(`${st.reps} reps`);
                                    if (parts.length === 0) parts.push(st.completed ? "done" : "—");
                                    if (!st.completed) parts.push("not done");
                                    if (st.set_type !== "working") parts.push(st.set_type);
                                    if (st.notes) parts.push(st.notes);
                                    return (
                                      <span key={st.id} className="history-day-set">
                                        <span className="muted">{st.set_number}.</span> {parts.join(" · ")}
                                      </span>
                                    );
                                  })}
                                </div>
                              )}
                            </div>
                          ))}
                        </div>
                      )}
                    </li>
                  );
                })}
              </ul>
            </div>
          </div>
        );
      })()}
    </section>
  );
}

function TrainerDashboardScreen({
  workspaceId,
  currentUser,
  refreshTick,
  onOpenClients,
  onOpenCalendar,
  onOpenClient,
  onStartClientSession,
}: {
  workspaceId: number;
  currentUser: User;
  refreshTick?: number;
  onOpenClients: () => void;
  onOpenCalendar: (date?: string) => void;
  onOpenClient: (clientId: number) => void;
  onStartClientSession: (clientId: number, date?: string) => void;
}) {
  const [data, setData] = useState<WorkspaceDashboard | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [busyBooking, setBusyBooking] = useState<number | null>(null);

  const load = useCallback(async () => {
    try {
      setData(await getWorkspaceDashboard(workspaceId));
      setError(null);
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, [workspaceId]);

  useEffect(() => {
    setLoading(true);
    void load();
  }, [load]);

  useEffect(() => {
    if (!refreshTick) return;
    void load();
  }, [refreshTick, load]);

  async function actOnBooking(bookingId: number, action: "approve" | "decline") {
    setBusyBooking(bookingId);
    setError(null);
    try {
      await updateBooking(bookingId, action, currentUser.id);
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setBusyBooking(null);
    }
  }

  const now = new Date();
  const nowStamp = `${toIsoDate(now)}T${pad2(now.getHours())}:${pad2(now.getMinutes())}:${pad2(now.getSeconds())}`;
  const money = (cents: number) => (cents / 100).toLocaleString(undefined, { style: "currency", currency: "USD" });
  const bookingTime = (b: { starts_at: string; ends_at: string }) => `${b.starts_at.slice(11, 16)}–${b.ends_at.slice(11, 16)}`;
  const todayRemaining = data
    ? data.today_bookings
        .filter(
          (b) =>
            b.status !== "cancel_requested" &&
            b.ends_at.replace("T", " ") > nowStamp.replace("T", " "),
        )
        .sort((a, b) => a.starts_at.localeCompare(b.starts_at))
    : [];

  return (
    <section className="screen trainer-dashboard">
      <div className="trainer-client-head">
        <h2 className="screen-title">Dashboard</h2>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {loading && data === null && <p className="muted">Loading dashboard…</p>}
      {data && (
        <>
          <div className="stats-grid dashboard-stats dashboard-kpis">
            <button type="button" className="card stat stat-link" onClick={onOpenClients}>
              <span className="stat-value">{data.clients_active}</span>
              <span className="muted small">Active clients</span>
            </button>
            <button type="button" className="card stat stat-link" onClick={() => onOpenCalendar()}>
              <span className="stat-value">{data.sessions_left_this_week}</span>
              <span className="muted small">Next up (this week)</span>
            </button>
            <button type="button" className="card stat stat-link" onClick={onOpenClients}>
              <span className="stat-value">{data.active_goals}</span>
              <span className="muted small">Active goals</span>
            </button>
            <div className="card stat">
              <span className="stat-value">{money(data.business.mrr_cents)}</span>
              <span className="muted small">Monthly value</span>
            </div>
          </div>

          {(data.scheduling_requests.length > 0 || data.scheduling_notifications.length > 0) && (
            <div className="card dashboard-card">
              <h3 className="section-title">Scheduling requests &amp; notifications</h3>
              {data.scheduling_requests.length > 0 && (
                <ul className="dashboard-list">
                  {data.scheduling_requests.map((b) => (
                    <li key={b.booking_id} className="dashboard-row pending">
                      <span className="dashboard-row-main">
                        <strong>{b.client_name}</strong> · {formatShortDate(b.starts_at.slice(0, 10))} {bookingTime(b)}{" "}
                        <span className={"badge" + (b.status === "cancel_requested" ? " at-risk-badge" : " pending")}>
                          {b.status === "cancel_requested" ? "Late cancellation" : b.reschedule_from_starts_at ? "Reschedule" : "Booking request"}
                        </span>
                        {b.reschedule_from_starts_at && (
                          <span className="muted small">
                            {" "}· from {formatShortDate(b.reschedule_from_starts_at.slice(0, 10))} {b.reschedule_from_starts_at.slice(11, 16)}
                          </span>
                        )}
                        {b.cancel_reason && <span className="muted small"> · {b.cancel_reason}</span>}
                      </span>
                      <span className="coach-link-actions">
                        <button
                          type="button"
                          className="btn small primary"
                          disabled={busyBooking === b.booking_id}
                          onClick={() => void actOnBooking(b.booking_id, "approve")}
                        >
                          {b.status === "cancel_requested" ? "Approve cancel" : "Approve"}
                        </button>
                        <button
                          type="button"
                          className="btn small"
                          disabled={busyBooking === b.booking_id}
                          onClick={() => void actOnBooking(b.booking_id, "decline")}
                        >
                          {b.status === "cancel_requested" ? "Keep session" : "Decline"}
                        </button>
                      </span>
                    </li>
                  ))}
                </ul>
              )}
              {data.scheduling_notifications.length > 0 && (
                <ul className="dashboard-list compact scheduling-notif-list">
                  {data.scheduling_notifications.map((n) => (
                    <li key={n.id}>
                      <button
                        type="button"
                        className={"dashboard-link-row notif-row" + (n.read_at ? "" : " unread")}
                        onClick={() => void markNotificationRead(n.id).then(load).catch(() => {})}
                      >
                        <span>
                          <strong>{n.title}</strong>
                          {n.body && <span className="muted small"> · {n.body}</span>}
                        </span>
                        {!n.read_at && <span className="badge pending">New</span>}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}

          <div className="card dashboard-card">
            <div className="dashboard-card-head">
              <h3 className="section-title">Upcoming today</h3>
              <button type="button" className="btn small" onClick={() => onOpenCalendar()}>Calendar</button>
            </div>
            {todayRemaining.length === 0 ? (
              <p className="muted small">Nothing else scheduled today.</p>
            ) : (
              <ul className="dashboard-list">
                {todayRemaining.map((b) => {
                  const isPending = b.status === "pending_approval";
                  return (
                    <li key={b.booking_id} className={"dashboard-row" + (isPending ? " pending" : "")}>
                      <span className="dashboard-row-main">
                        <strong>{bookingTime(b)}</strong> · {b.client_name}{" "}
                        <span className={"badge" + (isPending ? " pending" : "")}>
                          {isPending ? "Awaiting approval" : "Confirmed"}
                        </span>
                      </span>
                      {isPending ? (
                        <span className="coach-link-actions">
                          <button type="button" className="btn small primary" disabled={busyBooking === b.booking_id} onClick={() => void actOnBooking(b.booking_id, "approve")}>
                            Approve
                          </button>
                          <button type="button" className="btn small" disabled={busyBooking === b.booking_id} onClick={() => void actOnBooking(b.booking_id, "decline")}>
                            Decline
                          </button>
                        </span>
                      ) : (
                        <span className="coach-link-actions">
                          <button type="button" className="btn small primary" onClick={() => onStartClientSession(b.client_id, b.starts_at.slice(0, 10))}>
                            Open session
                          </button>
                        </span>
                      )}
                    </li>
                  );
                })}
              </ul>
            )}
          </div>

          <div className="card dashboard-card business-card">
            <h3 className="section-title">Business snapshot</h3>
            <div className="business-metrics">
              <div className="business-metric">
                <span className="business-metric-value">
                  {data.business.subscribed_clients} of {data.clients_active}
                </span>
                <span className="muted small">
                  Paying clients{data.business.unsubscribed_active_clients > 0 ? ` · ${data.business.unsubscribed_active_clients} without a plan` : ""}
                </span>
              </div>
              <div className="business-metric">
                <span className="business-metric-value">{money(data.business.mrr_cents)}</span>
                <span className="muted small">
                  Monthly revenue{data.business.paused_value_cents > 0 ? ` · ${money(data.business.paused_value_cents)} paused` : ""}
                </span>
              </div>
              <div className="business-metric">
                <span className="business-metric-value">{data.business.upcoming_renewals_count}</span>
                <span className="muted small">
                  Ending ≤30 days ({money(data.business.upcoming_renewals_value_cents)})
                </span>
              </div>
              <div className="business-metric">
                <span className="business-metric-value">{data.business.quota_utilization_percent}%</span>
                <span className="muted small">
                  Weekly session quota used ({data.business.quota_used_sessions}/{data.business.quota_included_sessions})
                </span>
              </div>
            </div>
            {(data.business.clients_over_quota > 0 || data.business.clients_under_quota > 0) && (
              <p className="muted small">
                Quota: {data.business.clients_over_quota} client{data.business.clients_over_quota === 1 ? "" : "s"} at/over limit
                · {data.business.clients_under_quota} using under half
              </p>
            )}
            {data.business.plan_mix.length > 0 && (
              <>
                <h4 className="dashboard-subhead">Plan mix</h4>
                <ul className="dashboard-list">
                  {data.business.plan_mix.map((p) => (
                    <li key={p.plan_id} className="dashboard-row">
                      <span><strong>{p.plan_name}</strong> · {p.active_clients} client{p.active_clients === 1 ? "" : "s"}</span>
                      <span className="muted small">{money(p.monthly_revenue_cents)}/mo</span>
                    </li>
                  ))}
                </ul>
              </>
            )}
            <h4 className="dashboard-subhead">Upcoming renewals &amp; endings (next 30 days)</h4>
            {data.business.upcoming_renewals.length === 0 ? (
              <p className="muted small">No subscriptions ending in the next 30 days.</p>
            ) : (
              <ul className="dashboard-list">
                {data.business.upcoming_renewals.map((r) => (
                  <li key={r.subscription_id} className="dashboard-row">
                    <span><strong>{r.client_name}</strong> · {r.plan_name}</span>
                    <span className="muted small">
                      {money(r.final_price_cents)}/{r.billing_interval} · ends {formatShortDate(r.ends_at.slice(0, 10))}
                    </span>
                  </li>
                ))}
              </ul>
            )}
            <p className="muted small">Payments not connected yet — figures come from internal plans/subscriptions.</p>
          </div>

          <div className="card dashboard-card">
            <h3 className="section-title">Recent client activity</h3>
            {data.recent_activity.length === 0 ? (
              <p className="muted small">No activity yet.</p>
            ) : (
              <ul className="dashboard-list">
                {data.recent_activity.slice(0, 5).map((row) => (
                  <li key={row.session_id}>
                    <button type="button" className="dashboard-link-row" onClick={() => onOpenClient(row.client_id)}>
                      <span>
                        <strong>{row.client_name}</strong> · {row.title}
                        <span className="muted small"> · {formatShortDate(row.session_date)}</span>
                      </span>
                      <span className="coach-link-actions">
                        {row.finished_at === null ? (
                          <span className="badge muted-badge">In progress</span>
                        ) : row.reviewed_at ? (
                          <span className="badge reviewed-badge">Reviewed</span>
                        ) : (
                          <span className="badge unreviewed">Needs review</span>
                        )}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </>
      )}
    </section>
  );
}

function TrainerReviewsScreen({
  workspaceId,
  onOpenReview,
}: {
  workspaceId: number;
  onOpenReview: (sessionId: number) => void;
}) {
  const [data, setData] = useState<WorkspaceReviews | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);

  const load = useCallback(async () => {
    try {
      setData(await getWorkspaceReviews(workspaceId));
      setError(null);
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, [workspaceId]);

  useEffect(() => {
    setLoading(true);
    void load();
  }, [load]);

  function renderRows(rows: WorkspaceReviews["pending"], label: string, reviewed = false) {
    if (rows.length === 0) {
      return <p className="muted small">{label}</p>;
    }
    return (
      <ul className="review-list">
        {rows.map((row) => (
          <li key={row.session_id}>
            <button
              type="button"
              className={"review-row" + (reviewed ? " reviewed" : "")}
              onClick={() => onOpenReview(row.session_id)}
            >
              <span className="dashboard-session-main">
                <strong>{row.client_name}</strong>
                <span className="muted small">
                  {" "}· {row.title} · {formatShortDate(row.session_date)}
                </span>
              </span>
              <span className="muted review-row-arrow" aria-hidden="true">
                →
              </span>
            </button>
          </li>
        ))}
      </ul>
    );
  }

  return (
    <section className="screen trainer-reviews">
      <div className="trainer-client-head">
        <h2 className="screen-title">Reviews</h2>
      </div>
      {error !== null && (
        <div className="error-row">
          <p className="error-text">{errorMessage(error)}</p>
          <button type="button" className="btn small" onClick={() => void load()}>
            Retry
          </button>
        </div>
      )}
      {loading && data === null && <p className="muted">Loading reviews…</p>}
      {data && (
        <>
          <div className="card dashboard-card">
            <h3 className="section-title">Pending reviews ({data.pending_count})</h3>
            {renderRows(data.pending, "No sessions waiting for review.")}
          </div>
          <div className="card dashboard-card">
            <h3 className="section-title">Reviewed sessions ({data.reviewed_count})</h3>
            {renderRows(data.recently_reviewed, "No reviewed sessions yet.", true)}
          </div>
        </>
      )}
    </section>
  );
}

function TrainerReviewScreen({
  sessionId,
  workspaceId,
  currentUser,
  defaultUnit,
  warnMinutes,
  backLabel,
  onBack,
}: {
  sessionId: number;
  workspaceId: number;
  currentUser: User;
  defaultUnit: WeightUnit;
  warnMinutes: number;
  backLabel: string;
  onBack: () => void;
}) {
  const [detail, setDetail] = useState<SessionDetail | null>(null);
  const [clientName, setClientName] = useState<string>("Client");
  const [clientGoals, setClientGoals] = useState<ClientGoal[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [editsEnabled, setEditsEnabled] = useState(false);
  const [postSurveySession, setPostSurveySession] = useState<SessionDetail | null>(null);

  const refresh = useCallback(async () => {
    try {
      const safe = normalizeDetail(await getSession(sessionId));
      setDetail(safe);
      setError(null);
    } catch (err) {
      setError(err);
    }
  }, [sessionId]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    setEditsEnabled(false);
    (async () => {
      try {
        const [session, roster] = await Promise.all([
          getSession(sessionId),
          workspaceId > 0 ? getWorkspaceClients(workspaceId) : Promise.resolve([]),
        ]);
        if (cancelled) return;
        const safe = normalizeDetail(session);
        setDetail(safe);
        setEditsEnabled(safe.finished_at === null);
        const client = roster.find((r) => r.id === safe.user_id);
        setClientName(client?.name ?? "Client");
        const goalRows = await listClientGoals(workspaceId, safe.user_id).catch(() => []);
        if (!cancelled) setClientGoals(Array.isArray(goalRows) ? goalRows : []);
      } catch (err) {
        if (!cancelled) setError(err);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [sessionId, workspaceId]);

  const reviewable =
    !!detail && detail.finished_at !== null && detail.session_date <= todayIso();
  const live = !!detail && detail.finished_at === null;

  return (
    <section className="screen trainer-review-screen">
      <div className="trainer-client-head">
        <button type="button" className="btn small" onClick={onBack}>
          {backLabel}
        </button>
        <div className="trainer-client-head-info">
          <h2 className="screen-title">{live ? "Client session" : "Session review"}</h2>
          {detail && (
            <p className="muted small">
              {clientName} · {formatDayLong(detail.session_date)} · {detail.title}
            </p>
          )}
        </div>
        {detail && (
          <button
            type="button"
            className={"btn small" + (editsEnabled ? " primary" : "")}
            onClick={() => setEditsEnabled((v) => !v)}
          >
            {editsEnabled ? "Editing enabled" : "Enable edits"}
          </button>
        )}
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {loading && detail === null && <p className="muted">Loading session…</p>}
      {detail && (
        <>
          {clientGoals.filter((g) => g.status === "active").length > 0 && (
            <div className="card dashboard-card">
              <h3 className="section-title">Client goals</h3>
              <div className="goals-list">
                {clientGoals.filter((g) => g.status === "active").map((g) => (
                  <GoalProgressView key={g.id} goal={g} />
                ))}
              </div>
            </div>
          )}
          {reviewable ? (
            <SessionFeedbackPanel sessionId={detail.id} currentUser={currentUser} canReview />
          ) : (
            <p className="muted small">
              Trainer notes, grading and sharing are available once the workout is finished and its date has passed. Open a finished session from Reviews to review it.
            </p>
          )}
          <SessionView
            detail={detail}
            defaultUnit={defaultUnit}
            warnMinutes={warnMinutes}
            overtimeAsk={false}
            onDismissOvertime={() => {}}
            onFinishWorkout={() => setPostSurveySession(detail)}
            onBlockUpdated={(block) =>
              setDetail((d) =>
                d ? { ...d, blocks: (d.blocks ?? []).map((b) => (b.id === block.id ? { ...b, ...block } : b)) } : d,
              )
            }
            onBlocksReordered={(blocks) => setDetail((d) => (d ? { ...d, blocks } : d))}
            onSetUpdated={(set) =>
              setDetail((d) =>
                d
                  ? {
                      ...d,
                      blocks: (d.blocks ?? []).map((b) => ({
                        ...b,
                        sets: (b.sets ?? []).map((s) => (s.id === set.id ? { ...s, ...set } : s)),
                      })),
                    }
                  : d,
              )
            }
            onChanged={refresh}
            onSessionNotesSaved={(id, notes) => setDetail((d) => (d && d.id === id ? { ...d, notes } : d))}
            onMoved={async () => {
              await refresh();
            }}
            onDelete={async (s) => {
              if (!window.confirm(`Delete session "${s.title}"?`)) return;
              await deleteSession(s.id);
              onBack();
            }}
            readOnly={!editsEnabled}
            reviewMode={!live}
          />
        </>
      )}
      {postSurveySession && (
        <PostWorkoutModal
          session={postSurveySession}
          initialElapsedSec={0}
          onClose={() => setPostSurveySession(null)}
          onSaved={async () => {
            await refresh();
            setEditsEnabled(false);
          }}
        />
      )}
    </section>
  );
}

function RowMenu({
  children,
  label = "Actions",
}: {
  children: React.ReactNode;
  label?: string;
}) {
  const ref = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const onPointerDown = (e: PointerEvent) => {
      if (el.open && !el.contains(e.target as Node)) el.open = false;
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && el.open) {
        el.open = false;
        const summary = el.querySelector("summary") as HTMLElement | null;
        summary?.focus();
      }
    };
    const onClick = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (el.open && target?.closest(".row-menu-item")) el.open = false;
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    el.addEventListener("click", onClick);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
      el.removeEventListener("click", onClick);
    };
  }, []);
  return (
    <details className="row-menu" ref={ref}>
      <summary className="btn small row-menu-btn" aria-label={label} title={label}>
        ⋯
      </summary>
      <div className="row-menu-list">{children}</div>
    </details>
  );
}

function TrainerInvitesScreen({ workspaceId, currentUser }: { workspaceId: number; currentUser: User }) {
  const [roster, setRoster] = useState<RosterClient[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [busyId, setBusyId] = useState<number | null>(null);

  const load = useCallback(async () => {
    try {
      setRoster(await getWorkspaceClients(workspaceId));
      setError(null);
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, [workspaceId]);

  useEffect(() => {
    setLoading(true);
    void load();
  }, [load]);

  const inviterOf = (c: RosterClient) => c.invited_by_name?.trim() || "Workspace owner";
  const pendingInvites: RosterClient[] = [];
  const historyInvites: RosterClient[] = [];
  for (const c of roster) {
    if (c.status !== "pending" && c.status !== "active" && c.status !== "declined" && c.status !== "ended") {
      continue;
    }
    if (c.invited_by !== currentUser.id) continue;
    if (c.status === "pending") pendingInvites.push(c);
    else historyInvites.push(c);
  }
  pendingInvites.sort((a, b) => (a.created_at < b.created_at ? 1 : -1));
  historyInvites.sort((a, b) => (a.created_at < b.created_at ? 1 : a.created_at > b.created_at ? -1 : 0));

  function statusLabel(c: RosterClient): string {
    switch (c.status) {
      case "pending":
        return `Invite pending — awaiting ${c.name}`;
      case "active":
        return `Accepted by ${c.name}`;
      case "declined":
        return `Declined by ${c.name}`;
      case "ended":
        return "Ended";
      default:
        return c.status;
    }
  }

  async function cancelInvite(c: RosterClient) {
    if (!window.confirm("Cancel invite for " + c.name + "?")) return;
    setBusyId(c.relationship_id);
    setError(null);
    try {
      await respondCoachLink(c.relationship_id, "end");
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setBusyId(null);
    }
  }

  function renderRow(c: RosterClient) {
    return (
      <li key={c.relationship_id} className="card trainer-client-card">
        <div>
          <strong>{c.name}</strong> <span className="muted small">{c.email}</span>
          <div className="muted small">
            Invited by {inviterOf(c)} · {formatShortDate(c.created_at.slice(0, 10))}
          </div>
        </div>
        <span className="coach-link-actions">
          <span className={"badge" + (c.status === "declined" ? " unreviewed" : c.status === "ended" ? " muted-badge" : "")}>
            {statusLabel(c)}
          </span>
          {c.status === "pending" && (
            <RowMenu label="Invite actions">
              <button
                type="button"
                className="row-menu-item danger"
                disabled={busyId === c.relationship_id}
                onClick={() => void cancelInvite(c)}
              >
                {busyId === c.relationship_id ? "Cancelling…" : "Cancel invite"}
              </button>
            </RowMenu>
          )}
        </span>
      </li>
    );
  }

  return (
    <section className="screen trainer-invites">
      <div className="trainer-client-head">
        <h2 className="screen-title">Invites</h2>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {loading && roster.length === 0 && <p className="muted">Loading invites…</p>}
      {!loading && pendingInvites.length === 0 && historyInvites.length === 0 && (
        <p className="muted small">No invites yet.</p>
      )}
      {!loading && (
        <>
          <div className="card dashboard-card invite-group">
            <h3 className="section-title">Pending invites ({pendingInvites.length})</h3>
            {pendingInvites.length === 0 ? (
              <p className="muted small">No pending invites.</p>
            ) : (
              <ul className="trainer-client-list">{pendingInvites.map(renderRow)}</ul>
            )}
          </div>
          <div className="card dashboard-card invite-group">
            <h3 className="section-title">Invite history ({historyInvites.length})</h3>
            {historyInvites.length === 0 ? (
              <p className="muted small">No invite history.</p>
            ) : (
              <ul className="trainer-client-list">{historyInvites.map(renderRow)}</ul>
            )}
          </div>
        </>
      )}
    </section>
  );
}

function TrainerClientsScreen({
  trainerId,
  workspaceId,
  onOpenClient,
}: {
  trainerId: number;
  workspaceId: number;
  onOpenClient: (client: RosterClient) => void;
}) {
  const [roster, setRoster] = useState<RosterClient[]>([]);
  const [plans, setPlans] = useState<TrainerPlan[]>([]);
  const [planId, setPlanId] = useState<number | "">("");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [email, setEmail] = useState("");
  const [adding, setAdding] = useState(false);
  const [addMsg, setAddMsg] = useState<string | null>(null);
  const [search, setSearch] = useState("");

  const load = useCallback(async () => {
    try {
      const [rosterList, planList] = await Promise.all([
        workspaceId > 0 ? getWorkspaceClients(workspaceId) : getTrainerRoster(),
        listTrainerPlans(trainerId),
      ]);
      setRoster(rosterList);
      setPlans(Array.isArray(planList) ? planList.filter((p) => p.active) : []);
      setError(null);
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, [workspaceId, trainerId]);

  useEffect(() => {
    void load();
  }, [load]);

  async function addClient(e: FormEvent) {
    e.preventDefault();
    if (!email.trim()) return;
    setAdding(true);
    setAddMsg(null);
    setError(null);
    try {
      if (workspaceId > 0) {
        const invited = await inviteWorkspaceClient(workspaceId, email.trim());
        if (planId !== "" && invited && invited.user_id) {
          await createSubscription({ plan_id: Number(planId), client_id: invited.user_id });
        }
      } else {
        await addRosterClient(email.trim());
      }
      setEmail("");
      setPlanId("");
      setAddMsg(
        planId !== ""
          ? "Invite sent with plan assigned — collect payment from Billing."
          : "Invite sent — see Invites for pending requests.",
      );
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setAdding(false);
    }
  }

  const q = search.trim().toLowerCase();
  const matchesSearch = (r: RosterClient) =>
    !q ||
    r.name.toLowerCase().includes(q) ||
    r.email.toLowerCase().includes(q) ||
    (r.tags ?? "").toLowerCase().includes(q);
  const current = roster.filter((r) => r.status === "active" && matchesSearch(r));
  const past = roster.filter((r) => r.status === "ended" && matchesSearch(r));

  const [searchOpen, setSearchOpen] = useState(false);
  const allTags = Array.from(
    new Set(
      roster.flatMap((r) =>
        (r.tags ?? "")
          .split(",")
          .map((t) => t.trim())
          .filter(Boolean),
      ),
    ),
  );
  const suggestions = (() => {
    const names = Array.from(new Set(roster.map((r) => r.name)));
    const items: { type: "client" | "tag"; value: string }[] = [
      ...names.map((n) => ({ type: "client" as const, value: n })),
      ...allTags.map((t) => ({ type: "tag" as const, value: t })),
    ];
    const filtered = q
      ? items.filter((i) => i.value.toLowerCase().includes(q))
      : items;
    return filtered.slice(0, 12);
  })();

  function renderCard(c: RosterClient) {
    return (
      <li key={c.relationship_id} className="card client-card">
        <button type="button" className="client-card-main" onClick={() => onOpenClient(c)}>
          <span className="client-card-top">
            <strong>{c.name}</strong>
            {c.unreviewed_sessions > 0 && (
              <span className="badge unreviewed">{c.unreviewed_sessions} needs review</span>
            )}
          </span>
          {c.tags && c.tags.trim().length > 0 && (
            <span className="client-card-tags">
              {c.tags.split(",").map((t) => t.trim()).filter(Boolean).map((t) => (
                <span className="badge tag-badge" key={t} style={tagStyle(t)}>{t}</span>
              ))}
            </span>
          )}
        </button>
      </li>
    );
  }

  return (
    <section className="screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Clients</h2>
      </div>
      <form className="card roster-add-form" onSubmit={(e) => void addClient(e)}>
        <input
          type="email"
          className="input"
          placeholder="client@email.com"
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          aria-label="Client email"
        />
        <select
          className="input"
          value={planId}
          onChange={(e) => setPlanId(e.target.value === "" ? "" : Number(e.target.value))}
          aria-label="Optional plan for new client"
        >
          <option value="">No plan yet</option>
          {plans.map((plan) => (
            <option key={plan.id} value={plan.id}>
              {plan.name} · ${(plan.price_cents / 100).toFixed(0)}/{plan.billing_interval}
            </option>
          ))}
        </select>
        <button type="submit" className="btn primary" disabled={adding || !email.trim()}>
          {adding ? "Sending…" : "Add client"}
        </button>
      </form>
      <div className="client-search-wrap">
        <input
          type="search"
          className="input roster-search"
          placeholder="Search clients or tags…"
          value={search}
          onChange={(e) => {
            setSearch(e.target.value);
            setSearchOpen(true);
          }}
          onFocus={() => setSearchOpen(true)}
          onBlur={() => window.setTimeout(() => setSearchOpen(false), 150)}
          aria-label="Search clients or tags"
          autoComplete="off"
        />
        {searchOpen && suggestions.length > 0 && (
          <ul className="client-search-suggestions card" role="listbox">
            {suggestions.map((sg) => (
              <li key={sg.type + ":" + sg.value}>
                <button
                  type="button"
                  className="client-search-suggestion"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => {
                    setSearch(sg.value);
                    setSearchOpen(false);
                  }}
                >
                  {sg.type === "tag" ? (
                    <span className="badge tag-badge" style={tagStyle(sg.value)}>{sg.value}</span>
                  ) : (
                    <span>{sg.value}</span>
                  )}
                  <span className="muted small">{sg.type === "tag" ? "tag" : "client"}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
      {addMsg && <p className="muted small">{addMsg}</p>}
      {error !== null && (
        <div className="error-row">
          <p className="error-text">{errorMessage(error)}</p>
          <button type="button" className="btn small" onClick={() => void load()}>
            Retry
          </button>
        </div>
      )}
      {loading && roster.length === 0 && <p className="muted">Loading clients…</p>}
      {!loading && roster.length === 0 && (
        <p className="muted">No clients yet. Add a client by email to send a coaching request.</p>
      )}
      <h3 className="section-title">Current clients ({current.length})</h3>
      <ul className="client-card-grid">{current.map(renderCard)}</ul>
      {past.length > 0 && (
        <>
          <h3 className="section-title">Past clients ({past.length})</h3>
          <ul className="client-card-grid">{past.map(renderCard)}</ul>
        </>
      )}
    </section>
  );
}

function ClientSchedulePanel({
  trainerId,
  clientId,
}: {
  trainerId: number;
  clientId: number;
}) {
  const [series, setSeries] = useState<RecurringSeries[]>([]);
  const [error, setError] = useState<unknown>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    listRecurringSeries(trainerId)
      .then((all) => {
        if (cancelled) return;
        setSeries(
          (Array.isArray(all) ? all : []).filter((s) =>
            s.participants.some((p) => p.client_id === clientId),
          ),
        );
        setError(null);
      })
      .catch((err) => {
        if (!cancelled) setError(err);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [trainerId, clientId]);

  return (
    <div className="card dashboard-card client-schedule-panel">
      <h3 className="section-title">Weekly schedule</h3>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {loading ? (
        <p className="muted small">Loading schedule…</p>
      ) : series.length === 0 ? (
        <p className="muted small">No recurring sessions set on the calendar yet.</p>
      ) : (
        <ul className="coach-link-list cal-recurring-list">
          {series.map((s) => (
            <li key={s.id}>
              <span>
                <strong>{WEEKDAY_NAMES[s.day_of_week] ?? "Day"}</strong> {s.start_time} ·{" "}
                {s.duration_min} min · {s.capacity} spot{s.capacity === 1 ? "" : "s"}
                <span className="muted small">
                  {" "}· {s.participants.map((p) => p.client_name).join(", ")}
                  {s.start_date ? ` · from ${s.start_date}` : ""}
                  {s.end_date ? ` · until ${s.end_date}` : ""}
                </span>
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function TrainerClientSessionPanel({
  clientId,
  currentUser,
  defaultUnit,
  warnMinutes,
  sessions,
  assignments,
  templates,
  focus,
  onStartSession,
  onChanged,
}: {
  clientId: number;
  currentUser: User;
  defaultUnit: WeightUnit;
  warnMinutes: number;
  sessions: SessionSummary[];
  assignments: Assignment[];
  templates: WorkoutTemplate[];
  focus: { date?: string; sessionId?: number; nonce: number } | null;
  onStartSession: (
    clientId: number,
    date?: string,
    template?: WorkoutTemplate | null,
    assignmentId?: number | null,
  ) => void;
  onChanged: () => Promise<void>;
}) {
  const [selectedDate, setSelectedDate] = useState(focus?.date ?? todayIso());
  const [selectedSessionId, setSelectedSessionId] = useState<number | null>(
    focus?.sessionId ?? null,
  );
  const [detail, setDetail] = useState<SessionDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<unknown>(null);
  const [postSurveySession, setPostSurveySession] = useState<SessionDetail | null>(null);
  const detailCacheRef = useRef<Map<number, SessionDetail>>(new Map());
  const emptyScheduleByDay = useMemo(() => new Map<number, TemplateScheduleEntry>(), []);

  useEffect(() => {
    if (!focus) return;
    if (focus.sessionId != null) {
      setSelectedSessionId(focus.sessionId);
      if (focus.date) setSelectedDate(focus.date);
    } else if (focus.date) {
      setSelectedDate(focus.date);
      setSelectedSessionId(null);
    }
  }, [focus]);

  useEffect(() => {
    if (focus?.sessionId == null) return;
    const s = sessions.find((x) => x.id === focus.sessionId);
    if (s) setSelectedDate(s.session_date);
  }, [sessions, focus?.sessionId]);

  const daySessions = sessions
    .filter((s) => s.session_date === selectedDate)
    .sort((a, b) => a.id - b.id);
  const activeId = selectedSessionId ?? daySessions[0]?.id ?? null;

  const loadDetail = useCallback(async (id: number) => {
    setDetailLoading(true);
    setDetailError(null);
    try {
      const safe = normalizeDetail(await getSession(id));
      detailCacheRef.current.set(safe.id, safe);
      setDetail(safe);
    } catch (err) {
      setDetailError(err);
    } finally {
      setDetailLoading(false);
    }
  }, []);

  useEffect(() => {
    if (activeId == null) {
      setDetail(null);
      setDetailError(null);
      setDetailLoading(false);
      return;
    }
    let cancelled = false;
    setDetailLoading(true);
    setDetailError(null);
    getSession(activeId)
      .then((s) => {
        if (cancelled) return;
        const safe = normalizeDetail(s);
        detailCacheRef.current.set(safe.id, safe);
        setDetail(safe);
      })
      .catch((err) => {
        if (!cancelled) setDetailError(err);
      })
      .finally(() => {
        if (!cancelled) setDetailLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeId]);

  const refresh = useCallback(async () => {
    if (activeId == null) return;
    try {
      const safe = normalizeDetail(await getSession(activeId));
      detailCacheRef.current.set(safe.id, safe);
      setDetail(safe);
      setDetailError(null);
    } catch (err) {
      setDetailError(err);
    }
  }, [activeId]);

  return (
    <>
      <ClientTodayView
        date={selectedDate}
        onDateChange={(next) => {
          setSelectedSessionId(null);
          setSelectedDate(next);
        }}
        currentUser={currentUser}
        defaultUnit={defaultUnit}
        warnMinutes={warnMinutes}
        sessions={sessions}
        sessionsLoading={false}
        sessionsError={null}
        onRetrySessions={() => {}}
        assignments={assignments}
        scheduleByDay={emptyScheduleByDay}
        templates={templates}
        detailCache={detailCacheRef.current}
        detail={detail}
        activeId={activeId}
        detailLoading={detailLoading}
        detailError={detailError}
        onRetryDetail={() => {
          if (activeId != null) void loadDetail(activeId);
        }}
        onSelectSession={setSelectedSessionId}
        onOpenWizard={(template, assignmentId) =>
          onStartSession(clientId, selectedDate, template ?? null, assignmentId ?? null)
        }
        onDeleteSession={async (s) => {
          await deleteSession(s.id);
          setSelectedSessionId(null);
          setDetail(null);
          await onChanged();
        }}
        onFinishWorkout={(d) => setPostSurveySession(d)}
        overtimeAsk={false}
        onDismissOvertime={() => {}}
        onBlockUpdated={(block) => {
          setDetail((d) =>
            d
              ? {
                  ...d,
                  blocks: (d.blocks ?? []).map((b) => (b.id === block.id ? { ...b, ...block } : b)),
                }
              : d,
          );
        }}
        onBlocksReordered={(blocks) => setDetail((d) => (d ? { ...d, blocks } : d))}
        onSetUpdated={(set) =>
          setDetail((d) =>
            d
              ? {
                  ...d,
                  blocks: (d.blocks ?? []).map((b) => ({
                    ...b,
                    sets: (b.sets ?? []).map((s) => (s.id === set.id ? { ...s, ...set } : s)),
                  })),
                }
              : d,
          )
        }
        onRefreshDetail={refresh}
        onSessionNotesSaved={(id, notes) =>
          setDetail((d) => (d && d.id === id ? { ...d, notes } : d))
        }
        onMoved={async (moved) => {
          setSelectedDate(moved.session_date);
          await refresh();
          await onChanged();
        }}
        canReviewFeedback
      />
      {postSurveySession && (
        <PostWorkoutModal
          session={postSurveySession}
          initialElapsedSec={0}
          onClose={() => setPostSurveySession(null)}
          onSaved={async () => {
            await refresh();
            await onChanged();
          }}
        />
      )}
    </>
  );
}

function TrainerClientScreen({
  trainerId,
  workspaceId,
  clientId,
  currentUser,
  defaultUnit,
  warnMinutes,
  trainingRequest,
  onBack,
  onOpenReview,
  onStartSession,
}: {
  trainerId: number;
  workspaceId: number;
  clientId: number;
  currentUser: User;
  defaultUnit: WeightUnit;
  warnMinutes: number;
  trainingRequest: { clientId: number; date?: string; sessionId?: number; nonce: number } | null;
  onBack: () => void;
  onOpenReview: (sessionId: number) => void;
  onStartSession: (
    clientId: number,
    date?: string,
    template?: WorkoutTemplate | null,
    assignmentId?: number | null,
  ) => void;
}) {
  const [client, setClient] = useState<RosterClient | null>(null);
  const [tab, setTab] = useState<ClientTab>(() => readClientTab(clientId));
  const [trainingFocus, setTrainingFocus] = useState<{
    date?: string;
    sessionId?: number;
    nonce: number;
  } | null>(null);
  useEffect(() => {
    setTab(readClientTab(clientId));
  }, [clientId]);
  useEffect(() => {
    try {
      localStorage.setItem(`gymnote:client-tab:v1:${clientId}`, tab);
    } catch {
      // ignore storage errors
    }
  }, [clientId, tab]);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [assignments, setAssignments] = useState<Assignment[]>([]);
  const [templates, setTemplates] = useState<WorkoutTemplate[]>([]);

  const loadClient = useCallback(async () => {
    try {
      const [roster, sessionList, assignmentList, templateList, clientTemplateList] = await Promise.all([
        workspaceId > 0 ? getWorkspaceClients(workspaceId) : getTrainerRoster(),
        listSessions({ user_id: clientId }),
        listAssignments(clientId, workspaceId > 0 ? workspaceId : undefined),
        listTemplates(workspaceId > 0 ? { workspace_id: workspaceId } : {}),
        listTemplates({ user_id: clientId, workspace_id: workspaceId > 0 ? workspaceId : undefined }),
      ]);
      setClient(roster.find((r) => r.id === clientId) ?? null);
      setSessions(
        Array.isArray(sessionList)
          ? sessionList.map((s) => ({ ...s, session_date: safeDate(s.session_date, s.created_at) }))
          : [],
      );
      setAssignments(Array.isArray(assignmentList) ? assignmentList : []);
      const merged = new Map<number, WorkoutTemplate>();
      for (const t of [
        ...(Array.isArray(templateList) ? templateList : []),
        ...(Array.isArray(clientTemplateList) ? clientTemplateList : []),
      ]) {
        merged.set(t.id, t);
      }
      setTemplates(Array.from(merged.values()));
      setError(null);
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, [clientId, workspaceId]);

  useEffect(() => {
    void loadClient();
  }, [loadClient]);

  useEffect(() => {
    if (!trainingRequest || trainingRequest.clientId !== clientId) return;
    setTab("training");
    setTrainingFocus({
      date: trainingRequest.date,
      sessionId: trainingRequest.sessionId,
      nonce: trainingRequest.nonce,
    });
    void loadClient();
  }, [trainingRequest, clientId, loadClient]);

  const ordered = [...sessions].sort((a, b) =>
    a.session_date === b.session_date ? b.id - a.id : a.session_date < b.session_date ? 1 : -1,
  );

  return (
    <section className="screen trainer-client-screen">
      <div className="trainer-client-head trainer-client-head--balanced">
        <button type="button" className="btn small" onClick={onBack}>
          ← Clients
        </button>
        <div className="trainer-client-head-info">
          <h2 className="screen-title">{client?.name ?? "Client"}</h2>
          {client && <p className="muted small">{client.email}</p>}
        </div>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {loading && <p className="muted">Loading client…</p>}
      <div className="plan-tabs" role="tablist">
        {([
          ["overview", "Overview"],
          ["training", "Training"],
          ["goals", "Goals"],
          ["growth", "Growth"],
          ["notes", "Notes"],
          ["reports", "Reports"],
          ["billing", "Billing"],
        ] as const).map(([key, label]) => (
          <button
            key={key}
            type="button"
            role="tab"
            aria-selected={tab === key}
            className={"pill" + (tab === key ? " active" : "")}
            onClick={() => setTab(key)}
          >
            {label}
          </button>
        ))}
      </div>

      {tab === "overview" && (
        <ClientOverviewPanel
          trainerId={trainerId}
          workspaceId={workspaceId}
          clientId={clientId}
          client={client}
          sessions={ordered}
          onOpenReview={onOpenReview}
          onChanged={loadClient}
        />
      )}

      {tab === "training" && (
        <>
          <TrainerClientSessionPanel
            clientId={clientId}
            currentUser={currentUser}
            defaultUnit={defaultUnit}
            warnMinutes={warnMinutes}
            sessions={sessions}
            assignments={assignments}
            templates={templates}
            focus={trainingFocus}
            onStartSession={onStartSession}
            onChanged={loadClient}
          />
          {client?.status === "active" && (
            <div className="card dashboard-card">
              <div className="dashboard-card-head">
                <h3 className="section-title">Coaching access</h3>
              </div>
              <button
                type="button"
                className="btn small danger-outline"
                onClick={() => {
                  if (!window.confirm("End coaching access for " + client.name + "?")) return;
                  void respondCoachLink(client.relationship_id, "end").then(() => onBack());
                }}
              >
                End coaching
              </button>
            </div>
          )}
        </>
      )}

      {tab === "goals" && (
        <>
          <ClientGoalsPanel
            workspaceId={workspaceId}
            clientId={clientId}
            defaultUnit={defaultUnit}
            onChanged={loadClient}
          />
          <ClientProgramPanel
            workspaceId={workspaceId}
            clientId={clientId}
            templates={templates}
            assignments={assignments}
            onChanged={loadClient}
          />
        </>
      )}

      {tab === "growth" && (
        <ClientGrowthPanel
          workspaceId={workspaceId}
          clientId={clientId}
          defaultUnit={defaultUnit}
          sessions={sessions}
        />
      )}

      {tab === "notes" && (
        <ClientNotesPanel
          workspaceId={workspaceId}
          clientId={clientId}
          sessions={sessions}
          onOpenReview={onOpenReview}
        />
      )}
      {tab === "reports" && <ClientReportsPanel workspaceId={workspaceId} clientId={clientId} />}
      {tab === "billing" && <ClientBillingPanel workspaceId={workspaceId} clientId={clientId} trainerId={trainerId} />}
    </section>
  );
}

function ClientGoalsPanel({
  workspaceId,
  clientId,
  defaultUnit,
  onChanged,
}: {
  workspaceId: number;
  clientId: number;
  defaultUnit: WeightUnit;
  onChanged: () => Promise<void>;
}) {
  const [goals, setGoals] = useState<ClientGoal[]>([]);
  const [goalsError, setGoalsError] = useState<unknown>(null);
  const [showGoalForm, setShowGoalForm] = useState(false);
  const [editingGoalId, setEditingGoalId] = useState<number | null>(null);
  const [goalBusy, setGoalBusy] = useState(false);
  const [exercises, setExercises] = useState<Exercise[]>([]);
  const [goalForm, setGoalForm] = useDraftState(
    `gymnote:draft:client-goal:v2:${workspaceId}:${clientId}`,
    {
      title: "",
      metric_type: "exercise_e1rm",
      exercise_id: "",
      rep_target: "",
      start_value: "",
      start_date: "",
      target_value: "",
      range_low: "",
      range_high: "",
      tolerance_percent: "10",
      unit: defaultUnit as string,
      target_mode: "relative" as "relative" | "custom",
      target_n: "1",
      target_unit: "months" as "weeks" | "months" | "years",
      target_date: "",
      notes: "",
    },
  );
  const [goalCurrent, setGoalCurrent] = useState<number | null | undefined>(undefined);
  const [baselineWeight, setBaselineWeight] = useState("");
  const [baselineReps, setBaselineReps] = useState("");
  const [baselineBusy, setBaselineBusy] = useState(false);
  const [baselineMsg, setBaselineMsg] = useState<string | null>(null);

  const loadGoals = useCallback(async () => {
    try {
      const rows = await listClientGoals(workspaceId, clientId);
      setGoals(Array.isArray(rows) ? rows : []);
      setGoalsError(null);
    } catch (err) {
      setGoalsError(err);
    }
  }, [workspaceId, clientId]);

  useEffect(() => {
    void loadGoals();
  }, [loadGoals]);

  useEffect(() => {
    if (!showGoalForm || exercises.length > 0) return;
    listExercises()
      .then((rows) => setExercises(Array.isArray(rows) ? rows : []))
      .catch(() => {});
  }, [showGoalForm, exercises.length]);

  const goalMetricMeta = GOAL_METRIC_OPTIONS.find((m) => m.value === goalForm.metric_type);
  const goalExercise = exercises.find((ex) => ex.id === Number(goalForm.exercise_id));

  useEffect(() => {
    if (!showGoalForm) {
      setGoalCurrent(undefined);
      return;
    }
    if (goalMetricMeta?.exercise && !goalExercise) {
      setGoalCurrent(undefined);
      return;
    }
    if (goalMetricMeta?.needsReps && !goalForm.rep_target) {
      setGoalCurrent(undefined);
      return;
    }
    if (goalForm.metric_type === "custom") {
      setGoalCurrent(null);
      return;
    }
    let cancelled = false;
    getGoalCurrent(workspaceId, clientId, {
      metric_type: goalForm.metric_type,
      exercise_id: goalMetricMeta?.exercise && goalExercise ? goalExercise.id : undefined,
      exercise_name: goalMetricMeta?.exercise && goalExercise ? goalExercise.name : undefined,
      unit: goalForm.unit || undefined,
      rep_target:
        goalMetricMeta?.needsReps && goalForm.rep_target
          ? Number(goalForm.rep_target)
          : undefined,
    })
      .then((res) => {
        if (!cancelled) setGoalCurrent(res.current_value);
      })
      .catch(() => {
        if (!cancelled) setGoalCurrent(null);
      });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    showGoalForm,
    goalForm.metric_type,
    goalForm.exercise_id,
    goalForm.rep_target,
    goalForm.unit,
    exercises,
    workspaceId,
    clientId,
  ]);

  async function logBaselineSet(e: FormEvent) {
    e.preventDefault();
    if (!goalExercise || !baselineWeight || !baselineReps) return;
    setBaselineBusy(true);
    setGoalsError(null);
    setBaselineMsg(null);
    try {
      const session = await createSession({
        title: `${goalExercise.name} Baseline Test`,
        user_id: clientId,
      });
      const block = await createBlock(session.id, {
        exercise_id: goalExercise.id,
        exercise_name: goalExercise.name,
        block_type: "strength",
      });
      await createSet(block.id, {
        weight: Number(baselineWeight),
        reps: Number(baselineReps),
        completed: true,
        set_type: "working",
      });
      setBaselineMsg(`Baseline set saved: ${baselineWeight} × ${baselineReps}.`);
      setBaselineWeight("");
      setBaselineReps("");
      const res = await getGoalCurrent(workspaceId, clientId, {
        metric_type: goalForm.metric_type,
        exercise_id: goalExercise.id,
        exercise_name: goalExercise.name,
        unit: goalForm.unit || undefined,
        rep_target: goalMetricMeta?.needsReps && goalForm.rep_target ? Number(goalForm.rep_target) : undefined,
      });
      setGoalCurrent(res.current_value);
      await onChanged();
    } catch (err) {
      setGoalsError(err);
    } finally {
      setBaselineBusy(false);
    }
  }

  function startEditGoal(g: ClientGoal) {
    setEditingGoalId(g.id);
    setShowGoalForm(true);
    setGoalForm({
      title: g.title,
      metric_type: g.metric_type,
      exercise_id: g.exercise_id !== null ? String(g.exercise_id) : "",
      rep_target: g.rep_target !== null ? String(g.rep_target) : "",
      start_value: g.start_value !== null ? String(g.start_value) : "",
      start_date: g.start_date ?? "",
      target_value: g.target_value !== null ? String(g.target_value) : "",
      range_low: g.range_low !== null ? String(g.range_low) : "",
      range_high: g.range_high !== null ? String(g.range_high) : "",
      tolerance_percent: String(g.tolerance_percent ?? 10),
      unit: g.unit ?? (defaultUnit as string),
      target_mode: "custom",
      target_n: "1",
      target_unit: "months",
      target_date: g.target_date ?? "",
      notes: g.notes ?? "",
    });
    setGoalCurrent(undefined);
    setBaselineMsg(null);
    setGoalsError(null);
  }

  function resetGoalForm() {
    setShowGoalForm(false);
    setEditingGoalId(null);
    setGoalForm({
      title: "",
      metric_type: "exercise_e1rm",
      exercise_id: "",
      rep_target: "",
      start_value: "",
      start_date: "",
      target_value: "",
      range_low: "",
      range_high: "",
      tolerance_percent: "10",
      unit: defaultUnit,
      target_mode: "relative",
      target_n: "1",
      target_unit: "months",
      target_date: "",
      notes: "",
    });
    setBaselineMsg(null);
  }

  async function addGoal(e: FormEvent) {
    e.preventDefault();
    if (!goalForm.title.trim()) return;
    const metricMeta = GOAL_METRIC_OPTIONS.find((m) => m.value === goalForm.metric_type);
    if (metricMeta?.exercise && !goalForm.exercise_id) return;
    if (metricMeta?.needsReps && !goalForm.rep_target) return;
    const hasRange = goalForm.range_low !== "" && goalForm.range_high !== "";
    if (!goalForm.target_value && !hasRange) return;
    if (hasRange && Number(goalForm.range_low) >= Number(goalForm.range_high)) return;
    if (goalForm.metric_type !== "custom" && goalCurrent === null && !goalForm.start_value) return;
    const targetDate =
      goalForm.target_mode === "relative"
        ? addRelativeDateIso(Number(goalForm.target_n), goalForm.target_unit)
        : goalForm.target_date || undefined;
    setGoalBusy(true);
    setGoalsError(null);
    try {
      const ex = exercises.find((x) => x.id === Number(goalForm.exercise_id));
      if (editingGoalId !== null) {
        await updateClientGoal(workspaceId, clientId, editingGoalId, {
          title: goalForm.title.trim(),
          start_value: goalForm.start_value !== "" ? Number(goalForm.start_value) : undefined,
          start_date: goalForm.start_date || undefined,
          target_value: goalForm.target_value !== "" ? Number(goalForm.target_value) : undefined,
          range_low: hasRange ? Number(goalForm.range_low) : undefined,
          range_high: hasRange ? Number(goalForm.range_high) : undefined,
          tolerance_percent:
            goalForm.tolerance_percent !== "" ? Number(goalForm.tolerance_percent) : undefined,
          unit: goalForm.unit || undefined,
          target_date: targetDate,
          notes: goalForm.notes.trim() || undefined,
        });
        resetGoalForm();
      } else {
        await createClientGoal(workspaceId, clientId, {
          title: goalForm.title.trim(),
          category: metricMeta?.exercise
            ? "strength"
            : goalForm.metric_type.startsWith("body") || goalForm.metric_type.startsWith("dexa")
              ? "body"
              : "custom",
          metric_type: goalForm.metric_type as ClientGoal["metric_type"],
          exercise_id: metricMeta?.exercise && ex ? ex.id : undefined,
          exercise_name: metricMeta?.exercise && ex ? ex.name : undefined,
          rep_target:
            metricMeta?.needsReps && goalForm.rep_target ? Number(goalForm.rep_target) : undefined,
          start_value:
            (goalCurrent === null || editingGoalId !== null) && goalForm.start_value !== ""
              ? Number(goalForm.start_value)
              : undefined,
          start_date: goalForm.start_date || undefined,
          target_value: goalForm.target_value !== "" ? Number(goalForm.target_value) : undefined,
          range_low: hasRange ? Number(goalForm.range_low) : undefined,
          range_high: hasRange ? Number(goalForm.range_high) : undefined,
          tolerance_percent: goalForm.tolerance_percent !== "" ? Number(goalForm.tolerance_percent) : undefined,
          unit: goalForm.unit || undefined,
          target_date: targetDate,
          notes: goalForm.notes.trim() || undefined,
        });
        resetGoalForm();
      }
      await loadGoals();
      await onChanged();
    } catch (err) {
      setGoalsError(err);
    } finally {
      setGoalBusy(false);
    }
  }

  async function setGoalStatus(goal: ClientGoal, status: "completed" | "abandoned") {
    setGoalBusy(true);
    setGoalsError(null);
    try {
      await updateClientGoal(workspaceId, clientId, goal.id, { status });
      await loadGoals();
    } catch (err) {
      setGoalsError(err);
    } finally {
      setGoalBusy(false);
    }
  }

  async function removeGoal(goal: ClientGoal) {
    if (!window.confirm("Delete goal \"" + goal.title + "\"?")) return;
    setGoalBusy(true);
    setGoalsError(null);
    try {
      await deleteClientGoal(workspaceId, clientId, goal.id);
      await loadGoals();
      await onChanged();
    } catch (err) {
      setGoalsError(err);
    } finally {
      setGoalBusy(false);
    }
  }


  return (
      <div className="card dashboard-card">
        <div className="dashboard-card-head">
          <h3 className="section-title">Goals</h3>
          <button
            type="button"
            className="btn small primary"
            onClick={() => {
              if (showGoalForm) resetGoalForm();
              else {
                setEditingGoalId(null);
                setShowGoalForm(true);
              }
            }}
          >
            {showGoalForm ? "Cancel" : "Add goal"}
          </button>
        </div>
        {goalsError !== null && <p className="error-text">{errorMessage(goalsError)}</p>}
        {showGoalForm && (
          <form className="client-profile-form" onSubmit={(e) => void addGoal(e)}>
            <label className="small profile-wide">Title
              <input className="input" placeholder="e.g. Bench 5RM 185 lb" value={goalForm.title} onChange={(e) => setGoalForm({ ...goalForm, title: e.target.value })} />
            </label>
            {editingGoalId !== null && (
              <p className="muted small profile-wide">Editing goal “{goalForm.title}” — metric/exercise stay fixed.</p>
            )}
            <label className="small">Metric
              <select className="input" disabled={editingGoalId !== null} value={goalForm.metric_type} onChange={(e) => setGoalForm({ ...goalForm, metric_type: e.target.value })}>
                {GOAL_METRIC_OPTIONS.map((m) => (
                  <option key={m.value} value={m.value}>{m.label}</option>
                ))}
              </select>
            </label>
            {goalMetricMeta?.exercise && (
              <label className="small">Exercise
                <select className="input" disabled={editingGoalId !== null} value={goalForm.exercise_id} onChange={(e) => setGoalForm({ ...goalForm, exercise_id: e.target.value })}>
                  <option value="">Choose exercise…</option>
                  {exercises.map((ex) => (
                    <option key={ex.id} value={ex.id}>{ex.name}</option>
                  ))}
                </select>
              </label>
            )}
            {goalMetricMeta?.needsReps && (
              <label className="small">Rep target (nRM)
                <input className="input" type="number" min={1} max={20} value={goalForm.rep_target} onChange={(e) => setGoalForm({ ...goalForm, rep_target: e.target.value })} />
              </label>
            )}
            <label className="small">Target value
              <input className="input" type="number" step="0.1" placeholder="single value (or use range)" value={goalForm.target_value} onChange={(e) => setGoalForm({ ...goalForm, target_value: e.target.value })} />
            </label>
            <label className="small">Range low (optional)
              <input className="input" type="number" step="0.1" value={goalForm.range_low} onChange={(e) => setGoalForm({ ...goalForm, range_low: e.target.value })} />
            </label>
            <label className="small">Range high (optional)
              <input className="input" type="number" step="0.1" value={goalForm.range_high} onChange={(e) => setGoalForm({ ...goalForm, range_high: e.target.value })} />
            </label>
            <label className="small">Pace tolerance %
              <input className="input" type="number" min={0} max={100} step={1} value={goalForm.tolerance_percent} onChange={(e) => setGoalForm({ ...goalForm, tolerance_percent: e.target.value })} />
            </label>
            <label className="small">Unit
              <select className="input" value={goalForm.unit} onChange={(e) => setGoalForm({ ...goalForm, unit: e.target.value })}>
                <option value="lb">lb</option>
                <option value="kg">kg</option>
                <option value="%">%</option>
                <option value="reps">reps</option>
              </select>
            </label>
            <label className="small">Target timing
              <select className="input" value={goalForm.target_mode} onChange={(e) => setGoalForm({ ...goalForm, target_mode: e.target.value as "relative" | "custom" })}>
                <option value="relative">Relative from today</option>
                <option value="custom">Specific date</option>
              </select>
            </label>
            {goalForm.target_mode === "relative" ? (
              <>
                <label className="small">In
                  <input className="input" type="number" min={1} value={goalForm.target_n} onChange={(e) => setGoalForm({ ...goalForm, target_n: e.target.value })} />
                </label>
                <label className="small">Unit
                  <select className="input" value={goalForm.target_unit} onChange={(e) => setGoalForm({ ...goalForm, target_unit: e.target.value as "weeks" | "months" | "years" })}>
                    <option value="weeks">weeks</option>
                    <option value="months">months</option>
                    <option value="years">years</option>
                  </select>
                </label>
                <p className="muted small profile-wide">
                  Target date: {addRelativeDateIso(Number(goalForm.target_n), goalForm.target_unit)}
                </p>
              </>
            ) : (
              <label className="small">Target date
                <input className="input" type="date" value={goalForm.target_date} onChange={(e) => setGoalForm({ ...goalForm, target_date: e.target.value })} />
              </label>
            )}
            {goalMetricMeta?.exercise && goalExercise && goalForm.metric_type !== "custom" && goalCurrent !== undefined && (
              <div className="profile-wide goal-baseline-box">
                {goalCurrent !== null ? (
                  <p className="small">
                    Current value: <strong>{goalCurrent} {goalForm.unit}</strong> — this will be saved as the goal baseline.
                  </p>
                ) : (
                  <>
                    <p className="small">
                      No history yet for <strong>{goalExercise.name}</strong> ({goalMetricMeta.label}). Log a baseline set now, or enter a baseline value below before saving.
                    </p>
                    <div className="goal-baseline-set">
                      <input className="input" type="number" step="0.5" placeholder={`Weight (${goalForm.unit})`} value={baselineWeight} onChange={(e) => setBaselineWeight(e.target.value)} />
                      <input className="input" type="number" placeholder="Reps" value={baselineReps} onChange={(e) => setBaselineReps(e.target.value)} />
                      <button type="button" className="btn small" disabled={baselineBusy || !baselineWeight || !baselineReps} onClick={(e) => void logBaselineSet(e as unknown as FormEvent)}>
                        {baselineBusy ? "Saving…" : "Log baseline set"}
                      </button>
                    </div>
                    {baselineMsg && <p className="small muted">{baselineMsg}</p>}
                  </>
                )}
              </div>
            )}
            {goalForm.metric_type !== "custom" && (goalCurrent === null || editingGoalId !== null) && (
              <label className="small">Baseline value (required)
                <input className="input" type="number" step="0.1" value={goalForm.start_value} onChange={(e) => setGoalForm({ ...goalForm, start_value: e.target.value })} />
              </label>
            )}
            <label className="small">Baseline date
              <input className="input" type="date" value={goalForm.start_date} onChange={(e) => setGoalForm({ ...goalForm, start_date: e.target.value })} />
            </label>
            <label className="small profile-wide">Notes
              <input className="input" value={goalForm.notes} onChange={(e) => setGoalForm({ ...goalForm, notes: e.target.value })} />
            </label>
            <button type="submit" className="btn primary" disabled={goalBusy}>
              {goalBusy ? "Saving…" : editingGoalId !== null ? "Save changes" : "Save goal"}
            </button>
          </form>
        )}
        {goals.length === 0 ? (
          <p className="muted small">No goals yet. Add a goal to track progress against the client's training.</p>
        ) : (
          <div className="goals-list">
            {goals.map((g) => (
              <div key={g.id} className="goal-row">
                <GoalProgressView goal={g} coach />
                <RowMenu label="Goal actions">
                  {g.status === "active" && (
                    <>
                      <button type="button" className="row-menu-item" disabled={goalBusy} onClick={() => void setGoalStatus(g, "completed")}>
                        Mark completed
                      </button>
                      <button type="button" className="row-menu-item" disabled={goalBusy} onClick={() => void setGoalStatus(g, "abandoned")}>
                        Abandon goal
                      </button>
                    </>
                  )}
                  {g.status !== "active" && (
                    <button type="button" className="row-menu-item" disabled={goalBusy} onClick={() => void setGoalStatus(g, "completed")}>
                      Mark completed
                    </button>
                  )}
                  <button type="button" className="row-menu-item" disabled={goalBusy} onClick={() => startEditGoal(g)}>
                    Edit goal
                  </button>
                  <button type="button" className="row-menu-item danger" disabled={goalBusy} onClick={() => void removeGoal(g)}>
                    Delete goal
                  </button>
                </RowMenu>
              </div>
            ))}
          </div>
        )}
      </div>
  );
}

function ClientOverviewPanel({
  trainerId,
  workspaceId,
  clientId,
  client,
  sessions,
  onOpenReview,
  onChanged,
}: {
  trainerId: number;
  workspaceId: number;
  clientId: number;
  client: RosterClient | null;
  sessions: SessionSummary[];
  onOpenReview: (sessionId: number) => void;
  onChanged: () => Promise<void>;
}) {
  const [profile, setProfile] = useState<ClientProfile | null>(null);
  const [editing, setEditing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const profileDraftKey = `gymnote:draft:client-profile:v1:${workspaceId}:${clientId}`;
  const [form, setForm] = useDraftState(profileDraftKey, {
    phone: "",
    date_of_birth: "",
    address: "",
    emergency_contact_name: "",
    emergency_contact_phone: "",
    tags: "",
  });

  const loadProfile = useCallback(async () => {
    try {
      const p = await getClientProfile(workspaceId, clientId);
      setProfile(p);
      let hasDraft = false;
      try {
        hasDraft = localStorage.getItem(profileDraftKey) !== null;
      } catch {
        hasDraft = false;
      }
      if (!hasDraft) {
        setForm({
          phone: p.phone ?? "",
          date_of_birth: p.date_of_birth ?? "",
          address: p.address ?? "",
          emergency_contact_name: p.emergency_contact_name ?? "",
          emergency_contact_phone: p.emergency_contact_phone ?? "",
          tags: p.tags ?? "",
        });
      }
      setError(null);
    } catch (err) {
      setError(err);
    }
  }, [workspaceId, clientId]);

  useEffect(() => {
    void loadProfile();
  }, [loadProfile]);

  async function save(e: FormEvent) {
    e.preventDefault();
    setSaving(true);
    setError(null);
    try {
      const p = await updateClientProfile(workspaceId, clientId, form);
      setProfile(p);
      setEditing(false);
      await onChanged();
    } catch (err) {
      setError(err);
    } finally {
      setSaving(false);
    }
  }

  const tags = (profile?.tags ?? "").split(",").map((t) => t.trim()).filter(Boolean);

  return (
    <div className="client-overview-panel">
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      <div className="stats-grid">
        <div className="card stat">
          <span className="stat-value">{client?.sessions_this_week ?? 0}</span>
          <span className="muted small">Sessions this week</span>
        </div>
        <div className="card stat">
          <span className="stat-value">{client?.total_sessions ?? sessions.length}</span>
          <span className="muted small">Total sessions</span>
        </div>
        <div className="card stat">
          <span className="stat-value">{client?.unreviewed_sessions ?? 0}</span>
          <span className="muted small">Needs review</span>
        </div>
        <div className="card stat">
          <span className="stat-value">
            {client?.last_session_date ? formatShortDate(client.last_session_date) : "—"}
          </span>
          <span className="muted small">Last workout</span>
        </div>
      </div>

      <div className="card dashboard-card">
        <div className="dashboard-card-head">
          <h3 className="section-title">Personal details</h3>
          <button type="button" className="btn small primary" onClick={() => setEditing((v) => !v)}>
            {editing ? "Cancel" : "Edit details"}
          </button>
        </div>
        {profile && !editing && (
          <div className="profile-details-grid">
            <span><span className="muted small">Email</span><br />{profile.email}</span>
            <span><span className="muted small">Phone</span><br />{profile.phone || "—"}</span>
            <span><span className="muted small">Joined</span><br />{formatShortDate(profile.joined_at.slice(0, 10))}</span>
            <span><span className="muted small">Date of birth</span><br />{profile.date_of_birth || "—"}</span>
            <span><span className="muted small">Address</span><br />{profile.address || "—"}</span>
            <span>
              <span className="muted small">Emergency contact</span><br />
              {profile.emergency_contact_name || "—"}
              {profile.emergency_contact_phone ? ` · ${profile.emergency_contact_phone}` : ""}
            </span>
            <span className="profile-wide">
              <span className="muted small">Tags</span>
              <span className="profile-tag-list">
                {tags.length > 0 ? tags.map((t) => <span className="badge tag-badge" key={t} style={tagStyle(t)}>{t}</span>) : "—"}
              </span>
            </span>
          </div>
        )}
        {editing && (
          <form className="client-profile-form" onSubmit={(e) => void save(e)}>
            <label className="small">Phone<input className="input" type="tel" value={form.phone} onChange={(e) => setForm({ ...form, phone: e.target.value })} /></label>
            <label className="small">Date of birth<input className="input" type="date" value={form.date_of_birth} onChange={(e) => setForm({ ...form, date_of_birth: e.target.value })} /></label>
            <label className="small">Address<input className="input" value={form.address} onChange={(e) => setForm({ ...form, address: e.target.value })} /></label>
            <label className="small">Emergency contact name<input className="input" value={form.emergency_contact_name} onChange={(e) => setForm({ ...form, emergency_contact_name: e.target.value })} /></label>
            <label className="small">Emergency contact phone<input className="input" value={form.emergency_contact_phone} onChange={(e) => setForm({ ...form, emergency_contact_phone: e.target.value })} /></label>
            <label className="small profile-wide">Tags (comma-separated)<input className="input" placeholder="e.g. strength, morning, beginner" value={form.tags} onChange={(e) => setForm({ ...form, tags: e.target.value })} /></label>
            <button type="submit" className="btn primary" disabled={saving}>{saving ? "Saving…" : "Save details"}</button>
          </form>
        )}
      </div>

      <ClientSchedulePanel trainerId={trainerId} clientId={clientId} />


      <div className="card dashboard-card">
        <h3 className="section-title">Recent sessions</h3>
        <ul className="history-list">
          {sessions.slice(0, 5).map((s) => (
            <li key={s.id}>
              <button type="button" className="history-item" onClick={() => onOpenReview(s.id)}>
                <span><strong>{s.title}</strong><span className="muted small"> · {formatDayLong(s.session_date)}</span></span>
                <span className="coach-link-actions">
                  {sessionStatusBadge(s)}
                  <span className="muted small">→</span>
                </span>
              </button>
            </li>
          ))}
          {sessions.length === 0 && <li className="muted small">No sessions logged yet.</li>}
        </ul>
      </div>
    </div>
  );
}

function ClientGrowthPanel({
  workspaceId,
  clientId,
  defaultUnit,
  sessions,
}: {
  workspaceId: number;
  clientId: number;
  defaultUnit: WeightUnit;
  sessions: SessionSummary[];
}) {
  const [metrics, setMetrics] = useState<BodyMetric[]>([]);
  const [dexaScans, setDexaScans] = useState<DexaScan[]>([]);
  const [photos, setPhotos] = useState<ProgressPhoto[]>([]);
  const [goals, setGoals] = useState<ClientGoal[]>([]);
  const [error, setError] = useState<unknown>(null);
  const [metricForm, setMetricForm] = useDraftState(
    `gymnote:draft:client-metric:v1:${workspaceId}:${clientId}`,
    {
      recorded_on: todayIso(),
      weight: "",
      body_fat: "",
      notes: "",
    },
  );
  const [photoDraft, setPhotoDraft] = useDraftState(
    `gymnote:draft:client-photo:v1:${workspaceId}:${clientId}`,
    {
      date: todayIso(),
      notes: "",
    },
  );
  const photoDate = photoDraft.date;
  const photoNotes = photoDraft.notes;
  const [uploading, setUploading] = useState(false);
  const [bodyMetric, setBodyMetric] = useState<BodyMetricKey>("weight");
  const [bodyShowRaw, setBodyShowRaw] = useState(true);
  const [period, setPeriod] = useState<StatsPeriod>("all");
  const [customStart, setCustomStart] = useState<string>(() => shiftIsoDate(todayIso(), -89));
  const [customEnd, setCustomEnd] = useState<string>(() => todayIso());
  const bodyToday = todayIso();
  const bodyStartDate =
    period === "week"
      ? shiftIsoDate(bodyToday, -6)
      : period === "month"
        ? shiftIsoDate(bodyToday, -29)
        : period === "year"
          ? shiftIsoDate(bodyToday, -364)
          : period === "custom"
            ? customStart || "1970-01-01"
            : "1970-01-01";
  const bodyEndDate = period === "custom" ? customEnd || bodyToday : bodyToday;
  const bodyPeriodLabel =
    period === "all"
      ? "All time"
      : period === "week"
        ? "Last 7 days"
        : period === "month"
          ? "Last 30 days"
          : period === "year"
            ? "Last 12 months"
            : `${customStart || "Start"} – ${customEnd || "Today"}`;
  const bodyGoal = useMemo(() => {
    const type =
      bodyMetric === "weight" ? "body_weight" : bodyMetric === "body_fat" ? "body_fat" : bodyMetric;
    return goals.find((g) => g.status === "active" && g.metric_type === type) ?? null;
  }, [goals, bodyMetric]);
  const bodyGoalMetrics = useMemo(
    () =>
      goals
        .filter((g) => g.status === "active")
        .map((g) => {
          if (g.metric_type === "body_weight") return "weight" as BodyMetricKey;
          if (g.metric_type === "body_fat") return "body_fat" as BodyMetricKey;
          if (
            g.metric_type === "dexa_lean_mass" ||
            g.metric_type === "dexa_fat_mass" ||
            g.metric_type === "dexa_vat" ||
            g.metric_type === "dexa_bone_density"
          ) {
            return g.metric_type as BodyMetricKey;
          }
          return null;
        })
        .filter((m): m is BodyMetricKey => m !== null),
    [goals],
  );

  const load = useCallback(async () => {
    try {
      const [m, p, g, dx] = await Promise.all([
        listBodyMetrics(workspaceId, clientId),
        listProgressPhotos(workspaceId, clientId),
        listClientGoals(workspaceId, clientId),
        listClientDexaScans(workspaceId, clientId).catch(() => []),
      ]);
      setMetrics(Array.isArray(m) ? m : []);
      setPhotos(Array.isArray(p) ? p : []);
      setGoals(Array.isArray(g) ? g : []);
      setDexaScans(Array.isArray(dx) ? dx : []);
      setError(null);
    } catch (err) {
      setError(err);
    }
  }, [workspaceId, clientId]);

  useEffect(() => {
    void load();
  }, [load]);

  async function addMetric(e: FormEvent) {
    e.preventDefault();
    if (!metricForm.weight && !metricForm.body_fat && !metricForm.notes.trim()) return;
    try {
      await createBodyMetric(workspaceId, clientId, {
        recorded_on: metricForm.recorded_on || undefined,
        weight: metricForm.weight ? Number(metricForm.weight) : undefined,
        weight_unit: defaultUnit,
        body_fat: metricForm.body_fat ? Number(metricForm.body_fat) : undefined,
        notes: metricForm.notes.trim() || undefined,
      });
      setMetricForm({ recorded_on: todayIso(), weight: "", body_fat: "", notes: "" });
      await load();
    } catch (err) {
      setError(err);
    }
  }

  async function addPhoto(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const file = e.currentTarget.elements.namedItem("photo") as HTMLInputElement | null;
    const f = file?.files?.[0];
    if (!f) return;
    setUploading(true);
    setError(null);
    try {
      await uploadProgressPhoto(workspaceId, clientId, f, {
        taken_on: photoDate || undefined,
        notes: photoNotes.trim() || undefined,
      });
      setPhotoDraft({ date: todayIso(), notes: "" });
      if (file) file.value = "";
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setUploading(false);
    }
  }

  return (
    <div className="client-growth-panel">
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      <HistoryScreen
        userId={clientId}
        clientId={clientId}
        workspaceId={workspaceId}
        unit={defaultUnit}
        sessions={sessions}
        goals={goals}
        controlledPeriod={{ period, setPeriod, customStart, setCustomStart, customEnd, setCustomEnd }}
      />

      <ClientBodyTrendsChart
        metrics={metrics}
        dexaScans={dexaScans}
        metric={bodyMetric}
        unit={defaultUnit}
        startDate={bodyStartDate}
        endDate={bodyEndDate}
        goal={bodyGoal}
        showRaw={bodyShowRaw}
        periodLabel={bodyPeriodLabel}
        goalMetrics={bodyGoalMetrics}
        onMetricChange={setBodyMetric}
        onShowRawChange={setBodyShowRaw}
        coach
      />

      <div className="card dashboard-card">
        <h3 className="section-title">Body metrics</h3>
        <form className="client-metric-form" onSubmit={(e) => void addMetric(e)}>
          <input className="input" type="date" value={metricForm.recorded_on} onChange={(e) => setMetricForm({ ...metricForm, recorded_on: e.target.value })} aria-label="Metric date" />
          <input className="input" type="number" step="0.1" placeholder={`Weight (${defaultUnit})`} value={metricForm.weight} onChange={(e) => setMetricForm({ ...metricForm, weight: e.target.value })} />
          <input className="input" type="number" step="0.1" placeholder="Body fat %" value={metricForm.body_fat} onChange={(e) => setMetricForm({ ...metricForm, body_fat: e.target.value })} />
          <input className="input" placeholder="Notes" value={metricForm.notes} onChange={(e) => setMetricForm({ ...metricForm, notes: e.target.value })} />
          <button type="submit" className="btn small primary">Add metric</button>
        </form>
        {metrics.length === 0 ? (
          <p className="muted small">No measurements recorded yet.</p>
        ) : (
          <ul className="history-list">
            {metrics.map((m) => (
              <li key={m.id} className="dashboard-session-row">
                <span>
                  <strong>{formatShortDate(m.recorded_on)}</strong>
                  <span className="muted small">
                    {m.weight !== null ? ` · ${m.weight} ${m.weight_unit}` : ""}
                    {m.body_fat !== null ? ` · ${m.body_fat}% body fat` : ""}
                    {m.notes ? ` · ${m.notes}` : ""}
                  </span>
                </span>
                <RowMenu label="Metric actions">
                  <button type="button" className="row-menu-item danger" onClick={() => void deleteBodyMetric(workspaceId, clientId, m.id).then(load).catch(setError)}>
                    Delete metric
                  </button>
                </RowMenu>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="card dashboard-card">
        <h3 className="section-title">DEXA scans</h3>
        {dexaScans.length === 0 ? (
          <p className="muted small">No DEXA scans imported yet (client can import CSV from Progress → Body).</p>
        ) : (
          <ul className="history-list">
            {dexaScans.map((sc) => (
              <li key={sc.id} className="dashboard-session-row dexa-scan-row">
                <span>
                  <strong>{formatShortDate(sc.scan_date)}</strong>
                  <span className="muted small">
                    {sc.weight !== null ? ` · ${formatNumber(sc.weight)} ${sc.mass_unit}` : ""}
                    {sc.body_fat_pct !== null ? ` · BF ${formatNumber(sc.body_fat_pct)}%` : ""}
                    {sc.lean_mass !== null ? ` · Lean ${formatNumber(sc.lean_mass)} ${sc.mass_unit}` : ""}
                    {sc.fat_mass !== null ? ` · Fat ${formatNumber(sc.fat_mass)} ${sc.mass_unit}` : ""}
                    {sc.visceral_fat !== null ? ` · VAT ${formatNumber(sc.visceral_fat)}` : ""}
                    {sc.bone_density !== null ? ` · BMD ${formatNumber(sc.bone_density)}` : ""}
                  </span>
                </span>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="card dashboard-card">
        <h3 className="section-title">Progress photos</h3>
        <form className="client-metric-form" onSubmit={(e) => void addPhoto(e)}>
          <input className="input" type="date" value={photoDate} onChange={(e) => setPhotoDraft({ ...photoDraft, date: e.target.value })} aria-label="Photo date" />
          <input className="input" placeholder="Notes" value={photoNotes} onChange={(e) => setPhotoDraft({ ...photoDraft, notes: e.target.value })} />
          <input className="input" type="file" name="photo" accept="image/jpeg,image/png,image/webp" aria-label="Progress photo" />
          <button type="submit" className="btn small primary" disabled={uploading}>{uploading ? "Uploading…" : "Upload photo"}</button>
        </form>
        {photos.length === 0 ? (
          <p className="muted small">No progress photos yet.</p>
        ) : (
          <div className="progress-photo-grid">
            {photos.map((p) => (
              <figure key={p.id} className="progress-photo">
                <img src={progressPhotoUrl(workspaceId, clientId, p.id)} alt={`Progress ${p.taken_on}`} loading="lazy" />
                <figcaption>
                  <span className="small">{formatShortDate(p.taken_on)}{p.notes ? ` · ${p.notes}` : ""}</span>
                  <RowMenu label="Photo actions">
                    <button type="button" className="row-menu-item danger" onClick={() => void deleteProgressPhoto(workspaceId, clientId, p.id).then(load).catch(setError)}>
                      Delete photo
                    </button>
                  </RowMenu>
                </figcaption>
              </figure>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

function ClientNotesPanel({
  workspaceId,
  clientId,
  sessions = [],
  onOpenReview,
}: {
  workspaceId: number;
  clientId: number;
  sessions?: SessionSummary[];
  onOpenReview?: (sessionId: number) => void;
}) {
  const [notes, setNotes] = useState<ClientNote[]>([]);
  const [text, setText] = useDraftState<string>(
    `gymnote:draft:client-note:v1:${workspaceId}:${clientId}`,
    "",
  );
  const [sessionId, setSessionId] = useState<string>("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);

  const load = useCallback(async () => {
    try {
      const rows = await listClientNotes(workspaceId, clientId);
      setNotes(Array.isArray(rows) ? rows : []);
      setError(null);
    } catch (err) {
      setError(err);
    }
  }, [workspaceId, clientId]);

  useEffect(() => {
    void load();
  }, [load]);

  async function add(e: FormEvent) {
    e.preventDefault();
    if (!text.trim()) return;
    setBusy(true);
    setError(null);
    try {
      await createClientNote(
        workspaceId,
        clientId,
        text.trim(),
        sessionId ? Number(sessionId) : undefined,
      );
      setText("");
      setSessionId("");
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="card dashboard-card">
      <h3 className="section-title">Private trainer notes</h3>
      <p className="muted small">Only visible to coaches in this workspace — never shown to the client.</p>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      <form className="feedback-form" onSubmit={(e) => void add(e)}>
        <select
          className="input"
          value={sessionId}
          onChange={(e) => setSessionId(e.target.value)}
          aria-label="Link note to session"
        >
          <option value="">No linked session</option>
          {[...sessions]
            .sort((a, b) => (a.session_date < b.session_date ? 1 : a.session_date > b.session_date ? -1 : 0))
            .map((s) => (
              <option key={s.id} value={s.id}>
                {formatShortDate(s.session_date)} · {s.title}
              </option>
            ))}
        </select>
        <textarea rows={3} placeholder="Add a private note about this client…" value={text} onChange={(e) => setText(e.target.value)} />
        <button type="submit" className="btn small primary" disabled={busy || !text.trim()}>
          {busy ? "Saving…" : "Add note"}
        </button>
      </form>
      {notes.length === 0 ? (
        <p className="muted small">No trainer notes yet.</p>
      ) : (
        <ul className="history-list">
          {notes.map((n) => {
            let targetSessionId = n.session_id;
            if (targetSessionId == null) {
              const noteDay = Date.parse(n.created_at.slice(0, 10) + "T00:00:00");
              let best: SessionSummary | null = null;
              let bestDiff = Infinity;
              for (const s of sessions) {
                const day = Date.parse(s.session_date + "T00:00:00");
                const diff = Math.abs(day - noteDay) / 86400000;
                if (Number.isFinite(diff) && diff < bestDiff) {
                  bestDiff = diff;
                  best = s;
                }
              }
              if (best && bestDiff <= 7) targetSessionId = best.id;
            }
            const canOpen = targetSessionId != null && onOpenReview != null;
            return (
              <li key={n.id} className="client-note-item">
                <button
                  type="button"
                  className={"client-note-main" + (canOpen ? "" : " disabled")}
                  disabled={!canOpen}
                  onClick={() => {
                    if (canOpen && targetSessionId != null) onOpenReview?.(targetSessionId);
                  }}
                  title={canOpen ? "Open linked session" : "No linked session"}
                >
                  <div className="muted small">
                    <strong>{n.author_name}</strong> · {n.created_at}
                    {n.session_id != null ? " · linked session" : ""}
                  </div>
                  <p>{n.body}</p>
                </button>
                <RowMenu label="Note actions">
                  <button type="button" className="row-menu-item danger" onClick={() => void deleteClientNote(workspaceId, clientId, n.id).then(load).catch(setError)}>
                    Delete note
                  </button>
                </RowMenu>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

function ClientReportsPanel({ workspaceId, clientId }: { workspaceId: number; clientId: number }) {
  const [reportDraft, setReportDraft] = useDraftState(
    `gymnote:draft:client-report:v1:${workspaceId}:${clientId}`,
    {
      startDate: shiftIsoDate(todayIso(), -30),
      endDate: todayIso(),
    },
  );
  const startDate = reportDraft.startDate;
  const endDate = reportDraft.endDate;
  const setStartDate = (v: string) => setReportDraft((d) => ({ ...d, startDate: v }));
  const setEndDate = (v: string) => setReportDraft((d) => ({ ...d, endDate: v }));
  const [report, setReport] = useState<ClientReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);

  async function generate() {
    setBusy(true);
    setError(null);
    try {
      setReport(await getClientReport(workspaceId, clientId, { start_date: startDate, end_date: endDate }));
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  function reportHtml(r: ClientReport): string {
    const grades = Object.entries(r.grades ?? {}).map(([k, v]) => `${k}: ${v}`).join(", ");
    return `<!doctype html><html><head><meta charset="utf-8"><title>Progress Report — ${r.client_name}</title>
<style>body{font-family:system-ui,sans-serif;max-width:720px;margin:32px auto;padding:0 16px;color:#1c2430}h1{font-size:1.5rem}h2{font-size:1rem;text-transform:uppercase;color:#6b7280;margin-top:24px}table{border-collapse:collapse;width:100%}td{padding:6px 8px;border-bottom:1px solid #e3e6ea}</style>
</head><body>
<h1>Progress Report — ${r.client_name}</h1>
<p>${r.client_email} · ${r.start_date} to ${r.end_date}</p>
<h2>Goals</h2><p>${r.goals || "—"}</p>
<h2>Training summary</h2><table>
<tr><td>Sessions logged</td><td>${r.sessions_logged}</td></tr>
<tr><td>Finished sessions</td><td>${r.finished_sessions}</td></tr>
<tr><td>Reviewed sessions</td><td>${r.reviewed_sessions}</td></tr>
<tr><td>Completed sets</td><td>${r.completed_sets}</td></tr>
<tr><td>Total volume</td><td>${r.total_volume} ${r.volume_unit}</td></tr>
<tr><td>Assignments completed</td><td>${r.assignments_completed} / ${r.assignments_total}</td></tr>
<tr><td>Session grades</td><td>${grades || "—"}</td></tr>
</table>
<h2>Recent measurements</h2>
${
  r.recent_metrics.length === 0
    ? "<p>—</p>"
    : `<table>${r.recent_metrics.map((m) => `<tr><td>${m.recorded_on}</td><td>${m.weight !== null ? `${m.weight} ${m.weight_unit}` : ""}</td><td>${m.body_fat !== null ? `${m.body_fat}%` : ""}</td><td>${m.notes ?? ""}</td></tr>`).join("")}</table>`
}
</body></html>`;
  }

  function downloadReport() {
    if (!report) return;
    const blob = new Blob([reportHtml(report)], { type: "text/html" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `progress-report-${report.client_name.replace(/\s+/g, "-").toLowerCase()}-${report.start_date}-to-${report.end_date}.html`;
    a.click();
    URL.revokeObjectURL(url);
  }

  function printReport() {
    if (!report) return;
    const w = window.open("", "_blank");
    if (!w) return;
    w.document.write(reportHtml(report));
    w.document.close();
    w.focus();
    w.print();
  }

  return (
    <div className="card dashboard-card">
      <h3 className="section-title">Progress report</h3>
      <div className="client-report-controls">
        <label className="small">From<input className="input" type="date" value={startDate} onChange={(e) => setStartDate(e.target.value)} /></label>
        <label className="small">To<input className="input" type="date" value={endDate} onChange={(e) => setEndDate(e.target.value)} /></label>
        <button type="button" className="btn primary" disabled={busy} onClick={() => void generate()}>
          {busy ? "Generating…" : "Generate report"}
        </button>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {report && (
        <div className="client-report">
          <p><strong>{report.client_name}</strong> · {report.start_date} → {report.end_date}</p>
          {report.goals && <p className="small"><strong>Goals:</strong> {report.goals}</p>}
          <div className="stats-grid">
            <div className="card stat"><span className="stat-value">{report.sessions_logged}</span><span className="muted small">Sessions logged</span></div>
            <div className="card stat"><span className="stat-value">{report.finished_sessions}</span><span className="muted small">Finished</span></div>
            <div className="card stat"><span className="stat-value">{report.reviewed_sessions}</span><span className="muted small">Reviewed</span></div>
            <div className="card stat"><span className="stat-value">{report.completed_sets}</span><span className="muted small">Completed sets</span></div>
            <div className="card stat"><span className="stat-value">{report.total_volume}</span><span className="muted small">Volume ({report.volume_unit})</span></div>
            <div className="card stat"><span className="stat-value">{report.assignments_completed}/{report.assignments_total}</span><span className="muted small">Assignments</span></div>
          </div>
          <p className="small muted">
            Grades: {Object.entries(report.grades).map(([k, v]) => `${k.replace("_", " ")} ${v}`).join(" · ") || "—"}
          </p>
          <div className="survey-actions">
            <button type="button" className="btn small primary" onClick={downloadReport}>Download report</button>
            <button type="button" className="btn small" onClick={printReport}>Print</button>
          </div>
        </div>
      )}
    </div>
  );
}

function downloadInvoiceFile(html: string, filename: string) {
  const blob = new Blob([html], { type: "text/html;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function InvoiceDetailPage({
  invoiceId,
  mode,
  onBack,
  onChanged,
}: {
  invoiceId: number;
  mode: "client" | "trainer";
  onBack: () => void;
  onChanged: () => void;
}) {
  const [detail, setDetail] = useState<InvoiceDetail | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [payAmount, setPayAmount] = useState("");
  const [payMethod, setPayMethod] = useState<"cash" | "etransfer" | "other">("cash");
  const [payNote, setPayNote] = useState("");
  const [payAt, setPayAt] = useState(nowLocalDateTimeInput);

  const load = useCallback(async () => {
    try {
      const d = await getInvoiceDetail(invoiceId);
      setDetail(d);
      setError(null);
      const balance = Math.max(d.amount_cents - d.amount_paid_cents, 0);
      setPayAmount((balance / 100).toFixed(2));
    } catch (err) {
      setError(err);
    }
  }, [invoiceId]);

  useEffect(() => {
    void load();
  }, [load]);

  const money = (cents: number, cur?: string) =>
    (cents / 100).toLocaleString(undefined, {
      style: "currency",
      currency: (cur ?? detail?.currency ?? "USD").toUpperCase(),
    });

  async function download() {
    if (!detail) return;
    try {
      const html = await fetchInvoiceHtml(detail.id);
      downloadInvoiceFile(html, `invoice-${detail.invoice_number ?? detail.id}.html`);
    } catch (err) {
      setError(err);
    }
  }

  function printInvoice() {
    if (!detail) {
      window.print();
      return;
    }
    void (async () => {
      try {
        const html = await fetchInvoiceHtml(detail.id);
        const iframe = document.createElement("iframe");
        iframe.setAttribute("aria-hidden", "true");
        iframe.style.position = "fixed";
        iframe.style.right = "0";
        iframe.style.bottom = "0";
        iframe.style.width = "0";
        iframe.style.height = "0";
        iframe.style.border = "0";
        iframe.srcdoc = html;
        iframe.onload = () => {
          window.setTimeout(() => {
            const win = iframe.contentWindow;
            if (!win) {
              iframe.remove();
              window.print();
              return;
            }
            win.focus();
            win.print();
            window.setTimeout(() => iframe.remove(), 1000);
          }, 150);
        };
        document.body.appendChild(iframe);
      } catch {
        window.print();
      }
    })();
  }

  async function recordPayment(e: FormEvent) {
    e.preventDefault();
    if (!detail) return;
    const amount = Number(payAmount);
    if (!Number.isFinite(amount) || amount <= 0) {
      setError(new Error("Enter a positive amount."));
      return;
    }
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      await recordClientManualPayment({
        client_id: detail.client_id,
        invoice_id: detail.id,
        amount_cents: Math.round(amount * 100),
        method: payMethod,
        ...(payNote.trim() ? { note: payNote.trim() } : {}),
        ...(payAt ? { paid_at: payAt } : {}),
      });
      setMessage("Payment recorded.");
      await load();
      onChanged();
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  const balance = detail ? Math.max(detail.amount_cents - detail.amount_paid_cents, 0) : 0;

  const taxLabel = detail?.tax_label?.trim() || "Tax";
  const taxConfigured = !!detail && (
    detail.tax_cents !== 0 ||
    detail.tax_rate_percent > 0 ||
    !!detail.tax_label?.trim()
  );
  const statusClass = detail
    ? `invoice-status ${detail.status.toLowerCase().replace(/\s+/g, "-")}`
    : "invoice-status";
  const fmtRate = (rate: number) => (Number.isInteger(rate) ? String(rate) : String(rate));
  const lineItems = detail
    ? detail.line_items.length > 0
      ? detail.line_items
      : [
          {
            id: 0,
            description: detail.description ?? detail.plan_name ?? "Coaching",
            quantity: 1,
            unit_amount_cents: detail.subtotal_cents,
            amount_cents: detail.subtotal_cents,
            kind: "ad_hoc",
          },
        ]
    : [];

  return (
    <section className="screen invoice-page">
      <div className="trainer-client-head">
        <button type="button" className="btn small" onClick={onBack}>
          ← Back
        </button>
        <h2 className="screen-title">{detail ? `Invoice ${detail.invoice_number ?? detail.id}` : "Invoice"}</h2>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {message && <p className="auth-ok">{message}</p>}
      {!detail && error === null && <p className="muted small">Loading invoice…</p>}
      {detail && (
        <>
          <div className="card invoice-doc invoice-print-area">
            <div className="invoice-doc-top">
              <div>
                <div className="invoice-doc-seller">{detail.trainer_name}</div>
                {detail.trainer_address && (
                  <div className="small invoice-multiline">{detail.trainer_address}</div>
                )}
                {(detail.trainer_email || detail.trainer_phone) && (
                  <div className="small">
                    {[detail.trainer_email, detail.trainer_phone].filter(Boolean).join(" · ")}
                  </div>
                )}
                {detail.tax_number && (
                  <div className="small muted">Tax no. {detail.tax_number}</div>
                )}
              </div>
              <div className="invoice-doc-title">
                <h1>Invoice</h1>
                <span className={statusClass}>{detail.status}</span>
              </div>
            </div>

            <div className="invoice-parties">
              <div>
                <div className="invoice-label">Bill to</div>
                <div className="invoice-party-name">{detail.client_name}</div>
                {(detail.client_email || detail.client_phone) && (
                  <div className="small">
                    {[detail.client_email, detail.client_phone].filter(Boolean).join(" · ")}
                  </div>
                )}
                {detail.client_address && (
                  <div className="small invoice-multiline">{detail.client_address}</div>
                )}
              </div>
              <div className="invoice-meta">
                <div>
                  <span>Invoice number</span>
                  <span>{detail.invoice_number ?? `INV-${String(detail.id).padStart(4, "0")}`}</span>
                </div>
                <div>
                  <span>Issue date</span>
                  <span>{formatDateTimeShort(detail.created_at)}</span>
                </div>
                <div>
                  <span>Due date</span>
                  <span>{detail.due_date ?? "—"}</span>
                </div>
                {detail.period_start && (
                  <div>
                    <span>Service period</span>
                    <span>
                      {detail.period_start}
                      {detail.period_end ? ` – ${detail.period_end}` : ""}
                    </span>
                  </div>
                )}
                {detail.paid_at && (
                  <div>
                    <span>Paid on</span>
                    <span>{formatDateTimeShort(detail.paid_at)}</span>
                  </div>
                )}
              </div>
            </div>

            {detail.description && <p className="small invoice-desc">{detail.description}</p>}

            <div className="invoice-line-items">
              <table>
                <thead>
                  <tr>
                    <th>Description</th>
                    <th className="num">Qty</th>
                    <th className="num">Unit price</th>
                    <th className="num">Tax</th>
                    <th className="num">Amount</th>
                  </tr>
                </thead>
                <tbody>
                  {lineItems.map((li) => (
                    <tr key={li.id}>
                      <td>{li.description}</td>
                      <td className="num">{li.quantity}</td>
                      <td className="num">{money(li.unit_amount_cents, detail.currency)}</td>
                      <td className="num">
                        {detail.tax_rate_percent > 0 && li.kind !== "discount" && li.amount_cents > 0
                          ? `${fmtRate(detail.tax_rate_percent)}%`
                          : "—"}
                      </td>
                      <td className="num">{money(li.amount_cents, detail.currency)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <div className="invoice-summary-wrap">
                <div className="invoice-totals">
                  <div>
                    <span>Subtotal</span>
                    <span>{money(detail.subtotal_cents, detail.currency)}</span>
                  </div>
                  {detail.discount_cents !== 0 && (
                    <div>
                      <span>Discount</span>
                      <span>-{money(detail.discount_cents, detail.currency)}</span>
                    </div>
                  )}
                  {taxConfigured && (
                    <div>
                      <span>
                        {taxLabel} ({fmtRate(detail.tax_rate_percent)}%,{" "}
                        {detail.tax_inclusive ? "included" : "added"})
                      </span>
                      <span>{money(detail.tax_cents, detail.currency)}</span>
                    </div>
                  )}
                  <div className="invoice-total-row">
                    <strong>Total</strong>
                    <strong>{money(detail.amount_cents, detail.currency)}</strong>
                  </div>
                  {detail.amount_paid_cents > 0 && (
                    <div>
                      <span>Amount paid</span>
                      <span>{money(detail.amount_paid_cents, detail.currency)}</span>
                    </div>
                  )}
                  <div className="invoice-balance-row">
                    <strong>Amount due</strong>
                    <strong>{money(balance, detail.currency)}</strong>
                  </div>
                </div>
              </div>
            </div>

            {detail.notes && (
              <div className="invoice-notes">
                <div className="invoice-label">Notes</div>
                <p className="small invoice-multiline">{detail.notes}</p>
              </div>
            )}

            <div className="invoice-payments">
              <div className="invoice-label">Payments applied</div>
              {detail.payments.length === 0 ? (
                <p className="muted small">No payments recorded yet.</p>
              ) : (
                <table className="invoice-payments-table">
                  <thead>
                    <tr>
                      <th>Date</th>
                      <th>Method</th>
                      <th className="num">Amount</th>
                      <th>Note</th>
                    </tr>
                  </thead>
                  <tbody>
                    {detail.payments.map((p) => (
                      <tr key={p.id}>
                        <td>{formatDateTimeShort(p.paid_at)}</td>
                        <td>{p.method}</td>
                        <td className="num">{money(p.amount_cents, p.currency.toUpperCase())}</td>
                        <td>{p.note ?? ""}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>

            <div className="invoice-doc-footer">Thank you for your business.</div>
          </div>

          {mode === "trainer" && balance > 0 && (
            <div className="card dashboard-card invoice-actions-panel">
              <form className="assignment-form" onSubmit={(e) => void recordPayment(e)}>
                <h4 className="invite-subhead">Record payment</h4>
                <div className="assignment-form-grid">
                  <label className="small">
                    Method
                    <select
                      className="input"
                      value={payMethod}
                      onChange={(e) => setPayMethod(e.target.value as "cash" | "etransfer" | "other")}
                    >
                      <option value="cash">Cash</option>
                      <option value="etransfer">E-transfer</option>
                      <option value="other">Other</option>
                    </select>
                  </label>
                  <label className="small">
                    Amount
                    <input
                      type="number"
                      min="0"
                      step="0.01"
                      className="input"
                      value={payAmount}
                      onChange={(e) => setPayAmount(e.target.value)}
                    />
                  </label>
                  <label className="small">
                    Payment date &amp; time
                    <input
                      type="datetime-local"
                      className="input"
                      value={payAt}
                      onChange={(e) => setPayAt(e.target.value)}
                    />
                  </label>
                  <label className="small">
                    Note (optional)
                    <input
                      className="input"
                      value={payNote}
                      onChange={(e) => setPayNote(e.target.value)}
                    />
                  </label>
                </div>
                <div className="survey-actions">
                  <button type="submit" className="btn small primary" disabled={busy}>
                    {busy ? "Saving…" : "Save payment"}
                  </button>
                </div>
              </form>
            </div>
          )}
          <div className="survey-actions invoice-page-actions">
            <button type="button" className="btn small primary" onClick={() => printInvoice()}>
              Print
            </button>
            <button type="button" className="btn small" onClick={() => printInvoice()}>
              Save as PDF
            </button>
            <button type="button" className="btn small" onClick={() => void download()}>
              Download HTML
            </button>
            <button type="button" className="btn small" onClick={onBack}>
              Back
            </button>
          </div>
        </>
      )}
    </section>
  );
}

function InvoiceListPanel({
  mode,
  clientId,
}: {
  mode: "client" | "trainer";
  clientId?: number;
}) {
  const [tab, setTab] = usePersistedTab(
    `gymnote:billing-tab:v1:${mode}:${clientId ?? 0}`,
    "open",
    ["open", "history"] as const,
  );
  const [page, setPage] = useState(1);
  const [items, setItems] = useState<(BillingInvoice | TrainerBillingInvoice)[]>([]);
  const [total, setTotal] = useState(0);
  const [limit, setLimit] = useState(25);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [refreshTick, setRefreshTick] = useState(0);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const params = { status: tab, page, limit: 25, client_id: clientId } as const;
      if (mode === "client") {
        const res = await getMyInvoices(params);
        setItems(res.items);
        setTotal(res.total);
        setLimit(res.limit);
      } else {
        const res = await getTrainerInvoices(params);
        setItems(res.items);
        setTotal(res.total);
        setLimit(res.limit);
      }
      setError(null);
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, [mode, tab, page, refreshTick, clientId]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    function onBillingChanged() {
      setRefreshTick((v) => v + 1);
    }
    window.addEventListener("gymnote:billing-changed", onBillingChanged);
    return () => window.removeEventListener("gymnote:billing-changed", onBillingChanged);
  }, []);

  const totalPages = Math.max(1, Math.ceil(total / Math.max(limit, 1)));

  return (
    <div className="card dashboard-card invoice-list-panel">
      <div className="dashboard-card-head">
        <h3 className="section-title">Invoices</h3>
        <div className="cal-view-toggle" role="group" aria-label="Invoice filter">
          <button
            type="button"
            className={"btn small" + (tab === "open" ? " primary" : "")}
            onClick={() => {
              setTab("open");
              setPage(1);
            }}
          >
            Open / unpaid
          </button>
          <button
            type="button"
            className={"btn small" + (tab === "history" ? " primary" : "")}
            onClick={() => {
              setTab("history");
              setPage(1);
            }}
          >
            History
          </button>
        </div>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {loading && items.length === 0 && <p className="muted small">Loading invoices…</p>}
      {!loading && items.length === 0 && (
        <p className="muted small">
          {tab === "open" ? "No open invoices." : "No historical invoices yet."}
        </p>
      )}
      {items.length > 0 && (
        <div className="client-schedule-list">
          {items.map((inv) => {
            const cur = (inv.currency || "USD").toUpperCase();
            const paid = inv.amount_paid_cents ?? 0;
            const due = Math.max(inv.amount_cents - paid, 0);
            const money = (cents: number) =>
              (cents / 100).toLocaleString(undefined, { style: "currency", currency: cur });
            const clientName = "client_name" in inv ? inv.client_name : "";
            return (
              <div key={inv.id} className="card client-schedule-row">
                <div>
                  <strong>{inv.invoice_number ?? inv.stripe_invoice_id}</strong>
                  {clientName ? ` · ${clientName}` : ""} · {inv.kind}
                  <div className="muted small">
                    {inv.description ?? "Coaching"}
                    {inv.period_start ? ` · ${inv.period_start} → ${inv.period_end ?? "—"}` : ""}
                    {` · Total ${money(inv.amount_cents)} · Paid ${money(paid)}`}
                  </div>
                  <div className="small">
                    <strong>Amount due: {money(due)}</strong>
                    <span className={"badge" + (inv.status === "paid" ? " reviewed-badge" : inv.status === "overdue" ? " at-risk-badge" : " pending")}>
                      {" "}{inv.status}
                    </span>
                    <span className="muted small">
                      {" "}· issued {formatDateTimeShort(inv.created_at)}
                      {inv.due_date ? ` · due ${inv.due_date}` : ""}
                      {inv.paid_at ? ` · paid ${formatDateTimeShort(inv.paid_at)}` : ""}
                    </span>
                  </div>
                </div>
                <span className="coach-link-actions">
                  <button
                    type="button"
                    className="btn small primary"
                    onClick={() => {
                      window.location.hash = `#/invoice/${inv.id}`;
                    }}
                  >
                    View
                  </button>
                </span>
              </div>
            );
          })}
        </div>
      )}
      {total > limit && (
        <div className="survey-actions">
          <button
            type="button"
            className="btn small"
            disabled={page <= 1}
            onClick={() => setPage((p) => Math.max(1, p - 1))}
          >
            ← Previous
          </button>
          <span className="muted small">
            Page {page} of {totalPages} ({total} invoices)
          </span>
          <button
            type="button"
            className="btn small"
            disabled={page >= totalPages}
            onClick={() => setPage((p) => p + 1)}
          >
            Next →
          </button>
        </div>
      )}
    </div>
  );
}

function ClientBillingScreen() {
  const [billing, setBilling] = useState<ClientBilling | null>(null);
  const [error, setError] = useState<unknown>(null);

  const load = useCallback(async () => {
    try {
      setBilling(await getMyBilling());
      setError(null);
    } catch (err) {
      setError(err);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const money = (cents: number, currency = "USD") =>
    (cents / 100).toLocaleString(undefined, { style: "currency", currency });

  return (
    <section className="screen client-billing-screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Billing</h2>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      <div className="card dashboard-card">
        <h3 className="section-title">My subscriptions</h3>
        {!billing && error === null && <p className="muted small">Loading billing…</p>}
        {billing && billing.subscriptions.length === 0 && (
          <p className="muted small">No plan assigned yet. Your trainer will assign one.</p>
        )}
        {billing && billing.subscriptions.map((s) => (
          <div key={s.id} className="card stat billing-card">
            <div className="billing-head">
              <strong>{s.plan_name}</strong>
              <span className={"badge" + (s.status !== "active" ? " muted-badge" : "")}>{s.status}</span>
            </div>
            <div className="small">
              {money(s.final_price_cents, (s.currency || "USD").toUpperCase())} / {s.billing_interval}
            </div>
            <div className="muted small">
              {s.sessions_per_week} sessions/week · {s.sessions_used_this_week} used ·{" "}
              {s.sessions_remaining_this_week} remaining this week
            </div>
            <div className="muted small">
              Billing cycle: {s.billing_period_start ?? "—"} → {s.billing_period_end ?? "—"} · next invoice {s.next_invoice_date ?? "—"}
            </div>
          </div>
        ))}
      </div>
      <InvoiceListPanel mode="client" />
    </section>
  );
}

function TrainerBusinessScreen({
  trainerId,
  workspaceId,
  currency,
  onCurrency,
}: {
  trainerId: number;
  workspaceId: number;
  currency: string;
  onCurrency: (currency: string) => void;
}) {
  const [plans, setPlans] = useState<TrainerPlan[]>([]);
  const [billing, setBilling] = useState<TrainerBillingResponse | null>(null);
  const [roster, setRoster] = useState<RosterClient[]>([]);
  const [error, setError] = useState<unknown>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const [taxSettings, setTaxSettings] = useState<TaxSettings>({
    tax_label: "",
    tax_rate_percent: 0,
    tax_inclusive: false,
    tax_number: "",
    business_name: "",
    business_email: "",
    business_phone: "",
    business_address: "",
  });
  const [taxLabel, setTaxLabel] = useState("");
  const [taxRate, setTaxRate] = useState("0");
  const [taxInclusive, setTaxInclusive] = useState(false);
  const [taxNumber, setTaxNumber] = useState("");
  const [bizName, setBizName] = useState("");
  const [bizEmail, setBizEmail] = useState("");
  const [bizPhone, setBizPhone] = useState("");
  const [bizAddress, setBizAddress] = useState("");
  const [bizClientId, setBizClientId] = useState<number | "">("");
  const [bizPayAmount, setBizPayAmount] = useState("");
  const [bizPayMethod, setBizPayMethod] = useState<"cash" | "etransfer" | "other">("etransfer");
  const [bizPayNote, setBizPayNote] = useState("");
  const [bizPaidAt, setBizPaidAt] = useState(nowLocalDateTimeInput);
  const [bizInvAmount, setBizInvAmount] = useState("");
  const [bizInvQty, setBizInvQty] = useState("1");
  const [bizInvDesc, setBizInvDesc] = useState("");
  const [bizInvDue, setBizInvDue] = useState("");
  const [bizInvTaxLabel, setBizInvTaxLabel] = useState("");
  const [bizInvTaxRate, setBizInvTaxRate] = useState("0");
  const [bizInvTaxInclusive, setBizInvTaxInclusive] = useState(false);

  const [editingPlanId, setEditingPlanId] = useState<number | null>(null);
  const [planName, setPlanName] = useState("");
  const [planType, setPlanType] = useState<"one_on_one" | "group">("one_on_one");
  const [planGroupSize, setPlanGroupSize] = useState(2);
  const [planSessions, setPlanSessions] = useState(4);
  const [planPrice, setPlanPrice] = useState("150");
  const [planInterval, setPlanInterval] = useState<"monthly" | "weekly">("monthly");

  const load = useCallback(async () => {
    try {
      const [planList, bill, clients, tax] = await Promise.all([
        listTrainerPlans(trainerId),
        getTrainerBilling(),
        getWorkspaceClients(workspaceId),
        getTaxSettings(),
      ]);
      setTaxSettings(tax);
      setTaxLabel(tax.tax_label);
      setTaxRate(String(tax.tax_rate_percent));
      setTaxInclusive(tax.tax_inclusive);
      setTaxNumber(tax.tax_number);
      setBizName(tax.business_name);
      setBizEmail(tax.business_email);
      setBizPhone(tax.business_phone);
      setBizAddress(tax.business_address);
      setBizInvTaxLabel(tax.tax_label);
      setBizInvTaxRate(String(tax.tax_rate_percent));
      setBizInvTaxInclusive(tax.tax_inclusive);
      setPlans(Array.isArray(planList) ? planList : []);
      setBilling(bill);
      setRoster(Array.isArray(clients) ? clients : []);
      setError(null);
    } catch (err) {
      setError(err);
    }
  }, [trainerId, workspaceId]);

  useEffect(() => {
    void load();
  }, [load]);

  const money = (cents: number, cur = currency) =>
    (cents / 100).toLocaleString(undefined, { style: "currency", currency: cur });
  const clientName = (id: number) =>
    roster.find((c) => c.id === id)?.name ?? `Client #${id}`;
  const planNameById = (id: number) => plans.find((p) => p.id === id)?.name ?? `Plan #${id}`;

  const mrrCents = (billing?.subscriptions ?? [])
    .filter((s) => s.status === "active")
    .reduce(
      (sum, s) =>
        sum +
        (s.billing_interval === "weekly"
          ? Math.round((s.final_price_cents * 52) / 12)
          : s.final_price_cents),
      0,
    );
  const activeSubs = (billing?.subscriptions ?? []).filter((s) => s.status === "active").length;
  const attentionSubs = (billing?.subscriptions ?? []).filter((s) => s.status !== "active").length;
  const openInvoicesNeedingTax = (billing?.invoices ?? []).filter((inv) => {
    if (!["unpaid", "partial", "overdue", "open"].includes(inv.status)) return false;
    return (
      Math.abs(inv.tax_rate_percent - taxSettings.tax_rate_percent) > 1e-6 ||
      (inv.tax_label ?? "").trim() !== taxSettings.tax_label.trim() ||
      inv.tax_inclusive !== taxSettings.tax_inclusive ||
      (inv.tax_number ?? "").trim() !== taxSettings.tax_number.trim()
    );
  });

  function resetPlanForm() {
    setEditingPlanId(null);
    setPlanName("");
    setPlanType("one_on_one");
    setPlanGroupSize(2);
    setPlanSessions(4);
    setPlanPrice("150");
    setPlanInterval("monthly");
  }

  function beginEditPlan(plan: TrainerPlan) {
    setEditingPlanId(plan.id);
    setPlanName(plan.name);
    setPlanType(plan.session_type === "group" ? "group" : "one_on_one");
    setPlanGroupSize(plan.group_size);
    setPlanSessions(plan.sessions_per_week);
    setPlanPrice((plan.price_cents / 100).toFixed(2));
    setPlanInterval(plan.billing_interval === "weekly" ? "weekly" : "monthly");
  }

  async function savePlan(e: FormEvent) {
    e.preventDefault();
    const price = Number(planPrice);
    if (!planName.trim() || !Number.isFinite(price) || price < 0) {
      setError(new Error("Enter a plan name and a valid price."));
      return;
    }
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      const payload = {
        name: planName.trim(),
        sessions_per_week: planSessions,
        price_cents: Math.round(price * 100),
        billing_interval: planInterval,
        session_type: planType,
        group_size: planType === "group" ? planGroupSize : 1,
      };
      if (editingPlanId !== null) {
        await updateTrainerPlan(editingPlanId, payload);
        setMessage("Plan updated.");
      } else {
        await createTrainerPlan(trainerId, payload);
        setMessage("Plan created.");
      }
      resetPlanForm();
      setPlans(await listTrainerPlans(trainerId));
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function togglePlan(plan: TrainerPlan) {
    setBusy(true);
    setError(null);
    try {
      await updateTrainerPlan(plan.id, { active: !plan.active });
      setPlans(await listTrainerPlans(trainerId));
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function duplicatePlan(plan: TrainerPlan) {
    setBusy(true);
    setError(null);
    try {
      await createTrainerPlan(trainerId, {
        name: `${plan.name} (copy)`,
        sessions_per_week: plan.sessions_per_week,
        price_cents: plan.price_cents,
        billing_interval: plan.billing_interval === "weekly" ? "weekly" : "monthly",
        session_type: plan.session_type === "group" ? "group" : "one_on_one",
        group_size: plan.group_size,
      });
      setPlans(await listTrainerPlans(trainerId));
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function setSubStatus(sub: Subscription, status: "active" | "paused" | "canceled") {
    setBusy(true);
    setError(null);
    try {
      await updateSubscription(sub.id, { status });
      setBilling(await getTrainerBilling());
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function saveTaxSettings(e: FormEvent) {
    e.preventDefault();
    const rate = Number(taxRate);
    if (!Number.isFinite(rate) || rate < 0 || rate > 100) {
      setError(new Error("Tax rate must be 0–100%."));
      return;
    }
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      const updated = await updateTaxSettings({
        tax_label: taxLabel.trim(),
        tax_rate_percent: rate,
        tax_inclusive: taxInclusive,
        tax_number: taxNumber.trim(),
        business_name: bizName.trim(),
        business_email: bizEmail.trim(),
        business_phone: bizPhone.trim(),
        business_address: bizAddress.trim(),
      });
      setTaxSettings(updated);
      setBizName(updated.business_name);
      setBizEmail(updated.business_email);
      setBizPhone(updated.business_phone);
      setBizAddress(updated.business_address);
      setMessage("Tax & business settings saved.");
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function applyTaxToOpen() {
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      const res = await applyTaxToOpenInvoices();
      setMessage(
        res.updated === 0
          ? "No open invoices needed tax updates."
          : `Updated ${res.updated} open invoice${res.updated === 1 ? "" : "s"} with current tax settings.`,
      );
      setBilling(await getTrainerBilling());
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function submitBizPayment(e: FormEvent) {
    e.preventDefault();
    if (bizClientId === "") return;
    const amount = Number(bizPayAmount);
    if (!Number.isFinite(amount) || amount <= 0) {
      setError(new Error("Enter a positive payment amount."));
      return;
    }
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      const res = await recordClientManualPayment({
        client_id: Number(bizClientId),
        amount_cents: Math.round(amount * 100),
        method: bizPayMethod,
        ...(bizPayNote.trim() ? { note: bizPayNote.trim() } : {}),
        ...(bizPaidAt ? { paid_at: bizPaidAt } : {}),
      });
      setBizPayAmount("");
      setBizPayNote("");
      setBizPaidAt(nowLocalDateTimeInput());
      setMessage(
        `Payment recorded: $${(res.allocated_cents / 100).toFixed(2)} applied to invoices` +
          (res.unallocated_cents > 0
            ? `, $${(res.unallocated_cents / 100).toFixed(2)} unapplied.`
            : "."),
      );
      setBilling(await getTrainerBilling());
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function submitBizInvoice(e: FormEvent) {
    e.preventDefault();
    if (bizClientId === "") return;
    const amount = Number(bizInvAmount);
    if (!Number.isFinite(amount) || amount <= 0) {
      setError(new Error("Enter a positive invoice amount."));
      return;
    }
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      const qty = Math.max(1, Number(bizInvQty) || 1);
      const taxRateValue = Number(bizInvTaxRate);
      if (!Number.isFinite(taxRateValue) || taxRateValue < 0 || taxRateValue > 100) {
        setError(new Error("Tax rate must be 0–100%."));
        return;
      }
      await createManualInvoice({
        client_id: Number(bizClientId),
        line_items: [
          {
            description: bizInvDesc.trim() || "Ad-hoc charge",
            quantity: qty,
            unit_amount_cents: Math.round(amount * 100),
          },
        ],
        ...(bizInvDesc.trim() ? { description: bizInvDesc.trim() } : {}),
        ...(bizInvDue ? { due_date: bizInvDue } : {}),
        tax_rate_percent: taxRateValue,
        tax_label: bizInvTaxLabel.trim(),
        tax_inclusive: bizInvTaxInclusive,
      });
      setBizInvAmount("");
      setBizInvQty("1");
      setBizInvDesc("");
      setBizInvDue("");
      setMessage("Invoice created.");
      setBilling(await getTrainerBilling());
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="screen trainer-business-screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Business</h2>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {message && <p className="auth-ok">{message}</p>}
      <div className="stats-grid dashboard-stats dashboard-kpis">
        <div className="card stat">
          <span className="stat-value">{money(mrrCents)}</span>
          <span className="muted small">Monthly recurring value</span>
        </div>
        <div className="card stat">
          <span className="stat-value">{activeSubs}</span>
          <span className="muted small">Active subscriptions</span>
        </div>
        <div className="card stat">
          <span className="stat-value">{attentionSubs}</span>
          <span className="muted small">Paused / canceled</span>
        </div>
        <div className="card stat">
          <span className="stat-value">{(billing?.invoices ?? []).length}</span>
          <span className="muted small">Invoices</span>
        </div>
      </div>

      <div className="card dashboard-card">
        <h3 className="section-title">Business &amp; tax settings</h3>
        <p className="muted small">
          Shown on invoices and applied to new invoices (snapshotted on each invoice).
          Tax-exclusive adds tax on top; tax-inclusive treats prices as including tax.
        </p>
        <form className="assignment-form" onSubmit={(e) => void saveTaxSettings(e)}>
          <div className="assignment-form-grid business-form-grid">
            <label className="small">
              Business name
              <input
                className="input"
                placeholder="Your coaching business"
                value={bizName}
                onChange={(e) => setBizName(e.target.value)}
              />
            </label>
            <label className="small">
              Business email
              <input
                className="input"
                type="email"
                value={bizEmail}
                onChange={(e) => setBizEmail(e.target.value)}
              />
            </label>
            <label className="small">
              Business phone
              <input
                className="input"
                value={bizPhone}
                onChange={(e) => setBizPhone(e.target.value)}
              />
            </label>
            <label className="small">
              Currency
              <select
                className="input"
                value={currency}
                onChange={(e) => onCurrency(e.target.value)}
                aria-label="Currency"
              >
                {["USD", "CAD", "EUR", "GBP", "AUD", "NZD", "INR", "SGD", "AED", "JPY"].map((code) => (
                  <option key={code} value={code}>
                    {code}
                  </option>
                ))}
                {!["USD", "CAD", "EUR", "GBP", "AUD", "NZD", "INR", "SGD", "AED", "JPY"].includes(currency) && (
                  <option value={currency}>{currency}</option>
                )}
              </select>
            </label>
            <label className="small">
              Business address
              <input
                className="input"
                placeholder="Street, City, State/Province, Postal code"
                value={bizAddress}
                onChange={(e) => setBizAddress(e.target.value)}
              />
            </label>
            <label className="small">
              Tax label
              <input
                className="input"
                placeholder="GST / HST / VAT / Sales tax"
                value={taxLabel}
                onChange={(e) => setTaxLabel(e.target.value)}
              />
            </label>
            <label className="small">
              Rate %
              <input
                type="number"
                min="0"
                max="100"
                step="0.01"
                className="input"
                value={taxRate}
                onChange={(e) => setTaxRate(e.target.value)}
              />
            </label>
            <label className="small">
              Tax number (optional)
              <input
                className="input"
                value={taxNumber}
                onChange={(e) => setTaxNumber(e.target.value)}
              />
            </label>
            <label className="small checkbox-field">
              <input
                type="checkbox"
                className="checkbox"
                checked={taxInclusive}
                onChange={(e) => setTaxInclusive(e.target.checked)}
              />
              Prices include tax
            </label>
          </div>
          <div className="survey-actions">
            <button type="submit" className="btn small primary" disabled={busy}>
              Save business &amp; tax settings
            </button>
            {taxSettings.tax_rate_percent > 0 && (
              <span className="muted small">
                Current: {taxSettings.tax_label || "Tax"} {taxSettings.tax_rate_percent}%
                {taxSettings.tax_inclusive ? " (inclusive)" : " (exclusive)"}
              </span>
            )}
            <button
              type="button"
              className="btn small"
              disabled={busy || openInvoicesNeedingTax.length === 0}
              title={
                openInvoicesNeedingTax.length === 0
                  ? "No open invoices need tax updates"
                  : undefined
              }
              onClick={() => void applyTaxToOpen()}
            >
              Apply tax to open invoices
            </button>
          </div>
        </form>
      </div>

      <div className="card dashboard-card">
        <h3 className="section-title">Plans &amp; packages</h3>
        {plans.length === 0 ? (
          <p className="muted small">No plans yet — create one below.</p>
        ) : (
          <div className="client-schedule-list">
            {plans.map((plan) => (
              <div key={plan.id} className="card client-schedule-row">
                <div>
                  <strong>{plan.name}</strong>
                  <div className="muted small">
                    {plan.session_type === "group" ? `Group · up to ${plan.group_size}` : "1:1"} ·{" "}
                    {plan.sessions_per_week} sessions/week · {money(plan.price_cents, (plan.currency || currency).toUpperCase())}/
                    {plan.billing_interval}
                    {!plan.active ? " · inactive" : ""}
                  </div>
                </div>
                <span className="coach-link-actions">
                  <button type="button" className="btn small" onClick={() => beginEditPlan(plan)}>
                    Edit
                  </button>
                  <button
                    type="button"
                    className="btn small"
                    disabled={busy}
                    onClick={() => void duplicatePlan(plan)}
                  >
                    Duplicate
                  </button>
                  <button
                    type="button"
                    className="btn small"
                    disabled={busy}
                    onClick={() => void togglePlan(plan)}
                  >
                    {plan.active ? "Archive" : "Activate"}
                  </button>
                </span>
              </div>
            ))}
          </div>
        )}
        <form className="assignment-form" onSubmit={(e) => void savePlan(e)}>
          <h4 className="invite-subhead">{editingPlanId !== null ? "Edit plan" : "Create plan"}</h4>
          <div className="assignment-form-grid">
            <label className="small">
              Name
              <input
                className="input"
                placeholder="4x/month 1:1"
                value={planName}
                onChange={(e) => setPlanName(e.target.value)}
              />
            </label>
            <label className="small">
              Type
              <select
                className="input"
                value={planType}
                onChange={(e) => setPlanType(e.target.value as "one_on_one" | "group")}
              >
                <option value="one_on_one">1:1</option>
                <option value="group">Group</option>
              </select>
            </label>
            {planType === "group" && (
              <label className="small">
                Group size
                <input
                  type="number"
                  min="1"
                  max="50"
                  className="input"
                  value={planGroupSize}
                  onChange={(e) => setPlanGroupSize(Number(e.target.value))}
                />
              </label>
            )}
            <label className="small">
              Sessions/week
              <input
                type="number"
                min="1"
                className="input"
                value={planSessions}
                onChange={(e) => setPlanSessions(Number(e.target.value))}
              />
            </label>
            <label className="small">
              Price
              <input
                type="number"
                min="0"
                step="0.01"
                className="input"
                value={planPrice}
                onChange={(e) => setPlanPrice(e.target.value)}
              />
            </label>
            <label className="small">
              Interval
              <select
                className="input"
                value={planInterval}
                onChange={(e) => setPlanInterval(e.target.value as "monthly" | "weekly")}
              >
                <option value="monthly">Monthly</option>
                <option value="weekly">Weekly</option>
              </select>
            </label>
          </div>
          <div className="survey-actions">
            <button type="submit" className="btn small primary" disabled={busy}>
              {busy ? "Saving…" : editingPlanId !== null ? "Save plan" : "Create plan"}
            </button>
            {editingPlanId !== null && (
              <button type="button" className="btn small" onClick={resetPlanForm}>
                Cancel
              </button>
            )}
          </div>
        </form>
      </div>

      <div className="card dashboard-card">
        <h3 className="section-title">Subscriptions</h3>
        {!billing || billing.subscriptions.length === 0 ? (
          <p className="muted small">No subscriptions yet. Assign a plan from a client’s Billing tab.</p>
        ) : (
          <div className="client-schedule-list">
            {billing.subscriptions.map((sub) => (
              <div key={sub.id} className="card client-schedule-row">
                <div>
                  <strong>{clientName(sub.client_id)}</strong> · {planNameById(sub.plan_id)}
                  <div className="muted small">
                    {money(sub.final_price_cents, (sub.currency || currency).toUpperCase())}/{sub.billing_interval} · {sub.status} ·{" "}
                    {sub.billing_method} · {sub.sessions_per_week} sessions/week
                    {sub.billing_period_start && sub.billing_period_end
                      ? ` · cycle ${sub.billing_period_start} → ${sub.billing_period_end}`
                      : ""}
                    {sub.next_invoice_date ? ` · next invoice ${sub.next_invoice_date}` : ""}
                    {sub.cancel_at_period_end ? " · cancels at period end" : ""}
                  </div>
                </div>
                <span className="coach-link-actions">
                  {sub.status === "active" && (
                    <button
                      type="button"
                      className="btn small"
                      disabled={busy}
                      onClick={() => void setSubStatus(sub, "paused")}
                    >
                      Pause
                    </button>
                  )}
                  {sub.status === "paused" && (
                    <button
                      type="button"
                      className="btn small"
                      disabled={busy}
                      onClick={() => void setSubStatus(sub, "active")}
                    >
                      Resume
                    </button>
                  )}
                  {sub.status !== "canceled" && (
                    <button
                      type="button"
                      className="btn small danger-outline"
                      disabled={busy}
                      onClick={() => {
                        if (window.confirm(`Cancel subscription for ${clientName(sub.client_id)}?`)) {
                          void setSubStatus(sub, "canceled");
                        }
                      }}
                    >
                      Cancel
                    </button>
                  )}
                </span>
              </div>
            ))}
          </div>
        )}
      </div>

      <InvoiceListPanel mode="trainer" />
      <div className="card dashboard-card">
        <h3 className="section-title">Create ad-hoc charge</h3>
        <form className="assignment-form" onSubmit={(e) => void submitBizInvoice(e)}>
          <div className="assignment-form-grid">
            <label className="small">
              Client
              <select
                className="input"
                value={bizClientId}
                onChange={(e) => setBizClientId(e.target.value === "" ? "" : Number(e.target.value))}
              >
                <option value="">Choose client…</option>
                {roster
                  .filter((c) => c.status === "active" || c.status === "pending")
                  .map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name}
                    </option>
                  ))}
              </select>
            </label>
            <label className="small">
              Unit price
              <input
                type="number"
                min="0"
                step="0.01"
                className="input"
                value={bizInvAmount}
                onChange={(e) => setBizInvAmount(e.target.value)}
              />
            </label>
            <label className="small">
              Quantity
              <input
                type="number"
                min="1"
                step="1"
                className="input"
                value={bizInvQty}
                onChange={(e) => setBizInvQty(e.target.value)}
              />
            </label>
            <label className="small">
              Due date
              <input
                type="date"
                className="input"
                value={bizInvDue}
                onChange={(e) => setBizInvDue(e.target.value)}
              />
            </label>
            <label className="small">
              Description
              <input
                className="input"
                placeholder="December coaching"
                value={bizInvDesc}
                onChange={(e) => setBizInvDesc(e.target.value)}
              />
            </label>
            <label className="small">
              Tax label
              <input
                className="input"
                placeholder="Tax"
                value={bizInvTaxLabel}
                onChange={(e) => setBizInvTaxLabel(e.target.value)}
              />
            </label>
            <label className="small">
              Tax rate %
              <input
                type="number"
                min="0"
                max="100"
                step="0.01"
                className="input"
                value={bizInvTaxRate}
                onChange={(e) => setBizInvTaxRate(e.target.value)}
              />
            </label>
            <label className="small checkbox-field">
              <input
                type="checkbox"
                className="checkbox"
                checked={bizInvTaxInclusive}
                onChange={(e) => setBizInvTaxInclusive(e.target.checked)}
              />
              Price includes tax
            </label>
          </div>
          <div className="survey-actions">
            <button type="submit" className="btn small primary" disabled={busy || bizClientId === ""}>
              Create invoice
            </button>
          </div>
        </form>
      </div>

      <div className="card dashboard-card">
        <h3 className="section-title">Record payment received</h3>
        <p className="muted small">
          Cash or e-transfer from any client — automatically applies to oldest open manual invoices.
        </p>
        <form className="assignment-form" onSubmit={(e) => void submitBizPayment(e)}>
          <div className="assignment-form-grid">
            <label className="small">
              Client
              <select
                className="input"
                value={bizClientId}
                onChange={(e) => setBizClientId(e.target.value === "" ? "" : Number(e.target.value))}
              >
                <option value="">Choose client…</option>
                {roster
                  .filter((c) => c.status === "active" || c.status === "pending")
                  .map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name}
                    </option>
                  ))}
              </select>
            </label>
            <label className="small">
              Amount
              <input
                type="number"
                min="0"
                step="0.01"
                className="input"
                value={bizPayAmount}
                onChange={(e) => setBizPayAmount(e.target.value)}
              />
            </label>
            <label className="small">
              Method
              <select
                className="input"
                value={bizPayMethod}
                onChange={(e) => setBizPayMethod(e.target.value as "cash" | "etransfer" | "other")}
              >
                <option value="cash">Cash</option>
                <option value="etransfer">E-transfer</option>
                <option value="other">Other</option>
              </select>
            </label>
            <label className="small">
              Note (optional)
              <input
                className="input"
                value={bizPayNote}
                onChange={(e) => setBizPayNote(e.target.value)}
              />
            </label>
            <label className="small">
              Payment date &amp; time
              <input
                type="datetime-local"
                className="input"
                value={bizPaidAt}
                onChange={(e) => setBizPaidAt(e.target.value)}
              />
            </label>
          </div>
          <div className="survey-actions">
            <button type="submit" className="btn small primary" disabled={busy || bizClientId === ""}>
              Record payment received
            </button>
          </div>
        </form>
      </div>

      <div className="card dashboard-card">
        <h3 className="section-title">Unapplied payments</h3>
        {!billing || (billing.payments ?? []).filter((p) => !p.invoice_id).length === 0 ? (
          <p className="muted small">No unapplied payments/credits.</p>
        ) : (
          <>
            <p className="muted small">
              Unapplied credit:{" "}
              <strong>
                {money(
                  (billing.payments ?? [])
                    .filter((p) => !p.invoice_id)
                    .reduce((sum, p) => sum + p.amount_cents, 0),
                )}
              </strong>{" "}
              — auto-applies to the oldest open invoice when a new invoice or payment is recorded.{" "}
              {(() => {
                const openClients = new Set(
                  (billing.invoices ?? [])
                    .filter(
                      (inv) =>
                        inv.status !== "paid" &&
                        inv.status !== "void" &&
                        inv.amount_paid_cents < inv.amount_cents,
                    )
                    .map((inv) => inv.client_id),
                );
                const hasOpen = (billing.payments ?? [])
                  .filter((p) => !p.invoice_id)
                  .some((p) => openClients.has(p.client_id));
                return hasOpen ? "" : "No open invoices to apply it to right now.";
              })()}
            </p>
            <ul className="coach-link-list cal-recurring-list">
              {(billing.payments ?? []).filter((p) => !p.invoice_id).map((p) => (
                <li key={p.id}>
                  <span>
                    <strong>{p.client_name}</strong> · {money(p.amount_cents, p.currency.toUpperCase())} ·{" "}
                    {p.method} · {formatDateTimeShort(p.paid_at)}
                    {p.note ? ` · ${p.note}` : ""}
                  </span>
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
    </section>
  );
}

function ClientBillingPanel({
  workspaceId,
  clientId,
  trainerId,
}: {
  workspaceId: number;
  clientId: number;
  trainerId: number;
}) {
  const [billing, setBilling] = useState<ClientBilling | null>(null);
  const [plans, setPlans] = useState<TrainerPlan[]>([]);
  const [planId, setPlanId] = useState<number | "">("");
  const [discountPercent, setDiscountPercent] = useState("0");
  const [discountCents, setDiscountCents] = useState("0");
  const [billingMethod, setBillingMethod] = useState<"cash" | "etransfer" | "other">("cash");
  const [invAmount, setInvAmount] = useState("");
  const [invQty, setInvQty] = useState("1");
  const [invDesc, setInvDesc] = useState("");
  const [invDue, setInvDue] = useState("");
  const [invTaxLabel, setInvTaxLabel] = useState("");
  const [invTaxRate, setInvTaxRate] = useState("0");
  const [invTaxInclusive, setInvTaxInclusive] = useState(false);
  const [clientPayAmount, setClientPayAmount] = useState("");
  const [clientPayMethod, setClientPayMethod] = useState<"cash" | "etransfer" | "other">("etransfer");
  const [clientPayNote, setClientPayNote] = useState("");
  const [clientPayPaidAt, setClientPayPaidAt] = useState(nowLocalDateTimeInput);
  const [error, setError] = useState<unknown>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const [b, planList, tax] = await Promise.all([
        getClientBilling(workspaceId, clientId),
        listTrainerPlans(trainerId),
        getTaxSettings().catch(() => null),
      ]);
      setBilling(b);
      setPlans(Array.isArray(planList) ? planList.filter((p) => p.active) : []);
      if (tax) {
        setInvTaxLabel(tax.tax_label);
        setInvTaxRate(String(tax.tax_rate_percent));
        setInvTaxInclusive(tax.tax_inclusive);
      }
      setError(null);
    } catch (err) {
      setError(err);
    }
  }, [workspaceId, clientId, trainerId]);

  useEffect(() => {
    void load();
  }, [load]);

  const money = (cents: number, currency = "USD") =>
    (cents / 100).toLocaleString(undefined, { style: "currency", currency });

  async function assignPlan(e: FormEvent) {
    e.preventDefault();
    if (planId === "") return;
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      const discount = Number(discountPercent);
      const flat = Number(discountCents);
      await createSubscription({
        plan_id: Number(planId),
        client_id: clientId,
        billing_method: billingMethod,
        ...(Number.isFinite(discount) && discount > 0 ? { discount_percent: discount } : {}),
        ...(Number.isFinite(flat) && flat > 0 ? { discount_cents: Math.round(flat * 100) } : {}),
      });
      setPlanId("");
      setDiscountPercent("0");
      setDiscountCents("0");
      setMessage("Subscription created. Use Collect payment to send the client to Stripe Checkout.");
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function submitNewInvoice(e: FormEvent) {
    e.preventDefault();
    const amount = Number(invAmount);
    if (!Number.isFinite(amount) || amount <= 0) {
      setError(new Error("Enter a positive invoice amount."));
      return;
    }
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      const qty = Math.max(1, Number(invQty) || 1);
      const taxRateValue = Number(invTaxRate);
      if (!Number.isFinite(taxRateValue) || taxRateValue < 0 || taxRateValue > 100) {
        setError(new Error("Tax rate must be 0–100%."));
        return;
      }
      await createManualInvoice({
        client_id: clientId,
        line_items: [
          {
            description: invDesc.trim() || "Ad-hoc charge",
            quantity: qty,
            unit_amount_cents: Math.round(amount * 100),
          },
        ],
        ...(invDesc.trim() ? { description: invDesc.trim() } : {}),
        ...(invDue ? { due_date: invDue } : {}),
        tax_rate_percent: taxRateValue,
        tax_label: invTaxLabel.trim(),
        tax_inclusive: invTaxInclusive,
      });
      setInvAmount("");
      setInvQty("1");
      setInvDesc("");
      setInvDue("");
      setMessage("Invoice created.");
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function submitClientPayment(e: FormEvent) {
    e.preventDefault();
    const amount = Number(clientPayAmount);
    if (!Number.isFinite(amount) || amount <= 0) {
      setError(new Error("Enter a positive payment amount."));
      return;
    }
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      const res = await recordClientManualPayment({
        client_id: clientId,
        amount_cents: Math.round(amount * 100),
        method: clientPayMethod,
        ...(clientPayNote.trim() ? { note: clientPayNote.trim() } : {}),
        ...(clientPayPaidAt ? { paid_at: clientPayPaidAt } : {}),
      });
      setClientPayAmount("");
      setClientPayNote("");
      setClientPayPaidAt(nowLocalDateTimeInput());
      setMessage(
        `Payment recorded: $${(res.allocated_cents / 100).toFixed(2)} applied to invoices` +
          (res.unallocated_cents > 0
            ? `, $${(res.unallocated_cents / 100).toFixed(2)} unapplied.`
            : "."),
      );
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="client-billing-panel">
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {message && <p className="auth-ok">{message}</p>}
      <div className="card dashboard-card">
        <h3 className="section-title">Assign plan</h3>
        {plans.length === 0 ? (
          <p className="muted small">
            No active plans yet. Create plans in Settings → Payments (Stripe).
          </p>
        ) : (
          <form className="assignment-form" onSubmit={(e) => void assignPlan(e)}>
            <div className="assignment-form-grid">
              <label className="small">
                Plan
                <select
                  className="input"
                  value={planId}
                  onChange={(e) => setPlanId(e.target.value === "" ? "" : Number(e.target.value))}
                >
                  <option value="">Choose plan…</option>
                  {plans.map((plan) => (
                    <option key={plan.id} value={plan.id}>
                      {plan.name} · {money(plan.price_cents, (plan.currency || "USD").toUpperCase())}/{plan.billing_interval} ·{" "}
                      {plan.session_type === "group" ? `Group ${plan.group_size}` : "1:1"}
                    </option>
                  ))}
                </select>
              </label>
              <label className="small">
                Discount %
                <input
                  type="number"
                  min="0"
                  max="100"
                  step="0.5"
                  className="input"
                  value={discountPercent}
                  onChange={(e) => setDiscountPercent(e.target.value)}
                />
              </label>
              <label className="small">
                Discount amount
                <input
                  type="number"
                  min="0"
                  step="0.01"
                  className="input"
                  value={discountCents}
                  onChange={(e) => setDiscountCents(e.target.value)}
                />
              </label>
              <label className="small">
                Payment method
                <select
                  className="input"
                  value={billingMethod}
                  onChange={(e) =>
                    setBillingMethod(e.target.value as "cash" | "etransfer" | "other")
                  }
                >
                  <option value="cash">Cash</option>
                  <option value="etransfer">E-transfer</option>
                  <option value="other">Other</option>
                </select>
              </label>
            </div>
            <div className="survey-actions">
              <button type="submit" className="btn small primary" disabled={busy || planId === ""}>
                {busy ? "Assigning…" : "Assign plan"}
              </button>
            </div>
          </form>
        )}
      </div>
      <div className="card dashboard-card">
        <h3 className="section-title">Current plan &amp; subscription</h3>
        {!billing && error === null && <p className="muted small">Loading billing…</p>}
        {billing && billing.subscriptions.length === 0 && (
          <p className="muted small">No subscription on file for this client.</p>
        )}
        {billing && billing.subscriptions.map((s) => (
          <div key={s.id} className="card stat billing-card">
            <div className="billing-head">
              <strong>{s.plan_name}</strong>
              <span className={"badge" + (s.status !== "active" ? " muted-badge" : "")}>{s.status}</span>
            </div>
            <div className="small">
              {money(s.final_price_cents, (s.currency || "USD").toUpperCase())} / {s.billing_interval}
              {s.discount_percent > 0 || s.discount_cents > 0
                ? ` (base ${money(s.base_price_cents, (s.currency || "USD").toUpperCase())}; discount ${s.discount_percent}% / ${money(s.discount_cents, (s.currency || "USD").toUpperCase())})`
                : ""}
            </div>
            <div className="muted small">
              {s.sessions_per_week} sessions/week · {s.sessions_used_this_week} used · {s.sessions_remaining_this_week} remaining this week
            </div>
            <div className="muted small">
              Started {formatShortDate(s.started_at.slice(0, 10))}
              {s.ends_at ? ` · Ends ${formatShortDate(s.ends_at.slice(0, 10))}` : ""}
            </div>
            <div className="muted small">
              Billing cycle: {s.billing_period_start ?? "—"} → {s.billing_period_end ?? "—"} · next invoice {s.next_invoice_date ?? "—"} · method: {s.billing_method}
            </div>
          </div>
        ))}
      </div>
      <InvoiceListPanel mode="trainer" clientId={clientId} />
      <div className="card dashboard-card">
        <h3 className="section-title">Create ad-hoc charge</h3>
        <p className="muted small">For cash / e-transfer or offline billing.</p>
        <form className="assignment-form" onSubmit={(e) => void submitNewInvoice(e)}>
          <div className="assignment-form-grid">
            <label className="small">
              Unit price
              <input
                type="number"
                min="0"
                step="0.01"
                className="input"
                value={invAmount}
                onChange={(e) => setInvAmount(e.target.value)}
              />
            </label>
            <label className="small">
              Quantity
              <input
                type="number"
                min="1"
                step="1"
                className="input"
                value={invQty}
                onChange={(e) => setInvQty(e.target.value)}
              />
            </label>
            <label className="small">
              Due date
              <input
                type="date"
                className="input"
                value={invDue}
                onChange={(e) => setInvDue(e.target.value)}
              />
            </label>
            <label className="small">
              Description
              <input
                className="input"
                placeholder="December coaching"
                value={invDesc}
                onChange={(e) => setInvDesc(e.target.value)}
              />
            </label>
            <label className="small">
              Tax label
              <input
                className="input"
                placeholder="Tax"
                value={invTaxLabel}
                onChange={(e) => setInvTaxLabel(e.target.value)}
              />
            </label>
            <label className="small">
              Tax rate %
              <input
                type="number"
                min="0"
                max="100"
                step="0.01"
                className="input"
                value={invTaxRate}
                onChange={(e) => setInvTaxRate(e.target.value)}
              />
            </label>
            <label className="small checkbox-field">
              <input
                type="checkbox"
                className="checkbox"
                checked={invTaxInclusive}
                onChange={(e) => setInvTaxInclusive(e.target.checked)}
              />
              Price includes tax
            </label>
          </div>
          <div className="survey-actions">
            <button type="submit" className="btn small primary" disabled={busy}>
              Create invoice
            </button>
          </div>
        </form>
      </div>
      <div className="card dashboard-card">
        <h3 className="section-title">Record payment received from client</h3>
        <p className="muted small">
          Applies automatically to oldest open manual invoices first; extra goes to unapplied credit.
        </p>
        <form className="assignment-form" onSubmit={(e) => void submitClientPayment(e)}>
          <div className="assignment-form-grid">
            <label className="small">
              Amount
              <input
                type="number"
                min="0"
                step="0.01"
                className="input"
                value={clientPayAmount}
                onChange={(e) => setClientPayAmount(e.target.value)}
              />
            </label>
            <label className="small">
              Method
              <select
                className="input"
                value={clientPayMethod}
                onChange={(e) => setClientPayMethod(e.target.value as "cash" | "etransfer" | "other")}
              >
                <option value="cash">Cash</option>
                <option value="etransfer">E-transfer</option>
                <option value="other">Other</option>
              </select>
            </label>
            <label className="small">
              Note (optional)
              <input
                className="input"
                value={clientPayNote}
                onChange={(e) => setClientPayNote(e.target.value)}
              />
            </label>
            <label className="small">
              Payment date &amp; time
              <input
                type="datetime-local"
                className="input"
                value={clientPayPaidAt}
                onChange={(e) => setClientPayPaidAt(e.target.value)}
              />
            </label>
          </div>
          <div className="survey-actions">
            <button type="submit" className="btn small primary" disabled={busy}>
              Record payment
            </button>
          </div>
        </form>
      </div>
      <div className="card dashboard-card">
        <h3 className="section-title">Unapplied payments</h3>
        {!billing || (billing.payments ?? []).filter((p) => !p.invoice_id).length === 0 ? (
          <p className="muted small">No unapplied payments/credits.</p>
        ) : (
          <>
            <p className="muted small">
              Unapplied credit:{" "}
              <strong>
                {money(
                  (billing.payments ?? [])
                    .filter((p) => !p.invoice_id)
                    .reduce((sum, p) => sum + p.amount_cents, 0),
                )}
              </strong>{" "}
              — auto-applies to the oldest open invoice when a new invoice or payment is recorded.
              {(() => {
                const hasOpen = (billing.invoices ?? []).some(
                  (inv) =>
                    inv.status !== "paid" &&
                    inv.status !== "void" &&
                    inv.amount_paid_cents < inv.amount_cents,
                );
                return hasOpen ? "" : " No open invoices to apply it to right now.";
              })()}
            </p>
            <ul className="coach-link-list cal-recurring-list">
              {(billing.payments ?? []).filter((p) => !p.invoice_id).map((p: BillingPayment) => (
                <li key={p.id}>
                  <span>
                    <strong>{money(p.amount_cents, p.currency.toUpperCase())}</strong> · {p.method} ·{" "}
                    {formatDateTimeShort(p.paid_at)}
                    {p.note ? ` · ${p.note}` : ""}
                  </span>
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
    </div>
  );
}

function ClientProgramPanel({
  workspaceId,
  clientId,
  templates,
  assignments,
  onChanged,
}: {
  workspaceId: number;
  clientId: number;
  templates: WorkoutTemplate[];
  assignments: Assignment[];
  onChanged: () => Promise<void>;
}) {
  const [templateId, setTemplateId] = useState<number | "">("");
  const [mode, setMode] = useState<"date" | "weekday">("date");
  const [date, setDate] = useState(todayIso());
  const [weekday, setWeekday] = useState(0);
  const [startDate, setStartDate] = useState(todayIso());
  const [endDate, setEndDate] = useState(shiftIsoDate(todayIso(), 27));
  const [notes, setNotes] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [goals, setGoals] = useState<ClientGoal[]>([]);

  useEffect(() => {
    listClientGoals(workspaceId, clientId)
      .then((rows) => setGoals(Array.isArray(rows) ? rows : []))
      .catch(() => {});
  }, [workspaceId, clientId, assignments.length]);

  const activeGoals = goals.filter((g) => g.status === "active");
  const focusNames = activeGoals
    .map((g) => g.exercise_name?.toLowerCase())
    .filter(Boolean) as string[];
  const templateMatchesGoal = (t: WorkoutTemplate) =>
    (t.blocks ?? []).some((b) => focusNames.includes(b.exercise_name.toLowerCase()));

  function startEdit(a: Assignment) {
    setEditingId(a.id);
    setTemplateId(a.template_id);
    setMode(a.scheduled_date ? "date" : "weekday");
    setDate(a.scheduled_date ?? todayIso());
    setWeekday(a.day_of_week ?? 0);
    setStartDate(a.start_date ?? todayIso());
    setEndDate(a.end_date ?? shiftIsoDate(todayIso(), 27));
    setNotes(a.notes ?? "");
    setError(null);
  }

  function cancelEdit() {
    setEditingId(null);
    setTemplateId("");
    setNotes("");
    setError(null);
  }

  async function addAssignment(e: FormEvent) {
    e.preventDefault();
    if (templateId === "") return;
    setSaving(true);
    setError(null);
    try {
      const payload = {
        template_id: Number(templateId),
        scheduled_date: mode === "date" ? date : undefined,
        day_of_week: mode === "weekday" ? weekday : undefined,
        start_date: mode === "weekday" ? startDate : undefined,
        end_date: mode === "weekday" ? endDate : undefined,
        notes: notes.trim() || undefined,
      };
      if (editingId !== null) {
        await updateAssignment(editingId, payload);
      } else {
        await createAssignment({
          client_id: clientId,
          workspace_id: workspaceId > 0 ? workspaceId : undefined,
          ...payload,
        });
      }
      setEditingId(null);
      setNotes("");
      await onChanged();
    } catch (err) {
      setError(err);
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="client-program-panel">
      <form className="card assignment-form" onSubmit={(e) => void addAssignment(e)}>
        <h3 className="section-title">{editingId !== null ? "Edit assignment" : "Assign a workout"}</h3>
        <div className="assignment-form-grid">
          <label className="small">
            Template
            <select className="input" value={templateId} onChange={(e) => setTemplateId(e.target.value === "" ? "" : Number(e.target.value))}>
              <option value="">Choose template…</option>
              {templates.map((t) => (
                <option key={t.id} value={t.id}>
                  {templateMatchesGoal(t) ? "★ " : ""}{t.name}{t.is_builtin ? " (starter)" : ""}
                </option>
              ))}
            </select>
          </label>
          <label className="small">
            Schedule
            <select className="input" value={mode} onChange={(e) => setMode(e.target.value as "date" | "weekday")}>
              <option value="date">Specific date</option>
              <option value="weekday">Repeating weekday</option>
            </select>
          </label>
          {mode === "date" ? (
            <label className="small">
              Date
              <input type="date" className="input" value={date} onChange={(e) => setDate(e.target.value)} />
            </label>
          ) : (
            <>
              <label className="small">
                Weekday
                <select className="input" value={weekday} onChange={(e) => setWeekday(Number(e.target.value))}>
                  {WEEKDAY_NAMES.map((name, i) => (
                    <option key={name} value={i}>{name}</option>
                  ))}
                </select>
              </label>
              <label className="small">
                From
                <input type="date" className="input" value={startDate} onChange={(e) => setStartDate(e.target.value)} />
              </label>
              <label className="small">
                To
                <input type="date" className="input" value={endDate} onChange={(e) => setEndDate(e.target.value)} />
              </label>
            </>
          )}
          <label className="small assignment-notes-field">
            Notes (optional)
            <input className="input" value={notes} onChange={(e) => setNotes(e.target.value)} />
          </label>
        </div>
        {error !== null && <p className="error-text">{errorMessage(error)}</p>}
        <div className="survey-actions">
          <button type="submit" className="btn primary" disabled={saving || templateId === ""}>
            {saving ? "Saving…" : editingId !== null ? "Save changes" : "Assign workout"}
          </button>
          {editingId !== null && (
            <button type="button" className="btn" onClick={cancelEdit}>
              Cancel
            </button>
          )}
        </div>
      </form>

      <h3 className="section-title">Assigned workouts</h3>
      {assignments.length === 0 && <p className="muted small">No assignments yet.</p>}
      <ul className="assignment-list">
        {assignments.map((a) => (
          <li key={a.id} className="card assignment-row">
            <div>
              <strong>{a.template_name}</strong>
              {a.completed_at && <span className="badge"> ✓ Completed</span>}
              <div className="muted small">
                {a.scheduled_date
                  ? formatShortDateWithYear(a.scheduled_date)
                  : `${WEEKDAY_NAMES[a.day_of_week ?? 0]} · ${a.start_date ? formatShortDateWithYear(a.start_date) : "any"} → ${a.end_date ? formatShortDateWithYear(a.end_date) : "ongoing"}`}
              </div>
              {a.notes && <p className="small">{a.notes}</p>}
            </div>
            <span className="coach-link-actions">
              <button type="button" className="btn small" onClick={() => startEdit(a)}>
                Edit
              </button>
              <button
                type="button"
                className="btn small danger-outline"
                onClick={async () => {
                  await deleteAssignment(a.id);
                  await onChanged();
                }}
              >
                Remove
              </button>
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

type EditableTemplateBlock = {
  source_block_id?: number;
  exercise_id: number | null;
  exercise_name: string;
  default_sets: number;
  block_type: "strength" | "conditioning";
  target_reps: string;
  rest_sec: string;
  target_weight: string;
  notes: string;
  superset_group: string;
};

function TrainerProgramsScreen({ workspaceId }: { workspaceId: number }) {
  const [templates, setTemplates] = useState<WorkoutTemplate[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [tab, setTab] = usePersistedTab(
    `gymnote:programs-tab:v1:${workspaceId}`,
    "programs",
    ["programs", "templates"] as const,
  );
  const [designClient, setDesignClient] = useState<RosterClient | null>(null);
  const [clientSelectMode, setClientSelectMode] = useState<
    { mode: "new" } | { mode: "customize"; template: WorkoutTemplate } | null
  >(null);
  const [clientGoals, setClientGoals] = useState<ClientGoal[]>([]);
  const [clientNotes, setClientNotes] = useState<ClientNote[]>([]);
  const [clientSessions, setClientSessions] = useState<SessionSummary[]>([]);
  const [contextLoading, setContextLoading] = useState(false);

  const [editingId, setEditingId] = useState<number | "new" | null>(null);
  const [name, setName] = useState("");
  const [goal, setGoal] = useState<Goal>("custom");
  const [description, setDescription] = useState("");
  const [durationMin, setDurationMin] = useState("");
  const [level, setLevel] = useState("");
  const [tags, setTags] = useState("");
  const [blocks, setBlocks] = useState<EditableTemplateBlock[]>([]);
  const [saving, setSaving] = useState(false);

  const [pickerIdx, setPickerIdx] = useState<number | null>(null);
  const [previewTemplate, setPreviewTemplate] = useState<WorkoutTemplate | null>(null);
  const [assignTemplate, setAssignTemplate] = useState<WorkoutTemplate | null>(null);
  const [progClients, setProgClients] = useState<RosterClient[]>([]);
  const [progClientId, setProgClientId] = useState<number | null>(null);
  const [progPercent, setProgPercent] = useState("");
  const [progLoading, setProgLoading] = useState(false);
  const [progError, setProgError] = useState<unknown>(null);
  const [progBasis, setProgBasis] = useState<Record<string, string>>({});

  const load = useCallback(async () => {
    try {
      const list = await listTemplates(workspaceId > 0 ? { workspace_id: workspaceId } : {});
      setTemplates(Array.isArray(list) ? list : []);
      setError(null);
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, [workspaceId]);

  useEffect(() => {
    void load();
  }, [load]);
  useEffect(() => {
    if (editingId === null) return;
    getWorkspaceClients(workspaceId)
      .then((rows) => setProgClients((Array.isArray(rows) ? rows : []).filter((c) => c.status === "active")))
      .catch(() => setProgClients([]));
  }, [editingId, workspaceId]);

  useEffect(() => {
    if (typeof editingId !== "number" || progClientId === null) return;
    let cancelled = false;
    setProgLoading(true);
    setProgError(null);
    const pct = progPercent.trim() ? Number(progPercent) : undefined;
    getTemplateProgression(editingId, progClientId, pct && pct > 0 ? pct : undefined)
      .then((rows) => {
        if (cancelled) return;
        const suggestions = Array.isArray(rows) ? rows : [];
        const basis: Record<string, string> = {};
        setBlocks((cur) =>
          cur.map((b) => {
            const match =
              suggestions.find((x) => b.source_block_id != null && x.block_id === b.source_block_id) ??
              suggestions.find((x) => x.exercise_name.toLowerCase() === b.exercise_name.trim().toLowerCase());
            if (!match) return b;
            basis[b.exercise_name] = match.basis;
            return {
              ...b,
              target_weight: match.suggested_weight ?? b.target_weight,
              target_reps: match.suggested_reps ?? b.target_reps,
            };
          }),
        );
        setProgBasis(basis);
      })
      .catch((err) => {
        if (!cancelled) setProgError(err);
      })
      .finally(() => {
        if (!cancelled) setProgLoading(false);
      });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [editingId, progClientId, progPercent]);


  useEffect(() => {
    if (!designClient || editingId === null) {
      setClientGoals([]);
      setClientNotes([]);
      setClientSessions([]);
      return;
    }
    let cancelled = false;
    setContextLoading(true);
    Promise.all([
      listClientGoals(workspaceId, designClient.id).catch(() => []),
      listClientNotes(workspaceId, designClient.id).catch(() => []),
      listSessions({ user_id: designClient.id }).catch(() => []),
    ])
      .then(([goals, notes, sessions]) => {
        if (cancelled) return;
        setClientGoals(Array.isArray(goals) ? goals.filter((g) => g.status === "active") : []);
        setClientNotes(Array.isArray(notes) ? notes.slice(0, 4) : []);
        setClientSessions(Array.isArray(sessions) ? sessions.slice(0, 5) : []);
      })
      .finally(() => {
        if (!cancelled) setContextLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [designClient, editingId, workspaceId]);

  const custom = templates.filter((t) => !t.is_builtin);

  function emptyBlock(): EditableTemplateBlock {
    return {
      exercise_id: null,
      exercise_name: "",
      default_sets: 3,
      block_type: "strength",
      target_reps: "",
      rest_sec: "",
      target_weight: "",
      notes: "",
      superset_group: "",
    };
  }

  function startNew() {
    setDesignClient(null);
    setEditingId("new");
    setName("");
    setGoal("custom");
    setDescription("");
    setDurationMin("");
    setLevel("");
    setTags("");
    setBlocks([emptyBlock()]);
    setProgBasis({});
    setProgClientId(null);
    setProgPercent("");
    setProgError(null);
    setError(null);
    setMessage(null);
  }

  function startEdit(t: WorkoutTemplate) {
    setDesignClient(null);
    setEditingId(t.id);
    setName(t.name);
    setGoal(t.goal);
    setDescription(t.description ?? "");
    setDurationMin(t.duration_min != null ? String(t.duration_min) : "");
    setLevel(t.level ?? "");
    setTags(t.tags ?? "");
    setBlocks(
      (t.blocks ?? []).map((b) => ({
        source_block_id: b.id,
        exercise_id: b.exercise_id,
        exercise_name: b.exercise_name,
        default_sets: b.default_sets,
        block_type: b.block_type === "conditioning" ? "conditioning" : "strength",
        target_reps: b.target_reps ?? "",
        rest_sec: b.rest_sec != null ? String(b.rest_sec) : "",
        target_weight: b.target_weight ?? "",
        notes: b.notes ?? "",
        superset_group: b.superset_group != null ? String(b.superset_group) : "",
      })),
    );
    setProgBasis({});
    setProgClientId(designClient?.id ?? null);
    setProgPercent("");
    setProgError(null);
    setError(null);
    setMessage(null);
  }

  function prefillFromTemplate(t: WorkoutTemplate, client: RosterClient) {
    setDesignClient(client);
    setEditingId("new");
    setName(`${t.name} — ${client.name}`);
    setGoal(t.goal);
    setDescription(t.description ?? "");
    setDurationMin(t.duration_min != null ? String(t.duration_min) : "");
    setLevel(t.level ?? "");
    setTags(t.tags ?? "");
    setBlocks(
      (t.blocks ?? []).map((b) => ({
        source_block_id: b.id,
        exercise_id: b.exercise_id,
        exercise_name: b.exercise_name,
        default_sets: b.default_sets,
        block_type: b.block_type === "conditioning" ? "conditioning" : "strength",
        target_reps: b.target_reps ?? "",
        rest_sec: b.rest_sec != null ? String(b.rest_sec) : "",
        target_weight: b.target_weight ?? "",
        notes: b.notes ?? "",
        superset_group: b.superset_group != null ? String(b.superset_group) : "",
      })),
    );
    setProgBasis({});
    setProgClientId(client.id);
    setProgPercent("");
    setProgError(null);
    setError(null);
    setMessage(null);
  }

  function startDesignForClient(client: RosterClient, template?: WorkoutTemplate) {
    setClientSelectMode(null);
    if (template) {
      prefillFromTemplate(template, client);
      return;
    }
    setDesignClient(client);
    setEditingId("new");
    setName(`${client.name} — Custom template`);
    setGoal("custom");
    setDescription("");
    setDurationMin("");
    setLevel("");
    setTags("");
    setBlocks([emptyBlock()]);
    setError(null);
    setMessage(null);
  }

  function addGoalExercise(name: string) {
    setBlocks((cur) => {
      if (cur.some((b) => b.exercise_name.toLowerCase() === name.toLowerCase())) return cur;
      const fresh = emptyBlock();
      fresh.exercise_name = name;
      return [...cur.filter((b) => b.exercise_name.trim()), fresh];
    });
  }

  function updateBlock(idx: number, patch: Partial<EditableTemplateBlock>) {
    setBlocks((cur) => cur.map((b, i) => (i === idx ? { ...b, ...patch } : b)));
  }

  function moveBlock(idx: number, delta: -1 | 1) {
    setBlocks((cur) => {
      const next = [...cur];
      const j = idx + delta;
      if (j < 0 || j >= next.length) return cur;
      [next[idx], next[j]] = [next[j], next[idx]];
      return next;
    });
  }

  function templatePayload() {
    return {
      name: name.trim(),
      goal,
      description: description.trim(),
      duration_min: durationMin.trim() ? Math.max(0, Math.round(Number(durationMin))) : undefined,
      level,
      tags: tags.trim(),
      blocks: blocks
        .filter((b) => b.exercise_name.trim())
        .map((b) => ({
          ...(b.exercise_id != null ? { exercise_id: b.exercise_id } : {}),
          exercise_name: b.exercise_name.trim(),
          default_sets: Math.max(0, Number(b.default_sets) || 0),
          block_type: b.block_type,
          target_reps: b.target_reps.trim(),
          ...(b.rest_sec.trim() ? { rest_sec: Math.max(0, Math.round(Number(b.rest_sec) || 0)) } : {}),
          target_weight: b.target_weight.trim(),
          notes: b.notes.trim(),
          ...(b.superset_group.trim() ? { superset_group: Math.max(1, Math.round(Number(b.superset_group) || 1)) } : {}),
        })),
    };
  }

  async function save(e: FormEvent) {
    e.preventDefault();
    if (!name.trim() || editingId === null) return;
    setSaving(true);
    setError(null);
    setMessage(null);
    try {
      const payload = templatePayload();
      if (designClient) {
        await createTemplate({
          ...payload,
          workspace_id: workspaceId > 0 ? workspaceId : undefined,
        });
        setMessage(`Saved new template copy for ${designClient.name}.`);
      } else if (editingId === "new") {
        await createTemplate({
          ...payload,
          workspace_id: workspaceId > 0 ? workspaceId : undefined,
        });
        setMessage("Template created.");
      } else {
        await updateTemplate(editingId, payload);
        setMessage("Template updated.");
      }
      setEditingId(null);
      setDesignClient(null);
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setSaving(false);
    }
  }

  async function cloneTemplate(t: WorkoutTemplate) {
    setError(null);
    setMessage(null);
    try {
      await createTemplate({
        name: `${t.name} (copy)`,
        goal: t.goal,
        description: t.description,
        duration_min: t.duration_min ?? undefined,
        level: t.level,
        tags: t.tags,
        workspace_id: workspaceId > 0 ? workspaceId : undefined,
        blocks: (t.blocks ?? []).map((b) => ({
          ...(b.exercise_id != null ? { exercise_id: b.exercise_id } : {}),
          exercise_name: b.exercise_name,
          muscle_group: b.muscle_group ?? undefined,
          block_type: b.block_type === "conditioning" ? "conditioning" : "strength",
          default_sets: b.default_sets,
          target_reps: b.target_reps,
          ...(b.rest_sec != null ? { rest_sec: b.rest_sec } : {}),
          target_weight: b.target_weight,
          notes: b.notes,
          ...(b.superset_group != null ? { superset_group: b.superset_group } : {}),
        })),
      });
      setMessage(`Duplicated "${t.name}".`);
      await load();
    } catch (err) {
      setError(err);
    }
  }

  async function archiveTemplate(t: WorkoutTemplate) {
    if (!window.confirm("Archive template " + t.name + "?")) return;
    setError(null);
    try {
      await deleteTemplate(t.id);
      await load();
    } catch (err) {
      setError(err);
    }
  }

  const blockSummary = (t: WorkoutTemplate) => {
    const totalSets = (t.blocks ?? []).reduce((sum, b) => sum + (b.default_sets || 0), 0);
    return `${(t.blocks ?? []).length} exercise${(t.blocks ?? []).length === 1 ? "" : "s"} · ${totalSets} set${totalSets === 1 ? "" : "s"}`;
  };

  return (
    <section className="screen trainer-programs-screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Programs</h2>
        {tab === "templates" && (
          <div className="coach-link-actions">
            <button type="button" className="btn" onClick={() => setClientSelectMode({ mode: "new" })}>
              Design for client
            </button>
            <button type="button" className="btn primary" onClick={startNew}>
              + New template
            </button>
          </div>
        )}
      </div>
      <div className="program-tabs" role="tablist" aria-label="Programs sections">
        <button
          type="button"
          role="tab"
          aria-selected={tab === "programs"}
          className={"pill" + (tab === "programs" ? " active" : "")}
          onClick={() => setTab("programs")}
        >
          Multi-week programs
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === "templates"}
          className={"pill" + (tab === "templates" ? " active" : "")}
          onClick={() => setTab("templates")}
        >
          Workout templates
        </button>
      </div>
      {tab === "templates" && (
      <>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {message && <p className="auth-ok">{message}</p>}

      {loading && <p className="muted">Loading templates…</p>}
      <ul className="program-grid">
        {custom.map((t) => (
          <li
            key={t.id}
            className="card program-card"
            role="button"
            tabIndex={0}
            onClick={(e) => {
              if ((e.target as HTMLElement).closest("button, summary, details, a, input, select, textarea")) return;
              setPreviewTemplate(t);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                setPreviewTemplate(t);
              }
            }}
          >
            <div className="program-card-head">
              <strong>{t.name}</strong>
              <div className="program-card-badges">
                <span className="badge goal">{GOAL_LABELS[t.goal] ?? t.goal}</span>
                {t.level && <span className="badge">{capitalize(t.level)}</span>}
                {t.duration_min != null && t.duration_min > 0 && (
                  <span className="badge">{t.duration_min} min</span>
                )}
              </div>
            </div>
            {t.description && <p className="small program-card-desc">{t.description}</p>}
            {t.tags && (
              <div className="program-card-tags">
                {t.tags.split(",").map((tag) => tag.trim()).filter(Boolean).slice(0, 4).map((tag) => (
                  <span key={tag} className="badge tag-badge" style={tagStyle(tag)}>{tag}</span>
                ))}
                {t.tags.split(",").map((tag) => tag.trim()).filter(Boolean).length > 4 && (
                  <span className="muted small">+{t.tags.split(",").map((tag) => tag.trim()).filter(Boolean).length - 4}</span>
                )}
              </div>
            )}
            <div className="program-card-foot">
              <span>{blockSummary(t)}</span>
              {t.assigned_count > 0 && (
                <span>Assigned to {t.assigned_count}</span>
              )}
            </div>
          </li>
        ))}
      </ul>
      {!loading && custom.length === 0 && (
        <p className="muted">No custom templates yet. Create one to assign to clients.</p>
      )}

      {editingId !== null && (
        <div className="modal-backdrop" role="presentation">
          <div
            className="card modal program-modal"
            role="dialog"
            aria-modal="true"
            aria-label={editingId === "new" ? "New template" : "Edit template"}
          >
            <div className="modal-head">
              <h3>
                {designClient
                  ? `Design for ${designClient.name}`
                  : editingId === "new"
                    ? "New template"
                    : "Edit template"}
              </h3>
              <button
                type="button"
                className="btn icon"
                onClick={() => {
                  setEditingId(null);
                  setDesignClient(null);
                }}
                aria-label="Close template editor"
              >
                ✕
              </button>
            </div>
            {designClient && (
              <div className="program-client-context card">
                <div className="program-card-head">
                  <strong>Client context · {designClient.name}</strong>
                  {contextLoading && <span className="muted small">Loading…</span>}
                </div>
                <div className="program-context-section">
                  <h4 className="section-title">Active goals</h4>
                  {clientGoals.length === 0 ? (
                    <p className="muted small">No active goals.</p>
                  ) : (
                    <ul className="program-context-list small">
                      {clientGoals.map((g) => (
                        <li key={g.id}>
                          <span>
                            <strong>{g.title}</strong>
                            {g.exercise_name ? ` · ${g.exercise_name}` : ""}
                            {g.current_value != null || g.target_value != null
                              ? ` · ${g.current_value ?? "—"} / ${g.target_value ?? "—"} ${g.unit ?? ""}`
                              : ""}
                            {g.progress_percent != null ? ` (${g.progress_percent}%)` : ""}
                          </span>
                          {g.exercise_name && (
                            <button
                              type="button"
                              className="btn small"
                              onClick={() => addGoalExercise(g.exercise_name as string)}
                            >
                              + Add
                            </button>
                          )}
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
                {clientNotes.length > 0 && (
                  <div className="program-context-section">
                    <h4 className="section-title">Recent coach notes</h4>
                    <ul className="program-context-list small">
                      {clientNotes.map((n) => (
                        <li key={n.id}>
                          <span className="muted">{formatShortDate(n.created_at.slice(0, 10))}</span>{" "}
                          {n.body}
                        </li>
                      ))}
                    </ul>
                  </div>
                )}
                {clientSessions.length > 0 && (
                  <div className="program-context-section">
                    <h4 className="section-title">Recent sessions</h4>
                    <ul className="program-context-list small">
                      {clientSessions.map((s) => (
                        <li key={s.id}>
                          <span>{s.title}</span>
                          <span className="muted">{formatShortDate(s.session_date)}</span>
                        </li>
                      ))}
                    </ul>
                  </div>
                )}
              </div>
            )}
            <form className="assignment-form" onSubmit={(e) => void save(e)}>
              <div className="exercise-form-grid">
                <label className="small">
                  Name
                  <input className="input" value={name} onChange={(e) => setName(e.target.value)} required />
                </label>
                <label className="small">
                  Goal
                  <select className="input" value={goal} onChange={(e) => setGoal(e.target.value as Goal)}>
                    {GOALS.map((g) => (
                      <option key={g} value={g}>{GOAL_LABELS[g]}</option>
                    ))}
                  </select>
                </label>
                <label className="small">
                  Level
                  <select className="input" value={level} onChange={(e) => setLevel(e.target.value)}>
                    <option value="">Any level</option>
                    <option value="beginner">Beginner</option>
                    <option value="intermediate">Intermediate</option>
                    <option value="advanced">Advanced</option>
                  </select>
                </label>
                <label className="small">
                  Duration (minutes)
                  <input
                    className="input"
                    type="number"
                    min={0}
                    max={1440}
                    value={durationMin}
                    onChange={(e) => setDurationMin(e.target.value)}
                    placeholder="e.g. 60"
                  />
                </label>
                <label className="small wide">
                  Tags (comma-separated)
                  <input
                    className="input"
                    value={tags}
                    onChange={(e) => setTags(e.target.value)}
                    placeholder="e.g. hypertrophy, upper body, 4 weeks"
                  />
                </label>
                <label className="small wide">
                  Description
                  <textarea
                    className="input exercise-textarea"
                    value={description}
                    onChange={(e) => setDescription(e.target.value)}
                    placeholder="What is this template for?"
                  />
                </label>
              </div>

              {editingId !== null && (
                <div className="progression-panel">
                  <div className="program-block-exercise">
                    <strong className="small">Auto-progression</strong>
                    {editingId === "new" && (
                      <span className="muted small">Save the template first to load client history.</span>
                    )}
                  </div>
                  <div className="program-block-fields">
                    <label className="small">
                      Client history
                      <select
                        className="input"
                        value={progClientId ?? ""}
                        disabled={editingId === "new"}
                        onChange={(e) => {
                          setProgBasis({});
                          setProgClientId(e.target.value ? Number(e.target.value) : null);
                        }}
                      >
                        <option value="">No client selected</option>
                        {progClients.map((c) => (
                          <option key={c.id} value={c.id}>{c.name}</option>
                        ))}
                      </select>
                    </label>
                    <label className="small">
                      % 1RM (optional)
                      <input
                        className="input"
                        type="number"
                        min={1}
                        max={100}
                        value={progPercent}
                        disabled={editingId === "new" || progClientId === null}
                        placeholder="e.g. 75"
                        onChange={(e) => setProgPercent(e.target.value)}
                      />
                    </label>
                    <div className="small">
                      {progLoading
                        ? "Calculating…"
                        : editingId === "new" || progClientId === null
                          ? "Select a client to preview suggestions."
                          : "Suggestions apply as you change the client or % 1RM."}
                    </div>
                  </div>
                  {progError !== null && <p className="error-text small">{errorMessage(progError)}</p>}
                  {Object.keys(progBasis).length > 0 && (
                    <ul className="progression-basis small">
                      {Object.entries(progBasis).map(([ex, basis]) => (
                        <li key={ex}><strong>{ex}:</strong> {basis}</li>
                      ))}
                    </ul>
                  )}
                </div>
              )}

              <div className="program-block-editor">
                {blocks.map((b, idx) => (
                  <div key={idx} className="program-block-card">
                    <div className="program-block-exercise">
                      <button
                        type="button"
                        className="btn small"
                        onClick={() => setPickerIdx(idx)}
                      >
                        {b.exercise_name || "Choose exercise"}
                      </button>
                      {b.exercise_name && (
                        <button
                          type="button"
                          className="btn icon"
                          onClick={() => updateBlock(idx, { exercise_id: null, exercise_name: "" })}
                          aria-label="Clear exercise"
                        >
                          ✕
                        </button>
                      )}
                      <span className="muted small">#{idx + 1}</span>
                      <span className="program-block-move">
                        <button type="button" className="btn icon" onClick={() => moveBlock(idx, -1)} aria-label="Move up">↑</button>
                        <button type="button" className="btn icon" onClick={() => moveBlock(idx, 1)} aria-label="Move down">↓</button>
                        <button
                          type="button"
                          className="btn icon"
                          onClick={() => setBlocks((cur) => cur.filter((_, i) => i !== idx))}
                          aria-label="Remove exercise"
                        >
                          ✕
                        </button>
                      </span>
                    </div>
                    <div className="program-block-fields">
                      <label className="small">
                        Sets
                        <input
                          className="input"
                          type="number"
                          min={0}
                          max={50}
                          value={b.default_sets}
                          onChange={(e) => updateBlock(idx, { default_sets: Number(e.target.value) })}
                          aria-label="Default sets"
                        />
                      </label>
                      <label className="small">
                        Type
                        <select
                          className="input"
                          value={b.block_type}
                          onChange={(e) => updateBlock(idx, { block_type: e.target.value as "strength" | "conditioning" })}
                        >
                          <option value="strength">Strength</option>
                          <option value="conditioning">Conditioning</option>
                        </select>
                      </label>
                      <label className="small">
                        Target reps
                        <input
                          className="input"
                          value={b.target_reps}
                          onChange={(e) => updateBlock(idx, { target_reps: e.target.value })}
                          placeholder="8-10"
                        />
                      </label>
                      <label className="small">
                        Rest (sec)
                        <input
                          className="input"
                          type="number"
                          min={0}
                          max={7200}
                          value={b.rest_sec}
                          onChange={(e) => updateBlock(idx, { rest_sec: e.target.value })}
                          placeholder="90"
                        />
                      </label>
                      <label className="small">
                        Target weight / RPE
                        <input
                          className="input"
                          value={b.target_weight}
                          onChange={(e) => updateBlock(idx, { target_weight: e.target.value })}
                          placeholder="RPE 8 / 70% 1RM"
                        />
                      </label>
                      <label className="small">
                        Superset #
                        <input
                          className="input"
                          type="number"
                          min={1}
                          max={20}
                          value={b.superset_group}
                          onChange={(e) => updateBlock(idx, { superset_group: e.target.value })}
                          placeholder="—"
                        />
                      </label>
                      <label className="small program-block-notes">
                        Notes / cues
                        <input
                          className="input"
                          value={b.notes}
                          onChange={(e) => updateBlock(idx, { notes: e.target.value })}
                          placeholder="Tempo or coaching cue"
                        />
                      </label>
                    </div>
                  </div>
                ))}
              </div>
              <div className="survey-actions">
                <button
                  type="button"
                  className="btn small"
                  onClick={() => setBlocks((cur) => [...cur, emptyBlock()])}
                >
                  + Add exercise
                </button>
                <button type="submit" className="btn primary" disabled={saving}>
                  {saving ? "Saving…" : "Save template"}
                </button>
                <button
                  type="button"
                  className="btn"
                  onClick={() => {
                    setEditingId(null);
                    setDesignClient(null);
                  }}
                >
                  Cancel
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {clientSelectMode !== null && (
        <ProgramClientSelectModal
          workspaceId={workspaceId}
          title={clientSelectMode.mode === "new" ? "Design a template for a client" : `Customize “${clientSelectMode.template.name}” for a client`}
          onClose={() => setClientSelectMode(null)}
          onSelect={(client) =>
            startDesignForClient(
              client,
              clientSelectMode.mode === "customize" ? clientSelectMode.template : undefined,
            )
          }
        />
      )}

      {pickerIdx !== null && (
        <ProgramExercisePicker
          onPick={(ex) => {
            updateBlock(pickerIdx, { exercise_id: ex.id, exercise_name: ex.name });
            setPickerIdx(null);
          }}
          onClose={() => setPickerIdx(null)}
        />
      )}

      {previewTemplate && (
        <div className="modal-backdrop" role="presentation" onClick={() => setPreviewTemplate(null)}>
          <div
            className="card modal program-modal"
            role="dialog"
            aria-modal="true"
            aria-label={`Preview ${previewTemplate.name}`}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-head">
              <h3>{previewTemplate.name}</h3>
              <button type="button" className="btn icon" onClick={() => setPreviewTemplate(null)} aria-label="Close preview">
                ✕
              </button>
            </div>
            <WorkoutPreviewView template={previewTemplate} />
            <div className="survey-actions">
              <button
                type="button"
                className="btn primary"
                onClick={() => {
                  const t = previewTemplate;
                  setPreviewTemplate(null);
                  startEdit(t);
                }}
              >
                Edit
              </button>
              <button
                type="button"
                className="btn"
                onClick={() => {
                  const t = previewTemplate;
                  setPreviewTemplate(null);
                  setAssignTemplate(t);
                }}
              >
                Assign
              </button>
              <button
                type="button"
                className="btn"
                onClick={() => {
                  const t = previewTemplate;
                  setPreviewTemplate(null);
                  void cloneTemplate(t);
                }}
              >
                Duplicate
              </button>
              <button
                type="button"
                className="btn"
                onClick={() => {
                  const t = previewTemplate;
                  setPreviewTemplate(null);
                  setClientSelectMode({ mode: "customize", template: t });
                }}
              >
                Customize for client
              </button>
              <button
                type="button"
                className="btn danger-outline"
                onClick={() => {
                  const t = previewTemplate;
                  setPreviewTemplate(null);
                  void archiveTemplate(t);
                }}
              >
                Archive
              </button>
            </div>
          </div>
        </div>
      )}

      {assignTemplate && (
        <ProgramAssignModal
          template={assignTemplate}
          workspaceId={workspaceId}
          onClose={() => setAssignTemplate(null)}
          onAssigned={async () => {
            setAssignTemplate(null);
            setMessage(`Assigned "${assignTemplate.name}".`);
            await load();
          }}
        />
      )}
      </>
      )}
      {tab === "programs" && (
        <ProgramsV2Panel workspaceId={workspaceId} templates={templates} />
      )}
    </section>
  );
}

function WorkoutPreviewView({ template }: { template: WorkoutTemplate }) {
  const blocks = template.blocks ?? [];
  return (
    <div className="session-view workout-preview">
      <div className="card session-header">
        <div>
          <h2>{template.name}</h2>
          <p className="muted small" style={{ margin: "4px 0 0" }}>
            {GOAL_LABELS[template.goal] ?? template.goal}
            {template.level ? ` · ${capitalize(template.level)}` : ""}
            {template.duration_min ? ` · ~${template.duration_min} min` : ""}
          </p>
        </div>
        <div className="exercise-detail-tags">
          {template.assigned_count > 0 && (
            <span className="badge reviewed-badge">Assigned to {template.assigned_count}</span>
          )}
        </div>
      </div>
      {template.description && (
        <div className="card">
          <p className="small exercise-multiline" style={{ margin: 0 }}>{template.description}</p>
        </div>
      )}
      {blocks.length === 0 && (
        <div className="card">
          <p className="muted small" style={{ margin: 0 }}>No exercises in this workout.</p>
        </div>
      )}
      {blocks.map((b, idx) => (
        <article key={b.id} className="card block">
          <div className="block-header">
            <h3>
              {b.superset_group != null && <span className="superset-badge">SS {b.superset_group}</span>}
              {idx + 1}. {b.exercise_name}
            </h3>
            <div className="block-header-right">
              <span className="block-tags">
                {b.muscle_group && <span className="badge muscle">{capitalize(b.muscle_group)}</span>}
                <span className={"badge " + b.block_type}>{b.block_type}</span>
              </span>
            </div>
          </div>
          {b.notes && <p className="muted small" style={{ margin: "0 0 8px" }}>{b.notes}</p>}
          {b.block_type === "strength" ? (
            <table className="sets-table preview-sets">
              <thead>
                <tr>
                  <th>Set</th>
                  <th>Target weight / RPE</th>
                  <th>Target reps</th>
                  <th>Rest</th>
                  <th className="center">Done</th>
                </tr>
              </thead>
              <tbody>
                {Array.from({ length: Math.max(1, b.default_sets) }).map((_, i) => (
                  <tr key={i} className="set-main-row">
                    <td>{i + 1}</td>
                    <td>{b.target_weight || "—"}</td>
                    <td>{b.target_reps || "—"}</td>
                    <td>{b.rest_sec ? `${b.rest_sec}s` : "—"}</td>
                    <td className="center"><span className="preview-check" aria-hidden="true">☐</span></td>
                  </tr>
                ))}
              </tbody>
            </table>
          ) : (
            <div className="preview-conditioning small">
              <strong>{b.default_sets} round{b.default_sets === 1 ? "" : "s"} / intervals</strong>
              {b.target_reps ? ` · ${b.target_reps}` : ""}
              {b.target_weight ? ` · ${b.target_weight}` : ""}
              {b.rest_sec ? ` · ${b.rest_sec}s rest` : ""}
            </div>
          )}
        </article>
      ))}
      {template.tags && (
        <div className="exercise-detail-tags">
          {template.tags.split(",").map((t) => t.trim()).filter(Boolean).map((t) => (
            <span key={t} className="badge">{t}</span>
          ))}
        </div>
      )}
    </div>
  );
}

type EditableProgramDay = {
  day_of_week: number;
  template_id: string;
  notes: string;
};

type EditableProgramWeek = {
  title: string;
  phase: string;
  notes: string;
  days: EditableProgramDay[];
};

function ProgramsV2Panel({
  workspaceId,
  templates,
}: {
  workspaceId: number;
  templates: WorkoutTemplate[];
}) {
  const [programs, setPrograms] = useState<Program[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<number | "new" | null>(null);
  const [name, setName] = useState("");
  const [goal, setGoal] = useState<Goal>("custom");
  const [level, setLevel] = useState("");
  const [tags, setTags] = useState("");
  const [description, setDescription] = useState("");
  const [weeks, setWeeks] = useState<EditableProgramWeek[]>([]);
  const [saving, setSaving] = useState(false);
  const [preview, setPreview] = useState<Program | null>(null);
  const [previewCalendar, setPreviewCalendar] = useState(false);
  const [previewSel, setPreviewSel] = useState<{ weekIdx: number; dayIdx: number | null }>({ weekIdx: 0, dayIdx: null });
  const [assignTarget, setAssignTarget] = useState<Program | null>(null);

  useEffect(() => {
    if (!preview) return;
    let wi = 0;
    let di: number | null = null;
    preview.weeks.some((w, i) => {
      const j = w.days.findIndex((d) => d.template_id != null);
      if (j >= 0) {
        wi = i;
        di = j;
        return true;
      }
      return false;
    });
    setPreviewSel({ weekIdx: wi, dayIdx: di });
  }, [preview]);

  const load = useCallback(async () => {
    try {
      setPrograms(await listPrograms(workspaceId > 0 ? workspaceId : undefined));
      setError(null);
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, [workspaceId]);

  useEffect(() => {
    void load();
  }, [load]);

  const templateName = (id: number | null | undefined) => {
    if (id == null) return "Rest / no template";
    return templates.find((t) => t.id === id)?.name ?? `Template #${id}`;
  };

  function emptyDay(usedWeekdays: number[] = []): EditableProgramDay {
    for (let d = 0; d < 7; d++) {
      if (!usedWeekdays.includes(d)) return { day_of_week: d, template_id: "", notes: "" };
    }
    return { day_of_week: 0, template_id: "", notes: "" };
  }

  function emptyWeek(): EditableProgramWeek {
    return { title: "", phase: "", notes: "", days: [] };
  }

  function startNew() {
    setEditingId("new");
    setName("");
    setGoal("custom");
    setLevel("");
    setTags("");
    setDescription("");
    setWeeks([emptyWeek()]);
    setError(null);
    setMessage(null);
  }

  function startEdit(p: Program) {
    setEditingId(p.id);
    setName(p.name);
    setGoal(p.goal);
    setLevel(p.level ?? "");
    setTags(p.tags ?? "");
    setDescription(p.description ?? "");
    setWeeks(
      (p.weeks ?? []).map((w) => ({
        title: w.title ?? "",
        phase: w.phase ?? "",
        notes: w.notes ?? "",
        days: (w.days ?? []).map((d) => ({
          day_of_week: d.day_of_week,
          template_id: d.template_id != null ? String(d.template_id) : "",
          notes: d.notes ?? "",
        })),
      })),
    );
    setError(null);
    setMessage(null);
  }

  function updateWeek(idx: number, patch: Partial<EditableProgramWeek>) {
    setWeeks((cur) => cur.map((w, i) => (i === idx ? { ...w, ...patch } : w)));
  }

  function updateDay(wIdx: number, dIdx: number, patch: Partial<EditableProgramDay>) {
    setWeeks((cur) =>
      cur.map((w, i) =>
        i === wIdx
          ? { ...w, days: w.days.map((d, j) => (j === dIdx ? { ...d, ...patch } : d)) }
          : w,
      ),
    );
  }

  function addDay(wIdx: number) {
    setWeeks((cur) =>
      cur.map((w, i) =>
        i === wIdx ? { ...w, days: [...w.days, emptyDay(w.days.map((d) => d.day_of_week))] } : w,
      ),
    );
  }

  function removeDay(wIdx: number, dIdx: number) {
    setWeeks((cur) =>
      cur.map((w, i) => (i === wIdx ? { ...w, days: w.days.filter((_, j) => j !== dIdx) } : w)),
    );
  }

  function duplicateWeek(wIdx: number) {
    setWeeks((cur) => {
      const copy = cur[wIdx];
      if (!copy) return cur;
      const next = [...cur];
      next.splice(wIdx + 1, 0, {
        ...copy,
        days: copy.days.map((d) => ({ ...d })),
      });
      return next;
    });
  }

  function moveWeek(wIdx: number, delta: -1 | 1) {
    setWeeks((cur) => {
      const next = [...cur];
      const j = wIdx + delta;
      if (j < 0 || j >= next.length) return cur;
      [next[wIdx], next[j]] = [next[j], next[wIdx]];
      return next;
    });
  }

  function programPayload() {
    const inputWeeks: ProgramWeekInput[] = weeks.map((w) => ({
      title: w.title.trim(),
      phase: w.phase.trim(),
      notes: w.notes.trim(),
      days: w.days.map((d) => ({
        day_of_week: d.day_of_week,
        template_id: d.template_id ? Number(d.template_id) : null,
        notes: d.notes.trim(),
      })),
    }));
    return {
      name: name.trim(),
      goal,
      level,
      tags: tags.trim(),
      description: description.trim(),
      weeks: inputWeeks,
    };
  }

  async function save(e: FormEvent) {
    e.preventDefault();
    if (!name.trim() || editingId === null) return;
    setSaving(true);
    setError(null);
    setMessage(null);
    try {
      if (editingId === "new") {
        await createProgram({
          ...programPayload(),
          workspace_id: workspaceId > 0 ? workspaceId : undefined,
        });
        setMessage("Program created.");
      } else {
        await updateProgram(editingId, programPayload());
        setMessage("Program updated.");
      }
      setEditingId(null);
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setSaving(false);
    }
  }

  async function duplicateProgram(p: Program) {
    setError(null);
    setMessage(null);
    try {
      await createProgram({
        name: `${p.name} (copy)`,
        workspace_id: workspaceId > 0 ? workspaceId : undefined,
        description: p.description,
        goal: p.goal,
        level: p.level,
        tags: p.tags,
        weeks: (p.weeks ?? []).map((w) => ({
          title: w.title,
          phase: w.phase,
          notes: w.notes,
          days: (w.days ?? []).map((d) => ({
            day_of_week: d.day_of_week,
            template_id: d.template_id,
            notes: d.notes,
          })),
        })),
      });
      setMessage(`Duplicated "${p.name}".`);
      await load();
    } catch (err) {
      setError(err);
    }
  }

  async function archiveProgram(p: Program) {
    if (!window.confirm(`Archive program "${p.name}"?`)) return;
    setError(null);
    try {
      await deleteProgram(p.id);
      setMessage(`Archived "${p.name}".`);
      await load();
    } catch (err) {
      setError(err);
    }
  }

  const programSessionCount = (p: Program) =>
    (p.weeks ?? []).reduce(
      (sum, w) => sum + (w.days ?? []).filter((d) => d.template_id != null).length,
      0,
    );

  return (
    <div className="programs-v2-panel">
      <div className="programs-v2-actions">
        <button type="button" className="btn primary" onClick={startNew}>
          + New program
        </button>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {message && <p className="auth-ok">{message}</p>}
      {loading && <p className="muted">Loading programs…</p>}
      {!loading && programs.length === 0 && (
        <div className="card dashboard-card">
          <p className="muted" style={{ margin: 0 }}>
            No multi-week programs yet. Create one with weeks, days and templates.
          </p>
        </div>
      )}
      <ul className="program-grid">
        {programs.map((p) => (
          <li
            key={p.id}
            className="card program-card"
            role="button"
            tabIndex={0}
            onClick={(e) => {
              if ((e.target as HTMLElement).closest("button, summary, details, a, input, select, textarea")) return;
              setPreviewCalendar(false);
              setPreview(p);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                setPreviewCalendar(false);
                setPreview(p);
              }
            }}
          >
            <div className="program-card-head">
              <strong>{p.name}</strong>
              <div className="program-card-badges">
                <span className="badge goal">{GOAL_LABELS[p.goal] ?? p.goal}</span>
                {p.level && <span className="badge">{capitalize(p.level)}</span>}
                <span className="badge">{p.duration_weeks} week{p.duration_weeks === 1 ? "" : "s"}</span>
              </div>
            </div>
            {p.description && <p className="small program-card-desc">{p.description}</p>}
            {p.tags && (
              <div className="program-card-tags">
                {p.tags.split(",").map((tag) => tag.trim()).filter(Boolean).slice(0, 4).map((tag) => (
                  <span key={tag} className="badge tag-badge" style={tagStyle(tag)}>{tag}</span>
                ))}
                {p.tags.split(",").map((tag) => tag.trim()).filter(Boolean).length > 4 && (
                  <span className="muted small">+{p.tags.split(",").map((tag) => tag.trim()).filter(Boolean).length - 4}</span>
                )}
              </div>
            )}
            <div className="program-card-foot">
              <span>
                {p.weeks.length} week{p.weeks.length === 1 ? "" : "s"} · {programSessionCount(p)} sessions
              </span>
              {p.assigned_count > 0 && (
                <span>Assigned to {p.assigned_count}</span>
              )}
            </div>
          </li>
        ))}
      </ul>

      {editingId !== null && (
        <div className="modal-backdrop" role="presentation">
          <div
            className="card modal program-modal"
            role="dialog"
            aria-modal="true"
            aria-label={editingId === "new" ? "New program" : "Edit program"}
          >
            <div className="modal-head">
              <h3>{editingId === "new" ? "New multi-week program" : "Edit program"}</h3>
              <button type="button" className="btn icon" onClick={() => setEditingId(null)} aria-label="Close program editor">
                ✕
              </button>
            </div>
            <form className="assignment-form" onSubmit={(e) => void save(e)}>
              <div className="exercise-form-grid">
                <label className="small">
                  Name
                  <input className="input" value={name} onChange={(e) => setName(e.target.value)} required />
                </label>
                <label className="small">
                  Goal
                  <select className="input" value={goal} onChange={(e) => setGoal(e.target.value as Goal)}>
                    {GOALS.map((g) => (
                      <option key={g} value={g}>{GOAL_LABELS[g]}</option>
                    ))}
                  </select>
                </label>
                <label className="small">
                  Level
                  <select className="input" value={level} onChange={(e) => setLevel(e.target.value)}>
                    <option value="">Any level</option>
                    <option value="beginner">Beginner</option>
                    <option value="intermediate">Intermediate</option>
                    <option value="advanced">Advanced</option>
                  </select>
                </label>
                <label className="small">
                  Tags (comma-separated)
                  <input className="input" value={tags} onChange={(e) => setTags(e.target.value)} placeholder="e.g. strength, 4 weeks" />
                </label>
                <label className="small wide">
                  Description
                  <textarea
                    className="input exercise-textarea"
                    value={description}
                    onChange={(e) => setDescription(e.target.value)}
                    placeholder="Program overview / goal"
                  />
                </label>
              </div>

              <div className="program-weeks-editor">
                {weeks.map((w, wIdx) => (
                  <div key={wIdx} className="program-week-card">
                    <div className="program-week-head">
                      <strong>Week {wIdx + 1}</strong>
                      <span className="program-block-move">
                        <button type="button" className="btn icon" onClick={() => moveWeek(wIdx, -1)} aria-label="Move week up">↑</button>
                        <button type="button" className="btn icon" onClick={() => moveWeek(wIdx, 1)} aria-label="Move week down">↓</button>
                        <button type="button" className="btn small" onClick={() => duplicateWeek(wIdx)}>Duplicate week</button>
                        <button
                          type="button"
                          className="btn small danger-outline"
                          disabled={weeks.length <= 1}
                          onClick={() => setWeeks((cur) => cur.filter((_, i) => i !== wIdx))}
                        >
                          Remove week
                        </button>
                      </span>
                    </div>
                    <div className="program-week-meta">
                      <label className="small">
                        Title / focus
                        <input
                          className="input"
                          value={w.title}
                          onChange={(e) => updateWeek(wIdx, { title: e.target.value })}
                          placeholder="e.g. Foundation"
                        />
                      </label>
                      <label className="small">
                        Phase
                        <input
                          className="input"
                          value={w.phase}
                          onChange={(e) => updateWeek(wIdx, { phase: e.target.value })}
                          placeholder="e.g. Accumulation"
                        />
                      </label>
                      <label className="small">
                        Week notes
                        <input
                          className="input"
                          value={w.notes}
                          onChange={(e) => updateWeek(wIdx, { notes: e.target.value })}
                          placeholder="Volume/deload notes"
                        />
                      </label>
                    </div>
                    <div className="program-week-days">
                      {w.days.map((d, dIdx) => (
                        <div key={dIdx} className="program-week-day-row">
                          <label className="small">
                            Day
                            <select
                              className="input"
                              value={d.day_of_week}
                              onChange={(e) => updateDay(wIdx, dIdx, { day_of_week: Number(e.target.value) })}
                            >
                              {WEEKDAY_NAMES.map((dn, i) => (
                                <option key={dn} value={i}>{dn}</option>
                              ))}
                            </select>
                          </label>
                          <label className="small program-day-template">
                            Workout template
                            <select
                              className="input"
                              value={d.template_id}
                              onChange={(e) => updateDay(wIdx, dIdx, { template_id: e.target.value })}
                            >
                              <option value="">Rest / no template</option>
                              {templates.map((t) => (
                                <option key={t.id} value={t.id}>
                                  {t.name}{t.is_builtin ? " (built-in)" : ""}
                                </option>
                              ))}
                            </select>
                          </label>
                          <label className="small">
                            Notes
                            <input
                              className="input"
                              value={d.notes}
                              onChange={(e) => updateDay(wIdx, dIdx, { notes: e.target.value })}
                              placeholder="Optional cue"
                            />
                          </label>
                          <button
                            type="button"
                            className="btn icon"
                            onClick={() => removeDay(wIdx, dIdx)}
                            aria-label="Remove day"
                          >
                            ✕
                          </button>
                        </div>
                      ))}
                      <button type="button" className="btn small" onClick={() => addDay(wIdx)}>
                        + Add day
                      </button>
                    </div>
                  </div>
                ))}
              </div>
              <div className="survey-actions">
                <button type="button" className="btn small" onClick={() => setWeeks((cur) => [...cur, emptyWeek()])}>
                  + Add week
                </button>
                <button type="submit" className="btn primary" disabled={saving}>
                  {saving ? "Saving…" : "Save program"}
                </button>
                <button type="button" className="btn" onClick={() => setEditingId(null)}>Cancel</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {preview && (
        <div className="modal-backdrop" role="presentation" onClick={() => setPreview(null)}>
          <div
            className="card modal program-modal"
            role="dialog"
            aria-modal="true"
            aria-label={`Preview ${preview.name}`}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-head">
              <h3>{preview.name}</h3>
              <button type="button" className="btn icon" onClick={() => setPreview(null)} aria-label="Close preview">✕</button>
            </div>
            <div className="exercise-detail-tags">
              <span className="badge">{GOAL_LABELS[preview.goal] ?? preview.goal}</span>
              {preview.level && <span className="badge">{capitalize(preview.level)}</span>}
              <span className="badge">{preview.duration_weeks} week{preview.duration_weeks === 1 ? "" : "s"}</span>
              {preview.tags && preview.tags.split(",").map((t) => t.trim()).filter(Boolean).map((t) => (
                <span key={t} className="badge">{t}</span>
              ))}
            </div>
            {preview.description && <p className="small exercise-multiline" style={{ margin: 0 }}>{preview.description}</p>}
            <div className="program-preview-view-toggle filter-pills">
              <button
                type="button"
                className={"pill" + (!previewCalendar ? " active" : "")}
                onClick={() => setPreviewCalendar(false)}
              >
                Workout view
              </button>
              <button
                type="button"
                className={"pill" + (previewCalendar ? " active" : "")}
                onClick={() => setPreviewCalendar(true)}
              >
                Calendar view
              </button>
            </div>
            {previewCalendar ? (
              <div className="program-calendar" role="table" aria-label={`${preview.name} calendar`}>
                <div className="program-calendar-row program-calendar-head" role="row">
                  <span className="program-calendar-week" role="columnheader">Week</span>
                  {WEEKDAY_NAMES.map((d) => (
                    <span key={d} role="columnheader">{d}</span>
                  ))}
                </div>
                {preview.weeks.map((w, wIdx) => (
                  <div key={w.id} className="program-calendar-row" role="row">
                    <div className="program-calendar-week" role="rowheader">
                      <strong>W{w.week_number}</strong>
                      {w.title && <span className="muted small">{w.title}</span>}
                      {w.phase && <span className="badge">{w.phase}</span>}
                    </div>
                    {Array.from({ length: 7 }, (_, dow) => {
                      const day = w.days.find((d) => d.day_of_week === dow);
                      const hasSession = day?.template_id != null;
                      return (
                        <button
                          key={dow}
                          type="button"
                          role="cell"
                          className={"program-calendar-cell" + (hasSession ? " has-session" : "")}
                          disabled={!hasSession}
                          onClick={() => {
                            const j = w.days.findIndex((d) => d.id === day?.id);
                            setPreviewSel({ weekIdx: wIdx, dayIdx: j >= 0 ? j : null });
                            setPreviewCalendar(false);
                          }}
                        >
                          {hasSession ? templateName(day?.template_id) : "—"}
                        </button>
                      );
                    })}
                  </div>
                ))}
              </div>
            ) : (() => {
              const week = preview.weeks[previewSel.weekIdx] ?? preview.weeks[0];
              const day = week?.days[previewSel.dayIdx ?? -1] ?? null;
              const dayTemplate = day?.template_id != null
                ? templates.find((t) => t.id === day.template_id) ?? null
                : null;
              return (
                <>
                  <div className="program-preview-week-tabs filter-pills">
                    {preview.weeks.map((w, i) => (
                      <button
                        key={w.id}
                        type="button"
                        className={"pill" + (i === previewSel.weekIdx ? " active" : "")}
                        onClick={() => {
                          const j = w.days.findIndex((d) => d.template_id != null);
                          setPreviewSel({ weekIdx: i, dayIdx: j >= 0 ? j : null });
                        }}
                      >
                        Week {w.week_number}{w.title ? ` · ${w.title}` : ""}{w.phase ? ` (${w.phase})` : ""}
                      </button>
                    ))}
                  </div>
                  {week && (
                    <>
                      <div className="program-preview-day-tabs filter-pills">
                        {week.days.length === 0 && <span className="muted small">No days scheduled this week.</span>}
                        {week.days.map((d, j) => (
                          <button
                            key={d.id}
                            type="button"
                            className={"pill" + (j === previewSel.dayIdx ? " active" : "")}
                            onClick={() => setPreviewSel({ weekIdx: previewSel.weekIdx, dayIdx: j })}
                          >
                            {WEEKDAY_NAMES[d.day_of_week] ?? `Day ${d.day_of_week + 1}`} · {templateName(d.template_id)}
                          </button>
                        ))}
                      </div>
                      {week.notes && <p className="muted small" style={{ margin: 0 }}>{week.notes}</p>}
                      {day?.notes && <p className="muted small" style={{ margin: 0 }}>Day note: {day.notes}</p>}
                      {dayTemplate ? (
                        <WorkoutPreviewView template={dayTemplate} />
                      ) : (
                        <div className="card">
                          <p className="muted small" style={{ margin: 0 }}>
                            {week.days.length === 0 || previewSel.dayIdx === null
                              ? "Select a scheduled day to preview the session."
                              : "No workout template assigned — rest day."}
                          </p>
                        </div>
                      )}
                    </>
                  )}
                </>
              );
            })()}
            <div className="survey-actions">
              <button
                type="button"
                className="btn primary"
                onClick={() => {
                  const p = preview;
                  setPreview(null);
                  startEdit(p);
                }}
              >
                Edit
              </button>
              <button
                type="button"
                className="btn"
                onClick={() => {
                  const p = preview;
                  setPreview(null);
                  setAssignTarget(p);
                }}
              >
                Assign
              </button>
              <button
                type="button"
                className="btn"
                onClick={() => {
                  const p = preview;
                  setPreview(null);
                  void duplicateProgram(p);
                }}
              >
                Duplicate
              </button>
              <button
                type="button"
                className="btn danger-outline"
                onClick={() => {
                  const p = preview;
                  setPreview(null);
                  void archiveProgram(p);
                }}
              >
                Archive
              </button>
            </div>
          </div>
        </div>
      )}

      {assignTarget && (
        <ProgramAssignV2Modal
          program={assignTarget}
          workspaceId={workspaceId}
          onClose={() => setAssignTarget(null)}
          onAssigned={async (msg) => {
            setAssignTarget(null);
            setMessage(msg);
            await load();
          }}
        />
      )}
    </div>
  );
}

function ProgramAssignV2Modal({
  program,
  workspaceId,
  onClose,
  onAssigned,
}: {
  program: Program;
  workspaceId: number;
  onClose: () => void;
  onAssigned: (message: string) => Promise<void>;
}) {
  const [clients, setClients] = useState<RosterClient[]>([]);
  const [selected, setSelected] = useState<number[]>([]);
  const [startDate, setStartDate] = useState(todayIso());
  const [notes, setNotes] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<unknown>(null);

  useEffect(() => {
    getWorkspaceClients(workspaceId)
      .then((rows) => setClients((Array.isArray(rows) ? rows : []).filter((c) => c.status === "active")))
      .catch(setError);
  }, [workspaceId]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  function toggleClient(id: number) {
    setSelected((cur) => (cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id]));
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (selected.length === 0) {
      setError(new Error("Select at least one client."));
      return;
    }
    setSaving(true);
    setError(null);
    try {
      const res = await assignProgram(program.id, {
        client_ids: selected,
        workspace_id: workspaceId > 0 ? workspaceId : undefined,
        start_date: startDate,
        ...(notes.trim() ? { notes: notes.trim() } : {}),
      });
      await onAssigned(
        `Assigned "${program.name}": ${res.assignments_created} session${res.assignments_created === 1 ? "" : "s"} created` +
          (res.assignments_skipped > 0 ? `, ${res.assignments_skipped} already existed.` : "."),
      );
    } catch (err) {
      setError(err);
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="modal-backdrop" role="presentation" onClick={onClose}>
      <div
        className="card modal exercise-modal program-modal"
        role="dialog"
        aria-modal="true"
        aria-label={`Assign ${program.name}`}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <h3>Assign program “{program.name}”</h3>
          <button type="button" className="btn icon" onClick={onClose} aria-label="Close assign">✕</button>
        </div>
        <form className="assignment-form" onSubmit={(e) => void submit(e)}>
          <div>
            <h4 className="invite-subhead">Clients</h4>
            <div className="program-client-picker">
              {clients.map((c) => (
                <label key={c.id} className="small checkbox-field">
                  <input
                    type="checkbox"
                    className="checkbox"
                    checked={selected.includes(c.id)}
                    onChange={() => toggleClient(c.id)}
                  />
                  {c.name}
                </label>
              ))}
              {clients.length === 0 && <p className="muted small">No active clients.</p>}
            </div>
          </div>
          <div className="exercise-form-grid">
            <label className="small">
              Start date (Monday of week 1's week)
              <input className="input" type="date" value={startDate} onChange={(e) => setStartDate(e.target.value)} />
            </label>
            <label className="small wide">
              Notes (optional)
              <input className="input" value={notes} onChange={(e) => setNotes(e.target.value)} />
            </label>
          </div>
          <p className="muted small">
            Creates client workout assignments for each scheduled day: week 1 uses the week containing the start date (Mon–Sun), then each following week.
          </p>
          {error !== null && <p className="error-text">{errorMessage(error)}</p>}
          <div className="survey-actions">
            <button type="submit" className="btn primary" disabled={saving || selected.length === 0}>
              {saving ? "Assigning…" : `Assign to ${selected.length || 0} client${selected.length === 1 ? "" : "s"}`}
            </button>
            <button type="button" className="btn" onClick={onClose}>Cancel</button>
          </div>
        </form>
      </div>
    </div>
  );
}

function ProgramClientSelectModal({
  workspaceId,
  title,
  onClose,
  onSelect,
}: {
  workspaceId: number;
  title: string;
  onClose: () => void;
  onSelect: (client: RosterClient) => void;
}) {
  const [clients, setClients] = useState<RosterClient[]>([]);
  const [error, setError] = useState<unknown>(null);
  useEffect(() => {
    getWorkspaceClients(workspaceId)
      .then((rows) => setClients((Array.isArray(rows) ? rows : []).filter((c) => c.status === "active")))
      .catch(setError);
  }, [workspaceId]);
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  return (
    <div className="modal-backdrop program-picker-backdrop" role="presentation" onClick={onClose}>
      <div
        className="card modal exercise-modal program-picker-modal"
        role="dialog"
        aria-modal="true"
        aria-label={title}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <h3>{title}</h3>
          <button type="button" className="btn icon" onClick={onClose} aria-label="Close client picker">
            ✕
          </button>
        </div>
        {error !== null && <p className="error-text">{errorMessage(error)}</p>}
        {clients.length === 0 && error === null && <p className="muted small">No active clients in this workspace.</p>}
        <ul className="program-picker-list">
          {clients.map((c) => (
            <li key={c.id}>
              <button type="button" className="program-picker-item" onClick={() => onSelect(c)}>
                <span>
                  <strong>{c.name}</strong>
                  <span className="muted small block">{c.email}</span>
                </span>
                <span className="badge">{c.status}</span>
              </button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

function ProgramExercisePicker({
  onPick,
  onClose,
}: {
  onPick: (ex: Exercise) => void;
  onClose: () => void;
}) {
  const [queryText, setQueryText] = useState("");
  const [results, setResults] = useState<Exercise[]>([]);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    const timer = window.setTimeout(() => {
      listExercises({ q: queryText.trim() || undefined })
        .then((list) => {
          if (!cancelled) setResults((Array.isArray(list) ? list : []).slice(0, 60));
        })
        .catch(() => {
          if (!cancelled) setResults([]);
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }, 150);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [queryText]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="modal-backdrop program-picker-backdrop" role="presentation" onClick={onClose}>
      <div
        className="card modal exercise-modal program-picker-modal"
        role="dialog"
        aria-modal="true"
        aria-label="Choose exercise"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <h3>Choose exercise</h3>
          <button type="button" className="btn icon" onClick={onClose} aria-label="Close exercise picker">
            ✕
          </button>
        </div>
        <input
          className="input"
          placeholder="Search name, keyword, cue or description…"
          value={queryText}
          onChange={(e) => setQueryText(e.target.value)}
          autoFocus
          aria-label="Search exercises"
        />
        {loading && <p className="muted small">Searching…</p>}
        <ul className="program-picker-list">
          {results.map((ex) => (
            <li key={ex.id}>
              <button type="button" className="program-picker-item" onClick={() => onPick(ex)}>
                <span>
                  <strong>{ex.name}</strong>
                  {ex.equipment && <span className="muted small"> · {capitalize(ex.equipment)}</span>}
                  {ex.description && <span className="muted small block"> {ex.description}</span>}
                </span>
                <span className="badge muscle">{capitalize(ex.muscle_group)}</span>
              </button>
            </li>
          ))}
        </ul>
        {!loading && results.length === 0 && <p className="muted small">No exercises match.</p>}
      </div>
    </div>
  );
}

function ProgramAssignModal({
  template,
  workspaceId,
  onClose,
  onAssigned,
}: {
  template: WorkoutTemplate;
  workspaceId: number;
  onClose: () => void;
  onAssigned: () => Promise<void>;
}) {
  const [clients, setClients] = useState<RosterClient[]>([]);
  const [selected, setSelected] = useState<number[]>([]);
  const [mode, setMode] = useState<"date" | "weekday">("date");
  const [date, setDate] = useState(todayIso());
  const [weekday, setWeekday] = useState(0);
  const [startDate, setStartDate] = useState(todayIso());
  const [endDate, setEndDate] = useState(shiftIsoDate(todayIso(), 27));
  const [notes, setNotes] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<unknown>(null);

  useEffect(() => {
    getWorkspaceClients(workspaceId)
      .then((rows) => setClients((Array.isArray(rows) ? rows : []).filter((c) => c.status === "active")))
      .catch(setError);
  }, [workspaceId]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  function toggleClient(id: number) {
    setSelected((cur) => (cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id]));
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (selected.length === 0) {
      setError(new Error("Select at least one client."));
      return;
    }
    setSaving(true);
    setError(null);
    try {
      for (const clientId of selected) {
        await createAssignment({
          client_id: clientId,
          template_id: template.id,
          workspace_id: workspaceId > 0 ? workspaceId : undefined,
          scheduled_date: mode === "date" ? date : undefined,
          day_of_week: mode === "weekday" ? weekday : undefined,
          start_date: mode === "weekday" ? startDate : undefined,
          end_date: mode === "weekday" ? endDate : undefined,
          notes: notes.trim() || undefined,
        });
      }
      await onAssigned();
    } catch (err) {
      setError(err);
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="modal-backdrop" role="presentation" onClick={onClose}>
      <div
        className="card modal exercise-modal program-modal"
        role="dialog"
        aria-modal="true"
        aria-label={`Assign ${template.name}`}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <h3>Assign “{template.name}”</h3>
          <button type="button" className="btn icon" onClick={onClose} aria-label="Close assign">
            ✕
          </button>
        </div>
        <form className="assignment-form" onSubmit={(e) => void submit(e)}>
          <div>
            <h4 className="invite-subhead">Clients</h4>
            {clients.length === 0 ? (
              <p className="muted small">No active clients in this workspace.</p>
            ) : (
              <div className="program-client-picker">
                {clients.map((c) => (
                  <label key={c.id} className="small checkbox-field">
                    <input
                      type="checkbox"
                      className="checkbox"
                      checked={selected.includes(c.id)}
                      onChange={() => toggleClient(c.id)}
                    />
                    {c.name}
                  </label>
                ))}
              </div>
            )}
          </div>
          <div className="exercise-form-grid">
            <label className="small">
              Schedule
              <select className="input" value={mode} onChange={(e) => setMode(e.target.value as "date" | "weekday")}>
                <option value="date">Specific date</option>
                <option value="weekday">Repeats weekly</option>
              </select>
            </label>
            {mode === "date" ? (
              <label className="small">
                Date
                <input className="input" type="date" value={date} onChange={(e) => setDate(e.target.value)} />
              </label>
            ) : (
              <>
                <label className="small">
                  Weekday
                  <select className="input" value={weekday} onChange={(e) => setWeekday(Number(e.target.value))}>
                    {["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].map((d, i) => (
                      <option key={d} value={i}>{d}</option>
                    ))}
                  </select>
                </label>
                <label className="small">
                  Start date
                  <input className="input" type="date" value={startDate} onChange={(e) => setStartDate(e.target.value)} />
                </label>
                <label className="small">
                  End date
                  <input className="input" type="date" value={endDate} onChange={(e) => setEndDate(e.target.value)} />
                </label>
              </>
            )}
            <label className="small wide">
              Notes (optional)
              <input className="input" value={notes} onChange={(e) => setNotes(e.target.value)} />
            </label>
          </div>
          {error !== null && <p className="error-text">{errorMessage(error)}</p>}
          <div className="survey-actions">
            <button type="submit" className="btn primary" disabled={saving || selected.length === 0}>
              {saving ? "Assigning…" : `Assign to ${selected.length || 0} client${selected.length === 1 ? "" : "s"}`}
            </button>
            <button type="button" className="btn" onClick={onClose}>Cancel</button>
          </div>
        </form>
      </div>
    </div>
  );
}

const THEME_OPTIONS: { id: ThemeName; label: string; description: string }[] = [
  { id: "slate", label: "Slate", description: "Clean light" },
  { id: "warm", label: "Warm", description: "Soft neutral" },
  { id: "nord", label: "Nordic", description: "Muted cool" },
  { id: "rose", label: "Rosé Pine", description: "Rosy light" },
  { id: "everforest", label: "Everforest", description: "Earthy light" },
  { id: "dark", label: "Dark", description: "Comfortable dark" },
  { id: "catppuccin", label: "Catppuccin", description: "Pastel mocha" },
  { id: "tokyo", label: "Tokyo Night", description: "Deep blue dark" },
];

function SettingsScreen({
  defaultUnit,
  defaultRest,
  warnMinutes,
  activeWorkspace,
  canSetBookingPolicy,
  trainerId,
  timezone,
  onTimezone,
  theme,
  onTheme,
  onRefreshWorkspaces,
  onUnit,
  onRest,
  onWarn,
}: {
  defaultUnit: WeightUnit;
  defaultRest: number;
  warnMinutes: number;
  activeWorkspace: WorkspaceSummary | null;
  canSetBookingPolicy: boolean;
  trainerId: number;
  timezone: string;
  onTimezone: (timezone: string) => void;
  theme: ThemeName;
  onTheme: (theme: ThemeName) => void;
  onRefreshWorkspaces: () => Promise<WorkspaceSummary[]>;
  onUnit: (u: WeightUnit) => void;
  onRest: (s: number) => void;
  onWarn: (m: number) => void;
}) {
  const [workspaceError, setWorkspaceError] = useState<unknown>(null);
  const [cancelCutoffHours, setCancelCutoffHours] = useState("24");
  const [advanceBookingDays, setAdvanceBookingDays] = useState("365");
  const [policyMsg, setPolicyMsg] = useState<string | null>(null);
  const [policyError, setPolicyError] = useState<string | null>(null);
  const [policyBusy, setPolicyBusy] = useState(false);
  const [workingHours, setWorkingHours] = useState<AvailabilityRule[]>([]);
  const [availDay, setAvailDay] = useState(0);
  const [availStart, setAvailStart] = useState("09:00");
  const [availEnd, setAvailEnd] = useState("17:00");
  const [availSlotMinutes, setAvailSlotMinutes] = useState(60);
  const [availCapacity, setAvailCapacity] = useState(4);
  const [availBusy, setAvailBusy] = useState(false);
  const [availMsg, setAvailMsg] = useState<string | null>(null);
  const [availError, setAvailError] = useState<string | null>(null);
  useEffect(() => {
    if (!canSetBookingPolicy) return;
    getMyBookingPolicy()
      .then((p) => {
        setCancelCutoffHours(String(p.cancel_cutoff_hours));
        setAdvanceBookingDays(String(p.advance_booking_days));
      })
      .catch(() => {});
    listTrainerAvailability(trainerId)
      .then((rules) => setWorkingHours(Array.isArray(rules) ? rules : []))
      .catch(() => {});
  }, [canSetBookingPolicy, trainerId]);
  async function saveWorkingHours(e: FormEvent) {
    e.preventDefault();
    setAvailMsg(null);
    setAvailError(null);
    setAvailBusy(true);
    try {
      await createTrainerAvailability(trainerId, {
        day_of_week: availDay,
        start_time: availStart,
        end_time: availEnd,
        slot_minutes: availSlotMinutes,
        capacity: availCapacity,
      });
      setWorkingHours(await listTrainerAvailability(trainerId));
      setAvailMsg("Working hours saved.");
      window.dispatchEvent(new Event("gymnote:availability-changed"));
    } catch (err) {
      setAvailError(errorMessage(err));
    } finally {
      setAvailBusy(false);
    }
  }
  async function removeWorkingHours(rule: AvailabilityRule) {
    setAvailMsg(null);
    setAvailError(null);
    try {
      await deleteTrainerAvailability(trainerId, rule.id);
      setWorkingHours(await listTrainerAvailability(trainerId));
      setAvailMsg("Working hours removed.");
      window.dispatchEvent(new Event("gymnote:availability-changed"));
    } catch (err) {
      setAvailError(errorMessage(err));
    }
  }
  async function saveBookingPolicy(e: FormEvent) {
    e.preventDefault();
    setPolicyMsg(null);
    setPolicyError(null);
    const hours = Number(cancelCutoffHours);
    if (!Number.isFinite(hours) || hours < 0 || hours > 336) {
      setPolicyError("Enter 0–336 hours for the cancellation cutoff.");
      return;
    }
    const days = Number(advanceBookingDays);
    if (!Number.isFinite(days) || days < 0 || days > 365) {
      setPolicyError("Enter 0–365 days for the advance booking window.");
      return;
    }
    setPolicyBusy(true);
    try {
      const res = await updateMyBookingPolicy({
        cancel_cutoff_hours: Math.round(hours),
        advance_booking_days: Math.round(days),
      });
      setCancelCutoffHours(String(res.cancel_cutoff_hours));
      setAdvanceBookingDays(String(res.advance_booking_days));
      setPolicyMsg("Scheduling policy saved.");
    } catch (err) {
      setPolicyError(errorMessage(err));
    } finally {
      setPolicyBusy(false);
    }
  }
  const [restVolume, setRestVolume] = useState(() => {
    try {
      const v = Number(localStorage.getItem("gymnote:restVolume"));
      return Number.isFinite(v) && localStorage.getItem("gymnote:restVolume") !== null
        ? Math.max(0, Math.min(100, v))
        : 70;
    } catch {
      return 70;
    }
  });
  const [restVibrate, setRestVibrate] = useState(() => {
    try {
      return localStorage.getItem("gymnote:restVibrate") !== "0";
    } catch {
      return true;
    }
  });
  function changeRestVolume(v: number) {
    const next = Math.max(0, Math.min(100, Math.round(v)));
    setRestVolume(next);
    try {
      localStorage.setItem("gymnote:restVolume", String(next));
    } catch {
      // ignore storage errors
    }
  }
  function changeRestVibrate(on: boolean) {
    setRestVibrate(on);
    try {
      localStorage.setItem("gymnote:restVibrate", on ? "1" : "0");
    } catch {
      // ignore storage errors
    }
  }

  const [reviewScope, setReviewScope] = useState<WorkspaceSummary["review_scope"]>(
    activeWorkspace?.review_scope ?? "all",
  );
  const [savingReviewScope, setSavingReviewScope] = useState(false);

  useEffect(() => {
    setReviewScope(activeWorkspace?.review_scope ?? "all");
  }, [activeWorkspace?.id, activeWorkspace?.review_scope]);

  async function changeReviewScope(scope: WorkspaceSummary["review_scope"]) {
    if (!activeWorkspace) return;
    setSavingReviewScope(true);
    setWorkspaceError(null);
    try {
      await updateWorkspace(activeWorkspace.id, { review_scope: scope });
      setReviewScope(scope);
      await onRefreshWorkspaces();
    } catch (err) {
      setWorkspaceError(err);
    } finally {
      setSavingReviewScope(false);
    }
  }
  return (
    <section className="screen settings-screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Settings</h2>
      </div>
      <div className="settings-page">
        <div className="settings-row">
          <span>Default weight unit</span>
          <div className="unit-toggle" role="group" aria-label="Default weight unit">
            {(["lb", "kg"] as WeightUnit[]).map((u) => (
              <button
                key={u}
                type="button"
                className={"unit-option" + (defaultUnit === u ? " active" : "")}
                onClick={() => onUnit(u)}
                aria-pressed={defaultUnit === u}
              >
                {u}
              </button>
            ))}
          </div>
        </div>
        <label className="settings-row">
          <span>Default rest duration (seconds)</span>
          <input
            className="input tiny"
            type="number"
            min="5"
            value={defaultRest}
            onChange={(e) => {
              const n = Number(e.target.value);
              if (Number.isFinite(n) && n > 0) onRest(Math.round(n));
            }}
          />
        </label>
        <label className="settings-row">
          <span>Long-session warning after (minutes)</span>
          <input
            className="input tiny"
            type="number"
            min="1"
            value={warnMinutes}
            onChange={(e) => {
              const n = Number(e.target.value);
              if (Number.isFinite(n) && n > 0) onWarn(Math.round(n));
            }}
          />
        </label>
        <div className="settings-row">
          <span>Rest timer chime volume</span>
          <div className="settings-volume">
            <input
              type="range"
              min="0"
              max="100"
              step="5"
              value={restVolume}
              onChange={(e) => changeRestVolume(Number(e.target.value))}
              aria-label="Rest timer chime volume"
            />
            <span className="muted small settings-volume-value">{restVolume}%</span>
            <button
              type="button"
              className="btn small"
              onClick={() => beep(false)}
              title="Play test chime"
            >
              Test
            </button>
          </div>
        </div>
        <label className="settings-row">
          <span>
            Rest timer vibration
            <br />
            <span className="muted small">Mobile devices with vibration (e.g. Android Chrome)</span>
          </span>
          <input
            type="checkbox"
            className="checkbox"
            checked={restVibrate}
            onChange={(e) => changeRestVibrate(e.target.checked)}
            aria-label="Rest timer vibration"
          />
        </label>
        <label className="settings-row">
          <span>Timezone</span>
          <select
            className="input"
            value={timezone}
            onChange={(e) => onTimezone(e.target.value)}
            aria-label="Timezone"
          >
            {!TIMEZONE_OPTIONS.includes(timezone) && (
              <option value={timezone}>{timezone}</option>
            )}
            {TIMEZONE_OPTIONS.map((tz) => (
              <option key={tz} value={tz}>
                {tz}
              </option>
            ))}
          </select>
        </label>
        <div className="settings-row settings-theme-row">
          <span>Color scheme</span>
          <div className="theme-options" role="group" aria-label="Color scheme">
            {THEME_OPTIONS.map((opt) => (
              <button
                key={opt.id}
                type="button"
                className={"theme-option" + (theme === opt.id ? " active" : "")}
                aria-pressed={theme === opt.id}
                onClick={() => onTheme(opt.id)}
              >
                <span className={"theme-swatch theme-swatch-" + opt.id} aria-hidden="true">
                  <span />
                  <span />
                  <span />
                </span>
                <span className="theme-option-label">{opt.label}</span>
                <span className="muted small">{opt.description}</span>
              </button>
            ))}
          </div>
        </div>
        {activeWorkspace && activeWorkspace.kind !== "personal" && (
          <div className="workspace-manage">
            <p className="small">
              Active: <strong>{activeWorkspace.name}</strong> ({activeWorkspace.kind})
            </p>
            <label className="settings-row">
              <span>
                Reviews include
                <br />
                <span className="muted small">Choose which client sessions appear in Needs review / Reviews.</span>
              </span>
              <select
                className="input"
                value={reviewScope}
                disabled={savingReviewScope}
                onChange={(e) => void changeReviewScope(e.target.value as WorkspaceSummary["review_scope"])}
                aria-label="Reviews include"
              >
                <option value="all">All sessions</option>
                <option value="coach_only">Only with trainer</option>
                <option value="self_only">Only self-logged</option>
              </select>
            </label>
          </div>
        )}
        {canSetBookingPolicy && (
          <form className="account-section" onSubmit={(e) => void saveBookingPolicy(e)}>
            <h3>Scheduling</h3>
            <label className="auth-field">
              <span>Cancellation / reschedule notice cutoff (hours)</span>
              <input
                type="number"
                min={0}
                max={336}
                value={cancelCutoffHours}
                onChange={(e) => setCancelCutoffHours(e.target.value)}
              />
              <span className="muted small">Cancellations/reschedules with at least this much notice are allowed; late ones are blocked.</span>
            </label>
            <label className="auth-field">
              <span>Advance booking window (days)</span>
              <input
                type="number"
                min={0}
                max={365}
                value={advanceBookingDays}
                onChange={(e) => setAdvanceBookingDays(e.target.value)}
              />
              <span className="muted small">Clients only see and book slots up to this many days ahead.</span>
            </label>
            {policyError !== null && <p className="auth-error">{policyError}</p>}
            {policyMsg !== null && <p className="auth-ok">{policyMsg}</p>}
            <button type="submit" className="btn small primary" disabled={policyBusy}>
              {policyBusy ? "Saving…" : "Save scheduling policy"}
            </button>
          </form>
        )}
        {canSetBookingPolicy && (
          <div className="account-section">
            <h3>Working hours</h3>
            <p className="muted small">
              Your default weekly schedule — open slots auto-populate on the calendar. Spots is the
              default group size (e.g. 1 for 1:1, up to 4 for small groups); per-slot spots can be
              adjusted on the calendar.
            </p>
            {workingHours.length === 0 ? (
              <p className="muted small">No working hours set yet.</p>
            ) : (
              <ul className="coach-link-list cal-recurring-list">
                {workingHours.map((rule) => (
                  <li key={rule.id}>
                    <span>
                      <strong>{WEEKDAY_NAMES[rule.day_of_week] ?? "Day"}</strong>{" "}
                      {rule.start_time}–{rule.end_time} · {rule.slot_minutes} min slots · {rule.capacity} spot{rule.capacity === 1 ? "" : "s"}
                    </span>
                    <button
                      type="button"
                      className="btn small danger-outline"
                      onClick={() => void removeWorkingHours(rule)}
                    >
                      Remove
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <form onSubmit={(e) => void saveWorkingHours(e)}>
              <div className="assignment-form-grid">
                <label className="small">
                  Weekday
                  <select
                    className="input"
                    value={availDay}
                    onChange={(e) => setAvailDay(Number(e.target.value))}
                  >
                    {WEEKDAY_NAMES.map((name, i) => (
                      <option key={name} value={i}>
                        {name}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="small">
                  From
                  <input
                    type="time"
                    className="input"
                    value={availStart}
                    onChange={(e) => setAvailStart(e.target.value)}
                  />
                </label>
                <label className="small">
                  To
                  <input
                    type="time"
                    className="input"
                    value={availEnd}
                    onChange={(e) => setAvailEnd(e.target.value)}
                  />
                </label>
                <label className="small">
                  Slot length (min)
                  <input
                    type="number"
                    min="5"
                    step="5"
                    className="input"
                    value={availSlotMinutes}
                    onChange={(e) => setAvailSlotMinutes(Number(e.target.value))}
                  />
                </label>
                <label className="small">
                  Spots
                  <input
                    type="number"
                    min="1"
                    max="50"
                    className="input"
                    value={availCapacity}
                    onChange={(e) => setAvailCapacity(Number(e.target.value))}
                  />
                </label>
              </div>
              {availError !== null && <p className="auth-error">{availError}</p>}
              {availMsg !== null && <p className="auth-ok">{availMsg}</p>}
              <div className="survey-actions">
                <button type="submit" className="btn small primary" disabled={availBusy}>
                  {availBusy ? "Saving…" : "Add working hours"}
                </button>
              </div>
            </form>
          </div>
        )}
        {workspaceError !== null && <p className="error-text">{errorMessage(workspaceError)}</p>}
        <p className="muted small">Settings are saved to your account.</p>
      </div>
    </section>
  );
}

// ---------------------------------------------------------------------------
// Templates screen
// ---------------------------------------------------------------------------

function TemplatesScreen({
  schedule,
  onScheduleUpdated,
  onTemplatesLoaded,
  onUse,
}: {
  schedule: TemplateScheduleEntry[];
  onScheduleUpdated: (next: TemplateScheduleEntry[]) => void;
  onTemplatesLoaded: (list: WorkoutTemplate[]) => void;
  onUse: (t: WorkoutTemplate) => void;
}) {
  const [tab, setTab] = usePersistedTab(
    "gymnote:exercises-tab:v1",
    "mine",
    ["mine", "starters"] as const,
  );
  const [templates, setTemplates] = useState<WorkoutTemplate[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [savingDay, setSavingDay] = useState<number | null>(null);
  const [preview, setPreview] = useState<WorkoutTemplate | null>(null);

  useEffect(() => {
    let cancelled = false;
    listTemplates()
      .then((list) => {
        const safe = Array.isArray(list) ? list : [];
        if (!cancelled) {
          setTemplates(safe);
          onTemplatesLoaded(safe);
        }
      })
      .catch((err) => {
        if (!cancelled) setError(err);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [onTemplatesLoaded]);

  const scheduleByDay = useMemo(() => {
    const map = new Map<number, TemplateScheduleEntry>();
    for (const entry of schedule) map.set(entry.day_of_week, entry);
    return map;
  }, [schedule]);

  async function toggleDay(template: WorkoutTemplate, day: number) {
    const current = scheduleByDay.get(day);
    const nextTemplateId = current?.template_id === template.id ? null : template.id;
    setSavingDay(day);
    setError(null);
    try {
      const updated = await setTemplateScheduleDay(day, nextTemplateId);
      onScheduleUpdated(Array.isArray(updated) ? updated : []);
    } catch (err) {
      setError(err);
    } finally {
      setSavingDay(null);
    }
  }

  const shown = templates.filter((t) => (tab === "starters" ? t.is_builtin : !t.is_builtin));
  const blockSummary = (t: WorkoutTemplate) => {
    const count = (t.blocks ?? []).length;
    const sets = (t.blocks ?? []).reduce((sum, b) => sum + (b.default_sets || 0), 0);
    return `${count} exercise${count === 1 ? "" : "s"} · ${sets} set${sets === 1 ? "" : "s"}`;
  };

  return (
    <section className="screen trainer-programs-screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">My Templates</h2>
        <button
          type="button"
          className="btn primary"
          onClick={() => setTab("starters")}
          title="Start from a starter template"
        >
          Browse starters
        </button>
      </div>

      <div className="card weekly-split">
        <h3 className="section-title">Weekly Split</h3>
        <div className="weekly-split-grid">
          {WEEKDAYS.map((label, day) => {
            const entry = scheduleByDay.get(day);
            return (
              <div
                key={label}
                className={"weekly-split-day" + (entry ? " assigned" : "")}
                title={entry ? WEEKDAY_NAMES[day] + ": " + entry.template_name : WEEKDAY_NAMES[day] + ": Rest"}
              >
                <span className="weekly-split-label">{label}</span>
                <span className="weekly-split-name">{entry ? entry.template_name : "Rest"}</span>
              </div>
            );
          })}
        </div>
        <p className="muted small" style={{ margin: 0 }}>
          Open a template to schedule it on weekdays or start a session.
        </p>
      </div>

      <div className="filter-pills" role="tablist">
        {(
          [
            ["mine", "Saved"],
            ["starters", "Starter Templates"],
          ] as const
        ).map(([key, label]) => (
          <button
            key={key}
            type="button"
            role="tab"
            aria-selected={tab === key}
            className={"pill" + (tab === key ? " active" : "")}
            onClick={() => setTab(key)}
          >
            {label}
          </button>
        ))}
      </div>
      {loading && <p className="muted">Loading templates…</p>}
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {!loading && error === null && shown.length === 0 && (
        <div className="card">
          <p className="muted" style={{ margin: 0 }}>
            {tab === "mine"
              ? "No saved templates yet. Use \"Save as Template\" inside a session to add one."
              : "No starter templates."}
          </p>
        </div>
      )}
      <ul className="program-grid">
        {shown.map((t) => (
          <li
            key={t.id}
            className="card program-card"
            role="button"
            tabIndex={0}
            onClick={() => setPreview(t)}
            onKeyDown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                setPreview(t);
              }
            }}
          >
            <div className="program-card-head">
              <strong>{t.name}</strong>
              <div className="program-card-badges">
                <span className="badge goal">{GOAL_LABELS[t.goal] ?? t.goal}</span>
                {t.level && <span className="badge">{capitalize(t.level)}</span>}
                {t.duration_min != null && t.duration_min > 0 && (
                  <span className="badge">{t.duration_min} min</span>
                )}
              </div>
            </div>
            {t.description && <p className="small program-card-desc">{t.description}</p>}
            <div className="program-card-foot">
              <span>{blockSummary(t)}</span>
            </div>
          </li>
        ))}
      </ul>

      {preview && (
        <div className="modal-backdrop" role="presentation" onClick={() => setPreview(null)}>
          <div
            className="card modal program-modal"
            role="dialog"
            aria-modal="true"
            aria-label={`Preview ${preview.name}`}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-head">
              <h3>{preview.name}</h3>
              <button type="button" className="btn icon" onClick={() => setPreview(null)} aria-label="Close preview">
                ✕
              </button>
            </div>
            <div className="exercise-detail-tags">
              <span className="badge goal">{GOAL_LABELS[preview.goal] ?? preview.goal}</span>
              {preview.level && <span className="badge">{capitalize(preview.level)}</span>}
              {preview.duration_min != null && preview.duration_min > 0 && (
                <span className="badge">{preview.duration_min} min</span>
              )}
              {preview.tags &&
                preview.tags
                  .split(",")
                  .map((tag) => tag.trim())
                  .filter(Boolean)
                  .map((tag) => (
                    <span key={tag} className="badge tag-badge" style={tagStyle(tag)}>
                      {tag}
                    </span>
                  ))}
            </div>
            {preview.description && (
              <p className="small exercise-multiline" style={{ margin: 0 }}>
                {preview.description}
              </p>
            )}
            <div className="intake-question">
              <span className="section-title">Schedule on weekdays</span>
              <div className="weekday-pills" role="group" aria-label={"Assign " + preview.name + " to weekdays"}>
                {WEEKDAY_LETTERS.map((letter, day) => {
                  const active = scheduleByDay.get(day)?.template_id === preview.id;
                  return (
                    <button
                      key={day}
                      type="button"
                      className={"weekday-pill" + (active ? " active" : "")}
                      aria-pressed={active}
                      aria-label={WEEKDAY_NAMES[day] + (active ? " (assigned)" : "")}
                      title={WEEKDAY_NAMES[day]}
                      disabled={savingDay !== null}
                      onClick={() => void toggleDay(preview, day)}
                    >
                      {letter}
                    </button>
                  );
                })}
              </div>
            </div>
            <WorkoutPreviewView template={preview} />
            <div className="survey-actions">
              <button
                type="button"
                className="btn primary"
                onClick={() => {
                  const t = preview;
                  setPreview(null);
                  onUse(t);
                }}
              >
                Use template
              </button>
              <button type="button" className="btn" onClick={() => setPreview(null)}>
                Close
              </button>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------
// History & Stats screen
// ---------------------------------------------------------------------------

/** Formats "2026-12" -> "Dec '26". */
function formatMonthShort(ym: string): string {
  const [y, m] = ym.split("-").map(Number);
  const mon = new Date(y, m - 1, 1).toLocaleDateString(undefined, { month: "short" });
  return `${mon} '${String(y).slice(-2)}`;
}

function formatCompact(n: number): string {
  if (n >= 10000) return Math.round(n / 1000) + "k";
  if (n >= 1000) return (Math.round(n / 100) / 10) + "k";
  return formatNumber(n);
}

function ChartPicker({
  value,
  options,
  placeholder,
  ariaLabel,
  onChange,
}: {
  value: string | null;
  options: { value: string; label: string; hasGoal?: boolean }[];
  placeholder: string;
  ariaLabel: string;
  onChange: (value: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    setOpen(false);
  }, [value]);
  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);
  const selected = options.find((o) => o.value === value) ?? null;
  return (
    <div className="exercise-picker" ref={ref}>
      <button
        type="button"
        className="input stats-select exercise-picker-btn"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={ariaLabel}
        onClick={() => setOpen((v) => !v)}
      >
        <span className="exercise-picker-value">
          <span className="exercise-picker-name">{selected?.label ?? value ?? placeholder}</span>
          {selected?.hasGoal && (
            <span className="exercise-goal-mark" aria-hidden="true">🎯</span>
          )}
        </span>
        <span className="exercise-picker-caret" aria-hidden="true">▾</span>
      </button>
      {open && (
        <ul className="exercise-picker-menu" role="listbox" aria-label={ariaLabel}>
          {options.map((opt) => {
            const isSelected = opt.value === value;
            return (
              <li key={opt.value} role="option" aria-selected={isSelected}>
                <button
                  type="button"
                  className={"exercise-picker-option" + (isSelected ? " active" : "")}
                  onClick={() => {
                    setOpen(false);
                    onChange(opt.value);
                  }}
                >
                  <span className="exercise-picker-name">{opt.label}</span>
                  {opt.hasGoal && (
                    <span className="exercise-goal-mark" aria-label="Active goal" title="Active goal">🎯</span>
                  )}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

type ProgressionMetric = "max_weight" | "est_1rm" | "volume";
type ActivityMetric = "workouts" | "completed_sets" | "volume";
type ActivityLevel = "week" | "month" | "year";
type StatsPeriod = "week" | "month" | "year" | "all" | "custom";

function ProgressionChart({
  exerciseName,
  exercises,
  points,
  unit,
  metric,
  periodLabel,
  goalLine = null,
  goal = null,
  goalExercises = [],
  coach = false,
  showProjections = true,
  onExerciseChange,
}: {
  exerciseName: string | null;
  exercises: string[];
  points: ProgressionPoint[];
  unit: WeightUnit;
  metric: ProgressionMetric;
  periodLabel: string;
  goalLine?: { value: number; label: string } | null;
  goal?: ClientGoal | null;
  goalExercises?: string[];
  coach?: boolean;
  showProjections?: boolean;
  onExerciseChange: (name: string) => void;
}) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const [showGoalLine, setShowGoalLine] = useState(true);
  const [showPaceLine, setShowPaceLine] = useState(showProjections);
  const [showProjectionLine, setShowProjectionLine] = useState(showProjections);
  const [showProjectedMeet, setShowProjectedMeet] = useState(true);
  const [popup, setPopup] = useState<
    | { kind: "session"; idx: number; x: number; y: number }
    | { kind: "milestone"; pct: number; reached: boolean; date: string; value: number; x: number; y: number }
    | { kind: "intersection"; id: string; title: string; note: string; date: string; value: number; x: number; y: number }
    | null
  >(null);
  useEffect(() => {
    setShowPaceLine(showProjections);
    setShowProjectionLine(showProjections);
  }, [showProjections]);
  useEffect(() => {
    setPopup(null);
    setHoverIdx(null);
  }, [exerciseName, metric]);
  const safePoints = points ?? [];

  const values = safePoints.map((p) => p[metric]);
  const isMassMetric = metric === "max_weight" || metric === "est_1rm";
  const goalConvert = (v: number | null | undefined): number | null => {
    if (v === null || v === undefined) return null;
    if (isMassMetric && goal?.unit && (goal.unit === "lb" || goal.unit === "kg") && goal.unit !== unit) {
      return convertWeightClient(v, goal.unit, unit);
    }
    return v;
  };
  const chartGoal = goal ?? null;
  const paceStartVal = chartGoal ? goalConvert(chartGoal.start_value) : null;
  const rawGoalTarget = chartGoal
    ? chartGoal.target_value ??
      (chartGoal.range_low !== null && chartGoal.range_high !== null
        ? chartGoal.direction === "decrease"
          ? chartGoal.range_high
          : chartGoal.range_low
        : null)
    : null;
  const paceTargetVal = chartGoal ? goalConvert(rawGoalTarget) : null;
  const yCandidates = [
    goalLine?.value ?? null,
    paceStartVal,
    paceTargetVal,
  ].filter((v): v is number => v !== null && Number.isFinite(v));
  const maxVal = values.length > 0 ? Math.max(...values) : 0;
  const minVal = values.length > 0 ? Math.min(...values) : 0;
  const maxWithGoal = yCandidates.length > 0 ? Math.max(maxVal, ...yCandidates) : maxVal;
  const minWithGoal = yCandidates.length > 0 ? Math.min(minVal, ...yCandidates) : minVal;
  const pad = maxWithGoal === minWithGoal ? Math.max(5, maxWithGoal * 0.15) : (maxWithGoal - minWithGoal) * 0.15;
  const yMin = Math.max(0, minWithGoal - pad);
  const yMax = Math.max(yMin + 1, maxWithGoal + pad);

  const msOfDate = (d: string | null | undefined): number | null => {
    if (!d) return null;
    const ms = Date.parse(d.slice(0, 10) + "T00:00:00");
    return Number.isFinite(ms) ? ms : null;
  };
  const msToIso = (ms: number): string => {
    const d = new Date(ms);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  };
  const pointMs = safePoints.map((p) => msOfDate(p.session_date));
  const startMs = msOfDate(chartGoal?.start_date);
  const targetMs = msOfDate(chartGoal?.target_date);
  const goalTargetVal = goalLine?.value ?? paceTargetVal;
  const hasPace =
    chartGoal !== null &&
    startMs !== null &&
    targetMs !== null &&
    targetMs > startMs &&
    paceStartVal !== null &&
    paceTargetVal !== null;

  const trendFit = (() => {
    const xs = pointMs
      .map((ms, i) => ({ ms, v: values[i] }))
      .filter((p): p is { ms: number; v: number } => p.ms !== null);
    if (xs.length < 2) return null;
    const t0 = xs[0].ms;
    const sx = xs.reduce((sum, p) => sum + (p.ms - t0) / 86400000, 0);
    const sy = xs.reduce((sum, p) => sum + p.v, 0);
    const sxx = xs.reduce((sum, p) => sum + ((p.ms - t0) / 86400000) ** 2, 0);
    const sxy = xs.reduce((sum, p) => sum + ((p.ms - t0) / 86400000) * p.v, 0);
    const denom = xs.length * sxx - sx * sx;
    if (Math.abs(denom) < 0.0001) return null;
    const slope = (xs.length * sxy - sx * sy) / denom;
    const intercept = (sy - slope * sx) / xs.length;
    return { slope, intercept, t0, last: xs[xs.length - 1] };
  })();
  const projectedMeetMs = (() => {
    if (!trendFit || goalTargetVal === null || !Number.isFinite(goalTargetVal)) return null;
    const { slope, last } = trendFit;
    if (!Number.isFinite(slope) || Math.abs(slope) < 1e-9) return null;
    const days = (goalTargetVal - last.v) / slope;
    if (!Number.isFinite(days) || days < 0) return null;
    const ms = last.ms + days * 86400000;
    if (!Number.isFinite(ms) || ms > last.ms + 3650 * 86400000) return null;
    return { ms, date: msToIso(ms) };
  })();
  const W = 680;
  const H = 220;
  const M = { top: 18, right: 44, bottom: 30, left: 52 };
  const plotW = W - M.left - M.right;
  const plotH = H - M.top - M.bottom;

  const domainMs = [
    ...pointMs,
    ...(startMs !== null ? [startMs] : []),
    ...(targetMs !== null ? [targetMs] : []),
    ...(projectedMeetMs ? [projectedMeetMs.ms] : []),
  ].filter((v): v is number => v !== null);
  const minMs = domainMs.length > 0 ? Math.min(...domainMs) : 0;
  const maxMs = domainMs.length > 0 ? Math.max(...domainMs) : 0;
  const domainSpan = maxMs - minMs;
  const rightPadMs = domainSpan > 0 ? domainSpan * 0.08 : 7 * 86400000;
  const xMaxMs = maxMs + rightPadMs;
  const xOfMs = (ms: number) =>
    xMaxMs <= minMs ? M.left + plotW / 2 : M.left + ((ms - minMs) / (xMaxMs - minMs)) * plotW;
  const xOf = (i: number) => {
    const ms = pointMs[i];
    if (ms !== null && ms !== undefined) return xOfMs(ms);
    return safePoints.length <= 1 ? M.left + plotW / 2 : M.left + (i / (safePoints.length - 1)) * plotW;
  };
  const yOf = (v: number) => M.top + plotH - ((v - yMin) / (yMax - yMin)) * plotH;

  let prIdx = 0;
  for (let i = 1; i < values.length; i++) {
    if (values[i] >= values[prIdx]) prIdx = i;
  }

  const linePath = safePoints
    .map((p, i) => (i === 0 ? "M" : "L") + xOf(i).toFixed(1) + " " + yOf(p[metric]).toFixed(1))
    .join(" ");
  const areaPath =
    safePoints.length > 1
      ? linePath +
        " L" +
        xOf(safePoints.length - 1).toFixed(1) +
        " " +
        (M.top + plotH).toFixed(1) +
        " L" +
        xOf(0).toFixed(1) +
        " " +
        (M.top + plotH).toFixed(1) +
        " Z"
      : "";

  const ticks = [0, 0.5, 1].map((t) => yMin + (yMax - yMin) * t);
  const metricLabel =
    metric === "max_weight" ? "Max weight" : metric === "est_1rm" ? "Est. 1RM" : "Session volume";
  const activePoint = hoverIdx !== null && safePoints[hoverIdx] ? safePoints[hoverIdx] : null;
  const delta =
    safePoints.length >= 2 ? values[values.length - 1] - values[0] : null;
  const goalDisplayUnit = goal?.unit || unit;
  const goalTargetText = goal
    ? goal.target_value !== null
      ? `${formatNumber(goal.target_value)} ${goalDisplayUnit}`
      : goal.range_low !== null && goal.range_high !== null
        ? `${formatNumber(goal.range_low)}–${formatNumber(goal.range_high)} ${goalDisplayUnit}`
        : `— ${goalDisplayUnit}`
    : "";
  const goalPct = goal ? Math.max(0, Math.min(100, goal.progress_percent ?? 0)) : 0;
  const goalPace = coach && goal ? goalPaceLabel(goal.pace_status, goal) : null;
  const goalExerciseSet = new Set(goalExercises.map((name) => name.toLowerCase()));
  const sortedExercises = [...exercises].sort((a, b) => {
    const aGoal = goalExerciseSet.has(a.toLowerCase());
    const bGoal = goalExerciseSet.has(b.toLowerCase());
    if (aGoal !== bGoal) return aGoal ? -1 : 1;
    return 0;
  });

  const paceGoalVal = goalLine?.value ?? paceTargetVal;
  const paceStartX = hasPace ? xOfMs(startMs as number) : 0;
  const paceStartY = hasPace ? yOf(paceStartVal as number) : 0;
  const paceEndX = hasPace ? xOfMs(targetMs as number) : 0;
  const paceEndY = hasPace && paceGoalVal !== null ? yOf(paceGoalVal) : 0;
  const projected = (() => {
    if (!hasPace || !trendFit || !showProjectionLine) return null;
    const endMs =
      projectedMeetMs ? projectedMeetMs.ms : (targetMs as number);
    if (endMs <= trendFit.last.ms) return null;
    const projectedVal =
      trendFit.last.v + trendFit.slope * ((endMs - trendFit.last.ms) / 86400000);
    if (!Number.isFinite(projectedVal) || projectedVal < 0) return null;
    return {
      x1: xOfMs(trendFit.last.ms),
      y1: yOf(trendFit.last.v),
      x2: xOfMs(endMs),
      y2: yOf(projectedVal),
    };
  })();
  const projectedMeetPoint = projectedMeetMs && goalTargetVal !== null
    ? { ...projectedMeetMs, x: xOfMs(projectedMeetMs.ms), y: yOf(goalTargetVal) }
    : null;
  const projectedMeet = showProjectedMeet ? projectedMeetPoint : null;
  const milestoneMarkers = (() => {
    if (!hasPace || !chartGoal || !showPaceLine) {
      return [] as { pct: number; x: number; y: number; reached: boolean; date: string; value: number }[];
    }
    return [50, 75, 90, 100].map((pct) => {
      const frac = pct / 100;
      const ms = (startMs as number) + ((targetMs as number) - (startMs as number)) * frac;
      const val = (paceStartVal as number) + ((paceTargetVal as number) - (paceStartVal as number)) * frac;
      return {
        pct,
        x: xOfMs(ms),
        y: yOf(val),
        reached: (chartGoal.milestones_reached ?? []).includes(pct),
        date: msToIso(ms),
        value: val,
      };
    });
  })();
  const axisLabels = (() => {
    const out: { key: string; x: number; label: string; anchor: "start" | "end" | "middle"; sessionIdx?: number }[] = [];
    const minGap = 62;
    const placed: number[] = [];
    const tryAdd = (x: number, label: string, key: string, sessionIdx?: number, force = false) => {
      if (!force && placed.some((px) => Math.abs(px - x) < minGap)) return false;
      const anchor = x > W - M.right - 28 ? "end" : x < M.left + 28 ? "start" : "middle";
      out.push({ key, x, label, anchor, sessionIdx });
      placed.push(x);
      return true;
    };
    const keyDates: { x: number; iso: string; key: string }[] = [];
    if (coach && hasPace && targetMs !== null && chartGoal?.target_date) {
      keyDates.push({ x: xOfMs(targetMs), iso: chartGoal.target_date, key: "deadline" });
    }
    if (projectedMeetPoint) {
      keyDates.push({ x: projectedMeetPoint.x, iso: projectedMeetPoint.date, key: "meet" });
    }
    keyDates.sort((a, b) => a.x - b.x);
    let prevKeyX = -Infinity;
    let prevKeyIdx = -1;
    for (const kd of keyDates) {
      const anchor = kd.x > W - M.right - 28 ? "end" : kd.x < M.left + 28 ? "start" : "middle";
      const close = kd.x - prevKeyX < 54;
      // If two key dates are very close, point their labels away from each other.
      const finalAnchor = close && prevKeyIdx >= 0 ? (out[prevKeyIdx].anchor === "end" ? "start" : "end") : anchor;
      out.push({ key: kd.key, x: kd.x, label: formatShortDate(kd.iso), anchor: finalAnchor });
      placed.push(kd.x);
      prevKeyX = kd.x;
      prevKeyIdx = out.length - 1;
    }
    const sessionCandidates = safePoints.map((p, i) => ({
      i,
      x: xOf(i),
      iso: p.session_date,
    }));
    // Prefer first/last, then evenly keep others that fit.
    const ordered = sessionCandidates.length <= 2
      ? sessionCandidates
      : [
          sessionCandidates[0],
          ...sessionCandidates.slice(1, -1).sort((a, b) => Math.abs(a.x - (M.left + plotW / 2)) - Math.abs(b.x - (M.left + plotW / 2))),
          sessionCandidates[sessionCandidates.length - 1],
        ];
    for (const c of ordered) {
      tryAdd(c.x, formatShortDate(c.iso), `s-${c.i}`, c.i);
    }
    return out.sort((a, b) => a.x - b.x);
  })();
  return (
    <div className="card stats-chart-card">
      <div className="stats-chart-head">
        <div>
          <h3 className="section-title">Exercise Progression</h3>
          <p className="muted small">{periodLabel}</p>
          {delta !== null && (
            <p className={"stats-delta " + (delta > 0 ? "up" : delta < 0 ? "down" : "muted")}>
              {delta > 0 ? "+" : ""}
              {formatNumber(delta)} {unit} since {formatShortDateWithYear(safePoints[0].session_date)}
            </p>
          )}
        </div>
        <div className="stats-chart-controls">
          {exercises.length > 0 && (
            <ChartPicker
              value={exerciseName}
              placeholder="Choose exercise"
              ariaLabel="Choose exercise"
              options={sortedExercises.map((ex) => ({
                value: ex,
                label: ex,
                hasGoal: goalExerciseSet.has(ex.toLowerCase()),
              }))}
              onChange={(value) => {
                setHoverIdx(null);
                onExerciseChange(value);
              }}
            />
          )}
        </div>
      </div>

      {safePoints.length === 0 ? (
        <p className="muted small chart-empty">Log weighted sets to see your progression curve.</p>
      ) : (
        <>
          {goal && (
            <div className="chart-goal-summary">
              <div className="chart-goal-summary-main">
                <strong>{goal.title}</strong>
                <span className="muted small">
                  Current {goal.current_value !== null ? `${formatNumber(goal.current_value)} ${goalDisplayUnit}` : `— ${goalDisplayUnit}`}
                  {" · "}Target {goalTargetText}
                  {goal.target_date ? ` · by ${formatShortDate(goal.target_date)}` : ""}
                  {coach && goal.projected_date && goal.projection_possible ? ` · projected ${formatShortDate(goal.projected_date)}` : ""}
                </span>
              </div>
              <div className="chart-goal-summary-side">
                <div className="goal-progress-track chart-goal-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(goalPct)}>
                  <div className="goal-progress-fill" style={{ width: `${goalPct}%` }} />
                </div>
                <span className="chart-goal-pct">{goal.progress_percent !== null ? `${goal.progress_percent}%` : "—"}</span>
                {goalPace && (
                  <span className={"badge " + goalPace.tone}>{goalPace.label}</span>
                )}
              </div>
              <div className="chart-overlay-toggles" role="group" aria-label="Chart overlays">
                <label className="chart-overlay-toggle">
                  <input
                    type="checkbox"
                    className="checkbox"
                    checked={showGoalLine}
                    onChange={(e) => setShowGoalLine(e.target.checked)}
                  />
                  Goal line
                </label>
                {coach && hasPace && (
                  <label className="chart-overlay-toggle">
                    <input
                      type="checkbox"
                      className="checkbox"
                      checked={showPaceLine}
                      onChange={(e) => setShowPaceLine(e.target.checked)}
                    />
                    Required pace
                  </label>
                )}
                {hasPace && (
                  <label className="chart-overlay-toggle">
                    <input
                      type="checkbox"
                      className="checkbox"
                      checked={showProjectionLine}
                      onChange={(e) => setShowProjectionLine(e.target.checked)}
                    />
                    Projection
                  </label>
                )}
                {coach && hasPace && projectedMeetMs && (
                  <label className="chart-overlay-toggle">
                    <input
                      type="checkbox"
                      className="checkbox"
                      checked={showProjectedMeet}
                      onChange={(e) => setShowProjectedMeet(e.target.checked)}
                    />
                    Projected meet
                  </label>
                )}
              </div>
            </div>
          )}
          {(goalLine || hasPace) && (
            <div className="chart-legend" aria-label="Chart overlays">
              {goalLine && showGoalLine && (
                <span className="chart-legend-item">
                  <span className="chart-legend-swatch goal-line" aria-hidden="true" />
                  {goalLine.label}
                </span>
              )}
              {coach && hasPace && showPaceLine && (
                <span className="chart-legend-item">
                  <span className="chart-legend-swatch pace-line" aria-hidden="true" />
                  Required pace
                </span>
              )}
              {showProjectionLine && projected && (
                <span className="chart-legend-item">
                  <span className="chart-legend-swatch projection-line" aria-hidden="true" />
                  Projection
                </span>
              )}
              {coach && hasPace && targetMs !== null && (
                <span className="chart-legend-item">
                  <span className="chart-legend-swatch deadline-line" aria-hidden="true" />
                  Deadline{chartGoal?.target_date ? ` ${formatAxisDate(chartGoal.target_date)}` : ""}
                </span>
              )}
              {coach && showProjectedMeet && projectedMeet && (
                <span className="chart-legend-item">
                  <span className="chart-legend-swatch meet-line" aria-hidden="true" />
                  Projected meet {formatAxisDate(projectedMeet.date)}
                </span>
              )}
              {coach && hasPace && showPaceLine && milestoneMarkers.length > 0 && (
                <span className="chart-legend-item">
                  <span className="chart-legend-swatch milestone-dot" aria-hidden="true" />
                  Milestones
                </span>
              )}
            </div>
          )}
        <div className="chart-wrap" onMouseLeave={() => setHoverIdx(null)}>
          <svg
            className="chart-svg"
            viewBox={`0 0 ${W} ${H}`}
            role="img"
            aria-label={`${exerciseName ?? "Exercise"} ${metricLabel} over time`}
            onClick={() => setPopup(null)}
          >
            <defs>
              <linearGradient id="progFill" x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stopColor="var(--accent)" stopOpacity="0.22" />
                <stop offset="100%" stopColor="var(--accent)" stopOpacity="0.01" />
              </linearGradient>
              <clipPath id="progPlotClip">
                <rect x={M.left} y={M.top} width={plotW} height={plotH} />
              </clipPath>
            </defs>
            {ticks.map((tv, i) => {
              const yy = yOf(tv);
              return (
                <g key={i}>
                  <line x1={M.left} y1={yy} x2={W - M.right} y2={yy} className="chart-grid" />
                  <text x={M.left - 8} y={yy + 4} textAnchor="end" className="chart-axis">
                    {formatCompact(tv)}
                  </text>
                </g>
              );
            })}
            <g clipPath="url(#progPlotClip)">
            {areaPath && <path d={areaPath} fill="url(#progFill)" />}
            {coach && hasPace && showPaceLine && (
              <line
                x1={paceStartX}
                y1={paceStartY}
                x2={paceEndX}
                y2={paceEndY}
                className="chart-pace-line"
              />
            )}
            {hasPace && showProjectionLine && projected && (
              <line
                x1={projected.x1}
                y1={projected.y1}
                x2={projected.x2}
                y2={projected.y2}
                className="chart-projection-line"
              />
            )}
            {coach && hasPace && targetMs !== null && (
              <line
                x1={xOfMs(targetMs)}
                y1={M.top}
                x2={xOfMs(targetMs)}
                y2={M.top + plotH}
                className="chart-deadline-line"
              />
            )}
            {coach && projectedMeet && (
              <line
                x1={projectedMeet.x}
                y1={M.top}
                x2={projectedMeet.x}
                y2={M.top + plotH}
                className="chart-meet-line"
              />
            )}
            {goalLine && showGoalLine && (
              <line
                x1={M.left}
                y1={yOf(goalLine.value)}
                x2={W - M.right}
                y2={yOf(goalLine.value)}
                className="chart-goal-line"
              />
            )}
            {safePoints.length > 1 && <path d={linePath} className="chart-line" />}
            </g>
            {safePoints.map((p, i) => {
              const cx = xOf(i);
              const cy = yOf(p[metric]);
              const isPr = i === prIdx && safePoints.length > 1;
              const isHover = i === hoverIdx;
              return (
                <g key={p.session_id + "-" + p.session_date}>
                  <circle
                    cx={cx}
                    cy={cy}
                    r={isHover ? 6 : isPr ? 5 : 3.5}
                    className={"chart-dot" + (isPr ? " pr" : "") + (isHover ? " hover" : "")}
                  />
                  <circle
                    cx={cx}
                    cy={cy}
                    r={14}
                    fill="transparent"
                    className="chart-hit"
                    onMouseEnter={() => setHoverIdx(i)}
                    onFocus={() => setHoverIdx(i)}
                    onClick={(e) => {
                      e.stopPropagation();
                      setPopup({ kind: "session", idx: i, x: cx, y: cy });
                    }}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        setPopup({ kind: "session", idx: i, x: cx, y: cy });
                      }
                    }}
                    tabIndex={0}
                    aria-label={`${formatShortDate(p.session_date)}: ${formatNumber(p[metric])} ${unit}`}
                  />
                </g>
              );
            })}
            {coach && hasPace && showPaceLine && milestoneMarkers.map((m) => (
              <circle
                key={m.pct}
                cx={m.x}
                cy={m.y}
                r={m.reached ? 4 : 3}
                className={"chart-milestone" + (m.reached ? " reached" : "")}
                onClick={(e) => {
                  e.stopPropagation();
                  setPopup({ kind: "milestone", ...m });
                }}
              >
                <title>{`${m.pct}% milestone${m.reached ? " (reached)" : ""}`}</title>
              </circle>
            ))}
            {coach && hasPace && showPaceLine && (
              <circle
                cx={paceEndX}
                cy={paceEndY}
                r={4}
                className="chart-intersection"
                onClick={(e) => {
                  e.stopPropagation();
                  setPopup({
                    kind: "intersection",
                    id: "pace-target",
                    title: "Target at deadline",
                    note: "Required pace reaches the goal",
                    date: chartGoal?.target_date ?? "",
                    value: paceGoalVal ?? 0,
                    x: paceEndX,
                    y: paceEndY,
                  });
                }}
              >
                <title>Target at deadline</title>
              </circle>
            )}
            {projectedMeet && (
              <circle
                cx={projectedMeet.x}
                cy={projectedMeet.y}
                r={4}
                className="chart-intersection"
                onClick={(e) => {
                  e.stopPropagation();
                  setPopup({
                    kind: "intersection",
                    id: "projected-meet",
                    title: "Projected meet",
                    note: "Current trend reaches the goal",
                    date: projectedMeet.date,
                    value: goalTargetVal ?? 0,
                    x: projectedMeet.x,
                    y: projectedMeet.y,
                  });
                }}
              >
                <title>{`Projected meet ${formatAxisDate(projectedMeet.date)}`}</title>
              </circle>
            )}
            {axisLabels.map((l) => (
              <text key={l.key} x={l.x} y={H - 8} textAnchor={l.anchor} className="chart-axis">
                {l.label}
              </text>
            ))}
          </svg>
          {popup && (
            <div
              className={"chart-popup" + (popup.y / H < 0.35 ? " below" : "")}
              style={{
                left: `${Math.min(82, Math.max(18, (popup.x / W) * 100))}%`,
                top: `${(popup.y / H) * 100}%`,
              }}
              role="dialog"
              aria-label="Point details"
            >
              <button
                type="button"
                className="chart-popup-close"
                aria-label="Close point details"
                onClick={() => setPopup(null)}
              >
                ×
              </button>
              {popup.kind === "session" && safePoints[popup.idx] && (() => {
                const p = safePoints[popup.idx];
                const isPr = popup.idx === prIdx && safePoints.length > 1;
                return (
                  <div className="chart-popup-body">
                    <div className="chart-popup-head">
                      <strong>{formatShortDateWithYear(p.session_date)}</strong>
                      <span className="badge">Actual{isPr ? " · PR" : ""}</span>
                    </div>
                    <span>
                      {metricLabel}: <strong>{formatNumber(p[metric])} {unit}</strong>
                    </span>
                    <span className="muted small">
                      {p.sets} set{p.sets === 1 ? "" : "s"}
                      {p.best_reps !== null
                        ? ` · best ${formatNumber(p.max_weight)} ${unit} × ${p.best_reps}`
                        : ""}
                    </span>
                  </div>
                );
              })()}
              {popup.kind === "milestone" && (
                <div className="chart-popup-body">
                  <div className="chart-popup-head">
                    <strong>
                      {popup.pct}% milestone{popup.reached ? " · reached" : ""}
                    </strong>
                    <span className="badge">Required pace</span>
                  </div>
                  <span>Date: {formatShortDateWithYear(popup.date)}</span>
                  <span className="muted small">
                    Target at marker: <strong>{formatNumber(popup.value)} {unit}</strong>
                  </span>
                </div>
              )}
              {popup.kind === "intersection" && (
                <div className="chart-popup-body">
                  <div className="chart-popup-head">
                    <strong>{popup.title}</strong>
                    <span className="badge">
                      {popup.id === "projected-meet" ? "Projected" : "Required pace"}
                    </span>
                  </div>
                  <span>{popup.note}</span>
                  <span className="muted small">
                    {popup.date ? `${formatShortDateWithYear(popup.date)} · ` : ""}
                    <strong>{formatNumber(popup.value)} {unit}</strong>
                  </span>
                </div>
              )}
            </div>
          )}
          {activePoint ? (
            <div className="chart-readout">
              <strong>{formatShortDateWithYear(activePoint.session_date)}</strong>
              <span>
                {metricLabel}: <strong>{formatNumber(activePoint[metric])} {unit}</strong>
              </span>
              <span className="muted small">
                {activePoint.sets} set{activePoint.sets === 1 ? "" : "s"}
                {activePoint.best_reps !== null ? ` · best ${formatNumber(activePoint.max_weight)} ${unit} × ${activePoint.best_reps}` : ""}
              </span>
            </div>
          ) : (
            <div className="chart-readout muted small">
              Peak {metricLabel.toLowerCase()}: <strong>{formatNumber(values[prIdx])} {unit}</strong> ({formatShortDateWithYear(safePoints[prIdx].session_date)}) · Hover points for details
            </div>
          )}
        </div>
        </>
      )}
    </div>
  );
}

function ActivityConsistencyChart({
  weeks,
  months,
  years,
  unit,
  level,
  metric,
}: {
  weeks: WeeklyStat[];
  months: MonthlyStat[];
  years: YearlyStat[];
  unit: WeightUnit;
  level: ActivityLevel;
  metric: ActivityMetric;
}) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);

  const items = useMemo(() => {
    if (level === "year") {
      return (years ?? []).map((y) => ({
        key: y.year,
        axisLabel: y.year,
        fullLabel: y.year,
        workouts: y.workouts,
        completed_sets: y.completed_sets,
        volume: y.volume,
      }));
    }
    if (level === "month") {
      return (months ?? []).map((m) => ({
        key: m.month,
        axisLabel: formatMonthShort(m.month),
        fullLabel: formatMonthShort(m.month),
        workouts: m.workouts,
        completed_sets: m.completed_sets,
        volume: m.volume,
      }));
    }
    return (weeks ?? []).map((w) => ({
      key: w.week_start,
      axisLabel: formatAxisDate(w.week_start),
      fullLabel: "Week of " + formatShortDateWithYear(w.week_start),
      workouts: w.workouts,
      completed_sets: w.completed_sets,
      volume: w.volume,
    }));
  }, [level, weeks, months, years]);

  const values = items.map((it) => it[metric]);
  const maxVal = Math.max(1, ...values);

  const W = 680;
  const H = 190;
  const M = { top: 18, right: 40, bottom: 30, left: 44 };
  const plotW = W - M.left - M.right;
  const plotH = H - M.top - M.bottom;
  const step = items.length > 0 ? plotW / items.length : plotW;
  const barW = Math.max(3, Math.min(34, step * 0.66));
  const labelEvery = Math.max(1, Math.ceil(items.length / 6));

  const active = hoverIdx !== null && items[hoverIdx] ? items[hoverIdx] : null;
  const activeCount = items.filter((it) => it.workouts > 0).length;
  const suffix = metric === "volume" ? " " + unit : metric === "workouts" ? " workouts" : " sets";
  const levelPlural = level === "year" ? "years" : level === "month" ? "months" : "weeks";
  const heading =
    level === "year"
      ? "Yearly Consistency"
      : level === "month"
        ? "Monthly Consistency"
        : "Weekly Consistency";

  return (
    <div className="card stats-chart-card">
      <div className="stats-chart-head">
        <div>
          <h3 className="section-title">
            {heading} ({items.length} {items.length === 1 ? level : levelPlural})
          </h3>
          <p className="muted small">
            {activeCount} of {items.length} {levelPlural} active
          </p>
        </div>
      </div>

      <div className="chart-wrap" onMouseLeave={() => setHoverIdx(null)}>
        <svg className="chart-svg" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={`${heading} bar chart`}>
          {[0, 0.5, 1].map((t, i) => {
            const tv = maxVal * t;
            const yy = M.top + plotH - t * plotH;
            return (
              <g key={i}>
                <line x1={M.left} y1={yy} x2={W - M.right} y2={yy} className="chart-grid" />
                <text x={M.left - 8} y={yy + 4} textAnchor="end" className="chart-axis">
                  {formatCompact(metric === "volume" ? tv : Math.round(tv))}
                </text>
              </g>
            );
          })}
          {items.map((it, i) => {
            const v = it[metric];
            const h = v > 0 ? Math.max(4, (v / maxVal) * plotH) : 2;
            const x = M.left + i * step + (step - barW) / 2;
            const y = M.top + plotH - h;
            const isCurrent = i === items.length - 1;
            const showLabel = i % labelEvery === 0 || isCurrent;
            return (
              <g
                key={it.key}
                onMouseEnter={() => setHoverIdx(i)}
                onFocus={() => setHoverIdx(i)}
                tabIndex={0}
                aria-label={`${it.fullLabel}: ${formatNumber(v)}${suffix}`}
              >
                <rect
                  x={x}
                  y={y}
                  width={barW}
                  height={h}
                  rx={barW >= 8 ? 4 : 1.5}
                  className={
                    "chart-bar" +
                    (v === 0 ? " empty" : "") +
                    (isCurrent ? " current" : "") +
                    (hoverIdx === i ? " hover" : "")
                  }
                />
                {showLabel && (
                  <text x={x + barW / 2} y={H - 8} textAnchor="middle" className="chart-axis">
                    {it.axisLabel}
                  </text>
                )}
              </g>
            );
          })}
        </svg>
        <div className="chart-readout muted small">
          {active ? (
            <>
              <strong>{active.fullLabel}</strong>
              <span>
                <strong>{active.workouts}</strong> workout{active.workouts === 1 ? "" : "s"} ·{" "}
                <strong>{active.completed_sets}</strong> sets ·{" "}
                <strong>{formatCompact(active.volume)} {unit}</strong> vol
              </span>
            </>
          ) : (
            <span>Current {level} highlighted · Hover bars for totals</span>
          )}
        </div>
      </div>
    </div>
  );
}

function MonthlyStatsCard({
  months,
  unit,
  periodLabel,
}: {
  months: MonthlyStat[];
  unit: WeightUnit;
  periodLabel: string;
}) {
  const safe = months ?? [];
  const maxWorkouts = Math.max(1, ...safe.map((m) => m.workouts));
  return (
    <div className="card">
      <h3 className="section-title">Monthly Summary ({safe.length} Months)</h3>
      <p className="muted small">{periodLabel}</p>
      <div className="monthly-bars" aria-hidden="true">
        {safe.map((m) => {
          const pct = m.workouts > 0 ? Math.max(8, (m.workouts / maxWorkouts) * 100) : 3;
          return (
            <div key={m.month} className="monthly-bar-col">
              <div className="monthly-bar-track">
                <div
                  className={"monthly-bar-fill" + (m.workouts === 0 ? " empty" : "")}
                  style={{ height: pct + "%" }}
                  title={`${formatMonthShort(m.month)}: ${m.workouts} workout(s)`}
                />
              </div>
              <span className="muted small">{formatMonthShort(m.month)}</span>
            </div>
          );
        })}
      </div>
      <div className="monthly-table-wrap">
        <table className="monthly-table">
          <thead>
            <tr>
              <th>Month</th>
              <th className="num">Workouts</th>
              <th className="num">Sets</th>
              <th className="num">Volume ({unit})</th>
            </tr>
          </thead>
          <tbody>
            {[...safe].reverse().map((m) => (
              <tr key={m.month}>
                <td>{m.month}</td>
                <td className="num">{m.workouts}</td>
                <td className="num">{m.completed_sets}</td>
                <td className="num">{formatCompact(m.volume)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

function MuscleBalanceCard({ groups }: { groups: MuscleGroupStat[] }) {
  const safe = groups ?? [];
  const maxSets = Math.max(1, ...safe.map((g) => g.sets));
  const totalSets = safe.reduce((sum, g) => sum + g.sets, 0);
  const top = safe[0];
  const topShare = top && totalSets > 0 ? top.sets / totalSets : 0;
  const expectedGroups = 8;
  const hhi = safe.reduce((sum, g) => sum + (totalSets > 0 ? (g.sets / totalSets) ** 2 : 0), 0);
  const base = 1 / expectedGroups;
  const biasPct = Math.round(Math.max(0, Math.min(1, (hhi - base) / (1 - base))) * 100);

  return (
    <div className="card">
      <h3 className="section-title">Muscle Bias (Selected Period)</h3>
      {safe.length === 0 || !top ? (
        <p className="muted small">Complete sets to see which muscle groups you've targeted.</p>
      ) : (
        <>
          <div className="muscle-bias-summary">
            <p className="small">
              Max bias has been on <strong>{capitalize(top.muscle_group)}</strong> for the selected
              period — {Math.round(topShare * 100)}% of {totalSets} set{totalSets === 1 ? "" : "s"}
            </p>
            <div
              className="muscle-bias-scale"
              role="meter"
              aria-label="Muscle bias"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={biasPct}
            >
              <div className="muscle-bias-track">
                <div className="muscle-bias-marker" style={{ left: biasPct + "%" }} />
              </div>
              <div className="muscle-bias-scale-labels muted small">
                <span>Spread</span>
                <span>Max bias</span>
              </div>
            </div>
          </div>
          <ul className="muscle-bars">
            {safe.map((g) => {
              const pct = totalSets > 0 ? Math.round((g.sets / totalSets) * 100) : 0;
              return (
                <li key={g.muscle_group} className="muscle-bar-row">
                  <span className="muscle-bar-name">{capitalize(g.muscle_group)}</span>
                  <div className="muscle-bar-track">
                    <div
                      className={"muscle-bar-fill" + (g.muscle_group === top.muscle_group ? " top" : "")}
                      style={{ width: Math.max(4, (g.sets / maxSets) * 100) + "%" }}
                    />
                  </div>
                  <span className="muscle-bar-count muted small">
                    {pct}% · {g.sets}
                  </span>
                </li>
              );
            })}
          </ul>
        </>
      )}
    </div>
  );
}

function HistoryScreen({
  clientId,
  workspaceId,
  unit,
  sessions,
  goals,
  controlledPeriod,
}: {
  userId: number;
  clientId?: number;
  workspaceId?: number;
  unit: WeightUnit;
  sessions: SessionSummary[];
  goals?: ClientGoal[];
  hideHistoryTab?: boolean;
  hideChrome?: boolean;
  controlledPeriod?: {
    period: StatsPeriod;
    setPeriod: (p: StatsPeriod) => void;
    customStart: string;
    setCustomStart: (v: string) => void;
    customEnd: string;
    setCustomEnd: (v: string) => void;
  };
}) {
  const [tab, setTab] = usePersistedTab(
    `gymnote:coach-progress-tab:v1:${workspaceId ?? 0}:${clientId ?? 0}`,
    "overview",
    ["overview", "consistency", "strength"] as const,
  );
  const [stats, setStats] = useState<Stats | null>(null);
  const [statsError, setStatsError] = useState<unknown>(null);
  const [assignments, setAssignments] = useState<Assignment[]>([]);
  const statsKeyBase = `gymnote:stats:coach:${workspaceId ?? 0}:${clientId ?? 0}`;
  const [selectedExercise, setSelectedExercise] = usePersistedString(`${statsKeyBase}:exercise`, "");
  const [progMetric, setProgMetric] = usePersistedTab<ProgressionMetric>(
    `${statsKeyBase}:metric`,
    "max_weight",
    ["max_weight", "est_1rm", "volume"] as const,
  );
  const [weeklyMetric, setWeeklyMetric] = useState<ActivityMetric>("workouts");
  const [localPeriod, setLocalPeriod] = useState<StatsPeriod>("all");
  const [localCustomStart, setLocalCustomStart] = useState<string>(() => shiftIsoDate(todayIso(), -89));
  const [localCustomEnd, setLocalCustomEnd] = useState<string>(() => todayIso());
  const period = controlledPeriod?.period ?? localPeriod;
  const setPeriod = controlledPeriod?.setPeriod ?? setLocalPeriod;
  const customStart = controlledPeriod?.customStart ?? localCustomStart;
  const setCustomStart = controlledPeriod?.setCustomStart ?? setLocalCustomStart;
  const customEnd = controlledPeriod?.customEnd ?? localCustomEnd;
  const setCustomEnd = controlledPeriod?.setCustomEnd ?? setLocalCustomEnd;
  const activityLevel: ActivityLevel =
    period === "week"
      ? "week"
      : period === "month"
        ? "month"
        : period === "year" || period === "all"
          ? "year"
          : "month";
  const chartRef = useRef<HTMLDivElement | null>(null);
  const statsReqRef = useRef(0);

  const { startDate, endDate } = useMemo(() => {
    const today = todayIso();
    if (period === "week") return { startDate: shiftIsoDate(today, -6), endDate: today };
    if (period === "month") return { startDate: shiftIsoDate(today, -29), endDate: today };
    if (period === "year") return { startDate: shiftIsoDate(today, -364), endDate: today };
    if (period === "all") return { startDate: "1970-01-01", endDate: today };
    if (period === "custom") {
      return { startDate: customStart || "1970-01-01", endDate: customEnd || today };
    }
    return { startDate: "1970-01-01", endDate: today };
  }, [period, customStart, customEnd]);

  const periodLabel = useMemo(() => {
    if (period === "all") return "All time";
    if (period === "week") return "Last 7 days";
    if (period === "month") return "Last 30 days";
    if (period === "year") return "Last 12 months";
    return `${customStart || "Start"} – ${customEnd || "Today"}`;
  }, [period, customStart, customEnd]);

  const goalLine = useMemo(() => {
    if (!goals || !stats || !stats.progression_exercise) return null;
    const metricMap: Record<ProgressionMetric, string[]> = {
      max_weight: ["exercise_max_weight", "exercise_1rm"],
      est_1rm: ["exercise_e1rm"],
      volume: ["exercise_volume"],
    };
    const match = goals.find(
      (g) =>
        g.status === "active" &&
        g.exercise_name?.toLowerCase() === stats.progression_exercise?.toLowerCase() &&
        metricMap[progMetric].includes(g.metric_type) &&
        (g.target_value !== null || g.range_low !== null),
    );
    if (!match) return null;
    let target = match.target_value ?? match.range_low;
    if (target === null) return null;
    const goalUnit = match.unit ?? stats.unit;
    if ((goalUnit === "lb" || goalUnit === "kg") && goalUnit !== stats.unit) {
      target = convertWeightClient(target, goalUnit, stats.unit);
    }
    return {
      value: target,
      label: `Goal ${formatNumber(target)} ${stats.unit}`,
    };
  }, [goals, stats, progMetric]);

  const progressionGoal = useMemo(() => {
    if (!goals || !stats?.progression_exercise) return null;
    const metricMap: Record<ProgressionMetric, string[]> = {
      max_weight: ["exercise_max_weight", "exercise_1rm"],
      est_1rm: ["exercise_e1rm"],
      volume: ["exercise_volume"],
    };
    return (
      goals.find(
        (g) =>
          g.status === "active" &&
          g.exercise_name?.toLowerCase() === stats.progression_exercise?.toLowerCase() &&
          metricMap[progMetric].includes(g.metric_type),
      ) ?? null
    );
  }, [goals, stats, progMetric]);
  const goalExerciseNames = useMemo(
    () =>
      (goals ?? [])
        .filter((g) => g.status === "active" && g.exercise_name)
        .map((g) => g.exercise_name as string),
    [goals],
  );

  const loadStats = useCallback(async () => {
    const reqId = ++statsReqRef.current;
    try {
      const next = await getStats({
        unit,
        date: todayIso(),
        exercise: selectedExercise || undefined,
        start_date: startDate,
        end_date: endDate,
        user_id: clientId,
      });
      if (reqId !== statsReqRef.current) return;
      setStats(next);
      setStatsError(null);
    } catch (err) {
      if (reqId !== statsReqRef.current) return;
      setStatsError(err);
    }
  }, [unit, selectedExercise, startDate, endDate, clientId]);

  useEffect(() => {
    void loadStats();
  }, [loadStats, sessions]);

  useEffect(() => {
    if (!stats) return;
    if (selectedExercise && !(stats.exercises ?? []).includes(selectedExercise)) {
      setSelectedExercise("");
    }
  }, [stats, selectedExercise]);

  useEffect(() => {
    if (clientId == null || workspaceId == null) return;
    listAssignments(clientId, workspaceId)
      .then((rows) => setAssignments(Array.isArray(rows) ? rows : []))
      .catch(() => {});
  }, [clientId, workspaceId, sessions]);

  const periodControls = (extra?: ReactNode) => (
    <div className="card stats-controls-bar">
      <div className="stats-controls-group" role="group" aria-label="Period">
        {(
          [
            ["all", "All"],
            ["week", "Week"],
            ["month", "Month"],
            ["year", "Year"],
            ["custom", "Custom"],
          ] as const
        ).map(([key, label]) => (
          <button
            key={key}
            type="button"
            className={"pill" + (period === key ? " active" : "")}
            aria-pressed={period === key}
            onClick={() => setPeriod(key)}
          >
            {label}
          </button>
        ))}
      </div>
      {extra}
      {period === "custom" && (
        <div className="stats-date-range stats-controls-dates">
          <label className="stats-date-field">
            <span className="muted small">Start</span>
            <input type="date" className="input" value={customStart} max={customEnd || undefined} onChange={(e) => setCustomStart(e.target.value)} />
          </label>
          <label className="stats-date-field">
            <span className="muted small">End</span>
            <input type="date" className="input" value={customEnd} min={customStart || undefined} onChange={(e) => setCustomEnd(e.target.value)} />
          </label>
        </div>
      )}
    </div>
  );

  const periodAssignments = assignments.filter((a) => {
    const d = a.scheduled_date ?? a.start_date;
    if (!d) return false;
    if (a.scheduled_date) return d >= startDate && d <= endDate;
    const aStart = a.start_date ?? d;
    const aEnd = a.end_date ?? aStart;
    return aStart <= endDate && aEnd >= startDate;
  });
  const completedAssignments = periodAssignments.filter((a) => a.completed_at).length;
  const assignPct = periodAssignments.length > 0 ? Math.round((completedAssignments / periodAssignments.length) * 100) : 0;

  const readinessAvgs = useMemo(() => {
    const list = sessions.filter((s) => s.session_date >= startDate && s.session_date <= endDate);
    const avg = (key: "readiness_sleep" | "readiness_energy" | "readiness_stress" | "readiness_mood") => {
      const vals = list.map((s) => s[key]).filter((v): v is number => typeof v === "number" && v > 0);
      if (vals.length === 0) return null;
      return Math.round((vals.reduce((a, b) => a + b, 0) / vals.length) * 10) / 10;
    };
    return {
      count: list.length,
      sleep: avg("readiness_sleep"),
      energy: avg("readiness_energy"),
      stress: avg("readiness_stress"),
      mood: avg("readiness_mood"),
    };
  }, [sessions, startDate, endDate]);

  return (
    <section className="screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Stats &amp; Consistency</h2>
      </div>
      <div className="filter-pills" role="tablist">
        {(
          [
            ["overview", "Overview"],
            ["consistency", "Consistency"],
            ["strength", "Strength"],
          ] as const
        ).map(([key, label]) => (
          <button
            key={key}
            type="button"
            role="tab"
            aria-selected={tab === key}
            className={"pill" + (tab === key ? " active" : "")}
            onClick={() => setTab(key)}
          >
            {label}
          </button>
        ))}
      </div>

      {tab === "overview" && (
        <>
          {clientId != null && workspaceId != null && (
            <WeeklySummaryCard workspaceId={workspaceId} clientId={clientId} sessions={sessions} />
          )}
          {periodControls()}
          {statsError !== null && <p className="error-text">{errorMessage(statsError)}</p>}
          {stats && (
            <>
              <div className="stats-grid">
                <div className="card stat"><span className="stat-value">{stats.total_workouts}</span><span className="muted small">Workouts · {periodLabel} <InfoTip text="Sessions the client logged during the selected period." /></span></div>
                <div className="card stat"><span className="stat-value">{stats.completed_sets}</span><span className="muted small">Completed sets <InfoTip text="Set rows marked completed in the client's logged sessions during the period." /></span></div>
                <div className={"card stat" + (stats.weekly_streak > 0 ? " streak" : "")}><span className="stat-value">{stats.weekly_streak}</span><span className="muted small">Weekly streak</span></div>
                <div className="card stat">
                  <span className="stat-value">{periodAssignments.length > 0 ? `${completedAssignments}/${periodAssignments.length}` : "—"}</span>
                  <span className="muted small">Assigned completed{periodAssignments.length > 0 ? ` (${assignPct}%)` : ""}</span>
                </div>
              </div>
              {periodAssignments.length > 0 && (
                <div className="card plan-program-card">
                  <div className="program-card-head">
                    <strong>Adherence</strong>
                    <span className="muted small">{completedAssignments} of {periodAssignments.length} assigned completed</span>
                  </div>
                  <div className="plan-progress-track" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={assignPct}>
                    <div className="plan-progress-fill" style={{ width: `${assignPct}%` }} />
                  </div>
                </div>
              )}
              <div className="card">
                <h3 className="section-title">Check-ins (pre-session readiness)</h3>
                <p className="muted small">{readinessAvgs.count} session{readinessAvgs.count === 1 ? "" : "s"} in {periodLabel.toLowerCase()}</p>
                <div className="stats-grid">
                  <div className="card stat"><span className="stat-value">{readinessAvgs.sleep ?? "—"}</span><span className="muted small">Sleep avg /5 <InfoTip text="Average pre-session sleep rating (1–5) across sessions in the period." /></span></div>
                  <div className="card stat"><span className="stat-value">{readinessAvgs.energy ?? "—"}</span><span className="muted small">Energy avg /5 <InfoTip text="Average pre-session energy rating (1–5) across sessions in the period." /></span></div>
                  <div className="card stat"><span className="stat-value">{readinessAvgs.stress ?? "—"}</span><span className="muted small">Stress avg /5 <InfoTip text="Average pre-session stress rating (1–5) across sessions in the period." /></span></div>
                  <div className="card stat"><span className="stat-value">{readinessAvgs.mood ?? "—"}</span><span className="muted small">Mood avg /5 <InfoTip text="Average pre-session mood rating (1–5) across sessions in the period." /></span></div>
                </div>
              </div>
            </>
          )}
        </>
      )}

      {tab === "consistency" && (
        <>
          {periodControls(
            <div className="stats-controls-group" role="group" aria-label="Activity metric">
              {(
                [
                  ["workouts", "Workouts"],
                  ["completed_sets", "Sets"],
                  ["volume", "Volume"],
                ] as const
              ).map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  className={"pill" + (weeklyMetric === key ? " active" : "")}
                  aria-pressed={weeklyMetric === key}
                  onClick={() => setWeeklyMetric(key)}
                >
                  {label}
                </button>
              ))}
            </div>,
          )}
          {clientId != null && workspaceId != null && (
            <ConsistencyPanel workspaceId={workspaceId} clientId={clientId} startDate={startDate} endDate={endDate} />
          )}
          {statsError !== null && <p className="error-text">{errorMessage(statsError)}</p>}
          {stats && (
            <>
              <ActivityConsistencyChart
                weeks={stats.weekly_activity ?? []}
                months={stats.monthly_activity ?? []}
                years={stats.yearly_activity ?? []}
                unit={stats.unit}
                level={activityLevel}
                metric={weeklyMetric}
              />
              <div className="stats-two-col">
                <MonthlyStatsCard months={stats.monthly_activity ?? []} unit={stats.unit} periodLabel={periodLabel} />
                <MuscleBalanceCard groups={stats.muscle_groups ?? []} />
              </div>
            </>
          )}
        </>
      )}

      {tab === "strength" && (
        <>
          {periodControls(
            <div className="stats-controls-group" role="group" aria-label="Progression metric">
              {(
                [
                  ["max_weight", "Max weight"],
                  ["est_1rm", "Est. 1RM"],
                  ["volume", "Volume"],
                ] as const
              ).map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  className={"pill" + (progMetric === key ? " active" : "")}
                  aria-pressed={progMetric === key}
                  onClick={() => setProgMetric(key)}
                >
                  {label}
                </button>
              ))}
            </div>,
          )}
          {statsError !== null && <p className="error-text">{errorMessage(statsError)}</p>}
          {stats && (
            <>
              <div ref={chartRef}>
                <ProgressionChart
                  exerciseName={stats.progression_exercise}
                  exercises={stats.exercises ?? []}
                  points={stats.progression ?? []}
                  unit={stats.unit}
                  metric={progMetric}
                  periodLabel={periodLabel}
                  goalLine={goalLine}
                  goal={progressionGoal}
                  goalExercises={goalExerciseNames}
                  coach
                  onExerciseChange={setSelectedExercise}
                />
              </div>
            </>
          )}
        </>
      )}

    </section>
  );
}

// ---------------------------------------------------------------------------
// Exercises library screen (browse / search / filter / add custom)
// ---------------------------------------------------------------------------

const GOAL_METRIC_OPTIONS: {
  value: string;
  label: string;
  exercise: boolean;
  needsReps?: boolean;
}[] = [
  { value: "exercise_e1rm", label: "Exercise — Estimated 1RM (e1RM)", exercise: true },
  { value: "exercise_1rm", label: "Exercise — Tested 1RM (1 rep)", exercise: true },
  { value: "exercise_nrm", label: "Exercise — n-Rep Max (nRM)", exercise: true, needsReps: true },
  { value: "exercise_max_weight", label: "Exercise — Heaviest weight (any reps)", exercise: true },
  { value: "exercise_reps", label: "Exercise — Max reps", exercise: true },
  { value: "exercise_volume", label: "Exercise — Best session volume", exercise: true },
  { value: "body_weight", label: "Body weight", exercise: false },
  { value: "body_fat", label: "Body fat %", exercise: false },
  { value: "dexa_lean_mass", label: "DEXA — Lean mass", exercise: false },
  { value: "dexa_fat_mass", label: "DEXA — Fat mass", exercise: false },
  { value: "dexa_vat", label: "DEXA — Visceral fat (VAT)", exercise: false },
  { value: "dexa_bone_density", label: "DEXA — Bone density (BMD)", exercise: false },
  { value: "custom", label: "Custom", exercise: false },
];

function addRelativeDateIso(amount: number, unit: "weeks" | "months" | "years"): string {
  const base = new Date();
  const n = Math.max(1, Math.floor(Number(amount) || 1));
  if (unit === "weeks") base.setDate(base.getDate() + 7 * n);
  else if (unit === "months") base.setMonth(base.getMonth() + n);
  else base.setFullYear(base.getFullYear() + n);
  return toIsoDate(base);
}

function goalPaceLabel(status: string | null, goal?: ClientGoal | null): { label: string; tone: string } | null {
  switch (status) {
    case "on_pace": {
      if (
        goal &&
        goal.progress_percent !== null &&
        goal.expected_percent !== null &&
        goal.progress_percent > goal.expected_percent
      ) {
        return { label: "Ahead of pace", tone: "ahead-badge" };
      }
      return { label: "On pace", tone: "reviewed-badge" };
    }
    case "off_pace":
      return { label: "Off pace", tone: "at-risk-badge" };
    case "missed":
      return { label: "Missed", tone: "overdue-badge" };
    case "met":
      return { label: "Met", tone: "reviewed-badge" };
    case "needs_baseline":
      return { label: "Baseline missing", tone: "pending" };
    case "no_deadline":
      return { label: "No deadline", tone: "muted-badge" };
    default:
      return null;
  }
}

function goalEndedDate(goal: ClientGoal): string | null {
  if (goal.status === "active") return null;
  return (
    (goal.completed_at ? goal.completed_at.slice(0, 10) : null) ??
    goal.target_date ??
    (goal.updated_at ? goal.updated_at.slice(0, 10) : null)
  );
}

function goalEndedWithin30Days(goal: ClientGoal): boolean {
  const ended = goalEndedDate(goal);
  if (!ended) return false;
  const ts = Date.parse(ended + "T00:00:00");
  if (Number.isNaN(ts)) return false;
  return Date.now() - ts <= 30 * 24 * 60 * 60 * 1000;
}

function GoalProgressView({
  goal,
  coach = false,
  showProjections = true,
}: {
  goal: ClientGoal;
  coach?: boolean;
  showProjections?: boolean;
}) {
  const pct = Math.max(0, Math.min(100, goal.progress_percent ?? 0));
  const unit = goal.unit ?? "";
  const hasRange = goal.range_low !== null && goal.range_high !== null;
  const pace = coach ? goalPaceLabel(goal.pace_status, goal) : null;
  return (
    <div className="goal-card">
      <div className="goal-head">
        <strong>{goal.title}</strong>
        <span className="coach-link-actions">
          {coach && goal.overdue && <span className="badge overdue-badge">Overdue</span>}
          {coach && goal.at_risk && <span className="badge at-risk-badge">At risk</span>}
          {pace && <span className={"badge " + pace.tone}>{pace.label}</span>}
          <span className={"badge" + (goal.status === "completed" ? " reviewed-badge" : goal.status === "active" ? "" : " muted-badge")}>
            {goal.status}
          </span>
        </span>
      </div>
      <div className="goal-meta muted small">
        {GOAL_METRIC_OPTIONS.find((m) => m.value === goal.metric_type)?.label ?? goal.metric_type}
        {goal.exercise_name ? ` · ${goal.exercise_name}` : ""}
        {goal.metric_type === "exercise_nrm" && goal.rep_target ? ` (${goal.rep_target}RM)` : ""}
        {goal.start_date ? ` · start ${formatShortDate(goal.start_date)}` : ""}
        {goal.target_date ? ` · target ${formatShortDate(goal.target_date)}` : ""}
        {coach && goal.status === "active" && goal.days_left !== null
          ? ` · ${goal.days_left < 0 ? `${Math.abs(goal.days_left)}d overdue` : `${goal.days_left}d left`}`
          : ""}
      </div>
      <div className="goal-progress-track" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(pct)}>
        <div className="goal-progress-fill" style={{ width: `${pct}%` }} />
        {[50, 75, 90].map((m) => (
          <span key={m} className={"goal-milestone" + (goal.milestones_reached?.includes(m) ? " reached" : "")} style={{ left: `${m}%` }} title={`${m}%`} />
        ))}
      </div>
      <div className="goal-values small">
        <div className="goal-values-main">
          <span className="muted">Start: {goal.start_value ?? "—"} {unit}</span>
          <span>
            Current: <strong>{goal.current_value ?? "—"} {unit}</strong>
          </span>
          <span className="muted">
            Target: {hasRange ? `${goal.range_low}–${goal.range_high}` : goal.target_value ?? "—"} {unit}
          </span>
        </div>
        {goal.progress_percent !== null && <span className="goal-pct">{goal.progress_percent}%</span>}
      </div>
      {coach && goal.pace_status && goal.pace_status !== "met" && goal.pace_status !== "no_deadline" && (
        <div className="goal-pace-details muted small">
          {goal.expected_percent !== null && <span>Expected {goal.expected_percent}%</span>}
          {goal.behind_percent !== null && goal.behind_percent > 0 && <span> · Behind {goal.behind_percent}%</span>}
          {goal.tolerance_percent !== null && <span> · Tolerance {goal.tolerance_percent}%</span>}
          {showProjections && goal.projected_date && goal.projection_possible && (
            <span> · Projected {formatShortDate(goal.projected_date)}</span>
          )}
        </div>
      )}
      {goal.status === "completed" && (
        <p className="small muted">Completed{goal.completed_at ? ` ${goal.completed_at.slice(0, 10)}` : ""} · achieved {goal.achieved_value ?? goal.current_value ?? "—"} {unit}</p>
      )}
      {goal.milestones_reached?.length > 0 && (
        <div className="goal-milestone-badges small">
          {goal.milestones_reached.map((m) => (
            <span key={m} className="badge"> {m}% </span>
          ))}
        </div>
      )}
      {goal.notes && <p className="muted small">{goal.notes}</p>}
    </div>
  );
}

function SelfBodyMetricsPanel({
  userId,
  unit,
  onChanged,
}: {
  userId: number;
  unit: WeightUnit;
  onChanged?: () => void;
}) {
  const [metrics, setMetrics] = useState<BodyMetric[]>([]);
  const [photos, setPhotos] = useState<ProgressPhoto[]>([]);
  const [error, setError] = useState<unknown>(null);
  const [metricForm, setMetricForm] = useDraftState(
    `gymnote:draft:my-metric:v1:${userId}`,
    { recorded_on: todayIso(), weight: "", body_fat: "", notes: "" },
  );
  const [photoDraft, setPhotoDraft] = useDraftState(
    `gymnote:draft:my-photo:v1:${userId}`,
    { date: todayIso(), notes: "" },
  );
  const [uploading, setUploading] = useState(false);

  const load = useCallback(async () => {
    try {
      const [m, p] = await Promise.all([listMyMetrics(), listMyPhotos()]);
      setMetrics(Array.isArray(m) ? m : []);
      setPhotos(Array.isArray(p) ? p : []);
      setError(null);
    } catch (err) {
      setError(err);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function addMetric(e: FormEvent) {
    e.preventDefault();
    if (!metricForm.weight && !metricForm.body_fat && !metricForm.notes.trim()) return;
    try {
      await createMyMetric({
        recorded_on: metricForm.recorded_on || undefined,
        weight: metricForm.weight ? Number(metricForm.weight) : undefined,
        weight_unit: unit,
        body_fat: metricForm.body_fat ? Number(metricForm.body_fat) : undefined,
        notes: metricForm.notes.trim() || undefined,
      });
      setMetricForm({ recorded_on: todayIso(), weight: "", body_fat: "", notes: "" });
      await load();
      onChanged?.();
    } catch (err) {
      setError(err);
    }
  }

  async function addPhoto(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const input = e.currentTarget.elements.namedItem("photo") as HTMLInputElement | null;
    const file = input?.files?.[0];
    if (!file) return;
    setUploading(true);
    setError(null);
    try {
      await uploadMyPhoto(file, {
        taken_on: photoDraft.date || undefined,
        notes: photoDraft.notes.trim() || undefined,
      });
      setPhotoDraft({ date: todayIso(), notes: "" });
      if (input) input.value = "";
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setUploading(false);
    }
  }

  return (
    <div className="card self-metrics-card">
      <h3 className="section-title">My body metrics &amp; photos</h3>
      <p className="muted small">Track your own weight, body fat, measurements and progress photos.</p>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      <h4 className="section-title">Body metrics</h4>
      <form className="client-metric-form" onSubmit={(e) => void addMetric(e)}>
        <input className="input" type="date" value={metricForm.recorded_on} onChange={(e) => setMetricForm({ ...metricForm, recorded_on: e.target.value })} aria-label="Metric date" />
        <input className="input" type="number" step="0.1" placeholder={`Weight (${unit})`} value={metricForm.weight} onChange={(e) => setMetricForm({ ...metricForm, weight: e.target.value })} />
        <input className="input" type="number" step="0.1" placeholder="Body fat %" value={metricForm.body_fat} onChange={(e) => setMetricForm({ ...metricForm, body_fat: e.target.value })} />
        <input className="input" placeholder="Notes" value={metricForm.notes} onChange={(e) => setMetricForm({ ...metricForm, notes: e.target.value })} />
        <button type="submit" className="btn small primary">Add metric</button>
      </form>
      {metrics.length === 0 ? (
        <p className="muted small">No measurements recorded yet.</p>
      ) : (
        <ul className="history-list">
          {metrics.map((m) => (
            <li key={m.id} className="dashboard-session-row">
              <span>
                <strong>{formatShortDate(m.recorded_on)}</strong>
                <span className="muted small">
                  {m.weight !== null ? ` · ${m.weight} ${m.weight_unit}` : ""}
                  {m.body_fat !== null ? ` · ${m.body_fat}% body fat` : ""}
                  {m.notes ? ` · ${m.notes}` : ""}
                </span>
              </span>
              <RowMenu label="Metric actions">
                <button type="button" className="row-menu-item danger" onClick={() => void deleteMyMetric(m.id).then(() => { void load(); onChanged?.(); }).catch(setError)}>
                  Delete metric
                </button>
              </RowMenu>
            </li>
          ))}
        </ul>
      )}

      <h4 className="section-title">Progress photos</h4>
      <form className="client-metric-form" onSubmit={(e) => void addPhoto(e)}>
        <input className="input" type="date" value={photoDraft.date} onChange={(e) => setPhotoDraft({ ...photoDraft, date: e.target.value })} aria-label="Photo date" />
        <input className="input" placeholder="Notes" value={photoDraft.notes} onChange={(e) => setPhotoDraft({ ...photoDraft, notes: e.target.value })} />
        <input className="input" type="file" name="photo" accept="image/jpeg,image/png,image/webp" aria-label="Progress photo" />
        <button type="submit" className="btn small primary" disabled={uploading}>{uploading ? "Uploading…" : "Upload photo"}</button>
      </form>
      {photos.length === 0 ? (
        <p className="muted small">No progress photos yet.</p>
      ) : (
        <div className="progress-photo-grid">
          {photos.map((p) => (
            <figure key={p.id} className="progress-photo">
              <img src={myPhotoUrl(p.id)} alt={`Progress ${p.taken_on}`} loading="lazy" />
              <figcaption>
                <span className="small">{formatShortDate(p.taken_on)}{p.notes ? ` · ${p.notes}` : ""}</span>
                <RowMenu label="Photo actions">
                  <button type="button" className="row-menu-item danger" onClick={() => void deleteMyPhoto(p.id).then(load).catch(setError)}>
                    Delete photo
                  </button>
                </RowMenu>
              </figcaption>
            </figure>
          ))}
        </div>
      )}
    </div>
  );
}

const EXERCISE_EQUIPMENT_OPTIONS = [
  "barbell",
  "dumbbell",
  "kettlebell",
  "cable",
  "machine",
  "bodyweight",
  "band",
  "medicine ball",
  "other",
];

function ExercisesScreen({ currentUserId, canManage }: { currentUserId: number; canManage: boolean }) {
  const [queryText, setQueryText] = useState("");
  const [group, setGroup] = useState<MuscleGroup | "all">("all");
  const [equipment, setEquipment] = useState("all");
  const [favoritesOnly, setFavoritesOnly] = useState(false);
  const [results, setResults] = useState<Exercise[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [version, setVersion] = useState(0);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [form, setForm] = useState<{ editing?: Exercise } | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    const timer = window.setTimeout(() => {
      listExercises({
        q: queryText.trim() || undefined,
        muscle_group: group === "all" ? undefined : group,
        equipment: equipment === "all" ? undefined : equipment,
        favorites: favoritesOnly || undefined,
      })
        .then((list) => {
          if (!cancelled) {
            setResults(Array.isArray(list) ? list : []);
            setError(null);
          }
        })
        .catch((err) => {
          if (!cancelled) setError(err);
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }, 150);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [queryText, group, equipment, favoritesOnly, version]);

  async function toggleFavorite(ex: Exercise) {
    try {
      const res = await toggleExerciseFavorite(ex.id);
      setResults((prev) =>
        prev.map((e) => (e.id === ex.id ? { ...e, is_favorite: res.favorite } : e)),
      );
      if (favoritesOnly) setVersion((v) => v + 1);
    } catch (err) {
      setError(err);
    }
  }

  const withEquipment = results.filter((ex) => (ex.equipment ?? "").trim().length > 0);
  const withoutEquipment = results.filter((ex) => (ex.equipment ?? "").trim().length === 0);

  function renderExerciseCard(ex: Exercise) {
    return (
      <li key={ex.id} className="exercise-card-wrap">
        <button type="button" className="exercise-card" onClick={() => setSelectedId(ex.id)}>
          <span className="exercise-card-head">
            <strong>{ex.name}</strong>
            <span className="exercise-card-badges">
              {ex.is_custom && <span className="badge">custom</span>}
              <span className="badge muscle">{capitalize(ex.muscle_group)}</span>
            </span>
          </span>
          {(ex.equipment || ex.secondary_muscles) && (
            <span className="exercise-card-meta muted small">
              {[ex.equipment ? capitalize(ex.equipment) : "", ex.secondary_muscles]
                .filter(Boolean)
                .join(" · ")}
            </span>
          )}
          {(ex.description || ex.cues) && (
            <span className="exercise-card-desc small">{ex.description || ex.cues}</span>
          )}
          {ex.keywords && <span className="exercise-card-keywords small muted">{ex.keywords}</span>}
        </button>
        <button
          type="button"
          className={"exercise-fav-btn" + (ex.is_favorite ? " active" : "")}
          aria-label={ex.is_favorite ? `Remove ${ex.name} from favorites` : `Add ${ex.name} to favorites`}
          aria-pressed={ex.is_favorite}
          onClick={() => void toggleFavorite(ex)}
        >
          {ex.is_favorite ? "★" : "☆"}
        </button>
      </li>
    );
  }

  return (
    <section className="screen exercises-screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Exercises</h2>
        {canManage && (
          <button type="button" className="btn primary" onClick={() => setForm({})}>
            + Add exercise
          </button>
        )}
      </div>

      <div className="card exercises-toolbar">
        <div className="exercises-search-row">
          <input
            className="input"
            placeholder="Search name, keywords, cues or description…"
            value={queryText}
            onChange={(e) => setQueryText(e.target.value)}
            aria-label="Search exercises"
          />
          <button
            type="button"
            className={"btn small" + (favoritesOnly ? " active" : "")}
            aria-pressed={favoritesOnly}
            onClick={() => setFavoritesOnly((v) => !v)}
          >
            ★ Favorites
          </button>
        </div>
        <div className="filter-pills">
          <button
            type="button"
            className={"pill" + (group === "all" ? " active" : "")}
            onClick={() => setGroup("all")}
          >
            All
          </button>
          {MUSCLE_GROUPS.map((g) => (
            <button
              key={g}
              type="button"
              className={"pill" + (group === g ? " active" : "")}
              onClick={() => setGroup(g)}
            >
              {capitalize(g)}
            </button>
          ))}
        </div>
        <div className="exercises-filter-row">
          <label className="small exercises-equipment-filter">
            <span>Equipment</span>
            <select
              className="input"
              value={equipment}
              onChange={(e) => setEquipment(e.target.value)}
            >
              <option value="all">All equipment</option>
              {EXERCISE_EQUIPMENT_OPTIONS.map((eq) => (
                <option key={eq} value={eq}>
                  {capitalize(eq)}
                </option>
              ))}
            </select>
          </label>
          <span className="muted small">
            {loading ? "Loading exercises…" : `${results.length} exercise${results.length === 1 ? "" : "s"}`}
          </span>
        </div>
      </div>

      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {!loading && results.length === 0 && error === null && (
        <div className="card dashboard-card">
          <p className="muted" style={{ margin: 0 }}>
            No exercises match. Try clearing filters or add a custom exercise.
          </p>
        </div>
      )}

      {withEquipment.length > 0 && (
        <ul className="exercise-library-grid">{withEquipment.map(renderExerciseCard)}</ul>
      )}
      {withoutEquipment.length > 0 && (
        <>
          <h3 className="section-title exercises-section-title">
            Equipment not set <span className="muted">({withoutEquipment.length})</span>
          </h3>
          <ul className="exercise-library-grid">{withoutEquipment.map(renderExerciseCard)}</ul>
        </>
      )}

      {selectedId !== null && (
        <ExerciseDetailModal
          exerciseId={selectedId}
          currentUserId={currentUserId}
          canManage={canManage}
          onClose={() => setSelectedId(null)}
          onChanged={() => setVersion((v) => v + 1)}
          onEdit={(ex) => {
            setSelectedId(null);
            setForm({ editing: ex });
          }}
          onDeleted={() => {
            setSelectedId(null);
            setVersion((v) => v + 1);
          }}
        />
      )}
      {form !== null && canManage && (
        <ExerciseFormModal
          initial={form.editing}
          onClose={() => setForm(null)}
          onSaved={() => {
            setForm(null);
            setVersion((v) => v + 1);
          }}
        />
      )}
    </section>
  );
}

function ExerciseDetailModal({
  exerciseId,
  currentUserId,
  canManage,
  onClose,
  onChanged,
  onEdit,
  onDeleted,
}: {
  exerciseId: number;
  currentUserId: number;
  canManage: boolean;
  onClose: () => void;
  onChanged: () => void;
  onEdit: (ex: Exercise) => void;
  onDeleted: () => void;
}) {
  const [detail, setDetail] = useState<ExerciseDetail | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setDetail(await getExercise(exerciseId));
      setError(null);
    } catch (err) {
      setError(err);
    }
  }, [exerciseId]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  async function toggleFav() {
    if (!detail) return;
    setBusy(true);
    try {
      const res = await toggleExerciseFavorite(detail.id);
      setDetail({ ...detail, is_favorite: res.favorite });
      onChanged();
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function remove() {
    if (!detail) return;
    if (!window.confirm(`Delete custom exercise "${detail.name}"?`)) return;
    setBusy(true);
    try {
      await deleteExercise(detail.id);
      onDeleted();
    } catch (err) {
      setError(err);
      setBusy(false);
    }
  }

  const owned = detail?.is_custom && detail.created_by === currentUserId;
  const bestSet =
    detail?.history.best_weight != null
      ? `${formatNumber(detail.history.best_weight)} ${detail.history.best_weight_unit}${detail.history.best_weight_reps != null ? ` × ${detail.history.best_weight_reps}` : ""}`
      : "—";

  return (
    <div className="modal-backdrop" role="presentation" onClick={onClose}>
      <div
        className="card modal exercise-modal"
        role="dialog"
        aria-modal="true"
        aria-label={detail ? `Exercise ${detail.name}` : "Exercise details"}
        onClick={(e) => e.stopPropagation()}
      >
        {error !== null && <p className="error-text">{errorMessage(error)}</p>}
        {!detail && error === null && <p className="muted small">Loading exercise…</p>}
        {detail && (
          <>
            <div className="exercise-detail-head">
              <div>
                <h3>{detail.name}</h3>
                <div className="exercise-detail-tags" style={{ marginTop: 6 }}>
                  <span className="badge muscle">{capitalize(detail.muscle_group)}</span>
                  {detail.equipment && <span className="badge">{capitalize(detail.equipment)}</span>}
                  {detail.is_custom && <span className="badge">custom</span>}
                  {detail.secondary_muscles && (
                    <span className="muted small">Also: {detail.secondary_muscles}</span>
                  )}
                </div>
              </div>
              <div className="coach-link-actions">
                <button
                  type="button"
                  className={"btn small" + (detail.is_favorite ? " active" : "")}
                  aria-pressed={detail.is_favorite}
                  disabled={busy}
                  onClick={() => void toggleFav()}
                >
                  {detail.is_favorite ? "★ Favorited" : "☆ Favorite"}
                </button>
                <button type="button" className="btn icon" onClick={onClose} aria-label="Close exercise details">
                  ✕
                </button>
              </div>
            </div>

            {detail.media.length > 0 && (
              <div className="exercise-media-section">
                <div className="exercise-media-grid">
                  {detail.media.map((m) => (
                    <img
                      key={m.id}
                      src={m.url}
                      alt={`${detail.name} demonstration`}
                      loading="lazy"
                    />
                  ))}
                </div>
                {detail.media[0].source === "RepDB" ? (
                  <p className="muted small exercise-media-note">
                    {detail.media[0].license}. Exercise data by{" "}
                    <a href="https://repdb.co" target="_blank" rel="nofollow noopener">
                      RepDB (repdb.co)
                    </a>
                  </p>
                ) : (
                  detail.media.some((m) => m.demo_only) && (
                    <p className="muted small exercise-media-note">
                      Demo media from {detail.media[0].source} — {detail.media[0].license}.{" "}
                      {detail.media[0].attribution}
                    </p>
                  )
                )}
              </div>
            )}

            <div className="exercise-context-block">
              <h4 className="section-title">Description</h4>
              <p className="small exercise-multiline">
                {detail.description || "No description yet."}
              </p>
            </div>
            {detail.cues && (
              <div className="exercise-context-block">
                <h4 className="section-title">Cues</h4>
                {(() => {
                  const cueLines = detail.cues
                    .split(/\n+/)
                    .map((line) => line.trim())
                    .filter(Boolean);
                  return cueLines.length > 1 ? (
                    <ol className="exercise-cues-list small">
                      {cueLines.map((line, idx) => (
                        <li key={idx}>{line}</li>
                      ))}
                    </ol>
                  ) : (
                    <p className="small exercise-multiline">{detail.cues}</p>
                  );
                })()}
              </div>
            )}
            {detail.keywords.trim() && (
              <div className="exercise-context-block">
                <h4 className="section-title">Keywords</h4>
                <div className="exercise-detail-tags">
                  {detail.keywords
                    .split(",")
                    .map((k) => k.trim())
                    .filter(Boolean)
                    .map((k) => (
                      <span key={k} className="badge">
                        {k}
                      </span>
                    ))}
                </div>
              </div>
            )}

            <div className="exercise-context-block">
              <h4 className="section-title">Your history</h4>
              <div className="exercise-history-grid">
                <div className="exercise-history-stat">
                  <div className="muted small">Sessions logged</div>
                  <strong>{detail.history.total_sessions}</strong>
                </div>
                <div className="exercise-history-stat">
                  <div className="muted small">Last performed</div>
                  <strong>
                    {detail.history.last_performed
                      ? formatShortDate(detail.history.last_performed)
                      : "—"}
                  </strong>
                </div>
                <div className="exercise-history-stat">
                  <div className="muted small">Best set</div>
                  <strong>{bestSet}</strong>
                </div>
              </div>
              {detail.history.recent_sessions.length > 0 && (
                <>
                  <h4 className="section-title" style={{ marginTop: 10 }}>Recent sessions</h4>
                  <ul className="exercise-recent-list small">
                    {detail.history.recent_sessions.map((rs: ExerciseRecentSession) => (
                      <li key={rs.session_id}>
                        <span className="exercise-recent-title">{rs.title}</span>
                        <span className="muted">{formatShortDate(rs.session_date)}</span>
                      </li>
                    ))}
                  </ul>
                </>
              )}
            </div>

            {owned && canManage && (
              <div className="survey-actions">
                <button
                  type="button"
                  className="btn small primary"
                  disabled={busy}
                  onClick={() => onEdit(detail)}
                >
                  Edit
                </button>
                <button
                  type="button"
                  className="btn small danger-outline"
                  disabled={busy}
                  onClick={() => void remove()}
                >
                  Delete
                </button>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function ExerciseFormModal({
  initial,
  onClose,
  onSaved,
}: {
  initial?: Exercise;
  onClose: () => void;
  onSaved: (ex: Exercise) => void;
}) {
  const [name, setName] = useState(initial?.name ?? "");
  const [group, setGroup] = useState<MuscleGroup>(initial?.muscle_group ?? "chest");
  const [equipment, setEquipment] = useState(initial?.equipment ?? "");
  const [secondary, setSecondary] = useState(initial?.secondary_muscles ?? "");
  const [description, setDescription] = useState(initial?.description ?? "");
  const [cues, setCues] = useState(initial?.cues ?? "");
  const [keywords, setKeywords] = useState(initial?.keywords ?? "");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<unknown>(null);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (name.trim() === "") return;
    setSaving(true);
    setError(null);
    try {
      const body = {
        name: name.trim(),
        muscle_group: group,
        equipment: equipment.trim(),
        description: description.trim(),
        cues: cues.trim(),
        keywords: keywords.trim(),
        secondary_muscles: secondary.trim(),
      };
      const saved = initial
        ? await updateExercise(initial.id, body)
        : await createExercise(body);
      onSaved(saved);
    } catch (err) {
      setError(err);
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="modal-backdrop" role="presentation" onClick={onClose}>
      <div
        className="card modal exercise-modal"
        role="dialog"
        aria-modal="true"
        aria-label={initial ? "Edit custom exercise" : "Add custom exercise"}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <h3>{initial ? "Edit exercise" : "Add custom exercise"}</h3>
          <button type="button" className="btn icon" onClick={onClose} aria-label="Close exercise form">
            ✕
          </button>
        </div>
        <form className="assignment-form" onSubmit={(e) => void submit(e)}>
          <div className="exercise-form-grid">
            <label className="small">
              Name
              <input
                className="input"
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="Exercise name"
                aria-label="Exercise name"
              />
            </label>
            <label className="small">
              Primary muscle group
              <select
                className="input"
                value={group}
                onChange={(e) => setGroup(e.target.value as MuscleGroup)}
              >
                {MUSCLE_GROUPS.map((g) => (
                  <option key={g} value={g}>
                    {capitalize(g)}
                  </option>
                ))}
              </select>
            </label>
            <label className="small">
              Equipment
              <input
                className="input"
                list="equipment-options"
                value={equipment}
                onChange={(e) => setEquipment(e.target.value)}
                placeholder="e.g. barbell, dumbbell"
              />
              <datalist id="equipment-options">
                {EXERCISE_EQUIPMENT_OPTIONS.map((eq) => (
                  <option key={eq} value={eq} />
                ))}
              </datalist>
            </label>
            <label className="small">
              Secondary muscles (optional)
              <input
                className="input"
                value={secondary}
                onChange={(e) => setSecondary(e.target.value)}
                placeholder="e.g. glutes, core"
              />
            </label>
            <label className="small wide">
              Description
              <textarea
                className="input exercise-textarea"
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                placeholder="Short summary of the movement"
              />
            </label>
            <label className="small wide">
              Cues / instructions
              <textarea
                className="input exercise-textarea"
                value={cues}
                onChange={(e) => setCues(e.target.value)}
                placeholder="Setup and execution cues"
              />
            </label>
            <label className="small wide">
              Search keywords (comma-separated)
              <input
                className="input"
                value={keywords}
                onChange={(e) => setKeywords(e.target.value)}
                placeholder="e.g. kb swing, kettlebell, bell"
              />
            </label>
          </div>
          {error !== null && <p className="error-text">{errorMessage(error)}</p>}
          <div className="survey-actions">
            <button type="submit" className="btn primary" disabled={saving || name.trim() === ""}>
              {saving ? "Saving…" : initial ? "Save changes" : "Create exercise"}
            </button>
            <button type="button" className="btn" onClick={onClose}>
              Cancel
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Error box (with backend hint)
// ---------------------------------------------------------------------------

function ErrorBox({ error, onRetry }: { error: unknown; onRetry: () => void }) {
  return (
    <div className="error-box" role="alert">
      <p>{errorMessage(error)}</p>
      {isBackendDown(error) && <p className="hint">{BACKEND_HINT}</p>}
      <button type="button" className="btn" onClick={onRetry}>
        Retry
      </button>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Monthly calendar (Mon-Sun)
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Selected day: sessions on that day + Start Workout
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Timers: session stopwatch + rest countdown
// ---------------------------------------------------------------------------

/** Plays a short beep. Silently does nothing if the browser blocks audio. */
let sharedAudioCtx: AudioContext | null = null;
function getAudioCtx(): AudioContext | null {
  try {
    if (!sharedAudioCtx) {
      const Ctx =
        window.AudioContext ??
        (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
      if (!Ctx) return null;
      sharedAudioCtx = new Ctx();
    }
    return sharedAudioCtx;
  } catch {
    return null;
  }
}

/** Call from a user gesture (tap/key) so the browser allows alarm audio later. */
function unlockAudio() {
  const ctx = getAudioCtx();
  if (ctx && ctx.state === "suspended") {
    void ctx.resume().catch(() => {});
  }
}

function beep(muted = false) {
  let volume = 70;
  let vibrate = true;
  try {
    const rawVol = localStorage.getItem("gymnote:restVolume");
    if (rawVol !== null && rawVol.trim() !== "") {
      const v = Number(rawVol);
      if (Number.isFinite(v)) volume = Math.max(0, Math.min(100, v));
    }
    const rawVib = localStorage.getItem("gymnote:restVibrate");
    if (rawVib !== null) vibrate = rawVib !== "0";
  } catch {
    // use defaults
  }
  if (vibrate && "vibrate" in navigator) {
    try {
      navigator.vibrate([220, 100, 220, 100, 220]);
    } catch {
      // Ignore vibration errors
    }
  }
  if (muted || volume <= 0) return;
  const ctx = getAudioCtx();
  if (!ctx) return;
  const volScale = volume / 100;
  const play = () => {
    try {
      if (ctx.state === "suspended") {
        void ctx.resume().catch(() => {});
      }
      const now = ctx.currentTime + 0.02;
      const playTone = (freq: number, startOffset: number, dur: number, rawPeak = 0.5) => {
        const peak = Math.max(0.001, Math.min(1, rawPeak * volScale));
        const osc = ctx.createOscillator();
        const gain = ctx.createGain();
        osc.type = "triangle";
        osc.frequency.value = freq;
        gain.gain.setValueAtTime(0.001, now + startOffset);
        gain.gain.linearRampToValueAtTime(peak, now + startOffset + 0.01);
        gain.gain.setValueAtTime(peak, now + startOffset + dur * 0.7);
        gain.gain.linearRampToValueAtTime(0.001, now + startOffset + dur);
        osc.connect(gain);
        gain.connect(ctx.destination);
        osc.start(now + startOffset);
        osc.stop(now + startOffset + dur);
      };
      // 5 clear beeps over ~1.4s
      const times = [0, 0.28, 0.56, 0.84, 1.12];
      for (let i = 0; i < times.length; i++) {
        playTone(i % 2 === 0 ? 1200 : 1560, times[i], 0.12, i >= 3 ? 0.6 : 0.5);
      }
    } catch {
      // Audio blocked: ignore.
    }
  };
  if (ctx.state === "suspended") {
    void ctx
      .resume()
      .then(play)
      .catch(() => {});
  } else {
    play();
  }
}
const noop = () => {};
const asyncNoop = async () => {};

function ClientTodayView({
  date,
  onDateChange,
  currentUser,
  defaultUnit,
  warnMinutes,
  sessions,
  sessionsLoading,
  sessionsError,
  onRetrySessions,
  assignments,
  activeProgramName = null,
  scheduleByDay,
  templates,
  detailCache,
  detail,
  activeId,
  detailLoading,
  detailError,
  onRetryDetail,
  onSelectSession,
  onOpenWizard,
  onDeleteSession,
  onFinishWorkout,
  overtimeAsk = false,
  onDismissOvertime,
  onBlockUpdated,
  onBlocksReordered,
  onSetUpdated,
  onRefreshDetail,
  onSessionNotesSaved,
  onMoved,
  activeBlockId,
  onActiveBlockChange,
  canReviewFeedback = false,
}: {
  date: string;
  onDateChange: (date: string) => void;
  currentUser: User;
  defaultUnit: WeightUnit;
  warnMinutes: number;
  sessions: SessionSummary[];
  sessionsLoading: boolean;
  sessionsError: unknown | null;
  onRetrySessions: () => void;
  assignments: Assignment[];
  activeProgramName?: string | null;
  scheduleByDay: Map<number, TemplateScheduleEntry>;
  templates: WorkoutTemplate[];
  detailCache: Map<number, SessionDetail>;
  detail: SessionDetail | null;
  activeId: number | null;
  detailLoading: boolean;
  detailError: unknown | null;
  onRetryDetail: () => void;
  onSelectSession: (sessionId: number) => void;
  onOpenWizard: (template: WorkoutTemplate | null, assignmentId?: number | null) => void;
  onDeleteSession: (session: SessionSummary) => Promise<void>;
  onFinishWorkout: (detail: SessionDetail) => void;
  overtimeAsk?: boolean;
  onDismissOvertime?: () => void;
  onBlockUpdated: (block: Block) => void;
  onBlocksReordered?: (blocks: Block[]) => void;
  onSetUpdated: (set: WorkoutSet) => void;
  onRefreshDetail: () => Promise<void>;
  onSessionNotesSaved: (sessionId: number, notes: string | null) => void;
  onMoved: (updated: SessionSummary) => Promise<void>;
  activeBlockId?: number | null;
  onActiveBlockChange?: (blockId: number) => void;
  canReviewFeedback?: boolean;
}) {
  const today = todayIso();
  const isToday = date === today;
  const sessionsByDate = useMemo(() => {
    const map = new Map<string, SessionSummary[]>();
    for (const s of sessions ?? []) {
      const list = map.get(s.session_date) ?? [];
      list.push(s);
      map.set(s.session_date, list);
    }
    for (const list of map.values()) list.sort((a, b) => a.id - b.id);
    return map;
  }, [sessions]);
  const daySessions = sessionsByDate.get(date) ?? [];
  const plannedEntry = scheduleByDay.get(weekdayIndex(date)) ?? null;
  const plannedTemplate = plannedEntry
    ? templates.find((t) => t.id === plannedEntry.template_id) ?? null
    : null;
  const selectedDateAssignments = assignments.filter((a) => assignmentMatchesDate(a, date));

  const carouselTrackRef = useRef<HTMLDivElement | null>(null);
  const swipeRef = useRef<{ x: number; y: number; axis: "h" | "v" | null } | null>(null);
  const swipeBusyRef = useRef(false);
  const dateInputRef = useRef<HTMLInputElement>(null);

  function stepDay(delta: -1 | 1, animate = true) {
    const track = carouselTrackRef.current;
    if (!animate || !track || swipeBusyRef.current) {
      onDateChange(shiftIsoDate(date, delta));
      return;
    }
    swipeBusyRef.current = true;
    track.style.transition = "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)";
    track.style.transform = delta < 0 ? "translate3d(100%, 0, 0)" : "translate3d(-100%, 0, 0)";
    window.setTimeout(() => {
      track.style.transition = "none";
      track.style.transform = "translate3d(0%, 0, 0)";
      swipeBusyRef.current = false;
      onDateChange(shiftIsoDate(date, delta));
    }, 220);
  }

  function openDatePicker() {
    const el = dateInputRef.current as (HTMLInputElement & { showPicker?: () => void }) | null;
    if (!el) return;
    if (el.showPicker) el.showPicker();
    else el.click();
  }

  const prevDate = shiftIsoDate(date, -1);
  const nextDate = shiftIsoDate(date, 1);

  return (
    <>
      <div className="today-page-head">
        <div className="today-page-title-wrap">
          <h2 className="screen-title">{isToday ? "Today" : formatDayLong(date)}</h2>
          {activeProgramName && (
            <span className="muted small">Following {activeProgramName}</span>
          )}
        </div>
      </div>

      {selectedDateAssignments.length > 0 && (
        <div className="card assigned-today-card">
          <h3 className="section-title">Assigned for {formatDayCompact(date)}</h3>
          {selectedDateAssignments.map((a) => (
            <div key={a.id} className="assigned-today-row">
              <div>
                <strong>{a.template_name}</strong>
                {a.completed_at && <span className="badge"> ✓ Completed</span>}
                {a.notes && <p className="muted small">{a.notes}</p>}
              </div>
              {a.template && !a.completed_at && (
                <button
                  type="button"
                  className="btn small primary"
                  onClick={() => onOpenWizard(a.template, a.id)}
                >
                  Start assigned workout
                </button>
              )}
            </div>
          ))}
        </div>
      )}

      <div
        className="day-carousel-viewport"
        onTouchStart={(e) => {
          if (swipeBusyRef.current || e.touches.length !== 1) return;
          const tag = (e.target as HTMLElement).tagName;
          if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
          swipeRef.current = { x: e.touches[0].clientX, y: e.touches[0].clientY, axis: null };
        }}
        onTouchMove={(e) => {
          const s = swipeRef.current;
          const track = carouselTrackRef.current;
          if (!s || !track || e.touches.length !== 1) return;
          const dx = e.touches[0].clientX - s.x;
          const dy = e.touches[0].clientY - s.y;
          if (s.axis === null) {
            if (Math.abs(dx) < 10 && Math.abs(dy) < 10) return;
            s.axis = Math.abs(dx) > Math.abs(dy) * 1.2 ? "h" : "v";
          }
          if (s.axis === "h") {
            track.style.transition = "none";
            track.style.transform = `translate3d(${dx}px, 0, 0)`;
          }
        }}
        onTouchEnd={(e) => {
          const s = swipeRef.current;
          swipeRef.current = null;
          const track = carouselTrackRef.current;
          if (!s || s.axis !== "h" || e.changedTouches.length !== 1) return;
          const dx = e.changedTouches[0].clientX - s.x;
          if (dx < -55) {
            stepDay(1, true);
          } else if (dx > 55) {
            stepDay(-1, true);
          } else if (track) {
            track.style.transition = "transform 180ms cubic-bezier(0.22, 1, 0.36, 1)";
            track.style.transform = "translate3d(0%, 0, 0)";
          }
        }}
        onTouchCancel={() => {
          swipeRef.current = null;
          const track = carouselTrackRef.current;
          if (track) {
            track.style.transition = "transform 180ms cubic-bezier(0.22, 1, 0.36, 1)";
            track.style.transform = "translate3d(0%, 0, 0)";
          }
        }}
      >
        <div ref={carouselTrackRef} className="day-carousel-track">
          <div className="day-carousel-panel" aria-hidden="true">
            <DayPeekPanel
              date={prevDate}
              sessions={sessionsByDate.get(prevDate) ?? []}
              detailCache={detailCache}
              planned={scheduleByDay.get(weekdayIndex(prevDate)) ?? null}
              defaultUnit={defaultUnit}
              warnMinutes={warnMinutes}
            />
          </div>
          <section className="day-carousel-panel today-view">
            <div className="today-header">
              <div className="today-actions-left">
                {!isToday && date > today && (
                  <button
                    type="button"
                    className="pill today-jump-pill"
                    onClick={() => onDateChange(today)}
                    title="Jump back to today"
                  >
                    ← Today
                  </button>
                )}
              </div>
              <div className="day-nav">
                <button
                  type="button"
                  className="btn icon day-step-btn"
                  onClick={() => stepDay(-1)}
                  aria-label="Previous day"
                  title="Previous day"
                >
                  ‹
                </button>
                <button
                  type="button"
                  className="day-title day-title-btn"
                  onClick={openDatePicker}
                  title="Jump to date"
                >
                  {formatDayCompact(date)}
                </button>
                <input
                  ref={dateInputRef}
                  type="date"
                  className="day-date-input"
                  aria-label="Jump to date"
                  value={date}
                  onChange={(e) => {
                    if (e.target.value) onDateChange(e.target.value);
                  }}
                />
                <button
                  type="button"
                  className="btn icon day-step-btn"
                  onClick={() => stepDay(1)}
                  aria-label="Next day"
                  title="Next day"
                >
                  ›
                </button>
              </div>
              <div className="today-actions">
                {!isToday && date < today && (
                  <button
                    type="button"
                    className="pill today-jump-pill"
                    onClick={() => onDateChange(today)}
                    title="Jump back to today"
                  >
                    Today →
                  </button>
                )}
              </div>
            </div>

            {sessionsLoading && <p className="muted">Loading sessions…</p>}
            {sessionsError !== null && (
              <ErrorBox error={sessionsError} onRetry={onRetrySessions} />
            )}

            {daySessions.length > 1 && (
              <div className="session-day-picker">
                <label className="small">
                  <span className="muted small">Workout on this day</span>
                  <select
                    className="input"
                    value={activeId ?? daySessions[0].id}
                    onChange={(e) => onSelectSession(Number(e.target.value))}
                    aria-label="Choose a workout on this day"
                  >
                    {daySessions.map((s) => (
                      <option key={s.id} value={s.id}>
                        {s.title}
                      </option>
                    ))}
                  </select>
                </label>
                {(() => {
                  const active = daySessions.find((s) => s.id === activeId) ?? daySessions[0];
                  return <DeleteSessionButton session={active} onDelete={onDeleteSession} compact />;
                })()}
              </div>
            )}

            {!sessionsLoading && sessionsError === null && daySessions.length === 0 && activeId === null && (
              <div className="card empty-day">
                {plannedEntry ? (
                  <>
                    <p className="empty-day-title">
                      {isToday ? "Today's plan: " : "Planned: "}
                      <strong>{plannedEntry.template_name}</strong>
                    </p>
                    <p className="muted small">
                      {GOAL_LABELS[plannedEntry.goal] ?? plannedEntry.goal} · Scheduled for{" "}
                      {WEEKDAY_NAMES[plannedEntry.day_of_week]}
                    </p>
                    <button
                      type="button"
                      className="btn primary"
                      onClick={() => onOpenWizard(plannedTemplate)}
                    >
                      {date > today ? "Plan" : "Start"} {plannedEntry.template_name}
                    </button>
                  </>
                ) : (
                  <>
                    <p className="empty-day-title">
                      {isToday ? "No workout logged today yet." : "No workout on this day."}
                    </p>
                    <button
                      type="button"
                      className="btn primary"
                      onClick={() => onOpenWizard(null)}
                    >
                      {date > today ? "+ Plan Session" : "+ Start Session"}
                    </button>
                  </>
                )}
              </div>
            )}

            {detailLoading && activeId !== null && <p className="muted">Loading workout…</p>}
            {detailError !== null && (
              <ErrorBox error={detailError} onRetry={onRetryDetail} />
            )}
            {detail && detail.id === activeId && !detailLoading && detailError === null && (
              <SessionView
                detail={detail}
                defaultUnit={defaultUnit}
                warnMinutes={warnMinutes}
                overtimeAsk={overtimeAsk}
                onDismissOvertime={onDismissOvertime ?? (() => {})}
                onFinishWorkout={() => onFinishWorkout(detail)}
                onBlockUpdated={onBlockUpdated}
                onBlocksReordered={onBlocksReordered}
                onSetUpdated={onSetUpdated}
                onChanged={onRefreshDetail}
                onSessionNotesSaved={onSessionNotesSaved}
                onMoved={onMoved}
                onDelete={onDeleteSession}
                activeBlockId={activeBlockId}
                onActiveBlockChange={onActiveBlockChange}
              />
            )}
            {detail && detail.id === activeId && !detailLoading && detailError === null && (
              <SessionFeedbackPanel
                sessionId={detail.id}
                currentUser={currentUser}
                canReview={canReviewFeedback}
              />
            )}

            {!sessionsLoading && sessionsError === null && daySessions.length > 0 && (
              <div className="add-another-session">
                <button
                  type="button"
                  className="btn small"
                  onClick={() => onOpenWizard(plannedTemplate)}
                >
                  {date > today ? "+ Plan another session" : "+ Add another session"}
                </button>
              </div>
            )}
          </section>
          <div className="day-carousel-panel" aria-hidden="true">
            <DayPeekPanel
              date={nextDate}
              sessions={sessionsByDate.get(nextDate) ?? []}
              detailCache={detailCache}
              planned={scheduleByDay.get(weekdayIndex(nextDate)) ?? null}
              defaultUnit={defaultUnit}
              warnMinutes={warnMinutes}
            />
          </div>
        </div>
      </div>
    </>
  );
}

function DayPeekPanel({
  date,
  sessions,
  detailCache,
  planned,
  defaultUnit,
  warnMinutes,
}: {
  date: string;
  sessions: SessionSummary[];
  detailCache: Map<number, SessionDetail>;
  planned: TemplateScheduleEntry | null;
  defaultUnit: WeightUnit;
  warnMinutes: number;
}) {
  const today = todayIso();
  const isToday = date === today;
  const first = sessions[0] ?? null;
  const cached = first ? detailCache.get(first.id) ?? null : null;

  return (
    <div className="today-view day-peek">
      <div className="today-header">
        <div className="today-actions-left">
          {!isToday && date > today && (
            <span className="pill today-jump-pill">← Today</span>
          )}
        </div>
        <div className="day-nav">
          <span className="btn icon day-step-btn" aria-hidden="true">‹</span>
          <h2 className="day-title">{formatDayCompact(date)}</h2>
          <span className="btn icon day-step-btn" aria-hidden="true">›</span>
        </div>
        <div className="today-actions">
          {!isToday && date < today && (
            <span className="pill today-jump-pill">Today →</span>
          )}
        </div>
      </div>

      {first ? (
        cached ? (
            <SessionView
              detail={cached}
              defaultUnit={defaultUnit}
              warnMinutes={warnMinutes}
              overtimeAsk={false}
              onDismissOvertime={noop}
            onFinishWorkout={noop}
            onBlockUpdated={noop}
            onSetUpdated={noop}
            onChanged={asyncNoop}
            onSessionNotesSaved={noop}
            onMoved={asyncNoop}
            onDelete={asyncNoop}
          />
        ) : (
          <div className="session-view">
            <div className="session-header">
              <div>
                <h2>{first.title}</h2>
                <SessionMetaPills detail={{ ...first, blocks: [] }} />
              </div>
            </div>
          </div>
        )
      ) : (
        <div className="card empty-day">
          {planned ? (
            <>
              <p className="empty-day-title">
                {isToday ? "Today's plan: " : "Planned: "}
                <strong>{planned.template_name}</strong>
              </p>
              <p className="muted small">
                {GOAL_LABELS[planned.goal] ?? planned.goal} · Scheduled for{" "}
                {WEEKDAY_NAMES[planned.day_of_week]}
              </p>
              <span className="btn primary">Start {planned.template_name}</span>
            </>
          ) : (
            <>
              <p className="empty-day-title">
                {isToday ? "No workout logged today yet." : "No workout on this day."}
              </p>
              <span className="btn primary">+ Start Session</span>
            </>
          )}
        </div>
      )}
    </div>
  );
}

function TimersBar({
  timerKick,
  stopTimerKick,
  defaultRest,
  warnMinutes,
  sessionActive = false,
  onElapsedChange,
  onOverThreshold,
}: {
  timerKick: number;
  stopTimerKick: number;
  defaultRest: number;
  warnMinutes: number;
  sessionActive?: boolean;
  onElapsedChange: (seconds: number) => void;
  onOverThreshold: () => void;
}) {
  return (
    <div className="timers">
      <SessionTimer
        timerKick={timerKick}
        stopTimerKick={stopTimerKick}
        warnMinutes={warnMinutes}
        onElapsedChange={onElapsedChange}
        onOverThreshold={onOverThreshold}
      />
      <RestTimer defaultRest={defaultRest} active={sessionActive} />
    </div>
  );
}

function SessionTimer({
  timerKick,
  stopTimerKick,
  warnMinutes,
  onElapsedChange,
  onOverThreshold,
}: {
  timerKick: number;
  stopTimerKick: number;
  warnMinutes: number;
  onElapsedChange: (seconds: number) => void;
  onOverThreshold: () => void;
}) {
  const [elapsed, setElapsed] = useState(0); // seconds
  const [running, setRunning] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const thresholdMin = warnMinutes;
  const startedAt = useRef<number | null>(null);
  const accumulated = useRef(0);
  const thresholdNotified = useRef(false);

  useEffect(() => {
    onElapsedChange(elapsed);
  }, [elapsed, onElapsedChange]);

  useEffect(() => {
    if (!running) return;
    startedAt.current = Date.now();
    const id = window.setInterval(() => {
      const since = startedAt.current === null ? 0 : (Date.now() - startedAt.current) / 1000;
      setElapsed(accumulated.current + since);
    }, 500);
    return () => {
      window.clearInterval(id);
      if (startedAt.current !== null) {
        accumulated.current += (Date.now() - startedAt.current) / 1000;
        startedAt.current = null;
      }
    };
  }, [running]);

  function reset() {
    setRunning(false);
    accumulated.current = 0;
    startedAt.current = null;
    thresholdNotified.current = false;
    setElapsed(0);
  }

  // A session started from the wizard: reset and start counting immediately.
  useEffect(() => {
    if (timerKick === 0) return;
    accumulated.current = 0;
    startedAt.current = Date.now();
    thresholdNotified.current = false;
    setElapsed(0);
    setRunning(true);
  }, [timerKick]);

  // Finishing a workout stops the session timer.
  useEffect(() => {
    if (stopTimerKick === 0) return;
    setRunning(false);
  }, [stopTimerKick]);

  // Logging a set on today's unfinished session starts the session timer if idle.
  useEffect(() => {
    function onStartIfIdle() {
      setRunning((r) => (r ? r : true));
    }
    window.addEventListener("gymnote:start-session-timer", onStartIfIdle);
    return () => window.removeEventListener("gymnote:start-session-timer", onStartIfIdle);
  }, []);

  const overThreshold = thresholdMin > 0 && elapsed >= thresholdMin * 60;

  useEffect(() => {
    if (overThreshold && running && !thresholdNotified.current) {
      thresholdNotified.current = true;
      onOverThreshold();
    }
  }, [overThreshold, running, onOverThreshold]);

  return (
    <div className="timer-wrap">
      <button
        type="button"
        className={"timer-chip" + (running ? " running" : "") + (overThreshold ? " warn" : "")}
        onClick={() => setExpanded((v) => !v)}
        aria-expanded={expanded}
        aria-label={`Session timer ${formatClock(elapsed)}`}
        title="Session timer"
      >
        <span aria-hidden="true">⏱</span>
        <span className="timer-chip-clock">{formatClock(elapsed)}</span>
      </button>
      {expanded && (
        <div className="timer-popover card">
          <div className="timer-popover-title">Session · {formatClock(elapsed)}</div>
          <div className="timer-controls">
            <button
              type="button"
              className="btn small"
              onClick={() => {
                setRunning((r) => !r);
                setExpanded(false);
              }}
            >
              {running ? "Pause" : "Start"}
            </button>
            <button
              type="button"
              className="btn small"
              onClick={() => {
                reset();
                setExpanded(false);
              }}
            >
              Reset
            </button>
          </div>
          {overThreshold && (
            <span className="muted small">Long session ({thresholdMin}m+)</span>
          )}
        </div>
      )}
    </div>
  );
}

function RestTimer({ defaultRest, active = false }: { defaultRest: number; active?: boolean }) {
  const [duration, setDuration] = useState(defaultRest); // seconds
  const [remaining, setRemaining] = useState(defaultRest);
  // Follow a changed default rest (Settings) only while the rest timer is idle.
  const idleRef = useRef(true);
  useEffect(() => {
    if (idleRef.current) {
      setDuration(defaultRest);
      setRemaining(defaultRest);
    }
  }, [defaultRest]);
  const [running, setRunning] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [muted, setMuted] = useState(() => {
    try {
      return localStorage.getItem("gymnote:restMuted") === "1";
    } catch {
      return false;
    }
  });
  const mutedRef = useRef(muted);
  mutedRef.current = muted;
  const [notifPerm, setNotifPerm] = useState<NotificationPermission>(() =>
    "Notification" in window ? Notification.permission : "denied",
  );
  const notifSupported = "Notification" in window;

  useEffect(() => {
    const onGesture = () => unlockAudio();
    window.addEventListener("pointerdown", onGesture, { passive: true });
    window.addEventListener("keydown", onGesture);
    return () => {
      window.removeEventListener("pointerdown", onGesture);
      window.removeEventListener("keydown", onGesture);
    };
  }, []);

  async function requestAlerts() {
    if (!notifSupported) return;
    try {
      const perm = await Notification.requestPermission();
      setNotifPerm(perm);
      if (perm === "granted") {
        new Notification("GymNote alerts enabled", {
          body: "You'll get a notification when rest finishes, even if this tab is in the background.",
          tag: "gymnote-alerts",
        });
      }
    } catch {
      // ignore
    }
  }

  function notifyRestDone() {
    if (!notifSupported || Notification.permission !== "granted") return;
    try {
      new Notification("Rest complete — next set ready", {
        body: "Your rest timer finished. Time for the next set.",
        tag: "gymnote-rest-timer",
        // @ts-expect-error renotify is supported by Chromium/Android
        renotify: true,
      });
    } catch {
      // ignore
    }
  }
  const endAt = useRef<number | null>(null);
  const beeped = useRef(false);

  function toggleMuted() {
    setMuted((prev) => {
      const next = !prev;
      try {
        localStorage.setItem("gymnote:restMuted", next ? "1" : "0");
      } catch {
        // ignore
      }
      return next;
    });
  }

  useEffect(() => {
    if (!running) return;
    const id = window.setInterval(() => {
      if (endAt.current === null) return;
      const left = Math.max(0, (endAt.current - Date.now()) / 1000);
      setRemaining(left);
      if (left <= 0) {
        setRunning(false);
        if (!beeped.current) {
          beeped.current = true;
          beep(mutedRef.current);
          notifyRestDone();
          setExpanded(true);
        }
      }
    }, 200);
    return () => window.clearInterval(id);
  }, [running]);

  // If the tab was backgrounded/suspended, recompute immediately when visible again.
  useEffect(() => {
    function onVisible() {
      if (document.visibilityState !== "visible" || !running || endAt.current === null) return;
      const left = Math.max(0, (endAt.current - Date.now()) / 1000);
      setRemaining(left);
      if (left <= 0) {
        setRunning(false);
        if (!beeped.current) {
          beeped.current = true;
          beep(mutedRef.current);
          notifyRestDone();
          setExpanded(true);
        }
      }
    }
    document.addEventListener("visibilitychange", onVisible);
    return () => document.removeEventListener("visibilitychange", onVisible);
  }, [running]);

  const startWith = useCallback((seconds: number) => {
    idleRef.current = false;
    beeped.current = false;
    setDuration(seconds);
    setRemaining(seconds);
    endAt.current = Date.now() + seconds * 1000;
    setRunning(true);
    unlockAudio();
    if ("Notification" in window && Notification.permission === "default") {
      void Notification.requestPermission()
        .then((p) => setNotifPerm(p))
        .catch(() => {});
    }
  }, []);

  // Checking off a set fires this event so the rest timer can auto-start.
  useEffect(() => {
    const handler = () => startWith(duration);
    window.addEventListener("gymnote:set-completed", handler);
    return () => window.removeEventListener("gymnote:set-completed", handler);
  }, [duration, startWith]);

  // Voice commands for rest timer ("start rest", "rest 90", "pause rest", "reset rest").
  useEffect(() => {
    const handler = (ev: Event) => {
      const detail = (ev as CustomEvent<{ mode: "start" | "pause" | "reset"; seconds?: number }>).detail;
      if (!detail) return;
      if (detail.mode === "start") startWith(detail.seconds && detail.seconds > 0 ? detail.seconds : duration);
      else if (detail.mode === "pause") setRunning(false);
      else if (detail.mode === "reset") {
        setRunning(false);
        endAt.current = null;
        setRemaining(duration);
        idleRef.current = true;
      }
    };
    window.addEventListener("gymnote:rest-command", handler);
    return () => window.removeEventListener("gymnote:rest-command", handler);
  }, [duration, startWith]);

  function resume() {
    if (remaining <= 0) return;
    beeped.current = false;
    endAt.current = Date.now() + remaining * 1000;
    setRunning(true);
  }

  function pause() {
    setRunning(false);
  }

  function reset() {
    setRunning(false);
    endAt.current = null;
    setRemaining(duration);
    idleRef.current = true;
  }

  function adjust(delta: number) {
    setRemaining((r) => {
      const next = Math.max(0, Math.min(3600, Math.ceil(r) + delta));
      if (next > 0) beeped.current = false;
      if (running && endAt.current !== null) endAt.current += delta * 1000;
      return next;
    });
    setDuration((d) => Math.max(5, Math.min(3600, d + delta)));
  }

  const finished = remaining <= 0;

  useEffect(() => {
    const base = "GymNote";
    if (finished) document.title = "⏳ Rest done — next set · GymNote";
    else if (running) document.title = `⏳ ${formatClock(Math.ceil(remaining))} rest · GymNote`;
    else document.title = base;
    return () => {
      document.title = base;
    };
  }, [running, finished, remaining]);

  const remainingCeil = Math.max(0, Math.ceil(remaining));
  const progressPct = duration > 0 ? Math.max(0, Math.min(100, (remaining / duration) * 100)) : 0;
  const fabRef = useRef<HTMLButtonElement | null>(null);
  const panelRef = useRef<HTMLDivElement | null>(null);
  const [panelPos, setPanelPos] = useState<{
    left?: number;
    right?: number;
    bottom: number;
  } | null>(null);

  useEffect(() => {
    if (!expanded || !active) return;
    function place() {
      const el = fabRef.current;
      if (!el) return;
      const r = el.getBoundingClientRect();
      const spaceLeft = r.left;
      const spaceRight = window.innerWidth - r.right;
      const side = spaceLeft >= spaceRight ? "left" : "right";
      setPanelPos(
        side === "left"
          ? { right: window.innerWidth - r.left + 12, bottom: window.innerHeight - r.bottom }
          : { left: r.right + 12, bottom: window.innerHeight - r.bottom },
      );
    }
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [expanded, active]);

  useEffect(() => {
    if (!expanded) return;
    function onDown(e: PointerEvent) {
      const target = e.target as Node | null;
      if (!target) return;
      if (panelRef.current?.contains(target)) return;
      if (fabRef.current?.contains(target)) return;
      setExpanded(false);
    }
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") setExpanded(false);
    }
    document.addEventListener("pointerdown", onDown, true);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("keydown", onKey);
    };
  }, [expanded]);

  return (
    <>
      {active &&
        createPortal(
          <>
            {expanded && panelPos && (
              <div
                ref={panelRef}
                className="card rest-fab-panel"
                style={panelPos}
                role="group"
                aria-label="Rest timer controls"
              >
                <button
                  type="button"
                  className="rest-side-btn"
                  onClick={() => adjust(-15)}
                  disabled={remaining <= 0}
                  title="Subtract 15 seconds"
                  aria-label="Subtract 15 seconds"
                >
                  −15
                </button>
                <button
                  type="button"
                  className="rest-side-btn rest-side-main"
                  onClick={() => {
                    if (finished) {
                      reset();
                      void startWith(duration);
                    } else if (running) {
                      pause();
                    } else {
                      resume();
                      if (remaining >= duration) startWith(duration);
                    }
                  }}
                  title={
                    finished
                      ? "Restart rest timer"
                      : running
                        ? "Pause rest timer"
                        : "Start rest timer"
                  }
                  aria-label={
                    finished ? "Restart rest timer" : running ? "Pause rest timer" : "Start rest timer"
                  }
                >
                  {finished ? "↻" : running ? "❚❚" : "▶"}
                </button>
                <button
                  type="button"
                  className="rest-side-btn"
                  onClick={() => adjust(15)}
                  title="Add 15 seconds"
                  aria-label="Add 15 seconds"
                >
                  +15
                </button>
                <button
                  type="button"
                  className={"rest-side-btn" + (muted ? " off" : "")}
                  onClick={toggleMuted}
                  title={muted ? "Turn chime on" : "Turn chime off"}
                  aria-label={muted ? "Turn chime on" : "Turn chime off"}
                >
                  {muted ? "🔇" : "🔔"}
                </button>
                {notifSupported && notifPerm !== "granted" && (
                  <button
                    type="button"
                    className="rest-side-btn rest-side-text"
                    onClick={() => void requestAlerts()}
                    title="Notify when rest ends while in background"
                  >
                    Alerts
                  </button>
                )}
              </div>
            )}
            <div className="rest-fab-wrap">
              <button
                ref={fabRef}
                type="button"
                className={
                  "rest-fab" +
                  (running ? " running" : "") +
                  (finished ? " done" : "") +
                  (!running && !finished ? " idle" : "")
                }
                style={{
                  background: finished
                    ? "var(--success)"
                    : running
                      ? `conic-gradient(var(--accent) ${Math.max(0, Math.min(360, progressPct * 3.6))}deg, var(--border) 0deg)`
                      : "var(--border)",
                }}
                onClick={() => {
                  if (finished) {
                    reset();
                    setExpanded(false);
                  } else {
                    setExpanded((v) => !v);
                  }
                }}
                aria-expanded={expanded}
                aria-label={`Rest timer ${finished ? "complete" : formatClock(remainingCeil)}`}
                title="Rest timer — tap for controls"
              >
                <span className="rest-fab-inner">
                  <span className="rest-fab-time">{finished ? "Go!" : formatClock(remainingCeil)}</span>
                  <span className="rest-fab-label">
                    {finished
                      ? "Next set"
                      : running
                        ? "Rest"
                        : remaining < duration
                          ? "Paused"
                          : "Rest"}
                  </span>
                </span>
              </button>
            </div>
          </>,
          document.body,
        )}
    </>
  );
}

// ---------------------------------------------------------------------------
// Session view (main panel)
// ---------------------------------------------------------------------------

function SessionView({
  detail,
  defaultUnit,
  warnMinutes,
  overtimeAsk,
  onDismissOvertime,
  onFinishWorkout,
  onBlockUpdated,
  onBlocksReordered,
  onSetUpdated,
  onChanged,
  onSessionNotesSaved,
  onMoved,
  onDelete,
  activeBlockId,
  onActiveBlockChange,
  readOnly = false,
  reviewMode = false,
}: {
  detail: SessionDetail;
  defaultUnit: WeightUnit;
  warnMinutes: number;
  overtimeAsk: boolean;
  onDismissOvertime: () => void;
  onFinishWorkout: () => void;
  onBlockUpdated: (block: Block) => void;
  onBlocksReordered?: (blocks: Block[]) => void;
  onSetUpdated: (set: WorkoutSet) => void;
  onChanged: () => Promise<void>;
  onSessionNotesSaved: (sessionId: number, notes: string | null) => void;
  onMoved: (updated: SessionSummary) => Promise<void>;
  onDelete: (s: SessionSummary) => Promise<void>;
  activeBlockId?: number | null;
  onActiveBlockChange?: (blockId: number) => void;
  readOnly?: boolean;
  reviewMode?: boolean;
}) {
  const blocks = detail.blocks ?? [];
  const isFutureSession = detail.session_date > todayIso();
  const [itemComments, setItemComments] = useState<ItemComment[]>([]);
  const loadItemComments = useCallback(() => {
    getSessionItemComments(detail.id)
      .then((rows) => setItemComments(Array.isArray(rows) ? rows : []))
      .catch(() => {});
  }, [detail.id]);
  useEffect(() => {
    loadItemComments();
  }, [loadItemComments]);
  async function postSetComment(setId: number, body: string) {
    await addSessionItemComment(detail.id, { set_id: setId, body });
    loadItemComments();
  }
  async function postBlockComment(blockId: number, body: string) {
    await addSessionItemComment(detail.id, { block_id: blockId, body });
    loadItemComments();
  }
  const [surveyOpen, setSurveyOpen] = useState(false);
  const [headerActionsOpen, setHeaderActionsOpen] = useState(false);
  const sessionHeaderRef = useRef<HTMLDivElement | null>(null);
  const titleHoldTimerRef = useRef<number | null>(null);
  const titleHoldStartRef = useRef<{ x: number; y: number } | null>(null);
  const cancelTitleHold = () => {
    if (titleHoldTimerRef.current !== null) {
      window.clearTimeout(titleHoldTimerRef.current);
      titleHoldTimerRef.current = null;
    }
    titleHoldStartRef.current = null;
  };
  useEffect(() => {
    setHeaderActionsOpen(false);
    cancelTitleHold();
  }, [detail.id]);
  useEffect(() => {
    if (!headerActionsOpen) return;
    function onOutside(e: MouseEvent | TouchEvent) {
      const target = e.target as HTMLElement | null;
      if (target?.closest(".modal-backdrop")) return;
      if (sessionHeaderRef.current && !sessionHeaderRef.current.contains(target)) {
        setHeaderActionsOpen(false);
      }
    }
    document.addEventListener("mousedown", onOutside);
    document.addEventListener("touchstart", onOutside, { passive: true });
    return () => {
      document.removeEventListener("mousedown", onOutside);
      document.removeEventListener("touchstart", onOutside);
    };
  }, [headerActionsOpen]);
  const [checkinPrompt, setCheckinPrompt] = useState(false);
  const [dateEditWarn, setDateEditWarn] = useState<"past" | "future" | null>(null);
  const checkinDismissedRef = useRef<number | null>(null);
  const dateWarnAckRef = useRef<number | null>(null);

  useEffect(() => {
    setSurveyOpen(false);
    setCheckinPrompt(false);
    setDateEditWarn(null);
  }, [detail.id]);

  const hasCheckin =
    detail.readiness_sleep != null ||
    detail.readiness_energy != null ||
    detail.readiness_stress != null ||
    detail.readiness_mood != null ||
    Boolean(detail.goal);

  useEffect(() => {
    function onSetLogged() {
      const today = todayIso();
      if (detail.session_date < today || detail.finished_at) {
        if (dateWarnAckRef.current !== detail.id) setDateEditWarn("past");
        return;
      }
      if (detail.session_date > today) {
        if (dateWarnAckRef.current !== detail.id) setDateEditWarn("future");
        return;
      }
      window.dispatchEvent(new Event("gymnote:start-session-timer"));
      if (!hasCheckin && !surveyOpen && checkinDismissedRef.current !== detail.id) {
        setCheckinPrompt(true);
      }
    }
    window.addEventListener("gymnote:set-logged", onSetLogged);
    return () => window.removeEventListener("gymnote:set-logged", onSetLogged);
  }, [detail.id, detail.finished_at, detail.session_date, hasCheckin, surveyOpen]);

  const blockElsRef = useRef<(HTMLElement | null)[]>([]);
  const blockDragRef = useRef<{
    fromIdx: number;
    toIdx: number;
    startY: number;
    mids: number[];
  } | null>(null);

  async function moveBlockTo(fromIdx: number, toIdx: number) {
    if (fromIdx === toIdx || fromIdx < 0 || toIdx < 0 || fromIdx >= blocks.length || toIdx >= blocks.length) return;
    const reordered = [...blocks];
    const [moved] = reordered.splice(fromIdx, 1);
    reordered.splice(toIdx, 0, moved);
    // Optimistically update React state immediately so cards never snap back while saving
    onBlocksReordered?.(reordered);
    try {
      await Promise.all(
        reordered.map((b, i) => updateBlock(b.id, { sort_order: i + 1 })),
      );
    } catch (err) {
      if (isNetworkError(err)) {
        for (let i = 0; i < reordered.length; i++) {
          enqueueOfflineOp({ kind: "updateBlock", blockId: reordered[i].id, patch: { sort_order: i + 1 } });
        }
        window.dispatchEvent(new Event("gymnote:outbox-changed"));
      } else {
        await onChanged();
      }
    }
  }

  function startBlockDrag(idx: number, e: React.PointerEvent) {
    e.preventDefault();
    e.stopPropagation();
    const el = blockElsRef.current[idx];
    if (!el) return;

    const rects = blocks.map((_, i) => blockElsRef.current[i]?.getBoundingClientRect());
    const draggedRect = rects[idx];
    const shiftPx = draggedRect ? draggedRect.height + 16 : 120;
    let lastClientY = e.clientY;
    const startY = e.clientY;
    const startScrollY = window.scrollY;
    let rafId = 0;

    const bounds = rects.map((r) => ({
      top: r ? r.top + startScrollY : 0,
      bottom: r ? r.bottom + startScrollY : 0,
      mid: r ? (r.top + r.bottom) / 2 + startScrollY : 0,
    }));

    blockDragRef.current = { fromIdx: idx, toIdx: idx, startY, mids: bounds.map((b) => b.mid) };
    el.classList.add("dragging");

    const applyPositions = (clientY: number) => {
      const d = blockDragRef.current;
      if (!d) return;
      const scrollDelta = window.scrollY - startScrollY;
      const dy = clientY - d.startY + scrollDelta;
      el.style.transform = `translate3d(0, ${dy}px, 0) scale(1.02)`;

      // Trigger as soon as the leading edge of the dragged card touches the next card
      const dragTop = bounds[d.fromIdx].top + dy;
      const dragBottom = bounds[d.fromIdx].bottom + dy;
      let nextIdx = d.fromIdx;
      if (dy < 0) {
        for (let i = 0; i < d.fromIdx; i++) {
          if (dragTop < bounds[i].bottom - 12) {
            nextIdx = i;
            break;
          }
        }
      } else if (dy > 0) {
        for (let i = d.fromIdx + 1; i < bounds.length; i++) {
          if (dragBottom > bounds[i].top + 12) {
            nextIdx = i;
          }
        }
      }

      if (nextIdx !== d.toIdx) {
        d.toIdx = nextIdx;
        for (let i = 0; i < blocks.length; i++) {
          if (i === d.fromIdx) continue;
          const other = blockElsRef.current[i];
          if (!other) continue;
          other.style.transition = "transform 180ms cubic-bezier(0.22, 1, 0.36, 1)";
          if (d.fromIdx < nextIdx && i > d.fromIdx && i <= nextIdx) {
            other.style.transform = `translate3d(0, -${shiftPx}px, 0)`;
            other.classList.add("displaced");
          } else if (d.fromIdx > nextIdx && i >= nextIdx && i < d.fromIdx) {
            other.style.transform = `translate3d(0, ${shiftPx}px, 0)`;
            other.classList.add("displaced");
          } else {
            other.style.transform = "";
            other.classList.remove("displaced");
          }
        }
      }
    };

    const tickScroll = () => {
      if (!blockDragRef.current) return;
      const vh = window.innerHeight;
      const edge = 95;
      let vy = 0;
      if (lastClientY < edge) {
        vy = -Math.ceil(((edge - lastClientY) / edge) * 12);
      } else if (lastClientY > vh - edge) {
        vy = Math.ceil(((lastClientY - (vh - edge)) / edge) * 12);
      }
      if (vy !== 0) {
        window.scrollBy(0, vy);
        applyPositions(lastClientY);
      }
      rafId = window.requestAnimationFrame(tickScroll);
    };
    rafId = window.requestAnimationFrame(tickScroll);

    const onMove = (ev: PointerEvent) => {
      lastClientY = ev.clientY;
      applyPositions(ev.clientY);
    };

    const finish = () => {
      window.cancelAnimationFrame(rafId);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
      el.classList.remove("dragging");
      el.style.transform = "";
      for (let i = 0; i < blocks.length; i++) {
        const other = blockElsRef.current[i];
        if (!other) continue;
        other.style.transition = "";
        other.style.transform = "";
        other.classList.remove("displaced");
      }
      const d = blockDragRef.current;
      blockDragRef.current = null;
      if (d && d.fromIdx !== d.toIdx) {
        void moveBlockTo(d.fromIdx, d.toIdx);
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
  }

  const feelingLabels: Record<number, string> = {
    1: "Wrecked",
    2: "Tired",
    3: "Okay",
    4: "Good",
    5: "Great",
  };

  return (
    <div className="session-view">
      {!reviewMode && isFutureSession && (
        <div className="card future-session-banner" role="status">
          <span>
            <strong>Planned session</strong> — scheduled for {formatDayLong(detail.session_date)}. You can
            plan exercises and targets, but sets can't be marked done until you move it to today.
          </span>
          <div className="overtime-actions">
            <MoveSessionToTodayButton session={detail} onMoved={onMoved} />
          </div>
        </div>
      )}

      {!reviewMode && dateEditWarn && (
        <div className="card overtime-banner" role="alert">
          <span>
            {dateEditWarn === "past"
              ? "This session is already over. Still want to update it?"
              : "This session hasn't started yet (future date). Still want to update it?"}
          </span>
          <div className="overtime-actions">
            <button
              type="button"
              className="btn small primary"
              onClick={() => {
                dateWarnAckRef.current = detail.id;
                setDateEditWarn(null);
              }}
            >
              Yes, update
            </button>
          </div>
        </div>
      )}

      {!reviewMode && checkinPrompt && !surveyOpen && !hasCheckin && !detail.finished_at && (
        <div className="card checkin-gentle-banner" role="status">
          <span>
            <strong>Timer started</strong> — quick pre-session check-in?
          </span>
          <div className="overtime-actions">
            <button
              type="button"
              className="btn small primary"
              onClick={() => {
                setCheckinPrompt(false);
                setSurveyOpen(true);
              }}
            >
              Check-in
            </button>
            <button
              type="button"
              className="btn small"
              onClick={() => {
                checkinDismissedRef.current = detail.id;
                setCheckinPrompt(false);
              }}
            >
              Skip
            </button>
          </div>
        </div>
      )}

      {!reviewMode && overtimeAsk && !detail.finished_at && (
        <div className="card overtime-banner" role="alert">
          <div>
            <strong>{warnMinutes}m+ elapsed</strong> — are you done with this workout?
          </div>
          <div className="overtime-actions">
            <button type="button" className="btn small primary" onClick={onFinishWorkout}>
              Finish Workout
            </button>
            <button type="button" className="btn small" onClick={onDismissOvertime}>
              Keep Going
            </button>
          </div>
        </div>
      )}

      <div
        ref={sessionHeaderRef}
        className={"session-header" + (headerActionsOpen ? " editing" : "")}
      >
        <div
          className="session-title-trigger"
          title="Hold session title or tap chevron for options"
          onContextMenu={(e) => e.preventDefault()}
          onPointerDown={(e) => {
            if ((e.target as HTMLElement).closest("button")) return;
            cancelTitleHold();
            titleHoldStartRef.current = { x: e.clientX, y: e.clientY };
            titleHoldTimerRef.current = window.setTimeout(() => {
              titleHoldTimerRef.current = null;
              setHeaderActionsOpen((v) => !v);
              if ("vibrate" in navigator) navigator.vibrate(15);
            }, 450);
          }}
          onPointerMove={(e) => {
            const s = titleHoldStartRef.current;
            if (!s) return;
            if (Math.abs(e.clientX - s.x) > 10 || Math.abs(e.clientY - s.y) > 10) cancelTitleHold();
          }}
          onPointerUp={cancelTitleHold}
          onPointerCancel={cancelTitleHold}
        >
          <div className="session-title-row">
            <h2>{detail.title}</h2>
            {!reviewMode && (
              <button
                type="button"
                className={"session-chevron-btn" + (headerActionsOpen ? " open" : "")}
                onClick={() => setHeaderActionsOpen((v) => !v)}
                aria-expanded={headerActionsOpen}
                aria-label="Session options (or press and hold title)"
                title="Hold title or tap for Template, Reset, Archive"
              >
                <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
                  <path
                    d="M4 6l4 4 4-4"
                    stroke="currentColor"
                    strokeWidth="1.8"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                </svg>
              </button>
            )}
          </div>
          {detail.supervised && (
            <p className="muted">
              <span className="badge">Supervised</span>
            </p>
          )}
        </div>
        <div className="session-header-primary">
          {!reviewMode && (
            <button
              type="button"
              className="btn primary checkin-btn"
              onClick={() => setSurveyOpen((v) => !v)}
              aria-expanded={surveyOpen}
            >
              {surveyOpen ? "Close check-in" : hasCheckin ? "Edit check-in" : "Check-in"}
            </button>
          )}
        </div>
        <SessionMetaPills detail={detail} />
        {headerActionsOpen && !reviewMode && (
          <div className="session-header-actions" role="toolbar" aria-label="Session options">
            <SaveAsTemplate sessionId={detail.id} defaultName={detail.title} />
            <MoveSessionToTodayButton session={detail} onMoved={onMoved} />
            <ResetSessionButton session={detail} onReset={onChanged} />
            <DeleteSessionButton session={detail} onDelete={onDelete} />
          </div>
        )}
      </div>

      {surveyOpen && !readOnly && (
        <SessionSurveyEditor
          detail={detail}
          onUpdated={onChanged}
          onClose={() => setSurveyOpen(false)}
        />
      )}

      {blocks.length === 0 && (
        <div className="empty">
          <p>No exercises yet. Add your first one below.</p>
        </div>
      )}

      {(() => {
        // Compute A1/A2, B1/B2 labels for blocks with superset_group.
        const groupCounts = new Map<string, number>();
        const supersetLabels = new Map<number, string>();
        for (const b of blocks) {
          if (b.superset_group) {
            const n = (groupCounts.get(b.superset_group) ?? 0) + 1;
            groupCounts.set(b.superset_group, n);
            supersetLabels.set(b.id, `${b.superset_group}${n}`);
          }
        }
        const usedGroups = new Set(blocks.map((b) => b.superset_group).filter(Boolean) as string[]);
        const nextUnusedGroup =
          ["A", "B", "C", "D", "E", "F", "G", "H"].find((g) => !usedGroups.has(g)) ?? "A";

        return blocks.map((block, idx) => (
          <BlockCard
            key={block.id}
            block={block}
            supersetLabel={supersetLabels.get(block.id) ?? null}
            nextBlock={blocks[idx + 1] ?? null}
            nextUnusedGroup={nextUnusedGroup}
            cardDomRef={(el) => {
              blockElsRef.current[idx] = el;
            }}
            onDragStart={(e) => startBlockDrag(idx, e)}
            onInteract={() => onActiveBlockChange?.(block.id)}
            isActiveTarget={activeBlockId === block.id}
            onBlockUpdated={onBlockUpdated}
            onSetUpdated={onSetUpdated}
            onChanged={onChanged}
            readOnly={readOnly}
            futureLocked={isFutureSession}
            blockComments={itemComments.filter((c) => c.block_id === block.id)}
            onPostBlockComment={(body) => postBlockComment(block.id, body)}
            setComments={(setId) => itemComments.filter((c) => c.set_id === setId)}
            onPostSetComment={postSetComment}
          />
        ));
      })()}

      {!reviewMode && <ExercisePicker session={detail} defaultUnit={defaultUnit} onChanged={onChanged} />}

      <SessionNotesCard key={detail.id} detail={detail} readOnly={readOnly} onSaved={onSessionNotesSaved} />

      {!reviewMode && (
      <div className="finish-workout-bar">
        {detail.finished_at ? (
          (() => {
            const ach = computeSessionAchievements(detail);
            return (
              <div className={"card finished-summary" + (ach.isPartial ? " partial" : "")}>
                <div className="finished-summary-top">
                  <div className="finished-summary-info">
                    <span className={"badge " + (ach.isPartial ? "partial-badge" : "finished-badge")}>
                      {ach.isPartial ? "⏱ Wrapped Early" : "✓ Finished"}
                    </span>
                    {typeof detail.duration_seconds === "number" && detail.duration_seconds > 0 && (
                      <span className="small muted">{Math.round(detail.duration_seconds / 60)}m</span>
                    )}
                    {typeof detail.post_rpe === "number" && (
                      <span className="small muted">· RPE {detail.post_rpe}/10</span>
                    )}
                    {typeof detail.post_feeling === "number" && (
                      <span className="small muted">· {feelingLabels[detail.post_feeling] ?? `${detail.post_feeling}/5`}</span>
                    )}
                  </div>
                  <button type="button" className="btn small" onClick={onFinishWorkout}>
                    Edit checkout
                  </button>
                </div>
                <div className="finished-achievements">
                  <span className="finished-ach-pill">
                    {ach.totalVolume.toLocaleString()} {ach.unit} volume
                  </span>
                  <span className="finished-ach-pill">
                    {ach.completedSets}/{ach.totalSets} sets
                  </span>
                  {ach.prs.length > 0 && (
                    <span className="finished-ach-pill pr">
                      🏆 {ach.prs.length} PR{ach.prs.length > 1 ? "s" : ""}
                    </span>
                  )}
                </div>
                {ach.notices.length > 0 && (
                  <p className="finished-notices small">{ach.notices.join(" ")}</p>
                )}
                {ach.prs.length > 0 && (
                  <ul className="finished-pr-list">
                    {ach.prs.slice(0, 5).map((pr, idx) => (
                      <li key={idx}>
                        🏆 <strong>{pr.exercise}</strong>: {pr.weight} {pr.unit} × {pr.reps} ({pr.label})
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            );
          })()
        ) : (
          <button
            type="button"
            className="btn primary big finish-workout-btn"
            onClick={onFinishWorkout}
            disabled={isFutureSession}
            title={isFutureSession ? "Move this session to today before finishing" : undefined}
          >
            ✓ Finish Workout
          </button>
        )}
      </div>
      )}
    </div>
  );
}

function VoiceLogFab({
  blocks,
  activeBlockId,
  onSelectBlock,
  onSetUpdated,
  onChanged,
  futureLocked = false,
}: {
  blocks: Block[];
  activeBlockId: number | null;
  onSelectBlock: (blockId: number) => void;
  onSetUpdated: (set: WorkoutSet) => void;
  onChanged: () => Promise<void>;
  futureLocked?: boolean;
}) {
  const [listening, setListening] = useState(false);
  const [transcribing, setTranscribing] = useState(false);
  const [toast, setToast] = useState<{ text: string; tone: "ok" | "err" } | null>(null);
  const mediaRecRef = useRef<MediaRecorder | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const audioCtxRef = useRef<AudioContext | null>(null);
  const vadTimerRef = useRef<number | null>(null);
  const chunksRef = useRef<BlobPart[]>([]);
  const maxTimerRef = useRef<number | null>(null);
  const toastTimerRef = useRef<number | null>(null);

  const defaultTarget =
    (activeBlockId != null ? blocks.find((b) => b.id === activeBlockId) : null) ??
    blocks.find((b) => (b.sets ?? []).some((s) => !s.completed)) ??
    blocks[blocks.length - 1] ??
    null;

  const targetIdRef = useRef<number | null>(defaultTarget?.id ?? null);
  targetIdRef.current = defaultTarget?.id ?? null;

  function showToast(text: string, tone: "ok" | "err" = "ok") {
    setToast({ text, tone });
    if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
    toastTimerRef.current = window.setTimeout(() => setToast(null), 4200);
  }

  function stopTracks() {
    if (maxTimerRef.current !== null) {
      window.clearTimeout(maxTimerRef.current);
      maxTimerRef.current = null;
    }
    if (vadTimerRef.current !== null) {
      window.clearInterval(vadTimerRef.current);
      vadTimerRef.current = null;
    }
    if (audioCtxRef.current) {
      void audioCtxRef.current.close().catch(() => {});
      audioCtxRef.current = null;
    }
    streamRef.current?.getTracks().forEach((t) => t.stop());
    streamRef.current = null;
  }

  useEffect(() => {
    return () => {
      if (mediaRecRef.current && mediaRecRef.current.state !== "inactive") {
        mediaRecRef.current.stop();
      }
      stopTracks();
      if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
    };
  }, []);

  async function applyTranscript(transcript: string) {
    const parsed = parseVoiceCommand(transcript, blocks, targetIdRef.current);
    if (!parsed) {
      showToast(`Heard "${transcript}" — try "135 for 8", "same", "rest 90", or "note …"`, "err");
      return;
    }

    const { block, action } = parsed;
    const sets = block.sets ?? [];
    const targetByNum =
      "setNumber" in action && action.setNumber !== undefined
        ? sets.find((s) => s.set_number === action.setNumber)
        : undefined;

    if (action.kind === "encourage") {
      const msg = ENCOURAGEMENT_REPLIES[Math.floor(Math.random() * ENCOURAGEMENT_REPLIES.length)];
      showToast(`💪 ${msg}`);
      return;
    }

    if (action.kind === "rest") {
      window.dispatchEvent(
        new CustomEvent("gymnote:rest-command", {
          detail: { mode: action.mode, seconds: action.seconds },
        }),
      );
      if (action.mode === "start") {
        showToast(`⏳ Rest timer started${action.seconds ? ` (${action.seconds}s)` : ""}`);
      } else if (action.mode === "pause") {
        showToast("⏸ Rest timer paused");
      } else {
        showToast("↺ Rest timer reset");
      }
      return;
    }

    if (action.kind === "switch") {
      let nextBlock = block;
      if (action.direction && blocks.length > 1) {
        const curIdx = blocks.findIndex((b) => b.id === block.id);
        const step = action.direction === "prev" ? -1 : 1;
        nextBlock = blocks[(curIdx + step + blocks.length) % blocks.length];
      }
      onSelectBlock(nextBlock.id);
      showToast(`↳ Switched to ${nextBlock.exercise_name}`);
      return;
    }

    if (action.kind === "exercise_note") {
      await updateBlock(block.id, { notes: action.text });
      await onChanged();
      showToast(`✓ ${block.exercise_name} note: "${action.text}"`);
      return;
    }

    if (action.kind === "note") {
      const target =
        targetByNum ??
        [...sets].reverse().find((s) => s.completed) ??
        sets[sets.length - 1];
      if (!target) {
        showToast(`${block.exercise_name}: no sets yet for a note.`, "err");
        return;
      }
      await updateSet(target.id, { notes: action.text });
      await onChanged();
      showToast(`✓ ${block.exercise_name} Set ${target.set_number} note: "${action.text}"`);
      return;
    }

    if (action.kind === "delete") {
      const target = targetByNum ?? sets[sets.length - 1];
      if (!target) {
        showToast(`${block.exercise_name}: no sets to remove.`, "err");
        return;
      }
      await deleteSet(target.id);
      await onChanged();
      showToast(`✕ Removed ${block.exercise_name} Set ${target.set_number}`);
      return;
    }

    if (action.kind === "set_type") {
      const target = targetByNum ?? sets.find((s) => !s.completed) ?? sets[sets.length - 1];
      if (!target) {
        showToast(`${block.exercise_name}: no sets yet.`, "err");
        return;
      }
      const updated = await updateSet(target.id, { set_type: action.setType });
      onSetUpdated(updated);
      showToast(`✓ ${block.exercise_name} Set ${updated.set_number} → ${SET_TYPE_META[action.setType].label}`);
      return;
    }

    if (action.kind === "add_sets") {
      const refSet = sets[sets.length - 1];
      const w = action.weight ?? refSet?.weight ?? undefined;
      const r = action.reps ?? refSet?.reps ?? undefined;
      for (let i = 0; i < action.count; i++) {
        await createSet(block.id, {
          weight: w,
          reps: r,
          ...(action.setType ? { set_type: action.setType } : {}),
        });
      }
      await onChanged();
      showToast(`✓ Added ${action.count} sets to ${block.exercise_name}`);
      return;
    }

    if (futureLocked && (action.kind === "multi_log" || action.kind === "log" || action.kind === "same")) {
      showToast("Move this session to today before marking sets done.", "err");
      return;
    }

    if (action.kind === "multi_log") {
      const incomplete = sets.filter((s) => !s.completed);
      for (let i = 0; i < action.repsList.length; i++) {
        const reps = action.repsList[i];
        const existing = incomplete[i];
        if (existing) {
          await updateSet(existing.id, {
            ...(action.weight !== undefined ? { weight: action.weight } : {}),
            reps,
            ...(action.setType ? { set_type: action.setType } : {}),
            completed: true,
          });
        } else {
          await createSet(block.id, {
            weight: action.weight,
            reps,
            ...(action.setType ? { set_type: action.setType } : {}),
            completed: true,
          });
        }
      }
      await onChanged();
      window.dispatchEvent(new Event("gymnote:set-completed"));
      showToast(`✓ ${block.exercise_name}: ${action.weight ?? ""} × ${action.repsList.join(", ")}`);
      return;
    }

    // Find next incomplete set (or target set by number)
    const nextIncomplete = targetByNum ?? sets.find((s) => !s.completed);
    const prevSet =
      nextIncomplete
        ? sets[Math.max(0, sets.indexOf(nextIncomplete) - 1)]
        : sets[sets.length - 1];

    if (action.kind === "delta") {
      const baseSet = targetByNum ?? nextIncomplete ?? prevSet;
      const baseWeight = baseSet?.weight ?? prevSet?.weight ?? 0;
      const newWeight = Math.max(0, Math.round((baseWeight + action.delta) * 10) / 10);
      if (nextIncomplete) {
        const updated = await updateSet(nextIncomplete.id, { weight: newWeight });
        onSetUpdated(updated);
        showToast(`✓ ${block.exercise_name} Set ${updated.set_number}: ${newWeight}`);
      } else {
        await createSet(block.id, { weight: newWeight, reps: prevSet?.reps ?? undefined });
        await onChanged();
        showToast(`✓ ${block.exercise_name} new set: ${newWeight}`);
      }
      return;
    }

    let weight = action.kind === "log" ? action.weight : undefined;
    let reps = action.kind === "log" ? action.reps : undefined;
    const setType = action.kind === "log" ? action.setType : undefined;

    if (action.kind === "same") {
      weight = prevSet?.weight ?? undefined;
      reps = prevSet?.reps ?? undefined;
      if (weight === undefined && reps === undefined) {
        showToast(`${block.exercise_name}: no previous set to repeat.`, "err");
        return;
      }
    } else if (action.kind === "log" && weight === undefined) {
      weight = nextIncomplete?.weight ?? prevSet?.weight ?? undefined;
    }

    if (nextIncomplete) {
      const updated = await updateSet(nextIncomplete.id, {
        ...(weight !== undefined ? { weight } : {}),
        ...(reps !== undefined ? { reps } : {}),
        ...(setType ? { set_type: setType } : {}),
        completed: true,
      });
      onSetUpdated(updated);
      window.dispatchEvent(new Event("gymnote:set-completed"));
      const summary = [
        updated.weight !== null ? `${updated.weight}` : null,
        updated.reps !== null ? `× ${updated.reps}` : null,
      ]
        .filter(Boolean)
        .join(" ");
      showToast(`✓ ${block.exercise_name} Set ${updated.set_number}${summary ? `: ${summary}` : ""}`);
    } else {
      const created = await createSet(block.id, {
        weight,
        reps,
        ...(setType ? { set_type: setType } : {}),
      });
      const updated = await updateSet(created.id, { completed: true });
      await onChanged();
      window.dispatchEvent(new Event("gymnote:set-completed"));
      const summary = [
        updated.weight !== null ? `${updated.weight}` : null,
        updated.reps !== null ? `× ${updated.reps}` : null,
      ]
        .filter(Boolean)
        .join(" ");
      showToast(`✓ ${block.exercise_name} Set ${updated.set_number}${summary ? `: ${summary}` : ""}`);
    }
  }

  async function toggleVoice() {
    if (transcribing) return;

    if (listening) {
      if (mediaRecRef.current && mediaRecRef.current.state !== "inactive") {
        mediaRecRef.current.stop();
      }
      setListening(false);
      return;
    }

    if (blocks.length === 0) {
      showToast("Add an exercise first before using voice logging.", "err");
      return;
    }

    if (!navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") {
      showToast("Microphone recording isn't supported in this browser.", "err");
      return;
    }

    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      streamRef.current = stream;
      chunksRef.current = [];

      const mimeType = ["audio/mp4", "audio/webm;codecs=opus", "audio/webm"].find((m) =>
        MediaRecorder.isTypeSupported(m),
      );
      const recorder = mimeType ? new MediaRecorder(stream, { mimeType }) : new MediaRecorder(stream);

      recorder.ondataavailable = (ev) => {
        if (ev.data.size > 0) chunksRef.current.push(ev.data);
      };

      recorder.onstop = () => {
        stopTracks();
        const blob = new Blob(chunksRef.current, { type: recorder.mimeType || "audio/webm" });
        chunksRef.current = [];
        if (blob.size < 400) {
          showToast("Recording too short — tap mic, speak, then tap again.", "err");
          return;
        }
        setTranscribing(true);
        void transcribeAudio(blob)
          .then(({ text }) => {
            const clean = text.trim();
            if (!clean) {
              showToast("Didn't hear anything — try again.", "err");
              return;
            }
            return applyTranscript(clean);
          })
          .catch((err) => {
            showToast(errorMessage(err), "err");
          })
          .finally(() => {
            setTranscribing(false);
          });
      };

      mediaRecRef.current = recorder;
      recorder.start();
      setListening(true);

      // Auto-stop ~1.1s after the user finishes speaking (silence detection)
      try {
        const Ctx =
          window.AudioContext ??
          (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
        if (Ctx) {
          const ctx = new Ctx();
          audioCtxRef.current = ctx;
          const src = ctx.createMediaStreamSource(stream);
          const analyser = ctx.createAnalyser();
          analyser.fftSize = 512;
          src.connect(analyser);
          const data = new Uint8Array(analyser.fftSize);
          let heardSpeech = false;
          let silenceMs = 0;
          vadTimerRef.current = window.setInterval(() => {
            analyser.getByteTimeDomainData(data);
            let sum = 0;
            for (let i = 0; i < data.length; i++) {
              const v = (data[i] - 128) / 128;
              sum += v * v;
            }
            const rms = Math.sqrt(sum / data.length);
            if (rms > 0.025) {
              heardSpeech = true;
              silenceMs = 0;
            } else if (heardSpeech) {
              silenceMs += 80;
              if (silenceMs >= 1050) {
                if (mediaRecRef.current && mediaRecRef.current.state !== "inactive") {
                  mediaRecRef.current.stop();
                }
                setListening(false);
              }
            }
          }, 80);
        }
      } catch {
        // Fallback: manual tap or 10s cap still works
      }

      // Safety cap at 10s
      maxTimerRef.current = window.setTimeout(() => {
        if (mediaRecRef.current && mediaRecRef.current.state !== "inactive") {
          mediaRecRef.current.stop();
        }
        setListening(false);
      }, 10_000);
    } catch {
      stopTracks();
      setListening(false);
      showToast("Mic permission blocked (check Safari/browser settings).", "err");
    }
  }

  return (
    <div className="voice-fab-wrap">
      {toast && (
        <div className={"voice-toast " + toast.tone} role="status">
          {toast.text}
        </div>
      )}
      {transcribing && (
        <div className="voice-toast listening" role="status">
          Transcribing with Whisper…
        </div>
      )}
      {listening && (
        <div className="voice-toast listening" role="status">
          <div>Listening… auto-stops when you finish</div>
          {blocks.length > 1 && (
            <div className="voice-target-pills">
              {blocks.map((b) => (
                <button
                  key={b.id}
                  type="button"
                  className={"pill voice-target-pill" + (defaultTarget?.id === b.id ? " active" : "")}
                  onClick={() => {
                    targetIdRef.current = b.id;
                    onSelectBlock(b.id);
                  }}
                >
                  {b.exercise_name}
                </button>
              ))}
            </div>
          )}
        </div>
      )}
      <button
        type="button"
        className={"voice-fab" + (listening ? " listening" : "")}
        onClick={() => void toggleVoice()}
        disabled={transcribing}
        aria-label={listening ? "Stop recording" : "Voice log set"}
        title='Tap to record (e.g. "135 for 8"), tap again to stop'
      >
        {transcribing ? "…" : listening ? "⏹" : "🎤"}
      </button>
    </div>
  );
}

const POST_FEELINGS: { score: number; label: string }[] = [
  { score: 1, label: "1 · Wrecked" },
  { score: 2, label: "2 · Tired" },
  { score: 3, label: "3 · Okay" },
  { score: 4, label: "4 · Good" },
  { score: 5, label: "5 · Great" },
];

const WORKOUT_QUOTES = [
  "Consistency beats intensity when intensity isn't consistent.",
  "You don't have to be extreme, just consistent.",
  "Every rep is a vote for the person you're becoming.",
  "Discipline is choosing what you want most over what you want now.",
  "Stronger than yesterday, one set at a time.",
  "The hardest part is showing up. You did the work.",
  "Small daily improvements over time lead to massive results.",
  "Respect the rest—muscles grow while you recover.",
];

function getRecoveryTip(
  rpe: number | null,
  feeling: number | null,
  mins: number,
  completedSets: number,
  totalSets: number,
): string {
  const pct = totalSets > 0 ? completedSets / totalSets : 1;
  if (completedSets === 0 || (totalSets >= 4 && pct < 0.6)) {
    return "Partial session — plenty left in the tank. Note any fatigue or time crunch, and pick up the remaining work next session.";
  }
  if (mins > 0 && mins < 20) {
    return "Short session (< 20 min) — great for staying consistent or getting a quick pump. Light recovery needed; stay hydrated.";
  }
  if ((rpe !== null && rpe >= 8) || (feeling !== null && feeling <= 2)) {
    return "High-effort session — prioritize 8h+ sleep, 30–40g protein + carbs, extra water, and light mobility tomorrow.";
  }
  if (mins >= 60) {
    return "Long session — replenish electrolytes and carbs, stretch tight muscle groups, and take a solid rest tonight.";
  }
  if (rpe !== null && rpe <= 5) {
    return "Controlled session — great technique and active recovery. Stay hydrated and keep momentum for next session.";
  }
  return "Solid training stimulus — hydrate well, hit your protein target, and aim for quality sleep tonight.";
}

function computeSessionAchievements(session: SessionDetail, overrideMinutes?: number) {
  const unit: WeightUnit = session.weight_unit === "kg" ? "kg" : "lb";
  let totalVolume = 0;
  let completedSets = 0;
  let totalSets = 0;
  const prs: { exercise: string; label: string; weight: number; reps: number; unit: WeightUnit }[] = [];

  for (const block of session.blocks ?? []) {
    const bUnit: WeightUnit = block.weight_unit === "kg" ? "kg" : "lb";
    for (const s of block.sets ?? []) {
      totalSets += 1;
      if (s.completed) {
        completedSets += 1;
        if (s.weight !== null && s.reps !== null && s.weight > 0 && s.reps > 0) {
          const wInSessionUnit = convertWeightClient(s.weight, bUnit, unit);
          totalVolume += wInSessionUnit * s.reps;
        }
        const prLabel = computeSetPr(s, block.pr_best, bUnit);
        if (prLabel && s.weight !== null && s.reps !== null) {
          prs.push({
            exercise: block.exercise_name,
            label: prLabel,
            weight: s.weight,
            reps: s.reps,
            unit: bUnit,
          });
        }
      }
    }
  }

  const undoneSets = Math.max(0, totalSets - completedSets);
  const mins =
    overrideMinutes !== undefined
      ? overrideMinutes
      : typeof session.duration_seconds === "number" && session.duration_seconds > 0
        ? Math.round(session.duration_seconds / 60)
        : 0;
  const mostlyUndone = totalSets > 0 && (completedSets === 0 || (undoneSets >= 3 && completedSets / totalSets < 0.7));
  const shortSession = mins > 0 && mins < 20;
  const notices: string[] = [];
  if (totalSets === 0) {
    notices.push("No sets logged in this session.");
  } else if (completedSets === 0) {
    notices.push(`All ${totalSets} sets were left undone.`);
  } else if (mostlyUndone) {
    notices.push(`${undoneSets} of ${totalSets} sets left unfinished.`);
  }
  if (shortSession) {
    notices.push(`Short duration (${mins} min — under 20 min).`);
  }

  return {
    totalVolume: Math.round(totalVolume),
    unit,
    completedSets,
    totalSets,
    undoneSets,
    exerciseCount: (session.blocks ?? []).length,
    prs,
    isPartial: mostlyUndone || shortSession || totalSets === 0,
    notices,
  };
}

function PostWorkoutModal({
  session,
  initialElapsedSec,
  onClose,
  onSaved,
}: {
  session: SessionDetail;
  initialElapsedSec: number;
  onClose: () => void;
  onSaved: () => Promise<void>;
}) {
  const defaultMinutes =
    typeof session.duration_seconds === "number" && session.duration_seconds > 0
      ? Math.round(session.duration_seconds / 60)
      : Math.max(0, Math.round(initialElapsedSec / 60));
  const [minutes, setMinutes] = useState(defaultMinutes > 0 ? String(defaultMinutes) : "");
  const [rpe, setRpe] = useState<number | null>(session.post_rpe ?? null);
  const [feeling, setFeeling] = useState<number | null>(session.post_feeling ?? null);
  const [notes, setNotes] = useState(session.notes ?? "");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [finishedSummary, setFinishedSummary] = useState<{
    minutes: number;
    rpe: number | null;
    feeling: number | null;
    totalVolume: number;
    unit: WeightUnit;
    completedSets: number;
    totalSets: number;
    undoneSets: number;
    exerciseCount: number;
    prs: { exercise: string; label: string; weight: number; reps: number; unit: WeightUnit }[];
    isPartial: boolean;
    notices: string[];
    tip: string;
    quote: string;
  } | null>(null);

  function buildSummary(mins: number) {
    const ach = computeSessionAchievements(session, mins);
    return {
      minutes: mins,
      rpe,
      feeling,
      ...ach,
      tip: getRecoveryTip(rpe, feeling, mins, ach.completedSets, ach.totalSets),
      quote: WORKOUT_QUOTES[Math.abs(session.id) % WORKOUT_QUOTES.length],
    };
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    const mins = minutes.trim() === "" ? 0 : Number(minutes);
    if (Number.isNaN(mins) || mins < 0) {
      setError("Duration must be 0 or more minutes.");
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await updateSession(session.id, {
        post_rpe: rpe ?? 0,
        post_feeling: feeling ?? 0,
        duration_seconds: Math.round(mins * 60),
        finished_at: session.finished_at ?? new Date().toISOString(),
        notes: notes.trim(),
      });
      setFinishedSummary(buildSummary(Math.round(mins)));
      void onSaved();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="modal-backdrop" role="presentation" onClick={onClose}>
      <div
        className="card modal post-workout-modal"
        role="dialog"
        aria-modal="true"
        aria-label={finishedSummary ? "Workout complete" : "Post-workout check-out"}
        onClick={(e) => e.stopPropagation()}
      >
        {finishedSummary ? (
          <div className="workout-celebration">
            <div className="modal-head">
              <h3>{finishedSummary.isPartial ? "⏱ Session Wrapped Up" : "🎉 Workout Complete!"}</h3>
              <button type="button" className="btn icon" onClick={onClose} aria-label="Close">
                ✕
              </button>
            </div>
            <p className="muted small celebration-subtitle">
              <strong>{session.title}</strong>
              {finishedSummary.minutes > 0 && ` · ${finishedSummary.minutes} min`}
              {finishedSummary.rpe !== null && ` · RPE ${finishedSummary.rpe}/10`}
            </p>

            {finishedSummary.notices.length > 0 && (
              <div className="celebration-callout">
                <div className="celebration-section-title">Heads up</div>
                <p className="small">{finishedSummary.notices.join(" ")}</p>
              </div>
            )}

            <div className="celebration-stats">
              <div className="celebration-stat">
                <span className="celebration-stat-val">
                  {finishedSummary.totalVolume.toLocaleString()} {finishedSummary.unit}
                </span>
                <span className="celebration-stat-lbl">Total Volume</span>
              </div>
              <div className="celebration-stat">
                <span className="celebration-stat-val">
                  {finishedSummary.completedSets}/{finishedSummary.totalSets}
                </span>
                <span className="celebration-stat-lbl">Sets Done</span>
              </div>
              <div className="celebration-stat">
                <span className="celebration-stat-val">
                  {finishedSummary.prs.length > 0 ? `🏆 ${finishedSummary.prs.length}` : finishedSummary.exerciseCount}
                </span>
                <span className="celebration-stat-lbl">
                  {finishedSummary.prs.length > 0 ? "PRs Hit" : "Exercises"}
                </span>
              </div>
            </div>

            {finishedSummary.prs.length > 0 && (
              <div className="celebration-prs">
                <div className="celebration-section-title">🏆 Achievements</div>
                <ul className="celebration-pr-list">
                  {finishedSummary.prs.slice(0, 5).map((pr, idx) => (
                    <li key={idx}>
                      <strong>{pr.exercise}</strong>: {pr.weight} {pr.unit} × {pr.reps}{" "}
                      <span className="celebration-pr-tag">{pr.label}</span>
                    </li>
                  ))}
                </ul>
              </div>
            )}

            <div className="celebration-tip">
              <div className="celebration-section-title">💧 Recovery &amp; Rest</div>
              <p className="small">{finishedSummary.tip}</p>
            </div>

            <blockquote className="celebration-quote">“{finishedSummary.quote}”</blockquote>

            <div className="survey-actions">
              <button type="button" className="btn primary" onClick={onClose}>
                Done
              </button>
            </div>
          </div>
        ) : (
          <>
            <div className="modal-head">
              <h3>Finish Workout</h3>
              <button type="button" className="btn icon" onClick={onClose} aria-label="Close">
                ✕
              </button>
            </div>
            <form onSubmit={(e) => void handleSubmit(e)} className="post-survey-form">
          <div className="post-survey-field">
            <label className="survey-label" htmlFor="post-duration">
              Duration (minutes)
            </label>
            <input
              id="post-duration"
              className="input"
              type="number"
              min="0"
              placeholder="e.g. 45"
              value={minutes}
              onChange={(e) => setMinutes(e.target.value)}
            />
          </div>

          <div className="post-survey-field">
            <span className="survey-label">Session RPE (1 = Easy, 10 = Max Effort)</span>
            <div className="rpe-grid" role="group" aria-label="Session RPE">
              {[1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map((n) => (
                <button
                  key={n}
                  type="button"
                  className={"pill score" + (rpe === n ? " active" : "")}
                  onClick={() => setRpe(rpe === n ? null : n)}
                  aria-pressed={rpe === n}
                >
                  {n}
                </button>
              ))}
            </div>
          </div>

          <div className="post-survey-field">
            <span className="survey-label">How do you feel after?</span>
            <div className="feeling-grid" role="group" aria-label="Post-workout feeling">
              {POST_FEELINGS.map((f) => (
                <button
                  key={f.score}
                  type="button"
                  className={"pill" + (feeling === f.score ? " active" : "")}
                  onClick={() => setFeeling(feeling === f.score ? null : f.score)}
                  aria-pressed={feeling === f.score}
                >
                  {f.label}
                </button>
              ))}
            </div>
          </div>

          <div className="post-survey-field">
            <label className="survey-label" htmlFor="post-notes">
              Workout notes / soreness (optional)
            </label>
            <textarea
              id="post-notes"
              className="input"
              rows={2}
              placeholder="Any PRs, fatigue, aches, or notes for your trainer…"
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
            />
          </div>

          {error !== null && <p className="error-text">{error}</p>}

          <div className="survey-actions">
            <button type="submit" className="btn primary" disabled={saving}>
              {saving ? "Saving…" : "Save & Finish"}
            </button>
            <button type="button" className="btn" onClick={onClose} disabled={saving}>
              Cancel
            </button>
          </div>
        </form>
          </>
        )}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Overall session notes (bottom of the session)
// ---------------------------------------------------------------------------

function SessionNotesCard({
  detail,
  readOnly = false,
  onSaved,
}: {
  detail: SessionDetail;
  readOnly?: boolean;
  onSaved: (sessionId: number, notes: string | null) => void;
}) {
  const [notes, setNotes] = useState(detail.notes ?? "");
  const [status, setStatus] = useState<"idle" | "saving" | "saved">("idle");
  const [error, setError] = useState<string | null>(null);

  // Follow reloads of the same session (e.g. after refresh) unless the user is typing.
  useEffect(() => {
    setNotes(detail.notes ?? "");
  }, [detail.id, detail.notes]);

  async function save() {
    const trimmed = notes.trim();
    if (trimmed === (detail.notes ?? "").trim()) return;
    setStatus("saving");
    setError(null);
    try {
      const updated = await updateSession(detail.id, { notes: trimmed }); // "" clears
      onSaved(detail.id, updated.notes ?? null);
      setNotes(updated.notes ?? "");
      setStatus("saved");
    } catch (err) {
      if (isNetworkError(err)) {
        enqueueOfflineOp({ kind: "updateSession", sessionId: detail.id, patch: { notes: trimmed } });
        window.dispatchEvent(new Event("gymnote:outbox-changed"));
        onSaved(detail.id, trimmed || null);
        setStatus("saved");
      } else {
        setStatus("idle");
        setError(errorMessage(err));
      }
    }
  }

  return (
    <section className="card session-notes-card">
      <div className="session-notes-header">
        <h3 className="section-title">Session Notes</h3>
        <span className="muted small save-status" aria-live="polite">
          {status === "saving" ? "Saving…" : status === "saved" ? "Saved" : ""}
        </span>
      </div>
      {readOnly ? (
        <p className="muted small">{detail.notes || "No session notes."}</p>
      ) : (
        <>
          <textarea
            className="input session-notes-input"
            rows={4}
            placeholder="Overall session notes — energy, sleep, soreness, takeaways..."
            value={notes}
            onChange={(e) => {
              setNotes(e.target.value);
              if (status === "saved") setStatus("idle");
            }}
            onBlur={() => void save()}
            aria-label="Session notes"
          />
          {error && <p className="error-text">{error} (not saved)</p>}
        </>
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------
// One exercise block with its sets
// ---------------------------------------------------------------------------

function BlockCard({
  block,
  supersetLabel,
  nextBlock,
  nextUnusedGroup,
  cardDomRef,
  onDragStart,
  onInteract,
  isActiveTarget,
  onBlockUpdated,
  onSetUpdated,
  onChanged,
  readOnly = false,
  futureLocked = false,
  blockComments = [],
  onPostBlockComment,
  setComments,
  onPostSetComment,
}: {
  block: Block;
  supersetLabel?: string | null;
  nextBlock?: Block | null;
  nextUnusedGroup?: string;
  cardDomRef?: (el: HTMLElement | null) => void;
  onDragStart?: (e: React.PointerEvent) => void;
  onInteract?: () => void;
  isActiveTarget?: boolean;
  onBlockUpdated: (block: Block) => void;
  onSetUpdated: (set: WorkoutSet) => void;
  onChanged: () => Promise<void>;
  readOnly?: boolean;
  futureLocked?: boolean;
  blockComments?: ItemComment[];
  onPostBlockComment?: (body: string) => Promise<void>;
  setComments?: (setId: number) => ItemComment[];
  onPostSetComment?: (setId: number, body: string) => Promise<void>;
}) {
  const [adding, setAdding] = useState(false);
  const [switching, setSwitching] = useState(false);
  const [plateOpen, setPlateOpen] = useState(false);
  const [supersetBusy, setSupersetBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [swapOpen, setSwapOpen] = useState(false);
  const [swapQuery, setSwapQuery] = useState("");
  const [swapGroup, setSwapGroup] = useState<string>("all");
  const [swapResults, setSwapResults] = useState<Exercise[]>([]);
  const [swapLoading, setSwapLoading] = useState(false);
  const [swapBusy, setSwapBusy] = useState(false);
  const [undoSwap, setUndoSwap] = useState<{
    fromName: string;
    exercise_id: number | null;
    exercise_name: string;
    muscle_group: string | null;
    block_type: string;
  } | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [exerciseNoteOpen, setExerciseNoteOpen] = useState(false);
  const [editMode, setEditMode] = useState(false);
  const cardRef = useRef<HTMLElement | null>(null);
  const holdTimerRef = useRef<number | null>(null);
  const holdStartRef = useRef<{ x: number; y: number } | null>(null);

  function cancelHold() {
    if (holdTimerRef.current !== null) {
      window.clearTimeout(holdTimerRef.current);
      holdTimerRef.current = null;
    }
    holdStartRef.current = null;
  }

  useEffect(() => {
    return () => cancelHold();
  }, []);

  // Clicking or touching outside the card while in edit mode saves and exits edit mode.
  useEffect(() => {
    if (!editMode) return;
    function onOutside(e: MouseEvent | TouchEvent) {
      if (cardRef.current && !cardRef.current.contains(e.target as Node)) {
        void saveExerciseNote();
        setExerciseNoteOpen(false);
        setSwapOpen(false);
        setConfirmRemove(false);
        setEditMode(false);
      }
    }
    document.addEventListener("mousedown", onOutside);
    document.addEventListener("touchstart", onOutside, { passive: true });
    return () => {
      document.removeEventListener("mousedown", onOutside);
      document.removeEventListener("touchstart", onOutside);
    };
  });
  const sets = block.sets ?? [];
  const unit: WeightUnit = block.weight_unit === "kg" ? "kg" : "lb";

  useEffect(() => {
    if (!swapOpen) return;
    let cancelled = false;
    setSwapLoading(true);
    const timer = window.setTimeout(() => {
      listExercises({
        q: swapQuery.trim() || undefined,
        muscle_group: swapGroup === "all" ? undefined : (swapGroup as MuscleGroup),
      })
        .then((list) => {
          if (!cancelled) setSwapResults(Array.isArray(list) ? list : []);
        })
        .catch(() => {
          if (!cancelled) setSwapResults([]);
        })
        .finally(() => {
          if (!cancelled) setSwapLoading(false);
        });
    }, 120);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [swapOpen, swapQuery, swapGroup]);

  async function handleSwapExercise(ex: Exercise) {
    if (swapBusy) return;
    const prev = {
      fromName: block.exercise_name,
      exercise_id: block.exercise_id,
      exercise_name: block.exercise_name,
      muscle_group: block.muscle_group,
      block_type: block.block_type,
    };
    setSwapBusy(true);
    setError(null);
    try {
      const updated = await updateBlock(block.id, {
        exercise_id: ex.id,
        exercise_name: ex.name,
        muscle_group: ex.muscle_group,
        block_type: ex.muscle_group === "conditioning" ? "conditioning" : "strength",
      });
      onBlockUpdated(updated);
      setUndoSwap(prev);
      setSwapOpen(false);
      setSwapQuery("");
    } catch (err) {
      setError(err);
    } finally {
      setSwapBusy(false);
    }
  }

  async function handleUndoSwap() {
    if (!undoSwap || swapBusy) return;
    setSwapBusy(true);
    setError(null);
    try {
      const updated = await updateBlock(block.id, {
        exercise_id: undoSwap.exercise_id ?? undefined,
        exercise_name: undoSwap.exercise_name,
        muscle_group: undoSwap.muscle_group ?? "",
        block_type: undoSwap.block_type,
      });
      onBlockUpdated(updated);
      setUndoSwap(null);
    } catch (err) {
      setError(err);
    } finally {
      setSwapBusy(false);
    }
  }

  async function handleRemoveBlock() {
    if (removing) return;
    setRemoving(true);
    setError(null);
    try {
      await deleteBlock(block.id);
      await onChanged();
    } catch (err) {
      setError(err);
      setRemoving(false);
    }
  }

  // Overall exercise note (saved on blur). Re-syncs when the block reloads,
  // e.g. after a set note changes and the backend updates block.notes.
  const [exerciseNote, setExerciseNote] = useState(block.notes ?? "");
  useEffect(() => {
    setExerciseNote(block.notes ?? "");
  }, [block.notes]);

  async function saveExerciseNote() {
    const trimmed = exerciseNote.trim();
    if (trimmed === (block.notes ?? "").trim()) return;
    setError(null);
    try {
      onBlockUpdated(await updateBlock(block.id, { notes: trimmed }));
    } catch (err) {
      if (isNetworkError(err)) {
        enqueueOfflineOp({ kind: "updateBlock", blockId: block.id, patch: { notes: trimmed } });
        window.dispatchEvent(new Event("gymnote:outbox-changed"));
        onBlockUpdated({ ...block, notes: trimmed || null });
      } else {
        setError(err);
      }
    }
  }

  async function toggleUnit(next: WeightUnit) {
    if (next === unit || switching) return;
    setSwitching(true);
    setError(null);
    try {
      // Convert existing set weights so the numbers match the new unit.
      onBlockUpdated(await updateBlock(block.id, { weight_unit: next, convert_weights: true }));
    } catch (err) {
      setError(err);
    } finally {
      setSwitching(false);
    }
  }

  const setElsRef = useRef<(HTMLTableRowElement | null)[]>([]);
  const setDragRef = useRef<{
    fromIdx: number;
    toIdx: number;
    startY: number;
    mids: number[];
  } | null>(null);

  async function moveSetTo(fromIdx: number, toIdx: number) {
    if (fromIdx === toIdx || fromIdx < 0 || toIdx < 0 || fromIdx >= sets.length || toIdx >= sets.length) return;
    const reordered = [...sets];
    const [moved] = reordered.splice(fromIdx, 1);
    reordered.splice(toIdx, 0, moved);
    const optimisticSets = reordered.map((s, i) => ({ ...s, set_number: i + 1 }));
    onBlockUpdated({ ...block, sets: optimisticSets });
    try {
      await Promise.all(
        reordered.map((s, i) => updateSet(s.id, { set_number: i + 1 })),
      );
    } catch (err) {
      if (isNetworkError(err)) {
        for (let i = 0; i < reordered.length; i++) {
          enqueueOfflineOp({ kind: "updateSet", setId: reordered[i].id, patch: { set_number: i + 1 } });
        }
        window.dispatchEvent(new Event("gymnote:outbox-changed"));
      } else {
        await onChanged();
      }
    }
  }

  function startSetDrag(idx: number, e: React.PointerEvent) {
    e.preventDefault();
    e.stopPropagation();
    const el = setElsRef.current[idx];
    if (!el) return;
    const rects = sets.map((_, i) => setElsRef.current[i]?.getBoundingClientRect());
    const rowH = rects[idx]?.height ?? 44;
    const mids = rects.map((r) => (r ? (r.top + r.bottom) / 2 : 0));

    let lastClientY = e.clientY;
    const startScrollY = window.scrollY;
    let rafId = 0;

    setDragRef.current = { fromIdx: idx, toIdx: idx, startY: e.clientY, mids };
    el.classList.add("dragging");

    const applyPositions = (clientY: number) => {
      const d = setDragRef.current;
      if (!d) return;
      const scrollDelta = window.scrollY - startScrollY;
      const dy = clientY - d.startY + scrollDelta;
      el.style.transform = `translate3d(0, ${dy}px, 0)`;

      const docY = clientY + scrollDelta;
      let nextIdx = d.fromIdx;
      for (let i = 0; i < d.mids.length; i++) {
        if (i < d.fromIdx && docY < d.mids[i]) {
          nextIdx = i;
          break;
        }
        if (i > d.fromIdx && docY > d.mids[i]) {
          nextIdx = i;
        }
      }
      if (nextIdx !== d.toIdx) {
        d.toIdx = nextIdx;
        for (let i = 0; i < sets.length; i++) {
          if (i === d.fromIdx) continue;
          const other = setElsRef.current[i];
          if (!other) continue;
          other.style.transition = "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)";
          if (d.fromIdx < nextIdx && i > d.fromIdx && i <= nextIdx) {
            other.style.transform = `translate3d(0, -${rowH}px, 0)`;
          } else if (d.fromIdx > nextIdx && i >= nextIdx && i < d.fromIdx) {
            other.style.transform = `translate3d(0, ${rowH}px, 0)`;
          } else {
            other.style.transform = "";
          }
        }
      }
    };

    const tickScroll = () => {
      if (!setDragRef.current) return;
      const vh = window.innerHeight;
      const edge = 95;
      let vy = 0;
      if (lastClientY < edge) vy = -Math.ceil(((edge - lastClientY) / edge) * 12);
      else if (lastClientY > vh - edge) vy = Math.ceil(((lastClientY - (vh - edge)) / edge) * 12);
      if (vy !== 0) {
        window.scrollBy(0, vy);
        applyPositions(lastClientY);
      }
      rafId = window.requestAnimationFrame(tickScroll);
    };
    rafId = window.requestAnimationFrame(tickScroll);

    const onMove = (ev: PointerEvent) => {
      lastClientY = ev.clientY;
      applyPositions(ev.clientY);
    };

    const finish = () => {
      window.cancelAnimationFrame(rafId);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
      el.classList.remove("dragging");
      el.style.transform = "";
      for (let i = 0; i < sets.length; i++) {
        const other = setElsRef.current[i];
        if (!other) continue;
        other.style.transition = "";
        other.style.transform = "";
      }
      const d = setDragRef.current;
      setDragRef.current = null;
      if (d && d.fromIdx !== d.toIdx) {
        void moveSetTo(d.fromIdx, d.toIdx);
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
  }

  async function handleDeleteSet(setId: number) {
    const remaining = sets.filter((s) => s.id !== setId).map((s, i) => ({ ...s, set_number: i + 1 }));
    onBlockUpdated({ ...block, sets: remaining });
    try {
      await deleteSet(setId);
    } catch (err) {
      if (isNetworkError(err)) {
        enqueueOfflineOp({ kind: "deleteSet", setId });
        window.dispatchEvent(new Event("gymnote:outbox-changed"));
      } else {
        await onChanged();
      }
    }
  }

  async function handleAddSet() {
    setAdding(true);
    setError(null);
    const last = sets[sets.length - 1];
    const body = {
      weight: last?.weight ?? undefined,
      reps: last?.reps ?? undefined,
    };
    try {
      await createSet(block.id, body);
      window.dispatchEvent(new Event("gymnote:set-logged"));
      await onChanged();
    } catch (err) {
      if (isNetworkError(err)) {
        const tempSetId = -Date.now();
        enqueueOfflineOp({ kind: "createSet", tempSetId, blockId: block.id, body });
        window.dispatchEvent(new Event("gymnote:outbox-changed"));
        window.dispatchEvent(new Event("gymnote:set-logged"));
        const nextNum = sets.length > 0 ? Math.max(...sets.map((s) => s.set_number)) + 1 : 1;
        onBlockUpdated({
          ...block,
          sets: [
            ...sets,
            {
              id: tempSetId,
              set_number: nextNum,
              weight: body.weight ?? null,
              reps: body.reps ?? null,
              completed: false,
              notes: null,
              set_type: "working",
            },
          ],
        });
      } else {
        setError(err);
      }
    } finally {
      setAdding(false);
    }
  }

  async function handleToggleSuperset() {
    setSupersetBusy(true);
    setError(null);
    try {
      if (block.superset_group) {
        const updated = await updateBlock(block.id, { superset_group: "" });
        onBlockUpdated(updated);
      } else if (nextBlock) {
        const group = nextBlock.superset_group ?? nextUnusedGroup ?? "A";
        const [u1, u2] = await Promise.all([
          updateBlock(block.id, { superset_group: group }),
          nextBlock.superset_group === group ? Promise.resolve(nextBlock) : updateBlock(nextBlock.id, { superset_group: group }),
        ]);
        onBlockUpdated(u1);
        if (u2.id !== block.id) onBlockUpdated(u2);
      }
      setEditMode(false);
    } catch (err) {
      setError(err);
    } finally {
      setSupersetBusy(false);
    }
  }

  async function handleAddWarmups(workingWeight: number, barWeight: number) {
    const step = unit === "kg" ? 2.5 : 5;
    const roundToPlate = (w: number) => Math.max(barWeight, Math.round(w / step) * step);
    const ramp = [
      { w: barWeight, reps: 10 },
      { w: roundToPlate(workingWeight * 0.5), reps: 5 },
      { w: roundToPlate(workingWeight * 0.7), reps: 3 },
      { w: roundToPlate(workingWeight * 0.85), reps: 1 },
    ];
    const uniqueRamp = ramp.filter((r, i, arr) => i === 0 || r.w > arr[i - 1].w || r.reps !== arr[i - 1].reps);
    setAdding(true);
    setError(null);
    try {
      const shift = uniqueRamp.length;
      for (let i = sets.length - 1; i >= 0; i--) {
        await updateSet(sets[i].id, { set_number: sets[i].set_number + shift });
      }
      for (let i = 0; i < uniqueRamp.length; i++) {
        await createSet(block.id, {
          set_number: i + 1,
          weight: uniqueRamp[i].w,
          reps: uniqueRamp[i].reps,
          set_type: "warmup",
        });
      }
      setPlateOpen(false);
      await onChanged();
    } catch (err) {
      setError(err);
    } finally {
      setAdding(false);
    }
  }

  return (
    <section
      ref={(el) => {
        cardRef.current = el;
        cardDomRef?.(el);
      }}
      className={
        "card block" +
        (readOnly ? " read-only" : "") +
        (editMode ? " editing" : isActiveTarget ? " voice-target" : "") +
        (block.superset_group ? " superset-card" : "")
      }
      onFocusCapture={() => {
        window.requestAnimationFrame(() => onInteract?.());
      }}
      onClickCapture={() => {
        window.setTimeout(() => onInteract?.(), 0);
      }}
      onContextMenu={(e) => {
        const tag = (e.target as HTMLElement).tagName;
        if (tag !== "INPUT" && tag !== "TEXTAREA") e.preventDefault();
      }}
      onTouchStart={(e) => {
        if (e.touches.length !== 1) return;
        const tag = (e.target as HTMLElement).tagName;
        if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || tag === "BUTTON" || tag === "A") return;
        cancelHold();
        if (readOnly) return;
        holdStartRef.current = { x: e.touches[0].clientX, y: e.touches[0].clientY };
        holdTimerRef.current = window.setTimeout(() => {
          holdTimerRef.current = null;
          setEditMode((v) => !v);
          if ("vibrate" in navigator) navigator.vibrate(15);
        }, 450);
      }}
      onTouchMove={(e) => {
        const s = holdStartRef.current;
        if (!s || e.touches.length !== 1) return;
        if (Math.abs(e.touches[0].clientX - s.x) > 10 || Math.abs(e.touches[0].clientY - s.y) > 10) {
          cancelHold();
        }
      }}
      onTouchEnd={cancelHold}
      onTouchCancel={cancelHold}
    >
      <div
        className="block-header"
        onPointerDown={(e) => {
          if (!editMode) return;
          const tag = (e.target as HTMLElement).tagName;
          if (tag === "BUTTON" && !(e.target as HTMLElement).classList.contains("drag-handle")) return;
          onDragStart?.(e);
        }}
      >
        <h3>
          {supersetLabel && <span className="superset-badge" title="Superset group">{supersetLabel}</span>}
          {block.exercise_name}
        </h3>
        <div className="block-header-right">
          <span className="block-tags">
            {block.muscle_group && <span className="badge muscle">{capitalize(block.muscle_group)}</span>}
            <span className={"badge " + block.block_type}>{block.block_type}</span>
          </span>
          <div className="block-actions">
            {editMode ? (
              <>
                <button
                  type="button"
                  className="btn small drag-handle"
                  onPointerDown={onDragStart}
                  aria-label="Drag to reorder exercise"
                  title="Drag up or down to reorder"
                >
                  ⠿
                </button>
                {(block.superset_group || nextBlock) && (
                  <button
                    type="button"
                    className="btn small"
                    disabled={supersetBusy}
                    onClick={() => void handleToggleSuperset()}
                    title={block.superset_group ? "Unlink from superset" : "Link with next exercise as superset"}
                  >
                    {block.superset_group ? "Unlink" : "Superset"}
                  </button>
                )}
                <button
                  type="button"
                  className="btn small"
                  onClick={() => {
                    setSwapOpen((v) => !v);
                    setConfirmRemove(false);
                  }}
                >
                  {swapOpen ? "Cancel" : "Swap"}
                </button>
                <button
                  type="button"
                  className="btn small danger-outline"
                  onClick={() => {
                    setConfirmRemove((v) => !v);
                    setSwapOpen(false);
                  }}
                >
                  Remove
                </button>
              </>
            ) : (
              <>
                {block.block_type === "strength" && isBarbellExercise(block.exercise_name) && (
                  <button
                    type="button"
                    className={"btn small" + (plateOpen ? " active-pill" : "")}
                    onClick={() => setPlateOpen((v) => !v)}
                    aria-expanded={plateOpen}
                    title="Plate calculator & warmup sets"
                  >
                    🏋️ Plates
                  </button>
                )}
                <button
                  type="button"
                  className={"btn small" + (exerciseNote.trim().length > 0 ? " has-note-btn" : "")}
                  onClick={() => setExerciseNoteOpen((v) => !v)}
                  aria-expanded={exerciseNoteOpen}
                  title={exerciseNote.trim().length > 0 ? "Edit exercise note" : "Add exercise note"}
                >
                  ✎ Note
                </button>
                <button
                  type="button"
                  className="btn small block-more-btn"
                  onClick={() => setEditMode(true)}
                  aria-label={"Edit " + block.exercise_name + " (or press and hold)"}
                  title="Swap, reorder, or remove (or press & hold card)"
                >
                  ⋯
                </button>
              </>
            )}
          </div>
        </div>
      </div>

      {undoSwap && (
        <div className="block-banner" role="status">
          <span className="small">
            Swapped from <strong>{undoSwap.fromName}</strong>
          </span>
          <div className="block-banner-actions">
            <button type="button" className="btn small" disabled={swapBusy} onClick={() => void handleUndoSwap()}>
              {swapBusy ? "Undoing…" : "Undo"}
            </button>
            <button
              type="button"
              className="btn link small"
              onClick={() => setUndoSwap(null)}
              aria-label="Dismiss swap notice"
            >
              ✕
            </button>
          </div>
        </div>
      )}

      {confirmRemove && (
        <div className="block-confirm-archive" role="alertdialog" aria-label="Confirm archive exercise">
          <span className="small">
            Move <strong>{block.exercise_name}</strong> to archive?
          </span>
          <div className="block-banner-actions">
            <button
              type="button"
              className="btn small danger"
              disabled={removing}
              onClick={() => void handleRemoveBlock()}
            >
              {removing ? "Archiving…" : "Archive"}
            </button>
            <button type="button" className="btn small" disabled={removing} onClick={() => setConfirmRemove(false)}>
              Cancel
            </button>
          </div>
        </div>
      )}

      {swapOpen && (
        <div className="block-swap-box">
          <div className="block-swap-controls">
            <input
              className="input"
              placeholder="Search exercise to swap in…"
              value={swapQuery}
              onChange={(e) => setSwapQuery(e.target.value)}
              autoFocus
            />
            <select
              className="input stats-select"
              value={swapGroup}
              onChange={(e) => setSwapGroup(e.target.value)}
              aria-label="Filter muscle group"
            >
              <option value="all">All muscles</option>
              {MUSCLE_GROUPS.map((g) => (
                <option key={g} value={g}>
                  {capitalize(g)}
                </option>
              ))}
            </select>
          </div>
          {swapLoading ? (
            <p className="muted small">Searching…</p>
          ) : swapResults.length === 0 ? (
            <p className="muted small">No matching exercises.</p>
          ) : (
            <ul className="block-swap-list">
              {swapResults.slice(0, 25).map((ex) => (
                <li key={ex.id}>
                  <button
                    type="button"
                    className="block-swap-item"
                    disabled={swapBusy}
                    onClick={() => void handleSwapExercise(ex)}
                  >
                    <span>{ex.name}</span>
                    <span className="muted small">{capitalize(ex.muscle_group)}</span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {plateOpen && !readOnly && isBarbellExercise(block.exercise_name) && (
        <PlateWarmupPanel
          unit={unit}
          defaultWeight={
            sets.find((s) => s.weight !== null && s.weight > 0)?.weight ??
            block.last_time?.sets?.find((s) => s.weight !== null && s.weight > 0)?.weight ??
            (unit === "kg" ? 60 : 135)
          }
          onAddWarmups={(w, bar) => void handleAddWarmups(w, bar)}
          busy={adding}
          onClose={() => setPlateOpen(false)}
        />
      )}

      {block.last_time && (
        <p className="last-time" title={block.last_time.session_title}>
          <span className="last-time-label">Last time ({formatShortDate(block.last_time.session_date)}):</span>{" "}
          <span className="last-time-sets">{formatLastTimeSets(block.last_time)}</span>
          {block.last_time.notes && <span className="last-time-notes"> — {block.last_time.notes}</span>}
        </p>
      )}

      {!readOnly && exerciseNoteOpen ? (
        <textarea
          className="input exercise-note"
          rows={Math.max(2, exerciseNote.split("\n").length)}
          placeholder="Overall exercise note (auto-updates from set notes)..."
          autoFocus
          value={exerciseNote}
          onChange={(e) => setExerciseNote(e.target.value)}
          onBlur={() => {
            void saveExerciseNote();
            setExerciseNoteOpen(false);
          }}
          aria-label={"Overall note for " + block.exercise_name}
        />
      ) : (
        exerciseNote.trim().length > 0 && (
          readOnly ? (
            <p className="exercise-note-preview">{exerciseNote}</p>
          ) : (
            <button
              type="button"
              className="exercise-note-preview"
              onClick={() => setExerciseNoteOpen(true)}
              title="Tap to edit exercise note"
            >
              {exerciseNote}
            </button>
          )
        )
      )}
      {onPostBlockComment && (
        <ItemCommentThread
          comments={blockComments}
          onPost={onPostBlockComment}
          placeholder={"Comment on " + block.exercise_name}
          draftKey={`gymnote:draft:item-comment:v1:block:${block.id}`}
        />
      )}

      {sets.length === 0 ? (
        <p className="muted">No sets yet.</p>
      ) : (
        <table className="sets-table">
          <thead>
            <tr>
              <th>Set</th>
              <th>
                <span className="weight-header">
                  Weight{readOnly ? ` (${unit})` : ""}
                  {!readOnly && (
                    <span className="unit-toggle mini" role="group" aria-label={"Weight unit for " + block.exercise_name}>
                      {(["lb", "kg"] as WeightUnit[]).map((u) => (
                        <button
                          key={u}
                          type="button"
                          className={"unit-option" + (unit === u ? " active" : "")}
                          disabled={switching}
                          onClick={() => void toggleUnit(u)}
                          aria-pressed={unit === u}
                          title={u === unit ? "Current unit" : "Switch to " + u + " and convert weights"}
                        >
                          {u}
                        </button>
                      ))}
                    </span>
                  )}
                </span>
              </th>
              <th>Reps</th>
              <th className="center" aria-label="Notes"></th>
              <th className="center">Done</th>
            </tr>
          </thead>
          <tbody>
            {sets.map((set, idx) => (
              <SetRow
                key={set.id}
                set={set}
                prevSet={block.last_time?.sets?.[idx] ?? null}
                prevUnit={block.last_time?.weight_unit ?? unit}
                blockUnit={unit}
                prBest={block.pr_best ?? null}
                editMode={editMode}
                readOnly={readOnly}
                futureLocked={futureLocked}
                comments={setComments?.(set.id) ?? []}
                onPostComment={onPostSetComment ? (body) => onPostSetComment(set.id, body) : undefined}
                rowDomRef={(el) => {
                  setElsRef.current[idx] = el;
                }}
                onDragStart={(e) => startSetDrag(idx, e)}
                onDelete={() => void handleDeleteSet(set.id)}
                onNotesSaved={onChanged}
                onSetUpdated={onSetUpdated}
              />
            ))}
          </tbody>
        </table>
      )}

      {!readOnly && (
        <button type="button" className="btn" onClick={() => void handleAddSet()} disabled={adding}>
          {adding ? "Adding…" : "+ Add Set"}
        </button>
      )}
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
    </section>
  );
}

// ---------------------------------------------------------------------------
// Plate & Warmup calculator panel (inline inside strength BlockCard).
// ---------------------------------------------------------------------------

function PlateWarmupPanel({
  unit,
  defaultWeight,
  busy,
  onAddWarmups,
  onClose,
}: {
  unit: WeightUnit;
  defaultWeight: number;
  busy: boolean;
  onAddWarmups: (workingWeight: number, barWeight: number) => void;
  onClose: () => void;
}) {
  const [panelUnit, setPanelUnit] = useState<WeightUnit>(unit);
  const [target, setTarget] = useState(String(defaultWeight));
  const [bar, setBar] = useState(unit === "kg" ? "20" : "45");
  const targetNum = Math.max(0, Number(target) || 0);
  const barNum = Math.max(0, Number(bar) || 0);
  const { plates, remainder } = calcPlatesPerSide(targetNum, barNum, panelUnit);

  function switchPanelUnit(next: WeightUnit) {
    if (next === panelUnit) return;
    const nextTarget = convertWeightClient(Number(target) || 0, panelUnit, next);
    const nextBar = convertWeightClient(Number(bar) || 0, panelUnit, next);
    setPanelUnit(next);
    setTarget(String(Math.round(nextTarget * 10) / 10));
    setBar(String(Math.round(nextBar * 10) / 10));
  }

  return (
    <div className="plate-panel" role="region" aria-label="Plate and warmup calculator">
      <div className="plate-panel-head">
        <strong>Plate &amp; Warmup Calculator</strong>
        <span className="unit-toggle mini" role="group" aria-label="Plate calculator unit">
          {(["lb", "kg"] as WeightUnit[]).map((u) => (
            <button
              key={u}
              type="button"
              className={"unit-option" + (panelUnit === u ? " active" : "")}
              onClick={() => switchPanelUnit(u)}
              aria-pressed={panelUnit === u}
              title={u === panelUnit ? "Current unit" : "Show plates in " + u}
            >
              {u}
            </button>
          ))}
        </span>
        <button type="button" className="btn link small" onClick={onClose} aria-label="Close calculator">
          ✕
        </button>
      </div>
      <div className="plate-inputs">
        <label className="small">
          Target ({panelUnit})
          <input
            className="input num"
            type="number"
            inputMode="decimal"
            step="2.5"
            min="0"
            value={target}
            onChange={(e) => setTarget(e.target.value)}
          />
        </label>
        <label className="small">
          Bar ({panelUnit})
          <input
            className="input num"
            type="number"
            inputMode="decimal"
            step="2.5"
            min="0"
            value={bar}
            onChange={(e) => setBar(e.target.value)}
          />
        </label>
      </div>
      <div className="plate-result">
        <span className="muted small">Per side:</span>{" "}
        {targetNum <= barNum ? (
          <span className="small">Empty bar</span>
        ) : plates.length === 0 ? (
          <span className="small muted">No standard plates</span>
        ) : (
          <span className="plate-chips">
            {plates.map((p, i) => (
              <span key={i} className="plate-chip">
                {p}
              </span>
            ))}
          </span>
        )}
        {remainder > 0 && (
          <span className="muted small"> (short {remainder} {panelUnit})</span>
        )}
      </div>
      <div className="plate-actions">
        <button
          type="button"
          className="btn small"
          disabled={busy || targetNum <= barNum}
          onClick={() => {
            const w = panelUnit === unit ? targetNum : convertWeightClient(targetNum, panelUnit, unit);
            const b = panelUnit === unit ? barNum : convertWeightClient(barNum, panelUnit, unit);
            onAddWarmups(Math.round(w * 10) / 10, Math.round(b * 10) / 10);
          }}
        >
          {busy ? "Adding…" : "+ Add 4 Warmup Sets"}
        </button>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// One set row: editable weight / reps / notes, set type, PR badge, done.
// ---------------------------------------------------------------------------

function SetRow({
  set,
  prevSet,
  prevUnit,
  blockUnit,
  prBest,
  editMode,
  readOnly = false,
  futureLocked = false,
  comments = [],
  onPostComment,
  rowDomRef,
  onDragStart,
  onDelete,
  onNotesSaved,
  onSetUpdated,
}: {
  set: WorkoutSet;
  prevSet?: WorkoutSet | null;
  prevUnit?: WeightUnit;
  blockUnit?: WeightUnit;
  prBest?: ExercisePrBest | null;
  editMode: boolean;
  readOnly?: boolean;
  futureLocked?: boolean;
  comments?: ItemComment[];
  onPostComment?: (body: string) => Promise<void>;
  rowDomRef?: (el: HTMLTableRowElement | null) => void;
  onDragStart?: (e: React.PointerEvent) => void;
  onDelete: () => void;
  onNotesSaved: () => Promise<void>;
  onSetUpdated: (set: WorkoutSet) => void;
}) {

  // Inputs are kept as strings so the user can clear them while typing.
  const [weight, setWeight] = useState(set.weight === null ? "" : String(set.weight));
  const [reps, setReps] = useState(set.reps === null ? "" : String(set.reps));
  const [notes, setNotes] = useState(set.notes ?? "");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Remembers the last saved values so we don't PATCH when nothing changed.
  const saved = useRef({ weight: set.weight, reps: set.reps, notes: set.notes });

  // If the set changes from outside (e.g. session reloaded), sync the inputs.
  useEffect(() => {
    setWeight(set.weight === null ? "" : String(set.weight));
    setReps(set.reps === null ? "" : String(set.reps));
    setNotes(set.notes ?? "");
    saved.current = { weight: set.weight, reps: set.reps, notes: set.notes };
  }, [set.weight, set.reps, set.notes]);

  async function save(patch: UpdateSetRequest) {
    setSaving(true);
    setError(null);
    try {
      const updated = await updateSet(set.id, patch);
      saved.current = { weight: updated.weight, reps: updated.reps, notes: updated.notes };
      if (patch.notes !== undefined) {
        // The backend syncs set notes into the exercise's overall note: reload it.
        await onNotesSaved();
      } else {
        onSetUpdated(updated);
      }
      // Just checked the set off -> kick off the rest timer.
      if (patch.completed === true) {
        window.dispatchEvent(new Event("gymnote:set-completed"));
      }
      if (patch.weight !== undefined || patch.reps !== undefined || patch.completed === true) {
        window.dispatchEvent(new Event("gymnote:set-logged"));
      }
    } catch (err) {
      if (isNetworkError(err)) {
        enqueueOfflineOp({ kind: "updateSet", setId: set.id, patch });
        window.dispatchEvent(new Event("gymnote:outbox-changed"));
        const optimistic: WorkoutSet = {
          ...set,
          ...(patch.weight !== undefined ? { weight: patch.weight } : {}),
          ...(patch.reps !== undefined ? { reps: patch.reps } : {}),
          ...(patch.completed !== undefined ? { completed: patch.completed } : {}),
          ...(patch.notes !== undefined ? { notes: patch.notes.trim() || null } : {}),
          ...(patch.set_type !== undefined ? { set_type: patch.set_type } : {}),
        };
        saved.current = { weight: optimistic.weight, reps: optimistic.reps, notes: optimistic.notes };
        onSetUpdated(optimistic);
        if (patch.completed === true) {
          window.dispatchEvent(new Event("gymnote:set-completed"));
        }
        if (patch.weight !== undefined || patch.reps !== undefined || patch.completed === true) {
          window.dispatchEvent(new Event("gymnote:set-logged"));
        }
      } else {
        setError(errorMessage(err));
      }
    } finally {
      setSaving(false);
    }
  }

  function handleWeightBlur() {
    const trimmed = weight.trim();
    const value = trimmed === "" ? null : Number(trimmed);
    if (value !== null && (Number.isNaN(value) || value < 0)) {
      setError("Weight must be a number.");
      return;
    }
    // The backend treats a missing field as "leave unchanged", so an emptied
    // input can't clear a saved weight; restore the saved value instead.
    if (value === null) {
      setWeight(saved.current.weight === null ? "" : String(saved.current.weight));
      return;
    }
    if (value !== saved.current.weight) void save({ weight: value });
  }

  function handleRepsBlur() {
    const trimmed = reps.trim();
    const value = trimmed === "" ? null : Number(trimmed);
    if (value !== null && (!Number.isInteger(value) || value < 0)) {
      setError("Reps must be a whole number.");
      return;
    }
    if (value === null) {
      setReps(saved.current.reps === null ? "" : String(saved.current.reps));
      return;
    }
    if (value !== saved.current.reps) void save({ reps: value });
  }

  const [noteOpen, setNoteOpen] = useState(false);
  const [videoModalOpen, setVideoModalOpen] = useState(false);
  const [prOpen, setPrOpen] = useState(false);
  const [videoUploading, setVideoUploading] = useState(false);
  const [videoBust, setVideoBust] = useState(0);
  const videoInputRef = useRef<HTMLInputElement | null>(null);

  async function handleVideoPicked(file: File | undefined) {
    if (!file) return;
    setVideoUploading(true);
    setError(null);
    try {
      const updated = await uploadSetVideo(set.id, file);
      setVideoBust(Date.now());
      onSetUpdated(updated);
      setNoteOpen(false);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setVideoUploading(false);
      if (videoInputRef.current) videoInputRef.current.value = "";
    }
  }

  async function handleDeleteVideo() {
    setVideoUploading(true);
    setError(null);
    try {
      await deleteSetVideo(set.id);
      onSetUpdated({ ...set, has_video: false });
      setVideoModalOpen(false);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setVideoUploading(false);
    }
  }

  function handleNotesBlur() {
    const trimmed = notes.trim();
    const current = saved.current.notes ?? "";
    if (trimmed !== current) void save({ notes: trimmed }); // "" clears the note
    setNoteOpen(false);
  }

  const hasNote = notes.trim().length > 0;
  const setType: SetType = set.set_type ?? "working";
  const typeMeta = SET_TYPE_META[setType];
  const prUnit = blockUnit ?? "lb";
  const prAchievements = computeSetPrAchievements(set, prBest, prUnit);
  const prLabel = prAchievements[0]?.label ?? null;
  const prevRepBest =
    (prBest?.rep_maxes ?? []).find((x) => x.reps === set.reps)?.weight ?? null;
  const ghostWeight =
    prevSet && prevSet.weight !== null
      ? String(convertWeightClient(prevSet.weight, prevUnit ?? "lb", blockUnit ?? "lb"))
      : "";
  const ghostReps = prevSet && prevSet.reps !== null ? String(prevSet.reps) : "";

  return (
    <>
      <tr ref={rowDomRef} className={"set-main-row" + (set.completed ? " done" : "") + (setType === "warmup" ? " is-warmup" : "")}>
        <td>
          {readOnly ? (
            <span
              className={"set-type-pill type-" + setType}
              aria-label={`Set ${set.set_number}, ${typeMeta.label}`}
            >
              {typeMeta.badge || set.set_number}
            </span>
          ) : (
            <button
              type="button"
              className={"set-type-pill type-" + setType}
              onClick={() => void save({ set_type: nextSetType(setType) })}
              title={`${typeMeta.label} — tap to cycle (Working → Warmup → Drop → Failure)`}
              aria-label={`Set ${set.set_number}, ${typeMeta.label}. Tap to change type.`}
            >
              {typeMeta.badge || set.set_number}
            </button>
          )}
        </td>
        <td>
          <input
            className="input num"
            type="number"
            inputMode="decimal"
            step="0.5"
            min="0"
            placeholder={ghostWeight}
            value={weight}
            disabled={readOnly}
            onChange={(e) => setWeight(e.target.value)}
            onBlur={handleWeightBlur}
            aria-label={"Weight for set " + set.set_number}
          />
        </td>
        <td>
          <div className="rep-input-wrap">
            <input
              className={"input num" + (prLabel ? " has-pr" : "")}
              type="number"
              inputMode="numeric"
              step="1"
              min="0"
              placeholder={ghostReps}
              value={reps}
              disabled={readOnly}
              onChange={(e) => setReps(e.target.value)}
              onBlur={handleRepsBlur}
              aria-label={"Reps for set " + set.set_number}
            />
            {prLabel && (
              <button
                type="button"
                className="rep-pr-trophy"
                title="View PR details"
                aria-label={`${prLabel} — view details`}
                onClick={() => setPrOpen(true)}
              >
                🏆
              </button>
            )}
          </div>
        </td>
        <td className="center">
          {editMode && !readOnly ? (
            <button
              type="button"
              className="set-edit-btn drag-handle"
              onPointerDown={onDragStart}
              aria-label={"Drag set " + set.set_number + " to reorder"}
              title="Drag up or down to reorder"
            >
              ⠿
            </button>
          ) : (
            <span className="set-note-actions">
              {set.has_video && (
                <button
                  type="button"
                  className="set-video-btn"
                  onClick={() => setVideoModalOpen(true)}
                  aria-label={"Watch video for set " + set.set_number}
                  title="Watch form / PR video"
                >
                  🎬
                </button>
              )}
              {!readOnly && (
                <button
                  type="button"
                  className={"set-note-btn" + (hasNote ? " has-note" : "")}
                  onClick={() => setNoteOpen((v) => !v)}
                  aria-expanded={noteOpen}
                  aria-label={(hasNote ? "Edit" : "Add") + " note or video for set " + set.set_number}
                  title={hasNote ? "Edit note / attach video" : "Add note or video"}
                >
                  ✎
                </button>
              )}
            </span>
          )}
        </td>
        <td className="center">
          {editMode && !readOnly ? (
            <button
              type="button"
              className="set-edit-btn danger"
              onClick={onDelete}
              aria-label={"Remove set " + set.set_number}
              title="Remove set"
            >
              ✕
            </button>
          ) : (
            <input
              type="checkbox"
              className="checkbox"
              checked={set.completed}
              disabled={saving || readOnly || futureLocked}
              onChange={(e) => void save({ completed: e.target.checked })}
              aria-label={"Set " + set.set_number + " done"}
              title={futureLocked ? "Move this session to today before marking sets done" : undefined}
            />
          )}
        </td>
      </tr>
      {!readOnly && noteOpen ? (
        <tr className="set-note-row">
          <td colSpan={5}>
            <div className="set-note-editor">
              <input
                className="input set-note-input"
                placeholder="Add set note…"
                autoFocus
                value={notes}
                onChange={(e) => setNotes(e.target.value)}
                onBlur={handleNotesBlur}
                onKeyDown={(e) => {
                  if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
                }}
                aria-label={"Notes for set " + set.set_number}
              />
              <button
                type="button"
                className="btn small"
                disabled={videoUploading}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => {
                  if (set.has_video) setVideoModalOpen(true);
                  else videoInputRef.current?.click();
                }}
              >
                {videoUploading ? "Uploading…" : set.has_video ? "🎬 Video" : "🎥 Video"}
              </button>
            </div>
          </td>
        </tr>
      ) : (
        hasNote && (
          <tr className="set-note-preview-row">
            <td colSpan={5}>
              {readOnly ? (
                <p className="set-note-preview">{notes}</p>
              ) : (
                <button
                  type="button"
                  className="set-note-preview"
                  onClick={() => setNoteOpen(true)}
                  title="Tap to edit note"
                >
                  {notes}
                </button>
              )}
            </td>
          </tr>
        )
      )}
      {onPostComment && (
        <tr className="set-comments-row">
          <td colSpan={5}>
            <ItemCommentThread
              comments={comments}
              onPost={onPostComment}
              placeholder={hasNote ? "Reply to note…" : "Comment on this set…"}
              draftKey={`gymnote:draft:item-comment:v1:set:${set.id}`}
            />
          </td>
        </tr>
      )}
      {error && (
        <tr>
          <td colSpan={5} className="error-text">
            {error} (not saved)
          </td>
        </tr>
      )}
      <input
        ref={videoInputRef}
        type="file"
        accept="video/*"
        style={{ display: "none" }}
        onChange={(e) => void handleVideoPicked(e.target.files?.[0])}
      />
      {videoModalOpen &&
        createPortal(
          <div className="modal-backdrop" role="presentation" onClick={() => !videoUploading && setVideoModalOpen(false)}>
            <div
              className="card modal post-workout-modal"
              role="dialog"
              aria-modal="true"
              aria-label={`Video for set ${set.set_number}`}
              onClick={(e) => e.stopPropagation()}
            >
              <div className="modal-head">
                <h3>🎬 Set {set.set_number} Video</h3>
                <button
                  type="button"
                  className="btn icon"
                  disabled={videoUploading}
                  onClick={() => setVideoModalOpen(false)}
                  aria-label="Close"
                >
                  ✕
                </button>
              </div>
              <video
                src={`/api/sets/${set.id}/video?t=${videoBust}`}
                controls
                playsInline
                autoPlay
                className="set-video-player"
              />
              <div className="survey-actions" style={{ marginTop: 12 }}>
                <button
                  type="button"
                  className="btn"
                  disabled={videoUploading}
                  onClick={() => videoInputRef.current?.click()}
                >
                  {videoUploading ? "Uploading…" : "Replace Video"}
                </button>
                <button
                  type="button"
                  className="btn danger"
                  disabled={videoUploading}
                  onClick={() => void handleDeleteVideo()}
                >
                  Delete
                </button>
              </div>
            </div>
          </div>,
          document.body,
        )}
      {prOpen &&
        prAchievements.length > 0 &&
        createPortal(
          <div className="modal-backdrop" role="presentation" onClick={() => setPrOpen(false)}>
            <div
              className="card modal post-workout-modal pr-details-modal"
              role="dialog"
              aria-modal="true"
              aria-label="PR details"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="modal-head">
                <h3>🏆 {prLabel}</h3>
                <button
                  type="button"
                  className="btn icon"
                  onClick={() => setPrOpen(false)}
                  aria-label="Close"
                >
                  ✕
                </button>
              </div>
              <div className="pr-details">
                <p className="small">
                  <strong>Set {set.set_number}:</strong> {set.weight ?? 0} × {set.reps ?? 0} {prUnit}
                </p>
                {prAchievements.map((ach) => (
                  <div key={ach.label} className="pr-achievement">
                    <p className="small">
                      <strong>🏆 {ach.label}:</strong> {ach.current}
                    </p>
                    <p className="muted small">Previous best: {ach.previous}</p>
                  </div>
                ))}
                {prBest && (
                  <p className="muted small">
                    Previous bests · {set.reps ?? 0}RM:{" "}
                    {prevRepBest === null ? "—" : `${prevRepBest} ${prUnit}`} · est. 1RM:{" "}
                    {prBest.best_e1rm === null ? "—" : `${prBest.best_e1rm} ${prUnit}`} · volume:{" "}
                    {prBest.best_volume === null ? "—" : `${prBest.best_volume} ${prUnit}`}
                  </p>
                )}
              </div>
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}

// ---------------------------------------------------------------------------
// Exercise picker: search + muscle filters + recovery warning + custom exercise
// ---------------------------------------------------------------------------

function ExercisePicker({
  session,
  defaultUnit,
  onChanged,
}: {
  session: SessionDetail;
  defaultUnit: WeightUnit;
  onChanged: () => Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  const [queryText, setQueryText] = useState("");
  const [group, setGroup] = useState<MuscleGroup | "all">("all");
  const [results, setResults] = useState<Exercise[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [libraryVersion, setLibraryVersion] = useState(0);

  // The exercise the user clicked, plus its recovery check result.
  const [picked, setPicked] = useState<Exercise | null>(null);
  const [warning, setWarning] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const [adding, setAdding] = useState(false);

  function closePicker() {
    setOpen(false);
    setPicked(null);
    setWarning(null);
  }

  // Close the pop-up on Escape.
  useEffect(() => {
    if (!open) return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") closePicker();
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open]);

  // Reload the list whenever the catalog is open and search, filter, or library changes.
  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    setLoading(true);
    const timer = window.setTimeout(() => {
      listExercises({
        q: queryText.trim() || undefined,
        muscle_group: group === "all" ? undefined : group,
      })
        .then((list) => {
          if (!cancelled) {
            setResults(list);
            setError(null);
          }
        })
        .catch((err) => {
          if (!cancelled) setError(err);
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }, 150);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [open, queryText, group, libraryVersion]);

  async function addExercise(ex: Exercise) {
    setAdding(true);
    setError(null);
    try {
      await createBlock(session.id, {
        exercise_id: ex.id,
        block_type: ex.muscle_group === "conditioning" ? "conditioning" : "strength",
        weight_unit: defaultUnit,
      });
      setPicked(null);
      setWarning(null);
      setQueryText("");
      setOpen(false);
      await onChanged();
    } catch (err) {
      setError(err);
    } finally {
      setAdding(false);
    }
  }

  async function handlePick(ex: Exercise) {
    setPicked(ex);
    setWarning(null);
    setChecking(true);
    try {
      const check = await recoveryCheck({
        date: session.session_date,
        exercise_name: ex.name,
        muscle_group: ex.muscle_group,
        user_id: session.user_id,
      });
      if (check.warning) {
        setWarning(check.warning);
      } else {
        await addExercise(ex);
      }
    } catch (err) {
      setError(err);
      setPicked(null);
    } finally {
      setChecking(false);
    }
  }

  return (
    <>
      <div className="picker-collapsed">
        <button type="button" className="btn primary" onClick={() => setOpen(true)}>
          + Add Exercise
        </button>
      </div>

      {open && (
        <div
          className="wizard-overlay"
          role="dialog"
          aria-modal="true"
          aria-label="Add Exercise"
          onClick={(e) => {
            if (e.target === e.currentTarget) closePicker();
          }}
        >
          <section className="card picker picker-modal">
            <div className="card-header">
              <h3 className="section-title">Add Exercise</h3>
              <button type="button" className="btn small" onClick={closePicker}>
                Close
              </button>
            </div>

      <input
        className="input"
        placeholder="Search exercises, e.g. bench"
        value={queryText}
        onChange={(e) => setQueryText(e.target.value)}
        aria-label="Search exercises"
        autoFocus
      />

      <div className="filter-pills">
        <button
          type="button"
          className={"pill" + (group === "all" ? " active" : "")}
          onClick={() => setGroup("all")}
        >
          All
        </button>
        {MUSCLE_GROUPS.map((g) => (
          <button
            key={g}
            type="button"
            className={"pill" + (group === g ? " active" : "")}
            onClick={() => setGroup(g)}
          >
            {capitalize(g)}
          </button>
        ))}
      </div>

      {picked && warning && (
        <div className="recovery-warning" role="alert">
          <p>{warning}</p>
          <div className="warning-actions">
            <button type="button" className="btn warn-btn" disabled={adding} onClick={() => void addExercise(picked)}>
              Add Anyway
            </button>
            <button
              type="button"
              className="btn"
              onClick={() => {
                setPicked(null);
                setWarning(null);
              }}
            >
              Pick Another
            </button>
          </div>
        </div>
      )}

      {loading && <p className="muted small">Loading exercises…</p>}
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {!loading && results.length === 0 && error === null && (
        <p className="muted">No exercises match. Add a custom one below.</p>
      )}

      <ul className="exercise-list">
        {(results ?? []).map((ex) => (
          <li key={ex.id}>
            <button
              type="button"
              className={"exercise-item" + (picked?.id === ex.id ? " picked" : "")}
              disabled={checking || adding}
              onClick={() => void handlePick(ex)}
            >
              <span className="exercise-name">
                {ex.name}
                {ex.is_custom && <span className="badge">custom</span>}
              </span>
              <span className="exercise-meta">
                <span className="badge muscle">{capitalize(ex.muscle_group)}</span>
                {ex.equipment && <span className="muted small">{ex.equipment}</span>}
              </span>
            </button>
          </li>
        ))}
      </ul>

            <CustomExerciseForm
              onCreated={(ex) => {
                setLibraryVersion((v) => v + 1);
                void handlePick(ex);
              }}
            />
          </section>
        </div>
      )}
    </>
  );
}

function CustomExerciseForm({ onCreated }: { onCreated: (ex: Exercise) => void }) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [group, setGroup] = useState<MuscleGroup>("chest");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<unknown>(null);

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    if (name.trim() === "") return;
    setSaving(true);
    setError(null);
    try {
      const created = await createExercise({ name: name.trim(), muscle_group: group });
      setName("");
      setOpen(false);
      onCreated(created);
    } catch (err) {
      setError(err);
    } finally {
      setSaving(false);
    }
  }

  if (!open) {
    return (
      <button type="button" className="btn link" onClick={() => setOpen(true)}>
        + Custom Exercise
      </button>
    );
  }

  return (
    <form className="custom-exercise" onSubmit={handleSubmit}>
      <input
        className="input"
        placeholder="Custom exercise name"
        value={name}
        onChange={(e) => setName(e.target.value)}
        aria-label="Custom exercise name"
      />
      <select
        className="input"
        value={group}
        onChange={(e) => setGroup(e.target.value as MuscleGroup)}
        aria-label="Muscle group"
      >
        {MUSCLE_GROUPS.map((g) => (
          <option key={g} value={g}>
            {capitalize(g)}
          </option>
        ))}
      </select>
      <button type="submit" className="btn primary" disabled={saving || name.trim() === ""}>
        {saving ? "Saving…" : "Save"}
      </button>
      <button type="button" className="btn" onClick={() => setOpen(false)}>
        Cancel
      </button>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
    </form>
  );
}

// ---------------------------------------------------------------------------
// 4-step pre-session wizard: readiness -> goal -> quote -> plan
// ---------------------------------------------------------------------------

const PAIN_BODY_PARTS = [
  "Neck",
  "Left shoulder",
  "Right shoulder",
  "Left elbow",
  "Right elbow",
  "Left wrist / hand",
  "Right wrist / hand",
  "Chest",
  "Upper back",
  "Lower back",
  "Left hip",
  "Right hip",
  "Left knee",
  "Right knee",
  "Left ankle / foot",
  "Right ankle / foot",
  "Other",
];

const READINESS_ROWS: {
  key: "sleep" | "energy" | "stress" | "work_stress" | "fatigue" | "mood" | "pain";
  label: string;
  low: string;
  high: string;
}[] = [
  { key: "sleep", label: "Sleep", low: "Exhausted", high: "Rested" },
  { key: "energy", label: "Energy", low: "Drained", high: "Charged" },
  { key: "stress", label: "Stress", low: "High stress", high: "Calm" },
  { key: "work_stress", label: "Work stress", low: "High", high: "Low" },
  { key: "fatigue", label: "Fatigue", low: "Exhausted", high: "Fresh" },
  { key: "mood", label: "Mood", low: "Low", high: "Locked in" },
  { key: "pain", label: "Pain", low: "Severe", high: "None" },
];

type Readiness = Record<
  "sleep" | "energy" | "stress" | "work_stress" | "fatigue" | "mood" | "pain",
  number | null
>;

/** Average readiness (5 is best across all metrics, including 5 = calm / low stress). */
function readinessBadge(r: Readiness): { label: string; tone: string } | null {
  const scores: number[] = [];
  if (r.sleep !== null) scores.push(r.sleep);
  if (r.energy !== null) scores.push(r.energy);
  if (r.mood !== null) scores.push(r.mood);
  if (r.stress !== null) scores.push(r.stress);
  if (r.work_stress !== null) scores.push(r.work_stress);
  if (r.fatigue !== null) scores.push(r.fatigue);
  if (r.pain !== null) scores.push(r.pain);
  if (scores.length === 0) return null;
  const avg = scores.reduce((a, b) => a + b, 0) / scores.length;
  if (avg >= 4) return { label: "High Readiness", tone: "good" };
  if (avg >= 2.75) return { label: "Steady", tone: "steady" };
  return { label: "Recovery Day — go lighter", tone: "low" };
}

const GOAL_CARDS: { goal: Goal; title: string; desc: string }[] = [
  { goal: "full_body", title: "Full Body", desc: "Train everything in one session" },
  { goal: "specific_day", title: "Specific Day", desc: "Chest / Push / Pull / Legs / etc." },
  { goal: "cardio", title: "Cardio & Conditioning", desc: "Engine work, intervals, circuits" },
  { goal: "custom", title: "Custom", desc: "Build it your way as you go" },
];

const HUSTLE_QUOTES: { text: string; author: string }[] = [
  { text: "You don't rise to the level of your goals. You fall to the level of your systems.", author: "James Clear" },
  { text: "The only way out is through. Embrace the suck.", author: "Grit mindset" },
  { text: "Discipline is choosing between what you want now and what you want most.", author: "Abraham Lincoln (attr.)" },
  { text: "Motivation gets you started. Discipline keeps you going.", author: "Jim Ryun" },
  { text: "Nobody cares what you did yesterday. What have you done today to earn your tomorrow?", author: "Grit mindset" },
  { text: "It's not about being the best. It's about being better than you were yesterday.", author: "Grit mindset" },
  { text: "When you think you're done, you're only at 40% of what your body is capable of.", author: "David Goggins" },
  { text: "The most important conversation you'll ever have is the one you have with yourself.", author: "Grit mindset" },
  { text: "Don't stop when you're tired. Stop when you're done.", author: "Grit mindset" },
  { text: "Showing up on the days you don't feel like it is where progress is made.", author: "Grit mindset" },
  { text: "Small disciplines repeated with consistency every day lead to great achievements.", author: "John C. Maxwell" },
  { text: "Suffer the pain of discipline or suffer the pain of regret.", author: "Grit mindset" },
];

type PlanChoice =
  | { kind: "template"; template: WorkoutTemplate }
  | { kind: "repeat"; session: SessionSummary }
  | { kind: "blank" };

const STEP_TITLES = ["Readiness Check-In", "Today's Goal", "Session Plan", "Pre-Workout Quote"];

function PreSessionWizard({
  date,
  defaultUnit,
  userId,
  sessions,
  createdBy,
  workspaceId,
  presetTemplate = null,
  assignmentId = null,
  onCancel,
  onStarted,
}: {
  date: string;
  defaultUnit: WeightUnit;
  userId: number;
  sessions: SessionSummary[];
  createdBy?: number;
  workspaceId?: number;
  presetTemplate?: WorkoutTemplate | null;
  assignmentId?: number | null;
  onCancel: () => void;
  onStarted: (created: SessionSummary) => Promise<void>;
}) {
  const isFutureDate = date > todayIso();
  const wizardSteps = isFutureDate ? [2, 3, 4] : [1, 2, 3, 4];
  const stepTitles = isFutureDate
    ? ["Session Goal", "Session Plan", "Quote"]
    : STEP_TITLES;
  const [step, setStep] = useState(isFutureDate ? 2 : 1);
  const [readiness, setReadiness] = useState<Readiness>({
    sleep: null,
    energy: null,
    stress: null,
    work_stress: null,
    fatigue: null,
    mood: null,
    pain: null,
  });
  const [painLocation, setPainLocation] = useState("");
  // "Use template" presets the template and a compatible goal so plan-step filtering keeps it visible.
  const [goal, setGoal] = useState<Goal | null>(presetTemplate ? presetTemplate.goal : null);
  const [quoteIndex, setQuoteIndex] = useState(() => Math.floor(Math.random() * HUSTLE_QUOTES.length));
  const [title, setTitle] = useState(presetTemplate ? presetTemplate.name : "");
  const [titleTouched, setTitleTouched] = useState(false);
  const [planTab, setPlanTab] = useState<"starters" | "mine" | "repeat" | "blank">(
    presetTemplate ? (presetTemplate.is_builtin ? "starters" : "mine") : "starters",
  );
  const [plan, setPlan] = useState<PlanChoice>(
    presetTemplate ? { kind: "template", template: presetTemplate } : { kind: "blank" },
  );
  const [templates, setTemplates] = useState<WorkoutTemplate[]>([]);
  const [templatesError, setTemplatesError] = useState<unknown>(null);
  const [starting, setStarting] = useState(false);
  const [startError, setStartError] = useState<unknown>(null);

  useEffect(() => {
    let cancelled = false;
    listTemplates(workspaceId ? { workspace_id: workspaceId } : {})
      .then((list) => {
        if (!cancelled) setTemplates(Array.isArray(list) ? list : []);
      })
      .catch((err) => {
        if (!cancelled) setTemplatesError(err);
      });
    return () => {
      cancelled = true;
    };
  }, [workspaceId]);

  // Escape closes the wizard.
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if (e.key === "Escape") onCancel();
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [onCancel]);

  const badge = readinessBadge(readiness);

  // Only show templates matching the chosen goal (or all when Custom / skipped).
  const filterByGoal = (list: WorkoutTemplate[]) =>
    goal === null || goal === "custom" ? list : list.filter((t) => t.goal === goal);
  const starters = filterByGoal(templates.filter((t) => t.is_builtin));
  const mine = filterByGoal(templates.filter((t) => !t.is_builtin));
  const pastSessions = (sessions ?? []).slice(0, 20);

  function choosePlan(next: PlanChoice) {
    setPlan(next);
    if (!titleTouched) {
      if (next.kind === "template") setTitle(next.template.name);
      else if (next.kind === "repeat") setTitle(next.session.title);
      else setTitle(goal ? GOAL_LABELS[goal] : "");
    }
  }

  function nextQuote() {
    setQuoteIndex((i) => (i + 1 + Math.floor(Math.random() * (HUSTLE_QUOTES.length - 1))) % HUSTLE_QUOTES.length);
  }

  async function startSession() {
    setStarting(true);
    setStartError(null);
    try {
      const fallbackTitle =
        plan.kind === "template" ? plan.template.name : plan.kind === "repeat" ? plan.session.title : goal ? GOAL_LABELS[goal] : "Workout";
      const created = await createSession({
        user_id: userId,
        created_by: createdBy,
        title: title.trim() === "" ? fallbackTitle : title.trim(),
        session_date: date,
        weight_unit: defaultUnit,
        readiness_sleep: readiness.sleep ?? undefined,
        readiness_energy: readiness.energy ?? undefined,
        readiness_stress: readiness.stress ?? undefined,
        readiness_work_stress: readiness.work_stress ?? undefined,
        readiness_fatigue: readiness.fatigue ?? undefined,
        readiness_pain: readiness.pain ?? undefined,
        pain_location: painLocation || undefined,
        readiness_mood: readiness.mood ?? undefined,
        goal: goal ?? undefined,
        template_id: plan.kind === "template" ? plan.template.id : undefined,
        copy_from_session_id: plan.kind === "repeat" ? plan.session.id : undefined,
        assignment_id: assignmentId ?? undefined,
      });
      await onStarted(created);
    } catch (err) {
      setStartError(err);
    } finally {
      setStarting(false);
    }
  }

  const quote = HUSTLE_QUOTES[quoteIndex];

  return (
    <div className="wizard-overlay" role="dialog" aria-modal="true" aria-label="Start session">
      <div className="card wizard">
        <div className="wizard-top">
          <div>
            <h2>{isFutureDate ? "Plan Session" : "Start Session"}</h2>
            <p className="muted small">{formatDayLong(date)}</p>
          </div>
          <button type="button" className="btn icon" onClick={onCancel} aria-label="Close">
            ×
          </button>
        </div>

        {isFutureDate && (
          <div className="future-warning" role="status">
            <p>
              <strong>Planning future session.</strong> {formatDayLong(date)} is in the future — you can
              add exercises, targets, weights and reps now. Sets can only be marked done after moving the
              session to today.
            </p>
          </div>
        )}

        <div className="wizard-steps" aria-label={`Step ${wizardSteps.indexOf(step) + 1} of ${wizardSteps.length}`}>
          {wizardSteps.map((n, i) => (
            <button
              key={n}
              type="button"
              className={"wizard-step" + (n === step ? " active" : "") + (n < step ? " done" : "")}
              onClick={() => setStep(n)}
            >
              {i + 1}
            </button>
          ))}
          <span className="wizard-step-title">{stepTitles[wizardSteps.indexOf(step)] ?? ""}</span>
        </div>

        {step === 1 && (
          <div className="wizard-body">
            {READINESS_ROWS.map((row) => (
              <div className="readiness-row" key={row.key}>
                <div className="readiness-label">
                  <strong>{row.label}</strong>
                  <span className="muted small">
                    1 = {row.low} · 5 = {row.high}
                  </span>
                </div>
                <div className="readiness-pills" role="group" aria-label={row.label}>
                  {[1, 2, 3, 4, 5].map((n) => (
                    <button
                      key={n}
                      type="button"
                      className={"pill score" + (readiness[row.key] === n ? " active" : "")}
                      aria-pressed={readiness[row.key] === n}
                      onClick={() =>
                        setReadiness((r) => ({ ...r, [row.key]: r[row.key] === n ? null : n }))
                      }
                    >
                      {n}
                    </button>
                  ))}
                </div>
              </div>
            ))}
            {(readiness.pain ?? 0) > 0 && (
              <label className="auth-field">
                <span>Pain body part</span>
                <select className="input" value={painLocation} onChange={(e) => setPainLocation(e.target.value)}>
                  <option value="">Choose body part…</option>
                  {PAIN_BODY_PARTS.map((part) => (
                    <option key={part} value={part}>{part}</option>
                  ))}
                </select>
              </label>
            )}
            <p className="muted small">5 is best on every row (5 = calm / low stress; pain 5 = no pain). Everything here is optional.</p>
            {badge && <span className={"readiness-badge " + badge.tone}>{badge.label}</span>}
          </div>
        )}

        {step === 2 && (
          <div className="wizard-body goal-grid">
            {GOAL_CARDS.map((g) => (
              <button
                key={g.goal}
                type="button"
                className={"goal-card" + (goal === g.goal ? " active" : "")}
                aria-pressed={goal === g.goal}
                onClick={() => setGoal(goal === g.goal ? null : g.goal)}
              >
                <strong>{g.title}</strong>
                <span className="muted small">{g.desc}</span>
              </button>
            ))}
          </div>
        )}

        {step === 3 && (
          <div className="wizard-body">
            <label className="field-label" htmlFor="wizard-title">
              Session Title
            </label>
            <input
              id="wizard-title"
              className="input"
              placeholder="e.g. Push Day"
              value={title}
              onChange={(e) => {
                setTitle(e.target.value);
                setTitleTouched(true);
              }}
            />

            <div className="plan-tabs" role="tablist">
              {(
                [
                  ["starters", "Starter Templates"],
                  ["mine", "My Templates"],
                  ["repeat", "Repeat Past Session"],
                  ["blank", "Blank Custom"],
                ] as const
              ).map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  role="tab"
                  aria-selected={planTab === key}
                  className={"pill" + (planTab === key ? " active" : "")}
                  onClick={() => {
                    setPlanTab(key);
                    if (key === "blank") choosePlan({ kind: "blank" });
                  }}
                >
                  {label}
                </button>
              ))}
            </div>

            {templatesError !== null && (planTab === "starters" || planTab === "mine") && (
              <p className="error-text">{errorMessage(templatesError)}</p>
            )}

            {(planTab === "starters" || planTab === "mine") && (
              <ul className="plan-list">
                {(planTab === "starters" ? starters : mine).map((t) => {
                  const selected = plan.kind === "template" && plan.template.id === t.id;
                  const matches = goal !== null && t.goal === goal;
                  return (
                    <li key={t.id}>
                      <button
                        type="button"
                        className={"plan-item" + (selected ? " selected" : "") + (matches ? " matches" : "")}
                        onClick={() => choosePlan({ kind: "template", template: t })}
                      >
                        <span className="plan-item-title">
                          {t.name}
                          {matches && <span className="badge">matches goal</span>}
                        </span>
                        <span className="muted small">
                          {(t.blocks ?? [])
                            .map((b) => b.exercise_name + " ×" + b.default_sets)
                            .join(" · ") || "No exercises"}
                        </span>
                      </button>
                    </li>
                  );
                })}
                {(planTab === "starters" ? starters : mine).length === 0 && templatesError === null && (
                  <li className="muted small">
                    {planTab === "mine"
                      ? "No saved templates yet. Use \"Save as Template\" in a session to add one."
                      : "No starter templates."}
                  </li>
                )}
              </ul>
            )}

            {planTab === "repeat" && (
              <ul className="plan-list">
                {pastSessions.map((ps) => {
                  const selected = plan.kind === "repeat" && plan.session.id === ps.id;
                  return (
                    <li key={ps.id}>
                      <button
                        type="button"
                        className={"plan-item" + (selected ? " selected" : "")}
                        onClick={() => choosePlan({ kind: "repeat", session: ps })}
                      >
                        <span className="plan-item-title">{ps.title}</span>
                        <span className="muted small">{safeDate(ps.session_date, ps.created_at)}</span>
                      </button>
                    </li>
                  );
                })}
                {pastSessions.length === 0 && <li className="muted small">No past sessions yet.</li>}
              </ul>
            )}

            {planTab === "blank" && (
              <p className="muted">Start empty and add exercises on the fly during the session.</p>
            )}

            <p className="muted small plan-summary">
              Plan:{" "}
              {plan.kind === "template"
                ? plan.template.name
                : plan.kind === "repeat"
                  ? "Repeat " + plan.session.title
                  : "Blank custom session"}
            </p>
          </div>
        )}

        {step === 4 && (
          <div className="wizard-body">
            <blockquote className="quote-card">
              <p>“{quote.text}”</p>
              <footer>— {quote.author}</footer>
            </blockquote>
            <button type="button" className="btn" onClick={nextQuote}>
              Another quote
            </button>
            {startError !== null && (
              <p className="error-text">
                {errorMessage(startError)} {isBackendDown(startError) && BACKEND_HINT}
              </p>
            )}
          </div>
        )}

        <div className="wizard-footer">
          <button
            type="button"
            className="btn"
            onClick={() => {
              const idx = wizardSteps.indexOf(step);
              if (idx <= 0) onCancel();
              else setStep(wizardSteps[idx - 1]);
            }}
          >
            {wizardSteps.indexOf(step) <= 0 ? "Cancel" : "Back"}
          </button>
          <span className="grow" />
          {wizardSteps.indexOf(step) < wizardSteps.length - 1 && (
            <>
              <button
                type="button"
                className="btn"
                onClick={() => setStep(wizardSteps[wizardSteps.indexOf(step) + 1])}
              >
                Skip
              </button>
              <button
                type="button"
                className="btn primary"
                onClick={() => setStep(wizardSteps[wizardSteps.indexOf(step) + 1])}
              >
                Next
              </button>
            </>
          )}
          {step === 4 && (
            <button
              type="button"
              className="btn primary big"
              onClick={() => void startSession()}
              disabled={starting}
            >
              {starting
                ? "Saving…"
                : isFutureDate
                  ? `Plan Session for ${formatShortDate(date)} →`
                  : "Start Session →"}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Session header: readiness/goal pills + Save as Template
// ---------------------------------------------------------------------------

function SessionMetaPills({ detail }: { detail: SessionDetail }) {
  const scores: [string, number | null | undefined][] = [
    ["Sleep", detail.readiness_sleep],
    ["Energy", detail.readiness_energy],
    ["Stress", detail.readiness_stress],
    ["Mood", detail.readiness_mood],
  ];
  const hasAny =
    scores.some(([, v]) => typeof v === "number") || Boolean(detail.goal && GOAL_LABELS[detail.goal]);
  if (!hasAny) return null;

  return (
    <div className="session-meta-pills">
      {detail.goal && GOAL_LABELS[detail.goal] && (
        <span className="badge goal">{GOAL_LABELS[detail.goal]}</span>
      )}
      {scores
        .filter(([, v]) => typeof v === "number")
        .map(([label, v]) => (
          <span key={label} className="badge meta">
            {label} {v}/5
          </span>
        ))}
    </div>
  );
}

function SessionSurveyEditor({
  detail,
  onUpdated,
  onClose,
}: {
  detail: SessionDetail;
  onUpdated: () => Promise<void>;
  onClose: () => void;
}) {
  const [sleep, setSleep] = useState<number | null>(detail.readiness_sleep ?? null);
  const [energy, setEnergy] = useState<number | null>(detail.readiness_energy ?? null);
  const [stress, setStress] = useState<number | null>(detail.readiness_stress ?? null);
  const [workStress, setWorkStress] = useState<number | null>(detail.readiness_work_stress ?? null);
  const [fatigue, setFatigue] = useState<number | null>(detail.readiness_fatigue ?? null);
  const [mood, setMood] = useState<number | null>(detail.readiness_mood ?? null);
  const [pain, setPain] = useState<number | null>(detail.readiness_pain ?? null);
  const [painLocation, setPainLocation] = useState(detail.pain_location ?? "");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setSleep(detail.readiness_sleep ?? null);
    setEnergy(detail.readiness_energy ?? null);
    setStress(detail.readiness_stress ?? null);
    setWorkStress(detail.readiness_work_stress ?? null);
    setFatigue(detail.readiness_fatigue ?? null);
    setMood(detail.readiness_mood ?? null);
    setPain(detail.readiness_pain ?? null);
    setPainLocation(detail.pain_location ?? "");
    setError(null);
  }, [
    detail.id,
    detail.readiness_sleep,
    detail.readiness_energy,
    detail.readiness_stress,
    detail.readiness_work_stress,
    detail.readiness_fatigue,
    detail.readiness_mood,
    detail.readiness_pain,
    detail.pain_location,
  ]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape" && !saving) onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, saving]);

  async function saveSurvey() {
    setSaving(true);
    setError(null);
    try {
      await updateSession(detail.id, {
        readiness_sleep: sleep ?? 0,
        readiness_energy: energy ?? 0,
        readiness_stress: stress ?? 0,
        readiness_work_stress: workStress ?? 0,
        readiness_fatigue: fatigue ?? 0,
        readiness_mood: mood ?? 0,
        readiness_pain: pain ?? 0,
        pain_location: painLocation,
      });
      await onUpdated();
      onClose();
    } catch (e) {
      if (isNetworkError(e)) {
        enqueueOfflineOp({
          kind: "updateSession",
          sessionId: detail.id,
          patch: {
            readiness_sleep: sleep ?? 0,
            readiness_energy: energy ?? 0,
            readiness_stress: stress ?? 0,
            readiness_work_stress: workStress ?? 0,
            readiness_fatigue: fatigue ?? 0,
            readiness_mood: mood ?? 0,
            readiness_pain: pain ?? 0,
            pain_location: painLocation,
          },
        });
        window.dispatchEvent(new Event("gymnote:outbox-changed"));
        onClose();
      } else {
        setError(errorMessage(e));
      }
    } finally {
      setSaving(false);
    }
  }

  const rows: { label: string; value: number | null; set: (v: number | null) => void }[] = [
    { label: "Sleep", value: sleep, set: setSleep },
    { label: "Energy", value: energy, set: setEnergy },
    { label: "Stress", value: stress, set: setStress },
    { label: "Work stress", value: workStress, set: setWorkStress },
    { label: "Fatigue", value: fatigue, set: setFatigue },
    { label: "Mood", value: mood, set: setMood },
    { label: "Pain", value: pain, set: setPain },
  ];

  return createPortal(
    <div className="modal-backdrop" role="presentation" onClick={(e) => e.target === e.currentTarget && !saving && onClose()}>
      <div
        className="card modal survey-modal"
        role="dialog"
        aria-modal="true"
        aria-label="Pre-session check-in"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <div>
            <h3>Pre-session check-in</h3>
            <p className="muted small" style={{ margin: 0 }}>
              Optional — rate how you feel before starting. 1 = low, 5 = best (5 = calm for stress; pain 5 = no pain).
            </p>
          </div>
          <button type="button" className="btn icon" onClick={onClose} disabled={saving} aria-label="Close check-in">
            ✕
          </button>
        </div>
        <div className="survey-grid">
          {rows.map((r) => (
            <div className="survey-row" key={r.label}>
              <span className="survey-label">{r.label}</span>
              <div className="readiness-pills" role="group" aria-label={r.label}>
                {[1, 2, 3, 4, 5].map((n) => (
                  <button
                    key={n}
                    type="button"
                    className={"pill score" + (r.value === n ? " active" : "")}
                    onClick={() => r.set(r.value === n ? null : n)}
                    aria-pressed={r.value === n}
                    aria-label={`${r.label} ${n}`}
                  >
                    {n}
                  </button>
                ))}
              </div>
            </div>
          ))}
        </div>
        {(pain ?? 0) > 0 && (
          <label className="auth-field">
            <span>Pain body part</span>
            <select className="input" value={painLocation} onChange={(e) => setPainLocation(e.target.value)}>
              <option value="">Choose body part…</option>
              {PAIN_BODY_PARTS.map((part) => (
                <option key={part} value={part}>{part}</option>
              ))}
            </select>
          </label>
        )}
        {error !== null && <p className="error-text">{error}</p>}
        <div className="survey-modal-actions">
          <button type="button" className="btn" onClick={onClose} disabled={saving}>
            Cancel
          </button>
          <button type="button" className="btn primary" onClick={() => void saveSurvey()} disabled={saving}>
            {saving ? "Saving…" : "Save check-in"}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}

function SaveAsTemplate({ sessionId, defaultName }: { sessionId: number; defaultName: string }) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState(defaultName);
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setOpen(false);
    setStatus(null);
    setError(null);
    setName(defaultName);
  }, [sessionId, defaultName]);

  async function save(e: FormEvent) {
    e.preventDefault();
    setSaving(true);
    setError(null);
    try {
      const t = await saveSessionAsTemplate(sessionId, name.trim() ? { name: name.trim() } : {});
      setStatus('Saved as template "' + t.name + '"');
      setOpen(false);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setSaving(false);
    }
  }

  if (!open) {
    return (
      <div className="save-template">
        <button type="button" className="btn small" onClick={() => setOpen(true)}>
          Save as Template
        </button>
        {status && <span className="muted small">{status}</span>}
      </div>
    );
  }
  return (
    <form className="save-template" onSubmit={save}>
      <input
        className="input"
        value={name}
        onChange={(e) => setName(e.target.value)}
        placeholder="Template name"
        aria-label="Template name"
        autoFocus
      />
      <button type="submit" className="btn small primary" disabled={saving}>
        {saving ? "Saving…" : "Save"}
      </button>
      <button type="button" className="btn small" onClick={() => setOpen(false)}>
        Cancel
      </button>
      {error && <span className="error-text">{error}</span>}
    </form>
  );
}

// ---------------------------------------------------------------------------
// Archive session: compact inline confirm when empty, warning modal when it has data
// ---------------------------------------------------------------------------

interface SessionDataSummary {
  exercises: number;
  loggedSets: number;
  hasNotes: boolean;
  hasData: boolean;
}

function summarizeSessionData(detail: SessionDetail): SessionDataSummary {
  const blocks = detail.blocks ?? [];
  const loggedSets = blocks.reduce(
    (sum, b) =>
      sum +
      (b.sets ?? []).filter(
        (x) => x.weight !== null || x.reps !== null || x.completed || (x.notes !== null && x.notes.trim() !== ""),
      ).length,
    0,
  );
  const hasNotes =
    Boolean(detail.notes?.trim()) || blocks.some((b) => Boolean(b.notes?.trim()));
  return { exercises: blocks.length, loggedSets, hasNotes, hasData: loggedSets > 0 || hasNotes };
}

function plural(n: number, word: string): string {
  return n + " " + word + (n === 1 ? "" : "s");
}

function hasSessionLoggedData(session: SessionDetail): boolean {
  const blocks = session.blocks ?? [];
  const hasBlockData = blocks.some((b) => {
    if (b.notes?.trim()) return true;
    return (b.sets ?? []).some(
      (s) =>
        s.weight != null ||
        s.reps != null ||
        s.completed ||
        Boolean(s.notes?.trim()),
    );
  });
  if (hasBlockData) return true;
  return Boolean(
    session.notes?.trim() ||
      session.readiness_sleep != null ||
      session.readiness_energy != null ||
      session.readiness_stress != null ||
      session.readiness_mood != null ||
      session.goal ||
      session.post_rpe != null ||
      session.post_feeling != null ||
      session.duration_seconds != null ||
      session.finished_at,
  );
}

function MoveSessionToTodayButton({
  session,
  onMoved,
}: {
  session: SessionDetail;
  onMoved: (updated: SessionSummary) => Promise<void>;
}) {
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [stage, setStage] = useState<"data" | "mode">("mode");
  const [asFresh, setAsFresh] = useState(false);
  const [targetDate, setTargetDate] = useState(todayIso());
  const [busy, setBusy] = useState<"move" | "copy" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const fromLabel = formatShortDate(session.session_date);
  const hasLoggedData = hasSessionLoggedData(session);

  useEffect(() => {
    if (!confirmOpen) return;
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape" && !busy) setConfirmOpen(false);
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [confirmOpen, busy]);

  function openDialog() {
    setError(null);
    setAsFresh(false);
    setTargetDate(todayIso());
    setStage(hasLoggedData ? "data" : "mode");
    setConfirmOpen(true);
  }

  function closeDialog() {
    if (busy) return;
    setConfirmOpen(false);
    setStage("mode");
    setError(null);
  }

  async function execute(choice: "move" | "copy") {
    if (!targetDate || targetDate === session.session_date) {
      setError("Pick a different date.");
      return;
    }
    setBusy(choice);
    setError(null);
    const alreadyMarked = /\s+·\s+(?:moved|copied) from .*$/i.test(session.title);
    const verb = choice === "copy" ? "copied" : "moved";
    const nextTitle = alreadyMarked ? session.title : `${session.title} · ${verb} from ${fromLabel}`;
    try {
      if (choice === "copy") {
        const created = await copySession(session.id, {
          title: nextTitle,
          session_date: targetDate,
          as_fresh: asFresh,
        });
        setConfirmOpen(false);
        await onMoved(created);
      } else {
        if (asFresh) await resetSession(session.id);
        const updated = await updateSession(session.id, {
          session_date: targetDate,
          title: nextTitle,
        });
        setConfirmOpen(false);
        await onMoved(updated);
      }
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(null);
    }
  }

  return (
    <>
      <button
        type="button"
        className="btn small"
        onClick={openDialog}
        title="Move or copy this session to another date"
      >
        ↪ Move / copy
      </button>
      {confirmOpen &&
        createPortal(
          <div className="modal-backdrop" role="presentation" onClick={closeDialog}>
            <div
              className="card modal post-workout-modal"
              role="alertdialog"
              aria-modal="true"
              aria-label="Move or copy session to another date"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="modal-head">
                <h3>
                  {stage === "data"
                    ? "↪ Keep Logged Data?"
                    : "↪ Move or Copy Session?"}
                </h3>
                <button
                  type="button"
                  className="btn icon"
                  disabled={busy !== null}
                  onClick={closeDialog}
                  aria-label="Close"
                >
                  ✕
                </button>
              </div>

              {stage === "data" ? (
                <>
                  <p className="small">
                    <strong>{session.title}</strong> on <strong>{fromLabel}</strong> has logged
                    data. Keep it, or start fresh with the same exercises?
                  </p>
                  <div className="survey-actions">
                    <button
                      type="button"
                      className="btn primary"
                      onClick={() => {
                        setAsFresh(false);
                        setStage("mode");
                      }}
                    >
                      Keep data
                    </button>
                    <button
                      type="button"
                      className="btn"
                      onClick={() => {
                        setAsFresh(true);
                        setStage("mode");
                      }}
                    >
                      Discard data (fresh)
                    </button>
                    <button type="button" className="btn" onClick={closeDialog}>
                      Cancel
                    </button>
                  </div>
                </>
              ) : (
                <>
                  <p className="small">
                    <strong>{session.title}</strong> is on <strong>{fromLabel}</strong>.{" "}
                    {asFresh
                      ? "Logged data will be cleared."
                      : "Logged data will be kept."}{" "}
                    The destination day's existing sessions stay untouched.
                  </p>
                  <div className="move-date-row">
                    <label className="small" htmlFor="move-session-date">
                      Move/copy to date
                    </label>
                    <input
                      id="move-session-date"
                      type="date"
                      value={targetDate}
                      onChange={(e) => {
                        setError(null);
                        setTargetDate(e.target.value);
                      }}
                    />
                    <button
                      type="button"
                      className="btn small"
                      onClick={() => {
                        setError(null);
                        setTargetDate(todayIso());
                      }}
                    >
                      Today
                    </button>
                  </div>
                  {targetDate === session.session_date && (
                    <p className="small muted">Pick a different date than {fromLabel}.</p>
                  )}
                  {error && <p className="error-text">{error}</p>}
                  <div className="survey-actions">
                    <button
                      type="button"
                      className="btn primary"
                      disabled={busy !== null || !targetDate || targetDate === session.session_date}
                      onClick={() => void execute("move")}
                    >
                      {busy === "move"
                        ? "Moving…"
                        : `Move to ${targetDate ? formatShortDate(targetDate) : "date"}`}
                    </button>
                    <button
                      type="button"
                      className="btn"
                      disabled={busy !== null || !targetDate || targetDate === session.session_date}
                      onClick={() => void execute("copy")}
                    >
                      {busy === "copy"
                        ? "Copying…"
                        : `Copy to ${targetDate ? formatShortDate(targetDate) : "date"} (keep original)`}
                    </button>
                    {hasLoggedData && (
                      <button
                        type="button"
                        className="btn"
                        disabled={busy !== null}
                        onClick={() => {
                          setError(null);
                          setStage("data");
                        }}
                      >
                        ← Back
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn"
                      disabled={busy !== null}
                      onClick={closeDialog}
                    >
                      Cancel
                    </button>
                  </div>
                </>
              )}
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}

function ResetSessionButton({
  session,
  onReset,
}: {
  session: SessionDetail;
  onReset: () => Promise<void>;
}) {
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [resetting, setResetting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const completedCount = (session.blocks ?? []).reduce(
    (n, b) => n + (b.sets ?? []).filter((s) => s.completed).length,
    0,
  );

  async function handleReset() {
    setResetting(true);
    setError(null);
    try {
      await resetSession(session.id);
      setConfirmOpen(false);
      await onReset();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setResetting(false);
    }
  }

  return (
    <>
      <button
        type="button"
        className="btn small"
        onClick={() => {
          setError(null);
          setConfirmOpen(true);
        }}
        title="Hard-reset all logged sets, notes, and checkout for this session"
      >
        ↺ Reset
      </button>
      {confirmOpen &&
        createPortal(
          <div className="modal-backdrop" role="presentation" onClick={() => !resetting && setConfirmOpen(false)}>
            <div
              className="card modal post-workout-modal"
              role="alertdialog"
              aria-modal="true"
              aria-label="Confirm hard reset session"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="modal-head">
                <h3>⚠️ Hard Reset Session?</h3>
                <button
                  type="button"
                  className="btn icon"
                  disabled={resetting}
                  onClick={() => setConfirmOpen(false)}
                  aria-label="Close"
                >
                  ✕
                </button>
              </div>
              <p className="small">
                This will permanently clear all logged <strong>weights, reps, checkmarks, set types, notes, check-in, and finish summary</strong> for{" "}
                <strong>{session.title}</strong>.
              </p>
              <p className="small muted">
                Your exercise list and empty set rows will stay intact so you can start the workout fresh.
                {completedCount > 0 && ` (${completedCount} completed set${completedCount === 1 ? "" : "s"} will be cleared.)`}
              </p>
              {error && <p className="error-text">{error}</p>}
              <div className="survey-actions">
                <button
                  type="button"
                  className="btn danger"
                  disabled={resetting}
                  onClick={() => void handleReset()}
                >
                  {resetting ? "Resetting…" : "Yes, Hard Reset"}
                </button>
                <button
                  type="button"
                  className="btn"
                  disabled={resetting}
                  onClick={() => setConfirmOpen(false)}
                >
                  Cancel
                </button>
              </div>
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}

function DeleteSessionButton({
  session,
  onDelete,
  compact = false,
}: {
  session: SessionSummary;
  onDelete: (s: SessionSummary) => Promise<void>;
  compact?: boolean;
}) {
  const [checking, setChecking] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [warning, setWarning] = useState<SessionDataSummary | null>(null);
  const [archiving, setArchiving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function begin() {
    setChecking(true);
    setError(null);
    try {
      const summary = summarizeSessionData(await getSession(session.id));
      if (summary.hasData) setWarning(summary);
      else setConfirming(true);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setChecking(false);
    }
  }

  async function confirm() {
    setArchiving(true);
    setError(null);
    try {
      await onDelete(session);
      // On success this control usually unmounts with the session.
      setConfirming(false);
      setWarning(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setArchiving(false);
    }
  }

  return (
    <span className={"delete-session" + (compact ? " compact" : "")}>
      {!confirming ? (
        <button
          type="button"
          className={compact ? "btn icon subtle delete-x" : "btn small danger-outline"}
          disabled={checking}
          onClick={(e) => {
            e.stopPropagation();
            void begin();
          }}
          aria-label={"Archive session " + session.title}
          title="Archive session"
        >
          {compact ? "×" : "Archive"}
        </button>
      ) : (
        <span className="delete-confirm" role="group" aria-label="Confirm archive session">
          <span className="delete-confirm-label">Archive?</span>
          <span className="delete-confirm-actions">
            <button
              type="button"
              className="btn icon-confirm danger"
              disabled={archiving}
              aria-label="Confirm archive"
              title="Yes, archive"
              onClick={(e) => {
                e.stopPropagation();
                void confirm();
              }}
            >
              {archiving ? "…" : "✓"}
            </button>
            <button
              type="button"
              className="btn icon-confirm"
              disabled={archiving}
              aria-label="Cancel archive"
              title="Cancel"
              onClick={(e) => {
                e.stopPropagation();
                setConfirming(false);
                setError(null);
              }}
            >
              ✕
            </button>
          </span>
        </span>
      )}
      {error && !warning && <span className="error-text small">{error}</span>}
      {warning && (
        <ArchiveWarningModal
          session={session}
          summary={warning}
          archiving={archiving}
          error={error}
          onArchive={() => void confirm()}
          onKeep={() => {
            if (!archiving) {
              setWarning(null);
              setError(null);
            }
          }}
        />
      )}
    </span>
  );
}

function ArchiveWarningModal({
  session,
  summary,
  archiving,
  error,
  onArchive,
  onKeep,
}: {
  session: SessionSummary;
  summary: SessionDataSummary;
  archiving: boolean;
  error: string | null;
  onArchive: () => void;
  onKeep: () => void;
}) {
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if (e.key === "Escape") onKeep();
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [onKeep]);

  const parts = [plural(summary.exercises, "exercise")];
  if (summary.loggedSets > 0) parts.push(plural(summary.loggedSets, "logged set"));
  if (summary.hasNotes) parts.push("notes");
  const inside =
    parts.length > 1 ? parts.slice(0, -1).join(", ") + ", and " + parts[parts.length - 1] : parts[0];

  return (
    <div
      className="wizard-overlay"
      role="dialog"
      aria-modal="true"
      aria-label={"Archive " + session.title}
      onClick={(e) => {
        e.stopPropagation();
        if (e.target === e.currentTarget) onKeep();
      }}
    >
      <div className="card wizard archive-warning">
        <h2>Archive “{session.title}”?</h2>
        <p>This session has logged workout data ({inside}).</p>
        <p className="muted">
          It will be archived—not permanently deleted—and hidden from your calendar and history. You can
          restore it anytime from Archived sessions.
        </p>
        {error && <p className="error-text">{error}</p>}
        <div className="wizard-footer">
          <span className="grow" />
          <button type="button" className="btn" onClick={onKeep} disabled={archiving} autoFocus>
            Keep Session
          </button>
          <button type="button" className="btn danger" onClick={onArchive} disabled={archiving}>
            {archiving ? "Archiving…" : "Archive Session"}
          </button>
        </div>
      </div>
    </div>
  );
}


const INTAKE_KIND_LABELS: Record<IntakeFormKind, string> = {
  intake: "Intake",
  parq: "PAR-Q",
  waiver: "Waiver",
  consent: "Consent",
  custom: "Custom",
};

const INTAKE_QUESTION_TYPES: { value: IntakeQuestionType; label: string }[] = [
  { value: "text", label: "Short text" },
  { value: "textarea", label: "Long text" },
  { value: "yes_no", label: "Yes / No" },
  { value: "single_choice", label: "Single choice" },
  { value: "multi_choice", label: "Multiple choice" },
  { value: "checkbox", label: "Checkbox" },
  { value: "signature", label: "Signature" },
  { value: "date", label: "Date" },
  { value: "number", label: "Number" },
];

type IntakeQuestionDraft = {
  label: string;
  question_type: IntakeQuestionType;
  options: string;
  required: boolean;
  help_text: string;
};

function emptyIntakeQuestion(): IntakeQuestionDraft {
  return { label: "", question_type: "text", options: "", required: false, help_text: "" };
}

function intakeStatusBadge(status: string) {
  if (status === "reviewed") return <span className="badge reviewed-badge">Reviewed</span>;
  if (status === "submitted") return <span className="badge unreviewed">Submitted</span>;
  return <span className="badge">Pending</span>;
}

function IntakeAnswerValue({
  question,
  value,
  onChange,
  disabled,
}: {
  question: IntakeQuestion;
  value: string;
  onChange: (value: string) => void;
  disabled: boolean;
}) {
  const opts = question.options
    .split(/\r?\n/)
    .map((o) => o.trim())
    .filter(Boolean);
  switch (question.question_type) {
    case "textarea":
      return (
        <textarea
          className="input exercise-textarea"
          value={value}
          disabled={disabled}
          onChange={(e) => onChange(e.target.value)}
        />
      );
    case "yes_no":
      return (
        <select className="input" value={value} disabled={disabled} onChange={(e) => onChange(e.target.value)}>
          <option value="">Select…</option>
          <option value="Yes">Yes</option>
          <option value="No">No</option>
        </select>
      );
    case "single_choice":
      return (
        <select className="input" value={value} disabled={disabled} onChange={(e) => onChange(e.target.value)}>
          <option value="">Select…</option>
          {opts.map((o) => (
            <option key={o} value={o}>{o}</option>
          ))}
        </select>
      );
    case "multi_choice": {
      const selected = value ? value.split("\n").filter(Boolean) : [];
      return (
        <div className="intake-multi">
          {opts.map((o) => (
            <label key={o} className="intake-choice">
              <input
                type="checkbox"
                checked={selected.includes(o)}
                disabled={disabled}
                onChange={(e) => {
                  const next = e.target.checked ? [...selected, o] : selected.filter((x) => x !== o);
                  onChange(next.join("\n"));
                }}
              />
              <span>{o}</span>
            </label>
          ))}
        </div>
      );
    }
    case "checkbox":
      return (
        <label className="intake-choice">
          <input
            type="checkbox"
            checked={value === "Yes"}
            disabled={disabled}
            onChange={(e) => onChange(e.target.checked ? "Yes" : "")}
          />
          <span>{question.label}</span>
        </label>
      );
    case "date":
      return (
        <input className="input" type="date" value={value} disabled={disabled} onChange={(e) => onChange(e.target.value)} />
      );
    case "number":
      return (
        <input className="input" type="number" value={value} disabled={disabled} onChange={(e) => onChange(e.target.value)} />
      );
    case "signature":
      return (
        <input
          className="input intake-signature"
          value={value}
          disabled={disabled}
          placeholder="Type your full name"
          onChange={(e) => onChange(e.target.value)}
        />
      );
    default:
      return (
        <input className="input" value={value} disabled={disabled} onChange={(e) => onChange(e.target.value)} />
      );
  }
}

function IntakeScreen({
  isCoach,
  workspaceId,
}: {
  isCoach: boolean;
  workspaceId: number | null;
}) {
  const [forms, setForms] = useState<IntakeForm[]>([]);
  const [assignments, setAssignments] = useState<IntakeAssignmentSummary[]>([]);
  const [clients, setClients] = useState<RosterClient[]>([]);
  const [tab, setTab] = usePersistedTab(
    `gymnote:intake-tab:v1:${isCoach ? "coach" : "client"}:${workspaceId ?? 0}`,
    "forms",
    ["forms", "assignments"] as const,
  );
  const [statusFilter, setStatusFilter] = useState<"all" | "pending" | "submitted" | "reviewed">("all");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [message, setMessage] = useState<string | null>(null);

  const [editingForm, setEditingForm] = useState<IntakeForm | "new" | null>(null);
  const [formName, setFormName] = useState("");
  const [formKind, setFormKind] = useState<IntakeFormKind>("custom");
  const [formDescription, setFormDescription] = useState("");
  const [questionDrafts, setQuestionDrafts] = useState<IntakeQuestionDraft[]>([emptyIntakeQuestion()]);
  const [questionsLocked, setQuestionsLocked] = useState(false);
  const [saving, setSaving] = useState(false);

  const [assignForm, setAssignForm] = useState<IntakeForm | null>(null);
  const [assignSelected, setAssignSelected] = useState<number[]>([]);
  const [assignDue, setAssignDue] = useState("");
  const [assignError, setAssignError] = useState<unknown>(null);
  const [assigning, setAssigning] = useState(false);

  const [detail, setDetail] = useState<IntakeAssignmentDetail | null>(null);
  const [answers, setAnswers] = useState<Record<number, string>>({});
  const [reviewNote, setReviewNote] = useState("");
  const [detailError, setDetailError] = useState<unknown>(null);
  const [detailSaving, setDetailSaving] = useState(false);

  const load = useCallback(async () => {
    try {
      setError(null);
      if (isCoach && workspaceId != null) {
        const [formRows, assignmentRows, clientRows] = await Promise.all([
          listIntakeForms(workspaceId),
          listIntakeAssignments({ workspace_id: workspaceId }),
          getWorkspaceClients(workspaceId).catch(() => []),
        ]);
        setForms(Array.isArray(formRows) ? formRows : []);
        setAssignments(Array.isArray(assignmentRows) ? assignmentRows : []);
        setClients((Array.isArray(clientRows) ? clientRows : []).filter((c) => c.status === "active"));
      } else if (!isCoach) {
        const rows = await listIntakeAssignments();
        setAssignments(Array.isArray(rows) ? rows : []);
        setForms([]);
      }
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, [isCoach, workspaceId]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (!detail) return;
    const next: Record<number, string> = {};
    for (const a of detail.answers ?? []) next[a.question_id] = a.answer;
    setAnswers(next);
    setReviewNote(detail.assignment.coach_note ?? "");
    setDetailError(null);
  }, [detail]);

  function startNewForm() {
    setEditingForm("new");
    setFormName("");
    setFormKind("custom");
    setFormDescription("");
    setQuestionDrafts([emptyIntakeQuestion()]);
    setQuestionsLocked(false);
    setError(null);
    setMessage(null);
  }

  function startEditForm(form: IntakeForm) {
    setEditingForm(form);
    setFormName(form.name);
    setFormKind(form.kind);
    setFormDescription(form.description ?? "");
    setQuestionDrafts(
      (form.questions ?? []).map((q) => ({
        label: q.label,
        question_type: q.question_type,
        options: q.options ?? "",
        required: q.required,
        help_text: q.help_text ?? "",
      })),
    );
    setQuestionsLocked(form.assigned_count > 0);
    setError(null);
    setMessage(null);
  }

  async function saveForm(e: FormEvent) {
    e.preventDefault();
    if (workspaceId == null || !formName.trim() || editingForm === null) return;
    setSaving(true);
    setError(null);
    try {
      const questions: IntakeQuestionInput[] = questionDrafts
        .filter((q) => q.label.trim())
        .map((q) => ({
          label: q.label.trim(),
          question_type: q.question_type,
          options: q.options.trim(),
          required: q.required,
          help_text: q.help_text.trim(),
        }));
      if (editingForm === "new") {
        const created = await createIntakeForm({
          workspace_id: workspaceId,
          name: formName.trim(),
          kind: formKind,
          description: formDescription.trim(),
          questions,
        });
        setMessage(`Created "${created.name}"`);
      } else {
        await updateIntakeForm(editingForm.id, {
          name: formName.trim(),
          kind: formKind,
          description: formDescription.trim(),
          ...(questionsLocked ? {} : { questions }),
        });
        setMessage(`Saved "${formName.trim()}"`);
      }
      setEditingForm(null);
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setSaving(false);
    }
  }

  async function removeForm(form: IntakeForm) {
    if (!window.confirm(`Archive "${form.name}"? Existing assignments are kept.`)) return;
    try {
      await deleteIntakeForm(form.id);
      setMessage(`Archived "${form.name}"`);
      await load();
    } catch (err) {
      setError(err);
    }
  }

  async function submitAssign(e: FormEvent) {
    e.preventDefault();
    if (!assignForm || assignSelected.length === 0) {
      setAssignError(new Error("Select at least one client."));
      return;
    }
    setAssigning(true);
    setAssignError(null);
    try {
      const res = await assignIntakeForm(assignForm.id, {
        client_ids: assignSelected,
        workspace_id: workspaceId ?? undefined,
        ...(assignDue ? { due_date: assignDue } : {}),
      });
      setAssignForm(null);
      setAssignSelected([]);
      setAssignDue("");
      setMessage(
        `Assigned "${assignForm.name}": ${res.assignments_created} sent` +
          (res.assignments_skipped > 0 ? `, ${res.assignments_skipped} already active.` : "."),
      );
      await load();
    } catch (err) {
      setAssignError(err);
    } finally {
      setAssigning(false);
    }
  }

  async function openDetail(id: number) {
    setDetailError(null);
    try {
      const d = await getIntakeAssignment(id);
      setDetail(d);
    } catch (err) {
      setError(err);
    }
  }

  async function submitAnswers(e: FormEvent) {
    e.preventDefault();
    if (!detail) return;
    setDetailSaving(true);
    setDetailError(null);
    try {
      const missing = detail.form.questions.find(
        (q) => q.required && !(answers[q.id] ?? "").trim(),
      );
      if (missing) {
        setDetailError(new Error(`Please answer: ${missing.label}`));
        return;
      }
      const updated = await submitIntakeAssignment(
        detail.assignment.id,
        detail.form.questions.map((q) => ({ question_id: q.id, answer: (answers[q.id] ?? "").trim() })),
      );
      setDetail(updated);
      setMessage(`Submitted "${detail.form.name}"`);
      await load();
    } catch (err) {
      setDetailError(err);
    } finally {
      setDetailSaving(false);
    }
  }

  async function saveReview(e: FormEvent) {
    e.preventDefault();
    if (!detail) return;
    setDetailSaving(true);
    setDetailError(null);
    try {
      const updated = await reviewIntakeAssignment(detail.assignment.id, reviewNote.trim());
      setDetail(updated);
      setMessage(`Reviewed "${detail.form.name}"`);
      await load();
    } catch (err) {
      setDetailError(err);
    } finally {
      setDetailSaving(false);
    }
  }

  const filteredAssignments =
    statusFilter === "all" ? assignments : assignments.filter((a) => a.status === statusFilter);

  if (!isCoach && workspaceId == null) {
    // Client view does not require an active coach workspace id.
  }

  if (isCoach && workspaceId == null) {
    return <p className="muted">Select a coaching workspace to manage intake forms.</p>;
  }

  const answerFor = (questionId: number) => answers[questionId] ?? "";

  return (
    <section className="screen intake-screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Forms</h2>
        {isCoach && (
          <div className="coach-link-actions">
            <button type="button" className="btn primary" onClick={startNewForm}>
              + New form
            </button>
          </div>
        )}
      </div>

      {isCoach && (
        <div className="filter-pills" role="tablist" aria-label="Intake sections">
          <button
            type="button"
            role="tab"
            aria-selected={tab === "forms"}
            className={"pill" + (tab === "forms" ? " active" : "")}
            onClick={() => setTab("forms")}
          >
            Form templates
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === "assignments"}
            className={"pill" + (tab === "assignments" ? " active" : "")}
            onClick={() => setTab("assignments")}
          >
            Assigned
          </button>
        </div>
      )}

      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {message && <p className="auth-ok">{message}</p>}
      {loading && <p className="muted">Loading forms…</p>}

      {isCoach && tab === "forms" && (
        <>
          {!loading && forms.length === 0 && (
            <div className="card">
              <p className="muted" style={{ margin: 0 }}>
                No intake forms yet. Create one or start with the starter set.
              </p>
            </div>
          )}
          <ul className="program-grid">
            {forms.map((f) => (
              <li key={f.id} className="card program-card intake-card">
                <div className="program-card-head">
                  <strong>{f.name}</strong>
                  <div className="program-card-badges">
                    <span className="badge goal">{INTAKE_KIND_LABELS[f.kind] ?? f.kind}</span>
                    <span className="badge">{f.questions.length} question{f.questions.length === 1 ? "" : "s"}</span>
                  </div>
                </div>
                {f.description && <p className="small program-card-desc">{f.description}</p>}
                <div className="program-card-foot">
                  <span>
                    {f.assigned_count > 0
                      ? `${f.assigned_count} assigned · ${f.pending_count} pending`
                      : "Not assigned yet"}
                  </span>
                  <span className="intake-card-actions">
                    <button
                      type="button"
                      className="btn small primary"
                      onClick={() => {
                        setAssignForm(f);
                        setAssignSelected([]);
                        setAssignDue("");
                        setAssignError(null);
                      }}
                    >
                      Assign
                    </button>
                    <button type="button" className="btn small" onClick={() => startEditForm(f)}>
                      Edit
                    </button>
                    <button type="button" className="btn small danger-outline" onClick={() => void removeForm(f)}>
                      Archive
                    </button>
                  </span>
                </div>
              </li>
            ))}
          </ul>
        </>
      )}

      {((isCoach && tab === "assignments") || !isCoach) && (
        <>
          {isCoach && (
            <div className="filter-pills intake-filters">
              {(["all", "pending", "submitted", "reviewed"] as const).map((st) => (
                <button
                  key={st}
                  type="button"
                  className={"pill" + (statusFilter === st ? " active" : "")}
                  onClick={() => setStatusFilter(st)}
                >
                  {st === "all" ? "All" : st.charAt(0).toUpperCase() + st.slice(1)}
                </button>
              ))}
            </div>
          )}
          {!loading && filteredAssignments.length === 0 && (
            <div className="card">
              <p className="muted" style={{ margin: 0 }}>
                {isCoach ? "No assigned forms yet." : "No forms assigned to you."}
              </p>
            </div>
          )}
          <ul className="intake-assignment-list">
            {filteredAssignments.map((a) => (
              <li key={a.id} className="card intake-assignment-row">
                <button type="button" className="intake-assignment-open" onClick={() => void openDetail(a.id)}>
                  <span className="intake-assignment-main">
                    <strong>{a.form_name}</strong>
                    <span className="muted small">
                      {INTAKE_KIND_LABELS[a.form_kind] ?? a.form_kind}
                      {isCoach ? ` · ${a.client_name}` : ""}
                      {a.due_date ? ` · Due ${formatShortDate(a.due_date)}` : ""}
                    </span>
                  </span>
                  <span className="intake-assignment-meta">
                    {intakeStatusBadge(a.status)}
                    <span className="muted small">
                      {a.answered_count}/{a.question_count} answered
                    </span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </>
      )}

      {editingForm !== null && (
        <div className="modal-backdrop" role="presentation" onClick={() => setEditingForm(null)}>
          <div
            className="card modal program-modal"
            role="dialog"
            aria-modal="true"
            aria-label={editingForm === "new" ? "New intake form" : "Edit intake form"}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-head">
              <h3>{editingForm === "new" ? "New intake form" : "Edit intake form"}</h3>
              <button type="button" className="btn icon" onClick={() => setEditingForm(null)} aria-label="Close form editor">
                ✕
              </button>
            </div>
            <form className="assignment-form" onSubmit={(e) => void saveForm(e)}>
              <div className="exercise-form-grid">
                <label className="small">
                  Name
                  <input className="input" value={formName} onChange={(e) => setFormName(e.target.value)} required />
                </label>
                <label className="small">
                  Type
                  <select className="input" value={formKind} onChange={(e) => setFormKind(e.target.value as IntakeFormKind)}>
                    {Object.entries(INTAKE_KIND_LABELS).map(([value, label]) => (
                      <option key={value} value={value}>{label}</option>
                    ))}
                  </select>
                </label>
                <label className="small wide">
                  Description
                  <textarea
                    className="input exercise-textarea"
                    value={formDescription}
                    onChange={(e) => setFormDescription(e.target.value)}
                    placeholder="Shown to the client before they fill the form."
                  />
                </label>
              </div>
              {questionsLocked && (
                <p className="muted small" style={{ margin: 0 }}>
                  Questions are locked because this form has already been assigned. Duplicate it to change questions.
                </p>
              )}
              <div className="intake-question-editor">
                {questionDrafts.map((q, idx) => (
                  <div key={idx} className="program-block-card">
                    <div className="program-block-exercise">
                      <span className="muted small">Question #{idx + 1}</span>
                      <span className="program-block-move">
                        <button
                          type="button"
                          className="btn icon"
                          disabled={questionsLocked}
                          onClick={() => setQuestionDrafts((cur) => cur.filter((_, i) => i !== idx))}
                          aria-label="Remove question"
                        >
                          ✕
                        </button>
                      </span>
                    </div>
                    <div className="program-block-fields">
                      <label className="small">
                        Question
                        <input
                          className="input"
                          value={q.label}
                          disabled={questionsLocked}
                          onChange={(e) =>
                            setQuestionDrafts((cur) => cur.map((x, i) => (i === idx ? { ...x, label: e.target.value } : x)))
                          }
                        />
                      </label>
                      <label className="small">
                        Type
                        <select
                          className="input"
                          value={q.question_type}
                          disabled={questionsLocked}
                          onChange={(e) =>
                            setQuestionDrafts((cur) =>
                              cur.map((x, i) => (i === idx ? { ...x, question_type: e.target.value as IntakeQuestionType } : x)),
                            )
                          }
                        >
                          {INTAKE_QUESTION_TYPES.map((qt) => (
                            <option key={qt.value} value={qt.value}>{qt.label}</option>
                          ))}
                        </select>
                      </label>
                      <label className="small">
                        Required
                        <input
                          type="checkbox"
                          checked={q.required}
                          disabled={questionsLocked}
                          onChange={(e) =>
                            setQuestionDrafts((cur) => cur.map((x, i) => (i === idx ? { ...x, required: e.target.checked } : x)))
                          }
                        />
                      </label>
                      {(q.question_type === "single_choice" || q.question_type === "multi_choice") && (
                        <label className="small">
                          Options (one per line)
                          <textarea
                            className="input exercise-textarea"
                            value={q.options}
                            disabled={questionsLocked}
                            onChange={(e) =>
                              setQuestionDrafts((cur) => cur.map((x, i) => (i === idx ? { ...x, options: e.target.value } : x)))
                            }
                          />
                        </label>
                      )}
                      <label className="small program-block-notes">
                        Helper text
                        <input
                          className="input"
                          value={q.help_text}
                          disabled={questionsLocked}
                          onChange={(e) =>
                            setQuestionDrafts((cur) => cur.map((x, i) => (i === idx ? { ...x, help_text: e.target.value } : x)))
                          }
                        />
                      </label>
                    </div>
                  </div>
                ))}
              </div>
              <div className="survey-actions">
                <button
                  type="button"
                  className="btn small"
                  disabled={questionsLocked}
                  onClick={() => setQuestionDrafts((cur) => [...cur, emptyIntakeQuestion()])}
                >
                  + Add question
                </button>
                <button type="submit" className="btn primary" disabled={saving}>
                  {saving ? "Saving…" : "Save form"}
                </button>
                <button type="button" className="btn" onClick={() => setEditingForm(null)}>Cancel</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {assignForm && (
        <div className="modal-backdrop" role="presentation" onClick={() => setAssignForm(null)}>
          <div
            className="card modal program-modal"
            role="dialog"
            aria-modal="true"
            aria-label={`Assign ${assignForm.name}`}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-head">
              <h3>Assign “{assignForm.name}”</h3>
              <button type="button" className="btn icon" onClick={() => setAssignForm(null)} aria-label="Close assign modal">
                ✕
              </button>
            </div>
            <form className="assignment-form" onSubmit={(e) => void submitAssign(e)}>
              <div>
                <span className="small muted">Clients</span>
                <div className="program-client-picker">
                  {clients.map((c) => (
                    <label key={c.id} className="intake-choice">
                      <input
                        type="checkbox"
                        checked={assignSelected.includes(c.id)}
                        onChange={(e) =>
                          setAssignSelected((cur) =>
                            e.target.checked ? [...cur, c.id] : cur.filter((x) => x !== c.id),
                          )
                        }
                      />
                      <span>{c.name}</span>
                    </label>
                  ))}
                </div>
              </div>
              <label className="small">
                Due date (optional)
                <input className="input" type="date" value={assignDue} onChange={(e) => setAssignDue(e.target.value)} />
              </label>
              {assignError !== null && <p className="error-text">{errorMessage(assignError)}</p>}
              <div className="survey-actions">
                <button type="submit" className="btn primary" disabled={assigning}>
                  {assigning ? "Assigning…" : "Assign form"}
                </button>
                <button type="button" className="btn" onClick={() => setAssignForm(null)}>Cancel</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {detail && (
        <div className="modal-backdrop" role="presentation" onClick={() => setDetail(null)}>
          <div
            className="card modal program-modal"
            role="dialog"
            aria-modal="true"
            aria-label={`${detail.assignment.form_name} — ${detail.assignment.client_name}`}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-head">
              <div>
                <h3>{detail.assignment.form_name}</h3>
                <p className="muted small" style={{ margin: 0 }}>
                  {isCoach ? detail.assignment.client_name : `Assigned ${formatShortDate(detail.assignment.assigned_at.slice(0, 10))}`}
                  {detail.assignment.due_date ? ` · Due ${formatShortDate(detail.assignment.due_date)}` : ""}
                </p>
              </div>
              <button type="button" className="btn icon" onClick={() => setDetail(null)} aria-label="Close form detail">
                ✕
              </button>
            </div>
            <div className="exercise-detail-tags">
              {intakeStatusBadge(detail.assignment.status)}
              <span className="badge">{INTAKE_KIND_LABELS[detail.form.kind] ?? detail.form.kind}</span>
            </div>
            {detail.form.description && (
              <p className="small muted" style={{ margin: 0 }}>{detail.form.description}</p>
            )}

            <form
              className="assignment-form"
              onSubmit={(e) => void (isCoach ? saveReview(e) : submitAnswers(e))}
            >
              <div className="intake-question-list">
                {detail.form.questions.map((q) => {
                  const value = answerFor(q.id);
                  const readOnly = isCoach || detail.assignment.status !== "pending";
                  if (q.question_type === "checkbox") {
                    return (
                      <div key={q.id} className="intake-question">
                        <IntakeAnswerValue
                          question={q}
                          value={value}
                          disabled={readOnly}
                          onChange={(v) => setAnswers((cur) => ({ ...cur, [q.id]: v }))}
                        />
                      </div>
                    );
                  }
                  return (
                    <div key={q.id} className="intake-question">
                      <label className="small">
                        <span>
                          {q.label}
                          {q.required && <span className="muted"> *</span>}
                        </span>
                        {q.help_text && <span className="muted small">{q.help_text}</span>}
                      </label>
                      {readOnly ? (
                        <p className="intake-answer-readonly">
                          {value
                            ? q.question_type === "multi_choice"
                              ? value.split("\n").filter(Boolean).join(", ")
                              : value
                            : "—"}
                        </p>
                      ) : (
                        <IntakeAnswerValue
                          question={q}
                          value={value}
                          disabled={readOnly}
                          onChange={(v) => setAnswers((cur) => ({ ...cur, [q.id]: v }))}
                        />
                      )}
                    </div>
                  );
                })}
              </div>

              {isCoach && detail.assignment.status !== "pending" && (
                <label className="small">
                  Coach note
                  <textarea
                    className="input exercise-textarea"
                    value={reviewNote}
                    onChange={(e) => setReviewNote(e.target.value)}
                    placeholder="Optional note saved with this review."
                  />
                </label>
              )}
              {detailError !== null && <p className="error-text">{errorMessage(detailError)}</p>}

              <div className="survey-actions">
                {isCoach ? (
                  detail.assignment.status === "pending" ? (
                    <span className="muted small">Waiting for the client to submit.</span>
                  ) : (
                    <button type="submit" className="btn primary" disabled={detailSaving}>
                      {detailSaving ? "Saving…" : detail.assignment.status === "reviewed" ? "Update review" : "Mark reviewed"}
                    </button>
                  )
                ) : detail.assignment.status === "pending" ? (
                  <button type="submit" className="btn primary" disabled={detailSaving}>
                    {detailSaving ? "Submitting…" : "Submit form"}
                  </button>
                ) : (
                  <span className="muted small">
                    {detail.assignment.status === "reviewed"
                      ? detail.assignment.reviewed_at
                        ? `Reviewed ${formatShortDate(detail.assignment.reviewed_at.slice(0, 10))}`
                        : "Reviewed by your coach."
                      : "Submitted — waiting for coach review."}
                  </span>
                )}
                <button type="button" className="btn" onClick={() => setDetail(null)}>Close</button>
              </div>
            </form>
          </div>
        </div>
      )}
    </section>
  );
}

function ClientTrainingPlanScreen({
  onOpenDay,
  onStart,
}: {
  onOpenDay: (date: string) => void;
  onStart: (template: WorkoutTemplate, assignmentId: number) => void;
}) {
  const [assignments, setAssignments] = useState<Assignment[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);

  const load = useCallback(async () => {
    try {
      const rows = await listAssignments();
      setAssignments(Array.isArray(rows) ? rows : []);
      setError(null);
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const dated = useMemo(
    () =>
      (assignments ?? [])
        .filter((a) => a.scheduled_date || a.start_date)
        .map((a) => ({ ...a, effectiveDate: a.scheduled_date ?? a.start_date ?? "" }))
        .sort((a, b) =>
          a.effectiveDate === b.effectiveDate
            ? a.id - b.id
            : a.effectiveDate < b.effectiveDate
              ? -1
              : 1,
        ),
    [assignments],
  );

  const programGroups = useMemo(() => {
    const groups = new Map<number, { name: string; rows: typeof dated }>();
    for (const a of dated) {
      if (a.program_id == null) continue;
      const key = a.program_id;
      const existing = groups.get(key);
      if (existing) existing.rows.push(a);
      else groups.set(key, { name: a.program_name ?? "Assigned program", rows: [a] });
    }
    return Array.from(groups.entries()).map(([id, g]) => {
      const first = g.rows[0]?.effectiveDate;
      const anchor = first ? parseIsoDate(first) : null;
      const rows = g.rows.map((a) => {
        let week = 1;
        if (anchor) {
          const d = parseIsoDate(a.effectiveDate);
          week = Math.floor((d.getTime() - anchor.getTime()) / (7 * 86400000)) + 1;
        }
        return { ...a, weekNumber: Math.max(1, week) };
      });
      const weeks = new Map<number, typeof rows>();
      for (const r of rows) {
        const arr = weeks.get(r.weekNumber) ?? [];
        arr.push(r);
        weeks.set(r.weekNumber, arr);
      }
      return {
        id,
        name: g.name,
        rows,
        weeks: Array.from(weeks.entries()).sort((a, b) => a[0] - b[0]),
        completed: rows.filter((r) => r.completed_at).length,
      };
    });
  }, [dated]);

  const standalone = useMemo(() => dated.filter((a) => a.program_id == null), [dated]);

  function renderSessionRow(a: Assignment & { effectiveDate: string; weekNumber?: number }) {
    const template = a.template;
    return (
      <li key={a.id} className="plan-session-row">
        <div className="plan-session-main">
          <span className="plan-session-date muted small">{formatShortDate(a.effectiveDate)}</span>
          <strong>{a.template_name}</strong>
          {a.completed_at && <span className="badge reviewed-badge">Completed</span>}
        </div>
        <div className="plan-session-actions">
          {template && !a.completed_at && (
            <button type="button" className="btn small primary" onClick={() => onStart(template, a.id)}>
              Start
            </button>
          )}
          <button type="button" className="btn small" onClick={() => onOpenDay(a.effectiveDate)}>
            Open day
          </button>
        </div>
      </li>
    );
  }

  return (
    <section className="screen trainer-programs-screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Training Plan</h2>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {loading && <p className="muted">Loading your plan…</p>}
      {!loading && dated.length === 0 && (
        <div className="card">
          <p className="muted" style={{ margin: 0 }}>
            No workouts assigned yet. Your coach's program sessions will appear here.
          </p>
        </div>
      )}

      {programGroups.map((g) => (
        <div key={g.id} className="card plan-program-card">
          <div className="program-card-head">
            <strong>{g.name}</strong>
            <div className="program-card-badges">
              <span className="badge goal">Program</span>
              <span className="badge">
                {g.completed}/{g.rows.length} completed
              </span>
            </div>
          </div>
          <div className="plan-progress-track" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((g.completed / Math.max(1, g.rows.length)) * 100)}>
            <div className="plan-progress-fill" style={{ width: `${Math.round((g.completed / Math.max(1, g.rows.length)) * 100)}%` }} />
          </div>
          {g.weeks.map(([weekNum, rows]) => (
            <div key={weekNum} className="plan-week">
              <h4 className="section-title">Week {weekNum}</h4>
              <ul className="plan-session-list">
                {rows.map((r) => renderSessionRow(r))}
              </ul>
            </div>
          ))}
        </div>
      ))}

      {standalone.length > 0 && (
        <div className="card plan-program-card">
          <div className="program-card-head">
            <strong>Assigned workouts</strong>
          </div>
          <ul className="plan-session-list">
            {standalone.map((a) => renderSessionRow(a))}
          </ul>
        </div>
      )}
    </section>
  );
}

function mondayOf(dateIso: string): string {
  const d = parseIsoDate(dateIso);
  const dow = (d.getDay() + 6) % 7;
  d.setDate(d.getDate() - dow);
  return toIsoDate(d);
}

function WeeklyCheckinCard() {
  const initial = {
    week_start: mondayOf(todayIso()),
    weight: "",
    body_fat: "",
    energy: "",
    sleep: "",
    wins: "",
    blockers: "",
    notes: "",
  };
  const [form, setForm] = useState(initial);
  const [entries, setEntries] = useState<WeeklyCheckin[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [msg, setMsg] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const rows = await listMyWeeklyCheckins();
      setEntries(Array.isArray(rows) ? rows : []);
    } catch {
      // non-blocking
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    setMsg(null);
    try {
      await saveMyWeeklyCheckin({
        week_start: form.week_start,
        weight: form.weight !== "" ? Number(form.weight) : undefined,
        body_fat: form.body_fat !== "" ? Number(form.body_fat) : undefined,
        energy: form.energy !== "" ? Number(form.energy) : undefined,
        sleep: form.sleep !== "" ? Number(form.sleep) : undefined,
        wins: form.wins.trim() || undefined,
        blockers: form.blockers.trim() || undefined,
        notes: form.notes.trim() || undefined,
      });
      setMsg("Weekly check-in saved.");
      setForm({ ...initial, week_start: form.week_start });
      await load();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="card weekly-checkin-card">
      <h3 className="section-title">Weekly check-in</h3>
      <p className="muted small">
        Optional weekly reflection for your coach: measurements, wins, blockers. Sleep/energy here are weekly
        averages — your per-session check-in covers workout days.
      </p>
      {error && <p className="error-text">{error}</p>}
      {msg && <p className="auth-ok">{msg}</p>}
      <form className="client-profile-form" onSubmit={(e) => void submit(e)}>
        <label className="small">Week of
          <input className="input" type="date" value={form.week_start} onChange={(e) => setForm({ ...form, week_start: e.target.value })} required />
        </label>
        <label className="small">Weight
          <input className="input" type="number" step="0.1" value={form.weight} onChange={(e) => setForm({ ...form, weight: e.target.value })} />
        </label>
        <label className="small">Body fat %
          <input className="input" type="number" step="0.1" value={form.body_fat} onChange={(e) => setForm({ ...form, body_fat: e.target.value })} />
        </label>
        <label className="small">Weekly energy (1-5)
          <select className="input" value={form.energy} onChange={(e) => setForm({ ...form, energy: e.target.value })}>
            <option value="">—</option>
            {[1, 2, 3, 4, 5].map((n) => <option key={n} value={n}>{n}</option>)}
          </select>
        </label>
        <label className="small">Weekly sleep (1-5)
          <select className="input" value={form.sleep} onChange={(e) => setForm({ ...form, sleep: e.target.value })}>
            <option value="">—</option>
            {[1, 2, 3, 4, 5].map((n) => <option key={n} value={n}>{n}</option>)}
          </select>
        </label>
        <label className="small profile-wide">Wins (one per line)
          <textarea className="input exercise-textarea" rows={3} placeholder={"e.g.\n- Finished all 4 sessions\n- Back squat PR"} value={form.wins} onChange={(e) => setForm({ ...form, wins: e.target.value })} />
        </label>
        <label className="small profile-wide">Blockers (one per line)
          <textarea className="input exercise-textarea" rows={3} placeholder={"e.g.\n- Work travel\n- Knee soreness"} value={form.blockers} onChange={(e) => setForm({ ...form, blockers: e.target.value })} />
        </label>
        <label className="small profile-wide">Notes
          <textarea className="input exercise-textarea" rows={3} value={form.notes} onChange={(e) => setForm({ ...form, notes: e.target.value })} />
        </label>
        <button type="submit" className="btn primary" disabled={busy}>{busy ? "Saving…" : "Save weekly check-in"}</button>
      </form>
      {entries.length > 0 && (
        <>
          <h4 className="section-title">Recent check-ins</h4>
          <ul className="history-list">
            {entries.slice(0, 5).map((c) => (
              <li key={c.id} className="dashboard-session-row">
                <span>
                  <strong>Week of {formatShortDate(c.week_start)}</strong>
                  <span className="muted small">
                    {c.weight !== null ? ` · ${c.weight}` : ""}
                    {c.body_fat !== null ? ` · BF ${c.body_fat}%` : ""}
                    {c.energy !== null ? ` · Energy ${c.energy}/5` : ""}
                    {c.sleep !== null ? ` · Sleep ${c.sleep}/5` : ""}
                    {c.wins ? ` · Wins: ${c.wins}` : ""}
                    {c.blockers ? ` · Blockers: ${c.blockers}` : ""}
                    {c.notes ? ` · ${c.notes}` : ""}
                  </span>
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

function WeeklySummaryCard({
  workspaceId,
  clientId,
  sessions,
}: {
  workspaceId: number;
  clientId: number;
  sessions: SessionSummary[];
}) {
  const [cons, setCons] = useState<ConsistencyData | null>(null);
  const [metrics, setMetrics] = useState<BodyMetric[]>([]);
  const [checkins, setCheckins] = useState<WeeklyCheckin[]>([]);
  const today = todayIso();
  const start = shiftIsoDate(today, -6);
  useEffect(() => {
    let cancelled = false;
    Promise.all([
      getClientConsistency(workspaceId, clientId, start, today).catch(() => null),
      listBodyMetrics(workspaceId, clientId).catch(() => []),
      listClientWeeklyCheckins(workspaceId, clientId).catch(() => []),
    ]).then(([c, m, w]) => {
      if (cancelled) return;
      setCons(c);
      setMetrics(Array.isArray(m) ? m : []);
      setCheckins(Array.isArray(w) ? w : []);
    });
    return () => {
      cancelled = true;
    };
  }, [workspaceId, clientId, start, today]);

  const weekSessions = sessions.filter((s) => s.session_date >= start && s.session_date <= today);
  const avg = (key: "readiness_sleep" | "readiness_energy" | "readiness_stress" | "readiness_mood") => {
    const vals = weekSessions.map((s) => s[key]).filter((v): v is number => typeof v === "number" && v > 0);
    return vals.length > 0 ? Math.round((vals.reduce((a, b) => a + b, 0) / vals.length) * 10) / 10 : null;
  };
  const sortedMetrics = [...metrics].sort((a, b) => b.recorded_on.localeCompare(a.recorded_on));
  const withWeight = sortedMetrics.filter((m) => m.weight !== null);
  const weightDelta =
    withWeight.length >= 2 && withWeight[0].weight !== null && withWeight[1].weight !== null
      ? Math.round((withWeight[0].weight - withWeight[1].weight) * 10) / 10
      : null;
  const lastActive = weekSessions.length > 0
    ? weekSessions.map((s) => s.session_date).sort().slice(-1)[0]
    : sessions.map((s) => s.session_date).sort().slice(-1)[0] ?? null;

  const notes: string[] = [];
  if (cons) {
    if (cons.assigned_total > 0 && cons.assigned_completed < cons.assigned_total) {
      notes.push(`${cons.assigned_total - cons.assigned_completed} assigned workout${cons.assigned_total - cons.assigned_completed === 1 ? "" : "s"} not completed this week`);
    }
    if (cons.sessions_logged > 0 && cons.sessions_finished < cons.sessions_logged) {
      notes.push(`${cons.sessions_logged - cons.sessions_finished} workout${cons.sessions_logged - cons.sessions_finished === 1 ? "" : "s"} not finished`);
    }
    if (cons.blocks_total > cons.blocks_done) {
      notes.push(`${cons.blocks_total - cons.blocks_done} exercise${cons.blocks_total - cons.blocks_done === 1 ? "" : "s"} skipped`);
    }
    if (cons.weeks_with_metrics === 0 && cons.metrics_entries === 0) {
      notes.push("No weight/measurement logged this week");
    }
  }

  return (
    <div className="card weekly-summary-card">
      <h3 className="section-title">This week — auto summary</h3>
      <div className="weekly-summary-grid">
        <div><span className="muted small">Assigned completed</span><strong>{cons ? `${cons.assigned_completed}/${cons.assigned_total}` : "—"}</strong></div>
        <div><span className="muted small">Workouts finished</span><strong>{cons ? `${cons.sessions_finished}/${cons.sessions_logged}` : "—"}</strong></div>
        <div><span className="muted small">Sleep avg</span><strong>{avg("readiness_sleep") ?? "—"}</strong></div>
        <div><span className="muted small">Energy avg</span><strong>{avg("readiness_energy") ?? "—"}</strong></div>
        <div><span className="muted small">Weight change</span><strong>{weightDelta !== null ? `${weightDelta > 0 ? "+" : ""}${weightDelta}` : "—"}</strong></div>
        <div><span className="muted small">Last active</span><strong>{lastActive ? formatShortDate(lastActive) : "—"}</strong></div>
      </div>
      {notes.length > 0 ? (
        <ul className="weekly-summary-notes small">
          {notes.map((n, i) => <li key={i}>{n}</li>)}
        </ul>
      ) : (
        <p className="muted small">All clear for this week.</p>
      )}
      {checkins.length > 0 && (
        <>
          <h4 className="section-title">Client weekly check-ins</h4>
          <ul className="history-list">
            {checkins.slice(0, 3).map((c) => (
              <li key={c.id} className="dashboard-session-row">
                <span>
                  <strong>Week of {formatShortDate(c.week_start)}</strong>
                  <span className="muted small">
                    {c.weight !== null ? ` · ${c.weight}` : ""}
                    {c.body_fat !== null ? ` · BF ${c.body_fat}%` : ""}
                    {c.energy !== null ? ` · Energy ${c.energy}/5` : ""}
                    {c.sleep !== null ? ` · Sleep ${c.sleep}/5` : ""}
                    {c.wins ? ` · Wins: ${c.wins}` : ""}
                    {c.blockers ? ` · Blockers: ${c.blockers}` : ""}
                    {c.notes ? ` · ${c.notes}` : ""}
                  </span>
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

function InfoTip({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  const wrapRef = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) setOpen(false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);
  return (
    <span className="info-tip-wrap" ref={wrapRef}>
      <button
        type="button"
        className={"info-tip" + (open ? " open" : "")}
        aria-label={text}
        aria-expanded={open}
        onClick={(e) => {
          e.stopPropagation();
          setOpen((v) => !v);
        }}
      >
        i
      </button>
      {open && (
        <span className="info-tip-popover" role="tooltip">
          {text}
        </span>
      )}
    </span>
  );
}

function ConsistencyPanel({
  workspaceId,
  clientId,
  startDate,
  endDate,
}: {
  workspaceId?: number;
  clientId?: number;
  startDate: string;
  endDate: string;
}) {
  const [data, setData] = useState<ConsistencyData | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    const load = workspaceId && clientId
      ? getClientConsistency(workspaceId, clientId, startDate, endDate)
      : getMyConsistency(startDate, endDate);
    load
      .then((res) => {
        if (!cancelled) {
          setData(res);
          setError(null);
        }
      })
      .catch((err) => {
        if (!cancelled) setError(errorMessage(err));
      });
    return () => {
      cancelled = true;
    };
  }, [workspaceId, clientId, startDate, endDate]);

  if (error) return <p className="error-text">{error}</p>;
  if (!data) return <p className="muted small">Loading consistency…</p>;

  const pct = (done: number, total: number): number | null =>
    total > 0 ? Math.round((done / Math.max(1, total)) * 100) : null;
  const rows: { label: string; done: number; total: number; hint: string; action: string; group: string }[] = [
    {
      group: "Attending",
      label: "Showed up",
      done: data.assigned_completed,
      total: data.assigned_total,
      hint: "Assigned sessions started or logged in the period ÷ assigned sessions scheduled. Starting an assigned workout marks it attended.",
      action: "Start or log assigned sessions from your Training Plan",
    },
    {
      group: "Attending",
      label: "Finished workouts",
      done: data.sessions_finished,
      total: data.sessions_logged,
      hint: "Sessions marked finished with Finish Workout ÷ all sessions logged in the period.",
      action: "Tap Finish Workout when you're done",
    },
    {
      group: "Completing",
      label: "Exercises done",
      done: data.blocks_done,
      total: data.blocks_total,
      hint: "Exercises with at least one completed set ÷ total exercises in the period's logged workouts.",
      action: "Complete at least one set per exercise",
    },
    {
      group: "Completing",
      label: "Sets done",
      done: data.sets_completed,
      total: data.sets_total,
      hint: "Completed sets ÷ all set rows (planned sets) in the period's logged workouts.",
      action: "Check off the remaining sets",
    },
    {
      group: "Completing",
      label: "Sets with data filled",
      done: data.sets_filled,
      total: data.sets_completed,
      hint: "Completed sets with weight, reps, time, distance or calories entered ÷ completed sets.",
      action: "Log weight/reps (or time/distance) on completed sets",
    },
    {
      group: "Targets",
      label: "Assigned reps hit",
      done: data.target_reps_hit,
      total: data.target_reps_total,
      hint: "Completed sets matching the exercise's target reps/time from the assigned template ÷ completed sets on exercises with a target. Applies to sessions started from templates after targets were stored.",
      action: "Complete assigned sets within target reps/time",
    },
    {
      group: "Targets",
      label: "Assigned weights hit",
      done: data.target_weight_hit,
      total: data.target_weight_total,
      hint: "Completed sets matching the exercise's numeric target weight (within 0.01) ÷ completed sets on exercises with a numeric weight target.",
      action: "Use the assigned weights on target sets",
    },
    {
      group: "Logging",
      label: "Check-ins done",
      done: data.checkin_sessions,
      total: data.sessions_logged,
      hint: "Sessions with the pre-session readiness/goal check-in filled ÷ sessions logged.",
      action: "Fill the pre-session check-in",
    },
    {
      group: "Logging",
      label: "Session notes",
      done: data.notes_sessions,
      total: data.sessions_logged,
      hint: "Sessions with workout notes ÷ sessions logged.",
      action: "Add brief notes to your workouts",
    },
    {
      group: "Logging",
      label: "Weight / measurements",
      done: data.weeks_with_metrics,
      total: data.total_weeks,
      hint: "Weeks in the period with at least one weight/body measurement entry ÷ weeks in the period.",
      action: "Log weight or body measurements weekly",
    },
  ];

  const rowPct = (r: { done: number; total: number }) => pct(r.done, r.total);
  const validPcts = rows.map(rowPct).filter((v): v is number => v !== null);
  const overallPct = validPcts.length > 0 ? Math.round(validPcts.reduce((a, b) => a + b, 0) / validPcts.length) : null;
  const keyRows = [rows[0], rows[1], rows[3], rows[7], rows[8], rows[9]];
  const overallTone = overallPct === null ? "na" : overallPct >= 85 ? "good" : overallPct >= 60 ? "mid" : "low";

  // Heatmap: honor the selected period; all-time starts at the earliest activity.
  const dayMap = new Map(data.days.map((d) => [d.date, d]));
  const isAllTime = startDate <= "1970-01-02";
  const earliestDay = data.days.reduce<string | null>(
    (min, d) => (min === null || d.date < min ? d.date : min),
    null,
  );
  const rangeStartDisplay = isAllTime ? earliestDay ?? shiftIsoDate(endDate, -83) : startDate;
  const rangeStart = parseIsoDate(rangeStartDisplay);
  const rangeEnd = parseIsoDate(endDate);
  // Align to full Mon–Sun weeks.
  rangeStart.setDate(rangeStart.getDate() - ((rangeStart.getDay() + 6) % 7));
  rangeEnd.setDate(rangeEnd.getDate() + (6 - ((rangeEnd.getDay() + 6) % 7)));
  const weeks: { date: string; sessions: number; sets: number }[][] = [];
  const cursor = new Date(rangeStart);
  while (cursor <= rangeEnd) {
    const week: { date: string; sessions: number; sets: number }[] = [];
    for (let d = 0; d < 7; d++) {
      const iso = toIsoDate(cursor);
      const entry = dayMap.get(iso);
      week.push({ date: iso, sessions: entry?.sessions ?? 0, sets: entry?.completed_sets ?? 0 });
      cursor.setDate(cursor.getDate() + 1);
    }
    weeks.push(week);
  }
  // Group weeks into month blocks (by week midpoint) so months are spaced and labeled.
  const endYear = endDate.slice(0, 4);
  const monthBlocks: { ym: string; label: string; weeks: typeof weeks }[] = [];
  for (const week of weeks) {
    const ym = week[3].date.slice(0, 7);
    const [y, m] = ym.split("-").map(Number);
    const mon = new Date(y, m - 1, 1).toLocaleDateString(undefined, { month: "short" });
    const label = String(y) === endYear ? mon : `${mon} '${String(y).slice(-2)}`;
    const last = monthBlocks[monthBlocks.length - 1];
    if (last && last.ym === ym) last.weeks.push(week);
    else monthBlocks.push({ ym, label, weeks: [week] });
  }
  const heatRangeLabel = `${formatShortDate(rangeStartDisplay)} – ${formatShortDate(endDate)}`;

  return (
    <div className="consistency-panel">
      <div className="card consistency-scorecard">
        <div className="consistency-scorecard-head">
          <div>
            <h3 className="section-title">
              Client behaviors{" "}
              <InfoTip text="Behavioral consistency: whether the client shows up, finishes workouts, completes exercises/sets/targets and logs check-ins, notes and measurements." />
            </h3>
            <p className="muted small consistency-subtitle">How consistently you follow through on the behaviors that drive results.</p>
          </div>
          <div className={"consistency-overall tone-" + overallTone}>
            <span className="consistency-overall-value">{overallPct === null ? "—" : `${overallPct}%`}</span>
            <span className="consistency-overall-label">Overall</span>
          </div>
        </div>

        <div className="consistency-highlights">
          {keyRows.map((r) => {
            const p = pct(r.done, r.total);
            const tone = p === null ? "na" : p >= 85 ? "good" : p >= 60 ? "mid" : "low";
            return (
              <div className={"consistency-highlight tone-" + tone} key={r.label}>
                <div className="consistency-highlight-top">
                  <span className="consistency-highlight-label">
                    {r.label} <InfoTip text={r.hint} />
                  </span>
                  <strong>{p === null ? "—" : `${p}%`}</strong>
                </div>
                <div className="consistency-bar">
                  <div className={"consistency-bar-fill tone-" + tone} style={{ width: `${p ?? 0}%` }} />
                </div>
                <span className="muted small">{r.total > 0 ? `${r.done} of ${r.total}` : "No data yet"}</span>
              </div>
            );
          })}
        </div>
      </div>

      <div className="card consistency-heat-card">
        <h3 className="section-title">
          Training calendar{" "}
          <InfoTip text="Each square is one day; darker squares mean more completed sets logged that day." />
        </h3>
        <p className="muted small heat-range">Showing {heatRangeLabel}</p>
        <div className="consistency-heatmap" role="group" aria-label="Workout calendar heatmap">
          <div className="heat-weekday-labels" aria-hidden="true">
            {["Mon", "", "Wed", "", "Fri", "", "Sun"].map((l, i) => (
              <span key={i}>{l}</span>
            ))}
          </div>
          <div className="heat-grid-scroll">
            <div className="heat-months">
              {monthBlocks.map((block) => (
                <div className="heat-month-block" key={block.ym}>
                  <span className="heat-month-label" title={block.ym}>{block.label}</span>
                  <div className="heat-month-weeks">
                    {block.weeks.map((week, wi) => (
                      <div className="heat-week" key={wi}>
                        {week.map((day) => {
                          const level =
                            day.sessions === 0 ? 0 : day.sets >= 12 ? 4 : day.sets >= 7 ? 3 : day.sets >= 3 ? 2 : 1;
                          const label = `${day.date}: ${day.sessions} session${day.sessions === 1 ? "" : "s"}, ${day.sets} completed set${day.sets === 1 ? "" : "s"}`;
                          return (
                            <span
                              key={day.date}
                              className={"heat-cell heat-" + level}
                              title={label}
                              aria-label={label}
                            />
                          );
                        })}
                      </div>
                    ))}
                  </div>
                </div>
              ))}
            </div>
          </div>
        </div>
        <div className="heat-legend muted small">
          <span>Less</span>
          <span className="heat-cell heat-0" />
          <span className="heat-cell heat-1" />
          <span className="heat-cell heat-2" />
          <span className="heat-cell heat-3" />
          <span className="heat-cell heat-4" />
          <span>More</span>
        </div>
      </div>
    </div>
  );
}

function DexaImportPanel({ scans, onChanged }: { scans: DexaScan[]; onChanged: () => void }) {
  const [drafts, setDrafts] = useState<DexaScanDraft[]>([]);
  const [mappedFields, setMappedFields] = useState<string[]>([]);
  const [filename, setFilename] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);

  async function handleFile(file: File | null) {
    if (!file) return;
    setError(null);
    setMsg(null);
    setBusy(true);
    try {
      const text = await file.text();
      const res = await parseDexaCsv(text, file.name);
      setFilename(file.name);
      setMappedFields(res.mapped_fields ?? []);
      setDrafts(
        (res.scans ?? []).map((d) => ({
          ...d,
          scan_date: d.scan_date ?? todayIso(),
          mass_unit: d.mass_unit ?? "lb",
        })),
      );
      if ((res.scans ?? []).length === 0) setError("No scan rows found.");
    } catch (err) {
      setDrafts([]);
      setMappedFields([]);
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  function updateDraft(idx: number, patch: Partial<DexaScanDraft>) {
    setDrafts((cur) => cur.map((d, i) => (i === idx ? { ...d, ...patch } : d)));
  }

  function numField(e: React.ChangeEvent<HTMLInputElement>): number | null {
    const raw = e.target.value.trim();
    if (raw === "") return null;
    const n = Number(raw);
    return Number.isFinite(n) ? n : null;
  }

  async function saveDrafts() {
    if (drafts.length === 0) return;
    setBusy(true);
    setError(null);
    setMsg(null);
    try {
      await createMyDexaScans(
        drafts.map((d) => ({
          ...d,
          scan_date: d.scan_date || todayIso(),
          source: d.source ?? "CSV",
          raw_filename: d.raw_filename ?? filename,
          mass_unit: d.mass_unit ?? "lb",
        })),
      );
      setMsg(`Saved ${drafts.length} DEXA scan${drafts.length === 1 ? "" : "s"}.`);
      setDrafts([]);
      setMappedFields([]);
      setFilename(null);
      onChanged();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function removeScan(id: number) {
    setBusy(true);
    setError(null);
    try {
      await deleteMyDexaScan(id);
      onChanged();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  const fmt = (v: number | null | undefined, suffix = "") =>
    v === null || v === undefined ? "—" : `${formatNumber(v)}${suffix}`;

  return (
    <div className="card dexa-panel">
      <h3 className="section-title">DEXA scans (CSV import)</h3>
      <p className="muted small">
        Upload any clinic CSV export. Columns are auto-mapped from headers (date, weight, body fat %,
        lean/fat mass, VAT, bone density, T/Z-scores) and you can review/edit before saving.
      </p>
      {error && <p className="error-text">{error}</p>}
      {msg && <p className="auth-ok">{msg}</p>}
      <div className="dexa-upload-row">
        <input
          type="file"
          accept=".csv,text/csv"
          disabled={busy}
          onChange={(e) => void handleFile(e.target.files?.[0] ?? null)}
          aria-label="Upload DEXA CSV"
        />
        {busy && <span className="muted small">Working…</span>}
      </div>
      {mappedFields.length > 0 && (
        <p className="muted small">Detected fields: {mappedFields.join(", ")}{filename ? ` · ${filename}` : ""}</p>
      )}
      {drafts.length > 0 && (
        <>
          <div className="dexa-table-wrap">
            <table className="dexa-table">
              <thead>
                <tr>
                  <th>Date</th>
                  <th>Weight</th>
                  <th>BF %</th>
                  <th>Lean</th>
                  <th>Fat</th>
                  <th>VAT</th>
                  <th>BMD</th>
                  <th>T</th>
                  <th>Z</th>
                  <th>Unit</th>
                </tr>
              </thead>
              <tbody>
                {drafts.map((d, idx) => (
                  <tr key={idx}>
                    <td><input className="input" type="date" value={d.scan_date ?? ""} onChange={(e) => updateDraft(idx, { scan_date: e.target.value })} aria-label="Scan date" /></td>
                    <td><input className="input" type="number" step="0.1" value={d.weight ?? ""} onChange={(e) => updateDraft(idx, { weight: numField(e) })} aria-label="Weight" /></td>
                    <td><input className="input" type="number" step="0.1" value={d.body_fat_pct ?? ""} onChange={(e) => updateDraft(idx, { body_fat_pct: numField(e) })} aria-label="Body fat percent" /></td>
                    <td><input className="input" type="number" step="0.1" value={d.lean_mass ?? ""} onChange={(e) => updateDraft(idx, { lean_mass: numField(e) })} aria-label="Lean mass" /></td>
                    <td><input className="input" type="number" step="0.1" value={d.fat_mass ?? ""} onChange={(e) => updateDraft(idx, { fat_mass: numField(e) })} aria-label="Fat mass" /></td>
                    <td><input className="input" type="number" step="0.1" value={d.visceral_fat ?? ""} onChange={(e) => updateDraft(idx, { visceral_fat: numField(e) })} aria-label="Visceral fat" /></td>
                    <td><input className="input" type="number" step="0.01" value={d.bone_density ?? ""} onChange={(e) => updateDraft(idx, { bone_density: numField(e) })} aria-label="Bone density" /></td>
                    <td><input className="input" type="number" step="0.1" value={d.t_score ?? ""} onChange={(e) => updateDraft(idx, { t_score: numField(e) })} aria-label="T score" /></td>
                    <td><input className="input" type="number" step="0.1" value={d.z_score ?? ""} onChange={(e) => updateDraft(idx, { z_score: numField(e) })} aria-label="Z score" /></td>
                    <td>
                      <select className="input" value={d.mass_unit ?? "lb"} onChange={(e) => updateDraft(idx, { mass_unit: e.target.value })} aria-label="Mass unit">
                        <option value="lb">lb</option>
                        <option value="kg">kg</option>
                      </select>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="survey-actions">
            <button type="button" className="btn primary" disabled={busy} onClick={() => void saveDrafts()}>
              {busy ? "Saving…" : `Save ${drafts.length} scan${drafts.length === 1 ? "" : "s"}`}
            </button>
            <button type="button" className="btn" disabled={busy} onClick={() => { setDrafts([]); setMappedFields([]); setFilename(null); }}>
              Discard
            </button>
          </div>
        </>
      )}
      {scans.length > 0 && (
        <>
          <h4 className="section-title">Saved scans</h4>
          <ul className="history-list">
            {scans.map((sc) => (
              <li key={sc.id} className="dashboard-session-row dexa-scan-row">
                <span>
                  <strong>{formatShortDate(sc.scan_date)}</strong>
                  <span className="muted small">
                    {sc.weight !== null ? ` · ${fmt(sc.weight)} ${sc.mass_unit}` : ""}
                    {sc.body_fat_pct !== null ? ` · BF ${fmt(sc.body_fat_pct, "%")}` : ""}
                    {sc.lean_mass !== null ? ` · Lean ${fmt(sc.lean_mass)} ${sc.mass_unit}` : ""}
                    {sc.fat_mass !== null ? ` · Fat ${fmt(sc.fat_mass)} ${sc.mass_unit}` : ""}
                    {sc.visceral_fat !== null ? ` · VAT ${fmt(sc.visceral_fat)}` : ""}
                    {sc.bone_density !== null ? ` · BMD ${fmt(sc.bone_density)}` : ""}
                    {sc.t_score !== null ? ` · T ${fmt(sc.t_score)}` : ""}
                  </span>
                </span>
                <button type="button" className="btn small danger-outline" disabled={busy} onClick={() => void removeScan(sc.id)}>
                  Delete
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

type BodyMetricKey = "weight" | "body_fat" | "dexa_lean_mass" | "dexa_fat_mass" | "dexa_vat" | "dexa_bone_density";

const BODY_METRIC_OPTIONS: { key: BodyMetricKey; label: string }[] = [
  { key: "weight", label: "Weight" },
  { key: "body_fat", label: "Body fat %" },
  { key: "dexa_lean_mass", label: "Lean mass" },
  { key: "dexa_fat_mass", label: "Fat mass" },
  { key: "dexa_vat", label: "VAT" },
  { key: "dexa_bone_density", label: "Bone density" },
];

function ClientBodyTrendsChart({
  metrics,
  dexaScans,
  metric,
  unit,
  startDate,
  endDate,
  goal,
  showRaw,
  periodLabel,
  goalMetrics = [],
  onMetricChange,
  onShowRawChange,
  coach = false,
}: {
  metrics: BodyMetric[];
  dexaScans: DexaScan[];
  metric: BodyMetricKey;
  unit: WeightUnit;
  startDate: string;
  endDate: string;
  goal: ClientGoal | null;
  showRaw: boolean;
  periodLabel?: string;
  goalMetrics?: BodyMetricKey[];
  onMetricChange?: (metric: BodyMetricKey) => void;
  onShowRawChange?: (show: boolean) => void;
  coach?: boolean;
}) {
  const isMassMetric =
    metric === "weight" || metric === "dexa_lean_mass" || metric === "dexa_fat_mass";
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const [showGoalLine, setShowGoalLine] = useState(true);
  const [showPaceLine, setShowPaceLine] = useState(true);
  const [showProjectionLine, setShowProjectionLine] = useState(true);
  const [showProjectedMeet, setShowProjectedMeet] = useState(true);
  const [popup, setPopup] = useState<
    | { kind: "point"; idx: number; x: number; y: number }
    | { kind: "milestone"; pct: number; reached: boolean; date: string; value: number; x: number; y: number }
    | { kind: "pace"; date: string; value: number; x: number; y: number }
    | { kind: "projected"; date: string; value: number; x: number; y: number }
    | null
  >(null);
  useEffect(() => {
    setPopup(null);
    setHoverIdx(null);
  }, [metric]);
  const points = useMemo(() => {
    const list: { date: string; value: number; note?: string | null }[] = [];
    if (metric === "weight" || metric === "body_fat") {
      for (const m of metrics ?? []) {
        const raw = metric === "body_fat" ? m.body_fat : m.weight;
        if (raw === null) continue;
        const value = metric === "body_fat" ? raw : convertWeightClient(raw, m.weight_unit ?? unit, unit);
        if (!m.recorded_on || m.recorded_on < startDate || m.recorded_on > endDate) continue;
        list.push({ date: m.recorded_on, value: Math.round(value * 10) / 10, note: m.notes });
      }
    } else {
      for (const s of dexaScans ?? []) {
        const raw =
          metric === "dexa_lean_mass"
            ? s.lean_mass
            : metric === "dexa_fat_mass"
              ? s.fat_mass
              : metric === "dexa_vat"
                ? s.visceral_fat
                : s.bone_density;
        if (raw === null || raw === undefined) continue;
        const value =
          (metric === "dexa_lean_mass" || metric === "dexa_fat_mass")
            ? convertWeightClient(raw, (s.mass_unit as WeightUnit) ?? unit, unit)
            : raw;
        if (!s.scan_date || s.scan_date < startDate || s.scan_date > endDate) continue;
        list.push({ date: s.scan_date, value: Math.round(value * 10) / 10, note: s.notes });
      }
    }
    return list.sort((a, b) => (a.date === b.date ? 0 : a.date < b.date ? -1 : 1));
  }, [metrics, dexaScans, metric, unit, startDate, endDate]);

  const hasRange = goal && goal.range_low !== null && goal.range_high !== null;
  const goalTarget = goal ? (hasRange ? goal.range_low : goal.target_value) : null;
  const goalUnit = goal?.unit ?? unit;
  let goalLow = goal && hasRange ? goal.range_low : null;
  let goalHigh = goal && hasRange ? goal.range_high : null;
  if (goalLow !== null && isMassMetric && goalUnit !== unit) {
    goalLow = convertWeightClient(goalLow, goalUnit as WeightUnit, unit);
  }
  if (goalHigh !== null && isMassMetric && goalUnit !== unit) {
    goalHigh = convertWeightClient(goalHigh, goalUnit as WeightUnit, unit);
  }
  let goalLineVal: number | null = null;
  if (goalTarget !== null) {
    goalLineVal =
      isMassMetric && goalUnit !== unit
        ? convertWeightClient(goalTarget, goalUnit as WeightUnit, unit)
        : goalTarget;
  }
  const projectionGoalValue =
    hasRange && goalLow !== null && goalHigh !== null
      ? goal.direction === "decrease"
        ? goalHigh
        : goalLow
      : goalLineVal;

  const displayUnit =
    metric === "body_fat" ? "%" : isMassMetric ? unit : metric === "dexa_bone_density" ? "g/cm²" : "";
  const metricLabel =
    metric === "weight"
      ? `Weight (${unit})`
      : metric === "body_fat"
        ? "Body fat %"
        : metric === "dexa_lean_mass"
          ? `Lean mass (${unit})`
          : metric === "dexa_fat_mass"
            ? `Fat mass (${unit})`
            : metric === "dexa_vat"
              ? "Visceral fat (VAT)"
              : "Bone density";
  const goalDisplayUnit = goal?.unit ?? displayUnit;
  const goalTargetText = goal
    ? goal.target_value !== null
      ? `${formatNumber(goal.target_value)} ${goalDisplayUnit}`
      : goal.range_low !== null && goal.range_high !== null
        ? `${formatNumber(goal.range_low)}–${formatNumber(goal.range_high)} ${goalDisplayUnit}`
        : `— ${goalDisplayUnit}`
    : "";
  const goalPct = goal ? Math.max(0, Math.min(100, goal.progress_percent ?? 0)) : 0;
  const goalPace = coach && goal ? goalPaceLabel(goal.pace_status, goal) : null;
  const bodyGoalSet = new Set(goalMetrics);
  const sortedBodyMetrics = [...BODY_METRIC_OPTIONS].sort((a, b) => {
    const aGoal = bodyGoalSet.has(a.key);
    const bGoal = bodyGoalSet.has(b.key);
    if (aGoal !== bGoal) return aGoal ? -1 : 1;
    return 0;
  });

  const msOfDate = (d: string | null | undefined): number | null => {
    if (!d) return null;
    const ms = Date.parse(d.slice(0, 10) + "T00:00:00");
    return Number.isFinite(ms) ? ms : null;
  };
  const msToIso = (ms: number): string => {
    const d = new Date(ms);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  };
  const pointMs = points.map((p) => msOfDate(p.date));
  const startMs = msOfDate(goal?.start_date);
  const targetMs = msOfDate(goal?.target_date);
  const paceStartVal = goal && goal.start_value !== null
    ? isMassMetric && goalUnit !== unit
      ? convertWeightClient(goal.start_value, goalUnit as WeightUnit, unit)
      : goal.start_value
    : null;
  const hasPace =
    coach &&
    goal !== null &&
    startMs !== null &&
    targetMs !== null &&
    targetMs > startMs &&
    paceStartVal !== null &&
    projectionGoalValue !== null;
  const trendFit = (() => {
    const xs = pointMs
      .map((ms, i) => ({ ms, v: points[i].value }))
      .filter((p): p is { ms: number; v: number } => p.ms !== null);
    if (xs.length < 2) return null;
    const t0 = xs[0].ms;
    const sx = xs.reduce((sum, p) => sum + (p.ms - t0) / 86400000, 0);
    const sy = xs.reduce((sum, p) => sum + p.v, 0);
    const sxx = xs.reduce((sum, p) => sum + ((p.ms - t0) / 86400000) ** 2, 0);
    const sxy = xs.reduce((sum, p) => sum + ((p.ms - t0) / 86400000) * p.v, 0);
    const denom = xs.length * sxx - sx * sx;
    if (Math.abs(denom) < 0.0001) return null;
    const slope = (xs.length * sxy - sx * sy) / denom;
    return { slope, last: xs[xs.length - 1] };
  })();
  const projectedMeetMs = (() => {
    if (!trendFit || projectionGoalValue === null || !Number.isFinite(projectionGoalValue)) return null;
    if (!Number.isFinite(trendFit.slope) || Math.abs(trendFit.slope) < 1e-9) return null;
    const days = (projectionGoalValue - trendFit.last.v) / trendFit.slope;
    if (!Number.isFinite(days) || days < 0) return null;
    const ms = trendFit.last.ms + days * 86400000;
    if (!Number.isFinite(ms) || ms > trendFit.last.ms + 3650 * 86400000) return null;
    return { ms, date: msToIso(ms) };
  })();
  const projectionEndMs = showProjectionLine
    ? projectedMeetMs
      ? projectedMeetMs.ms
      : targetMs !== null
        ? targetMs
        : null
    : null;

  const W = 680;
  const H = 220;
  const M = { top: 18, right: 44, bottom: 30, left: 52 };
  const plotW = W - M.left - M.right;
  const plotH = H - M.top - M.bottom;
  const allVals = [
    ...points.map((p) => p.value),
    ...(goalLow !== null ? [goalLow] : []),
    ...(goalHigh !== null ? [goalHigh] : []),
    ...(goalLineVal !== null ? [goalLineVal] : []),
    ...(paceStartVal !== null ? [paceStartVal] : []),
  ];
  const rawMin = allVals.length > 0 ? Math.min(...allVals) : 0;
  const rawMax = allVals.length > 0 ? Math.max(...allVals) : 1;
  const pad = rawMax === rawMin ? Math.max(1, rawMax * 0.1) : (rawMax - rawMin) * 0.15;
  const yMin = Math.max(0, rawMin - pad);
  const yMax = rawMax + pad;
  const domainMs = [
    ...pointMs,
    ...(startMs !== null ? [startMs] : []),
    ...(targetMs !== null ? [targetMs] : []),
    ...(projectedMeetMs ? [projectedMeetMs.ms] : []),
  ].filter((v): v is number => v !== null);
  const minMs = domainMs.length > 0 ? Math.min(...domainMs) : 0;
  const maxMs = domainMs.length > 0 ? Math.max(...domainMs) : 0;
  const domainSpan = maxMs - minMs;
  const rightPadMs = domainSpan > 0 ? domainSpan * 0.08 : 7 * 86400000;
  const xMaxMs = maxMs + rightPadMs;
  const xOfMs = (ms: number) =>
    xMaxMs <= minMs ? M.left + plotW / 2 : M.left + ((ms - minMs) / (xMaxMs - minMs)) * plotW;
  const xOf = (i: number) => {
    const ms = pointMs[i];
    if (ms !== null && ms !== undefined) return xOfMs(ms);
    return points.length <= 1 ? M.left + plotW / 2 : M.left + (i / (points.length - 1)) * plotW;
  };
  const yOf = (v: number) => M.top + plotH - ((v - yMin) / Math.max(0.0001, yMax - yMin)) * plotH;
  const rawPath =
    points.length > 1
      ? points.map((p, i) => (i === 0 ? "M" : "L") + xOf(i).toFixed(1) + " " + yOf(p.value).toFixed(1)).join(" ")
      : "";
  const projected = (() => {
    if (!showProjectionLine || !trendFit || projectionEndMs === null) return null;
    if (projectionEndMs <= trendFit.last.ms) return null;
    const projectedVal =
      trendFit.last.v + trendFit.slope * ((projectionEndMs - trendFit.last.ms) / 86400000);
    if (!Number.isFinite(projectedVal)) return null;
    return {
      x1: xOfMs(trendFit.last.ms),
      y1: yOf(trendFit.last.v),
      x2: xOfMs(projectionEndMs),
      y2: yOf(projectedVal),
    };
  })();
  const projectedMeetPoint =
    projectedMeetMs && projectionGoalValue !== null
      ? {
          ...projectedMeetMs,
          x: xOfMs(projectedMeetMs.ms),
          y: yOf(projectionGoalValue),
          value: projectionGoalValue,
        }
      : null;
  const projectedMeet = showProjectedMeet ? projectedMeetPoint : null;
  const paceStartX = hasPace ? xOfMs(startMs as number) : 0;
  const paceStartY = hasPace && paceStartVal !== null ? yOf(paceStartVal) : 0;
  const paceEndX = hasPace ? xOfMs(targetMs as number) : 0;
  const paceEndY = hasPace && projectionGoalValue !== null ? yOf(projectionGoalValue) : 0;
  const milestoneMarkers = (() => {
    if (!hasPace || !showPaceLine) {
      return [] as { pct: number; x: number; y: number; reached: boolean; date: string; value: number }[];
    }
    return [50, 75, 90, 100].map((pct) => {
      const frac = pct / 100;
      const ms = (startMs as number) + ((targetMs as number) - (startMs as number)) * frac;
      const val = (paceStartVal as number) + ((projectionGoalValue as number) - (paceStartVal as number)) * frac;
      return {
        pct,
        x: xOfMs(ms),
        y: yOf(val),
        reached: (goal?.milestones_reached ?? []).includes(pct),
        date: msToIso(ms),
        value: val,
      };
    });
  })();

  const axisLabels = (() => {
    const out: { key: string; x: number; label: string; anchor: "start" | "end" | "middle" }[] = [];
    const minGap = 62;
    const placed: number[] = [];
    const tryAdd = (x: number, label: string, key: string) => {
      if (placed.some((px) => Math.abs(px - x) < minGap)) return;
      const anchor = x > W - M.right - 28 ? "end" : x < M.left + 28 ? "start" : "middle";
      out.push({ key, x, label, anchor });
      placed.push(x);
    };
    if (coach && hasPace && targetMs !== null && goal?.target_date) {
      tryAdd(xOfMs(targetMs), formatShortDate(goal.target_date), "deadline");
    }
    if (projectedMeetPoint) {
      tryAdd(projectedMeetPoint.x, formatShortDate(projectedMeetPoint.date), "projected-meet");
    }
    const ordered = points.length <= 2
      ? points.map((p, i) => ({ p, i }))
      : [
          { p: points[0], i: 0 },
          ...points.slice(1, -1).map((p, idx) => ({ p, i: idx + 1 })).sort(
            (a, b) => Math.abs(xOf(a.i) - (M.left + plotW / 2)) - Math.abs(xOf(b.i) - (M.left + plotW / 2)),
          ),
          { p: points[points.length - 1], i: points.length - 1 },
        ];
    for (const { p, i } of ordered) {
      tryAdd(xOf(i), formatShortDate(p.date), `p-${p.date}-${i}`);
    }
    return out.sort((a, b) => a.x - b.x);
  })();

  const activePoint = hoverIdx !== null && points[hoverIdx] ? points[hoverIdx] : null;

  return (
    <div className="card stats-chart-card">
      <div className="stats-chart-head">
        <div>
          <h3 className="section-title">Body Progression</h3>
          <p className="muted small">
            {metricLabel}{periodLabel ? ` · ${periodLabel}` : ` · ${formatShortDate(startDate)} – ${formatShortDate(endDate)}`}
          </p>
        </div>
        {(onMetricChange || onShowRawChange) && (
          <div className="stats-chart-controls">
            {onMetricChange && (
              <ChartPicker
                value={metric}
                placeholder="Choose metric"
                ariaLabel="Choose body metric"
                options={sortedBodyMetrics.map((opt) => ({
                  value: opt.key,
                  label: opt.label,
                  hasGoal: bodyGoalSet.has(opt.key),
                }))}
                onChange={(value) => onMetricChange(value as BodyMetricKey)}
              />
            )}
            {onShowRawChange && (
              <label className="stats-controls-group small">
                <input
                  type="checkbox"
                  className="checkbox"
                  checked={showRaw}
                  onChange={(e) => onShowRawChange(e.target.checked)}
                />
                Raw entries
              </label>
            )}
          </div>
        )}
      </div>
      {goal && points.length > 0 && (
        <div className="chart-goal-summary">
          <div className="chart-goal-summary-main">
            <strong>{goal.title}</strong>
            <span className="muted small">
              Current {goal.current_value !== null ? `${formatNumber(goal.current_value)} ${goalDisplayUnit}` : `— ${goalDisplayUnit}`}
              {" · "}Target {goalTargetText}
              {goal.target_date ? ` · by ${formatShortDate(goal.target_date)}` : ""}
              {coach && goal.projected_date && goal.projection_possible ? ` · projected ${formatShortDate(goal.projected_date)}` : ""}
            </span>
          </div>
          <div className="chart-goal-summary-side">
            <div className="goal-progress-track chart-goal-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(goalPct)}>
              <div className="goal-progress-fill" style={{ width: `${goalPct}%` }} />
            </div>
            <span className="chart-goal-pct">{goal.progress_percent !== null ? `${goal.progress_percent}%` : "—"}</span>
            {goalPace && (
              <span className={"badge " + goalPace.tone}>{goalPace.label}</span>
            )}
          </div>
          <div className="chart-overlay-toggles" role="group" aria-label="Chart overlays">
            <label className="chart-overlay-toggle">
              <input
                type="checkbox"
                className="checkbox"
                checked={showGoalLine}
                onChange={(e) => setShowGoalLine(e.target.checked)}
              />
              Goal line
            </label>
            {coach && hasPace && (
              <label className="chart-overlay-toggle">
                <input
                  type="checkbox"
                  className="checkbox"
                  checked={showPaceLine}
                  onChange={(e) => setShowPaceLine(e.target.checked)}
                />
                Required pace
              </label>
            )}
            <label className="chart-overlay-toggle">
              <input
                type="checkbox"
                className="checkbox"
                checked={showProjectionLine}
                onChange={(e) => setShowProjectionLine(e.target.checked)}
              />
              Projection
            </label>
            {coach && hasPace && projectedMeetMs && (
              <label className="chart-overlay-toggle">
                <input
                  type="checkbox"
                  className="checkbox"
                  checked={showProjectedMeet}
                  onChange={(e) => setShowProjectedMeet(e.target.checked)}
                />
                Projected meet
              </label>
            )}
          </div>
        </div>
      )}
      {goal && points.length > 0 && (showGoalLine || (showProjectionLine && projected) || (coach && hasPace)) && (
        <div className="chart-legend" aria-label="Chart overlays">
          {showGoalLine && (
            <span className="chart-legend-item">
              <span className={"chart-legend-swatch " + (hasRange ? "goal-band" : "goal-line")} aria-hidden="true" />
              {hasRange
                ? `Goal range ${formatNumber(goalLow ?? 0)}–${formatNumber(goalHigh ?? 0)} ${displayUnit}`
                : `Goal ${formatNumber(goalLineVal ?? projectionGoalValue ?? 0)} ${displayUnit}`}
            </span>
          )}
          {coach && hasPace && showPaceLine && (
            <span className="chart-legend-item">
              <span className="chart-legend-swatch pace-line" aria-hidden="true" />
              Required pace
            </span>
          )}
          {showProjectionLine && projected && (
            <span className="chart-legend-item">
              <span className="chart-legend-swatch projection-line" aria-hidden="true" />
              Projection
            </span>
          )}
          {coach && hasPace && targetMs !== null && (
            <span className="chart-legend-item">
              <span className="chart-legend-swatch deadline-line" aria-hidden="true" />
              Deadline{goal?.target_date ? ` ${formatAxisDate(goal.target_date)}` : ""}
            </span>
          )}
          {coach && projectedMeet && (
            <span className="chart-legend-item">
              <span className="chart-legend-swatch meet-line" aria-hidden="true" />
              Projected meet {formatAxisDate(projectedMeet.date)}
            </span>
          )}
          {coach && hasPace && showPaceLine && milestoneMarkers.length > 0 && (
            <span className="chart-legend-item">
              <span className="chart-legend-swatch milestone-dot" aria-hidden="true" />
              Milestones
            </span>
          )}
        </div>
      )}
      {points.length === 0 ? (
        <p className="muted small chart-empty">
          No {metricLabel} entries in this period. Add one below (or import a DEXA CSV) to see the chart.
        </p>
      ) : (
        <div className="chart-wrap" onMouseLeave={() => setHoverIdx(null)}>
          <svg
            className="chart-svg"
            viewBox={`0 0 ${W} ${H}`}
            role="img"
            aria-label={`${metricLabel} trend`}
            onClick={() => setPopup(null)}
          >
            <defs>
              <clipPath id="bodyPlotClip">
                <rect x={M.left} y={M.top} width={plotW} height={plotH} />
              </clipPath>
            </defs>
            {[0, 0.5, 1].map((t, i) => {
              const tv = yMin + (yMax - yMin) * t;
              const yy = yOf(tv);
              return (
                <g key={i}>
                  <line x1={M.left} y1={yy} x2={W - M.right} y2={yy} className="chart-grid" />
                  <text x={M.left - 8} y={yy + 4} textAnchor="end" className="chart-axis">
                    {formatCompact(tv)}
                  </text>
                </g>
              );
            })}
            <g clipPath="url(#bodyPlotClip)">
              {goal && showGoalLine && hasRange && goalLow !== null && goalHigh !== null && (
                <rect
                  x={M.left}
                  y={Math.min(yOf(goalLow), yOf(goalHigh))}
                  width={plotW}
                  height={Math.abs(yOf(goalLow) - yOf(goalHigh))}
                  className="chart-goal-band"
                >
                  <title>{`Goal range ${goalLow}–${goalHigh} ${unit}`}</title>
                </rect>
              )}
              {goal && showGoalLine && !hasRange && goalLineVal !== null && (
                <line
                  x1={M.left}
                  y1={yOf(goalLineVal)}
                  x2={W - M.right}
                  y2={yOf(goalLineVal)}
                  className="chart-goal-line"
                />
              )}
              {coach && hasPace && showPaceLine && (
                <line
                  x1={paceStartX}
                  y1={paceStartY}
                  x2={paceEndX}
                  y2={paceEndY}
                  className="chart-pace-line"
                />
              )}
              {showProjectionLine && projected && (
                <line
                  x1={projected.x1}
                  y1={projected.y1}
                  x2={projected.x2}
                  y2={projected.y2}
                  className="chart-projection-line"
                />
              )}
              {coach && hasPace && targetMs !== null && (
                <line
                  x1={xOfMs(targetMs)}
                  y1={M.top}
                  x2={xOfMs(targetMs)}
                  y2={M.top + plotH}
                  className="chart-deadline-line"
                />
              )}
              {coach && projectedMeet && (
                <line
                  x1={projectedMeet.x}
                  y1={M.top}
                  x2={projectedMeet.x}
                  y2={M.top + plotH}
                  className="chart-meet-line"
                />
              )}
              {showRaw && points.length > 1 && <path d={rawPath} className="chart-line" />}
            </g>
            {points.map((p, i) => {
              const cx = xOf(i);
              const cy = yOf(p.value);
              const openPopup = (e: React.MouseEvent | React.KeyboardEvent) => {
                if ("stopPropagation" in e) e.stopPropagation();
                setPopup({ kind: "point", idx: i, x: cx, y: cy });
              };
              return (
                <g key={p.date + "-" + i}>
                  {showRaw && (
                    <circle
                      cx={cx}
                      cy={cy}
                      r={hoverIdx === i ? 5 : 3.5}
                      className={"chart-dot" + (hoverIdx === i ? " hover" : "")}
                      onClick={openPopup}
                    />
                  )}
                  <circle
                    cx={cx}
                    cy={cy}
                    r={14}
                    fill="transparent"
                    className="chart-hit"
                    onMouseEnter={() => setHoverIdx(i)}
                    onFocus={() => setHoverIdx(i)}
                    onClick={openPopup}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        openPopup(e);
                      }
                    }}
                    tabIndex={0}
                    aria-label={`${formatShortDate(p.date)}: ${p.value} ${displayUnit}`}
                  />
                </g>
              );
            })}
            {coach && hasPace && showPaceLine && milestoneMarkers.map((m) => (
              <circle
                key={m.pct}
                cx={m.x}
                cy={m.y}
                r={m.reached ? 4 : 3}
                className={"chart-milestone" + (m.reached ? " reached" : "")}
                onClick={(e) => {
                  e.stopPropagation();
                  setPopup({ kind: "milestone", ...m });
                }}
              >
                <title>{`${m.pct}% milestone${m.reached ? " (reached)" : ""}`}</title>
              </circle>
            ))}
            {coach && hasPace && showPaceLine && (
              <circle
                cx={paceEndX}
                cy={paceEndY}
                r={4}
                className="chart-intersection"
                onClick={(e) => {
                  e.stopPropagation();
                  setPopup({
                    kind: "pace",
                    date: goal?.target_date ?? "",
                    value: projectionGoalValue ?? 0,
                    x: paceEndX,
                    y: paceEndY,
                  });
                }}
              >
                <title>Target at deadline</title>
              </circle>
            )}
            {projectedMeet && (
              <circle
                cx={projectedMeet.x}
                cy={projectedMeet.y}
                r={4}
                className="chart-intersection"
                onClick={(e) => {
                  e.stopPropagation();
                  setPopup({
                    kind: "projected",
                    date: projectedMeet.date,
                    value: projectedMeet.value,
                    x: projectedMeet.x,
                    y: projectedMeet.y,
                  });
                }}
              >
                <title>{`Projected meet ${formatShortDate(projectedMeet.date)}`}</title>
              </circle>
            )}
            {axisLabels.map((l) => (
              <text key={l.key} x={l.x} y={H - 8} textAnchor={l.anchor} className="chart-axis">
                {l.label}
              </text>
            ))}
          </svg>
          {popup && (
            <div
              className={"chart-popup" + (popup.y / H < 0.35 ? " below" : "")}
              style={{
                left: `${Math.min(82, Math.max(18, (popup.x / W) * 100))}%`,
                top: `${(popup.y / H) * 100}%`,
              }}
              role="dialog"
              aria-label="Point details"
            >
              <button
                type="button"
                className="chart-popup-close"
                aria-label="Close point details"
                onClick={() => setPopup(null)}
              >
                ×
              </button>
              {popup.kind === "point" && points[popup.idx] && (() => {
                const p = points[popup.idx];
                return (
                  <div className="chart-popup-body">
                    <div className="chart-popup-head">
                      <strong>{formatShortDateWithYear(p.date)}</strong>
                      <span className="badge">Actual</span>
                    </div>
                    <span>
                      {metricLabel}: <strong>{formatNumber(p.value)} {displayUnit}</strong>
                    </span>
                    {p.note && <span className="muted small">{p.note}</span>}
                  </div>
                );
              })()}
              {popup.kind === "milestone" && (
                <div className="chart-popup-body">
                  <div className="chart-popup-head">
                    <strong>
                      {popup.pct}% milestone{popup.reached ? " · reached" : ""}
                    </strong>
                    <span className="badge">Required pace</span>
                  </div>
                  <span>Date: {formatShortDateWithYear(popup.date)}</span>
                  <span className="muted small">
                    Target at marker: <strong>{formatNumber(popup.value)} {displayUnit}</strong>
                  </span>
                </div>
              )}
              {popup.kind === "pace" && (
                <div className="chart-popup-body">
                  <div className="chart-popup-head">
                    <strong>Target at deadline</strong>
                    <span className="badge">Required pace</span>
                  </div>
                  <span>{formatShortDateWithYear(popup.date)}</span>
                  <span className="muted small">
                    Target: <strong>{formatNumber(popup.value)} {displayUnit}</strong>
                  </span>
                </div>
              )}
              {popup.kind === "projected" && (
                <div className="chart-popup-body">
                  <div className="chart-popup-head">
                    <strong>Projected meet</strong>
                    <span className="badge">Projected</span>
                  </div>
                  <span>{formatShortDateWithYear(popup.date)}</span>
                  <span className="muted small">
                    Target: <strong>{formatNumber(popup.value)} {displayUnit}</strong>
                  </span>
                </div>
              )}
            </div>
          )}
          {activePoint ? (
            <div className="chart-readout">
              <strong>{formatShortDateWithYear(activePoint.date)}</strong>
              <span>
                {metricLabel}: <strong>{formatNumber(activePoint.value)} {displayUnit}</strong>
              </span>
            </div>
          ) : (
            <div className="chart-readout muted small">
              {showRaw ? "Line/dots: recorded entries" : "Entries hidden"}{goal ? " · Goal line/band shown" : ""}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function ClientProgressScreen({
  currentUserId,
  unit,
}: {
  currentUserId: number;
  unit: WeightUnit;
}) {
  const progressTabKey = "gymnote:progress-tab:v1:" + currentUserId;
  const [tab, setTabState] = useState<"overview" | "consistency" | "strength" | "body">(() => {
    try {
      const saved = localStorage.getItem(progressTabKey);
      if (saved === "overview" || saved === "consistency" || saved === "strength" || saved === "body") return saved;
    } catch {
      // ignore storage errors
    }
    return "overview";
  });
  function setTab(next: "overview" | "consistency" | "strength" | "body") {
    setTabState(next);
    try {
      localStorage.setItem(progressTabKey, next);
    } catch {
      // ignore storage errors
    }
  }
  const [period, setPeriod] = useState<StatsPeriod>("all");
  const [customStart, setCustomStart] = useState<string>(() => shiftIsoDate(todayIso(), -89));
  const [customEnd, setCustomEnd] = useState<string>(() => todayIso());
  const [stats, setStats] = useState<Stats | null>(null);
  const [statsError, setStatsError] = useState<unknown>(null);
  const [metrics, setMetrics] = useState<BodyMetric[]>([]);
  const [dexaScans, setDexaScans] = useState<DexaScan[]>([]);
  const [goals, setGoals] = useState<ClientGoal[]>([]);
  const [assignments, setAssignments] = useState<Assignment[]>([]);
  const progressStatsKeyBase = `gymnote:stats:client:${currentUserId}`;
  const [selectedExercise, setSelectedExercise] = usePersistedString(`${progressStatsKeyBase}:exercise`, "");
  const [progMetric, setProgMetric] = usePersistedTab<ProgressionMetric>(
    `${progressStatsKeyBase}:metric`,
    "max_weight",
    ["max_weight", "est_1rm", "volume"] as const,
  );
  const [bodyMetric, setBodyMetric] = useState<BodyMetricKey>("weight");
  const [showRaw, setShowRaw] = useState(true);

  const { startDate, endDate } = useMemo(() => {
    const today = todayIso();
    if (period === "week") return { startDate: shiftIsoDate(today, -6), endDate: today };
    if (period === "month") return { startDate: shiftIsoDate(today, -29), endDate: today };
    if (period === "year") return { startDate: shiftIsoDate(today, -364), endDate: today };
    if (period === "custom") {
      return { startDate: customStart || "1970-01-01", endDate: customEnd || today };
    }
    return { startDate: "1970-01-01", endDate: today };
  }, [period, customStart, customEnd]);

  const loadStats = useCallback(async () => {
    try {
      const next = await getStats({
        unit,
        date: todayIso(),
        exercise: selectedExercise || undefined,
        start_date: startDate,
        end_date: endDate,
      });
      setStats(next);
      setStatsError(null);
    } catch (err) {
      setStatsError(err);
    }
  }, [unit, selectedExercise, startDate, endDate]);

  const loadExtras = useCallback(async () => {
    try {
      const [m, g, a, dx] = await Promise.all([
        listMyMetrics(),
        listMyGoals(),
        listAssignments(),
        listMyDexaScans().catch(() => []),
      ]);
      setMetrics(Array.isArray(m) ? m : []);
      setGoals(Array.isArray(g) ? g : []);
      setAssignments(Array.isArray(a) ? a : []);
      setDexaScans(Array.isArray(dx) ? dx : []);
    } catch {
      // Non-blocking for chart extras.
    }
  }, []);

  useEffect(() => {
    void loadStats();
  }, [loadStats]);

  useEffect(() => {
    if (!stats) return;
    if (selectedExercise && !(stats.exercises ?? []).includes(selectedExercise)) {
      setSelectedExercise("");
    }
  }, [stats, selectedExercise]);

  useEffect(() => {
    void loadExtras();
  }, [loadExtras]);

  const emptyGoalForm = {
    title: "",
    metric_type: "body_weight",
    exercise_id: "",
    start_value: "",
    start_date: todayIso(),
    target_value: "",
    range_low: "",
    range_high: "",
    unit: "lb",
    target_date: "",
    notes: "",
  };
  const [showGoalForm, setShowGoalForm] = useState(false);
  const [editingGoalId, setEditingGoalId] = useState<number | null>(null);
  const [goalForm, setGoalForm] = useState(emptyGoalForm);
  const [goalExercises, setGoalExercises] = useState<Exercise[]>([]);
  const [goalBusy, setGoalBusy] = useState(false);
  const [goalError, setGoalError] = useState<string | null>(null);

  useEffect(() => {
    if (!showGoalForm || goalExercises.length > 0) return;
    listExercises()
      .then((rows) => setGoalExercises(Array.isArray(rows) ? rows : []))
      .catch(() => {});
  }, [showGoalForm, goalExercises.length]);

  const goalMetricMeta = GOAL_METRIC_OPTIONS.find((m) => m.value === goalForm.metric_type);

  function closeGoalForm() {
    setShowGoalForm(false);
    setEditingGoalId(null);
    setGoalForm(emptyGoalForm);
    setGoalError(null);
  }

  function startAddGoal() {
    setEditingGoalId(null);
    setGoalForm(emptyGoalForm);
    setGoalError(null);
    setShowGoalForm(true);
  }

  function startEditGoal(g: ClientGoal) {
    setEditingGoalId(g.id);
    setGoalError(null);
    setGoalForm({
      title: g.title,
      metric_type: g.metric_type,
      exercise_id: g.exercise_id !== null ? String(g.exercise_id) : "",
      start_value: g.start_value !== null ? String(g.start_value) : "",
      start_date: g.start_date ?? todayIso(),
      target_value: g.target_value !== null ? String(g.target_value) : "",
      range_low: g.range_low !== null ? String(g.range_low) : "",
      range_high: g.range_high !== null ? String(g.range_high) : "",
      unit: g.unit ?? unit,
      target_date: g.target_date ?? "",
      notes: g.notes ?? "",
    });
    setShowGoalForm(true);
  }

  async function saveMyGoal(e: FormEvent) {
    e.preventDefault();
    setGoalError(null);
    if (!goalForm.title.trim() || !goalForm.target_date) {
      setGoalError("Title and target date are required.");
      return;
    }
    const hasRange = goalForm.range_low !== "" && goalForm.range_high !== "";
    if (!goalForm.target_value && !hasRange) {
      setGoalError("Enter a target value or a low/high range.");
      return;
    }
    if (hasRange && Number(goalForm.range_low) >= Number(goalForm.range_high)) {
      setGoalError("Range low must be less than range high.");
      return;
    }
    if (goalMetricMeta?.exercise && !goalForm.exercise_id) {
      setGoalError("Choose an exercise for this goal.");
      return;
    }
    setGoalBusy(true);
    try {
      if (editingGoalId !== null) {
        await updateMyGoal(editingGoalId, {
          title: goalForm.title.trim(),
          start_value: goalForm.start_value !== "" ? Number(goalForm.start_value) : undefined,
          start_date: goalForm.start_date || undefined,
          target_value: goalForm.target_value !== "" ? Number(goalForm.target_value) : undefined,
          range_low: hasRange ? Number(goalForm.range_low) : undefined,
          range_high: hasRange ? Number(goalForm.range_high) : undefined,
          unit: goalForm.unit || undefined,
          target_date: goalForm.target_date,
          notes: goalForm.notes.trim() || undefined,
        });
      } else {
        const ex = goalExercises.find((x) => x.id === Number(goalForm.exercise_id));
        await createMyGoal({
          title: goalForm.title.trim(),
          category: goalMetricMeta?.exercise
            ? "strength"
            : goalForm.metric_type.startsWith("body") || goalForm.metric_type.startsWith("dexa")
              ? "body"
              : "custom",
          metric_type: goalForm.metric_type as ClientGoal["metric_type"],
          exercise_id: goalMetricMeta?.exercise && ex ? ex.id : undefined,
          exercise_name: goalMetricMeta?.exercise && ex ? ex.name : undefined,
          start_value: goalForm.start_value !== "" ? Number(goalForm.start_value) : undefined,
          start_date: goalForm.start_date || undefined,
          target_value: goalForm.target_value !== "" ? Number(goalForm.target_value) : undefined,
          range_low: hasRange ? Number(goalForm.range_low) : undefined,
          range_high: hasRange ? Number(goalForm.range_high) : undefined,
          unit: goalForm.unit || undefined,
          target_date: goalForm.target_date,
          notes: goalForm.notes.trim() || undefined,
        });
      }
      closeGoalForm();
      await loadExtras();
    } catch (err) {
      setGoalError(errorMessage(err));
    } finally {
      setGoalBusy(false);
    }
  }

  async function removeMyGoal(g: ClientGoal) {
    if (!window.confirm(`Delete goal "${g.title}"?`)) return;
    try {
      await deleteMyGoal(g.id);
      await loadExtras();
    } catch (err) {
      setGoalError(errorMessage(err));
    }
  }

  const periodLabel =
    period === "all"
      ? "All time"
      : period === "week"
        ? "Last 7 days"
        : period === "month"
          ? "Last 30 days"
          : period === "year"
            ? "Last 12 months"
            : `${customStart || "Start"} – ${customEnd || "Today"}`;

  const periodControls = (extra?: ReactNode) => (
    <div className="card stats-controls-bar">
      <div className="stats-controls-group" role="group" aria-label="Period">
        {(
          [
            ["all", "All"],
            ["week", "Week"],
            ["month", "Month"],
            ["year", "Year"],
            ["custom", "Custom"],
          ] as const
        ).map(([key, label]) => (
          <button
            key={key}
            type="button"
            className={"pill" + (period === key ? " active" : "")}
            aria-pressed={period === key}
            onClick={() => setPeriod(key)}
          >
            {label}
          </button>
        ))}
      </div>
      {extra}
      {period === "custom" && (
        <div className="stats-date-range stats-controls-dates">
          <label className="stats-date-field">
            <span className="muted small">Start</span>
            <input type="date" className="input" value={customStart} max={customEnd || undefined} onChange={(e) => setCustomStart(e.target.value)} />
          </label>
          <label className="stats-date-field">
            <span className="muted small">End</span>
            <input type="date" className="input" value={customEnd} min={customStart || undefined} onChange={(e) => setCustomEnd(e.target.value)} />
          </label>
        </div>
      )}
    </div>
  );

  const activeGoals = goals.filter((g) => g.status === "active");
  const endedGoals = goals.filter((g) => g.status !== "active");
  const recentEndedGoals = endedGoals.filter(goalEndedWithin30Days);
  const olderEndedGoals = endedGoals.filter((g) => !goalEndedWithin30Days(g));

  const periodAssignments = assignments.filter((a) => {
    const d = a.scheduled_date ?? a.start_date;
    if (!d) return false;
    if (a.scheduled_date) return d >= startDate && d <= endDate;
    const aStart = a.start_date ?? d;
    const aEnd = a.end_date ?? aStart;
    return aStart <= endDate && aEnd >= startDate;
  });
  const completedAssignments = periodAssignments.filter((a) => a.completed_at).length;
  const assignPct = periodAssignments.length > 0 ? Math.round((completedAssignments / periodAssignments.length) * 100) : 0;

  const progressionGoal = useMemo(() => {
    const ex = stats?.progression_exercise?.toLowerCase();
    if (!ex) return null;
    const types =
      progMetric === "max_weight"
        ? ["exercise_max_weight", "exercise_1rm"]
        : progMetric === "est_1rm"
          ? ["exercise_e1rm"]
          : ["exercise_volume"];
    return (
      goals.find(
        (g) =>
          g.status === "active" &&
          types.includes(g.metric_type) &&
          (g.exercise_name ?? "").toLowerCase() === ex,
      ) ?? null
    );
  }, [goals, stats?.progression_exercise, progMetric]);
  const goalExerciseNames = useMemo(
    () =>
      goals
        .filter((g) => g.status === "active" && g.exercise_name)
        .map((g) => g.exercise_name as string),
    [goals],
  );
  const progressionGoalLine = useMemo(() => {
    if (!progressionGoal) return null;
    const value = progressionGoal.target_value ?? progressionGoal.range_low;
    if (value === null) return null;
    return {
      value,
      label: `Goal ${formatNumber(value)} ${progressionGoal.unit ?? stats?.unit ?? ""}`,
    };
  }, [progressionGoal, stats?.unit]);

  const bodyGoal = useMemo(() => {
    const type =
      bodyMetric === "weight" ? "body_weight" : bodyMetric === "body_fat" ? "body_fat" : bodyMetric;
    return goals.find((g) => g.status === "active" && g.metric_type === type) ?? null;
  }, [goals, bodyMetric]);
  const bodyGoalMetrics = useMemo(
    () =>
      goals
        .filter((g) => g.status === "active")
        .map((g) => {
          if (g.metric_type === "body_weight") return "weight" as BodyMetricKey;
          if (g.metric_type === "body_fat") return "body_fat" as BodyMetricKey;
          if (
            g.metric_type === "dexa_lean_mass" ||
            g.metric_type === "dexa_fat_mass" ||
            g.metric_type === "dexa_vat" ||
            g.metric_type === "dexa_bone_density"
          ) {
            return g.metric_type as BodyMetricKey;
          }
          return null;
        })
        .filter((m): m is BodyMetricKey => m !== null),
    [goals],
  );

  return (
    <section className="screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Progress</h2>
      </div>
      <div className="filter-pills" role="tablist" aria-label="Progress sections">
        {(
          [
            ["overview", "Overview"],
            ["consistency", "Consistency"],
            ["strength", "Strength"],
            ["body", "Body"],
          ] as const
        ).map(([key, label]) => (
          <button
            key={key}
            type="button"
            role="tab"
            aria-selected={tab === key}
            className={"pill" + (tab === key ? " active" : "")}
            onClick={() => setTab(key)}
          >
            {label}
          </button>
        ))}
      </div>

      {tab === "overview" && (
        <>
          <div className="card self-goals-card">
            <div className="dashboard-card-head">
              <h3 className="section-title">My goals</h3>
              <button
                type="button"
                className="btn small primary"
                onClick={() => (showGoalForm ? closeGoalForm() : startAddGoal())}
              >
                {showGoalForm ? "Cancel" : "Add goal"}
              </button>
            </div>
            {goalError && <p className="error-text">{goalError}</p>}
            {showGoalForm && (
              <form className="client-profile-form my-goal-form" onSubmit={(e) => void saveMyGoal(e)}>
                <label className="small profile-wide">Title
                  <input className="input" placeholder="e.g. Reach 175 lb" value={goalForm.title} onChange={(e) => setGoalForm({ ...goalForm, title: e.target.value })} required />
                </label>
                {editingGoalId !== null && (
                  <p className="muted small profile-wide">Editing “{goalForm.title}” — metric/exercise stay fixed.</p>
                )}
                <label className="small">Metric
                  <select className="input" disabled={editingGoalId !== null} value={goalForm.metric_type} onChange={(e) => setGoalForm({ ...goalForm, metric_type: e.target.value })}>
                    {GOAL_METRIC_OPTIONS.map((m) => (
                      <option key={m.value} value={m.value}>{m.label}</option>
                    ))}
                  </select>
                </label>
                {goalMetricMeta?.exercise && (
                  <label className="small">Exercise
                    <select className="input" disabled={editingGoalId !== null} value={goalForm.exercise_id} onChange={(e) => setGoalForm({ ...goalForm, exercise_id: e.target.value })}>
                      <option value="">Choose exercise…</option>
                      {goalExercises.map((ex) => (
                        <option key={ex.id} value={ex.id}>{ex.name}</option>
                      ))}
                    </select>
                  </label>
                )}
                <label className="small">Baseline value
                  <input className="input" type="number" step="0.1" value={goalForm.start_value} onChange={(e) => setGoalForm({ ...goalForm, start_value: e.target.value })} />
                </label>
                <label className="small">Baseline date
                  <input className="input" type="date" value={goalForm.start_date} onChange={(e) => setGoalForm({ ...goalForm, start_date: e.target.value })} />
                </label>
                <label className="small">Target value
                  <input className="input" type="number" step="0.1" value={goalForm.target_value} onChange={(e) => setGoalForm({ ...goalForm, target_value: e.target.value })} />
                </label>
                <label className="small">Range low (optional)
                  <input className="input" type="number" step="0.1" value={goalForm.range_low} onChange={(e) => setGoalForm({ ...goalForm, range_low: e.target.value })} />
                </label>
                <label className="small">Range high (optional)
                  <input className="input" type="number" step="0.1" value={goalForm.range_high} onChange={(e) => setGoalForm({ ...goalForm, range_high: e.target.value })} />
                </label>
                <label className="small">Unit
                  <select className="input" value={goalForm.unit} onChange={(e) => setGoalForm({ ...goalForm, unit: e.target.value })}>
                    <option value="lb">lb</option>
                    <option value="kg">kg</option>
                    <option value="%">%</option>
                    <option value="reps">reps</option>
                    <option value="cm²">cm²</option>
                    <option value="g/cm²">g/cm²</option>
                  </select>
                </label>
                <label className="small">Target date
                  <input className="input" type="date" value={goalForm.target_date} onChange={(e) => setGoalForm({ ...goalForm, target_date: e.target.value })} required />
                </label>
                <label className="small profile-wide">Notes
                  <input className="input" value={goalForm.notes} onChange={(e) => setGoalForm({ ...goalForm, notes: e.target.value })} />
                </label>
                <button type="submit" className="btn primary" disabled={goalBusy}>
                  {goalBusy ? "Saving…" : editingGoalId !== null ? "Save changes" : "Save goal"}
                </button>
                <p className="muted small profile-wide">Your coach can review and adjust targets to keep them realistic.</p>
              </form>
            )}
            {activeGoals.length === 0 && recentEndedGoals.length === 0 ? (
              <p className="muted small">No goals yet — add one above, and your coach can refine it.</p>
            ) : (
              <div className="goals-list">
                {[...activeGoals, ...recentEndedGoals].map((g) => (
                  <div key={g.id} className="goal-row">
                    <GoalProgressView goal={g} />
                    <div className="goal-client-actions">
                      <button type="button" className="btn small" onClick={() => startEditGoal(g)}>Edit</button>
                      <button type="button" className="btn small danger-outline" onClick={() => void removeMyGoal(g)}>Delete</button>
                    </div>
                  </div>
                ))}
              </div>
            )}
            {recentEndedGoals.length > 0 && activeGoals.length === 0 && (
              <p className="muted small">Recently completed / ended goals stay here for 30 days.</p>
            )}
            {olderEndedGoals.length > 0 && (
              <details className="goal-ended-details">
                <summary className="small muted">Completed / ended goals ({olderEndedGoals.length})</summary>
                <div className="goals-list">
                  {olderEndedGoals.map((g) => (
                    <GoalProgressView key={g.id} goal={g} />
                  ))}
                </div>
              </details>
            )}
          </div>

          <WeeklyCheckinCard />
          {periodControls()}
          {statsError !== null && <p className="error-text">{errorMessage(statsError)}</p>}
          <div className="stats-grid">
            <div className="card stat">
              <span className="stat-value">{stats?.total_workouts ?? "—"}</span>
              <span className="muted small">Workouts · {periodLabel} <InfoTip text="Number of sessions you logged during the selected period." /></span>
            </div>
            <div className="card stat">
              <span className="stat-value">{stats?.completed_sets ?? "—"}</span>
              <span className="muted small">Completed sets <InfoTip text="Set rows you checked off as completed in the selected period." /></span>
            </div>
            <div className="card stat">
              <span className="stat-value">{stats?.weekly_streak ?? "—"}</span>
              <span className="muted small">Weekly streak <InfoTip text="Consecutive weeks up to now with at least one logged workout." /></span>
            </div>
            <div className="card stat">
              <span className="stat-value">{periodAssignments.length > 0 ? `${completedAssignments}/${periodAssignments.length}` : "—"}</span>
              <span className="muted small">Assigned completed{periodAssignments.length > 0 ? ` (${assignPct}%)` : ""} <InfoTip text="Assigned workouts you started/logged ÷ assigned workouts scheduled in the period." /></span>
            </div>
          </div>
          {periodAssignments.length > 0 && (
            <div className="card plan-program-card">
              <div className="program-card-head">
                <strong>Assigned workouts</strong>
                <span className="muted small">{completedAssignments} of {periodAssignments.length} completed</span>
              </div>
              <div className="plan-progress-track" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={assignPct}>
                <div className="plan-progress-fill" style={{ width: `${assignPct}%` }} />
              </div>
            </div>
          )}
          {stats && stats.best_weights.length > 0 && (
            <div className="card">
              <h3 className="section-title">Recent PRs / best lifts</h3>
              <ul className="best-list">
                {stats.best_weights.slice(0, 5).map((b) => (
                  <li key={b.exercise_name}>
                    <div className="best-row-left">
                      <span>{b.exercise_name}</span>
                      <span className="muted small">{formatShortDate(b.session_date)}</span>
                    </div>
                    <strong>{formatNumber(b.weight)} {b.unit}{b.reps !== null ? ` × ${b.reps}` : ""}</strong>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </>
      )}

      {tab === "consistency" && (
        <>
          {periodControls()}
          <ConsistencyPanel startDate={startDate} endDate={endDate} />
        </>
      )}

      {tab === "strength" && (
        <>
          {periodControls(
            <div className="stats-controls-group" role="group" aria-label="Progression metric">
              {(
                [
                  ["max_weight", "Max weight"],
                  ["est_1rm", "Est. 1RM"],
                  ["volume", "Volume"],
                ] as const
              ).map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  className={"pill" + (progMetric === key ? " active" : "")}
                  aria-pressed={progMetric === key}
                  onClick={() => setProgMetric(key)}
                >
                  {label}
                </button>
              ))}
            </div>,
          )}
          {statsError !== null && <p className="error-text">{errorMessage(statsError)}</p>}
          {stats && (
            <>
              <ProgressionChart
                exerciseName={stats.progression_exercise}
                exercises={stats.exercises ?? []}
                points={stats.progression ?? []}
                unit={stats.unit}
                metric={progMetric}
                periodLabel={periodLabel}
                goalLine={progressionGoalLine}
                goal={progressionGoal}
                goalExercises={goalExerciseNames}
                onExerciseChange={setSelectedExercise}
              />
              <div className="card">
                <h3 className="section-title">Personal records ({stats.unit})</h3>
                {(stats.best_weights ?? []).length === 0 ? (
                  <p className="muted small">No weighted sets logged yet.</p>
                ) : (
                  <ul className="best-list">
                    {stats.best_weights.map((b) => (
                      <li key={b.exercise_name}>
                        <div className="best-row-left">
                          <span>{b.exercise_name}</span>
                          <span className="muted small">{formatShortDate(b.session_date)}</span>
                        </div>
                        <span>
                          <strong>{formatNumber(b.weight)} {b.unit}</strong>
                          {b.reps !== null && <span className="muted small"> × {b.reps}</span>}
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </>
          )}
        </>
      )}

      {tab === "body" && (
        <>
          {periodControls()}
          <ClientBodyTrendsChart
            metrics={metrics}
            dexaScans={dexaScans}
            metric={bodyMetric}
            unit={unit}
            startDate={startDate}
            endDate={endDate}
            goal={bodyGoal}
            showRaw={showRaw}
            periodLabel={periodLabel}
            goalMetrics={bodyGoalMetrics}
            onMetricChange={setBodyMetric}
            onShowRawChange={setShowRaw}
          />
          <DexaImportPanel scans={dexaScans} onChanged={() => void loadExtras()} />
          <SelfBodyMetricsPanel userId={currentUserId} unit={unit} onChanged={() => void loadExtras()} />
        </>
      )}
    </section>
  );
}
