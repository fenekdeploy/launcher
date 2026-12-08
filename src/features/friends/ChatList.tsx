import type { ChatRoom, FriendsView } from '../../lib/contracts';
import { NickBadges } from '../achievements/NickBadges';
import { Icon } from '../../components/Icon';
import { strings } from '../../lib/strings';
import { isoTime, listTime } from './chatTime';
import styles from './Friends.module.css';
import { RoomAvatar } from './People';
import { InVoice } from '../voice/CallParts';
import { useVoice } from '../voice/useVoice';
import { matches } from './search';
import { isRoomMuted, previewText, roomTitle } from './useFriends';

const t = strings.friends;

/**
 * The chats beside the conversation: each with a face or a group tile, its name, when
 * the last message came and what it said; unread chats first, under their own label.
 */
export function ChatList({
  view,
  heads,
  chosen,
  query = '',
  onOpen,
}: {
  view: FriendsView;
  heads: ReadonlyMap<string, string>;
  /** The chat open in the conversation pane. */
  chosen: string | null;
  /** What the search above the list holds: only chats whose name has it. */
  query?: string;
  onOpen: (room: string) => void;
}) {
  const { calls } = useVoice();
  // With no chats (or none found) the sheet says so beside the list.
  const rooms = view.rooms.filter((r) => matches(roomTitle(r, view.me), query));
  if (rooms.length === 0) return null;
  const unread = rooms.filter((r) => r.unread > 0);
  const read = rooms.filter((r) => r.unread === 0);
  const list = (rooms: ChatRoom[]) => (
    <ul className={styles.rooms}>
      {rooms.map((room) => {
        const preview = previewText(room, view.me);
        const voice = room.kind === 'group' ? calls.get(room.id) : undefined;
        const muted = isRoomMuted(room);
        return (
          <li key={room.id}>
            <button
              type="button"
              className={styles.roomRow}
              aria-current={room.id === chosen ? 'true' : undefined}
              data-unread={room.unread > 0 ? 'true' : undefined}
              onClick={() => {
                onOpen(room.id);
              }}
            >
              <RoomAvatar room={room} me={view.me} heads={heads} size={32} />
              <span className={styles.roomText}>
                <span className={styles.roomLine}>
                  <span className={styles.roomName} dir="auto">
                    {roomTitle(room, view.me)}
                    {room.kind === 'direct' && (
                      <NickBadges
                        badges={
                          view.friends.find((f) =>
                            room.members.some((m) => m.id === f.id && m.id !== view.me?.id),
                          )?.badges
                        }
                      />
                    )}
                    {muted && (
                      <span
                        className={styles.mutedBell}
                        title={t.actions.roomMuted}
                        aria-label={t.actions.roomMuted}
                      >
                        <Icon name="bellOff" size={12} />
                      </span>
                    )}
                  </span>
                  {room.last !== null && (
                    <time className={styles.roomTime} dateTime={isoTime(room.last.created)}>
                      {listTime(room.last.created)}
                    </time>
                  )}
                </span>
                <span className={styles.roomLine}>
                  <span className={styles.preview} dir="auto">
                    {preview}
                  </span>
                  {voice !== undefined && <InVoice count={voice.seats.length} />}
                  {room.unread > 0 && (
                    <span
                      className={styles.count}
                      data-muted={muted ? 'true' : undefined}
                      aria-label={t.unread({ count: room.unread })}
                    >
                      {room.unread > 99 ? '99+' : room.unread}
                    </span>
                  )}
                </span>
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
  if (unread.length === 0) return list(read);
  return (
    <>
      <h3 className={styles.listLabel}>{t.unreadSection}</h3>
      {list(unread)}
      {read.length > 0 && (
        <>
          <h3 className={styles.listLabel}>{t.readSection}</h3>
          {list(read)}
        </>
      )}
    </>
  );
}
