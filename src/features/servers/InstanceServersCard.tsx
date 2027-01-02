import { ErrorLine } from '../../components/ErrorLine';
import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { StateDot } from '../../components/StateDot';
import forms from '../../components/forms.module.css';
import type {
  AppSnapshot,
  GameServer,
  GameServerStatus,
  GameServersPayload,
  InstanceSummary,
} from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { shownServerAddress } from '../../lib/serverAddress';
import { strings } from '../../lib/strings';
import { HelpTip } from '../../components/HelpTip';
import { onPhone } from '../instances/onPhone';
import cards from '../instances/InfoCard.module.css';
import { useServerPlay } from '../feed/useServerPlay';
import { GameAddForm, Grip, type RowDrag } from './GameServerParts';
import {
  NAME_MAX,
  gameIcon,
  gameKey,
  gameName,
  useGameStatuses,
  type GameEdit,
} from './gameServers';
import { ServerIcon } from './ServerIcon';
import styles from './InstanceServers.module.css';

const phone = onPhone();

const t = strings.servers;
const s = strings.feed.serverAd;

/** The most servers shown, as the core keeps. */
const MAX_SHOWN = 500;

type Loaded =
  | { state: 'loading' }
  | { state: 'failed' }
  | { state: 'ready'; own: boolean; running: boolean; servers: readonly GameServer[] };

/** The core's answer, or null when it is not one. */
function sound(raw: unknown): Extract<Loaded, { state: 'ready' }> & { full: boolean } {
  const view = (raw ?? {}) as Record<string, unknown>;
  const list = Array.isArray(view.servers) ? (view.servers as unknown[]) : [];
  const servers: GameServer[] = [];
  for (const one of list.slice(0, MAX_SHOWN)) {
    const { name, address, icon } = (one ?? {}) as Record<string, unknown>;
    if (typeof name !== 'string' || typeof address !== 'string' || address.length > 512) continue;
    servers.push(typeof icon === 'string' ? { name, address, icon } : { name, address });
  }
  return {
    state: 'ready',
    own: view.own === true,
    running: view.running === true,
    servers,
    full: view.full === true,
  };
}

function shownName(server: GameServer): string {
  const name = gameName(server.name);
  return name === '' ? t.gameDefaultName : name;
}

function Online({ status }: { status: GameServerStatus | undefined }) {
  if (status === undefined) return null;
  if (status.state === 'down') return <StateDot tone="neutral" label={s.downShort} />;
  if (status.state === 'unknown' || status.online === undefined)
    return <span title={status.state === 'unknown' ? t.gameUnknown : undefined}>—</span>;
  return <StateDot tone="success" label={s.players({ online: status.online })} />;
}

/**
 * "Servers" on the page of an installation that keeps its own server list
 * (stage 5): its `servers.dat` as the game's menu shows it, to rename, remove, reorder,
 * add to and play. Changed only while its game does not run.
 */
