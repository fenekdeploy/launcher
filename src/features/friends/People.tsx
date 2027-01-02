import { Icon } from '../../components/Icon';
import { SkinHead } from '../../components/SkinHead';
import type { ChatRoom, FriendPerson, RoomMember } from '../../lib/contracts';
import styles from './Friends.module.css';
import { friendStatus, presenceText } from './useFriends';

/** A player's face by nick: the head the core cut from their skin, or the default face. */
export function PlayerHead({
  nick,
  heads,
  size = 32,
}: {
  nick: string;
  heads: ReadonlyMap<string, string>;
  size?: number;
}) {
  return <SkinHead texture={null} head={heads.get(nick) ?? null} size={size} />;
}

/** The face of the other one in a chat of two, or a group's tile. Decoration only: the
 * chat's name beside it says who. */
export function RoomAvatar({
  room,
  me,
  heads,
  size,
}: {
  room: ChatRoom;
  me: RoomMember | null;
  heads: ReadonlyMap<string, string>;
  size: number;
}) {
  if (room.kind === 'group') {
    return (
      <span
        className={styles.groupTile}
        style={{ inlineSize: size, blockSize: size }}
        aria-hidden="true"
      >
        <Icon name="users" size={Math.round(size * 0.56)} />
      </span>
    );
  }
  const other = room.members.find((m) => m.id !== me?.id);
  return other === undefined ? (
    <SkinHead texture={null} size={size} />
  ) : (
    <PlayerHead nick={other.nick} heads={heads} size={size} />
  );
}

/** A dot and "In Our base", "On server", "Minecraft 1.21.4", "Do not disturb", "Online" or "Offline". */
export function Presence({
  person,
  label,
}: {
  person: Pick<FriendPerson, 'online' | 'status' | 'playing' | 'activity'>;
  /** Optional explicit status text (e.g. "Invisible" for the player's own header pill). */
  label?: string;
}) {
  const status = friendStatus(person);
  return (
    <span
      className={styles.presence}
      data-online={status !== 'offline' ? 'true' : undefined}
      data-status={status}
    >
      <span className={styles.dot} aria-hidden="true" />
      <span className={styles.presenceText} dir="auto">
        {label ?? presenceText(person)}
      </span>
    </span>
  );
}
