import { useEffect, useRef } from 'react';

/**
 * Reads the core again and again while `active`, each read `every` milliseconds after the
 * last one ended (at once when it answers `true`: more is waiting). Nothing is read while
 * the window or the phone's screen is hidden.
 */
export function usePoll(active: boolean, every: number, read: () => Promise<boolean>) {
  const latest = useRef(read);
  useEffect(() => {
    latest.current = read;
  });
  useEffect(() => {
    if (!active) return;
    let gone = false;
    const over = () => gone;
    let reading = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const tick = async () => {
      if (over() || reading || document.hidden) return;
      reading = true;
      const more = await latest.current();
      reading = false;
      if (!over()) timer = setTimeout(() => void tick(), more ? 0 : every);
    };
    const shown = () => {
      clearTimeout(timer);
      void tick();
    };
    void tick();
    document.addEventListener('visibilitychange', shown);
    return () => {
      gone = true;
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', shown);
    };
  }, [active, every]);
}
