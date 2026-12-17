import { useEffect, useRef, useState } from 'react';
import { strings } from '../lib/strings';
import a11y from './a11y.module.css';
import { Button } from './Button';
import { Icon } from './Icon';
import { LoadingGrid } from './Loading';
import styles from './RefreshButton.module.css';

/** The wait shows at least this long, so a quick answer is still seen. */
const TURN_MS = 600;
/** The tick stays this long after the answer. */
const DONE_MS = 1500;

type Stage = 'idle' | 'busy' | 'done' | 'failed';

/**
 * Refresh that answers the press: the crafting grid while it asks, then a tick and
 * «Refreshed» for a moment (also said to a screen reader). When the asking failed it
 * shows no tick: it reads «Try again» until the next press. A press while it asks does
 * nothing. Every refresh and check-again in the launcher is this button.
 */
export function RefreshButton({
  label,
  onRefresh,
  iconOnly = false,
  kind = 'refresh',
  size = 'normal',
  variant = 'secondary',
  disabled,
  className,
}: {
  label: string;
  /** Asks again; the button waits for it. A rejection or `false` means it failed. */
  onRefresh: () => Promise<unknown>;
  /** Only the icon, with `label` as its name. */
  iconOnly?: boolean;
  /** "check" for Check again: «Checking…», then «Checked». */
  kind?: 'refresh' | 'check';
  size?: 'small' | 'normal';
  variant?: 'secondary' | 'ghost';
  /** A wait set by something else (the screen's own press shows the crafting grid). */
  disabled?: boolean | undefined;
  className?: string | undefined;
}) {
  const said = strings.refreshing;
  const busyText = kind === 'check' ? said.checking : said.busy;
  const doneText = kind === 'check' ? said.checked : said.done;
  const [stage, setStage] = useState<Stage>('idle');
  const live = useRef(true);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
      clearTimeout(timer.current);
    };
  }, []);

  const press = () => {
    if (stage === 'busy') return;
    clearTimeout(timer.current);
    setStage('busy');
    const turned = new Promise((resolve) => setTimeout(resolve, TURN_MS));
    void Promise.allSettled([onRefresh(), turned]).then(([asked]) => {
      if (!live.current) return;
      if (asked.status === 'rejected' || asked.value === false) {
        setStage('failed');
        return;
      }
      setStage('done');
      timer.current = setTimeout(() => {
        if (live.current) setStage('idle');
      }, DONE_MS);
    });
  };

  // While it asks, the crafting grid every wait in the launcher shows.
  const icon =
    stage === 'busy' ? (
      <LoadingGrid />
    ) : (
      <Icon name={stage === 'done' ? 'check' : 'refresh'} size={18} />
    );
  const name = stage === 'failed' ? said.retry : label;
  return (
    <>
      <Button
        size={size}
        variant={variant}
        className={[styles.button, className].filter(Boolean).join(' ')}
        aria-label={iconOnly ? name : undefined}
        title={iconOnly ? name : undefined}
        aria-disabled={stage === 'busy' || undefined}
        aria-busy={stage === 'busy' || undefined}
        // Its own press keeps the focus: only a wait from elsewhere disables it.
        disabled={disabled === true && stage !== 'busy'}
        data-stage={stage}
        onClick={press}
      >
        {icon}
        {!iconOnly && <span>{stage === 'done' ? doneText : name}</span>}
      </Button>
      <span className={a11y.visuallyHidden} role="status">
        {stage === 'busy' ? busyText : stage === 'done' ? doneText : ''}
      </span>
    </>
  );
}
