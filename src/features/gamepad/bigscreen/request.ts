import { useEffect, useRef } from 'react';

// Asking for the big screen from anywhere (Settings' button) without a prop through
// every screen: one event on the window that the shell hears.
const EVENT = 'launcher-big-screen';

/** Opens the big screen. */
export function openBigScreen() {
  window.dispatchEvent(new CustomEvent(EVENT));
}

/** Calls `onOpen` whenever the big screen is asked for. */
export function useBigScreenRequest(onOpen: () => void) {
  const latest = useRef(onOpen);
  useEffect(() => {
    latest.current = onOpen;
  });
  useEffect(() => {
    const listener = () => {
      latest.current();
    };
    window.addEventListener(EVENT, listener);
    return () => {
      window.removeEventListener(EVENT, listener);
    };
  }, []);
}
