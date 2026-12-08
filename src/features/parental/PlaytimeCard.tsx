import { useEffect, useState } from 'react';
import { Icon } from '../../components/Icon';
import type { InstanceSummary, PlaytimeView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import card from '../instances/InfoCard.module.css';
import { blockMinutes, blocksFor, minutesText } from './time';
import styles from './Parental.module.css';

const t = strings.parental;

/**
 * "Time in game" on the installation page: today, the last 7 days and all
 * time, and each of the 7 days as a column of blocks with its time under it. Counted on
 * this device only.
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
  const step = blockMinutes(Math.max(0, ...view.days.map((d) => d.minutes)));
  const today = view.days.length - 1;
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
      <ol className={styles.week} aria-label={t.week}>
        {view.days.map((day, index) => {
          const name = new Date(`${day.day}T12:00:00`).toLocaleDateString(numberLocale(), {
            weekday: 'short',
          });
          return (
            <li key={day.day} className={index === today ? styles.today : undefined}>
              <span className={styles.blocks} aria-hidden="true">
                {Array.from({ length: blocksFor(day.minutes, step) }, (_, block) => (
                  <span key={block} />
                ))}
              </span>
              <span className={styles.day}>{name}</span>
              <span className={styles.dayTime}>
                {day.minutes > 0 ? minutesText(day.minutes) : '—'}
              </span>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
