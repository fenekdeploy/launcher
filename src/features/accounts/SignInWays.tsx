import type { ReactNode } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import type { ExternalLink, MicrosoftAccount, NickSetup } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { localizeError, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { useShownError } from '../../lib/useShownError';
import styles from './SignInWays.module.css';
import { openNick } from './nickOpen';
import { type Ways, deadEnd } from './useWays';

const s = strings.signInWays;
const t = strings.accountView;

/** What is wrong with a saved account, over the screen: in the players' list it is past
 * the window's edge. */
export function SavedProblem({
  account,
  onSignIn,
  onPhone,
}: {
  account: MicrosoftAccount;
  /** Absent where signing in is not possible. */
  onSignIn: (() => void) | undefined;
  onPhone: (() => void) | undefined;
}) {
  const check = useCommand((requestId: string, id: string) => ipc.verifyAccount(id, requestId));
  const opening = useShownError();
  const name = account.profileName;
  const go = (link: ExternalLink) => () => {
    opening.clear();
    void ipc.openExternal(link).catch(opening.catcher);
  };
  const again = (
    <Button size="small" disabled={check.pending} onClick={() => void check.run(account.profileId)}>
      {t.checkAgain}
    </Button>
  );
  let title: string = t.stateTitle[account.state];
  const said = account.error === null ? null : localizeError(account.error);
  let text: string = said ?? t.stateHint[account.state as keyof typeof t.stateHint];
  let buttons: ReactNode = again;
  if (account.state === 'reauth_required') {
    title = s.savedReauth({ name });
    text = s.savedReauthText;
    buttons = (
      <>
        {onSignIn !== undefined && (
          <Button variant="primary" size="small" onClick={onSignIn}>
            {t.signInAgain}
          </Button>
        )}
        {onPhone !== undefined && (
          <Button size="small" onClick={onPhone}>
            <Icon name="phone" size={16} />
            {strings.phoneSignIn.pendingPhone}
          </Button>
        )}
      </>
    );
  } else if (account.state === 'no_access') {
    title = s.savedNoGame({ name });
    text = s.savedNoGameText;
    buttons = (
      <>
        {onSignIn !== undefined && (
          <Button variant="primary" size="small" onClick={onSignIn}>
            {s.other}
          </Button>
        )}
        <Button size="small" onClick={go('buy_minecraft')}>
          {s.buy}
        </Button>
        {again}
      </>
    );
  } else if (account.state === 'restricted') {
    const why = deadEnd(account.error);
    title = s.savedRestricted({ name });
    if (why === 'child') text = s.savedRestrictedText;
    buttons = (
      <>
        <Button
          variant="primary"
          size="small"
          onClick={go(why === 'child' ? 'family_settings' : 'xbox_profile')}
        >
          {why === 'child' ? s.family : t.links.xbox_profile}
        </Button>
        {again}
      </>
    );
  } else if (account.state === 'profile_setup_required') {
    buttons = (
      <>
        <Button variant="primary" size="small" onClick={go('xbox_profile')}>
          {t.links.xbox_profile}
        </Button>
        {again}
      </>
    );
  } else if (account.state === 'app_not_approved') {
    buttons = (
      <>
        {again}
        <Button size="small" onClick={go('minecraft_help')}>
          {t.links.minecraft_help}
        </Button>
      </>
    );
  }
  return (
    <WaysNotice
      title={title}
      text={text}
      buttons={buttons}
      failed={opening.error ?? (check.error === said ? null : check.error)}
    />
  );
}

/** The account just signed in owns the game and lacks one step: said over the
 * screen for the same reason. */
export function SetupProblem({ setup }: { setup: NickSetup }) {
  const n = strings.accounts.nick;
  const opening = useShownError();
  return (
    <WaysNotice
      title={setup === 'nick' ? s.setupNick : s.setupXbox}
      text={setup === 'nick' ? s.setupNickText : n.rowXbox}
      failed={opening.error}
      buttons={
        <Button
          variant="primary"
          size="small"
          onClick={() => {
            if (setup === 'nick') openNick(null);
            else void ipc.openExternal('xbox_profile').catch(opening.catcher);
          }}
        >
          {setup === 'nick' ? n.rowPick : n.xboxButton}
        </Button>
      }
    />
  );
}

/** The refusal's words, bold title first, and its buttons under them. */
export function WaysNotice({ title, text, buttons, failed }: Ways) {
  return (
    <Notice tone="warning">
      <p>
        <strong>{title}</strong>
      </p>
      <p>{text}</p>
      {buttons !== null && <div className={styles.ways}>{buttons}</div>}
      {failed !== null && <p role="alert">{failed}</p>}
    </Notice>
  );
}
