import { useId } from 'react';
import { Button } from '../../components/Button';
import { Icon, type IconName } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import type { InstanceSummary, ModsKind } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import styles from './Catalog.module.css';

/** The hotbar's nine slots, drawn empty. */
const SLOTS = Array.from({ length: 9 }, (_, i) => i);

const SECTIONS: { section: ModsKind; icon: IconName }[] = [
  { section: 'mod', icon: 'mods' },
  { section: 'resourcepack', icon: 'palette' },
  { section: 'shader', icon: 'sun' },
  { section: 'datapack', icon: 'db' },
];

/**
 * "Installed" with nothing in the installation yet: an open chest over an
 * empty hotbar, what will show here, and the catalog's sections to fill it from. Mods
 * are offered only to an installation with a loader.
 */
export function EmptyContent({
  instance,
  onBrowse,
}: {
  instance: InstanceSummary;
  onBrowse: (section: ModsKind) => void;
}) {
  const t = strings.mods.content;
  const titleId = useId();
  const sections = SECTIONS.filter((s) => s.section !== 'mod' || instance.loader !== null);
  return (
    <section className={styles.choose} aria-labelledby={titleId}>
      <span className={styles.emptyPicture} aria-hidden="true">
        <InstanceTile
          id={instance.id}
          size={56}
          look={{ kind: 'art', key: 'chest', ground: null }}
        />
      </span>
      <span className={styles.hotbar} aria-hidden="true">
        {SLOTS.map((slot) => (
          <span key={slot} className={styles.slot} />
        ))}
      </span>
      <h3 id={titleId} className={styles.emptyTitle}>
        {t.empty}
      </h3>
      <p className={styles.chooseHint}>{t.emptyHint}</p>
      <div className={styles.emptyBrowse}>
        {sections.map(({ section, icon }) => (
          <Button
            key={section}
            onClick={() => {
              onBrowse(section);
            }}
          >
            <Icon name={icon} size={18} />
            {strings.mods.sections[section]}
          </Button>
        ))}
      </div>
    </section>
  );
}
