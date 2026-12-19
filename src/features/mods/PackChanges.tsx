import { Icon } from '../../components/Icon';
import type { ModsChange, ModsChanges } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import styles from './Mods.module.css';
import { gameVersionName } from '../../lib/format';

/** Whether another version of a pack changes nothing the player would see. */
function changesNone(changes: ModsChanges): boolean {
  return (
    changes.game === null &&
    changes.loader === null &&
    changes.addedCount === 0 &&
    changes.updatedCount === 0 &&
    changes.removedCount === 0
  );
}

/** "3 added · 5 updated · 1 removed", with only what there is. */
function changesCounts(changes: ModsChanges): string {
  const t = strings.mods.changes;
  return [
    changes.addedCount > 0 ? t.added({ count: changes.addedCount }) : null,
    changes.updatedCount > 0 ? t.updated({ count: changes.updatedCount }) : null,
    changes.removedCount > 0 ? t.removed({ count: changes.removedCount }) : null,
  ]
    .filter((part) => part !== null)
    .join(' · ');
}

/** Two versions, kept left to right in every language. */
function Moved({ from, to }: { from: string | null; to: string | null }) {
  if (from === null && to === null) return null;
  const text = from !== null && to !== null ? `${from} → ${to}` : (to ?? from ?? '');
  return (
    <bdi dir="ltr" className={styles.itemVersion}>
      {text}
    </bdi>
  );
}

/** Ticks for added mods before an update: unticked ones come in turned off. */
export interface AddedTicks {
  off: ReadonlySet<string>;
  onToggle: (paths: string[], on: boolean) => void;
}

function Rows({
  heading,
  list,
  count,
  ticks,
}: {
  heading: string;
  list: ModsChange[];
  count: number;
  ticks?: AddedTicks | undefined;
}) {
  if (count === 0) return null;
  return (
    <section className={styles.changesGroup}>
      <h3 className={styles.subTitle}>{heading}</h3>
      <ul className={styles.changesList}>
        {list.map((change, index) => (
          <li key={`${change.title}-${String(index)}`} className={styles.changesRow}>
            {ticks !== undefined && (change.paths?.length ?? 0) > 0 && (
              <input
                type="checkbox"
                className={styles.pickTick}
                aria-label={change.title === '' ? strings.mods.changes.unnamed : change.title}
                checked={!(change.paths ?? []).every((p) => ticks.off.has(p))}
                onChange={(event) => {
                  ticks.onToggle(change.paths ?? [], event.target.checked);
                }}
              />
            )}
            {change.icon !== null ? (
              <img className={styles.changesIcon} src={change.icon} alt="" loading="lazy" />
            ) : (
              <span className={styles.changesIcon} aria-hidden="true">
                <Icon name="cube" size={16} />
              </span>
            )}
            <span className={styles.changesName}>
              <bdi>{change.title === '' ? strings.mods.changes.unnamed : change.title}</bdi>
              <Moved from={change.from} to={change.to} />
            </span>
          </li>
        ))}
        {count > list.length && (
          <li className={styles.muted}>
            {strings.mods.project.andMore({ count: count - list.length })}
          </li>
        )}
      </ul>
    </section>
  );
}

/**
 * What another version of a pack changes (stage 3): another Minecraft version or
 * loader first, the counts, and the projects under "What changed".
 */
export function PackChanges({
  changes,
  ticks,
  listed = false,
}: {
  changes: ModsChanges;
  /** Ticks for the added mods, in the update window. */
  ticks?: AddedTicks | undefined;
  /** The lists in sight, without the counts line: a history row already says them. */
  listed?: boolean;
}) {
  const t = strings.mods.changes;
  const counts = changesCounts(changes);
  if (listed) {
    return (
      <div className={styles.changes}>
        {changes.game !== null && (
          <p className={styles.changesGame}>
            {t.game}{' '}
            <bdi dir="ltr">
              {gameVersionName(changes.game.from)} → {gameVersionName(changes.game.to)}
            </bdi>
          </p>
        )}
        {changes.loader !== null && (
          <p>
            {t.loader}{' '}
            <bdi dir="ltr">
              {changes.loader.from} → {changes.loader.to}
            </bdi>
          </p>
        )}
        {changesNone(changes) && <p className={styles.muted}>{t.nothing}</p>}
        <Rows heading={t.addedTitle} list={changes.added} count={changes.addedCount} />
        <Rows heading={t.updatedTitle} list={changes.updated} count={changes.updatedCount} />
        <Rows heading={t.removedTitle} list={changes.removed} count={changes.removedCount} />
      </div>
    );
  }
  return (
    <div className={styles.changes}>
      {changes.game !== null && (
        <div>
          <p className={styles.changesGame}>
            {t.game}{' '}
            <bdi dir="ltr">
              {gameVersionName(changes.game.from)} → {gameVersionName(changes.game.to)}
            </bdi>
          </p>
          <p className={styles.muted}>{t.gameNote}</p>
        </div>
      )}
      {changes.loader !== null && (
        <p>
          {t.loader}{' '}
          <bdi dir="ltr">
            {changes.loader.from} → {changes.loader.to}
          </bdi>
        </p>
      )}
      {counts !== '' && <p>{counts}</p>}
      {changesNone(changes) && <p className={styles.muted}>{t.nothing}</p>}
      {counts !== '' && (
        <details className={styles.changesMore}>
          <summary>{t.show}</summary>
          <Rows
            heading={t.addedTitle}
            list={changes.added}
            count={changes.addedCount}
            ticks={ticks}
          />
          <Rows heading={t.updatedTitle} list={changes.updated} count={changes.updatedCount} />
          <Rows heading={t.removedTitle} list={changes.removed} count={changes.removedCount} />
        </details>
      )}
    </div>
  );
}
