// A move from another phone launcher: which places are phone launchers, and
// which builds the phone has room for.
import type { ModsImportPlace } from '../../lib/contracts';
import type { Row } from './importRows';

/** The phone launchers a move can come from, as the core names them. */
export const PHONE_LAUNCHERS: readonly ModsImportPlace['launcher'][] = [
  'pojav',
  'amethyst',
  'zalith',
  'fcl',
];

/** Their names, as each calls itself. */
export const PHONE_NAMES: Partial<Record<ModsImportPlace['launcher'], string>> = {
  pojav: 'PojavLauncher',
  amethyst: 'Amethyst',
  zalith: 'Zalith Launcher',
  fcl: 'Fold Craft Launcher',
};

export function isPhoneLauncher(launcher: ModsImportPlace['launcher']): boolean {
  return PHONE_LAUNCHERS.includes(launcher);
}

/** Room kept free on the phone beyond the builds: the game and Android need some. */
export const SPARE_BYTES = 512 * 1024 * 1024;

/**
 * The rows with only the builds that fit in `free` ticked, in their order; `cut` when a
 * ticked build had to be left out. Without a free space every row stays as it was.
 */
export function fitTicks(rows: Row[], free: number | null): { rows: Row[]; cut: boolean } {
  if (free === null) return { rows, cut: false };
  let room = Math.max(0, free - SPARE_BYTES);
  let cut = false;
  const out = rows.map((r) => {
    if (!r.on) return r;
    if (r.found.bytes <= room) {
      room -= r.found.bytes;
      return r;
    }
    cut = true;
    return { ...r, on: false };
  });
  return { rows: out, cut };
}
