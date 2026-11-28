import { useEffect, useState } from 'react';
import type { Theme } from '../../lib/contracts';

const QUERY = '(prefers-color-scheme: dark)';

function systemDark(): boolean {
  return typeof window.matchMedia === 'function' && window.matchMedia(QUERY).matches;
}

/** Whether the launcher shows its dark look now, for "system" as the OS says. */
export function useDark(theme: Theme): boolean {
  const [system, setSystem] = useState(systemDark);
  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return;
    const query = window.matchMedia(QUERY);
    const changed = () => {
      setSystem(query.matches);
    };
    query.addEventListener('change', changed);
    return () => {
      query.removeEventListener('change', changed);
    };
  }, []);
  return theme === 'dark' || (theme === 'system' && system);
}
