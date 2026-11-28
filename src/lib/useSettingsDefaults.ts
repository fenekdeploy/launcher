import { useEffect, useState } from 'react';
import type { SettingsView } from './contracts';
import { ipc } from './ipc';

/** Asked once a run: the defaults are the core's `impl Default` and do not change. */
let known: SettingsView | null = null;
let asked: Promise<SettingsView | null> | null = null;

function ask(): Promise<SettingsView | null> {
  asked ??= ipc
    .settingsDefaults()
    .then((found) => {
      known = found;
      return found;
    })
    .catch(() => {
      // "Reset" stays hidden; the next screen asks again.
      asked = null;
      return null;
    });
  return asked;
}

/**
 * The launcher's settings as a fresh install has them, from the core: what
 * "Reset" puts back. Null until they come, or when the core could not tell.
 */
export function useSettingsDefaults(): SettingsView | null {
  const [defaults, setDefaults] = useState<SettingsView | null>(known);
  useEffect(() => {
    if (defaults !== null) return;
    let live = true;
    void ask().then((found) => {
      if (live && found !== null) setDefaults(found);
    });
    return () => {
      live = false;
    };
  }, [defaults]);
  return defaults;
}

/** Tests only: the next screen asks the core again. */
export function forgetSettingsDefaults(): void {
  known = null;
  asked = null;
}
