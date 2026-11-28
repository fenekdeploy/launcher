import { useEffect } from 'react';
import type { Appearance, Theme } from '../lib/contracts';
import { applyTheme, storeTheme } from '../lib/theme';
import { type Shown, showAppearance, shownOf, storeAppearance } from '../features/themes/apply';

/** Applies the user's light or dark choice ("system" follows the OS preference) and
 * the theme of "More → Themes". Until the settings arrive what was kept from
 * last time stays (main.tsx). */
export function useTheme(theme: Theme | undefined, appearance: Appearance | undefined): void {
  // Every snapshot brings a new object; only a change of what it says repaints.
  const kept = appearance === undefined ? undefined : JSON.stringify(shownOf(appearance));
  useEffect(() => {
    if (theme === undefined) return;
    applyTheme(theme);
    storeTheme(theme);
    if (kept === undefined) return;
    const shown = JSON.parse(kept) as Shown;
    showAppearance(shown);
    storeAppearance(shown);
  }, [theme, kept]);
}
