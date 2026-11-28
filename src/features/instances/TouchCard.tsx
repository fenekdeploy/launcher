import { HelpTip } from '../../components/HelpTip';
import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import {
  TOUCH_PRESETS,
  type InstanceSummary,
  type TouchLayoutView,
  type TouchPreset,
} from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './TouchCard.module.css';

const t = strings.touch;

/** A button of a preview: its middle and radius on a 64 × 30 screen. */
interface Spot {
  x: number;
  y: number;
  r: number;
}

/** Where a ready layout puts its buttons, roughly, as the game screen does (TouchLayout.kt
 * `preset`): enough to tell the layouts apart, not a picture of the game. */
function spots(preset: TouchPreset) {
  const scale = preset === 'large' ? 1.3 : 1;
  const top = preset === 'minimal' ? [5] : [5, 10.5, 16, 21.5];
  const round: Spot[] = [];
  const square: Spot[] = top.map((x) => ({ x, y: 5, r: 2 * scale }));
  round.push({ x: 55, y: 21, r: (preset === 'bedrock' ? 4.6 : 3.8) * scale });
  round.push({ x: 55, y: 11.5, r: 2.4 * scale });
  if (preset !== 'bedrock' && preset !== 'minimal') round.push({ x: 46.5, y: 24, r: 2.4 * scale });
  if (preset === 'fight') {
    round.push({ x: 45, y: 14, r: 3.6 }, { x: 47, y: 6.5, r: 2.8 });
  }
  if (preset === 'build') {
    square.push({ x: 61, y: 11.5, r: 1.9 }, { x: 49, y: 11.5, r: 1.9 });
  }
  const mirror = preset === 'left';
  const flip = (s: Spot): Spot => (mirror ? { ...s, x: 64 - s.x } : s);
  return {
    pad: flip({ x: 11, y: 21, r: 5.5 * scale }),
    round: round.map(flip),
    square,
    crosshair: preset === 'fight',
    faint: preset === 'minimal',
  };
}

/** A small drawing of a ready layout on a phone's screen. */
function TouchPreview({ preset }: { preset: TouchPreset }) {
  const s = spots(preset);
  return (
    <svg
      className={styles.preview}
      viewBox="0 0 64 30"
      aria-hidden="true"
      focusable="false"
      // The screen is the same for every language: the hands decide where buttons are.
      direction="ltr"
    >
      <rect x="0.5" y="0.5" width="63" height="29" rx="3" className={styles.screen} />
      <g className={styles.buttons} opacity={s.faint ? 0.6 : 1}>
        <circle cx={s.pad.x} cy={s.pad.y} r={s.pad.r} className={styles.pad} />
        <circle cx={s.pad.x} cy={s.pad.y} r={s.pad.r / 2.4} />
        {s.round.map((b) => (
          <circle key={`${String(b.x)}-${String(b.y)}`} cx={b.x} cy={b.y} r={b.r} />
        ))}
        {s.square.map((b) => (
          <rect
            key={`${String(b.x)}-${String(b.y)}`}
            x={b.x - b.r}
            y={b.y - b.r}
            width={b.r * 2}
            height={b.r * 2}
            rx="0.6"
          />
        ))}
      </g>
      {s.crosshair && (
        <path d="M32 12v6M29 15h6" className={styles.crosshair} strokeLinecap="square" />
      )}
    </svg>
  );
}

function statusOf(view: TouchLayoutView | null): string {
  if (view === null) return t.loading;
  switch (view.state) {
    case 'none':
      return t.none;
    case 'preset':
      return view.preset === null ? t.none : t.preset({ name: t.names[view.preset] });
    case 'own':
      return t.own({ scheme: t.schemes[view.scheme ?? 'joystick'] });
    case 'broken':
      return t.broken;
  }
}

/**
 * "Touch controls on a phone" on the installation page (stage 5): which touch layout
 * the game takes, the seven ready ones to choose from with a drawing each, and the
 * help's page. The game's own editor moves the buttons; this card only puts a ready
 * layout in, or takes the installation's own away.
 */
