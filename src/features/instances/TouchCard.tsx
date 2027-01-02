import { useCallback, useEffect, useState } from 'react';
import { MoreMenu } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import {
  TOUCH_PRESETS,
  type InstanceSummary,
  type TouchLayoutFile,
  type TouchLayoutView,
  type TouchPreset,
} from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { TouchPicture } from './TouchPicture';
import { TouchLoadWindow, TouchSaid, TouchShareWindow } from './TouchWindows';
import { useTouchPictures } from './useTouchPictures';
import { useTouchUndo } from './useTouchUndo';
import styles from './TouchCard.module.css';

/** The ready layouts as their files name them, by their place alone. */
const READY: readonly TouchLayoutFile[] = TOUCH_PRESETS.map((_, preset) => ({
  version: 2,
  preset,
}));

/** What the card asks of the core: a ready layout or none, or this one for everyone. */
type Change = { preset: TouchPreset | null } | { everywhere: TouchLayoutFile };

/**
 * "Touch controls" on the installation page of a phone (stage 5): a picture of
 * the buttons as the game will show them, the game screen's own editor over it, sharing
 * and loading a layout, and the seven ready ones. While the game runs its own editor has
 * the file, so nothing here changes it.
 */
export function TouchCard({ instance }: { instance: InstanceSummary }) {
  const t = strings.touch;
  const id = instance.id;
  const [view, setView] = useState<TouchLayoutView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [undo, setUndo] = useState<number | null>(null);
  const [open, setOpen] = useState<'share' | 'load' | null>(null);
  const [arranging, setArranging] = useState(false);
  /** Raised when the file may have changed: the card reads it again. */
  const [reads, setReads] = useState(0);
  const change = useCommand(
    useCallback(
      (requestId: string, what: Change) =>
        'everywhere' in what
          ? ipc.putTouchLayout({ instanceId: null, layout: what.everywhere }, requestId)
          : ipc.setTouchLayout({ instanceId: id, preset: what.preset }, requestId),
      [id],
    ),
  );

  // Read again when the installation stops playing: the game's editor may have written.
  const busy = instance.busy;
  useEffect(() => {
    if (busy && reads > 0) return;
    let live = true;
    ipc
      .touchLayout(id)
      .then((next) => {
        if (!live) return;
        setView(next);
        setError(null);
      })
      .catch((e: unknown) => {
        if (live) setError(describeIpcError(e));
      });
    return () => {
      live = false;
    };
  }, [id, busy, reads]);

  const back = useTouchUndo();
  const changed = (number: number | null) => {
    back.reset();
    change.reset();
    setError(null);
    setUndo(number);
    setReads((n) => n + 1);
  };
  const apply = (what: Change) => {
    setError(null);
    void change.run(what).then((done) => {
      if (done !== undefined) changed(done.undo);
    });
  };
  const arrange = () => {
    setArranging(true);
    setError(null);
    change.reset();
    ipc
      .arrangeTouchLayout(id)
      .then((kept) => {
        if (kept) changed(null);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setArranging(false);
      });
  };

  const { width, height, pictures } = useTouchPictures(
    view === null ? null : id,
    view === null ? [] : [view.layout, ...READY],
  );
  const locked = busy || change.pending || back.pending || arranging || view === null;
  const chosen =
    view === null || view.state === 'own'
      ? null
      : (TOUCH_PRESETS[view.layout.preset ?? -1] ?? null);
  const headingId = `touch-${id}`;
  const listId = `touch-presets-${id}`;

  return (
    <section className={styles.card} aria-labelledby={headingId}>
      <div className={styles.head}>
        <span className={styles.icon} aria-hidden="true">
          <Icon name="pointer" size={18} />
        </span>
        <strong id={headingId} className={styles.title}>
          {t.title}
        </strong>
        <HelpTip label={t.title}>{t.intro}</HelpTip>
        <MoreMenu
          label={t.more}
          icon={<Icon name="more" />}
          iconOnly
          caret={false}
          current={false}
          buttonClassName={styles.more}
          entries={[
            ...(locked
              ? []
              : ([
                  {
                    kind: 'item',
                    key: 'all',
                    label: t.forAll,
                    onSelect: () => {
                      apply({ everywhere: view.layout });
                    },
                  },
                ] as const)),
            {
              kind: 'item',
              key: 'help',
              label: t.help,
              onSelect: () => {
                ipc.openTouchHelp(language()).catch((e: unknown) => {
                  setError(describeIpcError(e));
                });
              },
            },
            ...(locked || view.state === 'none'
              ? []
              : ([
                  {
                    kind: 'item',
                    key: 'drop',
                    label: t.drop,
                    onSelect: () => {
                      apply({ preset: null });
                    },
                  },
                ] as const)),
          ]}
        />
      </div>
      <TouchPicture items={pictures[0] ?? null} width={width} height={height} />
      {undo !== null && view?.undo === undo && (
        <TouchSaid
          undo={undo}
          back={back}
          held={locked}
          onUndone={() => {
            changed(null);
          }}
        />
      )}
      {view?.state === 'broken' && <Notice tone="warning">{t.broken}</Notice>}
      {change.error !== null && <Notice tone="danger">{t.saveFailed}</Notice>}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {busy && <p className={styles.text}>{t.running}</p>}
      <Button variant="primary" disabled={locked} onClick={arrange}>
        <Icon name="edit" size={18} />
        {t.arrange}
      </Button>
      <div className={styles.two}>
        <Button
          disabled={view === null}
          onClick={() => {
            setOpen('share');
          }}
        >
          <Icon name="share" size={16} />
          {t.share}
        </Button>
        <Button
          disabled={locked}
          onClick={() => {
            setOpen('load');
          }}
        >
          <Icon name="downloads" size={16} />
          {t.load}
        </Button>
      </div>
      <span id={listId} className={styles.label}>
        {t.presets}
      </span>
      <div className={styles.presets} role="radiogroup" aria-labelledby={listId}>
        {TOUCH_PRESETS.map((preset, i) => (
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
                apply({ preset });
              }}
            />
            <TouchPicture items={pictures[i + 1] ?? null} width={width} height={height} flat />
            <span className={styles.name}>{t.names[preset]}</span>
            <span className={styles.hint}>{t.hints[preset]}</span>
          </label>
        ))}
      </div>
      {open === 'share' && view !== null && (
        <TouchShareWindow
          instanceId={id}
          layout={view.layout}
          onClose={() => {
            setOpen(null);
          }}
        />
      )}
      {open === 'load' && (
        <TouchLoadWindow
          instance={instance}
          onClose={() => {
            setOpen(null);
          }}
          onPut={(done) => {
            setOpen(null);
            changed(done.undo);
          }}
        />
      )}
    </section>
  );
}
