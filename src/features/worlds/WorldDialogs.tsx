import { useState, type ReactNode } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon, type IconName } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import { describeIpcError, ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { useCloseGame } from '../../lib/useCloseGame';
import { isolate } from '../mods/helpers';
import styles from './Worlds.module.css';

/** The player's own open world as it was when Join was pressed. */
export interface OwnWorld {
  /** A single-player world, which lives in the game and closes with it; a room that
   * `stays` open without the game; or one that `closes`, for the memory. Or only a
   * `game` that runs, its world open for nobody. */
  kind: 'single' | 'stays' | 'closes' | 'game';
  /** The installation whose game plays in it; null while none does. */
  instanceId: string | null;
  name: string;
  /** Who else plays in it now. */
  guests: readonly string[];
}

/**
 * Join pressed while the player's own world is open for friends: the game saves it and
 * closes, and this computer goes to the other one. A room stays open where the
 * memory is enough for both.
 */
export function LeaveOwnWorld({
  own,
  room,
  open,
  onLeft,
  onClose,
}: {
  own: OwnWorld;
  room: string;
  /** The launcher still keeps the single-player world open for friends. */
  open: boolean;
  /** What had to close is closed. */
  onLeft: () => void;
  onClose: () => void;
}) {
  const t = strings.worlds.leaveOwn;
  const [error, setError] = useState<string | null>(null);
  /** The room's own server saves and stops. */
  const [stopping, setStopping] = useState(false);
  const failed = (e: unknown) => {
    setError(describeIpcError(e));
  };
  const game = useCloseGame({
    instanceId: own.instanceId ?? '',
    released: !open,
    onClosed: () => {
      if (own.kind !== 'closes') {
        onLeft();
        return;
      }
      setStopping(true);
      ipc
        .worldsStopHosting()
        .then(onLeft)
        .catch((e: unknown) => {
          game.forget();
          setStopping(false);
          failed(e);
        });
    },
    onError: failed,
  });
  const { closing, unsaved } = game;
  const world = isolate(own.name);
  const words = {
    single: { text: t.text, yes: t.yes, closing: t.saving },
    stays: { text: t.stays, yes: t.go, closing: t.closingGame },
    closes: { text: t.closes, yes: t.yes, closing: t.saving },
    game: { text: t.game, yes: t.closeGame, closing: t.closingGame },
  }[own.kind];
  return (
    <Dialog title={t.title({ room: isolate(room) })} onClose={onClose} closable={!stopping}>
      <div className={styles.form}>
        <p>{words.text({ world })}</p>
        {own.kind !== 'stays' && own.guests.length > 0 && unsaved === null && (
          <Notice tone="warning">
            {t.guests({
              count: own.guests.length,
              names: new Intl.ListFormat(numberLocale(), { type: 'conjunction' }).format(
                own.guests.map(isolate),
              ),
            })}
          </Notice>
        )}
        {unsaved !== null && (
          <Notice tone="warning">
            {unsaved === 'ask' ? strings.runs.stopWarning : strings.runs.stopOverdue}
          </Notice>
        )}
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          <Button
            variant={unsaved === null ? 'primary' : 'danger'}
            aria-disabled={closing || undefined}
            aria-busy={closing || undefined}
            onClick={() => {
              if (closing) return;
              setError(null);
              game.close(unsaved === null ? 'save' : 'now');
            }}
          >
            {closing ? words.closing : unsaved === null ? words.yes : strings.runs.stopConfirm}
          </Button>
          {/* A game quiet too long: wait or stop it, as everywhere; the cross still leaves. */}
          {unsaved === 'overdue' ? (
            <Button
              onClick={() => {
                setError(null);
                game.wait();
              }}
            >
              {strings.runs.keepWaiting}
            </Button>
          ) : (
            <Button
              aria-disabled={stopping || undefined}
              onClick={() => {
                if (!stopping) onClose();
              }}
            >
              {own.kind === 'game' ? t.keep : t.no}
            </Button>
          )}
        </div>
      </div>
    </Dialog>
  );
}

const gib = (mib: number) =>
  (mib / 1024).toLocaleString(numberLocale(), { maximumFractionDigits: 1 });

/** Too little memory for a world's server beside the game: what to do instead. */
export function ShortOfMemory({
  have,
  need,
  onSingle,
  onHandoff,
  onClose,
}: {
  /** MiB this computer has, and the least the world and the game take together. */
  have: number;
  need: number;
  onSingle: () => void;
  /** Gives the world to a friend; null when nobody else is in the room. */
  onHandoff: (() => void) | null;
  onClose: () => void;
}) {
  const t = strings.worlds.shortOfMemory;
  const way = (icon: IconName, title: string, text: string, action: ReactNode) => (
    <li className={styles.memoryWay}>
      <Icon name={icon} size={24} />
      <span className={styles.memoryWords}>
        <strong>{title}</strong>
        <span className={styles.muted}>{text}</span>
      </span>
      {action}
    </li>
  );
  return (
    <Dialog title={t.title} onClose={onClose}>
      <div className={styles.form}>
        <p>{t.text({ have: gib(have), need: gib(need) })}</p>
        <ul className={styles.memoryWays}>
          {way(
            'gamepad',
            t.single,
            t.singleHint,
            <Button variant="primary" size="small" onClick={onSingle}>
              {t.singleAction}
            </Button>,
          )}
          {onHandoff !== null &&
            way(
              'send',
              t.handoff,
              t.handoffHint,
              <Button size="small" onClick={onHandoff}>
                {t.handoffAction}
              </Button>,
            )}
        </ul>
      </div>
    </Dialog>
  );
}
