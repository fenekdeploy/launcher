// The card of a crash search on the Installations screen, brought into sight from
// the launch bar when Play needs it.

export const CRASH_SEARCH_ID = 'crash-search';

export function showCrashSearch() {
  document.getElementById(CRASH_SEARCH_ID)?.scrollIntoView({ block: 'nearest' });
}
