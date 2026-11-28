import { windowAlive } from './ipc';

/** How often the window says it works; the core waits 45 s before judging. */
export const ALIVE_EVERY_MS = 10_000;

/**
 * Tells the core every few seconds that the main window works, and at once when its
 * page is shown or hidden: a shown window that stops saying so froze or lost
 * its page, and the core records that and reloads it. Gives the stop.
 */
export function startAliveSignal(): () => void {
  const say = () => {
    void windowAlive(document.visibilityState === 'visible');
  };
  say();
  const timer = window.setInterval(say, ALIVE_EVERY_MS);
  document.addEventListener('visibilitychange', say);
  return () => {
    window.clearInterval(timer);
    document.removeEventListener('visibilitychange', say);
  };
}
