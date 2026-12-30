// The achievements' strip in the Fenek profile on Accounts: how many are
// earned, how many are new, the last badges; it opens the achievements screen.
import { Icon } from '../../components/Icon';
import { strings } from '../../lib/strings';
import { openAchievements, useAchievements } from './achievements';
import { Badge } from './parts';
import styles from './Achievements.module.css';

const t = strings.achievements;

export function AchievementsStrip() {
  const { summary, unseen } = useAchievements();
  if (summary === null) return null;
  return (
    <button
      type="button"
      className={[styles.strip, unseen > 0 && styles.stripFresh].filter(Boolean).join(' ')}
      aria-label={t.open}
      onClick={openAchievements}
    >
      <span className={styles.stripHead}>
        <span className={styles.stripLabel}>{t.title}</span>
        <strong className={styles.stripValue}>
          {t.count({ done: summary.earned, total: summary.total })}
          {unseen > 0 && (
            <span className={styles.freshCount}>
              {t.fresh} {unseen}
            </span>
          )}
        </strong>
        {summary.game + summary.mods > 0 && (
          <span className={styles.stripLabel}>
            {summary.mods > 0
              ? t.stripMore({ game: summary.game, mods: summary.mods })
              : t.stripGame({ game: summary.game })}
          </span>
        )}
      </span>
      <span className={styles.stripIcons}>
        {summary.latest.map(([id, icon]) => (
          <Badge
            key={id}
            item={{ id, icon, earnedAt: 0, need: 1, progress: null, trophy: null }}
            size={40}
          />
        ))}
      </span>
      <Icon name="chevr" size={18} className={styles.stripArrow} />
    </button>
  );
}
