import type { ReactNode } from 'react';
import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import a11y from '../../components/a11y.module.css';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { ProgressBar } from '../../components/ProgressBar';
import { Segmented } from '../../components/Segmented';
import { TabPanel, Tabs } from '../../components/Tabs';
import { Tag } from '../../components/Tag';
import type { AdvancementItem, WorldAdvancements as Advancements } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { useCommand } from '../../lib/useCommand';
import { Notice } from '../../components/Notice';
import { language, strings } from '../../lib/strings';
import { useUndrawnPicture } from '../achievements/rewards';
import styles from './WorldAdvancements.module.css';

const t = strings.advancements;

type Show = 'all' | 'left' | 'taken';

/** Where the offers to move a world's advancements the player declined are kept. */
const DECLINED_KEY = 'launcher.advancements.declined';
/** Declined offers remembered, at most. */
const DECLINED_MOST = 200;

function declined(): string[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(DECLINED_KEY) ?? '[]');
    return Array.isArray(value) ? value.filter((v): v is string => typeof v === 'string') : [];
  } catch {
    return [];
  }
}

function decline(offer: string): void {
  try {
    const kept = [...declined().filter((v) => v !== offer), offer].slice(-DECLINED_MOST);
    localStorage.setItem(DECLINED_KEY, JSON.stringify(kept));
  } catch {
    // Without storage the offer comes back next time; nothing else depends on it.
  }
}

/**
 * A world's advancements in its details: how many are taken, up to three to
 * take next, and a button to all of them by the game's tabs and one tab per mod or
 * datapack. Nothing shows for a world of a game before 1.12 or before the
 * installation is installed. Secret ones stay secret: the core sends no words for them.
 */
