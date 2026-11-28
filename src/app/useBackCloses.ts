import { useEffect, useRef } from 'react';

/** What Back closes, the last opened at the end. */
const stack: { close: () => void }[] = [];
/** Steps back the page took itself, as one closed another way: not the player's Back. */
let own = 0;

function onPop() {
  if (own > 0) {
    own -= 1;
    return;
  }
  stack.pop()?.close();
}

/**
 * While a phone's screen or sheet over the page is open, the phone's own Back closes it
 * it adds an entry to the page's history, which the system's Back steps back
 * from, and closes the last one opened first. Closed another way, the last one takes
 * its entry back, so Back never has to be pressed twice.
 */
export function useBackCloses(isOpen: boolean, close: () => void) {
  const latest = useRef(close);
  useEffect(() => {
    latest.current = close;
  }, [close]);
  useEffect(() => {
    if (!isOpen) return;
    const entry = {
      close: () => {
        latest.current();
      },
    };
    if (stack.length === 0) window.addEventListener('popstate', onPop);
    stack.push(entry);
    window.history.pushState(null, '');
    return () => {
      const at = stack.indexOf(entry);
      if (at >= 0) {
        stack.splice(at, 1);
        // An earlier one's entry stays, an empty step for Back, rather than going back
        // past the ones opened after it.
        if (at === stack.length) {
          own += 1;
          window.history.back();
        }
      }
      if (stack.length === 0 && own === 0) window.removeEventListener('popstate', onPop);
    };
  }, [isOpen]);
}
