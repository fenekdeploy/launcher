/**
 * Brings the focused field back into view now and each time the window gets lower (the
 * keyboard opens, the phone turns): a bar that sticks to the bottom of the page must
 * never sit over what the player is typing in. The page's scroll padding (App.module.css,
 * `[data-save-bar]`) keeps the room for the bar. Returns the cleanup.
 */
export function keepFocusedInView(): () => void {
  const show = () => {
    const field = document.activeElement;
    if (!(field instanceof HTMLElement) || field === document.body) return;
    if (!field.matches('input, textarea, select, [contenteditable="true"]')) return;
    // Test pages (jsdom) have no scrolling.
    if (typeof field.scrollIntoView === 'function') field.scrollIntoView({ block: 'nearest' });
  };
  const frame = requestAnimationFrame(show);
  const view = window.visualViewport;
  view?.addEventListener('resize', show);
  window.addEventListener('resize', show);
  return () => {
    cancelAnimationFrame(frame);
    view?.removeEventListener('resize', show);
    window.removeEventListener('resize', show);
  };
}
