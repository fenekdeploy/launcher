import { onPhone } from '../instances/onPhone';
import { MoreMenu } from '../../app/MoreMenu';
import { Loading } from '../../components/Loading';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { RefreshButton } from '../../components/RefreshButton';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Screen } from '../../components/Screen';
import { useFocusBack } from '../../components/useFocusBack';
import type { AppSnapshot, LocalWorld, WorldsImportable, WorldsRoom } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { markStep } from '../../lib/onboarding';
import { strings } from '../../lib/strings';
import { CreateWorld } from './CreateWorld';
import { Devices } from './Devices';
import { ImportWorld } from './ImportWorld';
import { JoinByCode } from './JoinByCode';
import { FriendsNow } from './FriendsNow';
import { RoomPage } from './RoomPage';
import { RoomRow } from './RoomRow';
import { SinglePlayerWorlds } from './SinglePlayerWorlds';
import { WaitingWorld } from './WaitingWorld';
import { WorldsActivity } from './WorldsActivity';
import { WorldsAd } from './WorldsAd';
import { WorldsSignedOut } from './WorldsSignedOut';
import { WorldsStatus } from './WorldsStatus';
import { WorldsWelcome } from './WorldsWelcome';
import { roomFailure, roomInstall } from './roomInstall';
import { useRoomActions } from './useRoomActions';
import { SoloBand } from './Solo';
import { ROOMS_EVERY_MS, roomsHere, useWorldsState, worldsErrorText } from './useWorlds';
import styles from './Worlds.module.css';

interface Props {
  snapshot: AppSnapshot;
  /** A room to show first, such as one joined from an invite in a chat. */
  initialRoom?: string | null;
  /** Opens Create a world again, with mods from this installation: the one made for it
   * after the dialog asked for one. */
  initialCreate?: { source: string | null } | null;
  /** "Invite friends" was pressed in the game's own menu: its window opens. */
  inviteAsked?: boolean;
  /** A new installation with a mod loader, or the catalog's modpacks, asked for from
   * Create a world; it comes back once one is ready. */
  onNeedMods?: ((way: 'create' | 'pack') => void) | undefined;
  /** The installations, to call friends into a single-player world. */
  onPickGame?: (() => void) | undefined;
}

type Dialog =
  | { kind: 'create'; source?: string | null }
  | { kind: 'code' | 'devices' }
  | { kind: 'import'; initial?: { instanceId: string; save: string } };

/**
 * Worlds with friends: the account's rooms, creating a world, joining
 * with an invite code, a room's page, and what this computer hosts or joins.
 */
