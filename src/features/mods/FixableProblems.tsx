import { type ReactNode, useEffect, useRef, useState } from 'react';
import dialog from '../../components/Dialog.module.css';
import { Button } from '../../components/Button';
import rows from '../../components/ButtonRow.module.css';
import { Icon } from '../../components/Icon';
import type { InstanceSummary, ModsFix, ModsSetProblem } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { AddDialog } from './AddDialog';
import { isolate } from './helpers';
import { Problems } from './Problems';
import styles from './Mods.module.css';

/** What a jar needs that is not a mod: the game, a loader, Java. */
const NOT_MODS = new Set([
  'minecraft',
  'java',
  'fabricloader',
  'quilt_loader',
  'forge',
  'neoforge',
]);
/** Mods looked up in the catalog at most for one list. */
const LOOKED_UP = 8;

/** The mods a list names as missing or of the wrong version, each once. */
function wanted(problems: ModsSetProblem[]): string[] {
  const ids = problems
    .filter(
      (p) =>
        (p.kind === 'missing' ||
          p.kind === 'wrong' ||
          p.kind === 'other_loader' ||
          (p.kind === 'known_broken' && p.fix !== 'off')) &&
        p.id !== '' &&
        !NOT_MODS.has(p.id),
    )
    .map((p) => p.id);
  return [...new Set(ids)].slice(0, LOOKED_UP);
}

/**
 * The catalog's mod for each one the jars say is missing or of the wrong version, for
 * this installation's Minecraft version and loader (the crash window's `modsFix`). Only
 * what the catalog has; offline, none.
 */
