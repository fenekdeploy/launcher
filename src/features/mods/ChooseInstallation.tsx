import { useId } from 'react';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import type { InstanceSummary } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { gameLabel } from '../instances/loaderLabel';
import styles from './Catalog.module.css';

/** Installations offered here at most; the select at the top has them all. */
const MAX_SHOWN = 6;

function playedAt(instance: InstanceSummary): number {
  const time = instance.lastPlayedAt === null ? Number.NaN : Date.parse(instance.lastPlayedAt);
  return Number.isNaN(time) ? Number.NEGATIVE_INFINITY : time;
}

/**
 * "Installed" with no installation chosen: what the tab is for, and the installations
 * to choose from with one press, the last played first.
 */
export function ChooseInstallation({
  instances,
  onInstance,
}: {
  instances: readonly InstanceSummary[];
  onInstance: (instanceId: string) => void;
}) {
  const t = strings.mods.content;
  const titleId = useId();
  const shown = [...instances]
    .sort((a, b) => {
      const [x, y] = [playedAt(a), playedAt(b)];
      return x === y ? 0 : y > x ? 1 : -1;
    })
    .slice(0, MAX_SHOWN);
  return (
    <section className={styles.choose} aria-labelledby={titleId}>
      <span className={styles.chooseIcon} aria-hidden="true">
        <Icon name="home" size={28} />
      </span>
      <h3 id={titleId} className={styles.emptyTitle}>
        {t.chooseTitle}
      </h3>
      <p className={styles.chooseHint}>{instances.length > 0 ? t.chooseHint : t.noInstallations}</p>
      {shown.length > 0 && (
        <ul className={styles.chooseList}>
          {shown.map((instance) => (
            <li key={instance.id}>
              <button
                type="button"
                className={styles.chooseButton}
                onClick={() => {
                  onInstance(instance.id);
                }}
              >
                <InstanceTile id={instance.id} size={32} />
                <span className={styles.chooseText}>
                  <bdi className={styles.chooseName}>{instance.displayName}</bdi>
                  <span className={styles.chooseDetail}>
                    <bdi>{gameLabel(instance)}</bdi>
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
