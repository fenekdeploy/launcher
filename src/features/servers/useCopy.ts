import { useState } from 'react';

/** Copies a server's address; `copied` is true for a moment after. */
export function useCopy(address: string) {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    void navigator.clipboard
      .writeText(address)
      .then(() => {
        setCopied(true);
        window.setTimeout(() => {
          setCopied(false);
        }, 1500);
      })
      .catch(() => undefined);
  };
  return { copied, copy };
}
