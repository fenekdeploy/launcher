import { useEffect, useId, useRef } from 'react';
import { Button } from '../../components/Button';
import { Tag } from '../../components/Tag';
import { useFocusBack } from '../../components/useFocusBack';
import type { LocalWorld, WorldsRoom, WorldsState } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { isolate } from '../mods/helpers';
import { RoomMessages, RoomStartButtons } from './RoomActions';
import { RoomTile } from './RoomIcon';
import { useRoomActions } from './useRoomActions';
import { roomMods, roomOpen } from './useWorlds';
import styles from './Worlds.module.css';
import { gameVersionName } from '../../lib/format';

const t = strings.worlds;

/** A fact after the first in a line starts small ("On this computer" → "on this computer"). */
function lowerFirst(text: string): string {
  return text.charAt(0).toLocaleLowerCase() + text.slice(1);
}

interface Props {
  room: WorldsRoom;
  /** The room's world when it is kept on this computer. */
  local: LocalWorld | null;
  state: WorldsState;
  /** This computer gets ready, hosts or is a guest in this room: the band has its
   * buttons, the row only Open. */
  active: boolean;
  /** Its page was just left: Open takes the focus back. */
  cameFrom?: boolean;
  onLocal: (world: LocalWorld) => void;
  onOpen: () => void;
}

/** A room in the list: its name and facts, what can start it here, and Open. */
export function RoomRow({ room, local, state, active, cameFrom = false, onLocal, onOpen }: Props) {
  const actions = useRoomActions({ roomId: room.id, room, local, onLocal });
  const nameId = useId();
  const start = useRef<HTMLButtonElement>(null);
  const open = useRef<HTMLButtonElement>(null);
  // Accept the EULA goes with its answer: Open for friends takes the focus, or Open.
  useFocusBack(local?.eulaAccepted, start, open);
  useEffect(() => {
    if (cameFrom) open.current?.focus();
  }, [cameFrom]);
  const now = roomOpen(room, state);
  const mods = roomMods(room, local);
  const owner = room.role === 'owner';
  // The owner's own single-player game: open only while they play it.
  const single = room.kind === 'single';
  return (
    <li className={styles.roomRow}>
      <RoomTile room={room} className={styles.roomTile} />
      <div className={styles.rowLine}>
        <span id={nameId} className={styles.rowName} dir="auto">
          {room.name}
        </span>
        <Tag tone={now.open ? 'success' : now.restarting ? 'warning' : 'outline'}>
          {now.open
            ? single && !owner
              ? t.solo.openWhile({ owner: isolate(room.ownerNick) })
              : t.openNow({ online: now.online, max: room.maxPlayers })
            : now.restarting
              ? t.restartingNow
              : now.sleeping
                ? t.sleepingNow
                : t.closedNow}
        </Tag>
      </div>
      {/* One quiet line of facts; only
          whether it is open stays a tag. */}
      <span className={styles.rowMeta}>
        {[
          t.roomMeta({
            owner: isolate(room.ownerNick),
            version: gameVersionName(room.minecraft),
            members: room.members,
          }),
          mods === null ? null : t.modsCount({ count: mods }),
          single ? t.solo.tag : null,
          owner && !single ? (local === null ? t.keptElsewhere : t.keptHere) : null,
        ]
          .filter((fact) => fact !== null)
          .map((fact, i) => (i === 0 ? fact : lowerFirst(fact)))
          .join(' · ')}
      </span>
      <div className={styles.rowActions}>
        {!active && (
          <RoomStartButtons
            actions={actions}
            room={room}
            local={local}
            state={state}
            size="small"
            startRef={start}
          />
        )}
        {/* "Open", with the room's name read after it. */}
        <Button ref={open} size="small" aria-describedby={nameId} onClick={onOpen}>
          {t.details}
        </Button>
      </div>
      {!active && owner && local !== null && !local.eulaAccepted && (
        <p className={styles.rowNote}>{t.eulaNeeded}</p>
      )}
      {!active && (actions.note !== null || actions.error !== null) && (
        <div className={styles.rowWide}>
          <RoomMessages actions={actions} />
        </div>
      )}
    </li>
  );
}
