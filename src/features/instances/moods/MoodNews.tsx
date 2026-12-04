import { useEffect, useId, useState } from 'react';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import type {
  ContentWork,
  InstanceSummary,
  ModsMoodNews,
  ModsMoodProgress,
  ModsMoodReport,
} from '../../../lib/contracts';
import { ipc, onModsMoodProgress } from '../../../lib/ipc';
import { isolate, strings } from '../../../lib/strings';
import { useCommand } from '../../../lib/useCommand';
import { ProjectIcon } from '../../mods/CatalogTile';
import mods from '../../mods/Mods.module.css';
import { noteOf, titleOf } from './useMoods';
import styles from './MoodNews.module.css';
import { enqueueContent, whenContentOver } from '../../downloads/contentJobs';

const t = strings.instances.moods.news;

interface MoodNewsProps {
  instance: InstanceSummary;
  /** Bumped by the page after a change to the installation: asked again. */
  revision: number;
  /** Something on the page puts files in or takes them out: nothing starts here. */
  held: boolean;
  /** After a block went in or the set was updated: the page reads the folder again. */
  onChanged: () => void;
}

/** What a report says besides what went in: the versions that did not go in. */
function skippedOf(report: ModsMoodReport): number {
  return report.skipped.filter((s) => s.reason !== 'there').length;
}

/**
 * An installation by mood on its page (stage 5), beside the pack card: "New for
 * the build" offers a block of its mood (at most once a week; "No, thanks" never again), and
 * "Installation update available" when its set has mods in other versions. Both back the
 * installation up first, in the core. Offline, or without a mood, it shows nothing.
 */
