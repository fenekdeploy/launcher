import { useState } from 'react';
import { Button } from '../../components/Button';
import { Icon, type IconName } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import type { InstanceSummary, StoppedKind } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import styles from './CrashChanges.module.css';
import { stoppedText } from './stoppedText';

const t = strings.crash.guard;

const icons: Record<StoppedKind, IconName> = { entity: 'paw', block: 'cube', item: 'chest' };

interface GuardPanelProps {
  instance: InstanceSummary;
  /** Something runs: no change to the installation now. */
  busy: boolean;
}

/**
 * "Stop the broken thing" (variant C) on the installation's page while the guard is
 * on: what it is, what it stopped in the last game, and the switch to turn it off.
 */
export function GuardPanel({ instance, busy }: GuardPanelProps) {
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (!instance.guard && instance.guarded === null) return null;
  const set = (payload: { on?: boolean; seen?: boolean }) => {
    setWorking(true);
    setError(null);
    ipc
      .setInstanceGuard({ instanceId: instance.id, ...payload })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setWorking(false);
      });
  };
  const items = instance.guarded?.items ?? [];
  return (
    <section className={styles.block} aria-labelledby={`guard-${instance.id}`}>
      <h5 className={styles.title} id={`guard-${instance.id}`}>
        <Icon name="shield" />
        {t.title}
      </h5>
      {instance.guard && <p className={styles.muted}>{t.on}</p>}
      {items.length > 0 && (
        <>
          <p>{t.stopped}</p>
          <ul className={styles.rows}>
            {items.map((item) => {
              const { what, where } = stoppedText(item);
              return (
                <li key={`${item.kind} ${item.id}`}>
                  <Icon name={icons[item.kind]} />
                  <span className={styles.text} dir="auto">
                    {what}
                    <span className={styles.muted}> · {where}</span>
                  </span>
                </li>
              );
            })}
          </ul>
        </>
      )}
      <div className={styles.actions}>
        {items.length > 0 && (
          <Button
            size="small"
            disabled={working}
            onClick={() => {
              set({ seen: true });
            }}
          >
            {t.seen}
          </Button>
        )}
        {instance.guard && (
          <Button
            size="small"
            disabled={busy || working}
            onClick={() => {
              set({ on: false });
            }}
          >
            {t.off}
          </Button>
        )}
      </div>
      {error !== null && <Notice tone="danger">{error}</Notice>}
    </section>
  );
}