export function WorldsView({
  snapshot,
  initialRoom = null,
  initialCreate = null,
  inviteAsked = false,
  onNeedMods,
  onPickGame,
}: Props) {
  const t = strings.worlds;
  const me = snapshot.account.launcherAccount.id;
  const signedIn = me !== null;
  const state = useWorldsState();
  const [rooms, setRooms] = useState<WorldsRoom[] | null>(null);
  const [local, setLocal] = useState<LocalWorld[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [saves, setSaves] = useState<WorldsImportable[] | null>(null);
  const [savesError, setSavesError] = useState<string | null>(null);
  const [room, setRoom] = useState<string | null>(initialRoom);
  /** The room opened to give its world to a friend. */
  const [handingOff, setHandingOff] = useState<string | null>(null);
  const [dialog, setDialog] = useState<Dialog | null>(
    initialCreate === null ? null : { kind: 'create', source: initialCreate.source },
  );
  // The room whose page was left: its Open takes the focus back in the list.
  const [cameFrom, setCameFrom] = useState<string | null>(null);
  /** Refresh was pressed this many times: the ad is asked again too. */
  const [refreshes, setRefreshes] = useState(0);
  const heading = useRef<HTMLHeadingElement>(null);
  const band = useRef<HTMLElement>(null);
  const { own, visit } = roomsHere(state);
  // The list or a room page takes the place of the button pressed: the title has the
  // focus. A room this computer starts, or stops, hands it to the band, or the title.
  useFocusBack(room, heading);
  useFocusBack([own, visit].join(':'), band, heading);

  const onLocal = (world: LocalWorld) => {
    setLocal((current) =>
      current.some((w) => w.id === world.id)
        ? current.map((w) => (w.id === world.id ? world : w))
        : [...current, world],
    );
  };
  // What was pressed for the rooms this computer is in goes on between the list and a
  // room's page: Play waiting for the mods, the mods question, what failed.
  const target = (id: string | null) => {
    const entry = rooms?.find((r) => r.id === id) ?? null;
    return {
      roomId: id ?? '',
      room: entry,
      local: local.find((w) => w.id === entry?.world) ?? null,
      instances: snapshot.instances,
      failure: id === null ? null : roomFailure(snapshot, id),
      onLocal,
    };
  };
  const ownActions = useRoomActions(target(own));
  const visitActions = useRoomActions(target(visit));
  const bandActions = { own: ownActions, visit: visitActions };
  const hosted = rooms?.find((r) => r.id === state.hosting?.room) ?? null;

  // Resolves once both answers are in (Refresh waits for it).
  const load = useCallback(async () => {
    const worlds = ipc
      .worldsLocal()
      .then(setLocal)
      .catch(() => undefined);
    const list = ipc
      .worldsRooms()
      .then((next) => {
        setRooms(next);
        setError(null);
      })
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
        setRooms((current) => current ?? []);
      });
    await Promise.all([worlds, list]);
  }, []);

  // Every installation's saves folder is read: on opening, on Refresh and after a
  // world was imported, never on the rooms' timer.
  const loadSaves = useCallback(async () => {
    await ipc
      .worldsImportable()
      .then((list) => {
        setSaves(Array.isArray(list) ? list : []);
        setSavesError(null);
      })
      .catch((e: unknown) => {
        setSavesError(worldsErrorText(e));
        setSaves((current) => current ?? []);
      });
  }, []);

  useEffect(() => {
    if (me !== null) void load();
  }, [me, load]);

  useEffect(() => {
    if (signedIn && room === null) void loadSaves();
  }, [signedIn, room, loadSaves]);

  // Friends' rooms open, close and fill meanwhile; pause while the window is hidden.
  useEffect(() => {
    if (!signedIn || room !== null) return undefined;
    const poll = () => {
      if (document.hidden) return;
      void ipc
        .worldsRooms()
        .then(setRooms)
        .catch(() => undefined);
    };
    const timer = window.setInterval(poll, ROOMS_EVERY_MS);
    const onVisibility = () => {
      if (!document.hidden) poll();
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [signedIn, room]);

  // A room opened or closed here shows in the list at once (skip the initial mount,
  // which the mount effect above already loads).
  const hostingRoom = state.hosting?.ended === null ? state.hosting.room : null;
  const lastHosting = useRef(hostingRoom);
  useEffect(() => {
    const prev = lastHosting.current;
    lastHosting.current = hostingRoom;
    if (signedIn && hostingRoom !== null && hostingRoom !== prev) void load();
  }, [signedIn, hostingRoom, load]);

  // A world played for the first time, restored, imported, handed off, or with its mods
  // updated or rolled back (that gets its room ready) shows at once.
  const handoffBusy =
    state.handoff != null && state.handoff.phase !== 'done' && state.handoff.phase !== 'failed';
  const busy = state.maintenance || state.preparing !== null || handoffBusy;
  const changing = useRef(busy);
  useEffect(() => {
    if (changing.current && !busy) {
      void load();
    }
    changing.current = busy;
  }, [busy, load]);

  // A world that waited for its mods is made: its room shows at once.
  const waiting = state.waiting ?? [];
  const waitingIds = waiting.map((w) => w.id).join(' ');
  // Whose each one is: with another account signed in, or none, the list goes unmade.
  const waited = useRef(new Map<string, string | null>());
  const dropped = useRef(new Set<string>());
  useEffect(() => {
    const now = waitingIds.split(' ').filter((id) => id !== '');
    const before = waited.current;
    const made = [...before].filter(
      ([id, owner]) => owner === me && !now.includes(id) && !dropped.current.has(id),
    );
    waited.current = new Map(now.map((id) => [id, before.get(id) ?? me]));
    if (made.length === 0) return;
    markStep('world');
    void load();
  }, [waitingIds, me, load]);

  if (!signedIn) return <WorldsSignedOut snapshot={snapshot} />;

  if (room !== null) {
    return (
      <RoomPage
        key={room}
        room={room}
        listed={rooms?.find((r) => r.id === room) ?? null}
        rooms={rooms ?? []}
        me={me}
        local={local}
        instances={snapshot.instances}
        install={roomInstall(snapshot, room)}
        failure={roomFailure(snapshot, room)}
        state={state}
        bandActions={bandActions}
        bandRef={band}
        headingRef={heading}
        onLocal={onLocal}
        onPickGame={onPickGame}
        handingOff={handingOff === room}
        onBack={() => {
          setHandingOff(null);
          setCameFrom(room);
          setRoom(null);
          void load();
        }}
        onLeft={() => {
          setCameFrom(null);
          setRoom(null);
          void load();
        }}
      />
    );
  }

  // No room yet: what worlds with friends are takes the rooms' place, with its own
  // Create and Join.
  const welcome = rooms !== null && rooms.length === 0 && error === null && waiting.length === 0;
  const openCreate = () => {
    setDialog({ kind: 'create' });
  };
  const openCode = () => {
    setDialog({ kind: 'code' });
  };

  const tools = (
    <div className={styles.actionTools}>
      {onPhone() ? (
        <MoreMenu
          label={strings.nav.more}
          ariaLabel={strings.nav.more}
          icon={<Icon name="more" />}
          caret={false}
          current={false}
          buttonClassName={styles.moreButton}
          entries={[
            {
              kind: 'item',
              key: 'devices',
              label: t.devices.open,
              onSelect: () => {
                setDialog({ kind: 'devices' });
              },
            },
          ]}
        />
      ) : (
        <>
          <Button
            onClick={() => {
              setDialog({ kind: 'import' });
            }}
          >
            <Icon name="import" size={18} />
            {t.import.open}
          </Button>
          <Button
            onClick={() => {
              setDialog({ kind: 'devices' });
            }}
          >
            <Icon name="server" size={18} />
            {t.devices.open}
          </Button>
        </>
      )}
      <RefreshButton
        label={t.refresh}
        iconOnly
        className={styles.iconOnly}
        onRefresh={() => {
          setRefreshes((count) => count + 1);
          return Promise.all([load(), loadSaves()]);
        }}
      />
    </div>
  );

  return (
    // A phone keeps ⋯ and refresh beside the title.
    <Screen title={t.title} headingRef={heading} actions={onPhone() ? tools : undefined}>
      {!(onPhone() && welcome) && (
        <div className={styles.actionRow}>
          {!welcome && (
            <>
              {!onPhone() && (
                <span className={styles.withTip}>
                  <Button variant="primary" onClick={openCreate}>
                    <Icon name="plus" size={18} />
                    {t.create}
                  </Button>
                  <HelpTip label={t.create}>{t.tip.mods}</HelpTip>
                </span>
              )}
              <Button variant={onPhone() ? 'primary' : 'secondary'} onClick={openCode}>
                <Icon name="key" size={18} />
                {t.joinByCode}
              </Button>
              {onPhone() && <HelpTip label={t.welcome.phoneSteps}>{t.tip.phone}</HelpTip>}
            </>
          )}
          {!onPhone() && tools}
        </div>
      )}
      <SoloBand state={state} instances={snapshot.instances} inviteAsked={inviteAsked} />
      <WorldsStatus state={state} rooms={rooms ?? []} actions={bandActions} bandRef={band} />
      <div className={styles.columns}>
        <div className={styles.column}>
          {welcome ? (
            <WorldsWelcome onCreate={openCreate} onCode={openCode} />
          ) : (
            <Panel
              title={t.rooms}
              level={3}
              count={rooms === null ? undefined : rooms.length + waiting.length}
            >
              {error !== null && <Notice tone="danger">{error}</Notice>}
              {rooms === null ? (
                <Loading label={t.loading} />
              ) : (
                rooms.length + waiting.length > 0 && (
                  <ul className={styles.roomList}>
                    {waiting.map((world) => (
                      <WaitingWorld
                        key={world.id}
                        world={world}
                        instance={snapshot.instances.find((i) => i.id === world.instanceId) ?? null}
                        running={snapshot.currentRun !== null}
                        onDrop={() => {
                          dropped.current.add(world.id);
                          void ipc.worldsWaitingDrop(world.id).catch(() => undefined);
                        }}
                      />
                    ))}
                    {rooms.map((item) => (
                      <RoomRow
                        key={item.id}
                        room={item}
                        local={local.find((w) => w.id === item.world) ?? null}
                        state={state}
                        active={item.id === own || item.id === visit}
                        hosted={hosted}
                        cameFrom={item.id === cameFrom}
                        failure={roomFailure(snapshot, item.id)}
                        onLocal={onLocal}
                        onOpen={() => {
                          setRoom(item.id);
                        }}
                        onPickGame={onPickGame}
                        onHandoff={() => {
                          setHandingOff(item.id);
                          setRoom(item.id);
                        }}
                      />
                    ))}
                  </ul>
                )
              )}
            </Panel>
          )}
          <FriendsNow
            rooms={rooms ?? []}
            onOpen={(id) => {
              setRoom(id);
            }}
          />
          <SinglePlayerWorlds
            sources={saves}
            error={savesError}
            onImport={(instanceId, save) => {
              setDialog({ kind: 'import', initial: { instanceId, save } });
            }}
          />
        </div>
        <div className={styles.column}>
          {rooms !== null && rooms.length > 0 && <WorldsActivity rooms={rooms} />}
          <WorldsAd snapshot={snapshot} refreshes={refreshes} />
        </div>
      </div>
      {dialog?.kind === 'create' && (
        <CreateWorld
          initialSource={dialog.source ?? null}
          onNeedMods={
            onNeedMods === undefined
              ? undefined
              : (way) => {
                  setDialog(null);
                  onNeedMods(way);
                }
          }
          onClose={() => {
            setDialog(null);
          }}
          onCreated={() => {
            setDialog(null);
            void load();
          }}
        />
      )}
      {dialog?.kind === 'import' && (
        <ImportWorld
          // A world chosen in the list comes with the list read already.
          known={dialog.initial === undefined || saves === null ? undefined : saves}
          initial={dialog.initial}
          onClose={() => {
            setDialog(null);
          }}
          onImported={(imported) => {
            setDialog(null);
            void load();
            if (imported !== null) setRoom(imported.id);
          }}
        />
      )}
      {dialog?.kind === 'devices' && (
        <Devices
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === 'code' && (
        <JoinByCode
          onClose={() => {
            setDialog(null);
          }}
          onJoined={(joined) => {
            setDialog(null);
            void load();
            setRoom(joined.id);
          }}
        />
      )}
    </Screen>
  );
}
