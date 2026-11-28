/**
 * The main window's page scrolls in its own box above the launch bar, not the window
 * the bar then reaches the window's edge. Where there is no such box
 * (a screen drawn alone, as in tests), the window scrolls as before.
 */
export const PAGE_SCROLL_ID = 'page-scroll';

function scroller(): HTMLElement | null {
  return document.getElementById(PAGE_SCROLL_ID);
}

/** How far the page is scrolled down. */
export function pageScrollTop(): number {
  return scroller()?.scrollTop ?? window.scrollY;
}

/** Scrolls the page to `top`, smoothly when asked. */
export function scrollPageTo(top: number, smooth = false): void {
  const options: ScrollToOptions = { top, behavior: smooth ? 'smooth' : 'auto' };
  const box = scroller();
  if (box === null) window.scrollTo(options);
  else if (smooth) box.scrollTo(options);
  else box.scrollTop = top;
}

/** Calls `listener` as the page scrolls; the returned function stops it. */
export function onPageScroll(listener: () => void): () => void {
  const target: HTMLElement | Window = scroller() ?? window;
  target.addEventListener('scroll', listener, { passive: true });
  return () => {
    target.removeEventListener('scroll', listener);
  };
}
