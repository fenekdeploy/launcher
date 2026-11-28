import { useCallback, useEffect, useState } from 'react';
import type { SteamState } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

/** Steam on this computer, asked once per screen; null until known or on a phone. */
export function useSteamState(enabled = true): { steam: SteamState | null; refresh: () => void } {
  const [steam, setSteam] = useState<SteamState | null>(null);
  const [asked, setAsked] = useState(0);
  useEffect(() => {
    if (!enabled) return;
    let live = true;
    ipc
      .steamState()
      .then((state) => {
        if (live) setSteam(steamStateOf(state));
      })
      .catch(() => {
        if (live) setSteam(null);
      });
    return () => {
      live = false;
    };
  }, [enabled, asked]);
  const refresh = useCallback(() => {
    setAsked((n) => n + 1);
  }, []);
  return { steam, refresh };
}

/** A state from the core, or null when an answer has not its shape (a test's core). */
export function steamStateOf(value: unknown): SteamState | null {
  if (value === null || typeof value !== 'object') return null;
  const state = value as Partial<SteamState>;
  return typeof state.found === 'boolean' && Array.isArray(state.instances)
    ? (state as SteamState)
    : null;
}
