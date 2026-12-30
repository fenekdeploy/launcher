import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Logo } from '../../components/Logo';
import { Notice } from '../../components/Notice';
import type { UpdateView } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { leaveGuarded } from '../../lib/unsaved';
import { useCommand } from '../../lib/useCommand';
import { noteLines, notesFor } from './notes';
import { openUpdateSpace, spaceText } from './updateSpace';
import styles from './PhoneUpdate.module.css';

const t = strings.updates;
const s = t.sheet;

/**
 * A phone's launcher update, in a sheet from the bottom edge: what is new, the download in
 * its button, Install once it is checked, and how to let the launcher install apps the
 * first time (stage 8).
 */
export function PhoneUpdate({ update, onClose }: { update: UpdateView; onClose: () => void }) {
  const download = useCommand(() => ipc.downloadUpdate());
  const install = useCommand(() => ipc.restartToUpdate());
  // Android's installer refused the update (no room, blocked, another signature): said
  // where the press's own errors go.
  const { space } = update;
  const refused =
    space === null && update.phase === 'failed' && update.error !== null
      ? t.errors[update.error]
      : null;
  const error = download.error ?? install.error ?? refused;
  const version = update.version ?? '';

  if (update.phase === 'ready' && update.needsPermission) {
    return (
      <Dialog title={s.allowTitle} initialFocus="dialog" onClose={onClose}>
        {/* Android's own row, drawn: what to turn on there. */}
        <div className={styles.picture} aria-hidden="true">
          <div className={styles.appRow}>
            <Logo className={styles.logo} />
            <span>
              {strings.brand.name} {strings.brand.suffix}
            </span>
          </div>
          <div className={styles.switchRow}>
            <span>{s.allowSwitch}</span>
            <span className={styles.switch} />
          </div>
        </div>
        <p>{s.allowBody}</p>
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={styles.actions}>
          <Button
            variant="primary"
            disabled={install.pending}
            onClick={() => {
              leaveGuarded(() => void install.run());
            }}
          >
            {s.openSettings}
          </Button>
          <Button onClick={onClose}>{s.later}</Button>
        </div>
      </Dialog>
    );
  }

  const notes = notesFor(update.notes);
  const size = update.total !== null && update.total > 0 ? update.total : null;
  const percent =
    size === null ? null : Math.min(100, Math.floor((update.downloaded / size) * 100));
  const facts = [
    s.facts({ version }),
    ...(update.phase === 'ready' && size !== null ? [formatBytes(size), s.downloaded] : []),
  ].join(' · ');

  return (
    <Dialog title={s.title({ version })} initialFocus="dialog" onClose={onClose} help={s.help}>
      {update.mandatory && <Notice tone="warning">{t.mandatory}</Notice>}
      <p className={styles.facts}>{facts}</p>
      {notes === null ? (
        <p className={styles.facts}>{t.noNotes}</p>
      ) : (
        // The notes come from the release: text only, in their own direction.
        <ul className={styles.notes} tabIndex={0} aria-label={t.notesLabel}>
          {noteLines(notes).map((line, i) => (
            <li key={i}>
              <bdi>{line}</bdi>
            </li>
          ))}
        </ul>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {space !== null && <Notice tone="warning">{spaceText(space)}</Notice>}
      <div className={styles.actions}>
        {space !== null ? (
          <Button
            variant="primary"
            onClick={() => {
              onClose();
              openUpdateSpace(space);
            }}
          >
            {strings.space.button}
          </Button>
        ) : update.phase === 'downloading' ? (
          <div className={styles.progress} role="status">
            <span
              className={styles.fill}
              style={{ inlineSize: `${String(percent ?? 0)}%` }}
              aria-hidden="true"
            />
            <span className={styles.progressText}>
              {size === null
                ? t.downloading
                : s.downloadingOf({
                    done: formatBytes(update.downloaded),
                    total: formatBytes(size),
                  })}
            </span>
          </div>
        ) : update.phase === 'ready' ? (
          <Button
            variant="primary"
            disabled={install.pending}
            onClick={() => {
              leaveGuarded(() => void install.run());
            }}
          >
            {t.install}
          </Button>
        ) : (
          <Button variant="primary" disabled={download.pending} onClick={() => void download.run()}>
            {s.update}
          </Button>
        )}
        <Button onClick={onClose}>{update.phase === 'downloading' ? s.hide : s.later}</Button>
      </div>
    </Dialog>
  );
}
