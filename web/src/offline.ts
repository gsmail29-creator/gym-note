import {
  ApiError,
  type CreateSetRequest,
  type SessionDetail,
  type SessionSummary,
  type UpdateBlockRequest,
  type UpdateSessionRequest,
  type UpdateSetRequest,
  createSet,
  deleteSet,
  updateBlock,
  updateSession,
  updateSet,
} from "./api";

const CACHE_PREFIX = "gymnote:cache:v1:";
const OUTBOX_KEY = "gymnote:outbox:v1";

export type OfflineOp =
  | { id: string; kind: "updateSet"; setId: number; patch: UpdateSetRequest; ts: number }
  | { id: string; kind: "createSet"; tempSetId: number; blockId: number; body: CreateSetRequest; ts: number }
  | { id: string; kind: "deleteSet"; setId: number; ts: number }
  | { id: string; kind: "updateBlock"; blockId: number; patch: UpdateBlockRequest; ts: number }
  | { id: string; kind: "updateSession"; sessionId: number; patch: UpdateSessionRequest; ts: number };

interface UserCache {
  sessions: SessionSummary[];
  details: Record<string, SessionDetail>;
}

function readUserCache(userId: number): UserCache {
  try {
    const raw = localStorage.getItem(CACHE_PREFIX + userId);
    if (!raw) return { sessions: [], details: {} };
    const parsed = JSON.parse(raw) as Partial<UserCache>;
    return {
      sessions: Array.isArray(parsed.sessions) ? parsed.sessions : [],
      details: parsed.details && typeof parsed.details === "object" ? parsed.details : {},
    };
  } catch {
    return { sessions: [], details: {} };
  }
}

function writeUserCache(userId: number, cache: UserCache) {
  try {
    localStorage.setItem(CACHE_PREFIX + userId, JSON.stringify(cache));
  } catch {
    // Ignore quota errors
  }
}

export function saveCachedSessions(userId: number, sessions: SessionSummary[]) {
  const c = readUserCache(userId);
  c.sessions = sessions;
  writeUserCache(userId, c);
}

export function loadCachedSessions(userId: number): SessionSummary[] {
  return readUserCache(userId).sessions;
}

export function saveCachedDetail(userId: number, detail: SessionDetail) {
  const c = readUserCache(userId);
  c.details[String(detail.id)] = detail;
  writeUserCache(userId, c);
}

export function loadCachedDetails(userId: number): Map<number, SessionDetail> {
  const c = readUserCache(userId);
  const map = new Map<number, SessionDetail>();
  for (const [k, v] of Object.entries(c.details)) {
    const id = Number(k);
    if (Number.isFinite(id) && v) map.set(id, v);
  }
  return map;
}

export function getOutbox(): OfflineOp[] {
  try {
    const raw = localStorage.getItem(OUTBOX_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? (parsed as OfflineOp[]) : [];
  } catch {
    return [];
  }
}

function setOutbox(ops: OfflineOp[]) {
  try {
    localStorage.setItem(OUTBOX_KEY, JSON.stringify(ops));
  } catch {
    // Ignore quota errors
  }
}

export type OfflineOpInput =
  | { kind: "updateSet"; setId: number; patch: UpdateSetRequest }
  | { kind: "createSet"; tempSetId: number; blockId: number; body: CreateSetRequest }
  | { kind: "deleteSet"; setId: number }
  | { kind: "updateBlock"; blockId: number; patch: UpdateBlockRequest }
  | { kind: "updateSession"; sessionId: number; patch: UpdateSessionRequest };

export function enqueueOfflineOp(op: OfflineOpInput): OfflineOp[] {
  const list = getOutbox();
  const full = {
    ...op,
    id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
    ts: Date.now(),
  } as OfflineOp;

  // Coalesce consecutive updateSet / updateSession / updateBlock on the same target
  const last = list[list.length - 1];
  if (last && last.kind === full.kind) {
    if (last.kind === "updateSet" && full.kind === "updateSet" && last.setId === full.setId) {
      last.patch = { ...last.patch, ...full.patch };
      last.ts = full.ts;
      setOutbox(list);
      return list;
    }
    if (last.kind === "updateBlock" && full.kind === "updateBlock" && last.blockId === full.blockId) {
      last.patch = { ...last.patch, ...full.patch };
      last.ts = full.ts;
      setOutbox(list);
      return list;
    }
    if (last.kind === "updateSession" && full.kind === "updateSession" && last.sessionId === full.sessionId) {
      last.patch = { ...last.patch, ...full.patch };
      last.ts = full.ts;
      setOutbox(list);
      return list;
    }
  }

  list.push(full);
  setOutbox(list);
  return list;
}

export function isNetworkError(err: unknown): boolean {
  if (!navigator.onLine) return true;
  if (err instanceof ApiError) return err.status === 0 || err.status === 502 || err.status === 503 || err.status === 504;
  return err instanceof TypeError;
}

let flushing = false;

export async function flushOutbox(): Promise<{ flushed: number; remaining: number }> {
  if (flushing || !navigator.onLine) {
    return { flushed: 0, remaining: getOutbox().length };
  }
  const queue = getOutbox();
  if (queue.length === 0) return { flushed: 0, remaining: 0 };

  flushing = true;
  const tempSetMap = new Map<number, number>();
  let flushed = 0;

  try {
    const remaining = [...queue];
    while (remaining.length > 0) {
      const op = remaining[0];
      try {
        if (op.kind === "createSet") {
          const created = await createSet(op.blockId, op.body);
          tempSetMap.set(op.tempSetId, created.id);
        } else if (op.kind === "updateSet") {
          const realId = tempSetMap.get(op.setId) ?? op.setId;
          if (realId > 0) await updateSet(realId, op.patch);
        } else if (op.kind === "deleteSet") {
          const realId = tempSetMap.get(op.setId) ?? op.setId;
          if (realId > 0) await deleteSet(realId);
        } else if (op.kind === "updateBlock") {
          await updateBlock(op.blockId, op.patch);
        } else if (op.kind === "updateSession") {
          await updateSession(op.sessionId, op.patch);
        }
        remaining.shift();
        setOutbox(remaining);
        flushing = true;
        flushed += 1;
      } catch (err) {
        if (isNetworkError(err)) {
          // Stop flushing and wait for connection to come back.
          break;
        }
        // Non-network error (e.g. 404 on deleted item): drop op so it doesn't block the queue.
        remaining.shift();
        setOutbox(remaining);
      }
    }
    return { flushed, remaining: remaining.length };
  } finally {
    flushing = false;
  }
}
