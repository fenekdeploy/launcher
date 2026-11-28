import { onPhone } from '../instances/onPhone';
import { type ReactNode, useId, useState } from 'react';
import { Logo } from '../../components/Logo';
import { Segmented } from '../../components/Segmented';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import a11y from '../../components/a11y.module.css';
import forms from '../../components/forms.module.css';
import type { AppSnapshot, SettingsPatch, Theme } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { LANGUAGES, languageMark, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { hasPlayer } from '../accounts/players';
import { WelcomeWho } from './WelcomeWho';
import { WelcomeWhat } from './WelcomeWhat';
import styles from './Welcome.module.css';

/** Where the launcher goes once the welcome is gone through. */
export type WelcomeNext =
  | { kind: 'feed' }
  | { kind: 'pack'; projectId?: string }
  | { kind: 'bringIn' }
  | { kind: 'create' };

const themes: Theme[] = ['system', 'light', 'dark'];

const open = (link: 'terms' | 'privacy') => {
  void ipc.openExternal(link).catch(() => undefined);
};

/** The two steps on top of the card: a bar per step, filled up to the current one. */
function Steps({ at }: { at: 1 | 2 }) {
  const t = strings.welcome;
  const step = (n: 1 | 2, label: string) => (
    <li
      className={[styles.step, n <= at && styles.stepReached, n === at && styles.stepNow]
        .filter(Boolean)
        .join(' ')}
      aria-current={n === at ? 'step' : undefined}
    >
      {label}
    </li>
  );
  return (
    <div className={styles.stepsRow}>
      <ol className={styles.steps} aria-label={t.steps}>
        {step(1, t.stepWho)}
        {step(2, t.stepWhat)}
      </ol>
      {!onPhone() && <span className={styles.count}>{t.stepOf({ at, count: 2 })}</span>}
    </div>
  );
}

/** The card of a step: what it asks, the figure beside it, and the way on under it. */
export function StepCard({
  at,
  children,
  preview,
  foot,
}: {
  at: 1 | 2;
  children: ReactNode;
  preview?: ReactNode;
  foot: ReactNode;
}) {
  return (
    <section className={styles.card} aria-label={strings.welcome.label}>
      <Steps at={at} />
      <div
        className={[styles.body, preview === undefined && styles.bodyWide]
          .filter(Boolean)
          .join(' ')}
      >
        <div className={styles.left}>{children}</div>
        {preview}
      </div>
      <footer className={styles.foot}>{foot}</footer>
    </section>
  );
}

/**
 * The welcome at the first start: the whole window, without the rail. Step 1
 * sets who plays (a name, Microsoft or the launcher account); step 2 what to play (the
 * latest release, a modpack, or what another launcher has). Language and theme are at
 * the top from the start.
 */
export function Welcome({
  snapshot,
  onDone,
}: {
  snapshot: AppSnapshot;
  /** The welcome is marked gone through: the launcher opens where it leads. */
  onDone: (next: WelcomeNext) => void;
}) {
  const t = strings.welcome;
  const { settings } = snapshot;
  const [at, setAt] = useState<1 | 2>(() => (hasPlayer(snapshot.account, null) ? 2 : 1));
  const languageId = useId();
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const save = (patch: SettingsPatch) => {
    if (!update.pending) void update.run(patch);
  };
  const finish = useCommand(async (requestId: string, next: WelcomeNext) => {
    await ipc.setAppSettings({ onboarding: { welcomeDone: true, checklist: true } }, requestId);
    return next;
  });
  const done = (next: WelcomeNext) => {
    if (finish.pending) return;
    void finish.run(next).then((went) => {
      if (went !== undefined) onDone(went);
    });
  };

  return (
    <div className={styles.window}>
      <header className={styles.top}>
        <h1 className={styles.brand}>
          <Logo />
          <span className={styles.brandText}>
            <span>{strings.brand.name}</span>
            <span className={styles.brandSuffix}>{strings.brand.suffix}</span>
          </span>
        </h1>
        <div className={styles.tools}>
          {onPhone() ? (
            <>
              <span className={styles.iconPick} title={t.language}>
                <span className={styles.langCode} aria-hidden="true">
                  {languageMark(settings.language)}
                </span>
                <select
                  aria-label={t.language}
                  value={settings.language}
                  onChange={(event) => {
                    save({ language: event.target.value });
                  }}
                >
                  {LANGUAGES.map((item) => (
                    <option key={item.tag} value={item.tag} lang={item.tag} dir={item.dir}>
                      {item.name}
                    </option>
                  ))}
                </select>
              </span>
              <span className={styles.iconPick} title={t.theme}>
                <Icon name="sunHalf" size={20} />
                <select
                  aria-label={t.theme}
                  value={settings.theme}
                  onChange={(event) => {
                    const theme = themes.find((item) => item === event.target.value);
                    if (theme !== undefined) save({ theme });
                  }}
                >
                  {themes.map((theme) => (
                    <option key={theme} value={theme}>
                      {strings.settings.themes[theme]}
                    </option>
                  ))}
                </select>
              </span>
            </>
          ) : (
            <>
              <label htmlFor={languageId} className={a11y.visuallyHidden}>
                {t.language}
              </label>
              <select
                id={languageId}
                className={forms.select}
                value={settings.language}
                aria-busy={update.pending || undefined}
                onChange={(event) => {
                  save({ language: event.target.value });
                }}
              >
                {!LANGUAGES.some((l) => l.tag === settings.language) && (
                  <option value={settings.language}>{settings.language}</option>
                )}
                {LANGUAGES.map((item) => (
                  <option key={item.tag} value={item.tag} lang={item.tag} dir={item.dir}>
                    {item.name}
                  </option>
                ))}
              </select>
              <Segmented
                label={t.theme}
                compact
                options={themes.map((theme) => ({
                  value: theme,
                  label: strings.settings.themes[theme],
                }))}
                value={settings.theme}
                pending={update.pending}
                onChange={(theme) => {
                  save({ theme });
                }}
              />
            </>
          )}
        </div>
      </header>
      <main className={styles.main}>
        {at === 1 ? (
          <WelcomeWho
            snapshot={snapshot}
            onNext={() => {
              setAt(2);
            }}
          />
        ) : (
          <WelcomeWhat
            snapshot={snapshot}
            finishing={finish.pending}
            finishError={finish.error}
            onBack={() => {
              setAt(1);
            }}
            onDone={done}
          />
        )}
        {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
      </main>
      <footer className={styles.legal}>
        {/* The Windows setup shows the same before it installs; the DMG and the
            Linux packages have no such screen, so the first start says it. */}
        <p className={styles.terms}>
          {t.legal}{' '}
          <button
            type="button"
            className={styles.termsLink}
            onClick={() => {
              open('terms');
            }}
          >
            {t.terms}
          </button>
          {' · '}
          <button
            type="button"
            className={styles.termsLink}
            onClick={() => {
              open('privacy');
            }}
          >
            {t.privacy}
          </button>
        </p>
        <p className={styles.notice}>{strings.independentNotice}</p>
      </footer>
    </div>
  );
}
