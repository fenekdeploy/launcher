import { useEffect, useId, useRef } from 'react';
import { Icon, type IconName } from '../../../components/Icon';
import { InstanceTile } from '../../../components/InstanceTile';
import { StatusBadge } from '../../../components/StatusBadge';
import type { AppSnapshot } from '../../../lib/contracts';
import { ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { healthTone } from '../../instances/healthTone';
import { gameLabel } from '../../instances/loaderLabel';
import { padModeState } from '../mode/padMode';
import styles from './BigScreen.module.css';
import { bigScreenOrder } from './order';

const t = strings.bigScreen;

/** The places the big screen leads to, each a screen of the launcher. */
export type BigPlace = 'servers' | 'mods' | 'worlds' | 'skins' | 'friends' | 'settings';

const PLACES: readonly { place: BigPlace; icon: IconName }[] = [
  { place: 'servers', icon: 'server' },
  { place: 'mods', icon: 'mods' },
  { place: 'worlds', icon: 'worlds' },
  { place: 'skins', icon: 'skins' },
  { place: 'friends', icon: 'friends' },
  { place: 'settings', icon: 'settings' },
];

interface BigScreenProps {
  snapshot: AppSnapshot;
  /** Plays an installation as the launch bar does: it becomes the chosen one first. */
  onPlay: (instanceId: string) => void;
  onNew: () => void;
  onOpen: (place: BigPlace) => void;
  onLeave: () => void;
}

/**
 * The big screen (stage 8): what a television or a Steam Deck in Steam's own
 * mode shows, with no rail and large tiles. The installations, played last first: A on
 * one plays it (its progress and errors show in the launch bar under it). Below, large
 * buttons to the other screens, and the way back to the usual view.
 */
export function BigScreen({ snapshot, onPlay, onNew, onOpen, onLeave }: BigScreenProps) {
  const title = useId();
  const list = useRef<HTMLUListElement>(null);
  const instances = bigScreenOrder(snapshot.instances);
  const chosen = snapshot.settings.selectedInstanceId;
  const playing = snapshot.currentRun?.endedAt === null ? snapshot.currentRun.instanceId : null;
  // The installation chosen as the screen opened.
  const opened = useRef(chosen);

  // That installation's tile has the focus first, shown as the pad shows it.
  useEffect(() => {
    const tiles = [...(list.current?.querySelectorAll<HTMLElement>('[data-tile]') ?? [])];
    const first = tiles.find((tile) => tile.dataset.tile === opened.current) ?? tiles[0];
    first?.focus({ preventScroll: true, focusVisible: padModeState().on });
    // Counted as `deck:big_screen`, nothing else with it.
    void ipc.statsPadPart('big_screen').catch(() => undefined);
  }, []);

  return (
    <section className={styles.screen} aria-labelledby={title} data-big-screen>
      <div className={styles.head}>
        <h2 id={title} className={styles.title}>
          {t.title}
        </h2>
        <button type="button" className={styles.leave} onClick={onLeave}>
          <Icon name="grid" size={18} />
          {t.leave}
        </button>
      </div>
      <ul ref={list} className={styles.tiles} aria-label={t.installations}>
        {instances.map((instance) => {
          const plays = playing === instance.id;
          return (
            <li key={instance.id}>
              <button
                type="button"
                className={styles.tile}
                data-tile={instance.id}
                aria-current={instance.id === chosen || undefined}
                onClick={() => {
                  onPlay(instance.id);
                }}
              >
                <InstanceTile id={instance.id} size={96} />
                <span className={styles.name} dir="auto">
                  {instance.displayName}
                </span>
                <span className={styles.game}>
                  <bdi>{gameLabel(instance)}</bdi>
                </span>
                <StatusBadge
                  tone={plays ? 'success' : healthTone[instance.health]}
                  label={
                    plays
                      ? t.playing
                      : instance.busy
                        ? strings.instances.busy
                        : strings.instances.health[instance.health]
                  }
                />
              </button>
            </li>
          );
        })}
        <li>
          <button type="button" className={[styles.tile, styles.add].join(' ')} onClick={onNew}>
            <span className={styles.plus} aria-hidden="true">
              <Icon name="plus" size={40} />
            </span>
            <span className={styles.name}>{t.newInstallation}</span>
          </button>
        </li>
      </ul>
      <nav className={styles.places} aria-label={t.places}>
        {PLACES.map(({ place, icon }) => (
          <button
            key={place}
            type="button"
            className={styles.place}
            onClick={() => {
              onOpen(place);
            }}
          >
            <Icon name={icon} size={28} />
            <span>{place === 'friends' ? t.friends : strings.nav[place]}</span>
          </button>
        ))}
      </nav>
    </section>
  );
}
