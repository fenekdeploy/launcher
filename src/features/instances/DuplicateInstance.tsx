import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import forms from '../../components/forms.module.css';
import type { DuplicatePreview, DuplicateProgress, InstanceSummary } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc, onDuplicateProgress } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { duplicateBytes, duplicateName, NAME_MAX_LENGTH } from './duplicateName';

const t = strings.duplicateInstance;

/** Room the core keeps free beyond what a duplicate takes. */
const SPACE_MARGIN = 64 * 1024 * 1024;

/**
 * "Duplicate" an installation, in a dialog: the duplicate's name, whether its
 * worlds and screenshots come along, what it takes on the disk, then a bar with Stop
 * while it is built. The finished duplicate is selected in the list.
 */
export function DuplicateInstance({
  instance,
  busy,
  onDone,
  onClose,
}: {
  instance: InstanceSummary;
  /** Something runs; duplicating waits until it ends. */
  busy: boolean;
  /** The duplicate is ready, or it was stopped: what the list says about it. */
  onDone: (message: string) => void;
  /** Cancel, Escape: nothing is duplicated. */
  onClose: () => void;
}) {
  const [preview, setPreview] = useState<DuplicatePreview | null>(null);
  const [checkError, setCheckError] = useState<string | null>(null);
  const [look, setLook] = useState(0);
  const [name, setName] = useState(() => duplicateName(instance.displayName));
  const [worlds, setWorlds] = useState(true);
  const [screenshots, setScreenshots] = useState(false);
  const [progress, setProgress] = useState<DuplicateProgress | null>(null);
  const [stopping, setStopping] = useState(false);
  const stopped = useRef(false);
  const bodyId = useId();
  const duplicate = useCommand(
    (requestId: string, displayName: string, withWorlds: boolean, withShots: boolean) =>
      ipc.duplicateInstance(
        {
          instanceId: instance.id,
          displayName,
          worlds: withWorlds,
          screenshots: withShots,
        },
        requestId,
      ),
  );

  useEffect(() => {
    let live = true;
    ipc
      .instanceDuplicatePreview(instance.id)
      .then((found) => {
        if (!live) return;
        setPreview(found);
        // Nothing to take: the box stays unticked.
        if (found.worlds === 0) setWorlds(false);
      })
      .catch((error: unknown) => {
        if (live) setCheckError(describeIpcError(error));
      });
    return () => {
      live = false;
    };
  }, [instance.id, look]);

  useEffect(
    () =>
      onDuplicateProgress((next) => {
        if (next.instanceId === instance.id && next.phase === 'copying') setProgress(next);
      }),
    [instance.id],
  );

  const pending = duplicate.pending;
  const bytes = preview === null ? 0 : duplicateBytes(preview, worlds, screenshots);
  const short =
    preview !== null && preview.freeBytes !== null && preview.freeBytes < bytes + SPACE_MARGIN;
  const trimmed = name.trim();

  const start = () => {
    stopped.current = false;
    setStopping(false);
    setProgress(null);
    void duplicate.run(trimmed, worlds, screenshots).then((made) => {
      if (made !== undefined) {
        onDone(t.done({ name: made.displayName }));
      } else if (stopped.current) {
        onDone(t.stopped);
      }
    });
  };

  const stop = () => {
    stopped.current = true;
    setStopping(true);
    void ipc.modsCancel(instance.id).catch(() => undefined);
  };

  const cancel = () => {
    duplicate.reset();
    onClose();
  };

  const count = (n: number, size: number, hint: typeof t.worldsHint) =>
    n === 0 ? t.none : hint({ count: n, size: formatBytes(size) });

  return (
    <Dialog
      title={t.title({ name: instance.displayName })}
      describedBy={bodyId}
      closable={!pending}
      onClose={cancel}
    >
      <form
        className={forms.form}
        onSubmit={(event) => {
          event.preventDefault();
          if (!pending && preview !== null && trimmed !== '' && !short && !busy) start();
        }}
      >
        <Field label={t.name}>
          {(props) => (
            <input
              {...props}
              className={forms.input}
              value={name}
              maxLength={NAME_MAX_LENGTH}
              autoComplete="off"
              spellCheck={false}
              disabled={pending}
              onChange={(event) => {
                setName(event.target.value.slice(0, NAME_MAX_LENGTH));
              }}
            />
          )}
        </Field>
        <div id={bodyId} className={dialog.body} aria-live="polite">
          <p>{t.always}</p>
          {preview === null && checkError === null && <p>{t.checking}</p>}
        </div>
        {preview !== null && (
          <>
            <Choice
              type="checkbox"
              title={t.worlds}
              hint={count(preview.worlds, preview.worldBytes, t.worldsHint)}
              checked={worlds}
              disabled={pending || preview.worlds === 0}
              onChange={(event) => {
                setWorlds(event.target.checked);
              }}
            />
            <Choice
              type="checkbox"
              title={t.screenshots}
              hint={count(preview.screenshots, preview.screenshotBytes, t.screenshotsHint)}
              checked={screenshots}
              disabled={pending || preview.screenshots === 0}
              onChange={(event) => {
                setScreenshots(event.target.checked);
              }}
            />
            {!pending &&
              (short && preview.freeBytes !== null ? (
                <Notice tone="danger">{t.noSpace({ free: formatBytes(preview.freeBytes) })}</Notice>
              ) : (
                <p className={dialog.hint}>
                  {preview.freeBytes === null
                    ? t.spaceUnknown({ size: formatBytes(bytes) })
                    : t.space({
                        size: formatBytes(bytes),
                        free: formatBytes(preview.freeBytes),
                      })}
                </p>
              ))}
          </>
        )}
        {pending && (
          <div role="status">
            <p>
              {stopping
                ? t.stopping
                : t.progress({
                    done: formatBytes(progress?.bytes ?? 0),
                    total: formatBytes(progress?.totalBytes ?? bytes),
                  })}
            </p>
            <ProgressBar
              value={progress === null ? null : progress.bytes}
              max={progress?.totalBytes ?? 0}
              label={t.action}
            />
          </div>
        )}
        {busy && !pending && <p>{t.busy}</p>}
        {checkError !== null && <Notice tone="danger">{checkError}</Notice>}
        {duplicate.error !== null && !stopping && <Notice tone="danger">{duplicate.error}</Notice>}
        <div className={dialog.actions}>
          {pending ? (
            <Button size="small" disabled={stopping} onClick={stop}>
              {t.stop}
            </Button>
          ) : (
            <>
              {preview !== null && (
                <Button
                  type="submit"
                  variant="primary"
                  size="small"
                  disabled={busy || instance.busy || trimmed === '' || short}
                >
                  {t.action}
                </Button>
              )}
              {checkError !== null && (
                <Button
                  size="small"
                  onClick={() => {
                    setCheckError(null);
                    setLook((n) => n + 1);
                  }}
                >
                  {t.retry}
                </Button>
              )}
              <Button data-closes variant="ghost" size="small" onClick={cancel}>
                {t.cancel}
              </Button>
            </>
          )}
        </div>
      </form>
    </Dialog>
  );
}
