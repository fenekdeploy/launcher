// The achievements a player shows their friends by the nick: up to three
// small badges after a friend's nick in Friends and in the chats list.
import { strings } from '../../lib/strings';
import { badgeUrl } from './icons';
import { useAchievements } from './achievements';
import { words } from './words';
import styles from './Achievements.module.css';

/** Badges shown by a nick at most. */
export const MAX_BADGES = 3;

export function NickBadges({
  badges,
  size = 20,
}: {
  badges?: string[] | undefined;
  size?: number;
}) {
  const icons = useAchievements().summary?.icons ?? {};
  // Only what this launcher's book knows and has words for.
  const shown = (badges ?? []).slice(0, MAX_BADGES).flatMap((id) => {
    const icon = icons[id];
    if (icon === undefined) return [];
    const text = words({ id, icon, need: 1, earnedAt: null, progress: null, trophy: null });
    return text === null ? [] : [{ id, icon, name: text.name }];
  });
  if (shown.length === 0) return null;
  const names = shown.map((b) => b.name).join(', ');
  return (
    <span
      className={styles.nickBadges}
      role="img"
      aria-label={strings.achievements.badgesLabel({ names })}
      title={names}
    >
      {shown.map((b) => (
        <img
          key={b.id}
          src={badgeUrl(b.id, b.icon, size, true)}
          alt=""
          width={size}
          height={size}
        />
      ))}
    </span>
  );
}
