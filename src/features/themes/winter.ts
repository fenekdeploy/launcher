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

/** A seed from a text, so a card keeps its drift. */
export function seedOf(text: string): number {
  let seed = 0;
  for (const ch of text) seed = (seed * 31 + (ch.codePointAt(0) ?? 0)) % 9973;
  return seed;
}
