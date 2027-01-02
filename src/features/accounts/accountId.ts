import { createContext } from 'react';

/** The signed-in launcher account's id: what a part read of one account (its email) is
 * never shown for another after a switch. */
export const LauncherAccountId = createContext<string | null>(null);
