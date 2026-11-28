/**
 * Worlds the player asked the feed not to remind about backing up: by installation
 * and world name. Kept in this computer's browser storage, at most 200; a storage
 * that cannot be read or written keeps them for this run only.
 */
const KEY = 'feed.mutedWorlds';
const MAX = 200;
/** An installation id, a slash and a world folder name of a sane length. */
const SHAPE = /^[0-9a-f-]{36}\/[^\n]{1,255}$/;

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
    // Unreadable: none muted.
  }
  memory = kept;
  return kept;
}

function key(instanceId: string, world: string): string {
  return `${instanceId}/${world}`;
}

export function isMuted(instanceId: string, world: string): boolean {
  return read().includes(key(instanceId, world));
}

export function mute(instanceId: string, world: string) {
  const kept = read().filter((item) => item !== key(instanceId, world));
  kept.push(key(instanceId, world));
  memory = kept.slice(-MAX);
  try {
    localStorage.setItem(KEY, JSON.stringify(memory));
  } catch {
    // Kept for this run.
  }
}

/** For tests: none muted. */
export function forgetMuted() {
  memory = null;
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nothing kept.
  }
}
