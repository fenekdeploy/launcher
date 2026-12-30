import type { ReactNode } from 'react';
import { Button } from '../../components/Button';
import type { ExternalLink, LauncherError } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useShownError } from '../../lib/useShownError';
import type english from '../../locales/messages/en.json';

const s = strings.signInWays;
const t = strings.accountView;

type Dead = 'noGame' | 'child' | 'terms' | 'declined';

/** The core's words (src-tauri/src/auth/protocol.rs, device.rs) that tell these refusals
 * apart, since they share a code; as keys of the catalog, so a changed text fails here. */
const SAID = {
  'This child account must be added to a Microsoft family, or a parent must allow online play.':
    'child',
  'This account hasn’t accepted the Xbox terms yet. Sign in at xbox.com to accept them.': 'terms',
  'Sign-in was declined on the other device.': 'declined',
} as const satisfies Partial<Record<keyof typeof english.errors, Dead>>;

/** A refused sign-in that another try alone does not get past; null for the rest. */
export function deadEnd(error: LauncherError | null): Dead | null {
  if (error === null) return null;
  if (error.code === 'NO_GAME_ACCESS') return 'noGame';
  return (SAID as Readonly<Record<string, Dead | undefined>>)[error.message] ?? null;
}

/** A refused sign-in in words, and what gets past it. */
export interface Ways {
  title: string;
  text: string;
  buttons: ReactNode;
  /** Why a page did not open. */
  failed: string | null;
}

/** The words and the buttons for `dead`; the same on the screen and in the code window. */
export function useWays(
  dead: Dead | null,
  onSignIn: () => void,
  onByNick: (() => void) | undefined,
  size: 'small' | 'normal' = 'small',
): Ways | null {
  const opening = useShownError();
  if (dead === null) return null;
  const go = (link: ExternalLink) => () => {
    opening.clear();
    void ipc.openExternal(link).catch(opening.catcher);
  };
  const nick = onByNick !== undefined && (
    <Button size={size} onClick={onByNick}>
      {s.byNick}
    </Button>
  );
  const failed = opening.error;
  if (dead === 'noGame')
    return {
      failed,
      title: strings.welcome.noGameTitle,
      text: s.noGameText,
      buttons: (
        <>
          <Button variant="primary" size={size} onClick={onSignIn}>
            {s.other}
          </Button>
          <Button size={size} onClick={go('buy_minecraft')}>
            {s.buy}
          </Button>
          {nick}
        </>
      ),
    };
  if (dead === 'declined')
    return {
      failed,
      title: s.declinedTitle,
      text: s.declinedText,
      buttons: (
        <Button variant="primary" size={size} onClick={onSignIn}>
          {strings.phoneSignIn.newCode}
        </Button>
      ),
    };
  return {
    failed,
    title: dead === 'child' ? s.childTitle : s.termsTitle,
    text: dead === 'child' ? s.childText : s.termsText,
    buttons: (
      <>
        <Button
          variant="primary"
          size={size}
          onClick={go(dead === 'child' ? 'family_settings' : 'xbox_profile')}
        >
          {dead === 'child' ? s.family : s.xbox}
        </Button>
        <Button size={size} onClick={onSignIn}>
          {t.signInAgain}
        </Button>
        {nick}
      </>
    ),
  };
}
