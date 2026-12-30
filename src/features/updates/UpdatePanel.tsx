import { useRef } from 'react';
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { ProgressBar } from '../../components/ProgressBar';
import { useFocusBack } from '../../components/useFocusBack';
import type { UpdateView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { leaveGuarded } from '../../lib/unsaved';
import { useCommand } from '../../lib/useCommand';
import { noteLines, notesFor } from './notes';
import { openUpdateSpace, spaceText } from './updateSpace';
import styles from './Updates.module.css';

const t = strings.updates;
/** A phone installs on a press, through Android's installer (stage 8). */
const onPhone = typeof navigator !== 'undefined' && navigator.userAgent.includes('Android');

/** The notes of a version: a list when they are lines, as text only, scrolling when long. */
function Notes({ notes }: { notes: Record<string, string> }) {
  const text = notesFor(notes);
  const lines = text === null ? [] : noteLines(text);
  if (lines.length === 0) return <p className={styles.muted}>{t.noNotes}</p>;
  return (
    <div className={styles.notesBox} tabIndex={0} role="region" aria-label={t.notesLabel}>
      {lines.length === 1 ? (
        <p dir="auto">{lines[0]}</p>
      ) : (
        <ul className={styles.noteList}>
          {lines.map((line, index) => (
            // Lines can repeat: their place tells them apart.
            <li key={index} dir="auto">
              {line}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/**
 * About → What's new: the version waiting to be installed, its notes and what can
 * be done with it now; or, once installed, the notes of the version now running until
 * they are read. Nothing when there is neither. One status line says where the update
 * stands; when the button that had the focus goes with its phase, the focus goes to that
 * line, never to Restart now, which closes the launcher.
 */
export function UpdatePanel({ update }: { update: UpdateView }) {
  const download = useCommand(() => ipc.downloadUpdate());
  const restart = useCommand(() => ipc.restartToUpdate());
  const check = useCommand(() => ipc.checkForUpdate());
  const open = useCommand(() => ipc.openUpdatePage());
  const error = download.error ?? restart.error ?? check.error ?? open.error;
  const line = useRef<HTMLParagraphElement>(null);
  useFocusBack(update.phase, line);

  if (update.phase === 'idle' || update.version === null) {
    if (update.whatsNew === null) return null;
    return (
      <Panel title={t.whatsNew({ version: update.whatsNew.version })} level={3}>
        <Notes notes={update.whatsNew.notes} />
      </Panel>
    );
  }
  const percent =
    update.total !== null && update.total > 0
      ? Math.min(100, Math.floor((update.downloaded / update.total) * 100))
      : null;
  // A press while its command goes does nothing; the button keeps the focus.
  const press = (command: { pending: boolean; run: () => Promise<unknown> }) => () => {
    if (!command.pending) void command.run();
  };

  const phaseLine = {
    available: onPhone
      ? t.availableBodyPhone
      : update.restartOnly
        ? t.availableBodyRestart
        : t.availableBody,
    downloading: t.downloading,
    ready: onPhone ? t.readyShortPhone : update.restartOnly ? t.readyShortRestart : t.readyShort,
    notice: t.noticeBody,
    failed: update.space !== null ? spaceText(update.space) : t.settings.phases.failed,
  }[update.phase];

  return (
    <Panel title={t.whatsNew({ version: update.version })} level={3}>
      {update.mandatory && <Notice tone="warning">{t.mandatory}</Notice>}
      <Notes notes={update.notes} />
      {update.space === null && update.phase === 'failed' && update.error !== null && (
        <Notice tone="danger">{t.errors[update.error]}</Notice>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={styles.status}>
        {/* The same line in every phase, so that it is read out when it changes; the
            percent stays with the bar, not read out at each step. */}
        <p ref={line} role="status" className={styles.line} tabIndex={-1}>
          {phaseLine}
        </p>
        {update.phase === 'available' && (
          <Button
            size="small"
            aria-disabled={download.pending || undefined}
            onClick={press(download)}
          >
            {t.download}
          </Button>
        )}
        {update.phase === 'ready' && (
          <Button
            size="small"
            aria-disabled={restart.pending || undefined}
            onClick={() => {
              if (!restart.pending) leaveGuarded(() => void restart.run());
            }}
          >
            {onPhone ? t.install : t.restartNow}
          </Button>
        )}
        {update.space !== null && (
          <Button
            variant="primary"
            size="small"
            onClick={() => {
              if (update.space !== null) openUpdateSpace(update.space);
            }}
          >
            {strings.space.button}
          </Button>
        )}
        {(update.phase === 'notice' ||
          (update.space === null && update.phase === 'failed' && update.downloadUrl !== null)) && (
          <Button size="small" aria-disabled={open.pending || undefined} onClick={press(open)}>
            {t.openDownload}
          </Button>
        )}
        {update.space === null && update.phase === 'failed' && (
          <Button size="small" aria-disabled={check.pending || undefined} onClick={press(check)}>
            {t.tryAgain}
          </Button>
        )}
      </div>
      {update.phase === 'downloading' && (
        <div className={styles.progress}>
          <ProgressBar
            className={styles.wide}
            value={update.total === null ? null : update.downloaded}
            max={update.total ?? undefined}
            label={t.downloading}
          />
          {/* The bar tells assistive technology how far it is. */}
          {percent !== null && (
            <span className={styles.muted} aria-hidden="true">
              {strings.downloads.percent({ percent })}
            </span>
          )}
        </div>
      )}
    </Panel>
  );
}