export function MoodNews({ instance, revision, held, onChanged }: MoodNewsProps) {
  const id = instance.id;
  const addonId = useId();
  const updateId = useId();
  const [news, setNews] = useState<{ id: string; data: ModsMoodNews } | null>(null);
  const [asked, setAsked] = useState(0);
  const [declined, setDeclined] = useState<ReadonlySet<string>>(new Set());
  const [said, setSaid] = useState<string | null>(null);
  const [progress, setProgress] = useState<ModsMoodProgress | null>(null);
  const decline = useCommand((requestId: string, block: string) =>
    ipc.modsMoodDecline({ instanceId: id, block }, requestId),
  );
  // A block and the set's update run in the content queue: "Downloads" shows
  // them, and a failed copy of the worlds is offered again there without the copy.
  const queued = async (title: string, work: ContentWork) => {
    const job = await enqueueContent(id, title, work);
    const last = await whenContentOver(job);
    if (last?.state === 'failed' && last.error !== null)
      throw Object.assign(new Error(last.error.message), last.error);
    return last?.state === 'done' ? { skipped: last.failed } : undefined;
  };
  const add = useCommand((_requestId: string, block: string, title: string) =>
    queued(title, { kind: 'mood_add', block }),
  );
  const update = useCommand(() => queued('', { kind: 'mood_update' }));
  const running = add.pending || update.pending;
  const locked = held || running || instance.busy;

  useEffect(() => {
    let live = true;
    ipc
      .modsMoodNews(id)
      .then((data) => {
        if (live) setNews({ id, data });
      })
      .catch(() => {
        // Offline or the catalog cannot answer: nothing to offer.
        if (live) setNews(null);
      });
    return () => {
      live = false;
    };
  }, [id, revision, asked]);

  useEffect(() => {
    if (!running) return undefined;
    return onModsMoodProgress((p) => {
      if (p.instanceId === id) setProgress(p);
    });
  }, [running, id]);

  const data = news?.id === id ? news.data : null;
  const addon = data?.addon !== null && data?.addon !== undefined ? data.addon : null;
  const offered = addon !== null && !declined.has(addon.key) ? addon : null;
  const updates = data?.updates ?? 0;
  const error = add.error ?? update.error ?? decline.error;
  if (offered === null && updates === 0 && said === null && error === null) return null;

  const done = (report: ModsMoodReport | { skipped: number } | undefined, line: string) => {
    setProgress(null);
    if (report === undefined) return;
    const skipped = 'added' in report ? skippedOf(report) : report.skipped;
    setSaid(skipped > 0 ? `${line} ${strings.instances.moods.skipped({ count: skipped })}` : line);
    setAsked((n) => n + 1);
    onChanged();
  };
  const title = offered === null ? '' : titleOf(offered);
  const note = offered === null ? '' : noteOf(offered);
  const counting =
    progress !== null && progress.total > 0
      ? t.progress({ done: progress.done, total: progress.total })
      : null;

  return (
    <>
      {offered !== null && (
        <section className={mods.packCard} aria-labelledby={addonId}>
          <ProjectIcon
            hit={{ icon: offered.picture, title, slug: offered.key }}
            className={mods.packIcon}
          />
          <h3 id={addonId} className={[mods.itemName, styles.title].join(' ')}>
            {t.addon({
              name: isolate(title),
              mods: strings.instances.moods.mods({ count: offered.mods }),
            })}
          </h3>
          <span className={mods.itemMeta}>{note === '' ? t.addonHint : note}</span>
          {offered.world && (
            <span className={[mods.packCardWide, styles.quiet].join(' ')}>
              <Icon name="mountains" size={16} />
              {t.addonWorld}
            </span>
          )}
          {note !== '' && (
            <span className={[mods.packCardWide, styles.quiet].join(' ')}>{t.addonHint}</span>
          )}
          <span className={mods.itemActions}>
            <Button
              variant="primary"
              size="small"
              aria-describedby={addonId}
              disabled={instance.busy}
              aria-disabled={locked || undefined}
              aria-busy={add.pending || undefined}
              onClick={() => {
                if (locked) return;
                setSaid(null);
                update.reset();
                decline.reset();
                void add.run(offered.key, title).then((report) => {
                  done(report, t.added({ name: isolate(title) }));
                });
              }}
            >
              <Icon name="plus" size={16} />
              {add.pending ? t.adding : t.add}
            </Button>
            <Button
              variant="ghost"
              size="small"
              aria-describedby={addonId}
              disabled={instance.busy}
              aria-disabled={locked || undefined}
              onClick={() => {
                if (locked) return;
                setSaid(null);
                add.reset();
                update.reset();
                // Hidden at once; an error brings nothing back, it is only said.
                setDeclined((d) => new Set([...d, offered.key]));
                void decline.run(offered.key);
              }}
            >
              {t.decline}
            </Button>
          </span>
          {add.pending && counting !== null && (
            <p role="status" className={[mods.packCardWide, styles.quiet].join(' ')}>
              {counting}
            </p>
          )}
        </section>
      )}
      {updates > 0 && (
        <section className={mods.packCard} aria-labelledby={updateId}>
          <span className={[mods.packIcon, styles.glyph].join(' ')} aria-hidden="true">
            <Icon name="update" size={20} />
          </span>
          <h3 id={updateId} className={[mods.itemName, styles.title].join(' ')}>
            {t.update}
          </h3>
          <span className={mods.itemMeta}>{t.updateHint({ count: updates })}</span>
          <span className={mods.itemActions}>
            <Button
              size="small"
              aria-describedby={updateId}
              disabled={instance.busy}
              aria-disabled={locked || undefined}
              aria-busy={update.pending || undefined}
              onClick={() => {
                if (locked) return;
                setSaid(null);
                add.reset();
                decline.reset();
                void update.run().then((report) => {
                  done(report, t.updated);
                });
              }}
            >
              {update.pending ? t.updating : t.updateRun}
            </Button>
          </span>
          {update.pending && counting !== null && (
            <p role="status" className={[mods.packCardWide, styles.quiet].join(' ')}>
              {counting}
            </p>
          )}
        </section>
      )}
      {said !== null && (
        <p role="status" className={styles.said}>
          {said}
        </p>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
    </>
  );
}
