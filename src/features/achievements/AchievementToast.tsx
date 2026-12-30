// The moment one of the launcher's achievements is earned: a toast above
// the launch bar, at the top of a phone's screen, one for all just earned; it goes by
// itself, and the count on Accounts stays. When any just earned brings a cosmetic, the
// reward window shows them all instead.
import { useEffect, useState } from 'react';
import { useDialogOpen } from '../../components/dialogStack';
import { Icon } from '../../components/Icon';
import { strings } from '../../lib/strings';
import type { AchievementItem } from '../../lib/contracts';
import { dismissToasts, openAchievements, useAchievements } from './achievements';
import { Badge } from './parts';
import { RewardMoment } from './RewardMoment';
import { useRewards } from './rewards';
import { words } from './words';
import styles from './Achievements.module.css';

const t = strings.achievements;

/** How long the toast stays while its window is seen and nobody points at it. */
const STAY_MS = 7000;
/** Names in a toast for several, at most. */
const MAX_NAMES = 3;

/** Puts the toasts away once in sight long enough; `held` starts the wait anew, and so
 * does another one just earned. */
function useGoes(shown: number, held: boolean) {
  useEffect(() => {
    if (held) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    // A launcher hidden behind the game keeps it for the player's return.
    const sync = () => {
      clearTimeout(timer);
      if (document.visibilityState === 'hidden') return;
      timer = setTimeout(dismissToasts, STAY_MS);
    };
    sync();
    document.addEventListener('visibilitychange', sync);
    return () => {
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', sync);
    };
  }, [shown, held]);
}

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
  const inWindow = catalog !== null && toasts.some((a) => rewards.has(a.id));
  if (covered) return null;
  if (inWindow) {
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
  return item === undefined ? null : <Toast item={item} toasts={toasts} onOpen={onOpen} />;
}

/** On its own, so that a toast closed under the pointer takes its hold with it. */
function Toast({
  item,
  toasts,
  onOpen,
}: {
  item: AchievementItem;
  toasts: readonly AchievementItem[];
  onOpen: () => void;
}) {
  const [held, setHeld] = useState(false);
  useGoes(toasts.length, held);
  const names = toasts.flatMap((a) => words(a)?.name ?? []);
  const text =
    toasts.length === 1
      ? words(item)
      : {
          name: t.rewards.newAchievements({ count: toasts.length }),
          how: `${names.slice(0, MAX_NAMES).join(', ')}${names.length > MAX_NAMES ? '…' : ''}`,
        };
  if (text === null) return null;
  const open = () => {
    onOpen();
    openAchievements();
  };
  return (
    <div
      className={styles.toast}
      role="status"
      onPointerEnter={() => {
        setHeld(true);
      }}
      onPointerLeave={() => {
        setHeld(false);
      }}
      onFocus={() => {
        setHeld(true);
      }}
      onBlur={() => {
        setHeld(false);
      }}
    >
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
        onClick={dismissToasts}
      >
        <Icon name="x" size={16} />
      </button>
    </div>
  );
}