function useFixes(
  instanceId: string,
  problems: ModsSetProblem[],
): { found: ReadonlyMap<string, ModsFix>; loading: boolean } {
  const ids = wanted(problems);
  const key = `${instanceId} ${ids.join(' ')}`;
  const [got, setGot] = useState<{ key: string; found: ReadonlyMap<string, ModsFix> } | null>(null);
  useEffect(() => {
    if (ids.length === 0) return;
    let live = true;
    void Promise.all(
      ids.map((id) =>
        ipc
          .modsFix(instanceId, id)
          .then((fix) => (fix === null ? null : ([id, fix] as const)))
          // Offline or the catalog does not answer: that row only tells.
          .catch(() => null),
      ),
    ).then((answers) => {
      if (!live) return;
      setGot({ key, found: new Map(answers.filter((a) => a !== null)) });
    });
    return () => {
      live = false;
    };
    // The key is the installation and the mods asked about.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  if (got?.key === key) return { found: got.found, loading: false };
  return { found: new Map(), loading: ids.length > 0 };
}

/**
 * The jars' problems with what the catalog can do about them: a missing
 * mod gets "Install", one of the wrong version "Update", and with several
 * "Install all missing" goes through them one after another. Each still shows
 * what it brings before "Downloads" takes it; `onChanged` comes once the queue
 * is through with all of them and any went in.
 */
export function FixableProblems({
  instance,
  problems,
  plain = false,
  onChanged,
  known,
  foot,
}: {
  instance: InstanceSummary;
  problems: ModsSetProblem[];
  plain?: boolean;
  onChanged: () => void;
  /** Only versions known to break the game, before Play: one button puts them
   * all right, beside the window's own `actions`. */
  known?: { actions: ReactNode } | undefined;
  /** The window before Play: its buttons, led by the one that puts everything right (null
   * when the catalog has nothing to offer), and the problems as rows. */
  foot?: ((fix: ReactNode) => ReactNode) | undefined;
}) {
  const t = strings.mods.problems;
  // Until the catalog answers, "put it right" would turn off what it could update.
  const { found, loading } = useFixes(instance.id, problems);
  const [queue, setQueue] = useState<ModsFix[]>([]);
  // What the queue does with each mod queued from here, while the dialogs go on.
  const queued = useRef<Promise<boolean>[]>([]);
  // Whether the dialog now open queued its mod.
  const done = useRef(false);
  const fixes = [...found.values()];
  const first = fixes[0];
  const updates = fixes.some((fix) => fix.installed !== null);
  const start = (list: ModsFix[]) => {
    done.current = false;
    queued.current = [];
    setQueue(list);
  };
  const current = queue[0];
  const [turning, setTurning] = useState(false);
  const turnOff = (list: ModsSetProblem[]) => {
    const paths = list.flatMap((p) => (p.file === undefined ? [] : [p.file]));
    if (paths.length === 0 || turning) return;
    setTurning(true);
    void ipc
      .modsSetEnabledMany(instance.id, paths, false)
      .then(
        () => {
          onChanged();
        },
        () => undefined,
      )
      .finally(() => {
        setTurning(false);
      });
  };
  // Before Play: the catalog's version for each that has one, the rest turned off.
  const fixAll = () => {
    const off = problems.filter((p) => p.fix === 'off' || !found.has(p.id));
    const take = problems.flatMap((p) => {
      const fix = p.fix === 'off' ? undefined : found.get(p.id);
      return fix === undefined ? [] : [fix];
    });
    if (off.length > 0) turnOff(off);
    if (take.length > 0) start(take);
  };
  const lc = strings.mods.launchCheck;
  const one = problems.length === 1 ? problems[0] : undefined;
  const oneFix = one === undefined || one.fix === 'off' ? undefined : found.get(one.id);
  const primary =
    one === undefined
      ? lc.fixPlay
      : oneFix === undefined
        ? lc.playOff
        : (one.fix === 'older' ? lc.playOlder : lc.playNewer)({ n: isolate(oneFix.number) });
  return (
    <>
      <Problems
        problems={problems}
        plain={plain}
        known={known !== undefined}
        asRows={foot !== undefined}
        fixes={{
          found,
          busy: current !== undefined || turning,
          ...(instance.loader === null
            ? {}
            : {
                loader:
                  (strings.mods.loaderNames as Record<string, string | undefined>)[
                    instance.loader.kind
                  ] ?? instance.loader.kind,
              }),
          onTurnOff: (problem) => {
            turnOff([problem]);
          },
          onFix: (fix) => {
            start([fix]);
          },
          footer: known === undefined && foot === undefined && fixes.length > 1 && (
            <div className={styles.problemActions}>
              <Button
                size="small"
                variant="secondary"
                className={rows.fill}
                aria-disabled={current !== undefined || undefined}
                onClick={() => {
                  if (current === undefined) start(fixes);
                }}
              >
                <Icon name="downloads" size={16} />
                {(updates ? t.fixAll : t.installAll)({ count: fixes.length })}
              </Button>
            </div>
          ),
        }}
      />
      {foot?.(
        loading ? (
          <Button variant="primary" size="small" aria-disabled aria-busy>
            {t.looking}
          </Button>
        ) : first === undefined ? null : (
          <Button
            variant="primary"
            size="small"
            aria-disabled={current !== undefined || turning || undefined}
            onClick={() => {
              if (current === undefined && !turning) start(fixes);
            }}
          >
            {fixes.length > 1
              ? (updates ? t.fixAll : t.installAll)({ count: fixes.length })
              : (first.installed === null ? t.install : t.update)({ title: isolate(first.title) })}
          </Button>
        ),
      )}
      {known !== undefined && (
        <div className={dialog.actions}>
          <Button
            variant="primary"
            size="small"
            aria-disabled={current !== undefined || turning || loading || undefined}
            onClick={() => {
              if (current === undefined && !turning && !loading) fixAll();
            }}
          >
            {primary}
          </Button>
          {known.actions}
        </div>
      )}
      {current !== undefined && (
        <AddDialog
          key={current.versionId}
          target={{
            instance,
            versionId: current.versionId,
            title: current.title,
            kind: 'mod',
            replaces: current.replaces,
            world: null,
          }}
          onQueued={(over) => {
            done.current = true;
            queued.current.push(over);
          }}
          onClose={() => {
            // Closed without queueing its mod: the rest wait for another press.
            const next = done.current ? queue.slice(1) : [];
            done.current = false;
            setQueue(next);
            if (next.length > 0) return;
            const all = queued.current;
            queued.current = [];
            void Promise.all(all).then((went) => {
              if (went.some(Boolean)) onChanged();
            });
          }}
        />
      )}
    </>
  );
}