export function TouchCard({ instance }: { instance: InstanceSummary }) {
  const id = instance.id;
  const [view, setView] = useState<TouchLayoutView | null>(null);
  const [readError, setReadError] = useState<string | null>(null);
  const [asking, setAsking] = useState<TouchPreset | 'drop' | null>(null);
  const [helpError, setHelpError] = useState<string | null>(null);
  const [changed, setChanged] = useState(false);
  const set = useCommand((requestId: string, preset: TouchPreset | null) =>
    ipc.setTouchLayout({ instanceId: id, preset }, requestId),
  );

  // Read again when the installation stops playing: its editor may have written.
  const busy = instance.busy;
  useEffect(() => {
    if (busy) return;
    let live = true;
    ipc
      .touchLayout(id)
      .then((next) => {
        if (live) {
          setView(next);
          setReadError(null);
        }
      })
      .catch((e: unknown) => {
        if (live) setReadError(describeIpcError(e));
      });
    return () => {
      live = false;
    };
  }, [id, busy]);

  const locked = busy || set.pending || view === null;
  const apply = (preset: TouchPreset | null) => {
    setAsking(null);
    void set.run(preset).then((next) => {
      if (next !== undefined) {
        setView(next);
        setChanged(true);
      }
    });
  };
  const choose = (preset: TouchPreset) => {
    if (locked || (view.state === 'preset' && view.preset === preset)) return;
    if (view.state === 'own') setAsking(preset);
    else apply(preset);
  };
  const chosen = view?.state === 'preset' ? view.preset : null;
  const headingId = `touch-${id}`;
  const listId = `touch-presets-${id}`;

  return (
    <section className={styles.card} aria-labelledby={headingId}>
      <div className={styles.head}>
        <span className={styles.icon} aria-hidden="true">
          <Icon name="phone" size={18} />
        </span>
        <span className={styles.title}>
          <strong id={headingId}>{t.title}</strong>
        </span>
        <HelpTip label={t.title}>{t.intro}</HelpTip>
      </div>
      <p className={styles.status} role="status">
        {statusOf(view)}
        {changed && ` ${t.next}`}
      </p>
      <span id={listId} className={styles.label}>
        {t.presets}
      </span>
      <div className={styles.presets} role="radiogroup" aria-labelledby={listId}>
        {TOUCH_PRESETS.map((preset) => (
          <label
            key={preset}
            className={styles.preset}
            data-chosen={chosen === preset || undefined}
            aria-disabled={locked || undefined}
          >
            <input
              type="radio"
              name={listId}
              className={styles.radio}
              checked={chosen === preset}
              disabled={locked}
              onChange={() => {
                choose(preset);
              }}
            />
            <TouchPreview preset={preset} />
            <span className={styles.name}>{t.names[preset]}</span>
            <span className={styles.hint}>{t.hints[preset]}</span>
          </label>
        ))}
      </div>
      {busy && <p className={styles.muted}>{t.busy}</p>}
      {asking !== null && (
        <Confirm
          label={t.title}
          text={asking === 'drop' ? t.dropOwn : t.replace({ name: t.names[asking] })}
          action={asking === 'drop' ? t.dropYes : t.replaceYes}
          actionVariant="danger"
          cancel={t.cancel}
          pending={set.pending}
          held={busy}
          onYes={() => {
            apply(asking === 'drop' ? null : asking);
          }}
          onNo={() => {
            setAsking(null);
          }}
        />
      )}
      <div className={styles.actions}>
        <Button
          variant="ghost"
          size="small"
          onClick={() => {
            setHelpError(null);
            ipc.openTouchHelp(language()).catch((e: unknown) => {
              setHelpError(describeIpcError(e));
            });
          }}
        >
          <Icon name="help" size={16} />
          {t.help}
        </Button>
        {view !== null && view.state !== 'none' && (
          <Button
            variant="ghost"
            size="small"
            disabled={locked}
            onClick={() => {
              if (view.state === 'own') setAsking('drop');
              else apply(null);
            }}
          >
            {t.drop}
          </Button>
        )}
      </div>
      {(set.error ?? readError ?? helpError) !== null && (
        <Notice tone="danger">{set.error ?? readError ?? helpError}</Notice>
      )}
    </section>
  );
}
