import { useEffect, useState, type ReactNode } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon, type IconName } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import type { AppSnapshot, WeekSummary } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { Cell } from './Card';
import { PersonalFrame } from './PersonalFrame';
import styles from './Personal.module.css';
import { plain } from './plain';
import { count, dayAfter, dayMonth, weekdayName } from './when';

/** What the week card can open. */
export interface WeekActions {
  /** Starts the game of an installation. */
  onPlay: (instanceId: string) => void;
  /** The Screenshots page. */
  onOpenScreenshots: () => void;
}

const KEY = 'feed.weekHidden';
const DAY_SHAPE = /^\d{4}-\d{2}-\d{2}$/;
/** A week of play, in seconds, at most: more is not a count to trust. */
const MAX_SECONDS = 7 * 24 * 3600;

let hidden: string | null | undefined;

/** The first day of the week the player hid, kept in this computer's browser storage. */
function hiddenWeek(): string | null {
  if (hidden !== undefined) return hidden;
  let kept: string | null = null;
  try {
    const raw = localStorage.getItem(KEY);
    if (raw !== null && DAY_SHAPE.test(raw)) kept = raw;
  } catch {
    // Unreadable: none hidden.
  }
  hidden = kept;
  return kept;
}

function hideWeek(firstDay: string) {
  if (!DAY_SHAPE.test(firstDay)) return;
  hidden = firstDay;
  try {
    localStorage.setItem(KEY, firstDay);
  } catch {
    // Kept for this run.
  }
}

/** For tests: no week hidden. */
export function forgetHiddenWeek() {
  hidden = undefined;
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nothing kept.
  }
}

const seconds = (value: unknown): value is number =>
  typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= MAX_SECONDS;
const small = (value: unknown): value is number =>
  typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 100_000;

/** The core's answer when it is a week as the card reads it, else none. */
export function shapedWeek(value: unknown): WeekSummary | null {
  if (typeof value !== 'object' || value === null) return null;
  const week = value as Partial<Record<keyof WeekSummary, unknown>>;
  const favorite = week.favorite as { instanceId?: unknown; seconds?: unknown } | null | undefined;
  const sound =
    typeof week.firstDay === 'string' &&
    DAY_SHAPE.test(week.firstDay) &&
    typeof week.lastDay === 'string' &&
    DAY_SHAPE.test(week.lastDay) &&
    seconds(week.seconds) &&
    seconds(week.previousSeconds) &&
    seconds(week.friendsSeconds) &&
    small(week.games) &&
    small(week.newWorlds) &&
    small(week.screenshots) &&
    Array.isArray(week.days) &&
    week.days.length === 7 &&
    week.days.every(seconds) &&
    (favorite === null ||
      (typeof favorite === 'object' &&
        typeof favorite.instanceId === 'string' &&
        seconds(favorite.seconds)));
  return sound ? (value as WeekSummary) : null;
}

/** "3 h 20 min", "2 h", "45 min": whole minutes, a minute at least. */
export function playTime(total: number): string {
  const t = strings.feed.week;
  const minutes = Math.max(1, Math.round(total / 60));
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  if (h === 0) return t.minutes({ m: count(m) });
  if (m === 0) return t.hours({ h: count(h) });
  return t.hm({ h: count(h), m: count(m) });
}

/** The week against the one before, in one line without a verdict; none with nothing to compare. */
export function compared(week: WeekSummary): string | null {
  if (week.previousSeconds === 0) return null;
  const t = strings.feed.week;
  const difference = Math.round((week.seconds - week.previousSeconds) / 60);
  if (difference === 0) return t.same;
  const time = playTime(Math.abs(difference) * 60);
  return difference > 0 ? t.more({ time }) : t.less({ time });
}

/** One of the week's facts, with its icon. */
function fact(key: string, icon: IconName, text: string): ReactNode {
  return (
    <li key={key} className={styles.fact}>
      <Icon name={icon} size={16} />
      <span>{text}</span>
    </li>
  );
}

/**
 * «Your week»: in the first days of a week, how the week before went, counted
 * on this computer and sent nowhere. The time played, against the week before, each
 * day as a bar, the favourite installation, new worlds, screenshots and time with
 * friends, the ones there were. Nothing when it is off, under half an hour was played,
 * or the player hid that week.
 */
