import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import type { MovedToApplications, UpdateInstallKind, UpdateView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { leaveGuarded } from '../../lib/unsaved';
import { useCommand } from '../../lib/useCommand';
import { notesFor } from './notes';
import { openUpdateSpace, spaceText } from './updateSpace';
import styles from './Updates.module.css';

const t = strings.updates;
const moveStrings = strings.moveToApplications;

type MoveFailure = Exclude<MovedToApplications, 'opening' | 'notMisplaced'>;

/** Terminal command for package-managed Linux installs, or null when manual download applies. */
function packageCommand(kind: UpdateInstallKind): string | null {
  switch (kind) {
    case 'deb':
      return 'sudo apt update && sudo apt install --only-upgrade fenek-launcher';
    case 'rpm':
      return 'sudo dnf upgrade --refresh fenek-launcher';
    case 'zypper':
      return 'sudo zypper refresh && sudo zypper update fenek-launcher';
    case 'flatpak':
      return 'flatpak update to.fenek.launcher';
    case 'self':
    case 'external':
    case 'store':
      return null;
  }
}

/** Tailored notice text explaining how a package-managed Linux install updates. */
function noticeMessage(update: UpdateView): string {
  switch (update.installKind) {
    case 'deb':
      return t.noticeApt;
    case 'rpm':
      return t.noticeDnf;
    case 'zypper':
      return t.noticeZypper;
    case 'flatpak':
      return t.noticeFlatpak;
    case 'external':
      return update.version === null ? t.noticeBody : t.noticeExternal({ version: update.version });
    case 'store':
      return update.version === null
        ? t.settings.fromStore
        : t.noticeStore({ version: update.version });
    case 'self':
      return t.noticeBody;
  }
}

/** The update's version, notes and what can be done with it now. A phone shows
 * an update it can install in its own sheet (PhoneUpdate). */
export function UpdateDialog({ update, onClose }: { update: UpdateView; onClose: () => void }) {
  const closeRef = useRef<HTMLButtonElement>(null);
  const download = useCommand(() => ipc.downloadUpdate());
  const restart = useCommand(() => ipc.restartToUpdate());
  const check = useCommand(() => ipc.checkForUpdate());
  const open = useCommand(() => ipc.openUpdatePage());
  const [moving, setMoving] = useState(false);
  const [moveError, setMoveError] = useState<MoveFailure | null>(null);
  const [copied, setCopied] = useState(false);
  const copyTimer = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimer.current !== null) window.clearTimeout(copyTimer.current);
    };
  }, []);

  const move = () => {
    if (moving) return;
    setMoving(true);
    setMoveError(null);
    ipc
      .moveToApplications()
      .then((moved) => {
        if (moved === 'opening') return;
        setMoving(false);
        if (moved === 'notMisplaced') onClose();
        else setMoveError(moved);
      })
      .catch(() => {
        setMoving(false);
        setMoveError('copyFailed');
      });
  };

  const copyCommand = async (cmd: string) => {
    try {
      await navigator.clipboard.writeText(cmd);
      setCopied(true);
      if (copyTimer.current !== null) window.clearTimeout(copyTimer.current);
      copyTimer.current = window.setTimeout(() => {
        setCopied(false);
      }, 2000);
    } catch {
      setCopied(false);
    }
  };

  const { space } = update;
  const notes = notesFor(update.notes);
  const percent =
    update.total !== null && update.total > 0
      ? Math.min(100, Math.floor((update.downloaded / update.total) * 100))
      : null;
  const command = update.phase === 'notice' ? packageCommand(update.installKind) : null;
  const error = download.error ?? restart.error ?? check.error ?? open.error;

  return (
    // Later takes the focus: Enter never restarts the launcher by accident.
    <Dialog
      title={
        update.version === null
          ? t.titleUnknown
          : update.mandatory
            ? t.readyBarMandatory({ version: update.version })
            : t.title({ version: update.version })
      }
      initialFocus={closeRef}
      onClose={onClose}
    >
      {update.misplaced !== null && <Notice tone="warning">{t.misplacedNotice}</Notice>}
      {update.phase === 'available' && update.misplaced === null && (
        <p>{update.restartOnly ? t.availableBodyRestart : t.availableBody}</p>
      )}
      {update.phase === 'downloading' && (
        <>
          <p role="status">
            {percent === null ? t.downloading : t.downloadingPercent({ percent })}
          </p>
          <ProgressBar
            value={update.total === null ? null : update.downloaded}
            max={update.total ?? undefined}
            label={t.downloading}
          />
        </>
      )}
      {update.phase === 'ready' && <p>{update.restartOnly ? t.readyBodyRestart : t.readyBody}</p>}
      {update.phase === 'notice' && (
        <>
          <p>{noticeMessage(update)}</p>
          {command !== null && (
            <div className={styles.commandBox}>
              <code className={styles.commandCode} dir="ltr" aria-label={t.commandLabel}>
                {command}
              </code>
              <Button variant="secondary" size="small" onClick={() => void copyCommand(command)}>
                {copied ? t.copied : t.copy}
              </Button>
            </div>
          )}
        </>
      )}
      {/* The notes come from the release: text only, in their own direction. Long ones
          scroll, from the keyboard too. */}
      {notes === null ? (
        <p className={dialog.hint}>{t.noNotes}</p>
      ) : (
        <p
          className={[dialog.hint, styles.notes].filter(Boolean).join(' ')}
          tabIndex={0}
          role="region"
          aria-label={t.notesLabel}
        >
          {t.notesLead} <bdi>{notes}</bdi>
        </p>
      )}
      {space !== null && <Notice tone="warning">{spaceText(space)}</Notice>}
      {space === null && update.phase === 'failed' && update.error !== null && (
        <Notice tone="danger">{t.errors[update.error]}</Notice>
      )}
      {moveError !== null && <Notice tone="danger">{moveStrings[moveError]}</Notice>}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={dialog.actions}>
        {update.misplaced !== null && (
          <Button variant="primary" size="small" aria-disabled={moving || undefined} onClick={move}>
            {t.moveToApplications}
          </Button>
        )}
        {update.phase === 'available' && update.misplaced === null && (
          <Button
            variant="primary"
            size="small"
            disabled={download.pending}
            onClick={() => void download.run()}
          >
            {t.download}
          </Button>
        )}
        {update.phase === 'ready' && update.misplaced === null && (
          <Button
            variant="primary"
            size="small"
            disabled={restart.pending}
            onClick={() => {
              leaveGuarded(() => void restart.run());
            }}
          >
            {restart.pending ? t.installingNow : t.restartNow}
          </Button>
        )}
        {update.phase === 'notice' && update.downloadUrl !== null && (
          <Button
            variant={command === null ? 'primary' : 'secondary'}
            size="small"
            onClick={() => void open.run()}
          >
            {command === null ? t.openDownload : t.downloadManually}
          </Button>
        )}
        {space !== null && (
          <Button
            variant="primary"
            size="small"
            onClick={() => {
              onClose();
              openUpdateSpace(space);
            }}
          >
            {strings.space.button}
          </Button>
        )}
        {space === null && update.phase === 'failed' && update.downloadUrl !== null && (
          <Button variant="primary" size="small" onClick={() => void open.run()}>
            {t.openDownload}
          </Button>
        )}
        {space === null && update.phase === 'failed' && (
          <Button size="small" disabled={check.pending} onClick={() => void check.run()}>
            {t.tryAgain}
          </Button>
        )}
        {update.phase === 'ready' && (
          <Button ref={closeRef} size="small" onClick={onClose}>
            {update.restartOnly ? t.readyBarLater : t.later}
          </Button>
        )}
      </div>
    </Dialog>
  );
}
