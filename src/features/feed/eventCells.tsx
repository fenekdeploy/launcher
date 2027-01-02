import { ErrorLine } from '../../components/ErrorLine';
import { useEffect, useState, type ReactNode } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon, type IconName } from '../../components/Icon';
import type { FeedEvent, FeedEventKind } from '../../lib/contracts';
import { ipc, saidAs } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { Cell } from './Card';
import { hideEvent, isEventHidden } from './hiddenEvents';
import { PersonalFrame } from './PersonalFrame';
import styles from './Personal.module.css';
import { pictureUrl } from './pictureUrl';
import { clockTime, dateTime, relativeTime, shortDate } from './when';

const DAY_MS = 24 * 3600 * 1000;
/** An event gets its card this long before it starts. */
export const AHEAD_MS = 7 * DAY_MS;
/** Within this long of the start, the title counts the minutes. */
const HOUR_MS = 3600 * 1000;
/** The countdown moves on this often. */
const TICK_MS = 30 * 1000;

const ICONS: Record<FeedEventKind, IconName> = {
  live: 'live',
  cape: 'cape',
  release: 'update',
  other: 'star',
};

/** What an event card can open. */
export interface EventActions {
  /** An address of the feed, in the browser. */
  onLink: (url: string) => void;
  /** A YouTube video or Twitch channel, in the player window or the browser. */
  onWatch: (kind: 'yt' | 'twitch', id: string) => void;
}

/** A video or Twitch channel the player can open an event's link in, if it is one. */
export function watchTarget(url: string): { kind: 'yt' | 'twitch'; id: string } | null {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return null;
  }
  if (parsed.protocol !== 'https:') return null;
  const host = parsed.hostname;
  if (host === 'www.twitch.tv') {
    const login = /^\/([A-Za-z0-9_]{3,25})\/?$/.exec(parsed.pathname)?.[1];
    return login === undefined ? null : { kind: 'twitch', id: login.toLowerCase() };
  }
  const video = /^[A-Za-z0-9_-]{11}$/;
  if (host === 'www.youtube.com' || host === 'youtube.com') {
    const id =
      parsed.pathname === '/watch'
        ? parsed.searchParams.get('v')
        : (/^\/live\/([A-Za-z0-9_-]{11})$/.exec(parsed.pathname)?.[1] ?? null);
    return id !== null && video.test(id) ? { kind: 'yt', id } : null;
  }
  if (host === 'youtu.be') {
    const id = parsed.pathname.slice(1);
    return video.test(id) ? { kind: 'yt', id } : null;
  }
  return null;
}

/**
 * The nearest event of the feed's calendar: one going on now first, else the next to
 * start within a week. None once it ended, or when the player hid it.
 */
export function nearestEvent(events: readonly FeedEvent[], now: number): FeedEvent | null {
  const live = events.filter((e) => {
    const starts = Date.parse(e.starts);
    const ends = Date.parse(e.ends);
    return !Number.isNaN(starts) && !Number.isNaN(ends) && now < ends && starts - AHEAD_MS <= now;
  });
  const shown = live.filter((e) => !isEventHidden(e.id));
  shown.sort((a, b) => {
    const aOn = Date.parse(a.starts) <= now;
    const bOn = Date.parse(b.starts) <= now;
    if (aOn !== bOn) return aOn ? -1 : 1;
    return Date.parse(a.starts) - Date.parse(b.starts);
  });
  return shown[0] ?? null;
}

const currentTime = () => Date.now();

/**
 * The card of the nearest Minecraft event: a countdown with Remind me a week
 * ahead, the time on the day, On now with Watch while it runs, and a free cape with How
 * to get it. Nothing when the setting is off or no event is near.
 */
