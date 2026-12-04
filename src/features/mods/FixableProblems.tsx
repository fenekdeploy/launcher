import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { InstanceSummary, ModsFix, ModsSetProblem } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { AddDialog } from './AddDialog';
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
    .filter((p) => (p.kind === 'missing' || p.kind === 'wrong') && !NOT_MODS.has(p.id))
    .map((p) => p.id);
  return [...new Set(ids)].slice(0, LOOKED_UP);
}

/**
 * The catalog's mod for each one the jars say is missing or of the wrong version, for
 * this installation's Minecraft version and loader (the crash window's `modsFix`). Only
 * what the catalog has; offline, none.
 */
function useFixes(instanceId: string, problems: ModsSetProblem[]): ReadonlyMap<string, ModsFix> {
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
  return got?.key === key ? got.found : new Map();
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
}: {
  instance: InstanceSummary;
  problems: ModsSetProblem[];
  plain?: boolean;
  onChanged: () => void;
}) {
  const t = strings.mods.problems;
  const found = useFixes(instance.id, problems);
  const [queue, setQueue] = useState<ModsFix[]>([]);
  // What the queue does with each mod queued from here, while the dialogs go on.
  const queued = useRef<Promise<boolean>[]>([]);
  // Whether the dialog now open queued its mod.
  const done = useRef(false);
  const fixes = [...found.values()];
  const updates = fixes.some((fix) => fix.installed !== null);
  const start = (list: ModsFix[]) => {
    done.current = false;
    queued.current = [];
    setQueue(list);
  };
  const current = queue[0];
  return (
    <>
      <Problems
        problems={problems}
        plain={plain}
        fixes={{
          found,
          busy: current !== undefined,
          onFix: (fix) => {
            start([fix]);
          },
          footer: fixes.length > 1 && (
            <div className={styles.problemActions}>
              <Button
                size="small"
                variant="secondary"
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
