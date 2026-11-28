import type { Outage } from '../../lib/contracts';

/**
 * Outages the player hid from the feed, each until it ends: by service and when it
 * began, so the next outage of the same service shows again. Kept in this computer's
 * browser storage, at most 20; a storage that cannot be read or written keeps them
 * for this run only.
 */
const KEY = 'feed.hiddenOutages';
const MAX = 20;
/** A service id, an at sign and a UTC time as the core sends it. */
const SHAPE = /^[a-z]{1,16}@\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/;

let memory: string[] | null = null;

function read(): string[] {
  if (memory !== null) return memory;
  const kept: string[] = [];
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    if (Array.isArray(raw)) {
      for (const item of raw.slice(-MAX)) {
        if (typeof item === 'string' && SHAPE.test(item) && !kept.includes(item)) kept.push(item);
      }
    }
  } catch {
    // Unreadable: none hidden.
  }
  memory = kept;
  return kept;
}

const key = (outage: Outage) => `${outage.service}@${outage.since}`;

export function isHidden(outage: Outage): boolean {
  return read().includes(key(outage));
}

export function hide(outages: readonly Outage[]) {
  const keys = outages.map(key);
  memory = [...read().filter((item) => !keys.includes(item)), ...keys].slice(-MAX);
  try {
    localStorage.setItem(KEY, JSON.stringify(memory));
  } catch {
    // Kept for this run.
  }
}

/** For tests: none hidden. */
export function forgetHidden() {
  memory = null;
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nothing kept.
  }
}
