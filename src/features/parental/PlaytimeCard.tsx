import { useEffect, useState } from 'react';
import { Icon } from '../../components/Icon';
import type { InstanceSummary, PlaytimeView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import card from '../instances/InfoCard.module.css';
import { minutesText } from './time';
import styles from './Parental.module.css';

const t = strings.parental;

/**
 * "Time in game" on the installation page: today, the last 7 days and all
 * time, and a bar for each of the 7 days. Counted on this device only.
 */
export function PlaytimeCard({ instance }: { instance: InstanceSummary }) {
  const [view, setView] = useState<PlaytimeView | null>(null);
  const id = instance.id;
  const played = instance.playedMinutes;
  useEffect(() => {
    let live = true;
    ipc
      .instancePlaytime(id)
      .then((found) => {
        if (live) setView(found);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [id, played]);
  if (view === null || view.totalMinutes === 0) return null;
  const most = Math.max(1, ...view.days.map((d) => d.minutes));
  return (
    <section className={card.card} aria-labelledby={`playtime-${id}`}>
      <div className={card.head}>
        <span className={card.icon} aria-hidden="true">
          <Icon name="clock" size={18} />
        </span>
        <span className={card.title}>
          <strong id={`playtime-${id}`}>{t.playTitle}</strong>
        </span>
      </div>
      <div className={styles.playtime}>
        <dl className={styles.totals}>
          <div>
            <dt>{t.today}</dt>
            <dd>{minutesText(view.todayMinutes)}</dd>
          </div>
          <div>
            <dt>{t.week}</dt>
            <dd>{minutesText(view.weekMinutes)}</dd>
          </div>
          <div>
            <dt>{t.total}</dt>
            <dd>{minutesText(view.totalMinutes)}</dd>
          </div>
        </dl>
        <ol className={styles.bars} aria-label={t.week}>
          {view.days.map((day) => {
            const date = new Date(`${day.day}T12:00:00`);
            const name = date.toLocaleDateString(numberLocale(), { weekday: 'short' });
            return (
              <li key={day.day} title={`${name}: ${minutesText(day.minutes)}`}>
                <span className={styles.barTrack} aria-hidden="true">
                  <span
                    className={styles.bar}
                    style={{ blockSize: `${String(Math.round((day.minutes / most) * 100))}%` }}
                  />
                </span>
                <span className={styles.barDay}>{name}</span>
                <span className={styles.visuallyHidden}>{minutesText(day.minutes)}</span>
              </li>
            );
          })}
        </ol>
      </div>
    </section>
  );
}
