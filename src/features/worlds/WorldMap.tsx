import { useRef, useState } from 'react';
import { Panel } from '../../components/Panel';
import type { LocalWorld } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { isolate } from '../mods/helpers';
import styles from './Worlds.module.css';
import { forgetMap } from './pictures';
import { useSaveMap } from './useSaveMap';

/**
 * A world on this computer seen from above, on its room's page (variant 3 of the Worlds
 * board). Nothing for a world never played, or with too little around its spawn.
 */
export function WorldMap({
  world,
  name,
  open = false,
}: {
  world: LocalWorld;
  name: string;
  /** The world is open for friends from here now. */
  open?: boolean;
}) {
  const t = strings.worlds.map;
  const box = useRef<HTMLDivElement>(null);
  // Drawn again once an opening ends: the world was played meanwhile.
  const [version, setVersion] = useState(0);
  const [wasOpen, setWasOpen] = useState(open);
  if (wasOpen !== open) {
    setWasOpen(open);
    if (!open) {
      forgetMap({ kind: 'world', world: world.id });
      setVersion((n) => n + 1);
    }
  }
  const map = useSaveMap({ kind: 'world', world: world.id }, box, world.played, version);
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