export function useWeekCells(
  snapshot: AppSnapshot,
  refreshes: number,
  { onPlay, onOpenScreenshots }: WeekActions,
): ReactNode[] {
  const on = snapshot.settings.feed.week;
  const [week, setWeek] = useState<WeekSummary | null>(null);
  // Hiding draws the card again.
  const [, setChanged] = useState(0);

  useEffect(() => {
    if (!on) return;
    let live = true;
    ipc
      .feedWeek()
      .then((found) => {
        if (live) setWeek(shapedWeek(found));
      })
      .catch(() => {
        if (live) setWeek(null);
      });
    return () => {
      live = false;
    };
  }, [on, refreshes]);

  if (!on || week === null || hiddenWeek() === week.firstDay) return [];

  const t = strings.feed.week;
  const favorite =
    week.favorite === null
      ? undefined
      : snapshot.instances.find((i) => i.id === week.favorite?.instanceId);
  const busy = snapshot.activeOperation !== null || snapshot.currentRun !== null;
  const most = Math.max(...week.days, 1);
  const line = t.line({
    from: dayMonth(week.firstDay),
    to: dayMonth(week.lastDay),
    games: week.games,
  });
  const comparison = compared(week);
  const facts: ReactNode[] = [];
  if (favorite !== undefined && week.favorite !== null) {
    facts.push(
      <li key="favorite" className={styles.fact}>
        <InstanceTile id={favorite.id} size={32} />
        <span>
          {t.favorite({
            name: plain(favorite.displayName),
            time: playTime(week.favorite.seconds),
          })}
        </span>
      </li>,
    );
  }
  if (week.newWorlds > 0) {
    facts.push(fact('worlds', 'worlds', t.newWorlds({ count: week.newWorlds })));
  }
  const taken =
    typeof week.advancements === 'number' && small(week.advancements) ? week.advancements : 0;
  if (taken > 0) {
    facts.push(fact('advancements', 'star', t.advancements({ count: taken })));
  }
  if (week.screenshots > 0) {
    facts.push(fact('shots', 'camera', t.screenshots({ count: week.screenshots })));
  }
  if (week.friendsSeconds > 0) {
    facts.push(fact('friends', 'friends', t.friends({ time: playTime(week.friendsSeconds) })));
  }
  const menu: MenuItem[] = [
    {
      kind: 'item',
      key: 'hide',
      label: t.hide,
      onSelect: () => {
        hideWeek(week.firstDay);
        setChanged((n) => n + 1);
      },
    },
    { kind: 'separator', key: 's' },
    {
      kind: 'item',
      key: 'off',
      label: t.turnOff,
      onSelect: () => {
        void ipc.setAppSettings({ feed: { week: false } }).catch(() => undefined);
      },
    },
  ];

  return [
    <Cell key={`week:${week.firstDay}`}>
      <PersonalFrame
        when=""
        menu={menu}
        picture={
          <span className={styles.statusIcon} data-tone="neutral" aria-hidden="true">
            <Icon name="clock" size={22} />
          </span>
        }
        title={t.title({ time: playTime(week.seconds) })}
        line={line}
      >
        {comparison !== null && <p className={styles.note}>{comparison}</p>}
        <ol className={styles.weekBars} aria-label={t.byDay}>
          {week.days.map((played, index) => {
            const day = weekdayName(dayAfter(week.firstDay, index));
            const share = played === 0 ? 0 : Math.max(6, Math.round((played / most) * 100));
            return (
              <li
                key={index}
                className={styles.weekDay}
                aria-label={t.day({
                  day,
                  time: played === 0 ? t.minutes({ m: count(0) }) : playTime(played),
                })}
              >
                <span className={styles.weekBar} aria-hidden="true">
                  <span style={{ blockSize: `${String(share)}%` }} />
                </span>
                <span className={styles.weekLabel} aria-hidden="true">
                  {day}
                </span>
              </li>
            );
          })}
        </ol>
        {facts.length > 0 && <ul className={styles.facts}>{facts}</ul>}
        <div className={styles.actions}>
          {favorite !== undefined && (
            <Button
              variant="primary"
              aria-disabled={busy || undefined}
              onClick={() => {
                if (!busy) onPlay(favorite.id);
              }}
            >
              <Icon name="play" size={18} /> {t.play({ name: plain(favorite.displayName) })}
            </Button>
          )}
          {week.screenshots > 0 && (
            <Button variant="ghost" onClick={onOpenScreenshots}>
              <Icon name="camera" size={18} /> {t.shots}
            </Button>
          )}
        </div>
      </PersonalFrame>
    </Cell>,
  ];
}
