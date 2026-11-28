import { useId } from 'react';
import { Icon } from '../../../components/Icon';
import { strings } from '../../../lib/strings';
import { moodIcon, titleOf, useMoods } from './useMoods';
import styles from './MoodCard.module.css';

/**
 * The way in to an installation by mood under the own installation while there
 * is none, the width of the screen: its title and line, then the moods as pills, each
 * opening the builder on it. Not shown when the catalog cannot be reached.
 */
export function MoodCard({ onOpen }: { onOpen: (mood: string) => void }) {
  const t = strings.instances.start;
  const headingId = useId();
  const { data } = useMoods(null);
  if (data === null || data.moods.length === 0) return null;
  return (
    <section className={styles.card} aria-labelledby={headingId}>
      <div className={styles.head}>
        <h3 id={headingId} className={styles.kicker}>
          {t.moodsTitle}
        </h3>
        <p className={styles.text}>{t.moodsText}</p>
      </div>
      <ul className={styles.moods}>
        {data.moods.map((mood) => (
          <li key={mood.key}>
            <button
              type="button"
              className={styles.mood}
              onClick={() => {
                onOpen(mood.key);
              }}
            >
              <Icon name={moodIcon(mood)} size={16} />
              {titleOf(mood)}
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
