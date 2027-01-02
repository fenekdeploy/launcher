import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import type { SteamOutcome, SteamState } from '../../lib/contracts';
import { ipc, saidAs } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { drawCovers, type CoverMark } from './covers';

const t = strings.steam;

/** What a tile starts: an installation, or (null id) the launcher. */
export interface SteamTarget {
  instanceId: string | null;
  name: string;
  /** The line under the name on the covers (the version). */
  label: string;
  mark: CoverMark;
}

interface SteamDialogProps {
  target: SteamTarget;
  mode: 'add' | 'remove';
  steam: SteamState;
  /** The result, to say where the dialog was opened from. */
  onDone: (message: string) => void;
  onClose: () => void;
}

/** What a failed outcome says. */
function failure(outcome: Exclude<SteamOutcome, 'done'>): string {
  if (outcome === 'steamOpen') return t.stillOpen;
  if (outcome === 'unreadable') return t.unreadable;
  return t.failed;
}

/**
 * Adds a tile to Steam or takes it out. Steam rewrites its list while it runs,
 * so while it is open the button closes it for a few seconds (`Close Steam and add`);
 * on macOS the player quits it. The covers are drawn here and checked by the core.
 */
export function SteamDialog({ target, mode, steam, onDone, onClose }: SteamDialogProps) {
  const bodyId = useId();
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const launcher = target.instanceId === null;
  const add = mode === 'add';
  const title = add
    ? launcher
      ? t.addLauncherTitle
      : t.addTitle({ name: target.name })
    : t.removeTitle({ name: target.name });
  const blockedOnMac = steam.running && !steam.canClose;
  const action =
    steam.running && steam.canClose
      ? add
        ? t.closeAndAdd
        : t.closeAndRemove
      : add
        ? t.add
        : t.remove;
  const run = async () => {
    if (pending) return;
    setPending(true);
    setProblem(null);
    try {
      const outcome = add
        ? await ipc.steamAdd(
            target.instanceId,
            await drawCovers(target.name, target.label, target.mark).catch(() => null),
            true,
          )
        : await ipc.steamRemove(target.instanceId, true);
      setPending(false);
      if (outcome === 'done') {
        onDone(
          add
            ? launcher
              ? t.launcherAdded
              : t.added({ name: target.name })
            : t.removed({ name: target.name }),
        );
        return;
      }
      setProblem(failure(outcome));
    } catch (e) {
      setPending(false);
      setProblem(saidAs(t.failed, e));
    }
  };
  return (
    <Dialog title={title} describedBy={bodyId} closable={!pending} onClose={onClose}>
      <div id={bodyId} className={dialog.body}>
        <p>{add ? (launcher ? t.addLauncherBody : t.addBody) : t.removeBody}</p>
        {steam.running && <p>{blockedOnMac ? t.steamOpenMac : t.steamOpen}</p>}
      </div>
      {problem !== null && <Notice tone="danger">{problem}</Notice>}
      <div className={dialog.actions}>
        <Button
          variant="primary"
          size="small"
          aria-disabled={pending || undefined}
          onClick={() => {
            void run();
          }}
        >
          {pending ? (add ? t.working : t.removing) : action}
        </Button>
        <Button
          size="small"
          aria-disabled={pending || undefined}
          onClick={() => {
            if (!pending) onClose();
          }}
        >
          {t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}
