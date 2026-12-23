import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { FormEvent } from "react";
import { createPortal } from "react-dom";
import {
  ApiError,
  addRosterClient,
  addSessionComment,
  copySession,
  createAssignment,
  createBlock,
  createExercise,
  createSession,
  createSet,
  createTemplate,
  deleteAssignment,
  deleteBlock,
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
  getTrainerRoster,
  importTrainHeroicBatch,
  listAssignments,
  listSignupRequests,
  listExercises,
  listSessions,
  listTemplates,
  respondCoachLink,
  setSessionReviewed,
  updateTemplate,
  login,
  logout,
  parseTrainHeroicCsv,
  recoveryCheck,
  purgeFlaggedRequests,
  register,
  rejectSignupRequest,
  requestAccess,
  resetSession,
  restoreSession,
  saveSessionAsTemplate,
  setTemplateScheduleDay,
  updateAssignment,
  updateBlock,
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
  ExercisePrBest,
  MuscleGroup,
  ProgressionPoint,
  RosterClient,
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
  YearlyStat,
  UpdateSetRequest,
  User,
  WeightUnit,
  WorkoutSet,
} from "./api";
import { GOAL_LABELS, GOALS, MUSCLE_GROUPS } from "./api";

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

function computeSetPr(set: WorkoutSet, prBest: ExercisePrBest | null | undefined): string | null {
  if (!set.completed || set.set_type === "warmup") return null;
  if (set.weight === null || set.reps === null || set.weight <= 0 || set.reps <= 0) return null;
  if (!prBest) return null; // Need prior history to celebrate beating a PR
  const e1rm = Math.round(set.weight * (1 + set.reps / 30) * 10) / 10;
  if (prBest.best_weight !== null && set.weight > prBest.best_weight) return "Weight PR";
  if (prBest.best_e1rm !== null && e1rm > prBest.best_e1rm) return "1RM PR";
  const vol = Math.round(set.weight * set.reps * 10) / 10;
  if (prBest.best_volume !== null && vol > prBest.best_volume) return "Vol PR";
  return null;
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

  if (currentUser === null) {
    return <AuthScreen onAuthenticated={setCurrentUser} />;
  }

  return (
    <WorkoutApp
      key={currentUser.id}
      currentUser={currentUser}
      onUserUpdated={setCurrentUser}
      onLoggedOut={() => setCurrentUser(null)}
    />
  );
}

type AuthMode = "signin" | "setup" | "request" | "code";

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
    if (mode === "request") {
      setBusy(true);
      try {
        const res = await requestAccess(email.trim(), website);
        setRequested(res.message);
      } catch (err) {
        setError(errorMessage(err));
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
          ? await login({ email: email.trim(), password })
          : await register({
              name: name.trim(),
              email: email.trim(),
              password,
              phone: phone.trim() === "" ? undefined : phone.trim(),
              invite_code: mode === "code" ? inviteCode.trim() : undefined,
            });
      onAuthenticated(user);
    } catch (err) {
      setError(errorMessage(err));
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
              <button type="submit" className="btn primary auth-submit" disabled={busy}>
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

            <button type="submit" className="btn primary auth-submit" disabled={busy}>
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
  onClose,
  onUserUpdated,
  onLoggedOut,
}: {
  user: User;
  onClose: () => void;
  onUserUpdated: (user: User) => void;
  onLoggedOut: () => void;
}) {
  const [name, setName] = useState(user.name);
  const [phone, setPhone] = useState(user.phone ?? "");
  const [profileBusy, setProfileBusy] = useState(false);
  const [profileMsg, setProfileMsg] = useState<string | null>(null);
  const [profileError, setProfileError] = useState<string | null>(null);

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
      const updated = await updateMe({ name: name.trim(), phone: phone.trim() });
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

  return (
    <div className="wizard-overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="card account-modal" role="dialog" aria-modal="true" aria-label="Account">
        <div className="account-top">
          <h2>Account</h2>
          <button type="button" className="btn link" onClick={onClose} aria-label="Close account">
            ✕
          </button>
        </div>
        <p className="muted small account-meta">
          {user.email} · {user.role === "trainer" ? "Trainer" : "Client"}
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
          {profileError !== null && <p className="auth-error">{profileError}</p>}
          {profileMsg !== null && <p className="auth-ok">{profileMsg}</p>}
          <button type="submit" className="btn primary" disabled={profileBusy}>
            {profileBusy ? "Saving…" : "Save Profile"}
          </button>
        </form>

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
    </div>
  );
}

