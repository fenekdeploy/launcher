/** The focus was dropped: the control that had it went away, and WebView2 left it on the page. */
export function focusLost(): boolean {
  const at = document.activeElement;
  return at === null || at === document.body;
}

/** A key pressed in a field (a text box, a list, editable text) types there: page shortcuts leave it alone. */
export function typing(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || target.closest('input, textarea, select') !== null)
  );
}
