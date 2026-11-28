import { Panel } from '../../components/Panel';
import type { WorldsRoom } from '../../lib/contracts';
import { numberLocale, strings } from '../../lib/strings';
import { openings, timesOpened, weekHours } from './roomTimes';
import styles from './RoomWaiting.module.css';
import type { ReadActivity } from './useWorldsActivity';

const t = strings.worlds.waiting;

/** The short names of the days, Monday first, in the interface language. */
function dayNames(): string[] {
  const format = new Intl.DateTimeFormat(numberLocale(), { weekday: 'short' });
  // 1 January 2024 was a Monday.
  return Array.from({ length: 7 }, (_, i) => format.format(new Date(2024, 0, 1 + i)));
}

/**
 * When a room's world is open, from its feed of 30 days: how many times it was opened
 * and its hours by day of the week. Nothing while the feed is read or when the
 * service cannot tell it.
 */
export function RoomWhen({ room, feed }: { room: WorldsRoom; feed: ReadActivity }) {
  const events = feed.events;
  if (events === null) return null;
  const hours = weekHours(openings(events, room.hosting, feed.at));
  const top = Math.max(...hours);
  const days = dayNames();
  const said = days
    .map((day, i) => t.dayHours({ day, hours: Math.round(hours[i] ?? 0) }))
    .join(', ');
  return (
    <Panel title={t.whenTitle} level={3}>
      <div className={styles.when}>
        <p className={styles.muted}>{t.opened({ count: timesOpened(events) })}</p>
        {top > 0 && (
          <div>
            <div className={styles.chart} role="img" aria-label={t.chart({ days: said })}>
              {hours.map((h, i) => (
                <span
                  key={days[i]}
                  className={styles.bar}
                  data-top={h >= top * 0.75 ? 'true' : undefined}
                  style={{ blockSize: `${String(Math.max(4, Math.round((h / top) * 100)))}%` }}
                />
              ))}
            </div>
            <div className={styles.days} aria-hidden="true">
              {days.map((day) => (
                <span key={day}>{day}</span>
              ))}
            </div>
          </div>
        )}
      </div>
    </Panel>
  );
}
