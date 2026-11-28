import { useRef } from 'react';
import { Panel } from '../../components/Panel';
import type { LocalWorld } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { isolate } from '../mods/helpers';
import styles from './Worlds.module.css';
import { useSaveMap } from './useSaveMap';

/**
 * A world on this computer seen from above, on its room's page (variant 3 of the Worlds
 * board). Nothing for a world never played, or with too little around its spawn.
 */
export function WorldMap({ world, name }: { world: LocalWorld; name: string }) {
  const t = strings.worlds.map;
  const box = useRef<HTMLDivElement>(null);
  const map = useSaveMap({ kind: 'world', world: world.id }, box);
  if (!world.played || map === null) return null;
  return (
    <Panel title={t.title} level={3}>
      <div ref={box} className={styles.mapBox}>
        {map !== undefined && (
          <img className={styles.mapPicture} src={map} alt={t.alt({ name: isolate(name) })} />
        )}
      </div>
      <p className={styles.muted}>{t.hint}</p>
    </Panel>
  );
}
