import type { ChatMessage, ModsProject, ModsShare } from '../../lib/contracts';
import { ipc, isLauncherError } from '../../lib/ipc';
import { readShareCode } from '../../lib/siteLinks';

/** The longest body a pack's card is read from: `{"code":"K7QM3XRP"}` and no more. */
const MAX_BODY = 64;
/** How long a code's read stays fresh for the cards of this run. */
const KEEP_MS = 5 * 60_000;

/**
 * The code of a modpack's card (stage 6): a `pack` message whose body is
 * `{"code":"K7QM3XRP"}` and nothing else, as the friends service lets through;
 * anything else is no card.
 */
export function packCodeOf(message: Pick<ChatMessage, 'kind' | 'body'>): string | null {
  if (message.kind !== 'pack' || message.body.length > MAX_BODY) return null;
  let value: unknown;
  try {
    value = JSON.parse(message.body);
  } catch {
    return null;
  }
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const keys = Object.keys(value);
  const code = (value as { code?: unknown }).code;
  if (keys.length !== 1 || typeof code !== 'string') return null;
  // Only the plain code, never a link or a word that reads as one.
  return /^[0-9A-Z]{8}$/.test(code) && readShareCode(code) === code ? code : null;
}

/** What a card shows: the pack as the catalog has it, and its icon when it has one. */
export interface SharedPack {
  share: ModsShare;
  project: Pick<ModsProject, 'icon' | 'title' | 'slug'> | null;
}

const reads = new Map<string, { at: number; pack: Promise<SharedPack | null> }>();

/** Forgets the reads of this run (tests start afresh). */
export function forgetSharedPacks() {
  reads.clear();
}

/** Where a code leads; null when it leads nowhere now (taken back, or the pack removed). */
async function read(code: string): Promise<SharedPack | null> {
  let share: ModsShare;
  try {
    share = await ipc.modsShared(code);
  } catch (failure) {
    if (isLauncherError(failure) && failure.code === 'INVALID_INPUT') return null;
    throw failure;
  }
  // The icon is a nicety: the card shows the pack's letter without it.
  const project = await ipc.modsProject(share.project).catch(() => null);
  return { share, project };
}

export function sharedPackOf(code: string, again: boolean): Promise<SharedPack | null> {
  const now = Date.now();
  const known = reads.get(code);
  if (!again && known !== undefined && now - known.at < KEEP_MS) return known.pack;
  const pack = read(code);
  reads.set(code, { at: now, pack });
  pack.catch(() => {
    if (reads.get(code)?.pack === pack) reads.delete(code);
  });
  return pack;
}
