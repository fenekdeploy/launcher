import { ErrorLine } from '../../components/ErrorLine';
import { type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import a11y from '../../components/a11y.module.css';
import forms from '../../components/forms.module.css';
import type { AppSnapshot, SettingsPatch } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onPlayerWanted, takePlayerWanted } from '../../lib/launchCheck';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './Accounts.module.css';
import { LauncherPitch } from './LauncherPitch';
import { useLauncherPhone } from './useLauncherPhone';
import { useLauncherWindow } from './useLauncherWindow';
import { PlayModeHint, PlayModeSwitch } from './PlayModeSwitch';

const a = strings.accounts;
const w = a.ways;

type Mark = { yes: boolean; note?: string };

/** What each way gives, row by row: Microsoft, the launcher account, a name; read when
 * drawn, in the language chosen then. */
const compare = (): readonly { row: string; marks: readonly [Mark, Mark, Mark] }[] => [
  {
    row: w.rowGame,
    marks: [
      { yes: true },
      { yes: false, note: w.demoOrOffline },
      { yes: false, note: w.demoOrOffline },
    ],
  },
  { row: w.rowServers, marks: [{ yes: true }, { yes: true }, { yes: false }] },
  {
    row: w.rowWorlds,
    marks: [{ yes: false, note: w.withLauncher }, { yes: true }, { yes: false }],
  },
  {
    row: w.rowSkin,
    marks: [{ yes: true, note: w.skinPlain }, { yes: true, note: w.skinHd }, { yes: false }],
  },
  { row: w.rowFriends, marks: [{ yes: false }, { yes: true }, { yes: false }] },
];

function MarkCell({ mark }: { mark: Mark }) {
  return (
    <span className={mark.yes ? styles.yes : styles.no}>
      <Icon name={mark.yes ? 'check' : 'x'} size={16} />
      {mark.note !== undefined ? (
        <span>{mark.note}</span>
      ) : (
        <span className={a11y.visuallyHidden}>{mark.yes ? w.yes : w.no}</span>
      )}
    </span>
  );
}

/**
 * The Accounts screen before anyone is added (Accounts variant 1): the launcher
 * account first, then how to run the game (Microsoft, or a name typed right in its card
 * with demo or offline under it) beside what each way gives, the two of one height.
 */
