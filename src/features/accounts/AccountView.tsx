import { onPhone } from '../instances/onPhone';
import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { MoreMenu, type MenuItem } from '../../app/MoreMenu';
import buttons from '../../components/Button.module.css';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Screen } from '../../components/Screen';
import forms from '../../components/forms.module.css';
import { Button } from '../../components/Button';
import type { AppSnapshot, ErrorCode, SettingsPatch } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { scrollPageTo } from '../../lib/pageScroll';
import { localizeError, strings } from '../../lib/strings';
import { focusLost } from '../../lib/focus';
import { useCommand } from '../../lib/useCommand';
import { useOwnSkin } from '../skins/useOwnSkin';
import styles from './Accounts.module.css';
import { FirstOpen } from './FirstOpen';
import { PhoneSignIn } from './PhoneSignIn';
import { usePhoneOffered } from './useLauncherPhone';
import { InstallPlayers } from './InstallPlayers';
import { LauncherAccountCard } from './LauncherAccountCard';
import { useLauncherWindow } from './useLauncherWindow';
import { PlayModeHint, PlayModeSwitch } from './PlayModeSwitch';
import { Links, PlayersTable } from './PlayersTable';
import { SavedProblem, SetupProblem, WaysNotice } from './SignInWays';
import { deadEnd, useWays } from './useWays';
import { askForPlayer } from '../../lib/launchCheck';
import { useMicrosoftHeads } from './useMicrosoftHeads';
import { ErrorHelp } from '../diagnostics/ErrorHelp';
import { SignOutDialog } from './AccountSafety';
import { AchievementsScreen } from '../achievements/AchievementsScreen';
import { AchievementsStrip } from '../achievements/AchievementsStrip';
import {
  checkAchievements,
  closeAchievements,
  useAchievements,
} from '../achievements/achievements';

const t = strings.accountView;
const a = strings.accounts;

/** Demo or offline for the launcher account and names without an account: one switch
 * for both, with what it means, or why offline is closed. */
function ModeCard({
  snapshot,
  canSignIn,
  onSignIn,
}: {
  snapshot: AppSnapshot;
  canSignIn: boolean;
  onSignIn: () => void;
}) {
  const { settings, account } = snapshot;
  const setMode = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const [explaining, setExplaining] = useState(false);
  const explainId = useId();
  const allowed = account.fullGameAllowed;
  const offline = (settings.launcherAccountOffline || settings.notokenOffline) && allowed;
  return (
    <Panel
      title={a.modeTitle}
      level={3}
      aside={
        <button
          type="button"
          className={styles.what}
          aria-label={a.modeWhat}
          title={a.modeWhat}
          aria-expanded={explaining}
          aria-controls={explainId}
          onClick={() => {
            setExplaining((open) => !open);
          }}
        >
          ?
        </button>
      }
    >
      {explaining && (
        <p id={explainId} className={styles.explain}>
          {a.modeExplain}
        </p>
      )}
      <PlayModeSwitch
        label={a.modeTitle}
        offline={offline}
        allowed={allowed}
        disabled={!settings.writable}
        pending={setMode.pending}
        onChange={(next) =>
          void setMode.run({ launcherAccountOffline: next, notokenOffline: next })
        }
      />
      <PlayModeHint offline={offline} allowed={allowed} />
      {!allowed && canSignIn && (
        <button type="button" className={styles.link} onClick={onSignIn}>
          {a.modeAddMicrosoft}
        </button>
      )}
      {setMode.error !== null && <Notice tone="danger">{setMode.error}</Notice>}
    </Panel>
  );
}

/**
 * The Accounts screen in concept A (Accounts variant 1): the launcher account
 * first and across the screen, then everyone who can play in one table, added from one
 * "Add player" menu, and who plays which installation; play without Microsoft and help
 * in a column beside them. With no one yet, the ways to run the game and what each gives.
 */
