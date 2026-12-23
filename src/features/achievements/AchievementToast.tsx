// The moment one of the launcher's achievements is earned: a toast above
// the launch bar, at the top of a phone's screen, one at a time. When any just earned
// brings a cosmetic, the reward window shows them all at once instead.
import { useDialogOpen } from '../../components/dialogStack';
import { Icon } from '../../components/Icon';
import { strings } from '../../lib/strings';
import { dismissToast, dismissToasts, openAchievements, useAchievements } from './achievements';
import { Badge } from './parts';
import { RewardMoment } from './RewardMoment';
import { useRewards } from './rewards';
import { words } from './words';
import styles from './Achievements.module.css';

const t = strings.achievements;

export function AchievementToast({
  onOpen,
  onCosmetics,
}: {
  /** Shows Accounts, where the achievements screen opens. */
  onOpen: () => void;
  /** Shows Skins, where the cosmetics handed over are tried on. */
  onCosmetics: () => void;
}) {
  const { toasts } = useAchievements();
  const { catalog, rewards } = useRewards(toasts.length > 0);
  // After a crash its window comes first; the achievements show once it is closed.
  const covered = useDialogOpen();
  if (covered) return null;
  if (catalog !== null && toasts.some((a) => rewards.has(a.id))) {
    return (
      <RewardMoment
        earned={toasts}
        rewards={rewards}
        catalog={catalog}
        onClose={dismissToasts}
        onAll={() => {
          onOpen();
          openAchievements();
        }}
        onCosmetics={onCosmetics}
        onSignIn={onOpen}
      />
    );
  }
  const item = toasts[0];
  if (item === undefined) return null;
  const text = words(item);
  if (text === null) return null;
  const open = () => {
    onOpen();
    openAchievements();
  };
  return (
    <div className={styles.toast} role="status">
      <Badge item={item} size={56} />
      <div className={styles.toastBody}>
        <strong className={styles.toastTitle}>{text.name}</strong>
        <span className={styles.toastHow}>{text.how}</span>
        <button type="button" className={styles.toastAll} onClick={open}>
          {t.toastAll}
        </button>
      </div>
      <button
        type="button"
        className={styles.toastClose}
        aria-label={t.close}
        onClick={dismissToast}
      >
        <Icon name="x" size={16} />
      </button>
    </div>
  );
}
