import { useEffect, useRef, useState } from 'react';
import type { AppSnapshot } from './contracts';

/** How many times the internet came back while this shows: what a screen could not get
 * offline is asked for again when the number grows. */
export function useReturns(network: AppSnapshot['network']): number {
  const [returns, setReturns] = useState(0);
  const wasOffline = useRef(network === 'offline');
  useEffect(() => {
    if (network === 'offline') wasOffline.current = true;
    else if (network === 'online' && wasOffline.current) {
      wasOffline.current = false;
      setReturns((count) => count + 1);
    }
  }, [network]);
  return returns;
}
