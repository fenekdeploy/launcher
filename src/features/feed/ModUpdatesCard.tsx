import { useState } from 'react';
import { ProgressBar } from '../../components/ProgressBar';
import type { MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import type {
  FeedModUpdate,
  FeedPackUpdate,
  FeedUpdatesCard,
  InstanceSummary,
  ModsVersion,
} from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { PackDialog } from '../mods/PackDialog';
import { withCopy } from '../undo/copyGuard';
import { useRestorePoint } from '../undo/restorePoint';
import { UndoChange } from '../undo/UndoChange';
import { updateEach } from '../mods/updateAll';
import { PersonalFrame } from './PersonalFrame';
import { versionPair } from './versionPair';
import { relativeTime } from './when';
import { setUpdateRun, useUpdateRun } from './updateRuns';
import styles from './Personal.module.css';
import { gameVersionName } from '../../lib/format';

const t = strings.feed.updates;
/** Files named on the card; the rest are counted. */
const SHOWN = 3;

export type HideScope = 'versions' | 'instance';

interface CardActions {
  onOpenMods: (instanceId: string) => void;
  onPlay: (instanceId: string) => void;
  onHide: (instanceId: string, scope: HideScope) => void;
  /** Turns these cards off in Settings → Feed. */
  onTurnOff: () => void;
  /** Something changed the installation: the cards are asked for again. */
  onChanged: () => void;
}

interface Props extends CardActions {
  card: FeedUpdatesCard;
  instance: InstanceSummary;
  /** The game of this installation runs, or something else holds it. */
  held: boolean;
}

function since(seconds: number): string {
  return seconds > 0 ? relativeTime(new Date(seconds * 1000).toISOString()) : '';
}

function gameLine(instance: InstanceSummary): string {
  const parts = [`Minecraft ${gameVersionName(instance.versionId)}`];
  if (instance.loader !== null) parts.push(strings.loaders.names[instance.loader.kind]);
  return parts.join(' · ');
}

/** From which version to which, without the game and the loader the card's line names. */
function Versions({ update, game }: { update: FeedModUpdate; game: string }) {
  const { from, to } = versionPair(update.fromNumber, update.toNumber, game);
  return (
    <span className={styles.fileVersion} dir="ltr">
      {from !== '' && `${from} → `}
      <b>{to}</b>
    </span>
  );
}

function Files({ updates, game }: { updates: readonly FeedModUpdate[]; game: string }) {
  const rest = updates.slice(SHOWN);
  return (
    <ul className={styles.files}>
      {updates.slice(0, SHOWN).map((update) => (
        <li key={update.path} className={styles.file}>
          {update.icon !== null ? (
            <img className={styles.fileIcon} src={update.icon} alt="" loading="lazy" />
          ) : (
            <span className={styles.fileBlank} aria-hidden="true" />
          )}
          <span className={styles.fileText}>
            <span className={styles.fileName} dir="auto">
              {update.title}
            </span>
            <Versions update={update} game={game} />
          </span>
        </li>
      ))}
      {rest.length > 0 && (
        <li className={styles.moreFiles}>
          {t.more({
            count: rest.length,
            names: rest
              .slice(0, 3)
              .map((u) => isolate(u.title))
              .join(', '),
          })}
        </li>
      )}
    </ul>
  );
}

function hideEntries(
  instanceId: string,
  { onHide, onTurnOff }: Pick<CardActions, 'onHide' | 'onTurnOff'>,
  extra: MenuItem[] = [],
): MenuItem[] {
  return [
    ...extra,
    {
      kind: 'item',
      key: 'hide-versions',
      label: t.hideVersions,
      onSelect: () => {
        onHide(instanceId, 'versions');
      },
    },
    {
      kind: 'item',
      key: 'hide-instance',
      label: t.hideInstance,
      onSelect: () => {
        onHide(instanceId, 'instance');
      },
    },
    { kind: 'separator', key: 'sep' },
    { kind: 'item', key: 'off', label: t.turnOff, onSelect: onTurnOff },
  ];
}

/**
 * An installation's newer mods, resource packs and shaders: the first three,
 * Update all and Details; while it updates, how far it is; after it, Play and Undo
 * until the game runs well with the new files.
 */
export function ModUpdatesCard({ card, instance, held, ...actions }: Props) {
  const id = instance.id;
  const name = isolate(instance.displayName);
  const run = useUpdateRun(id);
  const [problem, setProblem] = useState<string | null>(null);
  const updating = run !== undefined && !run.finished;
  const updated = run?.finished === true ? run : null;
  const kept = card.keptAt !== null;
  const offered = card.updates;
  const done = updated !== null || (kept && offered.length === 0);

  const updateAll = async () => {
    setProblem(null);
    const steps = offered;
    setUpdateRun(id, {
      total: steps.length,
      done: 0,
      failed: 0,
      current: steps[0]?.title ?? '',
      finished: false,
      copying: true,
    });
    try {
      await withCopy(id, (withoutCopy) =>
        ipc.modsKeepOld({ instanceId: id, paths: steps.map((s) => s.path), withoutCopy }),
      );
    } catch (e: unknown) {
      setUpdateRun(id, null);
      setProblem(describeIpcError(e));
      return;
    }
    setUpdateRun(id, {
      total: steps.length,
      done: 0,
      failed: 0,
      current: steps[0]?.title ?? '',
      finished: false,
    });
    let failed: number;
    try {
      ({ failed } = await updateEach(
        id,
        steps,
        (doneNow, failedNow) => {
          setUpdateRun(id, {
            total: steps.length,
            done: doneNow,
            failed: failedNow,
            current: steps[doneNow]?.title ?? '',
            finished: false,
          });
        },
        true,
      ));
    } catch (e: unknown) {
      setUpdateRun(id, null);
      setProblem(describeIpcError(e));
      return;
    }
    setUpdateRun(id, {
      total: steps.length,
      done: steps.length,
      failed,
      current: '',
      finished: true,
    });
    actions.onChanged();
  };

  // "Put back as it was": the point the core keeps for a week.
  const point = useRestorePoint(id, card.keptAt);
  const undone = () => {
    setUpdateRun(id, null);
    actions.onChanged();
  };

  const menu = updating ? [] : hideEntries(id, actions);

  if (done) {
    const count = updated === null ? null : updated.total - updated.failed;
    return (
      <PersonalFrame
        when={since(card.keptAt ?? card.foundAt)}
        menu={menu}
        picture={<InstanceTile id={id} size={40} />}
        title={count === null ? t.doneKept({ name }) : t.doneTitle({ name, count })}
        line={gameLine(instance)}
      >
        {updated !== null && updated.failed > 0 && (
          <p className={styles.note}>{t.failedNote({ count: updated.failed })}</p>
        )}
        {problem !== null && (
          <p className={styles.problem} role="alert">
            {problem}
          </p>
        )}
        <div className={styles.actions}>
          <Button
            variant="primary"
            disabled={held}
            onClick={() => {
              actions.onPlay(id);
            }}
          >
            <Icon name="play" size={18} /> {t.play}
          </Button>
          {point !== null && (
            <UndoChange instanceId={id} point={point} held={held} quiet onDone={undone} />
          )}
          {updated !== null && updated.failed > 0 && (
            <Button
              variant="ghost"
              onClick={() => {
                actions.onOpenMods(id);
              }}
            >
              {t.details}
            </Button>
          )}
        </div>
        {held && <p className={styles.hint}>{t.afterGame}</p>}
      </PersonalFrame>
    );
  }

  return (
    <PersonalFrame
      when={since(card.foundAt)}
      menu={menu}
      picture={<InstanceTile id={id} size={40} />}
      title={t.title({ name, count: offered.length })}
      line={`${gameLine(instance)} · ${t.fits}`}
    >
      <Files updates={offered} game={instance.versionId} />
      {updating && (
        <div className={styles.progress}>
          <ProgressBar value={run.done} max={run.total} label={t.updatingButton} />
          <span className={styles.progressText} aria-live="polite">
            {run.copying === true
              ? strings.undoChange.copying
              : t.updating({
                  current: Math.min(run.done + 1, run.total),
                  total: run.total,
                  title: isolate(run.current),
                })}
          </span>
        </div>
      )}
      {problem !== null && (
        <p className={styles.problem} role="alert">
          {problem}
        </p>
      )}
      <div className={styles.actions}>
        {updating ? (
          <Button disabled aria-busy>
            {t.updatingButton}
          </Button>
        ) : (
          <>
            <Button variant="primary" disabled={held} onClick={() => void updateAll()}>
              <Icon name="update" size={18} /> {t.updateAll}
            </Button>
            <Button
              onClick={() => {
                actions.onOpenMods(id);
              }}
            >
              {t.details}
            </Button>
          </>
        )}
      </div>
      {held && !updating && <p className={styles.hint}>{t.afterGame}</p>}
    </PersonalFrame>
  );
}

/**
 * A newer version of the modpack an installation was made from: Update the modpack
 * opens the same dialog as the Mods tab, which keeps a backup first.
 */
export function PackUpdateCard({
  card,
  pack,
  instance,
  held,
  ...actions
}: Props & { pack: FeedPackUpdate }) {
  const [version, setVersion] = useState<ModsVersion | null>(null);
  const [looking, setLooking] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const id = instance.id;

  const open = () => {
    setLooking(true);
    setProblem(null);
    // A pack shared by a code is not on the catalog's pages: its version is asked by itself.
    const code = pack.code ?? null;
    const found =
      code === null
        ? ipc
            .modsVersions(pack.projectId, instance.versionId, null)
            .then((list) => list.find((v) => v.id === pack.toVersionId))
        : ipc.modsVersion(pack.toVersionId);
    found
      .then((wanted) => {
        if (wanted === undefined) actions.onOpenMods(id);
        else setVersion(wanted);
      })
      .catch((e: unknown) => {
        setProblem(describeIpcError(e));
      })
      .finally(() => {
        setLooking(false);
      });
  };

  return (
    <PersonalFrame
      when={since(card.foundAt)}
      menu={hideEntries(id, actions)}
      picture={<InstanceTile id={id} size={40} />}
      title={t.packTitle({ title: isolate(pack.title) })}
      line={
        <>
          {pack.code != null ? (
            t.packByCode({ code: isolate(pack.code) })
          ) : (
            <span dir="ltr">
              {pack.fromNumber !== '' && `${pack.fromNumber} → `}
              {pack.toNumber}
            </span>
          )}
          {` · ${gameLine(instance)}`}
        </>
      }
    >
      {problem !== null && (
        <p className={styles.problem} role="alert">
          {problem}
        </p>
      )}
      <div className={styles.actions}>
        <Button
          variant="primary"
          disabled={held || looking}
          aria-busy={looking || undefined}
          onClick={open}
        >
          <Icon name="update" size={18} /> {t.packUpdate}
        </Button>
        <Button
          onClick={() => {
            actions.onOpenMods(id);
          }}
        >
          {t.details}
        </Button>
      </div>
      {held && <p className={styles.hint}>{t.afterGame}</p>}
      {version !== null && (
        <PackDialog
          title={pack.title}
          version={version}
          updating={instance}
          share={pack.code ?? null}
          onClose={() => {
            setVersion(null);
          }}
          onDone={() => {
            actions.onChanged();
          }}
        />
      )}
    </PersonalFrame>
  );
}
