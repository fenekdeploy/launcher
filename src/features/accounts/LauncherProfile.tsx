import { useId, useMemo } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { SkinHead } from '../../components/SkinHead';
import type { Closet, FriendPerson, WornTexture } from '../../lib/contracts';
import { numberLocale, strings } from '../../lib/strings';
import { showFriends } from '../friends/showChat';
import { presenceText } from '../friends/useFriends';
import { SkinPreview } from '../skins/SkinPreview';
import { plainSkin } from '../skins/textures';
import { usePlayerHeads } from '../skins/usePlayerHeads';
import styles from './Accounts.module.css';
import { useProfileRooms } from './useProfile';

const h = strings.accounts.hero;
/** Friends listed as online at most; the rest are a press away. */
const ONLINE_SHOWN = 4;

const count = (n: number) => n.toLocaleString(numberLocale());

/** The account's figure: its worn skin, or the plain one while there is none. */
export function OwnFigure({ texture, worn }: { texture: string | null; worn: WornTexture | null }) {
  const plain = useMemo(() => plainSkin().toDataURL('image/png'), []);
  const known = texture !== null && worn !== null;
  return (
    <span className={styles.figure}>
      <SkinPreview
        src={known ? texture : plain}
        kind="skin"
        slim={known && worn.slim}
        width={known ? worn.width : 64}
        height={known ? worn.height : 64}
        frames={known ? worn.frames : 1}
        frameMs={known ? worn.frameMs : []}
        label=""
      />
    </span>
  );
}

/** The wardrobe's name of what is worn, when it keeps it. */
function wornName(closet: Closet | null): string {
  const worn = closet?.worn.skin ?? null;
  if (worn === null) return h.skinStandard;
  const item = closet?.items.find((i) => i.kind === 'skin' && i.texture.hash === worn.hash);
  return item?.name ?? h.skinOwn;
}

/**
 * The signed-in launcher account's three places (Accounts variant 1): its skin
 * and wardrobe, its friends, its worlds, each a press away; a new account reads as a
 * start, not as zeros.
 */
export function ProfileTiles({
  account,
  closet,
  friends,
  incoming,
  onOpenSkins,
  onOpenWorlds,
}: {
  /** The signed-in launcher account, whose worlds the tile shows. */
  account: string | null;
  closet: Closet | null;
  friends: FriendPerson[] | null;
  incoming: number;
  onOpenSkins?: (() => void) | undefined;
  onOpenWorlds?: (() => void) | undefined;
}) {
  const rooms = useProfileRooms(account);
  const online = friends?.filter((f) => f.online).length ?? 0;
  const hosted = rooms?.find((room) => room.hosting) ?? null;
  return (
    <ul className={styles.tiles}>
      <li>
        <button
          type="button"
          className={styles.tile}
          disabled={onOpenSkins === undefined}
          onClick={onOpenSkins}
        >
          <span className={styles.tileLabel}>{h.skinTile}</span>
          <strong className={styles.tileValue} dir="auto">
            {wornName(closet)}
          </strong>
          <span className={styles.tileNote}>{h.sets({ count: closet?.sets.length ?? 0 })}</span>
        </button>
      </li>
      <li>
        <button type="button" className={styles.tile} onClick={showFriends}>
          <span className={styles.tileLabel}>{h.friendsTile}</span>
          <strong className={styles.tileValue}>
            {friends === null || friends.length === 0
              ? h.friendsNone
              : h.friendsOnline({ online: count(online), total: count(friends.length) })}
          </strong>
          <span className={styles.tileNote}>
            {incoming > 0 ? h.requests({ count: incoming }) : h.addByNick}
          </span>
        </button>
      </li>
      <li>
        <button
          type="button"
          className={styles.tile}
          disabled={onOpenWorlds === undefined}
          onClick={onOpenWorlds}
        >
          <span className={styles.tileLabel}>{h.worldsTile}</span>
          <strong className={styles.tileValue}>
            {rooms === null || rooms.length === 0
              ? h.worldsNone
              : h.worldsCount({ count: rooms.length })}
          </strong>
          <span className={styles.tileNote} dir="auto">
            {hosted !== null ? h.worldOpen({ name: hosted.name }) : h.worldMake}
          </span>
        </button>
      </li>
    </ul>
  );
}

/** Friends with the launcher open, beside the profile; with none, what will be here and
 * how to start, never an empty column. */
export function OnlineFriends({ friends }: { friends: FriendPerson[] | null }) {
  const titleId = useId();
  const online = (friends ?? []).filter((f) => f.online);
  const shown = online.slice(0, ONLINE_SHOWN);
  const heads = usePlayerHeads(shown.map((f) => f.nick));
  // Not read yet, or not to be read: the start, never an empty column.
  const none = friends === null || friends.length === 0;
  let body;
  if (none || online.length === 0) {
    body = (
      <div className={styles.friendsEmpty}>
        <span className={styles.perkIcon} aria-hidden="true">
          <Icon name="users" size={20} />
        </span>
        <strong>{none ? h.noFriendsTitle : h.nobodyTitle}</strong>
        <p className={styles.hint}>{none ? h.noFriendsText : h.nobodyText}</p>
        {none && (
          <Button size="small" onClick={showFriends}>
            <Icon name="plus" size={16} />
            {h.addFriend}
          </Button>
        )}
      </div>
    );
  } else {
    body = (
      <ul className={styles.onlineList}>
        {shown.map((friend) => (
          <li key={friend.id} className={styles.onlineRow}>
            <SkinHead texture={null} head={heads.get(friend.nick) ?? null} size={32} />
            <span className={styles.onlineText}>
              <strong dir="ltr">{friend.nick}</strong>
              <span dir="auto">{presenceText(friend)}</span>
            </span>
            <span className={styles.onlineDot} />
          </li>
        ))}
      </ul>
    );
  }
  return (
    <section className={styles.online} aria-labelledby={titleId}>
      <h4 id={titleId} className={styles.onlineTitle}>
        {h.online}
      </h4>
      {body}
      {friends !== null && friends.length > 0 && (
        <button type="button" className={styles.link} onClick={showFriends}>
          {h.allFriends}
        </button>
      )}
    </section>
  );
}
