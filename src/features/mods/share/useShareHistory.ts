import { useEffect, useState } from 'react';
import type { ModsShareHistory, ModsShareStep } from '../../../lib/contracts';
import { ipc } from '../../../lib/ipc';

/** A shared pack's history as the share screen holds it. */
export interface ShareHistoryState {
  code: string | null;
  history: ModsShareHistory | 'failed' | null;
  /** What the last restore said, shown above the history. */
  said: string | null;
  /** The version whose restore window is open. */
  restoring: ModsShareStep | null;
  onBack: (step: ModsShareStep | null) => void;
  /** A restore ended: says `text` and reads the history again. */
  onDone: (text: string) => void;
}

/** The code's history, read once and again after each restore; `onRestored` lets the
 * screen read what depends on it again too. */
export function useShareHistory(code: string | null, onRestored?: () => void): ShareHistoryState {
  const [history, setHistory] = useState<ModsShareHistory | 'failed' | null>(null);
  const [round, setRound] = useState(0);
  const [restoring, setRestoring] = useState<ModsShareStep | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  useEffect(() => {
    if (code === null) return;
    let live = true;
    ipc.modsShareHistory(code).then(
      (found) => {
        if (live) setHistory(found);
      },
      () => {
        if (live) setHistory('failed');
      },
    );
    return () => {
      live = false;
    };
  }, [code, round]);
  return {
    code,
    history,
    said,
    restoring,
    onBack: setRestoring,
    onDone: (text) => {
      setRestoring(null);
      setSaid(text);
      setRound((n) => n + 1);
      onRestored?.();
    },
  };
}
