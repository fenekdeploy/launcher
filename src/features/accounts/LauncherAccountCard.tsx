import { ErrorLine } from '../../components/ErrorLine';
import { useEffect, useId, useRef, useState } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Logo } from '../../components/Logo';
import { Notice } from '../../components/Notice';
import { StatusBadge } from '../../components/StatusBadge';
import forms from '../../components/forms.module.css';
import type {
  LauncherAccountEmail,
  LauncherAccountProblem,
  LauncherAccountView,
} from '../../lib/contracts';
import { accountProblem, ipc } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { showFriends } from '../friends/showChat';
import styles from './Accounts.module.css';
import { AccountSafetyDialog, SignOutDialog } from './AccountSafety';
import { EmailFixDialog } from './EmailFixDialog';
import { LauncherPitch } from './LauncherPitch';
import { OnlineFriends, OwnFigure, ProfileTiles } from './LauncherProfile';
import { useCloset, useProfileFriends } from './useProfile';
import { RowMenu } from './PlayersTable';
import { SignInWait } from './LauncherSignIn';
import { useLauncherPhone } from './useLauncherPhone';
import { useLauncherWindow } from './useLauncherWindow';
import { AchievementsStrip } from '../achievements/AchievementsStrip';

const a = strings.accounts;

interface Props {
  view: LauncherAccountView;
  /** The skin of the signed-in account, for its head. */
  texture: string | null;
  /** The nick is being changed (from this card's ⋯ or the table's). */
  editing: boolean;
  onEditing: (editing: boolean) => void;
  /** `forget`: a school or shared computer forgets this device too. */
  onSignOut: (forget: boolean) => void;
  signingOut: boolean;
  signOutError: string | null;
  /** Opens the Skins tab, where this account's skin and cape are changed. */
  onOpenSkins?: (() => void) | undefined;
  /** Opens the Worlds tab. */
  onOpenWorlds?: (() => void) | undefined;
}

/** The launcher account first on the screen (Accounts variant 1): signed
 * out, what it gives and Create / Sign in, which open its own window; signed in, its
 * figure, nick, skin, friends and worlds, email confirmation (and a wrong address put
 * right), and the rest in its ⋯.
 * Passwords are only typed on oauth.lapi.sh's pages, never here. */
