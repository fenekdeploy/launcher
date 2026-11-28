import { useEffect, useState, type ReactNode } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import type { AppSnapshot, WorldReminder } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { Cell } from './Card';
import { hideMemory, memoryNow, type Memory } from './memories';
import { isMuted, mute } from './mutedWorlds';
import { MemoryCard, WorldBackupCard } from './WorldCards';

/** What the world cards can open. */
export interface WorldActions {
  /** The Backups page. */
  onOpenBackups: () => void;
  /** Screenshots, at an installation's shot. */
  onOpenScreenshot: (instanceId: string, file: string) => void;
}

const off = (label: string, turnOff: () => void): MenuItem => ({
  kind: 'item',
  key: 'off',
  label,
  onSelect: turnOff,
});

/**
 * The feed's cards about the player's own worlds: one reminder for the
 * world played lately without a recent backup, and now and then a screenshot taken
 * a month or a year ago. Asked for when the feed shows and on Refresh; nothing when
 * they are off.
 */
export function useWorldCells(
  snapshot: AppSnapshot,
  refreshes: number,
  { onOpenBackups, onOpenScreenshot }: WorldActions,
): ReactNode[] {
  const feed = snapshot.settings.feed;
  const backupsOn = feed.worldBackups;
  const memoriesOn = feed.memories;
  const [reminders, setReminders] = useState<WorldReminder[]>([]);
  const [memory, setMemory] = useState<Memory | null>(null);
  // Muting a world or hiding the shot draws the cards again.
  const [, setChanged] = useState(0);

  useEffect(() => {
    if (!backupsOn) return;
    let live = true;
    ipc
      .feedWorldBackups()
      .then((found) => {
        if (live) setReminders(Array.isArray(found) ? found : []);
      })
      .catch(() => {
        if (live) setReminders([]);
      });
    return () => {
      live = false;
    };
  }, [backupsOn, refreshes]);

  const instanceIds = snapshot.instances.map((i) => i.id).join(',');
  useEffect(() => {
    if (!memoriesOn) return;
    let live = true;
    ipc
      .listScreenshots()
      .then((gallery) => {
        if (!live) return;
        const ids = new Set(instanceIds.split(',').filter(Boolean));
        // A test core may answer nothing.
        const shaped =
          (gallery as unknown) !== null &&
          Array.isArray((gallery as Partial<typeof gallery>).installations);
        setMemory(shaped ? memoryNow(gallery, ids) : null);
      })
      .catch(() => {
        if (live) setMemory(null);
      });
    return () => {
      live = false;
    };
  }, [memoriesOn, refreshes, instanceIds]);

  const cells: ReactNode[] = [];
  const t = strings.feed.worlds;
  const due = backupsOn
    ? reminders.filter(
        (r) =>
          snapshot.instances.some((i) => i.id === r.instanceId) && !isMuted(r.instanceId, r.world),
      )
    : [];
  const first = due[0];
  if (first !== undefined) {
    const busy =
      snapshot.activeOperation !== null || snapshot.currentRun?.instanceId === first.instanceId;
    const menu: MenuItem[] = [
      {
        kind: 'item',
        key: 'mute',
        label: t.muteWorld,
        onSelect: () => {
          mute(first.instanceId, first.world);
          setChanged((n) => n + 1);
        },
      },
      { kind: 'item', key: 'open', label: t.openBackups, onSelect: onOpenBackups },
      { kind: 'separator', key: 's' },
      off(t.turnOff, () => {
        void ipc.setAppSettings({ feed: { worldBackups: false } }).catch(() => undefined);
      }),
    ];
    cells.push(
      <Cell key={`worlds:backup:${first.instanceId}/${first.world}`}>
        <WorldBackupCard
          reminder={first}
          others={due.length - 1}
          busy={busy}
          keep={snapshot.settings.backupKeep}
          menu={menu}
          onOpenBackups={onOpenBackups}
        />
      </Cell>,
    );
  }

  const instance =
    memoriesOn && memory !== null
      ? snapshot.instances.find((i) => i.id === memory.instanceId)
      : undefined;
  if (memory !== null && instance !== undefined) {
    const m = strings.feed.memories;
    const menu: MenuItem[] = [
      {
        kind: 'item',
        key: 'hide',
        label: m.hide,
        onSelect: () => {
          hideMemory();
          setMemory(null);
        },
      },
      { kind: 'separator', key: 's' },
      off(m.turnOff, () => {
        void ipc.setAppSettings({ feed: { memories: false } }).catch(() => undefined);
      }),
    ];
    cells.push(
      <Cell key={`worlds:memory:${memory.instanceId}/${memory.shot.file}`}>
        <MemoryCard
          memory={memory}
          instanceName={instance.displayName}
          menu={menu}
          onOpen={() => {
            onOpenScreenshot(memory.instanceId, memory.shot.file);
          }}
        />
      </Cell>,
    );
  }
  return cells;
}
