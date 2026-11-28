import type { Gallery, Screenshot } from '../../lib/contracts';

/**
 * The feed's screenshot from the past: once a week, a shot the player took a
 * month or a year ago, shown for three days. What was shown is kept in this
 * computer's browser storage (each shot once); a storage that cannot be read or
 * written keeps it for this run only.
 */
const KEY = 'feed.memories';
const DAY_MS = 24 * 3600 * 1000;
/** At most one new screenshot a week. */
export const EVERY_MS = 7 * DAY_MS;
/** A shown screenshot stays this long. */
export const SHOWN_MS = 3 * DAY_MS;
/** Shots already shown, remembered so none comes twice. */
const SEEN_MAX = 300;
/** Taken this many days ago: a month (28 to 35) or a year (362 to 368, first). */
const WINDOWS = [
  { kind: 'year', from: 362, to: 368, aim: 365 },
  { kind: 'month', from: 28, to: 35, aim: 30 },
] as const;

export type MemoryKind = (typeof WINDOWS)[number]['kind'];

export interface Memory {
  kind: MemoryKind;
  instanceId: string;
  shot: Screenshot;
  /** The other shots of that installation taken the same day. */
  sameDay: number;
}

interface Current {
  kind: MemoryKind;
  instanceId: string;
  file: string;
  until: number;
}

interface Kept {
  shownAt: number;
  seen: string[];
  current: Current | null;
}

let memory: Kept | null = null;

function number(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : 0;
}

function text(value: unknown, most: number): string | null {
  return typeof value === 'string' && value.length > 0 && value.length <= most ? value : null;
}

function read(): Kept {
  if (memory !== null) return memory;
  const kept: Kept = { shownAt: 0, seen: [], current: null };
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? '{}');
    if (typeof raw === 'object' && raw !== null && !Array.isArray(raw)) {
      const fields = raw as Record<string, unknown>;
      kept.shownAt = number(fields.shownAt);
      if (Array.isArray(fields.seen)) {
        kept.seen = fields.seen
          .slice(-SEEN_MAX)
          .map((item) => text(item, 400))
          .filter((item): item is string => item !== null);
      }
      const current = fields.current;
      if (typeof current === 'object' && current !== null) {
        const c = current as Record<string, unknown>;
        const instanceId = text(c.instanceId, 64);
        const file = text(c.file, 300);
        if (instanceId !== null && file !== null && (c.kind === 'month' || c.kind === 'year')) {
          kept.current = { kind: c.kind, instanceId, file, until: number(c.until) };
        }
      }
    }
  } catch {
    // Unreadable: nothing shown yet.
  }
  memory = kept;
  return kept;
}

function write(kept: Kept) {
  memory = kept;
  try {
    localStorage.setItem(KEY, JSON.stringify(kept));
  } catch {
    // Kept for this run.
  }
}

function dayOf(iso: string): string {
  return new Date(iso).toDateString();
}

function found(
  gallery: Gallery,
  live: ReadonlySet<string>,
  kind: MemoryKind,
  instanceId: string,
  file: string,
): Memory | null {
  if (!live.has(instanceId)) return null;
  const shots = gallery.installations.find((g) => g.instanceId === instanceId)?.screenshots ?? [];
  const shot = shots.find((s) => s.file === file);
  if (shot === undefined) return null;
  const day = dayOf(shot.takenAt);
  const sameDay = shots.filter((s) => s.file !== file && dayOf(s.takenAt) === day).length;
  return { kind, instanceId, shot, sameDay };
}

/**
 * The screenshot to show now: the one shown these three days, or, at most once a
 * week, a new one taken a year or a month ago that was never shown. Picking one
 * keeps it as shown.
 */
export function memoryNow(
  gallery: Gallery,
  live: ReadonlySet<string>,
  now: number = Date.now(),
): Memory | null {
  const kept = read();
  const current = kept.current;
  if (current !== null && now < current.until) {
    return found(gallery, live, current.kind, current.instanceId, current.file);
  }
  if (now - kept.shownAt < EVERY_MS) return null;
  for (const window of WINDOWS) {
    let best: { instanceId: string; shot: Screenshot; off: number } | null = null;
    for (const group of gallery.installations) {
      if (!live.has(group.instanceId)) continue;
      for (const shot of group.screenshots) {
        const taken = Date.parse(shot.takenAt);
        if (Number.isNaN(taken)) continue;
        const days = (now - taken) / DAY_MS;
        if (days < window.from || days > window.to) continue;
        if (kept.seen.includes(`${group.instanceId}/${shot.file}`)) continue;
        const off = Math.abs(days - window.aim);
        if (best === null || off < best.off) best = { instanceId: group.instanceId, shot, off };
      }
    }
    if (best === null) continue;
    write({
      shownAt: now,
      seen: [...kept.seen, `${best.instanceId}/${best.shot.file}`].slice(-SEEN_MAX),
      current: {
        kind: window.kind,
        instanceId: best.instanceId,
        file: best.shot.file,
        until: now + SHOWN_MS,
      },
    });
    return found(gallery, live, window.kind, best.instanceId, best.shot.file);
  }
  return null;
}

/** The shown screenshot goes before its three days end. */
export function hideMemory(now: number = Date.now()) {
  const kept = read();
  if (kept.current === null) return;
  write({ ...kept, current: { ...kept.current, until: now } });
}

/** For tests: nothing shown. */
export function forgetMemories() {
  memory = null;
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nothing kept.
  }
}