type Screen = "today" | "templates" | "history" | "exercises" | "clients" | "client" | "programs";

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

  const [screen, setScreen] = useState<Screen>(currentUser.role === "trainer" ? "clients" : "today");
  const [selectedClientId, setSelectedClientId] = useState<number | null>(null);
  const [selectedDate, setSelectedDate] = useState<string>(todayIso());
  const [myAssignments, setMyAssignments] = useState<Assignment[]>([]);
  const [coachLinks, setCoachLinks] = useState<CoachLink[]>([]);
  // Which session tab is open on the selected day (null = first one).
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [detail, setDetail] = useState<SessionDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<unknown>(null);

  // Settings (saved to the user's account in the database).
  const [defaultUnit, setDefaultUnit] = useState<WeightUnit>(currentUser.default_weight_unit ?? "lb");
  const [defaultRest, setDefaultRest] = useState<number>(currentUser.default_rest_sec ?? 90);
  const [warnMinutes, setWarnMinutes] = useState<number>(currentUser.warn_minutes ?? 75);

  useEffect(() => {
    setDefaultUnit(currentUser.default_weight_unit ?? "lb");
    setDefaultRest(currentUser.default_rest_sec ?? 90);
    setWarnMinutes(currentUser.warn_minutes ?? 75);
  }, [currentUser.default_weight_unit, currentUser.default_rest_sec, currentUser.warn_minutes]);

  // Collapsible sidebar: remembered in this browser; open by default on wide screens,
  // closed by default on narrow (phone) screens.
  const [sidebarOpen, setSidebarOpen] = useState<boolean>(loadSidebarOpen);
  const [narrow, setNarrow] = useState<boolean>(isNarrowScreen);
  const drawerRef = useRef<HTMLElement | null>(null);

  // Pre-session wizard; presetTemplate is set by "Use template".
  const [wizardOpen, setWizardOpen] = useState(false);
  const [presetTemplate, setPresetTemplate] = useState<WorkoutTemplate | null>(null);
  const [presetAssignmentId, setPresetAssignmentId] = useState<number | null>(null);
  const [timerKick, setTimerKick] = useState(0);

  const [accountOpen, setAccountOpen] = useState(false);
  const [adminOpen, setAdminOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);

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

  useEffect(() => {
    listAssignments()
      .then((list) => setMyAssignments(Array.isArray(list) ? list : []))
      .catch(() => {});
    getCoachLinks()
      .then((list) => setCoachLinks(Array.isArray(list) ? list : []))
      .catch(() => {});
  }, [currentUser.id]);

  async function respondCoach(linkId: number, action: "accept" | "decline" | "end") {
    await respondCoachLink(linkId, action);
    setCoachLinks(await getCoachLinks());
    if (action === "accept") {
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

  const plannedEntry = scheduleByDay.get(weekdayIndex(selectedDate)) ?? null;
  const plannedTemplate = plannedEntry
    ? templates.find((t) => t.id === plannedEntry.template_id) ?? null
    : null;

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
    const tag = document.activeElement?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    await syncOutbox();
    await loadSessions(true);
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
  }, [activeId, currentUser.id, loadSessions, syncOutbox]);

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

  const carouselTrackRef = useRef<HTMLDivElement | null>(null);
  const swipeRef = useRef<{ x: number; y: number; axis: "h" | "v" | null } | null>(null);
  const swipeBusyRef = useRef(false);

  function goToDay(date: string) {
    setSelectedDate(date);
    setSelectedId(null);
    setScreen("today");
  }

  function stepDay(delta: -1 | 1, animate = true) {
    const track = carouselTrackRef.current;
    if (!animate || !track || swipeBusyRef.current) {
      goToDay(shiftIsoDate(selectedDate, delta));
      return;
    }
    swipeBusyRef.current = true;
    track.style.transition = "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)";
    track.style.transform = delta < 0 ? "translate3d(0%, 0, 0)" : "translate3d(-66.6667%, 0, 0)";
    window.setTimeout(() => {
      track.style.transition = "none";
      track.style.transform = "translate3d(-33.3333%, 0, 0)";
      goToDay(shiftIsoDate(selectedDate, delta));
      swipeBusyRef.current = false;
    }, 220);
  }

  function openSessionOnDay(s: SessionSummary) {
    setSelectedDate(safeDate(s.session_date, s.created_at));
    setSelectedId(s.id);
    setScreen("today");
  }

  function openWizard(template: WorkoutTemplate | null, assignmentId: number | null = null) {
    setPresetTemplate(template);
    setPresetAssignmentId(assignmentId);
    setWizardOpen(true);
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

  async function handleSessionStarted(created: SessionSummary) {
    const safe = { ...created, session_date: safeDate(created.session_date, created.created_at) };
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

  const today = todayIso();
  const isToday = selectedDate === today;
  
  const navItems: { id: Screen; label: string }[] =
    currentUser.role === "trainer"
      ? [
          { id: "clients", label: "Clients" },
          { id: "programs", label: "Programs" },
          { id: "today", label: "Today" },
          { id: "templates", label: "Templates" },
          { id: "history", label: "History & Stats" },
          { id: "exercises", label: "Exercises" },
        ]
      : [
          { id: "today", label: "Today" },
          { id: "templates", label: "Templates" },
          { id: "history", label: "History & Stats" },
          { id: "exercises", label: "Exercises" },
        ];
  const pendingCoachLinks = coachLinks.filter((l) => l.status === "pending");
  const activeCoachLinks = coachLinks.filter((l) => l.status === "active");
  const selectedDateAssignments = myAssignments.filter((a) => assignmentMatchesDate(a, selectedDate));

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
        <h1>GymNote</h1>
        <span className="topbar-sub">Workout log</span>
        <TimersBar
          timerKick={timerKick}
          stopTimerKick={stopTimerKick}
          defaultRest={defaultRest}
          warnMinutes={warnMinutes}
          onElapsedChange={(sec) => {
            sessionElapsedRef.current = sec;
          }}
          onOverThreshold={() => {
            if (activeId !== null && detail && !detail.finished_at && overtimeDismissedForRef.current !== detail.id) {
              setOvertimeAsk(true);
            }
          }}
        />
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
              <button type="button" role="menuitem" onClick={() => { setMenuOpen(false); setAccountOpen(true); }}>
                Account
              </button>
              <button type="button" role="menuitem" onClick={() => { setMenuOpen(false); setSettingsOpen(true); }}>
                Settings
              </button>
              {currentUser.is_admin && (
                <button type="button" role="menuitem" onClick={() => { setMenuOpen(false); setAdminOpen(true); }}>
                  Admin
                </button>
              )}
              <button type="button" role="menuitem" className="menu-logout" onClick={() => void handleLogout()}>
                Log out
              </button>
            </div>
          )}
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
            <MonthCalendar
              sessionsByDate={sessionsByDate}
              scheduleByDay={scheduleByDay}
              selectedDate={selectedDate}
              onSelectDate={goToDay}
            />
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
                  {item.label}
                </button>
              ))}
            </nav>
        </div>
      </aside>

      <div className="layout">
        <main className="main">
          {(pendingCoachLinks.length > 0 || activeCoachLinks.length > 0) && (
            <div className="card coach-request-card">
              <h3 className="section-title">My Coaches</h3>
              <ul className="coach-link-list">
                {pendingCoachLinks.map((l) => (
                  <li key={l.relationship_id}>
                    <span>
                      <strong>{l.name}</strong> wants to coach you.
                    </span>
                    <span className="coach-link-actions">
                      <button type="button" className="btn small primary" onClick={() => void respondCoach(l.relationship_id, "accept")}>
                        Accept
                      </button>
                      <button type="button" className="btn small" onClick={() => void respondCoach(l.relationship_id, "decline")}>
                        Decline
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
                            void respondCoach(l.relationship_id, "end");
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
          )}

          {screen === "today" && selectedDateAssignments.length > 0 && (
            <div className="card assigned-today-card">
              <h3 className="section-title">Assigned for {formatDayCompact(selectedDate)}</h3>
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
                      onClick={() => openWizard(a.template, a.id)}
                    >
                      Start assigned workout
                    </button>
                  )}
                </div>
              ))}
            </div>
          )}

          {screen === "today" && (() => {
            const prevDate = shiftIsoDate(selectedDate, -1);
            const nextDate = shiftIsoDate(selectedDate, 1);
            return (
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
                    track.style.transform = `translate3d(calc(-33.3333% + ${dx}px), 0, 0)`;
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
                    track.style.transform = "translate3d(-33.3333%, 0, 0)";
                  }
                }}
                onTouchCancel={() => {
                  swipeRef.current = null;
                  const track = carouselTrackRef.current;
                  if (track) {
                    track.style.transition = "transform 180ms cubic-bezier(0.22, 1, 0.36, 1)";
                    track.style.transform = "translate3d(-33.3333%, 0, 0)";
                  }
                }}
              >
                <div ref={carouselTrackRef} className="day-carousel-track">
                  <div className="day-carousel-panel" aria-hidden="true">
                    <DayPeekPanel
                      date={prevDate}
                      sessions={sessionsByDate.get(prevDate) ?? []}
                      detailCache={detailCacheRef.current}
                      planned={scheduleByDay.get(weekdayIndex(prevDate)) ?? null}
                      defaultUnit={defaultUnit}
                      warnMinutes={warnMinutes}
                    />
                  </div>
                  <section className="day-carousel-panel today-view">
                    <div className="today-header">
                      <div className="today-actions-left">
                        {!isToday && selectedDate > today && (
                          <button
                            type="button"
                            className="pill today-jump-pill"
                            onClick={() => goToDay(today)}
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
                        <h2 className="day-title">{formatDayCompact(selectedDate)}</h2>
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
                        {!isToday && selectedDate < today && (
                          <button
                            type="button"
                            className="pill today-jump-pill"
                            onClick={() => goToDay(today)}
                            title="Jump back to today"
                          >
                            Today →
                          </button>
                        )}
                      </div>
                    </div>

              {sessionsLoading && <p className="muted">Loading sessions…</p>}
              {sessionsError !== null && <ErrorBox error={sessionsError} onRetry={() => void loadSessions()} />}

              {daySessions.length > 1 && (
                <div className="session-tabs" role="tablist" aria-label="Sessions on this day">
                  {daySessions.map((s) => (
                    <span key={s.id} className={"session-tab" + (s.id === activeId ? " active" : "")}>
                      <button
                        type="button"
                        role="tab"
                        aria-selected={s.id === activeId}
                        className="session-tab-btn"
                        onClick={() => setSelectedId(s.id)}
                      >
                        {s.title}
                      </button>
                      <DeleteSessionButton session={s} onDelete={handleDeleteSession} compact />
                    </span>
                  ))}
                </div>
              )}

              {!sessionsLoading && sessionsError === null && daySessions.length === 0 && (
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
                        onClick={() => openWizard(plannedTemplate)}
                      >
                        Start {plannedEntry.template_name}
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
                        onClick={() => openWizard(null)}
                      >
                        + Start Session
                      </button>
                    </>
                  )}
                </div>
              )}

              {detailLoading && activeId !== null && <p className="muted">Loading workout…</p>}
              {detailError !== null && (
                <ErrorBox error={detailError} onRetry={() => activeId !== null && void loadDetail(activeId)} />
              )}
              {detail && detail.id === activeId && !detailLoading && detailError === null && (
                <SessionView
                  detail={detail}
                  defaultUnit={defaultUnit}
                  warnMinutes={warnMinutes}
                  overtimeAsk={overtimeAsk}
                  onDismissOvertime={() => {
                    overtimeDismissedForRef.current = detail.id;
                    setOvertimeAsk(false);
                  }}
                  onFinishWorkout={() => {
                    setStopTimerKick((k) => k + 1);
                    setOvertimeAsk(false);
                    setPostSurveySession(detail);
                  }}
                  onBlockUpdated={replaceBlock}
                  onBlocksReordered={replaceBlocksOrder}
                  onSetUpdated={replaceSet}
                  onChanged={refreshDetail}
                  onSessionNotesSaved={handleSessionNotesSaved}
                  onMoved={handleSessionMoved}
                  onDelete={handleDeleteSession}
                  activeBlockId={activeBlockId}
                  onActiveBlockChange={setActiveBlockId}
                />
              )}
              {detail && detail.id === activeId && !detailLoading && detailError === null && (
                <SessionFeedbackPanel sessionId={detail.id} currentUser={currentUser} />
              )}

              {!sessionsLoading && sessionsError === null && daySessions.length > 0 && (
                <div className="add-another-session">
                  <button
                    type="button"
                    className="btn small"
                    onClick={() => openWizard(plannedTemplate)}
                  >
                    + Add another session
                  </button>
                </div>
              )}
                  </section>
                  <div className="day-carousel-panel" aria-hidden="true">
                    <DayPeekPanel
                      date={nextDate}
                      sessions={sessionsByDate.get(nextDate) ?? []}
                      detailCache={detailCacheRef.current}
                      planned={scheduleByDay.get(weekdayIndex(nextDate)) ?? null}
                      defaultUnit={defaultUnit}
                      warnMinutes={warnMinutes}
                    />
                  </div>
                </div>
              </div>
            );
          })()}

          {screen === "today" && detail && detail.id === activeId && !detailLoading && detailError === null && (
            <VoiceLogFab
              blocks={detail.blocks ?? []}
              activeBlockId={activeBlockId}
              onSelectBlock={setActiveBlockId}
              onSetUpdated={replaceSet}
              onChanged={refreshDetail}
            />
          )}

          {screen === "clients" && currentUser.role === "trainer" && (
            <TrainerClientsScreen
              onOpenClient={(c) => {
                setSelectedClientId(c.id);
                setScreen("client");
              }}
            />
          )}

          {screen === "client" && currentUser.role === "trainer" && selectedClientId !== null && (
            <TrainerClientScreen
              clientId={selectedClientId}
              currentUser={currentUser}
              defaultUnit={defaultUnit}
              warnMinutes={warnMinutes}
              onBack={() => setScreen("clients")}
            />
          )}

          {screen === "programs" && currentUser.role === "trainer" && <TrainerProgramsScreen />}

          {screen === "templates" && (
            <TemplatesScreen
              schedule={schedule}
              onScheduleUpdated={setSchedule}
              onTemplatesLoaded={setTemplates}
              onUse={(t) => openWizard(t)}
            />
          )}

          {screen === "history" && (
            <HistoryScreen
              userId={currentUser.id}
              unit={defaultUnit}
              sessions={sessions}
              onOpenSession={openSessionOnDay}
              onRestored={() => loadSessions()}
            />
          )}

          {screen === "exercises" && <ExercisesScreen />}
        </main>
      </div>

      {wizardOpen && (
        <PreSessionWizard
          date={selectedDate}
          defaultUnit={defaultUnit}
          userId={currentUser.id}
          sessions={sessions}
          presetTemplate={presetTemplate}
          assignmentId={presetAssignmentId}
          onCancel={() => {
            setWizardOpen(false);
            setPresetTemplate(null);
            setPresetAssignmentId(null);
          }}
          onStarted={handleSessionStarted}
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

      {accountOpen && (
        <AccountModal
          user={currentUser}
          onClose={() => setAccountOpen(false)}
          onUserUpdated={onUserUpdated}
          onLoggedOut={onLoggedOut}
        />
      )}

      {settingsOpen && (
        <SettingsModal
          defaultUnit={defaultUnit}
          defaultRest={defaultRest}
          warnMinutes={warnMinutes}
          isTrainer={currentUser.role === "trainer"}
          onUnit={changeDefaultUnit}
          onRest={changeDefaultRest}
          onWarn={changeWarnMinutes}
          onEnableTrainer={async () => {
            const updated = await updateMe({ role: "trainer" });
            onUserUpdated(updated);
            setScreen("clients");
          }}
          onDisableTrainer={async () => {
            const updated = await updateMe({ role: "client" });
            onUserUpdated(updated);
            setScreen("today");
          }}
          onClose={() => setSettingsOpen(false)}
        />
      )}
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

function SessionFeedbackPanel({
  sessionId,
  currentUser,
}: {
  sessionId: number;
  currentUser: User;
}) {
  const [feedback, setFeedback] = useState<SessionFeedback | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [text, setText] = useState("");
  const [saving, setSaving] = useState(false);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [editText, setEditText] = useState("");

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

  async function toggleReviewed(reviewed: boolean) {
    try {
      setFeedback(await setSessionReviewed(sessionId, reviewed));
    } catch (err) {
      setError(err);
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

  const isTrainer = currentUser.role === "trainer";
  const comments = feedback?.comments ?? [];

  return (
    <div className="card session-feedback-card">
      <div className="session-feedback-head">
        <h3 className="section-title">Coach Feedback</h3>
        {isTrainer ? (
          <button
            type="button"
            className={"btn small" + (feedback?.reviewed_at ? " primary" : "")}
            onClick={() => void toggleReviewed(!feedback?.reviewed_at)}
          >
            {feedback?.reviewed_at ? "✓ Reviewed" : "Mark reviewed"}
          </button>
        ) : feedback?.reviewed_at ? (
          <span className="badge">Reviewed by coach</span>
        ) : null}
      </div>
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
          placeholder={isTrainer ? "Leave feedback for this workout…" : "Reply to your coach…"}
          rows={2}
        />
        <button type="submit" className="btn small primary" disabled={saving || !text.trim()}>
          {saving ? "Sending…" : "Post"}
        </button>
      </form>
    </div>
  );
}

function TrainerClientsScreen({
  onOpenClient,
}: {
  onOpenClient: (client: RosterClient) => void;
}) {
  const [roster, setRoster] = useState<RosterClient[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [email, setEmail] = useState("");
  const [adding, setAdding] = useState(false);
  const [addMsg, setAddMsg] = useState<string | null>(null);
  const [search, setSearch] = useState("");

  const load = useCallback(async () => {
    try {
      setRoster(await getTrainerRoster());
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

  async function addClient(e: FormEvent) {
    e.preventDefault();
    if (!email.trim()) return;
    setAdding(true);
    setAddMsg(null);
    setError(null);
    try {
      await addRosterClient(email.trim());
      setEmail("");
      setAddMsg("Client request sent.");
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setAdding(false);
    }
  }

  const q = search.trim().toLowerCase();
  const matchesSearch = (r: RosterClient) =>
    !q || r.name.toLowerCase().includes(q) || r.email.toLowerCase().includes(q);
  const active = roster.filter((r) => r.status === "active" && matchesSearch(r));
  const pending = roster.filter((r) => r.status === "pending" && matchesSearch(r));
  const ended = roster.filter((r) => r.status === "ended" && matchesSearch(r));

  function renderClient(c: RosterClient) {
    return (
      <li key={c.relationship_id} className="card trainer-client-card">
        <div>
          <strong>{c.name}</strong> <span className="muted small">{c.email}</span>
          <div className="muted small">
            Last workout: {c.last_session_date ? formatShortDate(c.last_session_date) : "—"} ·{" "}
            {c.sessions_this_week} this week · {c.total_sessions} total
            {c.unreviewed_sessions > 0 && (
              <span className="badge unreviewed"> {c.unreviewed_sessions} unreviewed</span>
            )}
          </div>
        </div>
        {c.status === "active" && (
          <span className="coach-link-actions">
            <button type="button" className="btn small primary" onClick={() => onOpenClient(c)}>
              Open
            </button>
            <button
              type="button"
              className="btn small danger-outline"
              onClick={() => {
                if (!window.confirm("End coaching access for " + c.name + "?")) return;
                void respondCoachLink(c.relationship_id, "end").then(() => load());
              }}
            >
              End
            </button>
          </span>
        )}
        {c.status === "pending" && <span className="badge">Awaiting client</span>}
        {c.status === "ended" && <span className="badge muted-badge">Ended</span>}
      </li>
    );
  }

  return (
    <section className="screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Clients</h2>
        <button type="button" className="btn small" onClick={() => void load()}>
          ↻ Refresh
        </button>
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
        <button type="submit" className="btn primary" disabled={adding || !email.trim()}>
          {adding ? "Sending…" : "Add client"}
        </button>
      </form>
      <input
        type="search"
        className="input roster-search"
        placeholder="Search clients…"
        value={search}
        onChange={(e) => setSearch(e.target.value)}
        aria-label="Search clients"
      />
      {addMsg && <p className="muted small">{addMsg}</p>}
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {loading && <p className="muted">Loading clients…</p>}
      {!loading && roster.length === 0 && (
        <p className="muted">No clients yet. Add a client by email to send a coaching request.</p>
      )}
      {pending.length > 0 && (
        <>
          <h3 className="section-title">Pending ({pending.length})</h3>
          <ul className="trainer-client-list">{pending.map(renderClient)}</ul>
        </>
      )}
      <h3 className="section-title">Active ({active.length})</h3>
      <ul className="trainer-client-list">{active.map(renderClient)}</ul>
      {ended.length > 0 && (
        <>
          <h3 className="section-title">Ended ({ended.length})</h3>
          <ul className="trainer-client-list">{ended.map(renderClient)}</ul>
        </>
      )}
    </section>
  );
}

function TrainerClientScreen({
  clientId,
  currentUser,
  defaultUnit,
  warnMinutes,
  onBack,
}: {
  clientId: number;
  currentUser: User;
  defaultUnit: WeightUnit;
  warnMinutes: number;
  onBack: () => void;
}) {
  const [client, setClient] = useState<RosterClient | null>(null);
  const [tab, setTab] = useState<"overview" | "sessions" | "stats" | "program">("overview");
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [detail, setDetail] = useState<SessionDetail | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [assignments, setAssignments] = useState<Assignment[]>([]);
  const [templates, setTemplates] = useState<WorkoutTemplate[]>([]);
  const [wizardOpen, setWizardOpen] = useState(false);
  const [presetTemplate, setPresetTemplate] = useState<WorkoutTemplate | null>(null);
  const [postSurveySession, setPostSurveySession] = useState<SessionDetail | null>(null);

  const loadClient = useCallback(async () => {
    try {
      const [roster, sessionList, assignmentList, templateList, clientTemplateList] = await Promise.all([
        getTrainerRoster(),
        listSessions({ user_id: clientId }),
        listAssignments(clientId),
        listTemplates(),
        listTemplates({ user_id: clientId }),
      ]);
      setClient(roster.find((r) => r.id === clientId) ?? null);
      setSessions(Array.isArray(sessionList) ? sessionList.map((s) => ({ ...s, session_date: safeDate(s.session_date, s.created_at) })) : []);
      setAssignments(Array.isArray(assignmentList) ? assignmentList : []);
      const merged = new Map<number, WorkoutTemplate>();
      for (const t of [...(Array.isArray(templateList) ? templateList : []), ...(Array.isArray(clientTemplateList) ? clientTemplateList : [])]) {
        merged.set(t.id, t);
      }
      setTemplates(Array.from(merged.values()));
      setError(null);
    } catch (err) {
      setError(err);
    } finally {
      setLoading(false);
    }
  }, [clientId]);

  useEffect(() => {
    void loadClient();
  }, [loadClient]);

  async function refreshDetail(id: number) {
    try {
      const fresh = normalizeDetail(await getSession(id));
      setDetail(fresh);
    } catch (err) {
      setError(err);
    }
    await loadClient();
  }

  async function openSession(id: number) {
    setError(null);
    try {
      setDetail(normalizeDetail(await getSession(id)));
    } catch (err) {
      setError(err);
    }
  }

  async function deleteClientSession(s: SessionSummary) {
    try {
      await deleteSession(s.id);
      if (detail?.id === s.id) setDetail(null);
      await loadClient();
    } catch (err) {
      setError(err);
    }
  }

  const ordered = [...sessions].sort((a, b) =>
    a.session_date === b.session_date ? b.id - a.id : a.session_date < b.session_date ? 1 : -1,
  );

  return (
    <section className="screen trainer-client-screen">
      <div className="trainer-client-head">
        <button type="button" className="btn small" onClick={onBack}>
          ← Clients
        </button>
        <div>
          <h2 className="screen-title">{client?.name ?? "Client"}</h2>
          {client && <p className="muted small">{client.email}</p>}
        </div>
        <button
          type="button"
          className="btn primary"
          onClick={() => {
            setPresetTemplate(null);
            setWizardOpen(true);
          }}
        >
          + Start session
        </button>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {loading && <p className="muted">Loading client…</p>}
      <div className="plan-tabs" role="tablist">
        {([["overview", "Overview"], ["sessions", "Sessions"], ["stats", "Stats & History"], ["program", "Program"]] as const).map(
          ([key, label]) => (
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
          ),
        )}
      </div>

      {tab === "overview" && (
        <div className="card trainer-overview">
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
              <span className="muted small">Unreviewed</span>
            </div>
            <div className="card stat">
              <span className="stat-value">
                {client?.last_session_date ? formatShortDate(client.last_session_date) : "—"}
              </span>
              <span className="muted small">Last workout</span>
            </div>
          </div>
          <h3 className="section-title">Recent sessions</h3>
          <ul className="history-list">
            {ordered.slice(0, 5).map((s) => (
              <li key={s.id}>
                <button
                  type="button"
                  className="history-item"
                  onClick={() => {
                    setTab("sessions");
                    void openSession(s.id);
                  }}
                >
                  <span>
                    <strong>{s.title}</strong>
                    <span className="muted small"> · {formatDayLong(s.session_date)}</span>
                  </span>
                  {!s.finished_at && <span className="badge">In progress</span>}
                </button>
              </li>
            ))}
            {ordered.length === 0 && <li className="muted small">No sessions logged yet.</li>}
          </ul>
          <h3 className="section-title">Assignments</h3>
          <p className="small">
            {assignments.length} assigned · {assignments.filter((a) => a.completed_at).length} completed
          </p>
        </div>
      )}

      {tab === "sessions" && (detail ? (
        <div>
          <button type="button" className="btn small" onClick={() => setDetail(null)}>
            ← Sessions
          </button>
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
            onChanged={() => refreshDetail(detail.id)}
            onSessionNotesSaved={(id, notes) =>
              setDetail((d) => (d && d.id === id ? { ...d, notes } : d))
            }
            onMoved={async (moved) => {
              await loadClient();
              await refreshDetail(moved.id);
            }}
            onDelete={deleteClientSession}
          />
          <SessionFeedbackPanel sessionId={detail.id} currentUser={currentUser} />
        </div>
      ) : (
        <>
          <ul className="history-list trainer-session-list">
            {ordered.length === 0 && <li className="muted">No sessions logged yet.</li>}
            {ordered.map((s) => (
              <li key={s.id}>
                <button type="button" className="history-item" onClick={() => void openSession(s.id)}>
                  <span>
                    <strong>{s.title}</strong>
                    <span className="muted small"> · {formatDayLong(s.session_date)}</span>
                  </span>
                  {!s.finished_at && <span className="badge">In progress</span>}
                </button>
              </li>
            ))}
          </ul>
        </>
      ))}

      {tab === "stats" && (
        <HistoryScreen
          userId={clientId}
          clientId={clientId}
          unit={defaultUnit}
          sessions={sessions}
          onOpenSession={(s) => {
            setTab("sessions");
            void openSession(s.id);
          }}
          onRestored={() => loadClient()}
        />
      )}

      {tab === "program" && (
        <ClientProgramPanel
          clientId={clientId}
          templates={templates}
          assignments={assignments}
          onChanged={loadClient}
        />
      )}

      {wizardOpen && (
        <PreSessionWizard
          date={todayIso()}
          defaultUnit={defaultUnit}
          userId={clientId}
          sessions={sessions}
          presetTemplate={presetTemplate}
          onCancel={() => {
            setWizardOpen(false);
            setPresetTemplate(null);
          }}
          onStarted={async (created) => {
            setWizardOpen(false);
            setPresetTemplate(null);
            setTab("sessions");
            await loadClient();
            await openSession(created.id);
          }}
        />
      )}

      {postSurveySession && (
        <PostWorkoutModal
          session={postSurveySession}
          initialElapsedSec={0}
          onClose={() => setPostSurveySession(null)}
          onSaved={async () => {
            if (postSurveySession) await refreshDetail(postSurveySession.id);
          }}
        />
      )}
    </section>
  );
}

function ClientProgramPanel({
  clientId,
  templates,
  assignments,
  onChanged,
}: {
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
        await createAssignment({ client_id: clientId, ...payload });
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
                  {t.name}{t.is_builtin ? " (starter)" : ""}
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
  exercise_name: string;
  default_sets: number;
  block_type: "strength" | "conditioning";
};

function TrainerProgramsScreen() {
  const [templates, setTemplates] = useState<WorkoutTemplate[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [editingId, setEditingId] = useState<number | "new" | null>(null);
  const [name, setName] = useState("");
  const [goal, setGoal] = useState<Goal>("custom");
  const [blocks, setBlocks] = useState<EditableTemplateBlock[]>([]);
  const [saving, setSaving] = useState(false);

  const load = useCallback(async () => {
    try {
      const list = await listTemplates();
      setTemplates(Array.isArray(list) ? list : []);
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

  const custom = templates.filter((t) => !t.is_builtin);

  function startNew() {
    setEditingId("new");
    setName("");
    setGoal("custom");
    setBlocks([{ exercise_name: "", default_sets: 3, block_type: "strength" }]);
  }

  function startEdit(t: WorkoutTemplate) {
    setEditingId(t.id);
    setName(t.name);
    setGoal(t.goal);
    setBlocks(
      (t.blocks ?? []).map((b) => ({
        exercise_name: b.exercise_name,
        default_sets: b.default_sets,
        block_type: b.block_type === "conditioning" ? "conditioning" : "strength",
      })),
    );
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

  async function save(e: FormEvent) {
    e.preventDefault();
    if (!name.trim() || editingId === null) return;
    setSaving(true);
    setError(null);
    try {
      const payload = {
        name: name.trim(),
        goal,
        blocks: blocks
          .filter((b) => b.exercise_name.trim())
          .map((b) => ({
            exercise_name: b.exercise_name.trim(),
            default_sets: Math.max(0, Number(b.default_sets) || 0),
            block_type: b.block_type,
          })),
      };
      if (editingId === "new") await createTemplate(payload);
      else await updateTemplate(editingId, payload);
      setEditingId(null);
      await load();
    } catch (err) {
      setError(err);
    } finally {
      setSaving(false);
    }
  }

  return (
    <section className="screen">
      <div className="trainer-client-head">
        <h2 className="screen-title">Programs</h2>
        <button type="button" className="btn primary" onClick={startNew}>
          + New template
        </button>
      </div>
      {error !== null && <p className="error-text">{errorMessage(error)}</p>}
      {editingId !== null && (
        <form className="card template-editor" onSubmit={(e) => void save(e)}>
          <h3 className="section-title">{editingId === "new" ? "New Template" : "Edit Template"}</h3>
          <div className="assignment-form-grid">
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
          </div>
          <ul className="template-editor-blocks">
            {blocks.map((b, idx) => (
              <li key={idx}>
                <input
                  className="input"
                  placeholder="Exercise name"
                  value={b.exercise_name}
                  onChange={(e) => updateBlock(idx, { exercise_name: e.target.value })}
                />
                <input
                  className="input"
                  type="number"
                  min={0}
                  max={50}
                  value={b.default_sets}
                  onChange={(e) => updateBlock(idx, { default_sets: Number(e.target.value) })}
                  aria-label="Default sets"
                />
                <select
                  className="input"
                  value={b.block_type}
                  onChange={(e) => updateBlock(idx, { block_type: e.target.value as "strength" | "conditioning" })}
                >
                  <option value="strength">Strength</option>
                  <option value="conditioning">Conditioning</option>
                </select>
                <button type="button" className="btn icon" onClick={() => moveBlock(idx, -1)} aria-label="Move up">↑</button>
                <button type="button" className="btn icon" onClick={() => moveBlock(idx, 1)} aria-label="Move down">↓</button>
                <button type="button" className="btn icon" onClick={() => setBlocks((cur) => cur.filter((_, i) => i !== idx))} aria-label="Remove">✕</button>
              </li>
            ))}
          </ul>
          <div className="survey-actions">
            <button
              type="button"
              className="btn small"
              onClick={() => setBlocks((cur) => [...cur, { exercise_name: "", default_sets: 3, block_type: "strength" }])}
            >
              + Add exercise
            </button>
            <button type="submit" className="btn primary" disabled={saving}>
              {saving ? "Saving…" : "Save template"}
            </button>
            <button type="button" className="btn" onClick={() => setEditingId(null)}>
              Cancel
            </button>
          </div>
        </form>
      )}
      {loading && <p className="muted">Loading templates…</p>}
      <ul className="template-grid">
        {custom.map((t) => (
          <li key={t.id} className="card template-card">
            <div className="template-card-head">
              <strong>{t.name}</strong>
              <span className="badge">{GOAL_LABELS[t.goal] ?? t.goal}</span>
            </div>
            <ul className="template-exercises">
              {(t.blocks ?? []).map((b) => (
                <li key={b.id}>
                  {b.exercise_name} <span className="muted small">×{b.default_sets}</span>
                </li>
              ))}
            </ul>
            <div className="survey-actions">
              <button type="button" className="btn small" onClick={() => startEdit(t)}>
                Edit
              </button>
              <button
                type="button"
                className="btn small danger-outline"
                onClick={async () => {
                  if (!window.confirm("Archive template " + t.name + "?")) return;
                  await deleteTemplate(t.id);
                  await load();
                }}
              >
                Delete
              </button>
            </div>
          </li>
        ))}
      </ul>
      {!loading && custom.length === 0 && (
        <p className="muted">No custom templates yet. Create one to assign to clients.</p>
      )}
    </section>
  );
}

function SettingsModal({
  defaultUnit,
  defaultRest,
  warnMinutes,
  isTrainer,
  onUnit,
  onRest,
  onWarn,
  onEnableTrainer,
  onDisableTrainer,
  onClose,
}: {
  defaultUnit: WeightUnit;
  defaultRest: number;
  warnMinutes: number;
  isTrainer: boolean;
  onUnit: (u: WeightUnit) => void;
  onRest: (s: number) => void;
  onWarn: (m: number) => void;
  onEnableTrainer: () => Promise<void>;
  onDisableTrainer: () => Promise<void>;
  onClose: () => void;
}) {
  const [enablingTrainer, setEnablingTrainer] = useState(false);
  const [trainerError, setTrainerError] = useState<unknown>(null);

  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [onClose]);

  return (
    <div className="wizard-overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="card account-modal" role="dialog" aria-modal="true" aria-label="Settings">
        <div className="account-top">
          <h2>Settings</h2>
          <button type="button" className="btn link" onClick={onClose} aria-label="Close settings">
            ✕
          </button>
        </div>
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
          <span>
            Trainer mode
            <br />
            <span className="muted small">Coach clients and manage programs. Your own workout log stays available.</span>
          </span>
          <button
            type="button"
            className={"btn small" + (isTrainer ? "" : " primary")}
            disabled={enablingTrainer}
            onClick={async () => {
              setEnablingTrainer(true);
              setTrainerError(null);
              try {
                if (isTrainer) await onDisableTrainer();
                else await onEnableTrainer();
                onClose();
              } catch (err) {
                setTrainerError(err);
              } finally {
                setEnablingTrainer(false);
              }
            }}
          >
            {enablingTrainer ? "Saving…" : isTrainer ? "Disable" : "Enable"}
          </button>
        </div>
        {trainerError !== null && <p className="error-text">{errorMessage(trainerError)}</p>}
        <p className="muted small">Settings are saved to your account.</p>
      </div>
    </div>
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
  const [tab, setTab] = useState<"mine" | "starters">("mine");
  const [templates, setTemplates] = useState<WorkoutTemplate[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const [savingDay, setSavingDay] = useState<number | null>(null);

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

  return (
    <section className="screen">
      <h2 className="screen-title">Templates</h2>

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
      </div>

      <div className="plan-tabs" role="tablist">
        {(
          [
            ["mine", "My Templates"],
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
        <p className="muted">
          {tab === "mine"
            ? "No saved templates yet. Use \"Save as Template\" inside a session to add one."
            : "No starter templates."}
        </p>
      )}
      <ul className="template-grid">
        {shown.map((t) => (
          <li key={t.id} className="card template-card">
            <div className="template-card-head">
              <strong>{t.name}</strong>
              <span className="badge">{GOAL_LABELS[t.goal] ?? t.goal}</span>
            </div>
            <ul className="template-exercises">
              {(t.blocks ?? []).map((b) => (
                <li key={b.id}>
                  {b.exercise_name} <span className="muted small">×{b.default_sets}</span>
                </li>
              ))}
              {(t.blocks ?? []).length === 0 && <li className="muted small">No exercises</li>}
            </ul>
            <div className="weekday-pills" role="group" aria-label={"Assign " + t.name + " to weekdays"}>
              {WEEKDAY_LETTERS.map((letter, day) => {
                const active = scheduleByDay.get(day)?.template_id === t.id;
                return (
                  <button
                    key={day}
                    type="button"
                    className={"weekday-pill" + (active ? " active" : "")}
                    aria-pressed={active}
                    aria-label={WEEKDAY_NAMES[day] + (active ? " (assigned)" : "")}
                    title={WEEKDAY_NAMES[day]}
                    disabled={savingDay !== null}
                    onClick={() => void toggleDay(t, day)}
                  >
                    {letter}
                  </button>
                );
              })}
            </div>
            <button type="button" className="btn primary" onClick={() => onUse(t)}>
              Use template
            </button>
          </li>
        ))}
      </ul>
      <p className="muted small">
        Tap a weekday pill (M–S) to schedule a template. “Use template” starts a session for the day selected on the calendar.
      </p>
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
  onExerciseChange,
  onMetricChange,
}: {
  exerciseName: string | null;
  exercises: string[];
  points: ProgressionPoint[];
  unit: WeightUnit;
  metric: ProgressionMetric;
  periodLabel: string;
  onExerciseChange: (name: string) => void;
  onMetricChange: (m: ProgressionMetric) => void;
}) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const safePoints = points ?? [];

  const values = safePoints.map((p) => p[metric]);
  const maxVal = values.length > 0 ? Math.max(...values) : 0;
  const minVal = values.length > 0 ? Math.min(...values) : 0;
  const pad = maxVal === minVal ? Math.max(5, maxVal * 0.15) : (maxVal - minVal) * 0.15;
  const yMin = Math.max(0, minVal - pad);
  const yMax = Math.max(yMin + 1, maxVal + pad);

  const W = 680;
  const H = 220;
  const M = { top: 18, right: 20, bottom: 30, left: 52 };
  const plotW = W - M.left - M.right;
  const plotH = H - M.top - M.bottom;

  const xOf = (i: number) =>
    safePoints.length <= 1 ? M.left + plotW / 2 : M.left + (i / (safePoints.length - 1)) * plotW;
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
  const labelEvery = Math.max(1, Math.ceil(safePoints.length / 6));
  const metricLabel =
    metric === "max_weight" ? "Max weight" : metric === "est_1rm" ? "Est. 1RM" : "Session volume";
  const activePoint = hoverIdx !== null && safePoints[hoverIdx] ? safePoints[hoverIdx] : null;
  const delta =
    safePoints.length >= 2 ? values[values.length - 1] - values[0] : null;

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
            <select
              className="input stats-select"
              aria-label="Choose exercise"
              value={exerciseName ?? ""}
              onChange={(e) => {
                setHoverIdx(null);
                onExerciseChange(e.target.value);
              }}
            >
              {exercises.map((ex) => (
                <option key={ex} value={ex}>
                  {ex}
                </option>
              ))}
            </select>
          )}
          <div className="stats-metric-pills" role="group" aria-label="Progression metric">
            {(
              [
                ["max_weight", "Max"],
                ["est_1rm", "Est. 1RM"],
                ["volume", "Volume"],
              ] as const
            ).map(([k, label]) => (
              <button
                key={k}
                type="button"
                className={"pill" + (metric === k ? " active" : "")}
                aria-pressed={metric === k}
                onClick={() => onMetricChange(k)}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
      </div>

      {safePoints.length === 0 ? (
        <p className="muted small chart-empty">Log weighted sets to see your progression curve.</p>
      ) : (
        <div className="chart-wrap" onMouseLeave={() => setHoverIdx(null)}>
          <svg
            className="chart-svg"
            viewBox={`0 0 ${W} ${H}`}
            role="img"
            aria-label={`${exerciseName ?? "Exercise"} ${metricLabel} over time`}
          >
            <defs>
              <linearGradient id="progFill" x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stopColor="var(--accent)" stopOpacity="0.22" />
                <stop offset="100%" stopColor="var(--accent)" stopOpacity="0.01" />
              </linearGradient>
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
            {areaPath && <path d={areaPath} fill="url(#progFill)" />}
            {safePoints.length > 1 && <path d={linePath} className="chart-line" />}
            {safePoints.map((p, i) => {
              const cx = xOf(i);
              const cy = yOf(p[metric]);
              const isPr = i === prIdx && safePoints.length > 1;
              const isHover = i === hoverIdx;
              const showLabel = i % labelEvery === 0 || i === safePoints.length - 1;
              return (
                <g key={p.session_id + "-" + p.session_date}>
                  {showLabel && (
                    <text x={cx} y={H - 8} textAnchor="middle" className="chart-axis">
                      {formatAxisDate(p.session_date)}
                    </text>
                  )}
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
                    onMouseEnter={() => setHoverIdx(i)}
                    onFocus={() => setHoverIdx(i)}
                    tabIndex={0}
                    aria-label={`${formatShortDate(p.session_date)}: ${formatNumber(p[metric])} ${unit}`}
                  />
                </g>
              );
            })}
          </svg>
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
  onLevelChange,
  onMetricChange,
}: {
  weeks: WeeklyStat[];
  months: MonthlyStat[];
  years: YearlyStat[];
  unit: WeightUnit;
  level: ActivityLevel;
  metric: ActivityMetric;
  onLevelChange: (l: ActivityLevel) => void;
  onMetricChange: (m: ActivityMetric) => void;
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
  const M = { top: 18, right: 14, bottom: 30, left: 44 };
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
        <div className="stats-chart-controls">
          <div className="stats-metric-pills" role="group" aria-label="Time grouping">
            {(
              [
                ["week", "Week"],
                ["month", "Month"],
                ["year", "Year"],
              ] as const
            ).map(([k, label]) => (
              <button
                key={k}
                type="button"
                className={"pill" + (level === k ? " active" : "")}
                aria-pressed={level === k}
                onClick={() => {
                  setHoverIdx(null);
                  onLevelChange(k);
                }}
              >
                {label}
              </button>
            ))}
          </div>
          <div className="stats-metric-pills" role="group" aria-label="Activity metric">
            {(
              [
                ["workouts", "Workouts"],
                ["completed_sets", "Sets"],
                ["volume", "Volume"],
              ] as const
            ).map(([k, label]) => (
              <button
                key={k}
                type="button"
                className={"pill" + (metric === k ? " active" : "")}
                aria-pressed={metric === k}
                onClick={() => onMetricChange(k)}
              >
                {label}
              </button>
            ))}
          </div>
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
  userId,
  clientId,
  unit,
  sessions,
  onOpenSession,
  onRestored,
}: {
  userId: number;
  clientId?: number;
  unit: WeightUnit;
  sessions: SessionSummary[];
  onOpenSession: (s: SessionSummary) => void;
  onRestored: () => Promise<void>;
}) {
  const targetUserId = clientId ?? userId;
  const [tab, setTab] = useState<"stats" | "history" | "archived">("stats");
  const [stats, setStats] = useState<Stats | null>(null);
  const [statsError, setStatsError] = useState<unknown>(null);
  const [selectedExercise, setSelectedExercise] = useState<string>("");
  const [progMetric, setProgMetric] = useState<ProgressionMetric>("max_weight");
  const [weeklyMetric, setWeeklyMetric] = useState<ActivityMetric>("workouts");
  const [activityLevel, setActivityLevel] = useState<ActivityLevel>("week");
  const [period, setPeriod] = useState<StatsPeriod>("all");
  const [customStart, setCustomStart] = useState<string>(() => shiftIsoDate(todayIso(), -89));
  const [customEnd, setCustomEnd] = useState<string>(() => todayIso());
  const [archived, setArchived] = useState<SessionSummary[]>([]);
  const [archivedError, setArchivedError] = useState<unknown>(null);
  const [restoringId, setRestoringId] = useState<number | null>(null);
  const chartRef = useRef<HTMLDivElement | null>(null);
  const statsReqRef = useRef(0);

  const { startDate, endDate } = useMemo(() => {
    const today = todayIso();
    if (period === "week") return { startDate: shiftIsoDate(today, -6), endDate: today };
    if (period === "month") return { startDate: shiftIsoDate(today, -29), endDate: today };
    if (period === "year") return { startDate: shiftIsoDate(today, -364), endDate: today };
    if (period === "all") return { startDate: "1970-01-01", endDate: today };
    if (period === "custom") {
      return {
        startDate: customStart || "1970-01-01",
        endDate: customEnd || today,
      };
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

  const loadArchived = useCallback(async () => {
    setArchivedError(null);
    try {
      const list = await listSessions({ archived: true, user_id: targetUserId });
      setArchived(
        Array.isArray(list) ? list.map((s) => ({ ...s, session_date: safeDate(s.session_date, s.created_at) })) : [],
      );
    } catch (err) {
      setArchivedError(err);
    }
  }, [targetUserId]);

  useEffect(() => {
    void loadStats();
  }, [loadStats, sessions]);

  useEffect(() => {
    void loadArchived();
  }, [loadArchived, sessions]);

  async function restore(id: number) {
    setRestoringId(id);
    try {
      await restoreSession(id);
      await Promise.all([loadArchived(), onRestored()]);
    } catch (err) {
      setArchivedError(err);
    } finally {
      setRestoringId(null);
    }
  }

  function jumpToExercise(name: string) {
    setSelectedExercise(name);
    chartRef.current?.scrollIntoView({ behavior: "smooth", block: "nearest" });
  }

  const past = [...(sessions ?? [])].sort((a, b) =>
    a.session_date === b.session_date ? b.id - a.id : a.session_date < b.session_date ? 1 : -1,
  );

  return (
    <section className="screen">
      <h2 className="screen-title">History &amp; Stats</h2>
      <div className="plan-tabs" role="tablist">
        {(
          [
            ["stats", "Stats"],
            ["history", "History"],
            ["archived", "Archived"],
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
            {key === "archived" && archived.length > 0 ? " (" + archived.length + ")" : ""}
          </button>
        ))}
      </div>

      {tab === "stats" && (
        <>
          <div className="card stats-period-bar">
            <div className="stats-period-row">
              <span className="muted small">Period</span>
              <div className="stats-metric-pills" role="group" aria-label="Stats period">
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
            </div>
            {period === "custom" && (
              <div className="stats-date-range">
                <label className="stats-date-field">
                  <span className="muted small">Start</span>
                  <input
                    type="date"
                    className="input"
                    value={customStart}
                    max={customEnd || undefined}
                    onChange={(e) => setCustomStart(e.target.value)}
                  />
                </label>
                <label className="stats-date-field">
                  <span className="muted small">End</span>
                  <input
                    type="date"
                    className="input"
                    value={customEnd}
                    min={customStart || undefined}
                    onChange={(e) => setCustomEnd(e.target.value)}
                  />
                </label>
              </div>
            )}
          </div>
          {statsError !== null && <p className="error-text">{errorMessage(statsError)}</p>}
          {stats && (
            <>
              <div className="stats-grid">
                <div className="card stat"><span className="stat-value">{stats.total_workouts}</span><span className="muted small">Total workouts</span></div>
                <div className="card stat"><span className="stat-value">{stats.this_week}</span><span className="muted small">This week</span></div>
                <div className="card stat"><span className="stat-value">{stats.this_month}</span><span className="muted small">This month</span></div>
                <div className={"card stat" + (stats.weekly_streak > 0 ? " streak" : "")}><span className="stat-value">{stats.weekly_streak}</span><span className="muted small">Weekly streak</span></div>
                <div className="card stat"><span className="stat-value">{stats.completed_sets}</span><span className="muted small">Completed sets</span></div>
              </div>

              <div ref={chartRef}>
                <ProgressionChart
                  exerciseName={stats.progression_exercise}
                  exercises={stats.exercises ?? []}
                  points={stats.progression ?? []}
                  unit={stats.unit}
                  metric={progMetric}
                  periodLabel={periodLabel}
                  onExerciseChange={setSelectedExercise}
                  onMetricChange={setProgMetric}
                />
              </div>

              <ActivityConsistencyChart
                weeks={stats.weekly_activity ?? []}
                months={stats.monthly_activity ?? []}
                years={stats.yearly_activity ?? []}
                unit={stats.unit}
                level={activityLevel}
                metric={weeklyMetric}
                onLevelChange={setActivityLevel}
                onMetricChange={setWeeklyMetric}
              />

              <div className="stats-two-col">
                <MonthlyStatsCard
                  months={stats.monthly_activity ?? []}
                  unit={stats.unit}
                  periodLabel={periodLabel}
                />
                <MuscleBalanceCard groups={stats.muscle_groups ?? []} />
              </div>

              <div className="card">
                <h3 className="section-title">Best weight per exercise ({stats.unit})</h3>
                {(stats.best_weights ?? []).length === 0 ? (
                  <p className="muted small">No weighted sets logged yet.</p>
                ) : (
                  <ul className="best-list">
                    {stats.best_weights.map((b) => (
                      <li key={b.exercise_name}>
                        <button
                          type="button"
                          className="best-row-btn"
                          onClick={() => jumpToExercise(b.exercise_name)}
                          title={"View " + b.exercise_name + " progression"}
                        >
                          <span className="best-row-left">
                            <span>{b.exercise_name}</span>
                            <span className="muted small">{formatShortDate(b.session_date)}</span>
                          </span>
                          <span>
                            <strong>
                              {formatNumber(b.weight)} {b.unit}
                            </strong>
                            {b.reps !== null && <span className="muted small"> × {b.reps}</span>}
                          </span>
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </>
          )}
        </>
      )}

      {tab === "history" && (
        <div className="card">
          <h3 className="section-title">Past sessions</h3>
          {past.length === 0 && <p className="muted small">No sessions yet.</p>}
          <ul className="history-list">
            {past.map((s) => (
              <li key={s.id}>
                <button type="button" className="history-item" onClick={() => onOpenSession(s)}>
                  <span className="session-item-title">{s.title}</span>
                  <span className="muted small">
                    {formatDayLong(s.session_date)}
                    {s.goal ? " · " + (GOAL_LABELS[s.goal] ?? s.goal) : ""}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      {tab === "archived" && (
        <div className="card">
          <p className="muted small">Archived sessions keep all their exercises and sets.</p>
          {archivedError !== null && <p className="error-text">{errorMessage(archivedError)}</p>}
          {archivedError === null && archived.length === 0 && <p className="muted">No archived sessions.</p>}
          <ul className="archived-list">
            {archived.map((s) => (
              <li key={s.id} className="archived-row">
                <span className="archived-info">
                  <span className="session-item-title">{s.title}</span>
                  <span className="muted small">{formatDayLong(s.session_date)}</span>
                </span>
                <button
                  type="button"
                  className="btn small"
                  disabled={restoringId !== null}
                  onClick={() => void restore(s.id)}
                >
                  {restoringId === s.id ? "Restoring…" : "Restore"}
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------
// Exercises library screen (browse / search / filter / add custom)
// ---------------------------------------------------------------------------

function ExercisesScreen() {
  const [queryText, setQueryText] = useState("");
  const [group, setGroup] = useState<MuscleGroup | "all">("all");
  const [results, setResults] = useState<Exercise[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [version, setVersion] = useState(0);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    const timer = window.setTimeout(() => {
      listExercises({
        q: queryText.trim() || undefined,
        muscle_group: group === "all" ? undefined : group,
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
  }, [queryText, group, version]);

  return (
    <section className="screen">
      <h2 className="screen-title">Exercises</h2>
      <div className="card picker">
        <input
          className="input"
          placeholder="Search exercises, e.g. bench"
          value={queryText}
          onChange={(e) => setQueryText(e.target.value)}
          aria-label="Search exercises"
        />
        <div className="filter-pills">
          <button type="button" className={"pill" + (group === "all" ? " active" : "")} onClick={() => setGroup("all")}>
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
        {loading && <p className="muted small">Loading exercises…</p>}
        {error !== null && <p className="error-text">{errorMessage(error)}</p>}
        {!loading && results.length === 0 && error === null && (
          <p className="muted">No exercises match. Add a custom one below.</p>
        )}
        <ul className="exercise-list">
          {results.map((ex) => (
            <li key={ex.id} className="exercise-item static">
              <span className="exercise-name">
                {ex.name}
                {ex.is_custom && <span className="badge">custom</span>}
              </span>
              <span className="exercise-meta">
                <span className="badge muscle">{capitalize(ex.muscle_group)}</span>
                {ex.equipment && <span className="muted small">{ex.equipment}</span>}
              </span>
            </li>
          ))}
        </ul>
        <CustomExerciseForm onCreated={() => setVersion((v) => v + 1)} />
      </div>
    </section>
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

function MonthCalendar({
  sessionsByDate,
  scheduleByDay,
  selectedDate,
  onSelectDate,
}: {
  sessionsByDate: Map<string, SessionSummary[]>;
  scheduleByDay: Map<number, TemplateScheduleEntry>;
  selectedDate: string;
  onSelectDate: (date: string) => void;
}) {
  const selected = parseIsoDate(selectedDate);
  // First day of the month currently shown.
  const [viewYear, setViewYear] = useState(selected.getFullYear());
  const [viewMonth, setViewMonth] = useState(selected.getMonth());

  // Follow the selection if it moves to another month (e.g. opening a session).
  useEffect(() => {
    setViewYear(selected.getFullYear());
    setViewMonth(selected.getMonth());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedDate]);

  function shiftMonth(delta: number) {
    const d = new Date(viewYear, viewMonth + delta, 1);
    setViewYear(d.getFullYear());
    setViewMonth(d.getMonth());
  }

  function goToday() {
    const t = todayIso();
    onSelectDate(t);
  }

  // Build the grid: leading blanks so the 1st lands on its weekday (Mon = 0).
  const firstOfMonth = new Date(viewYear, viewMonth, 1);
  const leadingBlanks = (firstOfMonth.getDay() + 6) % 7;
  const daysInMonth = new Date(viewYear, viewMonth + 1, 0).getDate();
  const cells: (string | null)[] = [];
  for (let i = 0; i < leadingBlanks; i++) cells.push(null);
  for (let day = 1; day <= daysInMonth; day++) cells.push(toIsoDate(new Date(viewYear, viewMonth, day)));
  while (cells.length % 7 !== 0) cells.push(null);

  const today = todayIso();
  const monthLabel = firstOfMonth.toLocaleDateString(undefined, { month: "long", year: "numeric" });

  return (
    <div className="card calendar">
      <div className="calendar-header">
        <button type="button" className="btn icon" onClick={() => shiftMonth(-1)} aria-label="Previous month">
          ‹
        </button>
        <span className="calendar-title">{monthLabel}</span>
        <button type="button" className="btn icon" onClick={() => shiftMonth(1)} aria-label="Next month">
          ›
        </button>
        <button type="button" className="btn small" onClick={goToday}>
          Today
        </button>
      </div>
      <div className="calendar-grid">
        {WEEKDAYS.map((w) => (
          <div key={w} className="calendar-weekday">
            {w}
          </div>
        ))}
        {cells.map((iso, i) =>
          iso === null ? (
            <div key={"blank-" + i} className="calendar-day blank" />
          ) : (
            <button
              key={iso}
              type="button"
              className={
                "calendar-day" +
                (iso === selectedDate ? " selected" : "") +
                (iso === today ? " today" : "")
              }
              onClick={() => onSelectDate(iso)}
              aria-label={iso}
            >
              <span>{Number(iso.slice(8))}</span>
              {sessionsByDate.has(iso) ? (
                <span className="dot" title={sessionsByDate.get(iso)!.length + " session(s)"} />
              ) : scheduleByDay.has(weekdayIndex(iso)) ? (
                <span
                  className="dot planned"
                  title={"Planned: " + scheduleByDay.get(weekdayIndex(iso))!.template_name}
                />
              ) : null}
            </button>
          ),
        )}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Selected day: sessions on that day + Start Workout
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Timers: session stopwatch + rest countdown
// ---------------------------------------------------------------------------

/** Plays a short beep. Silently does nothing if the browser blocks audio. */
function beep(muted = false) {
  if ("vibrate" in navigator) {
    try {
      navigator.vibrate([120, 60, 120]);
    } catch {
      // Ignore vibration errors
    }
  }
  if (muted) return;
  try {
    const Ctx = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Ctx) return;
    const ctx = new Ctx();
    const now = ctx.currentTime;
    const playTone = (freq: number, startOffset: number, dur: number) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.value = freq;
      gain.gain.setValueAtTime(0.001, now + startOffset);
      gain.gain.exponentialRampToValueAtTime(0.16, now + startOffset + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.001, now + startOffset + dur);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + startOffset);
      osc.stop(now + startOffset + dur);
      return osc;
    };
    playTone(880, 0, 0.16);
    const last = playTone(1174.66, 0.18, 0.25);
    last.onended = () => void ctx.close();
  } catch {
    // Audio blocked: ignore.
  }
}

const noop = () => {};
const asyncNoop = async () => {};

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
  onElapsedChange,
  onOverThreshold,
}: {
  timerKick: number;
  stopTimerKick: number;
  defaultRest: number;
  warnMinutes: number;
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
      <RestTimer defaultRest={defaultRest} />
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

const REST_PRESETS = [60, 90, 120, 180];

function RestTimer({ defaultRest }: { defaultRest: number }) {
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
  const [custom, setCustom] = useState("");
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
        }
      }
    }, 200);
    return () => window.clearInterval(id);
  }, [running]);

  const startWith = useCallback((seconds: number) => {
    idleRef.current = false;
    beeped.current = false;
    setDuration(seconds);
    setRemaining(seconds);
    endAt.current = Date.now() + seconds * 1000;
    setRunning(true);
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

  function applyCustom(e: FormEvent) {
    e.preventDefault();
    const n = Number(custom);
    if (Number.isFinite(n) && n > 0) startWith(Math.round(n));
    setCustom("");
  }

  const finished = remaining <= 0;

  return (
    <div className="timer-wrap">
      <button
        type="button"
        className={"timer-chip" + (running ? " running" : "") + (finished ? " rest-done" : "")}
        onClick={() => setExpanded((v) => !v)}
        aria-expanded={expanded}
        aria-label={`Rest timer ${formatClock(Math.ceil(remaining))}`}
        title="Rest timer"
      >
        <span aria-hidden="true">⏳</span>
        <span className="timer-chip-clock">{formatClock(Math.ceil(remaining))}</span>
      </button>
      {expanded && (
        <div className="timer-popover card">
          <div className="timer-popover-title">Rest · {formatClock(Math.ceil(remaining))}</div>
          <div className="timer-controls">
            <button
              type="button"
              className="btn small"
              onClick={() => {
                if (running) pause();
                else resume();
                setExpanded(false);
              }}
              disabled={finished}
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
          <div className="timer-controls">
            {REST_PRESETS.map((p) => (
              <button
                key={p}
                type="button"
                className={"pill" + (duration === p ? " active" : "")}
                onClick={() => {
                  startWith(p);
                  setExpanded(false);
                }}
              >
                {p}s
              </button>
            ))}
            <form
              className="custom-rest"
              onSubmit={(e) => {
                applyCustom(e);
                setExpanded(false);
              }}
            >
              <input
                className="input tiny"
                type="number"
                min="1"
                placeholder="sec"
                value={custom}
                onChange={(e) => setCustom(e.target.value)}
                aria-label="Custom rest seconds"
              />
            </form>
          </div>
          <div className="timer-popover-footer">
            <span className="muted small">Auto-starts when you check off a set</span>
            <button
              type="button"
              className="btn small"
              onClick={toggleMuted}
              title={muted ? "Unmute timer chime" : "Mute timer chime"}
            >
              {muted ? "🔇 Muted" : "🔔 Chime"}
            </button>
          </div>
        </div>
      )}
    </div>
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
}) {
  const blocks = detail.blocks ?? [];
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
      {dateEditWarn && (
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

      {checkinPrompt && !surveyOpen && !hasCheckin && !detail.finished_at && (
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

      {overtimeAsk && !detail.finished_at && (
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
          </div>
          {detail.supervised && (
            <p className="muted">
              <span className="badge">Supervised</span>
            </p>
          )}
          <SessionMetaPills detail={detail} />
        </div>
        <div className="session-header-primary">
          <button
            type="button"
            className="btn small"
            onClick={() => setSurveyOpen((v) => !v)}
            aria-expanded={surveyOpen}
          >
            {surveyOpen ? "Close check-in" : "Check-in"}
          </button>
        </div>
        {headerActionsOpen && (
          <div className="session-header-actions" role="toolbar" aria-label="Session options">
            <SaveAsTemplate sessionId={detail.id} defaultName={detail.title} />
            <MoveSessionToTodayButton session={detail} onMoved={onMoved} />
            <ResetSessionButton session={detail} onReset={onChanged} />
            <DeleteSessionButton session={detail} onDelete={onDelete} />
          </div>
        )}
      </div>

      {surveyOpen && (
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
          />
        ));
      })()}

      <ExercisePicker session={detail} defaultUnit={defaultUnit} onChanged={onChanged} />

      <SessionNotesCard key={detail.id} detail={detail} onSaved={onSessionNotesSaved} />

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
          <button type="button" className="btn primary big finish-workout-btn" onClick={onFinishWorkout}>
            ✓ Finish Workout
          </button>
        )}
      </div>
    </div>
  );
}

function VoiceLogFab({
  blocks,
  activeBlockId,
  onSelectBlock,
  onSetUpdated,
  onChanged,
}: {
  blocks: Block[];
  activeBlockId: number | null;
  onSelectBlock: (blockId: number) => void;
  onSetUpdated: (set: WorkoutSet) => void;
  onChanged: () => Promise<void>;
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
        const prLabel = computeSetPr(s, block.pr_best);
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
  onSaved,
}: {
  detail: SessionDetail;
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
                {block.block_type === "strength" && (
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

      {plateOpen && (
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

      {exerciseNoteOpen ? (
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
          <button
            type="button"
            className="exercise-note-preview"
            onClick={() => setExerciseNoteOpen(true)}
            title="Tap to edit exercise note"
          >
            {exerciseNote}
          </button>
        )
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
                  Weight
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

      <button type="button" className="btn" onClick={() => void handleAddSet()} disabled={adding}>
        {adding ? "Adding…" : "+ Add Set"}
      </button>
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
  const [target, setTarget] = useState(String(defaultWeight));
  const [bar, setBar] = useState(unit === "kg" ? "20" : "45");
  const targetNum = Math.max(0, Number(target) || 0);
  const barNum = Math.max(0, Number(bar) || 0);
  const { plates, remainder } = calcPlatesPerSide(targetNum, barNum, unit);

  return (
    <div className="plate-panel" role="region" aria-label="Plate and warmup calculator">
      <div className="plate-panel-head">
        <strong>Plate &amp; Warmup Calculator</strong>
        <button type="button" className="btn link small" onClick={onClose} aria-label="Close calculator">
          ✕
        </button>
      </div>
      <div className="plate-inputs">
        <label className="small">
          Target ({unit})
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
          Bar ({unit})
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
          <span className="muted small"> (short {remainder} {unit})</span>
        )}
      </div>
      <div className="plate-actions">
        <button
          type="button"
          className="btn small"
          disabled={busy || targetNum <= barNum}
          onClick={() => onAddWarmups(targetNum, barNum)}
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
  const prLabel = computeSetPr(set, prBest);
  const ghostWeight =
    prevSet && prevSet.weight !== null
      ? String(convertWeightClient(prevSet.weight, prevUnit ?? "lb", blockUnit ?? "lb"))
      : "";
  const ghostReps = prevSet && prevSet.reps !== null ? String(prevSet.reps) : "";

  return (
    <>
      <tr ref={rowDomRef} className={"set-main-row" + (set.completed ? " done" : "") + (setType === "warmup" ? " is-warmup" : "")}>
        <td>
          <button
            type="button"
            className={"set-type-pill type-" + setType}
            onClick={() => void save({ set_type: nextSetType(setType) })}
            title={`${typeMeta.label} — tap to cycle (Working → Warmup → Drop → Failure)`}
            aria-label={`Set ${set.set_number}, ${typeMeta.label}. Tap to change type.`}
          >
            {typeMeta.badge || set.set_number}
          </button>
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
              onChange={(e) => setReps(e.target.value)}
              onBlur={handleRepsBlur}
              aria-label={"Reps for set " + set.set_number}
            />
            {prLabel && (
              <span className="rep-pr-trophy" title={prLabel} aria-label={prLabel}>
                🏆
              </span>
            )}
          </div>
        </td>
        <td className="center">
          {editMode ? (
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
            </span>
          )}
        </td>
        <td className="center">
          {editMode ? (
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
              disabled={saving}
              onChange={(e) => void save({ completed: e.target.checked })}
              aria-label={"Set " + set.set_number + " done"}
            />
          )}
        </td>
      </tr>
      {noteOpen ? (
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
              <button
                type="button"
                className="set-note-preview"
                onClick={() => setNoteOpen(true)}
                title="Tap to edit note"
              >
                {notes}
              </button>
            </td>
          </tr>
        )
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

const READINESS_ROWS: {
  key: "sleep" | "energy" | "stress" | "mood";
  label: string;
  low: string;
  high: string;
}[] = [
  { key: "sleep", label: "Sleep", low: "Exhausted", high: "Rested" },
  { key: "energy", label: "Energy", low: "Drained", high: "Charged" },
  { key: "stress", label: "Stress", low: "High stress", high: "Calm" },
  { key: "mood", label: "Mood", low: "Low", high: "Locked in" },
];

type Readiness = Record<"sleep" | "energy" | "stress" | "mood", number | null>;

/** Average readiness (5 is best across all metrics, including 5 = calm / low stress). */
function readinessBadge(r: Readiness): { label: string; tone: string } | null {
  const scores: number[] = [];
  if (r.sleep !== null) scores.push(r.sleep);
  if (r.energy !== null) scores.push(r.energy);
  if (r.mood !== null) scores.push(r.mood);
  if (r.stress !== null) scores.push(r.stress);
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
  presetTemplate = null,
  assignmentId = null,
  onCancel,
  onStarted,
}: {
  date: string;
  defaultUnit: WeightUnit;
  userId: number;
  sessions: SessionSummary[];
  presetTemplate?: WorkoutTemplate | null;
  assignmentId?: number | null;
  onCancel: () => void;
  onStarted: (created: SessionSummary) => Promise<void>;
}) {
  const [step, setStep] = useState(1);
  const [readiness, setReadiness] = useState<Readiness>({ sleep: null, energy: null, stress: null, mood: null });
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
    listTemplates()
      .then((list) => {
        if (!cancelled) setTemplates(Array.isArray(list) ? list : []);
      })
      .catch((err) => {
        if (!cancelled) setTemplatesError(err);
      });
    return () => {
      cancelled = true;
    };
  }, []);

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
        title: title.trim() === "" ? fallbackTitle : title.trim(),
        session_date: date,
        weight_unit: defaultUnit,
        readiness_sleep: readiness.sleep ?? undefined,
        readiness_energy: readiness.energy ?? undefined,
        readiness_stress: readiness.stress ?? undefined,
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
            <h2>Start Session</h2>
            <p className="muted small">{formatDayLong(date)}</p>
          </div>
          <button type="button" className="btn icon" onClick={onCancel} aria-label="Close">
            ×
          </button>
        </div>

        <div className="wizard-steps" aria-label={"Step " + step + " of 4"}>
          {[1, 2, 3, 4].map((n) => (
            <button
              key={n}
              type="button"
              className={"wizard-step" + (n === step ? " active" : "") + (n < step ? " done" : "")}
              onClick={() => setStep(n)}
            >
              {n}
            </button>
          ))}
          <span className="wizard-step-title">{STEP_TITLES[step - 1]}</span>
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
            <p className="muted small">5 is best on every row (5 = calm / low stress). Everything here is optional.</p>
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
          <button type="button" className="btn" onClick={() => (step === 1 ? onCancel() : setStep(step - 1))}>
            {step === 1 ? "Cancel" : "Back"}
          </button>
          <span className="grow" />
          {step < 4 && (
            <>
              <button type="button" className="btn" onClick={() => setStep(step + 1)}>
                Skip
              </button>
              <button type="button" className="btn primary" onClick={() => setStep(step + 1)}>
                Next
              </button>
            </>
          )}
          {step === 4 && (
            <button type="button" className="btn primary big" onClick={() => void startSession()} disabled={starting}>
              {starting ? "Starting…" : "Start Session →"}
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
  const [mood, setMood] = useState<number | null>(detail.readiness_mood ?? null);
  const [goal, setGoal] = useState<Goal | null>((detail.goal as Goal | null) ?? null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setSleep(detail.readiness_sleep ?? null);
    setEnergy(detail.readiness_energy ?? null);
    setStress(detail.readiness_stress ?? null);
    setMood(detail.readiness_mood ?? null);
    setGoal((detail.goal as Goal | null) ?? null);
    setError(null);
  }, [detail.id, detail.readiness_sleep, detail.readiness_energy, detail.readiness_stress, detail.readiness_mood, detail.goal]);

  async function saveSurvey() {
    setSaving(true);
    setError(null);
    try {
      await updateSession(detail.id, {
        readiness_sleep: sleep ?? 0,
        readiness_energy: energy ?? 0,
        readiness_stress: stress ?? 0,
        readiness_mood: mood ?? 0,
        goal: goal ?? "",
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
            readiness_mood: mood ?? 0,
            goal: goal ?? "",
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
    { label: "Mood", value: mood, set: setMood },
  ];

  return (
    <div className="card survey-editor">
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
                >
                  {n}
                </button>
              ))}
            </div>
          </div>
        ))}
      </div>
      <div className="survey-goal-row">
        <span className="survey-label">Goal</span>
        <div className="filter-pills">
          {GOAL_CARDS.map((g) => (
            <button
              key={g.goal}
              type="button"
              className={"pill" + (goal === g.goal ? " active" : "")}
              onClick={() => setGoal(goal === g.goal ? null : g.goal)}
              aria-pressed={goal === g.goal}
            >
              {g.title}
            </button>
          ))}
        </div>
      </div>
      {error !== null && <p className="error-text">{error}</p>}
      <div className="survey-actions">
        <button type="button" className="btn small primary" onClick={() => void saveSurvey()} disabled={saving}>
          {saving ? "Saving…" : "Save check-in"}
        </button>
        <button type="button" className="btn small" onClick={onClose} disabled={saving}>
          Cancel
        </button>
      </div>
    </div>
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

