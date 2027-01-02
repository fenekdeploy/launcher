import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import type { InstanceSummary, WorldsWaiting } from '../../lib/contracts';
import { gameVersionName } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { isolate } from '../mods/helpers';
import { ModNames } from './MissingMods';
import { modOfJar, showMods } from './modOfJar';
import { RoomTile } from './RoomIcon';
import { worldsErrorText } from './useWorlds';
import styles from './Worlds.module.css';

/**
 * A new world in the list of rooms that waits for its mods: what it waits for,
 * and Cancel; or why it was not made, with the way to play together all the same.
 */
export function WaitingWorld({
  world,
  instance,
  running,
  onDrop,
}: {
  world: WorldsWaiting;
  /** The installation whose mods it takes. */
  instance: InstanceSummary | null;
  /** A game runs now. */
  running: boolean;
  onDrop: () => void;
}) {
  const t = strings.worlds.waiting;
  const play = useCommand((requestId: string, id: string) => ipc.launchGame(id, requestId));
  const pass = useCommand((_requestId: string, id: string) => ipc.worldsPassMods(id));
  const { mods, failed } = world;
  const lost = mods.filter((m) => m.state === 'not_found');
  // Those the catalog does not take, once passed, friends install themselves.
  const toPass = lost.filter((m) => !m.passed);
  const refused = mods.filter((m) => m.state === 'refused');
  const still = mods.some((m) => m.state === 'searching' || m.state === 'checking');
  // One that is nowhere ends the wait at once: the world cannot be made without it.
  const missing = lost.length > 0;
  const stopped = missing || refused.length > 0 || failed !== null;
  const only = mods.length === 1 ? mods[0] : undefined;
  const named = refused.length > 0 ? refused : toPass.length > 0 ? toPass : lost;
  const namedOne = named.length === 1 ? named[0] : undefined;
  const offered = failed === null && refused.length === 0 && toPass.length > 0;
  const slow = world.slow && !stopped && still;
  // Playing together without the world is offered only where no reason forbids those mods.
  const canOpen =
    failed === null &&
    refused.length === 0 &&
    !offered &&
    (missing || slow) &&
    instance?.health === 'ready';
  const words =
    refused.length > 0
      ? { one: t.refusedOne, many: t.refusedMany }
      : offered
        ? { one: t.passOne, many: t.passMany }
        : { one: t.missingOne, many: t.missingMany };
  return (
    <li className={styles.roomRow}>
      <RoomTile
        room={{ id: world.id, minecraft: instance?.versionId ?? '', icon: null }}
        className={styles.roomTile}
      />
      <div className={styles.rowLine}>
        <span className={styles.rowName} dir="auto">
          {world.name}
        </span>
      </div>
      <span className={styles.rowMeta}>
        {[
          instance === null ? null : `Minecraft ${gameVersionName(instance.versionId)}`,
          stopped
            ? t.notMade
            : only !== undefined && still
              ? t.metaOne({ mod: isolate(modOfJar(only.name)) })
              : t.metaMany({
                  ready: mods.filter((m) => m.state === 'ready').length,
                  total: mods.length,
                }),
        ]
          .filter((fact) => fact !== null)
          .join(' · ')}
      </span>
      <p className={styles.rowNote} role="status">
        {failed !== null ? (
          worldsErrorText(failed)
        ) : stopped ? (
          namedOne !== undefined ? (
            words.one({ mod: isolate(modOfJar(namedOne.name)) })
          ) : (
            <>
              <ModNames mods={named} instanceId={world.instanceId} />
              <br />
              {words.many}
            </>
          )
        ) : world.blocked ? (
          t.busy
        ) : (
          <>
            {only === undefined && still && (
              <>
                <ModNames mods={mods} instanceId={world.instanceId} />
                <br />
              </>
            )}
            {slow
              ? t.slow({ count: mods.length })
              : mods.some((m) => m.passed && m.state === 'checking')
                ? t.passed({ count: mods.length })
                : t.note({ count: mods.length })}
          </>
        )}
      </p>
      <div className={styles.rowActions}>
        {offered && (
          <Button
            size="small"
            aria-disabled={pass.pending || undefined}
            onClick={() => {
              if (!pass.pending) void pass.run(world.id);
            }}
          >
            {t.pass({ count: toPass.length })}
          </Button>
        )}
        {failed === null && refused.length > 0 && (
          <Button
            size="small"
            onClick={() => {
              showMods(world.instanceId);
            }}
          >
            {strings.worlds.solo.showFiles}
          </Button>
        )}
        {canOpen && (
          <Button
            size="small"
            aria-disabled={running || play.pending || undefined}
            onClick={() => {
              if (!running && !play.pending) void play.run(instance.id);
            }}
          >
            {t.play}
          </Button>
        )}
        <Button
          size="small"
          variant={stopped && failed === null ? 'ghost' : 'secondary'}
          onClick={onDrop}
        >
          {stopped ? t.remove : t.stop}
        </Button>
      </div>
      {(pass.error ?? play.error) !== null && (
        <div className={styles.rowWide}>
          <Notice tone="danger">{pass.error ?? play.error}</Notice>
        </div>
      )}
    </li>
  );
}
