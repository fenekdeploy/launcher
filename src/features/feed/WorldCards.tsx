import { ErrorLine } from '../../components/ErrorLine';
import { useState } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import type { BackupInfo, WorldReminder } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { galleryUrl } from '../gallery/galleryUrl';
import type { Memory } from './memories';
import { PersonalFrame } from './PersonalFrame';
import { plain } from './plain';
import styles from './Personal.module.css';
import { cardDate, relativeTime } from './when';

const t = strings.feed.worlds;
const WEEK_MS = 7 * 24 * 3600 * 1000;

/** Whole weeks since the last backup, two at least (it is due after 14 days). */
function weeksSince(iso: string, now: number = Date.now()): number {
  return Math.max(2, Math.floor((now - Date.parse(iso)) / WEEK_MS));
}

/** The world's own icon from the game, or its installation's tile. */
function WorldPicture({ reminder }: { reminder: WorldReminder }) {
  return reminder.icon !== undefined && reminder.icon.startsWith('data:image/png;base64,') ? (
    <img className={styles.worldIcon} src={reminder.icon} alt="" />
  ) : (
    <InstanceTile id={reminder.instanceId} size={40} />
  );
}

/**
 * A world played lately without a recent backup: Back up now, or back up
 * after every game. Done, it turns green until the next fresh look at the feed.
 */
export function WorldBackupCard({
  reminder,
  others,
  busy,
  keep,
  menu,
  onOpenBackups,
}: {
  reminder: WorldReminder;
  /** More worlds due a backup, not shown. */
  others: number;
  /** The game or another operation runs: a backup waits. */
  busy: boolean;
  /** Automatic backups kept per world. */
  keep: number;
  menu: readonly MenuItem[];
  onOpenBackups: () => void;
}) {
  const [done, setDone] = useState<BackupInfo | null>(null);
  const [auto, setAuto] = useState(false);
  const create = useCommand((requestId: string) =>
    ipc.createBackup(reminder.instanceId, { kind: 'world', name: reminder.world }, requestId),
  );
  const afterPlay = useCommand((requestId: string, on: boolean) =>
    ipc.setAppSettings({ backupAfterPlay: on }, requestId),
  );
  const name = plain(reminder.world);
  const installation = plain(reminder.instanceName);
  const waiting = busy && !create.pending;
  const open = (
    <Button variant="ghost" onClick={onOpenBackups}>
      <Icon name="copies" size={18} /> {t.openBackups}
    </Button>
  );

  if (done !== null || auto) {
    return (
      <PersonalFrame
        when=""
        menu={menu}
        picture={<WorldPicture reminder={reminder} />}
        title={done !== null ? t.doneTitle({ name }) : t.autoTitle}
        line={
          done !== null
            ? t.doneLine({
                installation,
                size: formatBytes(done.totalBytes),
                fresh: formatBytes(done.newBytes),
              })
            : t.autoLine({ count: keep })
        }
      >
        {afterPlay.error !== null && (
          <ErrorLine className={styles.problem}>{afterPlay.error}</ErrorLine>
        )}
        <div className={styles.actions}>
          {open}
          {auto && done === null && (
            <Button
              variant="ghost"
              aria-disabled={afterPlay.pending || undefined}
              onClick={() => {
                if (afterPlay.pending) return;
                void afterPlay.run(false).then((answer) => {
                  if (answer !== undefined) setAuto(false);
                });
              }}
            >
              {t.undo}
            </Button>
          )}
        </div>
      </PersonalFrame>
    );
  }

  const weeks = reminder.backedUpAt === null ? 0 : weeksSince(reminder.backedUpAt);
  return (
    <PersonalFrame
      when=""
      menu={menu}
      picture={<WorldPicture reminder={reminder} />}
      title={reminder.backedUpAt === null ? t.neverTitle({ name }) : t.oldTitle({ name, weeks })}
      line={t.line({ installation, when: relativeTime(reminder.playedAt) })}
    >
      {waiting && <p className={styles.note}>{strings.backups.busy}</p>}
      {(create.error ?? afterPlay.error) !== null && (
        <ErrorLine className={styles.problem}>{create.error ?? afterPlay.error}</ErrorLine>
      )}
      <div className={styles.actions}>
        <Button
          variant="primary"
          aria-disabled={waiting || create.pending || undefined}
          aria-busy={create.pending || undefined}
          onClick={() => {
            if (waiting || create.pending) return;
            void create.run().then((info) => {
              if (info !== undefined) setDone(info);
            });
          }}
        >
          <Icon name="copies" size={18} /> {strings.backups.backUp}
        </Button>
        <Button
          aria-disabled={afterPlay.pending || undefined}
          onClick={() => {
            if (afterPlay.pending) return;
            void afterPlay.run(true).then((answer) => {
              if (answer !== undefined) setAuto(true);
            });
          }}
        >
          {t.afterEach}
        </Button>
      </div>
      {others > 0 && (
        <button type="button" className={styles.moreLink} onClick={onOpenBackups}>
          {t.more({ count: others })}
        </button>
      )}
    </PersonalFrame>
  );
}

/** A screenshot the player took a month or a year ago, and the way to it. */
export function MemoryCard({
  memory,
  instanceName,
  menu,
  onOpen,
}: {
  memory: Memory;
  instanceName: string;
  menu: readonly MenuItem[];
  onOpen: () => void;
}) {
  const m = strings.feed.memories;
  const name = plain(instanceName);
  const date = cardDate(memory.shot.takenAt);
  return (
    <PersonalFrame
      when=""
      menu={menu}
      picture={<InstanceTile id={memory.instanceId} size={40} />}
      title={memory.kind === 'year' ? m.yearTitle({ name }) : m.monthTitle({ name })}
      line={memory.sameDay > 0 ? m.line({ date, count: memory.sameDay }) : date}
    >
      <img
        className={styles.shot}
        src={galleryUrl('thumb', memory.instanceId, memory.shot)}
        alt={m.alt({ date })}
        loading="lazy"
      />
      <div className={styles.actions}>
        <Button onClick={onOpen}>
          <Icon name="image" size={18} /> {m.open}
        </Button>
      </div>
    </PersonalFrame>
  );
}