/** Sign-in failures a phone gets past: the browser or its callback on this computer. */
const phoneHelps = new Set<ErrorCode>([
  'AUTH_TIMEOUT',
  'AUTH_STATE_MISMATCH',
  'INTERNAL',
  'PERMISSION_DENIED',
  'STORAGE_ERROR',
  'NETWORK_ERROR',
]);

/** Sign-in failures that another try can get past. */
const againHelps = new Set<ErrorCode>([
  ...phoneHelps,
  'AUTH_FORBIDDEN',
  'AUTH_PROTOCOL_ERROR',
  'SERVICE_UNAVAILABLE',
]);

/** How long a browser sign-in waits before the notice offers the phone more plainly. */
const STUCK_AFTER_MS = 60_000;

/** True once the sign-in `operationId` has waited a minute. */
function useStuck(operationId: string | null): boolean {
  const [stuckFor, setStuckFor] = useState<string | null>(null);
  useEffect(() => {
    if (operationId === null) return undefined;
    const timer = window.setTimeout(() => {
      setStuckFor(operationId);
    }, STUCK_AFTER_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [operationId]);
  return operationId !== null && stuckFor === operationId;
}

export function AccountView({
  snapshot,
  onOpenSkins,
  onOpenWorlds,
}: {
  snapshot: AppSnapshot;
  onOpenSkins?: () => void;
  onOpenWorlds?: () => void;
}) {
  const { account } = snapshot;
  const achievements = useAchievements();
  // Opened: what may be earned now (friends, the account) is looked at; left: the screen
  // of achievements closes with it.
  useEffect(() => {
    void checkAchievements();
    return closeAchievements;
  }, []);
  const configured = snapshot.microsoftClientId === 'configured_unverified';
  const signIn = useCommand((requestId: string) => ipc.beginLogin(requestId));
  const cancel = useCommand((requestId: string, operationId: string) =>
    ipc.cancelLogin(operationId, requestId),
  );
  const retry = useCommand((requestId: string, id: string) => ipc.signOut(id, requestId));
  const launcherOut = useCommand((_requestId: string, forget: boolean) =>
    ipc.launcherAccountSignOut(forget),
  );
  const launcherWindow = useLauncherWindow();
  const heads = useMicrosoftHeads(account.accounts);
  const own = account.launcherAccount;
  const ownIn = own.id !== null && own.nick !== null;
  const texture = useOwnSkin(ownIn && !own.needsSignIn ? own.nick : null);
  const [naming, setNaming] = useState(false);
  const [editingNick, setEditingNick] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const signingIn = account.loginOperationId !== null;
  const stuck = useStuck(account.loginOperationId);
  // The wait and its way out are on top; the button pressed may be far down.
  useEffect(() => {
    if (signingIn) scrollPageTo(0);
  }, [signingIn]);
  const canSignIn = configured && !signingIn && !signIn.pending;
  const startSignIn = () => {
    if (canSignIn) void signIn.run();
  };
  // Sign-in from a phone: on a computer only; a phone signs in in its browser.
  const phoneOffered = usePhoneOffered() && configured;
  const [phoneOpen, setPhoneOpen] = useState(false);
  const openPhone = phoneOffered
    ? () => {
        setPhoneOpen(true);
      }
    : undefined;
  // `signingIn` alone does not leave the first screen: the code window would be mounted
  // anew there and ask for another code in place of saying why the sign-in ended.
  const first =
    account.accounts.length === 0 &&
    account.notokenProfiles.length === 0 &&
    !ownIn &&
    (!signingIn || phoneOpen) &&
    account.pendingSignOuts.length === 0 &&
    account.nickSetup === null &&
    !naming;
  const phoneWindow = phoneOpen && (
    <PhoneSignIn
      account={account}
      onClose={() => {
        setPhoneOpen(false);
      }}
    />
  );
  // The first player is added (or the last one goes): what had the focus went with the
  // screen it was on, so the title takes it.
  const heading = useRef<HTMLHeadingElement>(null);
  const wasFirst = useRef(first);
  useLayoutEffect(() => {
    if (wasFirst.current === first) return;
    wasFirst.current = first;
    if (focusLost()) heading.current?.focus();
  });

  // What gets past a failed sign-in stands at the notice's end; the page about it and the
  // report are quiet words under the text.
  const ways = account.loginError !== null && (
    <>
      {canSignIn && againHelps.has(account.loginError.code) && (
        <Button variant="primary" size="small" onClick={startSignIn}>
          {t.signInAgain}
        </Button>
      )}
      {openPhone !== undefined && phoneHelps.has(account.loginError.code) && (
        <Button size="small" onClick={openPhone}>
          <Icon name="phone" size={16} />
          {strings.phoneSignIn.tryPhone}
        </Button>
      )}
    </>
  );
  const byNick = () => {
    setPhoneOpen(false);
    if (first) askForPlayer();
    else setNaming(true);
  };
  const dead = useWays(deadEnd(account.loginError), startSignIn, byNick);
  const wrong =
    account.accounts.find(
      (one) =>
        !['verified_access', 'refreshing', 'signing_in'].includes(one.state) &&
        account.defaultProfile?.kind === 'microsoft' &&
        account.defaultProfile.id === one.profileId,
    ) ?? null;
  const about = account.loginError !== null && (
    <ErrorHelp
      code={account.loginError.code}
      diagnosticId={account.loginError.diagnosticId}
      category="accounts"
      quiet
    />
  );

  const notices = (
    <>
      {account.pendingSignOuts.map((pending) => (
        <Notice key={pending.profileId} tone="danger">
          <p>{a.pendingSignOut({ name: pending.profileName })}</p>
          <div className={forms.actions}>
            <Button
              size="small"
              aria-disabled={retry.pending || undefined}
              onClick={() => {
                if (!retry.pending) void retry.run(pending.profileId);
              }}
            >
              {a.retryRemove}
            </Button>
          </div>
        </Notice>
      ))}
      {!configured && <Notice tone="info">{t.notConfigured}</Notice>}
      {account.sessionOnly && <Notice tone="info">{t.sessionOnly}</Notice>}
      {/* Where the failed sign-in's words stood: at the foot of the players' list the wait was
          past the screen's edge, and "Sign in again" looked as if it did nothing. */}
      {signingIn && !phoneOpen && (
        <Notice
          tone="info"
          actions={
            <>
              {openPhone !== undefined && (
                <Button size="small" onClick={openPhone}>
                  <Icon name="phone" size={16} />
                  {strings.phoneSignIn.pendingPhone}
                </Button>
              )}
              <Button
                size="small"
                aria-disabled={cancel.pending || undefined}
                onClick={() => {
                  if (account.loginOperationId !== null && !cancel.pending)
                    void cancel.run(account.loginOperationId);
                }}
              >
                {t.cancel}
              </Button>
            </>
          }
        >
          <p>
            <strong>{a.signingInTitle}</strong>
          </p>
          <p>{stuck && openPhone !== undefined ? strings.phoneSignIn.browserStuck : t.waiting}</p>
        </Notice>
      )}
      {!signingIn && !phoneOpen && wrong !== null && account.loginError === null && (
        <SavedProblem
          account={wrong}
          onSignIn={configured ? startSignIn : undefined}
          onPhone={openPhone}
        />
      )}
      {!signingIn && account.nickSetup !== null && <SetupProblem setup={account.nickSetup} />}
      {!signingIn && !phoneOpen && account.nickSetup === null && dead !== null && (
        <WaysNotice {...dead} />
      )}
      {account.loginError !== null && dead === null && !signingIn && account.nickSetup === null && (
        <Notice
          tone={account.loginState === 'signed_out' ? 'info' : 'warning'}
          actions={
            onPhone() ? (
              <>
                {ways}
                {about}
              </>
            ) : (
              ways
            )
          }
        >
          <p>{localizeError(account.loginError)}</p>
          {!onPhone() && about}
        </Notice>
      )}
      {(signIn.error ?? cancel.error ?? retry.error ?? launcherWindow.error) !== null && (
        <Notice tone="danger">
          {signIn.error ?? cancel.error ?? retry.error ?? launcherWindow.error}
        </Notice>
      )}
    </>
  );

  if (achievements.page) return <AchievementsScreen />;
  if (first) {
    return (
      <Screen title={strings.nav.account} headingRef={heading}>
        <FirstOpen
          snapshot={snapshot}
          configured={configured}
          canSignIn={canSignIn}
          onSignIn={startSignIn}
          onPhone={openPhone}
          notices={notices}
        />
        {phoneWindow}
      </Screen>
    );
  }

  const addEntries: MenuItem[] = [];
  if (canSignIn) {
    addEntries.push({
      kind: 'item',
      key: 'microsoft',
      label: a.addMicrosoft,
      hint: a.addMicrosoftHint,
      onSelect: startSignIn,
    });
    if (openPhone !== undefined) {
      addEntries.push({
        kind: 'item',
        key: 'microsoft-phone',
        label: strings.phoneSignIn.addPhone,
        hint: strings.phoneSignIn.addPhoneHint,
        onSelect: openPhone,
      });
    }
  }
  if (!ownIn && !own.signingIn) {
    addEntries.push({
      kind: 'item',
      key: 'launcher',
      label: a.addLauncher,
      hint: a.addLauncherHint,
      onSelect: () => void launcherWindow.run('login'),
    });
  }
  addEntries.push({
    kind: 'item',
    key: 'name',
    label: a.addName,
    hint: a.addNameHint,
    onSelect: () => {
      setNaming(true);
    },
  });

  return (
    <Screen
      title={strings.nav.account}
      headingRef={heading}
      actions={
        <MoreMenu
          label={a.addPlayer}
          current={false}
          entries={addEntries}
          {...(onPhone()
            ? { icon: <Icon name="plus" size={20} />, iconOnly: true, caret: false }
            : {})}
          buttonClassName={[buttons.button, buttons.primary, styles.addIcon].join(' ')}
        />
      }
    >
      {notices}
      {!ownIn && <AchievementsStrip />}
      <LauncherAccountCard
        view={own}
        texture={texture}
        editing={editingNick && ownIn}
        onEditing={setEditingNick}
        onSignOut={(forget) => {
          if (!launcherOut.pending) void launcherOut.run(forget);
        }}
        signingOut={launcherOut.pending}
        signOutError={launcherOut.error}
        onOpenSkins={onOpenSkins}
        onOpenWorlds={onOpenWorlds}
      />
      <div className={styles.layout}>
        <div className={styles.main}>
          <PlayersTable
            snapshot={snapshot}
            heads={heads}
            launcherTexture={texture}
            configured={configured}
            naming={naming}
            onNamingEnd={() => {
              setNaming(false);
            }}
            onSignIn={startSignIn}
            onPhone={openPhone}
            signInPending={signIn.pending}
            cancelPending={cancel.pending}
            onOpenSkins={onOpenSkins}
            onEditNick={() => {
              setEditingNick(true);
            }}
            onLauncherSignOut={() => {
              if (!launcherOut.pending) setLeaving(true);
            }}
          />
          <InstallPlayers snapshot={snapshot} />
        </div>
        {phoneWindow}
        {leaving && own.nick !== null && (
          <SignOutDialog
            nick={own.nick}
            pending={launcherOut.pending}
            onSignOut={(forget) => {
              setLeaving(false);
              void launcherOut.run(forget);
            }}
            onClose={() => {
              setLeaving(false);
            }}
          />
        )}
        <div className={styles.aside}>
          <ModeCard snapshot={snapshot} canSignIn={canSignIn} onSignIn={startSignIn} />
          <Panel title={a.helpTitle} level={3}>
            <Links links={['buy_minecraft', 'minecraft_help', 'minecraft_eula']} />
          </Panel>
        </div>
      </div>
    </Screen>
  );
}