export function InstanceServersCard({
  instance,
  snapshot,
}: {
  instance: InstanceSummary;
  snapshot: AppSnapshot;
}) {
  const id = instance.id;
  const [loaded, setLoaded] = useState<Loaded>({ state: 'loading' });
  const [adding, setAdding] = useState(false);
  const [naming, setNaming] = useState<{ row: number; name: string } | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [drag, setDrag] = useState<{ key: string; over: number } | null>(null);
  const rows = useRef(new Map<string, HTMLLIElement>());
  const changes = useRef(0);
  const play = useServerPlay(snapshot);
  const runningHere = snapshot.currentRun?.instanceId === id;
  const choice = snapshot.settings.gameSettings;
  const shared = choice.on && choice.servers;

  useEffect(() => {
    let live = true;
    const at = changes.current;
    ipc.instanceServers(id).then(
      (raw) => {
        if (live && at === changes.current) setLoaded(sound(raw));
      },
      () => {
        if (live) setLoaded({ state: 'failed' });
      },
    );
    return () => {
      live = false;
    };
  }, [id, instance.ownGameSettings, runningHere, shared]);

  const servers = loaded.state === 'ready' ? loaded.servers : [];
  const statuses = useGameStatuses(
    loaded.state === 'ready' && loaded.own ? servers.map((one) => one.address) : [],
    id,
  );
  if (loaded.state === 'loading' || (loaded.state === 'ready' && !loaded.own)) return null;

  const locked = loaded.state === 'ready' && (loaded.running || runningHere);
  const edit = async (change: GameServersPayload, early?: GameServer[]): Promise<GameEdit> => {
    changes.current += 1;
    const at = changes.current;
    const before = servers;
    setFailed(null);
    if (early !== undefined && loaded.state === 'ready') setLoaded({ ...loaded, servers: early });
    try {
      const view = sound(await ipc.editInstanceServers(id, change));
      if (at === changes.current) setLoaded(view);
      if (view.full) return 'full';
      return 'changed';
    } catch (error) {
      if (at === changes.current && loaded.state === 'ready')
        setLoaded({ ...loaded, servers: before });
      setFailed(describeIpcError(error));
      return 'failed';
    }
  };
  const move = (from: number, to: number) => {
    const address = servers[from]?.address;
    if (locked || address === undefined || to < 0 || to >= servers.length || to === from) return;
    const early = [...servers];
    const [moved] = early.splice(from, 1);
    if (moved !== undefined) early.splice(to, 0, moved);
    void edit({ move: { address, to }, row: from }, early);
  };
  const dropAt = (clientY: number): number | null => {
    let over: number | null = null;
    servers.forEach((one, index) => {
      const box = rows.current.get(gameKey(one.address))?.getBoundingClientRect();
      if (box === undefined) return;
      if (over === null || clientY >= box.top + box.height / 2) over = index;
    });
    return over;
  };
  const dragOf = (key: string, index: number): RowDrag | undefined => {
    if (drag === null) return undefined;
    if (key === drag.key) return 'moving';
    const from = servers.findIndex((one) => gameKey(one.address) === drag.key);
    if (index !== drag.over) return undefined;
    return index < from ? 'before' : 'after';
  };

  return (
    <section className={cards.card} aria-label={t.instTitle}>
      <div className={cards.head}>
        <span className={cards.icon} aria-hidden="true">
          <Icon name="server" size={18} />
        </span>
        <span className={cards.title}>
          <strong className={styles.titleLine}>
            {t.instTitle}
            <HelpTip label={t.instTitle}>{t.instIntro}</HelpTip>
          </strong>
        </span>
        {loaded.state === 'ready' && !adding && (
          <Button
            size="small"
            variant="secondary"
            disabled={locked}
            className={phone ? styles.addSquare : undefined}
            aria-label={phone ? t.gameAdd : undefined}
            title={phone ? t.gameAdd : undefined}
            onClick={() => {
              setAdding(true);
            }}
          >
            <Icon name="plus" size={phone ? 18 : 16} />
            {!phone && t.gameAdd}
          </Button>
        )}
      </div>
      {loaded.state === 'failed' && <ErrorLine className={styles.error}>{t.instUnread}</ErrorLine>}
      {locked && <p className={cards.muted}>{t.instRunning}</p>}
      {adding && !locked && (
        <GameAddForm
          note={t.instAddNote}
          onAdd={(name, address) => edit({ add: { name, address } })}
          onDone={() => {
            setAdding(false);
          }}
          onCancel={() => {
            setAdding(false);
          }}
        />
      )}
      {loaded.state === 'ready' && servers.length === 0 && !adding && (
        <p className={cards.muted}>{t.instEmpty}</p>
      )}
      {servers.length > 0 && (
        <ul
          className={styles.rows}
          aria-label={t.instList}
          data-pad-move={(servers.length > 1 && !locked) || undefined}
        >
          {servers.map((server, index) => {
            // One address can be listed twice: each row keeps its own key.
            const same = servers
              .slice(0, index)
              .filter((one) => gameKey(one.address) === gameKey(server.address)).length;
            const key =
              same === 0 ? gameKey(server.address) : `${gameKey(server.address)}#${String(same)}`;
            const name = shownName(server);
            const playKey = `own:${id}:${key}`;
            const view = play.view(playKey, '');
            const onKey = (event: KeyboardEvent<HTMLLIElement>) => {
              if (!event.altKey || (event.key !== 'ArrowUp' && event.key !== 'ArrowDown')) return;
              event.preventDefault();
              move(index, index + (event.key === 'ArrowUp' ? -1 : 1));
            };
            return (
              <li
                key={key}
                ref={(element) => {
                  if (element === null) rows.current.delete(key);
                  else rows.current.set(key, element);
                }}
                className={styles.row}
                data-drag={dragOf(key, index)}
                onKeyDown={onKey}
              >
                {servers.length > 1 && !locked ? (
                  <Grip
                    onPointerDown={(event) => {
                      if (event.button !== 0) return;
                      event.preventDefault();
                      const target = event.currentTarget;
                      target.setPointerCapture(event.pointerId);
                      setDrag({ key, over: index });
                      const onMove = (moved: globalThis.PointerEvent) => {
                        const over = dropAt(moved.clientY);
                        if (over !== null) setDrag({ key, over });
                      };
                      const onEnd = (ended: globalThis.PointerEvent) => {
                        target.removeEventListener('pointermove', onMove);
                        target.removeEventListener('pointerup', onEnd);
                        target.removeEventListener('pointercancel', onEnd);
                        setDrag(null);
                        if (ended.type !== 'pointerup') return;
                        const over = dropAt(ended.clientY);
                        if (over !== null) move(index, over);
                      };
                      target.addEventListener('pointermove', onMove);
                      target.addEventListener('pointerup', onEnd);
                      target.addEventListener('pointercancel', onEnd);
                    }}
                  />
                ) : (
                  <span />
                )}
                <ServerIcon name={name} icon={gameIcon(server)} size="small" />
                {naming?.row === index ? (
                  <form
                    className={styles.rename}
                    onSubmit={(event) => {
                      event.preventDefault();
                      const wanted = naming.name;
                      setNaming(null);
                      void edit({
                        rename: { address: server.address, name: wanted.slice(0, NAME_MAX * 2) },
                        row: index,
                      });
                    }}
                  >
                    <input
                      className={forms.input}
                      dir="auto"
                      value={naming.name}
                      maxLength={NAME_MAX}
                      aria-label={t.gameRenameName}
                      autoComplete="off"
                      autoFocus
                      onChange={(event) => {
                        setNaming({ row: index, name: event.target.value });
                      }}
                      onKeyDown={(event) => {
                        if (event.key === 'Escape') {
                          event.preventDefault();
                          event.stopPropagation();
                          setNaming(null);
                        }
                      }}
                    />
                    <Button type="submit" size="small" variant="primary">
                      {t.gameRenameSave}
                    </Button>
                    <Button
                      type="button"
                      size="small"
                      variant="secondary"
                      onClick={() => {
                        setNaming(null);
                      }}
                    >
                      {t.gameCancel}
                    </Button>
                  </form>
                ) : (
                  <span className={styles.name}>
                    <bdi>{name}</bdi>
                    <span className={styles.address} dir="ltr">
                      {shownServerAddress(server.address)}
                    </span>
                  </span>
                )}
                {naming?.row !== index && (
                  <>
                    <span className={styles.status}>
                      <Online status={statuses.get(key)} />
                    </span>
                    <span className={styles.actions}>
                      <Button
                        size="small"
                        variant="ghost"
                        aria-label={`${t.gameRename}: ${name}`}
                        title={t.gameRename}
                        disabled={locked}
                        onClick={() => {
                          setNaming({
                            row: index,
                            name: gameName(server.name) === '' ? '' : name,
                          });
                        }}
                      >
                        <Icon name="edit" size={16} />
                      </Button>
                      <Button
                        size="small"
                        variant="ghost"
                        aria-label={`${t.instRemove}: ${name}`}
                        title={t.instRemove}
                        disabled={locked}
                        onClick={() => {
                          void edit({ remove: server.address, row: index });
                        }}
                      >
                        <Icon name="trash" size={16} />
                      </Button>
                      <Button
                        size="small"
                        variant="secondary"
                        aria-label={`${view.label}: ${name}`}
                        disabled={view.blocked || instance.health !== 'ready'}
                        onClick={() => {
                          void play.playIn(
                            { key: playKey, address: server.address, licensed: null, ad: null },
                            id,
                          );
                        }}
                      >
                        <Icon name="play" size={16} />
                        {view.label}
                      </Button>
                    </span>
                  </>
                )}
                {view.error !== null && (
                  <ErrorLine className={styles.error}>{view.error}</ErrorLine>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {servers.length > 1 && !locked && <p className={cards.muted}>{t.gameMoveHint}</p>}
      {failed !== null && <ErrorLine className={styles.error}>{failed}</ErrorLine>}
    </section>
  );
}
