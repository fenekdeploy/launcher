import { useEffect, useState } from 'react';
import { numberLocale, strings } from '../../lib/strings';

const t = strings.parental;

/** The time now, taken again every `every` ms: for what runs out while a screen is open. */
export function useNow(every = 15_000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, every);
    return () => {
      window.clearInterval(timer);
    };
  }, [every]);
  return now;
}

/** Minutes as the interface says them: "45 min", "2 h", "1 h 20 min". */
export function minutesText(minutes: number): string {
  const whole = Math.max(0, Math.round(minutes));
  const h = Math.floor(whole / 60);
  const m = whole % 60;
  const n = (value: number) => value.toLocaleString(numberLocale());
  if (h === 0) return t.minutes({ m: n(m) });
  if (m === 0) return t.hours({ h: n(h) });
  return t.hoursMinutes({ h: n(h), m: n(m) });
}

/** A time of day (minutes after midnight) as this language writes it: "21:30". */
export function dayMinuteText(minute: number): string {
  const at = new Date(2000, 0, 1, Math.floor(minute / 60), minute % 60);
  return at.toLocaleTimeString(numberLocale(), { hour: '2-digit', minute: '2-digit' });
}

/** The limits a parent picks from: 15 minutes to 8 hours, in steps of 15. */
export const LIMIT_STEPS: readonly number[] = Array.from({ length: 32 }, (_, i) => (i + 1) * 15);

/** The times of day bedtime starts and ends at, every 30 minutes. */
export const DAY_STEPS: readonly number[] = Array.from({ length: 48 }, (_, i) => i * 30);

/** When play opens again: "at 07:00" today or "tomorrow at 07:00". */
export function againText(until: string, now = new Date()): string {
  const at = new Date(until);
  const time = at.toLocaleTimeString(numberLocale(), { hour: '2-digit', minute: '2-digit' });
  return at.toDateString() === now.toDateString() ? t.again({ time }) : t.againTomorrow({ time });
}

/** Time in game in a list row: whole hours from an hour on ("12 h"), else minutes. */
export function playedShort(minutes: number): string {
  return minutes >= 60 ? minutesText(Math.floor(minutes / 60) * 60) : minutesText(minutes);
}

/** A recovery code typed far enough to ask: sixteen letters and digits. */
export function recoveryReady(code: string): boolean {
  return code.replace(/[^A-Z0-9]/gi, '').length === 16;
}

/** The most blocks a day's column holds. */
const MOST_BLOCKS = 8;
/** What one block can stand for, in minutes: the smallest that fits the week's longest day. */
const BLOCK_STEPS = [15, 30, 60, 120, 240, 480, 1440];

/** Minutes one block stands for this week. */
export function blockMinutes(most: number): number {
  return BLOCK_STEPS.find((step) => most / step <= MOST_BLOCKS) ?? 1440;
}

/** Blocks in a day's column: none for no play, at least one for any, at most `MOST_BLOCKS`. */
export function blocksFor(minutes: number, step: number): number {
  if (minutes <= 0) return 0;
  return Math.min(MOST_BLOCKS, Math.max(1, Math.round(minutes / step)));
}
