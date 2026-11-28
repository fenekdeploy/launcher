import type { MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { FavReady, InstanceSummary } from '../../lib/contracts';
import { isolate, strings } from '../../lib/strings';
import { targetOfWait, waitsHere } from '../mods/favs/target';
import { PersonalFrame } from './PersonalFrame';
import styles from './Personal.module.css';

const t = strings.feed.waits;
/** Versions named on the card; the rest are counted. */
const SHOWN = 3;

/**
 * Versions the player waited for in the favourites came out (stage 4): asked
 * with the catalog's refresh, shown until hidden. "Open in favourites" shows the folder
 * "Waiting for a version" with an installation they fit chosen, where they go in.
 */
export function WaitsCard({
  ready,
  instances,
  selected,
  onOpen,
  onHide,
}: {
  ready: readonly FavReady[];
  instances: readonly InstanceSummary[];
  selected: string | null;
  /** Opens "Waiting for a version", with this installation chosen. */
  onOpen: ((instanceId: string | null) => void) | undefined;
  onHide: () => void;
}) {
  const first = ready[0];
  if (first === undefined) return null;
  const rest = ready.slice(SHOWN);
  const fitting = instances.filter((i) => waitsHere(first, i));
  const place = fitting.find((i) => i.id === selected) ?? fitting[0] ?? null;
  const menu: MenuItem[] = [{ kind: 'item', key: 'hide', label: t.hide, onSelect: onHide }];
  return (
    <PersonalFrame
      when=""
      menu={menu}
      picture={
        <span className={styles.bellPicture} aria-hidden="true">
          <Icon name="bell" size={22} />
        </span>
      }
      title={t.title({ count: ready.length })}
      line={t.line}
    >
      <ul className={styles.files}>
        {ready.slice(0, SHOWN).map((r) => (
          <li key={`${r.project}|${r.game}|${r.loader}`} className={styles.file}>
            {r.icon !== null ? (
              <img className={styles.fileIcon} src={r.icon} alt="" loading="lazy" />
            ) : (
              <span className={styles.fileBlank} aria-hidden="true" />
            )}
            <span className={styles.fileName} dir="auto">
              {r.title}
            </span>
            <span className={styles.fileVersion}>
              <bdi>
                <b>{r.number}</b>
              </bdi>
              {' · '}
              <bdi>{targetOfWait(r)}</bdi>
            </span>
          </li>
        ))}
        {rest.length > 0 && (
          <li className={styles.moreFiles}>
            {strings.feed.updates.more({
              count: rest.length,
              names: rest
                .slice(0, 3)
                .map((r) => isolate(r.title))
                .join(', '),
            })}
          </li>
        )}
      </ul>
      {onOpen !== undefined && (
        <div className={styles.actions}>
          <Button
            variant="primary"
            onClick={() => {
              onOpen(place?.id ?? null);
            }}
          >
            <Icon name="bookmark" size={18} /> {t.open}
          </Button>
        </div>
      )}
    </PersonalFrame>
  );
}
