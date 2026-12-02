import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Dialog } from '../../components/Dialog';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { useFocusBack } from '../../components/useFocusBack';
import type { LeaveAppPlace, LeaveDone, LeavePreview } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import styles from './SettingsView.module.css';

const t = strings.settings.leave;

/** The terminal command that removes our package. */
export const REMOVE_PACKAGE = 'sudo apt remove fenek-launcher';

/** Stands for the path while the sentence is formatted. */
const MARK = '\uE000';

/** A sentence with a path inside, the path read left to right in every language. */
function WithPath({ text, path }: { text: (values: { path: string }) => string; path: string }) {
  const [before = '', after = ''] = text({ path: MARK }).split(MARK);
  return (
    <>
      {before}
      <bdi dir="ltr">{path}</bdi>
      {after}
    </>
  );
}

/** How the application itself goes, after the launcher erased what it keeps. */
function AppStep({ place }: { place: LeaveAppPlace }) {
  const [copied, setCopied] = useState(false);
  switch (place.kind) {
    case 'uninstaller':
      return null;
    case 'package':
      return (
        <>
          <p>{t.app.package}</p>
          <p className={styles.actions}>
            <code className={styles.path} dir="ltr">
              {REMOVE_PACKAGE}
            </code>
            <Button
              size="small"
              onClick={() => {
                void navigator.clipboard
                  .writeText(REMOVE_PACKAGE)
                  .then(() => {
                    setCopied(true);
                  })
                  .catch(() => undefined);
              }}
            >
              {copied ? t.copied : t.copy}
            </Button>
          </p>
        </>
      );
    case 'macApp':
    case 'appImage':
    case 'folder':
      return (
        <p>
          <WithPath text={t.app[place.kind]} path={place.path} />
        </p>
      );
  }
}

/** The last screen: what is gone, what goes when the launcher quits, and what is left to do. */
function DoneDialog({ done }: { done: LeaveDone }) {
  const quit = useRef<HTMLButtonElement>(null);
  return (
    <Dialog title={t.doneTitle} closable={false} initialFocus={quit} onClose={() => undefined}>
      <p>{done.erasing ? t.doneLead : t.doneLeadKept}</p>
      <AppStep place={done.place} />
      <div className={styles.actions}>
        <Button
          ref={quit}
          variant="primary"
          onClick={() => {
            void ipc.leaveQuit();
          }}
        >
          {t.quit}
        </Button>
      </div>
    </Dialog>
  );
}

/**
 * Settings → Reset → "Remove the launcher from this computer". On Windows it opens
 * our uninstaller, which asks and does it all. Elsewhere, after a question, the launcher
 * takes away its sign-ins, its start with the system, its shortcuts and Steam tiles now,
 * and its games, mods, worlds and own folders once it quits; the last screen says how the
 * application itself goes. Never while a game or other work runs.
 */
export function LeaveComputer({ busy }: { busy: boolean }) {
  const [preview, setPreview] = useState<LeavePreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [pending, setPending] = useState(false);
  const [done, setDone] = useState<LeaveDone | null>(null);
  const start = useRef<HTMLButtonElement>(null);
  useFocusBack(confirming, start, start);

  useEffect(() => {
    ipc
      .leavePreview()
      .then(setPreview)
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      });
  }, []);

  const run = () => {
    setPending(true);
    setError(null);
    ipc
      .leaveComputer()
      .then((result) => {
        setConfirming(false);
        setDone(result);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setPending(false);
      });
  };

  const windows = preview?.place.kind === 'uninstaller';
  const data = preview !== null && !windows && (
    <p className={styles.hint}>
      {preview.dataErasable ? (
        <WithPath
          text={(v) => t.data({ size: formatBytes(preview.dataBytes), ...v })}
          path={preview.dataPath}
        />
      ) : (
        <WithPath text={t.dataKept} path={preview.dataPath} />
      )}
    </p>
  );

  return (
    <Panel title={t.title}>
      <p>{windows ? t.uninstallerLead : t.lead}</p>
      {data}
      {busy && !windows && <Notice tone="info">{t.busy}</Notice>}
      {confirming ? (
        <Confirm
          label={t.title}
          action={t.remove}
          cancel={t.cancel}
          pending={pending}
          held={busy}
          onYes={run}
          onNo={() => {
            setConfirming(false);
          }}
        >
          <p>{t.confirm}</p>
          <p>{t.final}</p>
        </Confirm>
      ) : (
        <div className={styles.actions}>
          <Button
            ref={start}
            size="small"
            variant={windows ? 'secondary' : 'danger'}
            disabled={preview === null || pending || (busy && !windows)}
            onClick={() => {
              if (windows) run();
              else setConfirming(true);
            }}
          >
            {windows ? t.startWindows : t.start}
          </Button>
        </div>
      )}
      {pending && (
        <p className={styles.hint} role="status">
          {t.working}
        </p>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {done?.place.kind === 'uninstaller' && (
        <p className={styles.hint} role="status">
          {t.uninstallerOpened}
        </p>
      )}
      {done !== null && done.place.kind !== 'uninstaller' && <DoneDialog done={done} />}
    </Panel>
  );
}