export function LauncherAccountCard({
  view,
  texture,
  editing,
  onEditing,
  onSignOut,
  signingOut,
  signOutError,
  onOpenSkins,
  onOpenWorlds,
}: Props) {
  const open = useLauncherWindow();
  const phone = useLauncherPhone(view);
  const [exporting, setExporting] = useState(false);
  const resend = useCommand(() => ipc.launcherAccountResendConfirmation());
  const [problem, setProblem] = useState<LauncherAccountProblem | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const shown = problem ?? view.problem;
  const signedIn = view.id !== null && view.nick !== null;
  const closet = useCloset(signedIn && !view.needsSignIn ? view.nick : null);
  const friends = useProfileFriends();
  const [checking, setChecking] = useState(false);
  const lastCheck = useRef(0);
  const [safety, setSafety] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const [fixing, setFixing] = useState(false);

  /** Asks the server whether the email is confirmed now. Quiet: only the badge changes
   * (the automatic check when the launcher comes back). */
  const recheck = async (quiet: boolean) => {
    lastCheck.current = Date.now();
    if (!quiet) {
      setChecking(true);
      setDone(null);
      setProblem(null);
    }
    try {
      const confirmed = await ipc.launcherAccountRecheck();
      if (!quiet) setDone(confirmed ? a.launcherNowConfirmed : a.launcherStillNotConfirmed);
      else if (confirmed) setDone(a.launcherNowConfirmed);
    } catch (e) {
      if (!quiet) setProblem(accountProblem(e));
    } finally {
      if (!quiet) setChecking(false);
    }
  };

  // Confirming happens in the browser: back in the launcher, look again (at most every
  // 15 seconds).
  const waiting = signedIn && !view.emailVerified && !view.needsSignIn;
  // The address waiting to be confirmed, in sight on the card so a typo shows at once;
  // read again after it is fixed. Never kept.
  // A letter to it that came back (no such mailbox) turns the card to fixing it.
  const [readAddress, setAddress] = useState<LauncherAccountEmail | null>(null);
  // Another account: what was read, said or asked for the last one goes, its address first.
  const [of, setOf] = useState(view.id);
  if (of !== view.id) {
    setOf(view.id);
    setAddress(null);
    setDone(null);
    setProblem(null);
    setFixing(false);
  }
  const address = waiting && readAddress !== null ? readAddress.email : null;
  const bounced = waiting && readAddress?.bounced === true;
  // The mailbox had no room for the letter: sending it again comes first.
  const full = waiting && !bounced && readAddress?.full === true;
  // Letters take hours right now: it comes by itself, so nothing asks for another.
  const late = waiting && !bounced && !full && readAddress?.late === true;
  useEffect(() => {
    if (!waiting) return undefined;
    let live = true;
    ipc.launcherAccountEmail().then(
      (read: LauncherAccountEmail | null) => {
        if (live) setAddress(read !== null && read.email !== '' ? read : null);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [waiting, done, view.id]);
  const recheckRef = useRef(recheck);
  useEffect(() => {
    recheckRef.current = recheck;
  });
  useEffect(() => {
    if (!waiting) return;
    const onFocus = () => {
      if (Date.now() - lastCheck.current > 15_000) void recheckRef.current(true);
    };
    window.addEventListener('focus', onFocus);
    return () => {
      window.removeEventListener('focus', onFocus);
    };
  }, [waiting]);

  /** Saves the account's data where the player chooses. */
  const exportData = async () => {
    setExporting(true);
    setDone(null);
    setProblem(null);
    try {
      const name = await ipc.launcherAccountExport(strings.windowTitles.saveAccountData);
      if (name !== null) setDone(a.launcherExported({ name }));
    } catch (e) {
      setProblem(
        typeof e === 'string' && e in a.launcherProblems ? (e as LauncherAccountProblem) : 'server',
      );
    } finally {
      setExporting(false);
    }
  };

  /** "Fix email": a button beside "Resend" on a computer, the ⋯'s first item on a phone,
   * whose card keeps one primary and one other button. */
  const fixEmail = () => {
    setDone(null);
    setProblem(null);
    setFixing(true);
  };

  /** "I've confirmed it": the primary button while the letter may still come, an
   * ordinary one once it came back or did not fit. */
  const confirmedButton = (primary: boolean) => (
    <Button
      variant={primary ? 'primary' : 'secondary'}
      size="small"
      aria-disabled={checking || undefined}
      onClick={() => {
        if (!checking) void recheck(false);
      }}
    >
      {checking ? a.launcherChecking : a.launcherConfirmedButton}
    </Button>
  );

  const entries: MenuItem[] = [];
  // On a phone the card keeps two buttons; "Fix email" goes to the "⋯" unless a letter
  // came back, when it is the card's own primary button.
  if (signedIn && !view.needsSignIn && !view.emailVerified && onPhone() && !bounced) {
    entries.push({ kind: 'item', key: 'email', label: a.launcherFixEmail, onSelect: fixEmail });
  }
  if (signedIn && !view.needsSignIn) {
    entries.push(
      {
        kind: 'item',
        key: 'nick',
        label: a.launcherChangeNick,
        onSelect: () => {
          onEditing(true);
        },
      },
      {
        kind: 'item',
        key: 'safety',
        label: strings.accountSafety.menu,
        hint: strings.accountSafety.menuHint,
        onSelect: () => {
          setSafety(true);
        },
      },
      {
        kind: 'item',
        key: 'export',
        label: a.launcherExport,
        hint: a.launcherExportHint,
        onSelect: () => {
          if (!exporting) void exportData();
        },
      },
    );
  }
  if (signedIn) {
    entries.push({
      kind: 'item',
      key: 'out',
      label: a.launcherSignOut,
      hint: a.signOutMenuHint,
      onSelect: () => {
        if (!signingOut) setLeaving(true);
      },
    });
  }
  if (signedIn && !view.needsSignIn) {
    entries.push(
      { kind: 'separator', key: 'sep' },
      {
        kind: 'item',
        key: 'delete',
        label: a.launcherDelete,
        hint: a.launcherDeleteMenuHint,
        danger: true,
        onSelect: () => void open.run('delete'),
      },
    );
  }

  const badge = view.needsSignIn ? (
    <StatusBadge tone="warning" label={a.launcherSignInEnded} />
  ) : !view.emailVerified ? (
    <span className={styles.emailState}>
      <Icon name="mail" size={16} />
      {address === null ? (
        a.launcherEmailNotConfirmed
      ) : (
        <>
          <bdi className={styles.emailAddress} dir="ltr">
            {address}
          </bdi>
          {bounced ? (
            <span className={[styles.emailWord, styles.emailBounced].join(' ')}>
              {a.launcherEmailBounced}
            </span>
          ) : full ? (
            <span className={[styles.emailWord, styles.emailBounced].join(' ')}>
              {a.launcherEmailFull}
            </span>
          ) : (
            <span className={styles.emailWord}>{a.launcherEmailUnconfirmed}</span>
          )}
        </>
      )}
    </span>
  ) : null;

  const windowBusy = view.signingIn || open.pending;
  const status = (
    <>
      {signedIn && view.signingIn && (
        <div className={styles.actions}>
          <SignInWait waiting />
        </div>
      )}
      {done !== null && <p role="status">{done}</p>}
      {shown !== null && <Notice tone="warning">{a.launcherProblems[shown]}</Notice>}
      {(open.error ?? signOutError ?? resend.error) !== null && (
        <Notice tone="danger">{open.error ?? signOutError ?? resend.error}</Notice>
      )}
    </>
  );

  if (!signedIn) {
    return (
      <LauncherPitch
        busy={windowBusy}
        waiting={view.signingIn}
        onRegister={() => void open.run('register')}
        onLogin={() => void open.run('login')}
        onPhone={phone.open}
      >
        {status}
        {phone.window}
      </LauncherPitch>
    );
  }

  const ready = !editing && !view.needsSignIn && view.emailVerified;
  let body;
  if (editing) {
    body = (
      <NickForm
        nick={view.nick ?? ''}
        onDone={() => {
          onEditing(false);
          setDone(a.launcherNickChanged);
        }}
        onCancel={() => {
          onEditing(false);
        }}
      />
    );
  } else if (view.needsSignIn) {
    body = (
      <>
        <p className={styles.hint}>{a.launcherBackAfterSignIn}</p>
        <div className={styles.actions}>
          <Button
            variant="primary"
            size="small"
            disabled={windowBusy}
            onClick={() => void open.run('login')}
          >
            {a.launcherSignInAgain}
          </Button>
          {phone.open !== undefined && (
            <Button variant="ghost" size="small" disabled={windowBusy} onClick={phone.open}>
              <Icon name="phone" size={16} />
              {strings.phoneSignIn.launcherButton}
            </Button>
          )}
        </div>
        {phone.window}
      </>
    );
  } else if (!view.emailVerified) {
    body = (
      <>
        <p className={styles.hint}>
          {bounced
            ? a.launcherBouncedHint
            : full
              ? a.launcherFullHint
              : late
                ? strings.confirmEmail.late
                : a.launcherConfirmHint}
        </p>
        {bounced ? (
          // The letter came back: fixing the address comes first, and sending again to
          // it would only come back too.
          <div className={styles.actions}>
            <Button variant="primary" size="small" onClick={fixEmail}>
              {a.launcherFixEmail}
            </Button>
            {confirmedButton(false)}
          </div>
        ) : (
          <div className={styles.actions}>
            {!full && confirmedButton(true)}
            {!late && (
              <Button
                variant={full ? 'primary' : 'secondary'}
                size="small"
                aria-disabled={resend.pending || undefined}
                onClick={() => {
                  if (resend.pending) return;
                  setDone(null);
                  void resend.run().then((result) => {
                    if (result === undefined) return;
                    setProblem(result);
                    if (result === null) setDone(a.launcherResent);
                  });
                }}
              >
                {a.launcherResend}
              </Button>
            )}
            {full && confirmedButton(false)}
            {!onPhone() && (
              <Button size="small" onClick={fixEmail}>
                {a.launcherFixEmail}
              </Button>
            )}
          </div>
        )}
        {fixing && (
          <EmailFixDialog
            onDone={(email) => {
              setFixing(false);
              // The address keeps its own direction in a right-to-left line.
              setDone(a.launcherEmailFixed({ email: `\u2068${email}\u2069` }));
            }}
            onClose={() => {
              setFixing(false);
            }}
          />
        )}
      </>
    );
  } else {
    body = (
      <>
        <ProfileTiles
          account={view.id}
          closet={closet}
          friends={friends.friends}
          incoming={friends.incoming}
          onOpenSkins={onOpenSkins}
          onOpenWorlds={onOpenWorlds}
        />
        <AchievementsStrip />
        <div className={styles.actions}>
          {onOpenSkins !== undefined && (
            <Button size="small" onClick={onOpenSkins}>
              <Icon name="skins" size={16} />
              {a.launcherSkin}
            </Button>
          )}
          <Button size="small" onClick={showFriends}>
            <Icon name="friends" size={16} />
            {a.launcherFriends}
          </Button>
        </div>
      </>
    );
  }

  return (
    <section
      className={[styles.hero, styles.profile, ready && styles.profileReady]
        .filter(Boolean)
        .join(' ')}
      aria-label={a.launcherTitle}
    >
      <div className={styles.stage}>
        <OwnFigure
          texture={view.needsSignIn ? null : texture}
          worn={view.needsSignIn ? null : (closet?.worn.skin ?? null)}
        />
      </div>
      <div className={styles.heroBody}>
        <div className={styles.nickLine}>
          <h3 className={styles.heroNick} dir="ltr">
            {view.nick}
          </h3>
          <RowMenu label={a.launcherActions} entries={entries} />
        </div>
        <p className={styles.tags}>
          <span className={styles.accountKind}>
            <Logo className={styles.accountMark} />
            <span>{a.launcherTitle}</span>
          </span>
          {badge}
        </p>
        {body}
        {status}
        {safety && (
          <AccountSafetyDialog
            nick={view.nick}
            onClose={() => {
              setSafety(false);
            }}
          />
        )}
        {leaving && view.nick !== null && (
          <SignOutDialog
            nick={view.nick}
            pending={signingOut}
            onSignOut={(forget) => {
              setLeaving(false);
              onSignOut(forget);
            }}
            onClose={() => {
              setLeaving(false);
            }}
          />
        )}
      </div>
      {ready && <OnlineFriends friends={friends.friends} />}
    </section>
  );
}

/** The new nick, typed in the card: it opens with the current one, focused. */
function NickForm({
  nick: current,
  onDone,
  onCancel,
}: {
  nick: string;
  onDone: () => void;
  onCancel: () => void;
}) {
  const setNick = useCommand((_: string, nick: string) => ipc.launcherAccountSetNick(nick));
  const [nick, setNickText] = useState(current);
  const [problem, setProblem] = useState<LauncherAccountProblem | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const id = useId();
  const hintId = useId();
  const problemId = useId();
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);
  return (
    <form
      className={forms.form}
      aria-label={a.launcherChangeNick}
      onSubmit={(event) => {
        event.preventDefault();
        if (setNick.pending) return;
        void setNick.run(nick.trim()).then((result) => {
          if (result === undefined) return;
          setProblem(result);
          if (result === null) onDone();
        });
      }}
      onKeyDown={(event) => {
        if (event.key === 'Escape' && !setNick.pending) {
          event.preventDefault();
          onCancel();
        }
      }}
    >
      <label className={styles.label} htmlFor={id}>
        {a.launcherNick}
      </label>
      <input
        ref={input}
        id={id}
        className={[forms.input, styles.nameInput].join(' ')}
        dir="ltr"
        maxLength={16}
        spellCheck={false}
        autoComplete="off"
        aria-describedby={[problem !== null ? problemId : '', hintId].join(' ').trim()}
        aria-invalid={problem !== null || undefined}
        readOnly={setNick.pending}
        value={nick}
        onChange={(event) => {
          setNickText(event.target.value);
          setProblem(null);
        }}
      />
      {problem !== null && (
        <ErrorLine id={problemId} className={styles.error}>
          {a.launcherProblems[problem]}
        </ErrorLine>
      )}
      <p id={hintId} className={styles.hint}>
        {a.nameHint}
      </p>
      <div className={styles.actions}>
        <Button
          type="submit"
          variant="primary"
          size="small"
          aria-disabled={setNick.pending || nick.trim() === '' || undefined}
        >
          {a.launcherSaveNick}
        </Button>
        <Button size="small" onClick={onCancel}>
          {a.launcherCancel}
        </Button>
      </div>
      {setNick.error !== null && <Notice tone="danger">{setNick.error}</Notice>}
    </form>
  );
}