export function FirstOpen({
  snapshot,
  configured,
  canSignIn,
  onSignIn,
  onPhone,
  notices,
}: {
  snapshot: AppSnapshot;
  configured: boolean;
  canSignIn: boolean;
  onSignIn: () => void;
  /** Sign-in from a phone; absent where it is not offered. */
  onPhone?: (() => void) | undefined;
  notices: ReactNode;
}) {
  const { settings, account } = snapshot;
  const own = account.launcherAccount;
  const launcherWindow = useLauncherWindow();
  const launcherPhone = useLauncherPhone(own);
  const setMode = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const add = useCommand((requestId: string, profileName: string) =>
    ipc.addNoTokenProfile(profileName, requestId),
  );
  const [name, setName] = useState('');
  const inputId = useId();
  const hintId = useId();
  const errorId = useId();
  const runId = useId();
  const compareId = useId();
  const allowed = account.fullGameAllowed;
  const offline = (settings.launcherAccountOffline || settings.notokenOffline) && allowed;
  const windowBusy = own.signingIn || launcherWindow.pending;
  // Play pressed with nobody to play as: the name field, in sight with its caret, says
  // where a player is added, on arrival here or when Play is pressed on this screen.
  const nameInput = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const show = () => {
      if (!takePlayerWanted()) return;
      const input = nameInput.current;
      if (input === null) return;
      if (typeof input.scrollIntoView === 'function') input.scrollIntoView({ block: 'center' });
      input.focus({ preventScroll: true });
    };
    show();
    return onPlayerWanted(show);
  }, []);

  return (
    <>
      <p className={styles.intro}>{a.firstIntro}</p>
      {notices}
      <LauncherPitch
        busy={windowBusy}
        waiting={own.signingIn}
        onRegister={() => void launcherWindow.run('register')}
        onLogin={() => void launcherWindow.run('login')}
        onPhone={launcherPhone.open}
      >
        {own.problem !== null && <Notice tone="warning">{a.launcherProblems[own.problem]}</Notice>}
        {launcherWindow.error !== null && <Notice tone="danger">{launcherWindow.error}</Notice>}
        {launcherPhone.window}
      </LauncherPitch>
      <div className={styles.ways}>
        <section className={styles.block} aria-labelledby={runId}>
          <h3 id={runId} className={styles.blockTitle}>
            {w.runTitle}
          </h3>
          <div className={styles.way}>
            <div className={styles.wayHead}>
              <span className={styles.perkIcon} aria-hidden="true">
                <Icon name="key" size={20} />
              </span>
              <div className={styles.wayText}>
                <h4>{a.addMicrosoft}</h4>
                <span>{w.microsoftText}</span>
              </div>
              {configured && (
                <Button variant="primary" size="small" disabled={!canSignIn} onClick={onSignIn}>
                  {a.firstMicrosoftButton}
                </Button>
              )}
              {configured && onPhone !== undefined && (
                <Button size="small" disabled={!canSignIn} onClick={onPhone}>
                  <Icon name="phone" size={16} />
                  {strings.phoneSignIn.pendingPhone}
                </Button>
              )}
            </div>
          </div>
          <div className={[styles.way, styles.wayGrow].join(' ')}>
            <div className={styles.wayHead}>
              <span className={styles.perkIcon} aria-hidden="true">
                <Icon name="letters" size={20} />
              </span>
              <div className={styles.wayText}>
                <h4>{a.addName}</h4>
                <span>{w.nameText}</span>
              </div>
            </div>
            <form
              className={styles.nameFields}
              aria-label={a.addName}
              onSubmit={(event) => {
                event.preventDefault();
                if (add.pending) return;
                void add.run(name.trim());
              }}
            >
              <label htmlFor={inputId} className={styles.label}>
                {a.nameLabel}
              </label>
              <input
                ref={nameInput}
                id={inputId}
                className={[forms.input, styles.nameInput].join(' ')}
                dir="ltr"
                maxLength={16}
                spellCheck={false}
                autoComplete="off"
                placeholder={a.namePlaceholder}
                aria-invalid={add.error !== null || undefined}
                aria-describedby={[add.error !== null ? errorId : '', hintId].join(' ').trim()}
                readOnly={add.pending}
                value={name}
                onChange={(event) => {
                  setName(event.target.value);
                  add.reset();
                }}
              />
              <Button type="submit" aria-disabled={add.pending || name.trim() === '' || undefined}>
                {a.addProfile}
              </Button>
            </form>
            {add.error !== null && (
              <ErrorLine id={errorId} className={styles.error}>
                {add.error}
              </ErrorLine>
            )}
            <p id={hintId} className={styles.hint}>
              {a.nameHint}
            </p>
            <div className={styles.mode}>
              <span className={styles.label} aria-hidden="true">
                {w.modeLabel}
              </span>
              <PlayModeSwitch
                label={a.modeTitle}
                offline={offline}
                allowed={allowed}
                disabled={!settings.writable}
                pending={setMode.pending}
                fill={false}
                onChange={(next) =>
                  void setMode.run({ launcherAccountOffline: next, notokenOffline: next })
                }
              />
              <PlayModeHint offline={offline} allowed={allowed} />
            </div>
            {setMode.error !== null && <Notice tone="danger">{setMode.error}</Notice>}
          </div>
        </section>
        <section className={styles.block} aria-labelledby={compareId}>
          <h3 id={compareId} className={styles.blockTitle}>
            {w.compareTitle}
          </h3>
          <div className={styles.compare}>
            <table className={styles.compareTable}>
              <thead>
                <tr>
                  <td />
                  <th scope="col">Microsoft</th>
                  <th scope="col" className={styles.ourColumn}>
                    {a.launcherTitle}
                  </th>
                  <th scope="col">{w.colName}</th>
                </tr>
              </thead>
              <tbody>
                {compare().map(({ row, marks }) => (
                  <tr key={row}>
                    <th scope="row">{row}</th>
                    {marks.map((mark, index) => (
                      <td key={index} className={index === 1 ? styles.ourColumn : undefined}>
                        <MarkCell mark={mark} />
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
            <p className={styles.note}>
              <Icon name="link" size={16} />
              {w.compareNote}
            </p>
          </div>
        </section>
      </div>
      <p className={styles.note}>
        <Icon name="users" size={16} />
        {a.firstNote}
      </p>
    </>
  );
}
