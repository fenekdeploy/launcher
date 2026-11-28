import { fireEvent } from '@testing-library/react';

/**
 * Opens every option row that is closed: what a feature does
 * and changed shows on a press, and a test reads it the way a player opens it.
 */
export function openRows(): void {
  for (const toggle of document.querySelectorAll<HTMLButtonElement>(
    'section > button[aria-expanded="false"][aria-controls]',
  )) {
    fireEvent.click(toggle);
  }
}
