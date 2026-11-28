import type { PhoneResolution } from '../../../lib/contracts';

/** The game's resolution on a phone: the slider's ends and step, as the core's. */
export const LEAST_PERCENT = 50;
export const WHOLE_PERCENT = 100;
export const PERCENT_STEP = 5;

/** The percent the game is launched with: the phone's own pick for "auto". */
export function percentOf(setting: PhoneResolution, auto: number): number {
  return setting === 'auto' ? auto : setting;
}

/** The phone's screen in its own pixels, the long side first (the game plays in landscape). */
export function phoneScreen(): { width: number; height: number } | null {
  if (typeof window === 'undefined') return null;
  const ratio = window.devicePixelRatio || 1;
  const a = Math.round(window.screen.width * ratio);
  const b = Math.round(window.screen.height * ratio);
  if (!(a > 0 && b > 0)) return null;
  return { width: Math.max(a, b), height: Math.min(a, b) };
}

/** One side of the frame: even, at least `least` (or the screen), at most the screen. */
function side(screen: number, percent: number, least: number): number {
  const even = Math.round((screen * percent) / 100) & ~1;
  return Math.min(Math.max(even, Math.min(least, screen)), screen);
}

/**
 * The game's frame on a landscape screen at `percent`, as the game screen sets it
 * (`GameFrame.size` in GameFrame.kt): even sides, at least 320 by 180.
 */
export function frameSize(
  screen: { width: number; height: number },
  percent: number,
): { width: number; height: number } {
  if (percent >= WHOLE_PERCENT) return screen;
  return { width: side(screen.width, percent, 320), height: side(screen.height, percent, 180) };
}
