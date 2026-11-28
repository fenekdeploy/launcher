import { useState } from 'react';
import { useAppInfo } from '../../app/useAppInfo';
import type { LauncherAccountView } from '../../lib/contracts';
import { LauncherPhoneSignIn } from './LauncherPhoneSignIn';

/** Sign-in from a phone is for a computer: a phone signs in on its own screen. */
export function usePhoneOffered(): boolean {
  const { state: info } = useAppInfo();
  return !(info.status === 'ready' && (info.info as { os?: string } | null)?.os === 'android');
}

/** A "From the phone" way into the launcher account: what opens it (undefined on a
 * phone) and the window while it is open, to put on the screen. */
export function useLauncherPhone(account: LauncherAccountView) {
  const offered = usePhoneOffered();
  const [open, setOpen] = useState(false);
  return {
    open: offered
      ? () => {
          setOpen(true);
        }
      : undefined,
    window: open && (
      <LauncherPhoneSignIn
        account={account}
        onClose={() => {
          setOpen(false);
        }}
      />
    ),
  };
}
