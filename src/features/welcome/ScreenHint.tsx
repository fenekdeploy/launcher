import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { onPhone } from '../instances/onPhone';
import { InstanceTile } from '../../components/InstanceTile';
import { Notice } from '../../components/Notice';
import type { HintScreen, Onboarding } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './Start.module.css';

const art = { mods: 'mod_sodium', skins: 'name_tag' } as const;

/** The screens with a hint of this kind; the phone move and the sandbox
 * have their own. */
type Hinted = Exclude<HintScreen, 'phone_move' | 'sandbox'>;

function texts(screen: Hinted) {
  const t = strings.welcome.hints;
  return screen === 'mods'
    ? { title: t.modsTitle, text: t.modsText, steps: [t.modsStep1, t.modsStep2, t.modsStep3] }
    : { title: t.skinsTitle, text: t.skinsText, steps: [t.skinsStep1, t.skinsStep2, t.skinsStep3] };
}

/**
 * The one-time hint of a screen after the welcome: what the screen is for in
 * three small steps, gone for good with «Got it».
 */
export function ScreenHint({ screen, onboarding }: { screen: Hinted; onboarding: Onboarding }) {
  const seen = useCommand((requestId: string) =>
    ipc.setAppSettings({ onboarding: { hintSeen: screen } }, requestId),
  );
  if (!onboarding.welcomeDone || onboarding.hintsSeen.includes(screen)) return null;
  const { title, text, steps } = texts(screen);
  const list = (
    <ol className={styles.steps}>
      {steps.map((step, index) => (
        <li key={step}>
          <span className={styles.stepNumber} aria-hidden="true">
            {index + 1}
          </span>
          {step}
        </li>
      ))}
    </ol>
  );
  const gotIt = (
    <Button
      variant="primary"
      size="small"
      aria-disabled={seen.pending || undefined}
      onClick={() => {
        if (!seen.pending) void seen.run();
      }}
    >
      {strings.welcome.hints.gotIt}
    </Button>
  );
  // A phone: one line, the words and steps under its "?".
  if (onPhone())
    return (
      <section className={styles.hintLine} aria-label={title}>
        <InstanceTile
          id={`hint-${screen}`}
          size={32}
          look={{ kind: 'art', key: art[screen], ground: null }}
        />
        <strong className={styles.hintTitle}>{title}</strong>
        <HelpTip label={title}>
          <p>{text}</p>
          {list}
        </HelpTip>
        {gotIt}
      </section>
    );
  return (
    <>
      <section className={styles.hint} aria-label={title}>
        <InstanceTile
          id={`hint-${screen}`}
          size={56}
          look={{ kind: 'art', key: art[screen], ground: null }}
        />
        <div className={styles.text}>
          <strong>{title}</strong>
          <span>{text}</span>
          <ol className={styles.steps}>
            {steps.map((step, index) => (
              <li key={step}>
                <span className={styles.stepNumber} aria-hidden="true">
                  {index + 1}
                </span>
                {step}
              </li>
            ))}
          </ol>
        </div>
        <Button
          variant="primary"
          size="small"
          aria-disabled={seen.pending || undefined}
          onClick={() => {
            if (!seen.pending) void seen.run();
          }}
        >
          {strings.welcome.hints.gotIt}
        </Button>
      </section>
      {seen.error !== null && <Notice tone="danger">{seen.error}</Notice>}
    </>
  );
}
