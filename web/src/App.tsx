import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { FormEvent } from "react";
import {
  ApiError,
  createBlock,
  createExercise,
  createSession,
  createSet,
  deleteBlock,
  deleteSession,
  approveSignupRequest,
  deleteSignupRequest,
  getAuthStatus,
  getMe,
  getSession,
  getStats,
  getTemplateSchedule,
  importTrainHeroicBatch,
  listSignupRequests,
  listExercises,
  listSessions,
  listTemplates,
  login,
  logout,
  parseTrainHeroicCsv,
  recoveryCheck,
  purgeFlaggedRequests,
  register,
  rejectSignupRequest,
  requestAccess,
  restoreSession,
  saveSessionAsTemplate,
  setTemplateScheduleDay,
  updateBlock,
  updateMe,
  updateSession,
  updateSet,
} from "./api";
import type {
  Block,
  Exercise,
  MuscleGroup,
  ProgressionPoint,
  SessionDetail,
  Goal,
  LastTimeBlock,
  MonthlyStat,
  MuscleGroupStat,
  SessionSummary,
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
import { GOAL_LABELS, MUSCLE_GROUPS } from "./api";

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

/** Makes a session safe to render even if the backend omitted fields. */
function normalizeDetail(d: SessionDetail): SessionDetail {
  const blocks = (d.blocks ?? []).map((b) => ({
    ...b,
    weight_unit: b.weight_unit === "kg" ? ("kg" as WeightUnit) : ("lb" as WeightUnit),
    sets: b.sets ?? [],
    last_time: b.last_time ? { ...b.last_time, sets: b.last_time.sets ?? [] } : null,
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

type Screen = "today" | "templates" | "history" | "exercises";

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
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [sessionsLoading, setSessionsLoading] = useState(true);
  const [sessionsError, setSessionsError] = useState<unknown>(null);

  // Weekly template schedule + cached templates so Today and the calendar know the plan.
  const [schedule, setSchedule] = useState<TemplateScheduleEntry[]>([]);
  const [templates, setTemplates] = useState<WorkoutTemplate[]>([]);

  const [screen, setScreen] = useState<Screen>("today");
  const [selectedDate, setSelectedDate] = useState<string>(todayIso());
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

  const loadSessions = useCallback(async () => {
    setSessionsLoading(true);
    setSessionsError(null);
    try {
      const list = await listSessions({ user_id: currentUser.id });
      setSessions(
        Array.isArray(list) ? list.map((s) => ({ ...s, session_date: safeDate(s.session_date, s.created_at) })) : [],
      );
    } catch (err) {
      setSessionsError(err);
    } finally {
      setSessionsLoading(false);
    }
  }, [currentUser.id]);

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

  const loadDetail = useCallback(async (id: number) => {
    setDetailLoading(true);
    setDetailError(null);
    try {
      setDetail(normalizeDetail(await getSession(id)));
    } catch (err) {
      setDetail(null);
      setDetailError(err);
    } finally {
      setDetailLoading(false);
    }
  }, []);

  useEffect(() => {
    if (activeId !== null) void loadDetail(activeId);
    else {
      setDetail(null);
      setDetailError(null);
    }
  }, [activeId, loadDetail]);

  const handleSessionNotesSaved = useCallback((sessionId: number, notes: string | null) => {
    setDetail((current) => (current && current.id === sessionId ? { ...current, notes } : current));
    setSessions((current) => current.map((s) => (s.id === sessionId ? { ...s, notes } : s)));
  }, []);

  const refreshDetail = useCallback(async () => {
    if (activeId !== null) {
      try {
        setDetail(normalizeDetail(await getSession(activeId)));
      } catch (err) {
        setDetailError(err);
      }
    }
    void loadSessions();
  }, [activeId, loadSessions]);

  const replaceSet = useCallback((updated: WorkoutSet) => {
    setDetail((current) => {
      if (!current) return current;
      return {
        ...current,
        blocks: (current.blocks ?? []).map((block) => ({
          ...block,
          sets: (block.sets ?? []).map((s) => (s.id === updated.id ? updated : s)),
        })),
      };
    });
  }, []);

  const replaceBlock = useCallback((updated: Block) => {
    setDetail((current) => {
      if (!current) return current;
      const safe = { ...updated, sets: updated.sets ?? [] };
      if (safe.last_time === undefined) {
        safe.last_time = current.blocks?.find((b) => b.id === safe.id)?.last_time ?? null;
      }
      return {
        ...current,
        blocks: (current.blocks ?? []).map((block) => (block.id === safe.id ? safe : block)),
      };
    });
  }, []);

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

  function openWizard(template: WorkoutTemplate | null) {
    setPresetTemplate(template);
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
    setTimerKick((k) => k + 1);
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
  
  const navItems: { id: Screen; label: string }[] = [
    { id: "today", label: "Today" },
    { id: "templates", label: "Templates" },
    { id: "history", label: "History & Stats" },
    { id: "exercises", label: "Exercises" },
  ];

  return (
    <div className={"app" + (sidebarOpen ? " sidebar-open" : "")}>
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
          {/* Timers stay mounted on every screen so running timers are never reset. */}
          <div className={screen === "today" ? "" : "timers-hidden"}>
            <TimersBar timerKick={timerKick} defaultRest={defaultRest} warnMinutes={warnMinutes} />
          </div>

          {screen === "today" && (
            <section className="today-view">
              <div className="today-header">
                <div>
                  <h2 className="day-title">{isToday ? "Today" : formatDayLong(selectedDate)}</h2>
                  {isToday && <p className="muted small">{formatDayLong(selectedDate)}</p>}
                </div>
                <div className="today-actions">
                  {!isToday && (
                    <button type="button" className="btn" onClick={() => goToDay(today)}>
                      ← Back to Today
                    </button>
                  )}
                  <button
                    type="button"
                    className="btn primary big start-prominent"
                    onClick={() => openWizard(plannedTemplate)}
                  >
                    + Start Session
                  </button>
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
                      <p className="muted">Press “+ Start Session” to log one{isToday ? "" : " for this day"}.</p>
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
                  onBlockUpdated={replaceBlock}
                  onSetUpdated={replaceSet}
                  onChanged={refreshDetail}
                  onSessionNotesSaved={handleSessionNotesSaved}
                  onDelete={handleDeleteSession}
                />
              )}
            </section>
          )}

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
          onCancel={() => {
            setWizardOpen(false);
            setPresetTemplate(null);
          }}
          onStarted={handleSessionStarted}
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
          onUnit={changeDefaultUnit}
          onRest={changeDefaultRest}
          onWarn={changeWarnMinutes}
          onClose={() => setSettingsOpen(false)}
        />
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Settings (default unit, default rest, long-session warning)
// ---------------------------------------------------------------------------

function SettingsModal({
  defaultUnit,
  defaultRest,
  warnMinutes,
  onUnit,
  onRest,
  onWarn,
  onClose,
}: {
  defaultUnit: WeightUnit;
  defaultRest: number;
  warnMinutes: number;
  onUnit: (u: WeightUnit) => void;
  onRest: (s: number) => void;
  onWarn: (m: number) => void;
  onClose: () => void;
}) {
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
type StatsPeriod = "default" | "week" | "month" | "year" | "all" | "custom";

function ProgressionChart({
  exerciseName,
  exercises,
  points,
  unit,
  metric,
  onExerciseChange,
  onMetricChange,
}: {
  exerciseName: string | null;
  exercises: string[];
  points: ProgressionPoint[];
  unit: WeightUnit;
  metric: ProgressionMetric;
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

function MonthlyStatsCard({ months, unit }: { months: MonthlyStat[]; unit: WeightUnit }) {
  const safe = months ?? [];
  const recent = safe.slice(-6);
  const maxWorkouts = Math.max(1, ...recent.map((m) => m.workouts));
  return (
    <div className="card">
      <h3 className="section-title">Monthly Summary ({recent.length} Months)</h3>
      <div className="monthly-bars" aria-hidden="true">
        {recent.map((m) => {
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
          {[...recent].reverse().map((m) => (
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
  );
}

function MuscleBalanceCard({ groups, isCustomRange }: { groups: MuscleGroupStat[]; isCustomRange: boolean }) {
  const safe = groups ?? [];
  const maxSets = Math.max(1, ...safe.map((g) => g.sets));
  return (
    <div className="card">
      <h3 className="section-title">
        {isCustomRange ? "Muscle Balance (Selected Period)" : "Muscle Balance (Last 30 Days)"}
      </h3>
      {safe.length === 0 ? (
        <p className="muted small">Complete sets to see which muscle groups you're hitting most.</p>
      ) : (
        <ul className="muscle-bars">
          {safe.map((g) => (
            <li key={g.muscle_group} className="muscle-bar-row">
              <span className="muscle-bar-name">{capitalize(g.muscle_group)}</span>
              <div className="muscle-bar-track">
                <div className="muscle-bar-fill" style={{ width: Math.max(4, (g.sets / maxSets) * 100) + "%" }} />
              </div>
              <span className="muscle-bar-count muted small">{g.sets}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function HistoryScreen({
  userId,
  unit,
  sessions,
  onOpenSession,
  onRestored,
}: {
  userId: number;
  unit: WeightUnit;
  sessions: SessionSummary[];
  onOpenSession: (s: SessionSummary) => void;
  onRestored: () => Promise<void>;
}) {
  const [tab, setTab] = useState<"stats" | "history" | "archived">("stats");
  const [stats, setStats] = useState<Stats | null>(null);
  const [statsError, setStatsError] = useState<unknown>(null);
  const [selectedExercise, setSelectedExercise] = useState<string>("");
  const [progMetric, setProgMetric] = useState<ProgressionMetric>("max_weight");
  const [weeklyMetric, setWeeklyMetric] = useState<ActivityMetric>("workouts");
  const [activityLevel, setActivityLevel] = useState<ActivityLevel>("week");
  const [period, setPeriod] = useState<StatsPeriod>("default");
  const [customStart, setCustomStart] = useState<string>(() => shiftIsoDate(todayIso(), -89));
  const [customEnd, setCustomEnd] = useState<string>(() => todayIso());
  const [archived, setArchived] = useState<SessionSummary[]>([]);
  const [archivedError, setArchivedError] = useState<unknown>(null);
  const [restoringId, setRestoringId] = useState<number | null>(null);
  const chartRef = useRef<HTMLDivElement | null>(null);

  const { startDate, endDate } = useMemo(() => {
    const today = todayIso();
    if (period === "week") return { startDate: shiftIsoDate(today, -6), endDate: today };
    if (period === "month") return { startDate: shiftIsoDate(today, -29), endDate: today };
    if (period === "year") return { startDate: shiftIsoDate(today, -364), endDate: today };
    if (period === "all") return { startDate: "1970-01-01", endDate: today };
    if (period === "custom") {
      return {
        startDate: customStart || undefined,
        endDate: customEnd || undefined,
      };
    }
    return { startDate: undefined, endDate: undefined };
  }, [period, customStart, customEnd]);

  const loadStats = useCallback(async () => {
    setStatsError(null);
    try {
      setStats(
        await getStats({
          unit,
          date: todayIso(),
          exercise: selectedExercise || undefined,
          start_date: startDate,
          end_date: endDate,
        }),
      );
    } catch (err) {
      setStatsError(err);
    }
  }, [unit, selectedExercise, startDate, endDate]);

  const loadArchived = useCallback(async () => {
    setArchivedError(null);
    try {
      const list = await listSessions({ archived: true, user_id: userId });
      setArchived(
        Array.isArray(list) ? list.map((s) => ({ ...s, session_date: safeDate(s.session_date, s.created_at) })) : [],
      );
    } catch (err) {
      setArchivedError(err);
    }
  }, [userId]);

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
                    ["default", "Default"],
                    ["week", "Week"],
                    ["month", "Month"],
                    ["year", "Year"],
                    ["all", "All"],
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
                <MonthlyStatsCard months={stats.monthly_activity ?? []} unit={stats.unit} />
                <MuscleBalanceCard groups={stats.muscle_groups ?? []} isCustomRange={period !== "default"} />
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
function beep() {
  try {
    const Ctx = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Ctx) return;
    const ctx = new Ctx();
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = "sine";
    osc.frequency.value = 880;
    gain.gain.value = 0.15;
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start();
    osc.stop(ctx.currentTime + 0.35);
    osc.onended = () => void ctx.close();
  } catch {
    // Audio blocked: ignore.
  }
}

function TimersBar({
  timerKick,
  defaultRest,
  warnMinutes,
}: {
  timerKick: number;
  defaultRest: number;
  warnMinutes: number;
}) {
  return (
    <div className="timers">
      <SessionTimer timerKick={timerKick} warnMinutes={warnMinutes} />
      <RestTimer defaultRest={defaultRest} />
    </div>
  );
}

function SessionTimer({ timerKick, warnMinutes }: { timerKick: number; warnMinutes: number }) {
  const [elapsed, setElapsed] = useState(0); // seconds
  const [running, setRunning] = useState(false);
  const thresholdMin = warnMinutes;
  const startedAt = useRef<number | null>(null);
  const accumulated = useRef(0);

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
    setElapsed(0);
  }

  // A session started from the wizard: reset and start counting immediately.
  useEffect(() => {
    if (timerKick === 0) return;
    accumulated.current = 0;
    startedAt.current = Date.now();
    setElapsed(0);
    setRunning(true);
  }, [timerKick]);

  const overThreshold = thresholdMin > 0 && elapsed >= thresholdMin * 60;

  return (
    <div className={"card timer" + (overThreshold ? " warn" : "")}>
      <div className="timer-label">Session</div>
      <div className="timer-clock">{formatClock(elapsed)}</div>
      <div className="timer-controls">
        <button type="button" className="btn small" onClick={() => setRunning((r) => !r)}>
          {running ? "Pause" : "Start"}
        </button>
        <button type="button" className="btn small" onClick={reset}>
          Reset
        </button>
      </div>
      {overThreshold && (
        <p className="timer-warning">Long session ({thresholdMin}m+) — watch fatigue / cortisol</p>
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
  const endAt = useRef<number | null>(null);
  const beeped = useRef(false);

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
          beep();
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
    <div className={"card timer" + (finished ? " rest-done" : "")}>
      <div className="timer-label">Rest</div>
      <div className="timer-clock">{formatClock(Math.ceil(remaining))}</div>
      <div className="timer-controls">
        {REST_PRESETS.map((p) => (
          <button
            key={p}
            type="button"
            className={"pill" + (duration === p ? " active" : "")}
            onClick={() => startWith(p)}
          >
            {p}s
          </button>
        ))}
        <form className="custom-rest" onSubmit={applyCustom}>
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
      <div className="timer-controls">
        <button type="button" className="btn small" onClick={running ? pause : resume} disabled={finished}>
          {running ? "Pause" : "Start"}
        </button>
        <button type="button" className="btn small" onClick={reset}>
          Reset
        </button>
        <span className="muted small">Auto-starts when you check off a set</span>
      </div>
      {finished && <p className="timer-warning">Rest over — next set!</p>}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Session view (main panel)
// ---------------------------------------------------------------------------

function SessionView({
  detail,
  defaultUnit,
  onBlockUpdated,
  onSetUpdated,
  onChanged,
  onSessionNotesSaved,
  onDelete,
}: {
  detail: SessionDetail;
  defaultUnit: WeightUnit;
  onBlockUpdated: (block: Block) => void;
  onSetUpdated: (set: WorkoutSet) => void;
  onChanged: () => Promise<void>;
  onSessionNotesSaved: (sessionId: number, notes: string | null) => void;
  onDelete: (s: SessionSummary) => Promise<void>;
}) {
  const blocks = detail.blocks ?? [];

  return (
    <div className="session-view">
      <div className="session-header">
        <div>
          <h2>{detail.title}</h2>
          <p className="muted">
            {formatDayLong(safeDate(detail.session_date, detail.created_at))}
            {detail.supervised && <span className="badge">Supervised</span>}
          </p>
          <SessionMetaPills detail={detail} />
        </div>
        <div className="session-header-actions">
          <SaveAsTemplate sessionId={detail.id} defaultName={detail.title} />
          <DeleteSessionButton session={detail} onDelete={onDelete} />
        </div>
      </div>

      {blocks.length === 0 && (
        <div className="empty">
          <p>No exercises yet. Add your first one below.</p>
        </div>
      )}

      {blocks.map((block) => (
        <BlockCard
          key={block.id}
          block={block}
          onBlockUpdated={onBlockUpdated}
          onSetUpdated={onSetUpdated}
          onChanged={onChanged}
        />
      ))}

      <ExercisePicker session={detail} defaultUnit={defaultUnit} onChanged={onChanged} />

      <SessionNotesCard key={detail.id} detail={detail} onSaved={onSessionNotesSaved} />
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
      setStatus("idle");
      setError(errorMessage(err));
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
  onBlockUpdated,
  onSetUpdated,
  onChanged,
}: {
  block: Block;
  onBlockUpdated: (block: Block) => void;
  onSetUpdated: (set: WorkoutSet) => void;
  onChanged: () => Promise<void>;
}) {
  const [adding, setAdding] = useState(false);
  const [switching, setSwitching] = useState(false);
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
      setError(err);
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

  async function handleAddSet() {
    setAdding(true);
    setError(null);
    try {
      // Copy the last set's weight/reps as a convenient starting point.
      const last = sets[sets.length - 1];
      await createSet(block.id, {
        weight: last?.weight ?? undefined,
        reps: last?.reps ?? undefined,
      });
      await onChanged();
    } catch (err) {
      setError(err);
    } finally {
      setAdding(false);
    }
  }

  return (
    <section className="card block">
      <div className="block-header">
        <h3>{block.exercise_name}</h3>
        <div className="block-header-right">
          <span className="block-tags">
            {block.muscle_group && <span className="badge muscle">{capitalize(block.muscle_group)}</span>}
            <span className={"badge " + block.block_type}>{block.block_type}</span>
          </span>
          <div className="block-actions">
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

      {block.last_time && (
        <p className="last-time" title={block.last_time.session_title}>
          <span className="last-time-label">Last time ({formatShortDate(block.last_time.session_date)}):</span>{" "}
          <span className="last-time-sets">{formatLastTimeSets(block.last_time)}</span>
          {block.last_time.notes && <span className="last-time-notes"> — {block.last_time.notes}</span>}
        </p>
      )}

      <textarea
        className="input exercise-note"
        rows={Math.max(1, (block.notes ?? "").split("\n").length)}
        placeholder="Overall exercise note (auto-updates from set notes)..."
        value={exerciseNote}
        onChange={(e) => setExerciseNote(e.target.value)}
        onBlur={() => void saveExerciseNote()}
        aria-label={"Overall note for " + block.exercise_name}
      />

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
              <th>Notes</th>
              <th className="center">Done</th>
            </tr>
          </thead>
          <tbody>
            {sets.map((set) => (
              <SetRow key={set.id} set={set} onNotesSaved={onChanged} onSetUpdated={onSetUpdated} />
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
// One set row: editable weight / reps / notes, done checkbox.
// ---------------------------------------------------------------------------

function SetRow({
  set,
  onNotesSaved,
  onSetUpdated,
}: {
  set: WorkoutSet;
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
    } catch (err) {
      setError(errorMessage(err));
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

  function handleNotesBlur() {
    const trimmed = notes.trim();
    const current = saved.current.notes ?? "";
    if (trimmed !== current) void save({ notes: trimmed }); // "" clears the note
  }

  return (
    <>
      <tr className={set.completed ? "done" : ""}>
        <td>{set.set_number}</td>
        <td>
          <input
            className="input num"
            type="number"
            inputMode="decimal"
            step="0.5"
            min="0"
            value={weight}
            onChange={(e) => setWeight(e.target.value)}
            onBlur={handleWeightBlur}
            aria-label={"Weight for set " + set.set_number}
          />
        </td>
        <td>
          <input
            className="input num"
            type="number"
            inputMode="numeric"
            step="1"
            min="0"
            value={reps}
            onChange={(e) => setReps(e.target.value)}
            onBlur={handleRepsBlur}
            aria-label={"Reps for set " + set.set_number}
          />
        </td>
        <td>
          <input
            className="input note"
            placeholder="note..."
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            onBlur={handleNotesBlur}
            aria-label={"Notes for set " + set.set_number}
          />
        </td>
        <td className="center">
          <input
            type="checkbox"
            className="checkbox"
            checked={set.completed}
            disabled={saving}
            onChange={(e) => void save({ completed: e.target.checked })}
            aria-label={"Set " + set.set_number + " done"}
          />
        </td>
      </tr>
      {error && (
        <tr>
          <td colSpan={5} className="error-text">
            {error} (not saved)
          </td>
        </tr>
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
  onCancel,
  onStarted,
}: {
  date: string;
  defaultUnit: WeightUnit;
  userId: number;
  sessions: SessionSummary[];
  presetTemplate?: WorkoutTemplate | null;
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
  const hasScore = scores.some(([, v]) => typeof v === "number");
  if (!hasScore && !(detail.goal && GOAL_LABELS[detail.goal])) return null;
  return (
    <div className="session-meta-pills">
      {detail.goal && GOAL_LABELS[detail.goal] && <span className="badge goal">{GOAL_LABELS[detail.goal]}</span>}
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