export function WorldAdvancements({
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
  const headingId = useId();
  const [result, setResult] = useState<{
    key: string;
    data?: Advancements | null;
    failed?: boolean;
  } | null>(null);
  const [open, setOpen] = useState(false);
  const [round, setRound] = useState(0);
  const [declinedNow, setDeclinedNow] = useState<string[]>(declined);
  const [moved, setMoved] = useState(false);
  const move = useCommand(async (requestId: string, from: string) => {
    await ipc.worldAdvancementsMove(instanceId, world, from, requestId);
    return true;
  });
  const lang = language();
  const key = `${instanceId}\n${world}\n${lang}\n${String(round)}`;

  useEffect(() => {
    let live = true;
    ipc.worldAdvancements(instanceId, world, lang).then(
      (data) => {
        if (live) setResult({ key, data });
      },
      () => {
        if (live) setResult({ key, failed: true });
      },
    );
    return () => {
      live = false;
    };
  }, [instanceId, world, lang, key]);

  // What an earlier world or language gave is not shown for this one.
  const current = result?.key === key ? result : null;
  if (current?.failed === true) {
    return <p className={styles.muted}>{t.failed}</p>;
  }
  const found = current?.data;
  if (found === undefined || found === null || found.total === 0) return null;

  const offer = found.other === null ? '' : `${instanceId}/${world}/${found.other}`;
  const offered = found.other !== null && !declinedNow.includes(offer);
  const byId = new Map(found.tabs.flatMap((tab) => tab.items.map((item) => [item.id, item])));
  const next = found.next.flatMap((id) => byId.get(id) ?? []);

  return (
    <section className={styles.block} aria-labelledby={headingId}>
      <div className={styles.head}>
        <h3 id={headingId} className={styles.heading}>
          {t.title}
        </h3>
        <span className={styles.count}>{t.count({ done: found.done, total: found.total })}</span>
      </div>
      <ProgressBar value={found.done} max={found.total} label={t.bar} />
      {moved && <Notice tone="info">{t.moved}</Notice>}
      {offered && found.other !== null && (
        <div className={styles.offer}>
          <p dir="auto">{t.otherNick({ nick: found.other })}</p>
          {move.error !== null && <Notice tone="danger">{move.error}</Notice>}
          <div className={styles.offerActions}>
            <Button
              variant="primary"
              disabled={move.pending}
              onClick={() => {
                const from = found.other;
                if (from === null) return;
                void move.run(from).then((done) => {
                  if (done === true) {
                    setMoved(true);
                    setRound((n) => n + 1);
                  }
                });
              }}
            >
              {found.playerName === null ? t.moveHere : t.moveTo({ nick: found.playerName })}
            </Button>
            <Button
              disabled={move.pending}
              onClick={() => {
                decline(offer);
                setDeclinedNow(declined());
              }}
            >
              {t.notNow}
            </Button>
          </div>
        </div>
      )}
      {!found.played && !offered && <p className={styles.muted}>{t.notPlayed}</p>}
      {next.length > 0 && (
        <>
          <h4 className={styles.sub}>{t.next}</h4>
          <ul className={styles.list}>
            {next.map((item) => (
              <li key={item.id}>
                <AdvancementCard item={item} icons={found.icons} plain />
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
          <Icon name="list" />
          {t.all}
        </Button>
      </div>
      {open && (
        <AllAdvancements
          data={found}
          worldName={worldName ?? world}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </section>
  );
}

/** All of a world's advancements, tab by tab, filtered by taken or not. */
export function AllAdvancements({
  data,
  worldName,
  onClose,
}: {
  data: Advancements;
  worldName: string;
  onClose: () => void;
}) {
  const id = useId();
  const [tab, setTab] = useState('0');
  const [show, setShow] = useState<Show>('all');
  const chosen = data.tabs[Number(tab)] ?? data.tabs[0];
  const items = (chosen?.items ?? []).filter((item) =>
    show === 'all' ? true : show === 'taken' ? item.done : !item.done,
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
        onChange={setTab}
        items={data.tabs.map((each, index) => ({
          value: String(index),
          label: (
            <>
              <Picture icon={each.icon} icons={data.icons} small />
              <span dir="auto">{each.title}</span>
            </>
          ),
        }))}
      />
      {data.tabs.map((each, index) => (
        <TabPanel
          key={each.id}
          id={id}
          value={String(index)}
          shown={String(index) === tab}
          className={styles.panel}
        >
          {String(index) === tab && (
            <>
              <div className={styles.tools}>
                <span className={styles.count}>
                  {t.count({ done: each.done, total: each.total })}
                </span>
                <Segmented<Show>
                  label={t.show}
                  compact
                  value={show}
                  onChange={setShow}
                  options={[
                    { value: 'all', label: t.showAll },
                    { value: 'left', label: t.showLeft },
                    { value: 'taken', label: t.showTaken },
                  ]}
                />
              </div>
              {items.length === 0 ? (
                <p className={styles.muted}>{show === 'taken' ? t.noneTaken : t.noneLeft}</p>
              ) : (
                <ul className={[styles.list, styles.grid].join(' ')}>
                  {items.map((item) => (
                    <li key={item.id}>
                      <AdvancementCard item={item} icons={data.icons} />
                    </li>
                  ))}
                </ul>
              )}
            </>
          )}
        </TabPanel>
      ))}
    </Dialog>
  );
}

/** An item's picture as the core drew it; for one it could not draw (a chest), its
 * trophy's own shape; else one of ours. */
export function Picture({
  icon,
  icons,
  secret = false,
  muted = false,
  small = false,
}: {
  icon: string | null;
  icons: Record<string, string>;
  secret?: boolean;
  muted?: boolean;
  small?: boolean;
}) {
  const drawn = icon === null || !Object.hasOwn(icons, icon) ? undefined : icons[icon];
  const own = useUndrawnPicture(drawn === undefined && !secret ? icon : null);
  const src = drawn ?? own ?? undefined;
  if (small) {
    return src === undefined ? null : <img className={styles.tabIcon} src={src} alt="" />;
  }
  return (
    <span className={[styles.picture, muted && styles.mutedPicture].filter(Boolean).join(' ')}>
      {secret ? (
        <Icon name="help" />
      ) : src === undefined ? (
        <Icon name="star" />
      ) : (
        <img src={src} alt="" />
      )}
    </span>
  );
}

/** One advancement: its picture, title with its kind, description, and a mark when taken.
 * The achievements screen shows it too, with where and when it was taken. */
export function AdvancementCard({
  item,
  icons,
  plain = false,
  place,
  reward,
  onOpen,
}: {
  item: AdvancementItem;
  icons: Record<string, string>;
  /** In "What's next": none is taken, so no mark and no grey. */
  plain?: boolean;
  /** Where and when it was first taken: the world, the installation and the day. */
  place?: string | undefined;
  reward?: ReactNode;
  /** Opens a detail / 3D try-on dialog when the card is clicked. */
  onOpen?: (() => void) | undefined;
}) {
  const secret = item.title === null;
  const interactive = onOpen !== undefined;
  const titleText = item.title ?? t.secret;
  return (
    <div
      className={[styles.card, interactive && styles.cardInteractive].filter(Boolean).join(' ')}
      onClick={
        interactive
          ? (event) => {
              if ((event.target as Element).closest('details, summary, button, a') !== null) return;
              onOpen();
            }
          : undefined
      }
    >
      <Picture icon={item.icon} icons={icons} secret={secret} muted={!plain && !item.done} />
      <div className={styles.words}>
        <span className={styles.titleLine}>
          {interactive ? (
            <button type="button" className={styles.titleButton} onClick={onOpen} dir="auto">
              {titleText}
            </button>
          ) : (
            <span className={styles.title} dir="auto">
              {titleText}
            </span>
          )}
          {item.frame === 'goal' && <Tag>{t.goal}</Tag>}
          {item.frame === 'challenge' && <Tag>{t.challenge}</Tag>}
        </span>
        <span className={styles.description} dir="auto">
          {secret ? t.secretHint : item.description}
        </span>
        {place !== undefined && (
          <span className={styles.place} dir="auto">
            {place}
          </span>
        )}
        {item.parts !== null &&
          !item.done &&
          (item.left !== undefined && item.left.length > 0 && !plain ? (
            <details className={styles.left}>
              <summary>
                <span className={styles.parts}>
                  {t.parts({ taken: item.parts[0], all: item.parts[1] })}
                </span>
                <span className={styles.leftLink}>{t.partsLeft}</span>
              </summary>
              <ul className={styles.leftList}>
                {item.left.map((part, index) => (
                  <li key={index}>
                    {part.icon !== null && icons[part.icon] !== undefined ? (
                      <Picture icon={part.icon} icons={icons} small />
                    ) : (
                      item.left?.some((p) => p.icon !== null) && (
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
              {t.parts({ taken: item.parts[0], all: item.parts[1] })}
            </span>
          ))}
      </div>
      {reward}
      {item.done && !plain && reward === undefined && (
        <span className={styles.done}>
          <Icon name="check" />
          <span className={a11y.visuallyHidden}>{t.taken}</span>
        </span>
      )}
    </div>
  );
}
