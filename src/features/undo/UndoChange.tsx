import { useState } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import type { ModsRestorePoint, ModsUndone } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { isolate, listOf, strings } from '../../lib/strings';
import { relativeTime } from '../feed/when';
import { pointChanged, pointDate } from './restorePoint';
import styles from './Undo.module.css';

const t = strings.undoChange;

function doneText(undone: ModsUndone, point: ModsRestorePoint, worlds: boolean): string {
  const date = pointDate(point.at);
  const parts = [worlds || undone.whole ? t.done({ date }) : t.doneMods({ date })];
  if (undone.lost.length > 0)
    parts.push(t.lost({ names: listOf(undone.lost.map((n) => isolate(n))) }));
  if (undone.reinstall) parts.push(t.install);
  return parts.join(' ');
}

/**
 * "Put back as it was": puts the mods and worlds back as they were before the
 * change. When no world was played in since, it goes at once; otherwise it asks first,
 * naming the worlds that lose what was played, with "Put back", "Only mods" and
 * "Cancel". What is there now is kept as a backup by the core.
 */
export function UndoChange({
  instanceId,
  point,
  held = false,
  quiet = false,
  onDone,
}: {
  instanceId: string;
  point: ModsRestorePoint;
  /** The game runs or something else holds the installation. */
  held?: boolean;
  /** A quiet button beside a louder one (Play). */
  quiet?: boolean;
  onDone?: (undone: ModsUndone) => void;
}) {
  const [asking, setAsking] = useState(false);
  const [going, setGoing] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);

  const go = (worlds: boolean) => {
    setGoing(true);
    setProblem(null);
    ipc
      .modsRestoreOld(instanceId, worlds)
      .then((undone) => {
        setAsking(false);
        setDone(doneText(undone, point, worlds));
        pointChanged(instanceId);
        onDone?.(undone);
      })
      .catch((e: unknown) => {
        setProblem(describeIpcError(e));
      })
      .finally(() => {
        setGoing(false);
      });
  };

  if (done !== null) {
    return (
      <p className={styles.done} role="status">
        <Icon name="check" size={18} /> {done}
      </p>
    );
  }

  return (
    <div className={styles.undo}>
      {!asking && (
        <Button
          variant={quiet ? 'ghost' : 'secondary'}
          disabled={held || going}
          aria-busy={going || undefined}
          onClick={() => {
            if (point.changed.length === 0) go(true);
            else setAsking(true);
          }}
        >
          <Icon name="back" size={18} mirror /> {t.undo}
        </Button>
      )}
      {asking && (
        <Confirm
          label={t.undo}
          action={t.back}
          actionVariant="primary"
          other={{
            label: t.onlyMods,
            onClick: () => {
              go(false);
            },
          }}
          cancel={t.cancel}
          pending={going}
          held={held}
          onYes={() => {
            go(true);
          }}
          onNo={() => {
            setAsking(false);
          }}
        >
          <p className={styles.question}>{t.confirm({ date: pointDate(point.at) })}</p>
          <p>{t.confirmPlayed}</p>
          <ul>
            {point.changed.map((name) => (
              <li key={name} dir="auto">
                {name}
              </li>
            ))}
          </ul>
          <p>{t.confirmKept}</p>
        </Confirm>
      )}
      {problem !== null && <Notice tone="danger">{problem}</Notice>}
    </div>
  );
}

/**
 * On the installation's page for a week after a change of its mods: "Mods
 * changed yesterday", until when it can go back, and "Put back as it was".
 */
export function RestorePointLine({
  instanceId,
  point,
  held,
  onDone,
}: {
  instanceId: string;
  point: ModsRestorePoint;
  held: boolean;
  onDone: () => void;
}) {
  const when = relativeTime(new Date(point.at * 1000).toISOString());
  return (
    <div className={styles.line}>
      <span className={styles.lineText}>
        <span className={styles.lineTitle}>{(point.whole ? t.linePack : t.line)({ when })}</span>
        <span className={styles.muted}>{t.until({ date: pointDate(point.until) })}</span>
      </span>
      <UndoChange instanceId={instanceId} point={point} held={held} onDone={onDone} />
    </div>
  );
}
