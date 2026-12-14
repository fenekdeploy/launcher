import { onPhone } from './onPhone';
import { useId, type ReactNode } from 'react';
import { Icon, type IconName } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import type { InstanceSummary, Screenshot, UserData } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { galleryUrl } from '../gallery/galleryUrl';
import { useInstallSize } from '../space/installSize';
import { javaLabel } from '../settings/javaLabel';
import styles from './Instances.module.css';

const t = strings.details;
/** Screenshots shown at once; the rest are a press away. */
const SHOTS_SHOWN = 4;

/** One fact: an icon, the value and what it is. */
export function Fact({
  icon,
  title,
  term,
}: {
  icon: IconName;
  /** The value, said first. */
  title: ReactNode;
  /** What it is, muted under it. */
  term: ReactNode;
}) {
  return (
    <li className={styles.fact}>
      <span className={styles.factIcon} aria-hidden="true">
        <Icon name={icon} size={18} />
      </span>
      <span className={styles.factText}>
        <strong className={styles.factValue}>{title}</strong>
        <span className={styles.factTerm}>{term}</span>
      </span>
    </li>
  );
}

/**
 * The chosen installation's facts (variant 1): two columns of an icon, the
 * value and what it is, its own arguments under them when it has any.
 */
export function InstanceFacts({
  instance,
  data,
  labelledBy,
  children,
}: {
  instance: InstanceSummary;
  data: UserData | null;
  labelledBy: string;
  /** More facts after the settings, such as the last game. */
  children?: ReactNode;
}) {
  // Not installed yet: what installing it would add, and what is free.
  const size = useInstallSize(instance.id, instance.health === 'not_installed');
  const ts = strings.space;
  // Worlds or pictures already there (brought in from elsewhere) keep their own line.
  const hasOwn = data !== null && (data.worlds.length > 0 || data.screenshots > 0);
  return (
    <ul className={styles.factGrid} aria-labelledby={labelledBy}>
      {(size?.bytes == null || hasOwn) && (
        <Fact
          icon="folder"
          title={data === null ? t.counting : t.taken({ size: formatBytes(data.bytes) })}
          term={
            data === null
              ? t.folder.game
              : t.holds({ worlds: data.worlds.length, shots: data.screenshots })
          }
        />
      )}
      {size?.bytes != null && (
        <Fact
          icon="downloads"
          title={ts.takes({ size: formatBytes(size.bytes) })}
          term={size.free === null ? t.folder.game : ts.freeNow({ free: formatBytes(size.free) })}
        />
      )}
      {!onPhone() && <Fact icon="java" term={t.java} title={javaLabel(instance)} />}
      <Fact
        icon="memory"
        term={t.memoryShort}
        title={t.memoryValue({ mib: instance.maxHeapMib })}
      />
      {!onPhone() && (
        <Fact
          icon="grid"
          term={t.windowShort}
          title={(instance.fullscreen ? t.windowFullscreen : t.windowSize)({
            width: instance.resolution.width,
            height: instance.resolution.height,
          })}
        />
      )}
      <Fact
        icon="skins"
        term={t.launcherSkins}
        title={instance.launcherSkins ? t.launcherSkinsOn : t.launcherSkinsOff}
      />
      {/* Compatibility mode: only while it is on. */}
      {instance.compat?.on === true && (
        <Fact
          icon="layers"
          term={t.compat}
          title={instance.compat.driver === 'software' ? t.compatSoftware : t.compatOn}
        />
      )}
      {instance.jvmArguments !== '' && (
        <Fact
          icon="console"
          term={t.jvmArguments}
          title={
            <span dir="ltr" className={styles.code}>
              {instance.jvmArguments}
            </span>
          }
        />
      )}
      {instance.gameArguments !== '' && (
        <Fact
          icon="console"
          term={t.gameArguments}
          title={
            <span dir="ltr" className={styles.code}>
              {instance.gameArguments}
            </span>
          }
        />
      )}
      {children}
    </ul>
  );
}

/** The newest screenshots of the installation, each opening in the system's viewer. */
export function InstanceShots({
  instance,
  shots,
  onOpenAll,
}: {
  instance: InstanceSummary;
  shots: Screenshot[] | null;
  /** The Screenshots screen, with every screenshot. */
  onOpenAll?: (() => void) | undefined;
}) {
  const headingId = useId();
  const open = useCommand((requestId: string, id: string, file: string) =>
    ipc.openScreenshot(id, file, false, requestId),
  );
  if (shots === null || shots.length === 0) return null;
  return (
    <section className={styles.strip} aria-labelledby={headingId}>
      <div className={styles.blockHead}>
        <h4 id={headingId} className={styles.blockTitle}>
          {t.shotsTitle}
        </h4>
        {onOpenAll !== undefined && (
          <button type="button" className={styles.folderLink} onClick={onOpenAll}>
            {t.shotsAll({ count: shots.length })}
          </button>
        )}
      </div>
      <ul className={styles.shots}>
        {shots.slice(0, SHOTS_SHOWN).map((shot) => (
          <li key={shot.file}>
            <button
              type="button"
              className={styles.shot}
              aria-label={strings.gallery.open({
                date: new Date(shot.takenAt).toLocaleString(numberLocale()),
              })}
              aria-disabled={open.pending || undefined}
              onClick={() => {
                if (!open.pending) void open.run(instance.id, shot.file);
              }}
            >
              <img src={galleryUrl('thumb', instance.id, shot)} alt="" loading="lazy" />
            </button>
          </li>
        ))}
      </ul>
      {open.error !== null && <Notice tone="danger">{open.error}</Notice>}
    </section>
  );
}
