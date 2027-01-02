import { useState } from 'react';
import { friendsProblem } from '../../lib/ipc';
import { problemText } from './useFriends';

/** Runs one friends action at a time and keeps what went wrong. */
export function useAction() {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** The service's word for what went wrong, for a caller that shows more than its text. */
  const [problem, setProblem] = useState<ReturnType<typeof friendsProblem> | null>(null);
  const run = async <T>(work: () => Promise<T>): Promise<T | null> => {
    setPending(true);
    setError(null);
    setProblem(null);
    try {
      return await work();
    } catch (e) {
      const word = friendsProblem(e);
      setProblem(word);
      setError(problemText(word));
      return null;
    } finally {
      setPending(false);
    }
  };
  return { pending, error, problem, run };
}
