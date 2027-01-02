// The pieces the achievements are drawn with: a launcher achievement's
// badge, its progress and its card.
import { useContext, useRef } from 'react';
import type { AchievementItem, DecorItem } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { useSeen } from '../../lib/useSeen';
import { Icon } from '../../components/Icon';
import { ProgressBar } from '../../components/ProgressBar';
import { badgeUrl } from './icons';
import {
  TrophyLooksContext,
  rewardName,
  slotName,
  PICTURES_AHEAD,
  useDecorPreview,
  useReward,
  useTrophyPicture,
} from './rewards';
import { day, words } from './words';
import styles from './Achievements.module.css';

export function Badge({ item, size }: { item: AchievementItem; size: number }) {
  const earned = item.earnedAt !== null;
  return (
    <span
      className={[styles.badge, !earned && styles.locked].filter(Boolean).join(' ')}
      style={{ inlineSize: size, blockSize: size }}
    >
      <img src={badgeUrl(item.id, item.icon, size, earned)} alt="" width={size} height={size} />
    </span>
  );
}

/** How far along one that needs more than one is: a bar and "37 / 100". */
export function Progress({ item, label }: { item: AchievementItem; label: string }) {
  if (item.progress === null || item.earnedAt !== null) return null;
  const [now, need] = item.progress;
  return (
    <span className={styles.progress}>
      <ProgressBar value={now} max={need} label={label} className={styles.progressBar} />
      <span className={styles.num}>
        {now} / {need}
      </span>
    </span>
  );
}

/** One of the launcher's achievements; opens its card. */
export function Card({ item, onOpen }: { item: AchievementItem; onOpen: () => void }) {
  const text = words(item);
  const reward = useReward(item.id);
  if (text === null) return null;
  return (
    <li>
      <button type="button" className={styles.card} onClick={onOpen}>
        <Badge item={item} size={56} />
        <span className={styles.cardBody}>
          <strong className={styles.cardName}>{text.name}</strong>
          <span className={styles.cardHow}>{text.how}</span>
          <Progress item={item} label={text.name} />
          {item.earnedAt !== null && <span className={styles.cardDate}>{day(item.earnedAt)}</span>}
        </span>
        {reward !== undefined && <CardReward item={reward} earned={item.earnedAt !== null} />}
        {reward === undefined && item.trophy !== null && (
          <CardTrophy item={item.trophy} earned={item.earnedAt !== null} />
        )}
      </button>
    </li>
  );
}

/** The cosmetic a card's achievement brings: small, with a key while it is closed. */
export function CardReward({ item, earned }: { item: DecorItem; earned: boolean }) {
  const card = useRef<HTMLSpanElement>(null);
  const src = useDecorPreview(useSeen(card, PICTURES_AHEAD) ? item : undefined);
  return (
    <span
      ref={card}
      className={[styles.cardReward, !earned && styles.cardRewardLocked].filter(Boolean).join(' ')}
      title={`${strings.achievements.rewards.reward}: ${rewardName(item)} · ${slotName(item)}`}
    >
      {src !== null && <img src={src} alt="" width={40} height={40} />}
      {!earned && (
        <span className={styles.cardRewardKey}>
          <Icon name="key" size={12} />
        </span>
      )}
    </span>
  );
}

/** The trophy a card's achievement brings: its item pushed out, with a key while closed. */
export function CardTrophy({ item, earned }: { item: string; earned: boolean }) {
  const src = useTrophyPicture(item, useContext(TrophyLooksContext).icons);
  return (
    <span
      className={[styles.cardReward, !earned && styles.cardRewardLocked].filter(Boolean).join(' ')}
      title={strings.achievements.rewards.trophy}
    >
      {src !== null && <img src={src} alt="" width={40} height={40} />}
      {!earned && (
        <span className={styles.cardRewardKey}>
          <Icon name="key" size={12} />
        </span>
      )}
    </span>
  );
}
