// The install's notice when the disk is full: the numbers in a warning, not a
// red error, and one button that opens "Not enough space". No "Report the error": a
// full disk is not the launcher's fault.
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import type { LauncherError } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { strings } from '../../lib/strings';
import styles from './Space.module.css';
import { openSpace, spaceOf } from './spaceStore';

export function SpaceNotice({
  error,
  size,
  instanceId = null,
  name = null,
}: {
  error?: LauncherError | null | undefined;
  /** Before an install: what it will need and what is free (no error yet). */
  size?: { need: number | null; free: number | null };
  instanceId?: string | null;
  name?: string | null;
}) {
  const t = strings.space;
  const { need, free } = size ?? spaceOf(error);
  const numbers =
    need !== null && free !== null
      ? t.noticeNumbers({ need: formatBytes(need), free: formatBytes(free) })
      : free !== null
        ? t.noticeFree({ free: formatBytes(free) })
        : null;
  return (
    <Notice tone="warning">
      <div className={styles.notice}>
        <p>
          <strong>{t.noticeTitle}</strong>
          {numbers !== null && ` ${numbers}`}
        </p>
        <Button
          variant="primary"
          size="small"
          onClick={() => {
            openSpace({ need, free, instanceId, name });
          }}
        >
          {t.button}
        </Button>
      </div>
    </Notice>
  );
}

/** "Free up space" alone, for an error shown elsewhere (mods, worlds, packs). */
export function SpaceButton({ error }: { error: LauncherError | null | undefined }) {
  const { need, free } = spaceOf(error);
  return (
    <Button
      size="small"
      onClick={() => {
        openSpace({ need, free, instanceId: null, name: null });
      }}
    >
      {strings.space.button}
    </Button>
  );
}
