import { createContext, useContext } from 'react';

/**
 * When and where snow lies in winter; Snow.tsx draws it.
 */

/** December, January and February. */
export function isWinter(date: Date): boolean {
  const month = date.getMonth();
  return month === 11 || month <= 1;
}

/** Whether snow lies now, and whether flakes may fall (animations on). */
export interface Snow {
  lies: boolean;
  falls: boolean;
}

const SnowContext = createContext<Snow>({ lies: false, falls: false });

export const SnowProvider = SnowContext.Provider;

export function useSnow(): Snow {
  return useContext(SnowContext);
}

export function systemStill(): boolean {
  return (
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
}

/** 0–99 from a number, the same every time. */
export function noise(i: number): number {
  const x = Math.sin(i * 12.9898 + 78.233) * 43758.5453;
  return Math.floor((x - Math.floor(x)) * 100);
}

/** A seed from a text, so a card keeps its drift. */
export function seedOf(text: string): number {
  let seed = 0;
  for (const ch of text) seed = (seed * 31 + (ch.codePointAt(0) ?? 0)) % 9973;
  return seed;
}

/** Column heights of a drift in 4 px blocks, 4 to 16 px: each column a block higher
 * or lower than the last at most, the ends low. */
export function drift(columns: number, seed: number): number[] {
  const heights: number[] = [];
  let h = 8;
  for (let i = 0; i < columns; i += 1) {
    const n = noise(i + seed);
    h = Math.max(4, Math.min(16, h + (n < 30 ? -4 : n < 70 ? 0 : 4)));
    heights.push(i === 0 || i === columns - 1 ? 4 : h);
  }
  return heights;
}
