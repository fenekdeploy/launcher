import { useCallback } from 'react';
import { ipc } from '../../lib/ipc';
import { useCommand } from '../../lib/useCommand';

/** "Undo" of a change of a layout by its number, held by the screen that shows it. */
export function useTouchUndo() {
  return useCommand(
    useCallback(
      (requestId: string, undo: number) => ipc.undoTouchLayout(undo, requestId).then(() => true),
      [],
    ),
  );
}
