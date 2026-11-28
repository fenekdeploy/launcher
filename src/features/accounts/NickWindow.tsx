import { useEffect, useRef, useSyncExternalStore } from 'react';
import type { AccountSummary } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { NickDialog } from './NickDialog';
import { nickShown, setNickShown, subscribeNick } from './nickOpen';

/** The window asks again after a return from xbox.com at most this often. */
const RECHECK_EVERY_MS = 10_000;

/**
 * The nick window over any screen. It opens by itself once a sign-in owns
 * Minecraft but has no nick yet; while the account waits for its Xbox profile, the
 * launcher checks it again each time its window comes back to the front (from
 * xbox.com), so nobody presses "Check".
 */
export function NickWindow({ account }: { account: AccountSummary }) {
  const shown = useSyncExternalStore(subscribeNick, nickShown);
  const setup = account.nickSetup;

  // Opens by itself when a sign-in comes to need a nick, not again after "Later".
  const before = useRef(setup);
  useEffect(() => {
    if (setup === 'nick' && before.current !== 'nick') setNickShown(null);
    if (setup === null && nickShown() === null) setNickShown(undefined);
    before.current = setup;
  }, [setup]);

  // Back from xbox.com: the account is checked again.
  const last = useRef(0);
  useEffect(() => {
    if (setup !== 'xbox') return undefined;
    const again = () => {
      if (document.visibilityState !== 'visible') return;
      const now = Date.now();
      if (now - last.current < RECHECK_EVERY_MS) return;
      last.current = now;
      void ipc.nickRecheck().catch(() => undefined);
    };
    window.addEventListener('focus', again);
    document.addEventListener('visibilitychange', again);
    return () => {
      window.removeEventListener('focus', again);
      document.removeEventListener('visibilitychange', again);
    };
  }, [setup]);

  if (shown === undefined || (shown === null && setup !== 'nick')) return null;
  return (
    <NickDialog
      key={shown?.id ?? 'new'}
      profileId={shown?.id ?? null}
      head={shown?.head ?? null}
      onClose={() => {
        setNickShown(undefined);
      }}
    />
  );
}