export function useEventCells(
  events: readonly FeedEvent[] | null,
  on: boolean,
  { onLink, onWatch }: EventActions,
): ReactNode[] {
  const [now, setNow] = useState(currentTime);
  const [reminded, setReminded] = useState<readonly string[]>([]);
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState(false);
  // Hiding draws the card again.
  const [, setChanged] = useState(0);

  useEffect(() => {
    if (!on) return;
    const timer = window.setInterval(() => {
      setNow(currentTime());
    }, TICK_MS);
    let live = true;
    ipc
      .feedReminders()
      .then((ids) => {
        if (live && Array.isArray(ids)) setReminded(ids.filter((id) => typeof id === 'string'));
      })
      .catch(() => undefined);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [on]);

  if (!on || events === null) return [];
  const event = nearestEvent(events, now);
  if (event === null) return [];

  const t = strings.feed.events;
  const starts = Date.parse(event.starts);
  const going = starts <= now;
  const sameDay = new Date(starts).toDateString() === new Date(now).toDateString();
  const isReminded = reminded.includes(event.id);
  const target = event.url === null ? null : watchTarget(event.url);
  const open = () => {
    if (event.url === null) return;
    if (target !== null) onWatch(target.kind, target.id);
    else onLink(event.url);
  };

  const title =
    going && event.kind === 'cape'
      ? t.capeTitle({ title: event.title, date: shortDate(event.ends) })
      : going
        ? t.nowTitle({ title: event.title })
        : sameDay && starts - now > HOUR_MS
          ? t.todayTitle({ title: event.title, time: clockTime(event.starts, now) })
          : t.soonTitle({ title: event.title, when: relativeTime(event.starts, now) });
  const line = going ? dateTime(event.ends) : dateTime(event.starts);
  const image = pictureUrl(event.image);
  const menu: MenuItem[] = [
    {
      kind: 'item',
      key: 'hide',
      label: t.hide,
      onSelect: () => {
        hideEvent(event.id);
        setChanged((n) => n + 1);
      },
    },
    { kind: 'separator', key: 's' },
    {
      kind: 'item',
      key: 'off',
      label: strings.feed.outages.turnOff,
      onSelect: () => {
        void ipc.setAppSettings({ feed: { alerts: false } }).catch(() => undefined);
      },
    },
  ];

  const remind = () => {
    if (pending) return;
    setPending(true);
    setProblem(false);
    ipc
      .feedRemind(event.id, !isReminded)
      .then((ids) => {
        setReminded(ids);
      })
      .catch((e: unknown) => {
        saidAs(t.remindProblem, e);
        setProblem(true);
      })
      .finally(() => {
        setPending(false);
      });
  };

  return [
    <Cell key={`events:${event.id}`}>
      <PersonalFrame
        when=""
        menu={menu}
        picture={
          <span className={styles.statusIcon} data-tone="neutral" aria-hidden="true">
            <Icon name={ICONS[event.kind]} size={22} />
          </span>
        }
        title={title}
        line={line}
      >
        {event.text !== null && <p className={styles.note}>{event.text}</p>}
        {image !== null && <img className={styles.shot} src={image} alt="" loading="lazy" />}
        {problem && <ErrorLine className={styles.problem}>{t.remindProblem}</ErrorLine>}
        <div className={styles.actions}>
          {going && event.url !== null && (
            <Button variant="primary" onClick={open}>
              <Icon name={event.kind === 'cape' ? 'cape' : 'play'} size={18} />{' '}
              {event.kind === 'cape' ? t.howTo : t.watch}
            </Button>
          )}
          {!going && (
            <Button
              variant={isReminded ? 'ghost' : 'primary'}
              aria-pressed={isReminded}
              aria-disabled={pending || undefined}
              title={t.remindHint}
              onClick={remind}
            >
              <Icon name={isReminded ? 'check' : 'bell'} size={18} />{' '}
              {isReminded ? t.reminded : t.remind}
            </Button>
          )}
          {!going && event.url !== null && (
            <Button
              variant="ghost"
              onClick={() => {
                if (event.url !== null) onLink(event.url);
              }}
            >
              {t.details}
            </Button>
          )}
        </div>
      </PersonalFrame>
    </Cell>,
  ];
}
