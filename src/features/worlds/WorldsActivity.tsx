import { Icon, type IconName } from '../../components/Icon';
import { Panel } from '../../components/Panel';
import type {
  WorldsActivity as Activity,
  WorldsActivityKind,
  WorldsRoom,
} from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { shortWhen } from '../../lib/time';
import { isolate } from '../mods/helpers';
import styles from './Worlds.module.css';
import { useWorldsActivity } from './useWorldsActivity';

const KINDS: Record<WorldsActivityKind, { icon: IconName; tone: 'accent' | 'neutral' | 'danger' }> =
  {
    created: { icon: 'house', tone: 'accent' },
    joined: { icon: 'users', tone: 'accent' },
    left: { icon: 'back', tone: 'neutral' },
    removed: { icon: 'x', tone: 'danger' },
    banned: { icon: 'shield', tone: 'danger' },
    opened: { icon: 'play', tone: 'accent' },
    closed: { icon: 'stop', tone: 'neutral' },
    came: { icon: 'gamepad', tone: 'accent' },
    went: { icon: 'pause', tone: 'neutral' },
    advancement: { icon: 'star', tone: 'accent' },
    goal: { icon: 'star', tone: 'accent' },
    challenge: { icon: 'star', tone: 'accent' },
    quest: { icon: 'checklist', tone: 'accent' },
    quests: { icon: 'checklist', tone: 'accent' },
  };

/** Events shown at most: the newest. */
const SHOWN = 8;

interface Props {
  /** The rooms the events are of, for their names; the feed follows their changes. */
  rooms: WorldsRoom[];
  /** One room's feed, on its page; else all of them. */
  room?: string;
  /** The feed read already (a room's page reads it once for its parts); else read here. */
  events?: Activity[] | null;
}

/**
 * What happened lately in the player's rooms (variant 3 of the Worlds board): who
 * joined, when a world opened and who played in it. Nothing while it is read, and
 * nothing at all when the service cannot tell it (an older one says nothing of it).
 */
export function WorldsActivity({ rooms, room, events: given }: Props) {
  const t = strings.worlds.activity;
  const read = useWorldsActivity(rooms, room, given !== undefined);
  const events = given === undefined ? read.events : given;

  if (events === null) return null;
  const names = new Map(rooms.map((r) => [r.id, r.name]));
  const shown = events
    .filter((event) => names.has(event.room))
    .sort((a, b) => b.at - a.at)
    .slice(0, SHOWN);
  return (
    <Panel title={t.title} level={3}>
      {shown.length === 0 ? (
        <p className={styles.muted}>{room === undefined ? t.empty : t.emptyRoom}</p>
      ) : (
        <ul className={styles.activity}>
          {shown.map((event, index) => {
            const kind = KINDS[event.kind];
            const values = {
              room: isolate(names.get(event.room) ?? ''),
              nick: isolate(event.nick ?? ''),
              title: isolate(event.title ?? ''),
            };
            const when = new Date(event.at * 1000).toISOString();
            return (
              <li
                key={[event.room, event.kind, event.at, index].join('/')}
                className={styles.event}
              >
                <span className={styles.eventIcon} data-tone={kind.tone} aria-hidden="true">
                  <Icon name={kind.icon} size={16} />
                </span>
                <span className={styles.eventText}>
                  <span className={styles.eventWhat}>
                    {event.kind === 'quests'
                      ? t.quests({ ...values, count: Number(event.title) })
                      : t[event.kind](values)}
                  </span>
                  <time className={styles.eventWhen} dateTime={when}>
                    {shortWhen(when, { capital: true })}
                  </time>
                </span>
              </li>
            );
          })}
        </ul>
      )}
    </Panel>
  );
}
