import { onPhone } from '../../lib/phone';
import { useEffect, useId, useRef } from 'react';
import { Button } from '../../components/Button';
import { useFocusBack } from '../../components/useFocusBack';
import type { LocalWorld, OperationResult, WorldsRoom, WorldsState } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { isolate } from '../mods/helpers';
import { RoomMessages, RoomStartButtons } from './RoomActions';
import { RoomTile } from './RoomIcon';
import { RoomState } from './RoomState';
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
  /** The room this computer hosts. */
  hosted: WorldsRoom | null;
  /** This computer gets ready, hosts or is a guest in this room: the band has its
   * buttons, the row only Open. */
  active: boolean;
  /** Its page was just left: Open takes the focus back. */
  cameFrom?: boolean;
  /** How the room's installation failed to install last. */
  failure?: OperationResult | null;
  onLocal: (world: LocalWorld) => void;
  onOpen: () => void;
  onPickGame?: (() => void) | undefined;
  /** Opens the room's page with the choice of who takes the world. */
  onHandoff: () => void;
}

/** A room in the list: its name and facts, what can start it here, and Open. */
export function RoomRow({
  room,
  local,
  state,
  active,
  hosted,
  cameFrom = false,
  failure = null,
  onLocal,
  onOpen,
  onPickGame,
  onHandoff,
}: Props) {
  const actions = useRoomActions({ roomId: room.id, room, local, failure, onLocal });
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
        <RoomState
          now={now}
          max={room.maxPlayers}
          openWords={
            single && !owner ? t.solo.openWhile({ owner: isolate(room.ownerNick) }) : undefined
          }
        />
      </div>
      {/* One quiet line of facts; whether
          it is open stays beside the name. */}
      <span className={styles.rowMeta}>
        {[
          t.roomMeta({
            owner: isolate(room.ownerNick),
            version: gameVersionName(room.minecraft),
            members: room.members,
          }),
          mods === null ? null : t.modsCount({ count: mods }),
          single ? t.solo.tag : null,
          owner && !single
            ? local === null
              ? t.keptElsewhere
              : onPhone()
                ? t.keptOnPhone
                : t.keptHere
            : null,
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
            hosted={hosted}
            size="small"
            startRef={start}
            onPickGame={onPickGame}
            onHandoff={room.members > 1 ? onHandoff : undefined}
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
