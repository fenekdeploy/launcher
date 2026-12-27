import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../components/Button';
import { Choice } from '../components/Choice';
import { Dialog } from '../components/Dialog';
import { Icon, type IconName } from '../components/Icon';
import { Notice } from '../components/Notice';
import { SkinHead } from '../components/SkinHead';
import { Tag } from '../components/Tag';
import type { SettingsView, WorldsRoom } from '../lib/contracts';
import { describeIpcError, ipc, onCloseRequested } from '../lib/ipc';
import { strings } from '../lib/strings';
import { RoomTile } from '../features/worlds/RoomIcon';
import styles from './CloseDialog.module.css';

const t = strings.quit;

/**
 * Remembers the answer when the settings can be written; when they cannot (a folder
 * without access, a newer launcher's file), the answer still happens, only unremembered.
 */
function remembered(patch: Parameters<typeof ipc.setAppSettings>[0]): Promise<unknown> {
  return ipc.setAppSettings(patch).catch(() => undefined);
}

/** The world open to friends from this computer, as the dialog shows it. */
interface OpenWorld {
  room: WorldsRoom | null;
  /** Who plays now, the host left out. */
  guests: string[];
  online: number;
}

interface CloseDialogProps {
  settings: Pick<SettingsView, 'tray'> | null;
  macos: boolean;
}

/**
 * What closing the window does:
 * the first time, what keeps working in the background with one large «Keep»; with a
 * world open to friends, the world and who plays in it, and «Keep the world open».
 * Leaving stays one quiet link.
 */
export function CloseDialog({ settings, macos }: CloseDialogProps) {
  const [asking, setAsking] = useState<'first' | 'world' | null>(null);
  const [world, setWorld] = useState<OpenWorld | null>(null);
  const [remember, setRemember] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const keepRef = useRef<HTMLButtonElement>(null);
  const bodyId = useId();

  useEffect(
    () =>
      onCloseRequested((hosting) => {
        setError(null);
        setBusy(false);
        setRemember(false);
        setAsking(hosting ? 'world' : 'first');
        if (!hosting) return;
        setWorld(null);
        void Promise.all([ipc.worldsState(), ipc.worldsRooms().catch(() => [])])
          .then(([state, rooms]) => {
            const hosted = state.hosting;
            if (hosted === null) return;
            const room = rooms.find((r) => r.id === hosted.room) ?? null;
            const owner = room?.ownerNick ?? null;
            setWorld({
              room,
              guests: hosted.players.filter((nick) => nick !== owner),
              online: hosted.players.length,
            });
          })
          .catch(() => undefined);
      }),
    [],
  );

  if (asking === null) return null;
  const close = () => {
    setAsking(null);
  };
  const run = (work: () => Promise<unknown>) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    work()
      .then(close)
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setBusy(false);
      });
  };
  const keep = () => {
    run(async () => {
      if (asking === 'first') await remembered({ closeWindow: 'tray' });
      else if (remember) await remembered({ askWhenHosting: false });
      await ipc.windowToBackground();
    });
  };
  const leave = () => {
    run(async () => {
      if (asking === 'first') {
        await remembered({ closeWindow: 'quit' });
        await ipc.requestQuit('quit');
      } else {
        await ipc.requestQuit('stop_and_quit');
      }
    });
  };

  const tray = settings?.tray !== false;
  const hint =
    asking === 'first'
      ? t.closeHint
      : !tray
        ? t.hostingHintHidden
        : macos
          ? t.hostingHintMac
          : t.hostingHint;

  return (
    <Dialog
      title={asking === 'first' ? t.closeTitle : t.hostingTitle}
      describedBy={bodyId}
      initialFocus={keepRef}
      closable={!busy}
      onClose={close}
    >
      <div id={bodyId} className={styles.body}>
        {asking === 'first' ? <Stays macos={macos} /> : <WorldCard world={world} />}
        <p className={styles.hint}>{hint}</p>
        {asking === 'world' && (
          <Choice
            type="checkbox"
            title={t.hostingRemember}
            checked={remember}
            disabled={busy}
            onChange={(event) => {
              setRemember(event.target.checked);
            }}
          />
        )}
      </div>
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={styles.actions}>
        <Button
          ref={keepRef}
          variant="primary"
          size="large"
          aria-busy={busy || undefined}
          disabled={busy}
          onClick={keep}
        >
          {asking === 'first' ? t.closeKeep : t.hostingKeep}
        </Button>
        <Button variant="ghost" size="small" disabled={busy} onClick={leave}>
          {asking === 'first' ? t.closeQuit : t.hostingStop}
        </Button>
      </div>
    </Dialog>
  );
}

/** What keeps working while the launcher is in the background. */
function Stays({ macos }: { macos: boolean }) {
  const items: [IconName, string][] = [
    ['chat', t.closeChats],
    ['users', t.closeRequests],
    ['worlds', t.closeWorlds],
    ['bell', macos ? t.closeTrayMac : t.closeTray],
  ];
  return (
    <div className={styles.stays}>
      <p className={styles.staysTitle}>{t.closeStays}</p>
      <ul className={styles.list}>
        {items.map(([icon, text]) => (
          <li key={icon}>
            <span className={styles.icon}>
              <Icon name={icon} size={18} />
            </span>
            {text}
          </li>
        ))}
      </ul>
    </div>
  );
}

/** The world open to friends: its picture, name, players and who they are. */
function WorldCard({ world }: { world: OpenWorld | null }) {
  const room = world?.room ?? null;
  return (
    <div className={styles.world}>
      <div className={styles.worldHead}>
        {room !== null && <RoomTile room={room} size={40} />}
        <div className={styles.worldName}>
          {room !== null && (
            <strong>
              <bdi>{room.name}</bdi>
            </strong>
          )}
          {world !== null && room !== null && (
            <span>
              <Tag tone="success">
                {strings.worlds.openNow({ online: world.online, max: room.maxPlayers })}
              </Tag>
            </span>
          )}
        </div>
      </div>
      {world !== null &&
        (world.guests.length === 0 ? (
          <p className={styles.hint}>{t.hostingNobody}</p>
        ) : (
          <div className={styles.players}>
            <span className={styles.hint}>{t.hostingPlaying}</span>
            {world.guests.slice(0, 8).map((nick) => (
              <span key={nick} className={styles.player}>
                <SkinHead texture={null} size={20} />
                <bdi>{nick}</bdi>
              </span>
            ))}
          </div>
        ))}
    </div>
  );
}
