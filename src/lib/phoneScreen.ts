import { useEffect, useState } from 'react';

/**
 * A phone's screen, by the window's size, as the style sheets have it: upright below
 * 600 px, or on its side, wide and low. The width's upper bound keeps out a tablet whose
 * keyboard takes half of the height.
 */
export const UPRIGHT = '(max-width: 600px)';
export const SIDEWAYS = '(min-width: 601px) and (max-width: 1000px) and (max-height: 500px)';

/** Whether a media query holds, kept current as the window turns or resizes. */
export function useMedia(media: string): boolean {
  const [holds, setHolds] = useState(
    () => typeof window.matchMedia === 'function' && window.matchMedia(media).matches,
  );
  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return;
    const query = window.matchMedia(media);
    const changed = () => {
      setHolds(query.matches);
    };
    changed();
    query.addEventListener('change', changed);
    return () => {
      query.removeEventListener('change', changed);
    };
  }, [media]);
  return holds;
}

/** A phone on its side: the screens and Play stand in one column. */
export function useSideways(): boolean {
  return useMedia(SIDEWAYS);
}
