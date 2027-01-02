import { ErrorLine } from '../../components/ErrorLine';
import { type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import a11y from '../../components/a11y.module.css';
import { Icon, type IconName } from '../../components/Icon';
import { LoadingGrid } from '../../components/Loading';
import { Logo } from '../../components/Logo';
import { MicrosoftMark } from '../../components/MicrosoftMark';
import { Notice } from '../../components/Notice';
import { SkinHead } from '../../components/SkinHead';
import { Tag } from '../../components/Tag';
import forms from '../../components/forms.module.css';
import type { AppSnapshot, SettingsPatch } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { isolate, localizeError, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { OwnFigure } from '../accounts/LauncherProfile';
import { CancelSignIn } from '../accounts/LauncherSignIn';
import { PlayModeHint, PlayModeSwitch } from '../accounts/PlayModeSwitch';
import { defaultPlayer, type Player } from '../accounts/players';
import { useLauncherWindow } from '../accounts/useLauncherWindow';
import { useMicrosoftHeads } from '../accounts/useMicrosoftHeads';
import { NICK } from '../skins/ByNick';
import { useOwnSkin } from '../skins/useOwnSkin';
import { StepCard } from './Welcome';
import styles from './Welcome.module.css';
import { ErrorHelp } from '../diagnostics/ErrorHelp';

const t = strings.welcome;
const a = strings.accounts;

function Mark({ children, plain = false }: { children: ReactNode; plain?: boolean }) {
  return (
    <span
      className={[styles.mark, plain && styles.markPlain].filter(Boolean).join(' ')}
      aria-hidden="true"
    >
      {children}
    </span>
  );
}

function Perks({ items }: { items: readonly (readonly [IconName, string])[] }) {
  return (
    <ul className={styles.perks}>
      {items.map(([icon, text]) => (
        <li key={text}>
          <Mark>
            <Icon name={icon} size={18} />
          </Mark>
          {text}
        </li>
      ))}
    </ul>
  );
}

/** The figure beside the step, as it will be seen. */
function Preview({
  children,
  nick,
  status,
}: {
  children: ReactNode;
  nick: string;
  status?: ReactNode;
}) {
  return (
    <div className={styles.preview} aria-hidden="true">
      <span className={styles.figure}>{children}</span>
      <strong className={styles.previewNick} dir="auto">
        {nick}
      </strong>
      <span className={styles.previewStatus}>{status}</span>
    </div>
  );
}

function OnlineStatus() {
  return (
    <>
      <span className={styles.onlineDot} />
      {a.hero.previewOnline}
    </>
  );
}

type View = 'choose' | 'noGame' | 'done';

/** A sign-in under way, said in the card of its way so the step keeps its place. */
function Waiting({ children }: { children: ReactNode }) {
  return (
    <span className={styles.previewStatus} role="status">
      <LoadingGrid />
      {children}
    </span>
  );
}

/**
 * Step 1, who plays: a name typed here, or Microsoft or the launcher account,
 * each with its wait and its result. Next goes on once someone is set to play.
 */
export function WelcomeWho({ snapshot, onNext }: { snapshot: AppSnapshot; onNext: () => void }) {
  const { account, settings } = snapshot;
  const configured = snapshot.microsoftClientId === 'configured_unverified';
  const player = defaultPlayer(account);
  const own = account.launcherAccount;
  const launcherWindow = useLauncherWindow();
  const signIn = useCommand((requestId: string) => ipc.beginLogin(requestId));
  const cancel = useCommand((requestId: string, operationId: string) =>
    ipc.cancelLogin(operationId, requestId),
  );
  const add = useCommand(async (requestId: string, name: string) => {
    const profile = await ipc.addNoTokenProfile(name, requestId);
    // Typed here, so it is the one who plays, even after a sign-in.
    await ipc.setDefaultProfile({ kind: 'notoken', id: profile.id });
    return profile;
  });
  const setMode = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const heads = useMicrosoftHeads(account.accounts);
  const ownTexture = useOwnSkin(player.kind === 'launcher' ? player.name : null);
  // The list of ways shown again over a player already set: "choose another".
  const [choosing, setChoosing] = useState(false);
  // A sign-in that ends while the list is shown again sets who plays: the step shows it.
  const signedIn = `${String(account.accounts.length)}:${own.id ?? ''}`;
  const [seenSignedIn, setSeenSignedIn] = useState(signedIn);
  if (seenSignedIn !== signedIn) {
    setSeenSignedIn(signedIn);
    if (account.accounts.length > 0 || own.id !== null) setChoosing(false);
  }
  // Microsoft was asked for here: its refusal shows as this step's own state.
  const [triedMicrosoft, setTriedMicrosoft] = useState(false);
  const [name, setName] = useState('');
  const [shownBad, setShownBad] = useState(false);
  const nickId = useId();
  const hintId = useId();
  const errorId = useId();
  const formId = useId();
  const titleRef = useRef<HTMLHeadingElement>(null);
  const nickRef = useRef<HTMLInputElement>(null);

  const microsoftWaiting = account.loginOperationId !== null;
  const launcherWaiting = own.signingIn || launcherWindow.pending;
  const noGame =
    triedMicrosoft && !microsoftWaiting && account.loginError?.code === 'NO_GAME_ACCESS';
  // Waiting for a sign-in keeps the step as it is: the way chosen says so in its own
  // card, so nothing moves when the window or the browser opens and closes.
  const view: View = player.kind !== 'none' && !choosing ? 'done' : noGame ? 'noGame' : 'choose';

  // A new state of the step takes the focus from what went with the old one.
  const shown = useRef(view);
  useEffect(() => {
    if (shown.current === view) return;
    shown.current = view;
    const card = titleRef.current?.closest('section');
    if (card && !card.contains(document.activeElement)) titleRef.current?.focus();
  }, [view]);

  const trimmed = name.trim();
  const fits = NICK.test(trimmed);
  const startMicrosoft = () => {
    if (!configured || microsoftWaiting || launcherWaiting || signIn.pending) return;
    setTriedMicrosoft(true);
    void signIn.run();
  };
  const openLauncher = (screen: 'login' | 'register') => {
    if (launcherWaiting || microsoftWaiting) return;
    // Another way taken: what Microsoft said before no longer applies.
    setTriedMicrosoft(false);
    void launcherWindow.run(screen);
  };
  // A refused nick: the field and its error come into view together, the focus on the
  // field, so a low screen scrolled down to Next shows what to fix.
  const showNick = () => {
    requestAnimationFrame(() => {
      const field = nickRef.current;
      if (field === null) return;
      field.focus({ preventScroll: true });
      const box = field.closest('form') ?? field;
      if (typeof box.scrollIntoView === 'function') box.scrollIntoView({ block: 'nearest' });
    });
  };
  const goOn = () => {
    if (view === 'done') {
      onNext();
      return;
    }
    if (view !== 'choose' || add.pending) return;
    if (!fits) {
      setShownBad(true);
      showNick();
      return;
    }
    void add.run(trimmed).then((made) => {
      if (made !== undefined) {
        setChoosing(false);
        onNext();
      } else showNick();
    });
  };
  const cancelButton = (
    <Button
      size="small"
      aria-disabled={cancel.pending || undefined}
      onClick={() => {
        if (account.loginOperationId !== null && !cancel.pending)
          void cancel.run(account.loginOperationId);
      }}
    >
      {strings.accountView.cancel}
    </Button>
  );
  const problems = (
    <>
      {own.problem !== null && <Notice tone="warning">{a.launcherProblems[own.problem]}</Notice>}
      {launcherWindow.error !== null && <Notice tone="danger">{launcherWindow.error}</Notice>}
      {signIn.error !== null && <Notice tone="danger">{signIn.error}</Notice>}
      {cancel.error !== null && <Notice tone="danger">{cancel.error}</Notice>}
      {triedMicrosoft &&
        !noGame &&
        !microsoftWaiting &&
        account.loginError !== null &&
        view === 'choose' && (
          <Notice tone="danger">
            <p>{localizeError(account.loginError)}</p>
            <ErrorHelp
              code={account.loginError.code}
              diagnosticId={account.loginError.diagnosticId}
              category="accounts"
            />
          </Notice>
        )}
    </>
  );

  const title = (text: string) => (
    <h2 ref={titleRef} className={styles.title} tabIndex={-1}>
      {text}
    </h2>
  );
  const next = (
    <Button
      variant="primary"
      className={[styles.push, styles.go].join(' ')}
      type={view === 'choose' ? 'submit' : 'button'}
      form={view === 'choose' ? formId : undefined}
      disabled={view === 'noGame'}
      aria-disabled={add.pending || microsoftWaiting || launcherWaiting || undefined}
      onClick={view === 'choose' ? undefined : goOn}
    >
      {t.next}
      <Icon name="next" size={18} className={styles.mirror} />
    </Button>
  );

  if (view === 'noGame') {
    return (
      <StepCard
        at={1}
        foot={next}
        preview={
          <Preview nick="…">
            <OwnFigure texture={null} worn={null} />
          </Preview>
        }
      >
        {title(t.noGameTitle)}
        <Notice tone="warning">
          {account.loginError === null ? '' : localizeError(account.loginError)}
        </Notice>
        <p className={styles.lead}>{t.noGameText}</p>
        <div className={styles.row}>
          <Button variant="primary" onClick={startMicrosoft}>
            <MicrosoftMark size={16} />
            {t.noGameOther}
          </Button>
          <Button
            onClick={() => {
              setTriedMicrosoft(false);
              setChoosing(true);
            }}
          >
            {t.noGameName}
          </Button>
        </div>
      </StepCard>
    );
  }

  if (view === 'done' && player.kind !== 'none') {
    return (
      <DonePlayer
        player={player}
        snapshot={snapshot}
        heads={heads}
        ownTexture={ownTexture}
        title={title}
        foot={next}
        modePending={setMode.pending}
        modeError={setMode.error}
        onMode={(patch) => {
          if (!setMode.pending) void setMode.run(patch);
        }}
        onAddLauncher={() => {
          openLauncher('login');
        }}
        onAddMicrosoft={configured && account.accounts.length === 0 ? startMicrosoft : null}
        waiting={microsoftWaiting ? 'microsoft' : launcherWaiting ? 'launcher' : null}
        cancelButton={cancelButton}
        onChooseAnother={() => {
          setChoosing(true);
        }}
        problems={problems}
        writable={settings.writable}
      />
    );
  }

  const shownName = fits ? trimmed : a.hero.previewNick;
  return (
    <StepCard
      at={1}
      foot={next}
      preview={
        <Preview nick={shownName}>
          <OwnFigure texture={null} worn={null} />
        </Preview>
      }
    >
      {title(t.nickTitle)}
      <form
        id={formId}
        className={styles.left}
        onSubmit={(event) => {
          event.preventDefault();
          goOn();
        }}
      >
        {/* Who sees the nick and what a nick without an account means: behind "?". */}
        <span className={styles.labelRow}>
          <label htmlFor={nickId} className={styles.label}>
            {t.nickLabel}
          </label>
          <HelpTip label={t.nickLabel}>
            {t.nickLead} {t.nickNote}
          </HelpTip>
        </span>
        <span className={styles.nickField}>
          <input
            ref={nickRef}
            id={nickId}
            className={[forms.input, styles.nickInput, fits && styles.nickInputMarked]
              .filter(Boolean)
              .join(' ')}
            dir="ltr"
            maxLength={16}
            spellCheck={false}
            autoComplete="off"
            placeholder={a.namePlaceholder}
            value={name}
            readOnly={add.pending}
            aria-invalid={(shownBad && !fits) || add.error !== null || undefined}
            aria-describedby={[(shownBad && !fits) || add.error !== null ? errorId : '', hintId]
              .join(' ')
              .trim()}
            onChange={(event) => {
              setName(event.target.value);
              setShownBad(false);
              add.reset();
            }}
          />
          {fits && (
            <span className={styles.nickFits}>
              <Tag tone="success">
                <Icon name="check" size={14} />
                <span className={styles.nickOkText}>{t.nickOk}</span>
              </Tag>
            </span>
          )}
        </span>
        {(shownBad && !fits) || add.error !== null ? (
          <ErrorLine id={errorId} className={styles.error}>
            {add.error ?? t.nickBad}
          </ErrorLine>
        ) : null}
        {/* The rule once: the error says it when the nick does not fit. */}
        <p
          id={hintId}
          className={(shownBad && !fits) || add.error !== null ? a11y.visuallyHidden : styles.hint}
        >
          {t.nickHint}
        </p>
      </form>
      <span className={styles.or}>{t.orSignIn}</span>
      <div className={styles.ways}>
        <div className={[styles.way, microsoftWaiting && styles.chosen].filter(Boolean).join(' ')}>
          <div className={styles.wayHead}>
            <Mark plain>
              <MicrosoftMark size={20} />
            </Mark>
            <span className={styles.wayText}>
              <strong>Microsoft</strong>
              <span className={styles.swap}>
                <span data-off={microsoftWaiting || undefined}>{t.microsoftText}</span>
                {microsoftWaiting && (
                  <span>
                    <Waiting>{t.msWaitShort}</Waiting>
                  </span>
                )}
              </span>
            </span>
          </div>
          <div className={[styles.row, styles.wayRow].join(' ')}>
            {microsoftWaiting ? (
              cancelButton
            ) : (
              <Button
                size="small"
                // While the other way waits it looks off, not alive and dead to a press.
                disabled={!configured || launcherWaiting}
                aria-disabled={signIn.pending || undefined}
                onClick={startMicrosoft}
              >
                {t.microsoftButton}
              </Button>
            )}
          </div>
        </div>
        <div className={[styles.way, launcherWaiting && styles.chosen].filter(Boolean).join(' ')}>
          <div className={styles.wayHead}>
            <Mark>
              <Logo />
            </Mark>
            <span className={styles.wayText}>
              <strong>{a.launcherTitle}</strong>
              <span>{t.launcherText}</span>
            </span>
          </div>
          <div className={[styles.wayRow, styles.swap].join(' ')}>
            <div
              className={styles.row}
              data-off={launcherWaiting || undefined}
              inert={launcherWaiting}
            >
              <Button
                size="small"
                disabled={microsoftWaiting}
                onClick={() => {
                  openLauncher('login');
                }}
              >
                {a.launcherSignIn}
              </Button>
              <Button
                size="small"
                variant="ghost"
                disabled={microsoftWaiting}
                onClick={() => {
                  openLauncher('register');
                }}
              >
                {a.launcherRegister}
              </Button>
            </div>
            {launcherWaiting && (
              <div className={styles.row}>
                <Waiting>{a.launcherWaiting}</Waiting>
                <CancelSignIn />
              </div>
            )}
          </div>
        </div>
      </div>
      {problems}
    </StepCard>
  );
}

/** Someone is set to play: who, how the game runs, and what can come with it. */
function DonePlayer({
  player,
  snapshot,
  heads,
  ownTexture,
  title,
  foot,
  modePending,
  modeError,
  onMode,
  onAddLauncher,
  onAddMicrosoft,
  onChooseAnother,
  waiting,
  cancelButton,
  problems,
  writable,
}: {
  player: Exclude<Player, { kind: 'none' }>;
  snapshot: AppSnapshot;
  heads: ReadonlyMap<string, string>;
  ownTexture: string | null;
  title: (text: string) => ReactNode;
  foot: ReactNode;
  modePending: boolean;
  modeError: string | null;
  onMode: (patch: SettingsPatch) => void;
  onAddLauncher: () => void;
  onAddMicrosoft: (() => void) | null;
  onChooseAnother: () => void;
  waiting: 'microsoft' | 'launcher' | null;
  cancelButton: ReactNode;
  problems: ReactNode;
  writable: boolean;
}) {
  const { account, settings } = snapshot;
  const allowed = account.fullGameAllowed;
  const another = (
    <span>
      <Button size="small" variant="ghost" onClick={onChooseAnother}>
        {t.chooseAnother}
      </Button>
    </span>
  );
  const mode = (offline: boolean, key: 'launcherAccountOffline' | 'notokenOffline') => (
    <>
      <div className={[styles.row, styles.spread].join(' ')}>
        <span className={styles.label} aria-hidden="true">
          {t.playMode}
        </span>
        <PlayModeSwitch
          label={a.modeTitle}
          offline={offline}
          allowed={allowed}
          disabled={!writable}
          pending={modePending}
          fill={false}
          onChange={(next) => {
            onMode({ [key]: next });
          }}
        />
      </div>
      <PlayModeHint offline={offline} allowed={allowed} />
      {modeError !== null && <Notice tone="danger">{modeError}</Notice>}
    </>
  );
  const addMicrosoft = onAddMicrosoft !== null && (
    <div className={[styles.way, waiting === 'microsoft' ? styles.chosen : styles.quiet].join(' ')}>
      <div className={styles.wayHead}>
        <Mark>
          <MicrosoftMark size={20} />
        </Mark>
        <span className={styles.wayText}>
          <strong>{t.addMicrosoftTitle}</strong>
          {waiting === 'microsoft' ? (
            <Waiting>{t.msWaitShort}</Waiting>
          ) : (
            <span>{t.addMicrosoftText}</span>
          )}
        </span>
        {waiting === 'microsoft' ? (
          cancelButton
        ) : (
          <Button size="small" disabled={waiting !== null} onClick={onAddMicrosoft}>
            {t.microsoftButton}
          </Button>
        )}
      </div>
    </div>
  );

  if (player.kind === 'microsoft') {
    const ms = player.account;
    const head = heads.get(ms.profileId) ?? null;
    return (
      <StepCard
        at={1}
        foot={foot}
        preview={
          <Preview
            nick={ms.profileName}
            status={
              <>
                <MicrosoftMark size={12} />
                {t.fullGame}
              </>
            }
          >
            <SkinHead texture={null} head={head} size={96} className={styles.bigHead} />
          </Preview>
        }
      >
        {title(t.doneTitle({ name: isolate(ms.profileName) }))}
        <p className={styles.lead}>{t.msDoneLead}</p>
        <div className={[styles.way, styles.chosen].join(' ')}>
          <div className={styles.player}>
            <SkinHead texture={null} head={head} size={48} />
            <span className={styles.wayText}>
              <bdi className={styles.playerName}>{ms.profileName}</bdi>
              <span className={styles.kind}>
                <MicrosoftMark size={14} />
                {t.msKind}
              </span>
            </span>
            {ms.state === 'verified_access' && (
              <Tag tone="success">
                <span>{t.owned}</span>
              </Tag>
            )}
          </div>
          <Perks
            items={[
              ['play', t.fullGame],
              ['server', t.perkServers],
            ]}
          />
        </div>
        {account.launcherAccount.id === null && (
          <div
            className={[styles.way, waiting === 'launcher' ? styles.chosen : styles.quiet].join(
              ' ',
            )}
          >
            <div className={styles.wayHead}>
              <Mark>
                <Logo />
              </Mark>
              <span className={styles.wayText}>
                <strong>{t.addLauncherTitle}</strong>
                {waiting === 'launcher' ? (
                  <Waiting>{a.launcherWaiting}</Waiting>
                ) : (
                  <span>{t.addLauncherText}</span>
                )}
              </span>
              {waiting === 'launcher' ? (
                <CancelSignIn />
              ) : (
                <Button size="small" disabled={waiting !== null} onClick={onAddLauncher}>
                  {t.add}
                </Button>
              )}
            </div>
          </div>
        )}
        {problems}
        {another}
      </StepCard>
    );
  }

  if (player.kind === 'launcher') {
    return (
      <StepCard
        at={1}
        foot={foot}
        preview={
          <Preview nick={player.name} status={<OnlineStatus />}>
            <SkinHead texture={ownTexture} size={96} className={styles.bigHead} />
          </Preview>
        }
      >
        {title(t.doneTitle({ name: isolate(player.name) }))}
        <p className={styles.lead}>{t.laDoneLead}</p>
        <div className={[styles.way, styles.chosen].join(' ')}>
          <div className={styles.player}>
            <SkinHead texture={ownTexture} size={48} />
            <span className={styles.wayText}>
              <bdi className={styles.playerName}>{player.name}</bdi>
              <span>{a.launcherTitle}</span>
            </span>
          </div>
          {mode(settings.launcherAccountOffline, 'launcherAccountOffline')}
        </div>
        {addMicrosoft}
        {problems}
        {another}
      </StepCard>
    );
  }

  return (
    <StepCard
      at={1}
      foot={foot}
      preview={
        <Preview nick={player.name}>
          <OwnFigure texture={null} worn={null} />
        </Preview>
      }
    >
      {title(t.nameDoneTitle({ name: isolate(player.name) }))}
      <p className={styles.lead}>{t.nameDoneLead}</p>
      <div className={[styles.way, styles.chosen].join(' ')}>
        <div className={styles.player}>
          <SkinHead texture={null} size={48} />
          <span className={styles.wayText}>
            <bdi className={styles.playerName}>{player.name}</bdi>
            <span>{t.nameKind}</span>
          </span>
        </div>
        {mode(settings.notokenOffline, 'notokenOffline')}
      </div>
      {addMicrosoft}
      {problems}
      {another}
    </StepCard>
  );
}
