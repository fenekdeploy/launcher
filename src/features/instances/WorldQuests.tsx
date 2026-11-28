import { type ReactNode, useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import a11y from '../../components/a11y.module.css';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { ProgressBar } from '../../components/ProgressBar';
import { Segmented } from '../../components/Segmented';
import { TabPanel, Tabs } from '../../components/Tabs';
import { PickList } from '../../components/PickList';
import { Tag } from '../../components/Tag';
import type { PlayerQuests, QuestItem, WorldQuests as Quests } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { PlayerHead } from '../friends/People';
import { usePlayerHeads } from '../skins/usePlayerHeads';
import { QuestMap } from './QuestMap';
import { Picture } from './WorldAdvancements';
import styles from './WorldAdvancements.module.css';
import own from './WorldQuests.module.css';

const t = strings.quests;

type Show = 'all' | 'left' | 'done';
type View = 'list' | 'map';

/**
 * A world's FTB Quests in its details: how many quests are done, each
 * chapter begun with its bar, up to three open quests to do next, and a button to
 * the whole book chapter by chapter. Nothing shows for an installation without a
 * quest book; a world that cannot be read shows nothing either, since most
 * installations have no book and the advancements above already say when the
 * world's files fail.
 */
export function WorldQuests({
  instanceId,
  world,
  worldName,
}: {
  instanceId: string;
  /** The world's folder in `saves`. */
  world: string;
  /** The world's name as shown. */
  worldName?: string;
}) {
  const place = `${instanceId}\n${world}`;
  const [picked, setPicked] = useState<{ world: string; nick: string } | null>(null);
  const chosen = picked?.world === place ? picked.nick : undefined;
  const [result, setResult] = useState<{ key: string; data: Quests | null } | null>(null);
  const lang = language();
  const key = `${place}\n${lang}\n${chosen ?? ''}`;

  useEffect(() => {
    let live = true;
    ipc.worldQuests(instanceId, world, lang, chosen).then(
      (data) => {
        if (live) setResult({ key, data });
      },
      () => {
        if (live) setResult({ key, data: null });
      },
    );
    return () => {
      live = false;
    };
  }, [instanceId, world, lang, chosen, key]);

  // What an earlier world or language gave is not shown for this one; while another
  // player's progress is read, the last one stays.
  const found =
    result !== null && result.key.startsWith(`${place}\n${lang}\n`) ? result.data : null;
  if (found === null || found.total === 0) return null;
  const players = found.players ?? [];
  return (
    <QuestsSummary
      data={found}
      worldName={worldName ?? world}
      extra={
        players.length > 1 ? (
          <WhoseProgress
            players={players}
            total={found.total}
            onChange={(nick) => {
              setPicked({ world: place, nick });
            }}
          />
        ) : undefined
      }
    />
  );
}

/**
 * The choice of whose progress a world played by several shows: each player
 * with their head and how many quests their team did.
 */
export function WhoseProgress({
  players,
  total,
  mine,
  onChange,
}: {
  players: PlayerQuests[];
  total: number;
  /** This player's nick, marked as theirs. */
  mine?: string;
  onChange: (nick: string) => void;
}) {
  const labelId = useId();
  const heads = usePlayerHeads(players.map((p) => p.nick));
  const count = (done: number | null) =>
    done === null ? t.playerNone : t.playerCount({ done, total });
  const shown = players.find((p) => p.shown)?.nick ?? players[0]?.nick ?? '';
  return (
    <div className={own.whose}>
      <span id={labelId} className={own.whoseLabel}>
        {t.whose}
      </span>
      <PickList
        labelledBy={labelId}
        value={shown}
        onChange={onChange}
        options={players.map((player) => ({
          value: player.nick,
          text: `${player.nick}, ${count(player.done)}`,
          label: (
            <span className={own.player}>
              <PlayerHead nick={player.nick} heads={heads} size={20} />
              <span dir="auto">{player.nick}</span>
              {player.nick === mine && <span className={styles.muted}>({t.you})</span>}
              <span className={styles.muted}>· {count(player.done)}</span>
            </span>
          ),
        }))}
      />
    </div>
  );
}

/**
 * A quest book's summary: what the team did, the chapters begun, what to do next and
 * the whole book behind a button. `source` says where it was read, `extra` goes above
 * the bar (a room's choice of whose progress).
 */
export function QuestsSummary({
  data: found,
  worldName,
  source,
  extra,
  doneBy,
}: {
  data: Quests;
  worldName: string;
  source?: string;
  extra?: ReactNode;
  /** Who else did each quest, by its ID (a room's team view). */
  doneBy?: Record<string, string[]> | undefined;
}) {
  const headingId = useId();
  const [open, setOpen] = useState(false);
  const begun = found.chapters.filter((c) => c.done > 0);
  const byId = new Map(found.chapters.flatMap((c) => c.quests.map((q) => [q.id, q])));
  const next = found.next.flatMap((id) => byId.get(id) ?? []);

  return (
    <section className={styles.block} aria-labelledby={headingId}>
      <div className={styles.head}>
        <div>
          <h3 id={headingId} className={styles.heading}>
            {t.title}
          </h3>
          <p className={styles.sub}>{source ?? t.source}</p>
        </div>
        <span className={styles.count}>{t.count({ done: found.done, total: found.total })}</span>
      </div>
      {extra}
      <ProgressBar value={found.done} max={found.total} label={t.bar} />
      {!found.played && <p className={styles.muted}>{t.notPlayed}</p>}
      {begun.length > 0 && (
        <>
          <h4 className={styles.sub}>{t.chapters}</h4>
          <ul className={own.chapters}>
            {begun.map((chapter) => (
              <li key={chapter.id} className={own.chapter}>
                <span className={own.chapterIcon}>
                  <Picture icon={chapter.icon} icons={found.icons} small />
                </span>
                <span className={own.chapterTitle} dir="auto">
                  {chapter.title}
                </span>
                <ProgressBar value={chapter.done} max={chapter.total} label={chapter.title} />
                <span className={[styles.count, own.chapterCount].join(' ')}>
                  {t.count({ done: chapter.done, total: chapter.total })}
                </span>
              </li>
            ))}
          </ul>
          {begun.length < found.chapters.length && (
            <p className={styles.muted}>
              {t.notStarted({ count: found.chapters.length - begun.length })}
            </p>
          )}
        </>
      )}
      {next.length > 0 && (
        <>
          <h4 className={styles.sub}>{t.next}</h4>
          <ul className={styles.list}>
            {next.map((quest) => (
              <li key={quest.id}>
                <QuestCard quest={quest} icons={found.icons} plain />
              </li>
            ))}
          </ul>
        </>
      )}
      <div>
        <Button
          onClick={() => {
            setOpen(true);
          }}
        >
          <Icon name="checklist" />
          {t.all}
        </Button>
      </div>
      {open && (
        <AllQuests
          data={found}
          worldName={worldName}
          doneBy={doneBy}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </section>
  );
}

/** The whole quest book, chapter by chapter, filtered by done or not. */
export function AllQuests({
  data,
  worldName,
  doneBy,
  onClose,
}: {
  data: Quests;
  worldName: string;
  /** Who else did each quest, by its ID: their heads on the map and in its card. */
  doneBy?: Record<string, string[]> | undefined;
  onClose: () => void;
}) {
  const id = useId();
  const nicks = [...new Set(Object.values(doneBy ?? {}).flat())];
  const heads = usePlayerHeads(nicks);
  const who = (quest: string): Who => ({ nicks: doneBy?.[quest] ?? [], heads });
  const [tab, setTab] = useState('0');
  const [show, setShow] = useState<Show>('all');
  // The map is how the game shows a chapter; without FTB Quests' textures a
  // list reads better than plain circles.
  const [view, setView] = useState<View>(data.look === null ? 'list' : 'map');
  const [picked, setPicked] = useState<string | null>(null);
  const chosen = data.chapters[Number(tab)] ?? data.chapters[0];
  const pickedQuest = chosen?.quests.find((quest) => quest.id === picked);
  const quests = (chosen?.quests ?? []).filter((quest) =>
    show === 'all' ? true : show === 'done' ? quest.state === 'done' : quest.state !== 'done',
  );

  return (
    <Dialog title={t.allTitle({ world: worldName })} onClose={onClose} wide>
      <div className={styles.overall}>
        <ProgressBar value={data.done} max={data.total} label={t.bar} className={styles.bar} />
        <span className={styles.count}>{t.count({ done: data.done, total: data.total })}</span>
      </div>
      <Tabs
        label={t.tabs}
        id={id}
        value={tab}
        onChange={(value) => {
          setTab(value);
          setPicked(null);
        }}
        items={data.chapters.map((chapter, index) => ({
          value: String(index),
          label: (
            <>
              <Picture icon={chapter.icon} icons={data.icons} small />
              <span dir="auto">{chapter.title}</span>
            </>
          ),
        }))}
      />
      {data.chapters.map((chapter, index) => (
        <TabPanel
          key={chapter.id}
          id={id}
          value={String(index)}
          shown={String(index) === tab}
          className={styles.panel}
        >
          {String(index) === tab && (
            <>
              <div className={styles.tools}>
                <span className={styles.count}>
                  {t.count({ done: chapter.done, total: chapter.total })}
                </span>
                <span className={own.toolGroup}>
                  {view === 'list' && (
                    <Segmented<Show>
                      label={t.show}
                      compact
                      value={show}
                      onChange={setShow}
                      options={[
                        { value: 'all', label: t.showAll },
                        { value: 'left', label: t.showLeft },
                        { value: 'done', label: t.showDone },
                      ]}
                    />
                  )}
                  <Segmented<View>
                    label={t.view}
                    compact
                    value={view}
                    onChange={setView}
                    options={[
                      { value: 'map', label: t.viewMap },
                      { value: 'list', label: t.viewList },
                    ]}
                  />
                </span>
              </div>
              {view === 'map' ? (
                <>
                  <QuestMap
                    chapter={chapter}
                    data={data}
                    selected={picked}
                    onSelect={setPicked}
                    who={doneBy === undefined ? undefined : who}
                  />
                  {pickedQuest === undefined ? (
                    <p className={styles.muted}>{t.mapHint}</p>
                  ) : (
                    <div aria-live="polite">
                      <QuestCard quest={pickedQuest} icons={data.icons} who={who(pickedQuest.id)} />
                    </div>
                  )}
                </>
              ) : quests.length === 0 ? (
                <p className={styles.muted}>{show === 'done' ? t.noneDone : t.noneLeft}</p>
              ) : (
                <ul className={[styles.list, styles.grid].join(' ')}>
                  {quests.map((quest) => (
                    <li key={quest.id}>
                      <QuestCard quest={quest} icons={data.icons} who={who(quest.id)} />
                    </li>
                  ))}
                </ul>
              )}
            </>
          )}
        </TabPanel>
      ))}
      <div className={styles.actions}>
        <Button onClick={onClose}>{t.close}</Button>
      </div>
    </Dialog>
  );
}

/** Who else did a quest, with their heads. */
export interface Who {
  nicks: string[];
  heads: ReadonlyMap<string, string>;
}

/** Nicks as a list in the interface's language: "Kira, Tim and Alex". */
function names(nicks: string[]): string {
  try {
    return new Intl.ListFormat(language(), { type: 'conjunction' }).format(nicks);
  } catch {
    return nicks.join(', ');
  }
}

/** Heads of who else did a quest and their names, in its card. */
function DoneBy({ who }: { who: Who }) {
  if (who.nicks.length === 0) return null;
  return (
    <span className={own.doneBy}>
      <span className={own.doneByHeads} aria-hidden="true">
        {who.nicks.slice(0, 4).map((nick) => (
          <PlayerHead key={nick} nick={nick} heads={who.heads} size={16} />
        ))}
      </span>
      <span dir="auto">{t.doneBy({ names: names(who.nicks) })}</span>
    </span>
  );
}

/** One quest: its picture, title, what it is about or waits for, and its tasks. */
function QuestCard({
  quest,
  icons,
  plain = false,
  who,
}: {
  quest: QuestItem;
  icons: Record<string, string>;
  /** In "What's next": all are open, so no mark and no grey. */
  plain?: boolean;
  /** Who else did it (a room's team view). */
  who?: Who;
}) {
  const locked = quest.state === 'locked';
  const description = locked
    ? quest.after === null
      ? t.locked
      : t.after({ quest: quest.after })
    : quest.description;
  return (
    <div className={styles.card}>
      <Picture icon={quest.icon} icons={icons} muted={!plain && quest.state !== 'done'} />
      <div className={styles.words}>
        <span className={styles.titleLine}>
          <span className={styles.title} dir="auto">
            {quest.title ?? t.untitled}
          </span>
          {quest.optional && <Tag>{t.optional}</Tag>}
        </span>
        {description !== null && (
          <span className={styles.description} dir="auto">
            {description}
          </span>
        )}
        {quest.tasks !== null &&
          quest.state !== 'done' &&
          (quest.left !== undefined && quest.left.length > 0 && !plain ? (
            <details className={styles.left}>
              <summary>
                <span className={styles.parts}>
                  {t.tasks({ done: quest.tasks[0], all: quest.tasks[1] })}
                </span>
                <span className={styles.leftLink}>{t.tasksLeft}</span>
              </summary>
              <ul className={styles.leftList}>
                {quest.left.map((part, index) => (
                  <li key={index}>
                    {part.icon !== null && icons[part.icon] !== undefined ? (
                      <Picture icon={part.icon} icons={icons} small />
                    ) : (
                      quest.left?.some((p) => p.icon !== null) && (
                        <span className={styles.noIcon} aria-hidden="true" />
                      )
                    )}
                    <span dir="auto">{part.name}</span>
                  </li>
                ))}
              </ul>
            </details>
          ) : (
            <span className={styles.parts}>
              {t.tasks({ done: quest.tasks[0], all: quest.tasks[1] })}
            </span>
          ))}
        {who !== undefined && <DoneBy who={who} />}
      </div>
      {quest.state === 'done' && !plain && (
        <span className={styles.done}>
          <Icon name="check" />
          <span className={a11y.visuallyHidden}>{t.done}</span>
        </span>
      )}
    </div>
  );
}
