import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import btn from '../../components/Button.module.css';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Icon } from '../../components/Icon';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import type {
  LogShareCause,
  LogShareLink,
  LogSharePreview,
  LogShareSubject,
} from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { ShareWithFriends } from '../friends/ShareWithFriends';
import shareStyles from '../friends/ShareWithFriends.module.css';
import reports from '../reports/Reports.module.css';
import { goneOn, shownLink } from './linkText';
import styles from './LogShare.module.css';

/** As much of a file as the preview shows; the link shows the whole file. */
const SHOWN_CHARS = 200_000;

/**
 * "Link to the log": what the link would show, scrubbed as a crash report is,
 * then the link, copied at once, to open, send to a friend or delete. Nothing leaves the
 * computer before "Make a link" is pressed.
 */
export function LogShareDialog({
  subject,
  cause = null,
  friends = true,
  onClose,
}: {
  subject: LogShareSubject;
  /** A crash's cause as the crash panel says it: the page shows it too. */
  cause?: LogShareCause | null;
  /** "Send to a friend": not in the console window, which has no friends' chat. */
  friends?: boolean;
  onClose: () => void;
}) {
  const t = strings.logShare;
  const [preview, setPreview] = useState<LogSharePreview | null>(null);
  const [file, setFile] = useState<string | null>(null);
  const [link, setLink] = useState<LogShareLink | null>(null);
  const [copied, setCopied] = useState<'yes' | 'failed' | null>(null);
  const [pending, setPending] = useState(false);
  const [deleted, setDeleted] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const subjectKey = JSON.stringify(subject);

  useEffect(() => {
    let current = true;
    ipc
      .previewLogShare(JSON.parse(subjectKey) as LogShareSubject)
      .then((found) => {
        if (!current) return;
        setPreview(found);
        setFile(found.files[0]?.name ?? null);
      })
      .catch((reason: unknown) => {
        if (current) setError(describeIpcError(reason));
      });
    return () => {
      current = false;
    };
  }, [subjectKey]);

  const copy = (url: string) => {
    void navigator.clipboard.writeText(url).then(
      () => {
        setCopied('yes');
      },
      () => {
        setCopied('failed');
      },
    );
  };

  const make = () => {
    if (preview === null || file === null || pending) return;
    setPending(true);
    setError(null);
    ipc
      .createLogShare(preview.id, file, language(), cause)
      .then((made) => {
        setLink(made);
        copy(made.url);
      })
      .catch((reason: unknown) => {
        setError(describeIpcError(reason));
      })
      .finally(() => {
        setPending(false);
      });
  };

  const remove = (id: string) => {
    if (pending) return;
    setPending(true);
    setError(null);
    ipc
      .deleteLogShare(id)
      .then(() => {
        setDeleted(true);
      })
      .catch((reason: unknown) => {
        setError(describeIpcError(reason));
      })
      .finally(() => {
        setPending(false);
      });
  };

  const chosen = preview?.files.find((f) => f.name === file) ?? null;

  if (link !== null)
    return (
      <Dialog title={t.title} wide onClose={onClose} closable={!pending}>
        {deleted ? (
          <Notice tone="info">{t.deleted}</Notice>
        ) : (
          <>
            <p className={styles.lead}>{copied === 'failed' ? t.madeNotCopied : t.made}</p>
            <div className={styles.card}>
              <output className={styles.link} dir="ltr" aria-live="polite">
                {shownLink(link.url)}
              </output>
              <div className={styles.row}>
                <Button
                  variant="primary"
                  size="small"
                  onClick={() => {
                    copy(link.url);
                  }}
                >
                  <Icon name={copied === 'yes' ? 'check' : 'copy'} size={16} />
                  {copied === 'yes' ? t.copied : t.copy}
                </Button>
                <Button
                  size="small"
                  onClick={() => {
                    ipc.openLogShare(link.id).catch((reason: unknown) => {
                      setError(describeIpcError(reason));
                    });
                  }}
                >
                  <Icon name="link" size={16} />
                  {t.open}
                </Button>
                {friends && (
                  <ShareWithFriends
                    labelled
                    className={[btn.button, btn.secondary, btn.small].join(' ')}
                    share={{
                      body: link.url,
                      url: link.url,
                      name: t.friendName,
                      detail: shownLink(link.url),
                      detailLtr: true,
                      icon: (
                        <span className={shareStyles.groupTile} aria-hidden="true">
                          <Icon name="console" size={16} />
                        </span>
                      ),
                      words: {
                        ...strings.servers.share,
                        button: t.toFriend,
                        title: t.toFriendTitle,
                        lead: t.toFriendLead,
                      },
                    }}
                  />
                )}
              </div>
              <p className={styles.muted}>{t.expires({ date: goneOn(link.expiresAt) })}</p>
            </div>
          </>
        )}
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={dialog.actions}>
          <Button variant="primary" size="small" onClick={onClose} disabled={pending}>
            {t.done}
          </Button>
          {!deleted && (
            <Button
              variant="ghost"
              size="small"
              aria-disabled={pending}
              onClick={() => {
                remove(link.id);
              }}
            >
              <Icon name="trash" size={16} />
              {t.deleteNow}
            </Button>
          )}
        </div>
      </Dialog>
    );

  return (
    // Cancel takes the focus: only "Make a link" sends anything.
    <Dialog title={t.title} wide initialFocus={cancelRef} closable={!pending} onClose={onClose}>
      <p>{t.intro({ days: 30 })}</p>
      <p className={dialog.hint}>{t.privacy}</p>
      {preview === null && error === null && <Loading label={t.loading} />}
      {preview !== null && (
        <>
          <p className={dialog.hint}>{strings.reports.removed(preview.removed)}</p>
          {preview.files.length > 1 && (
            <fieldset className={reports.files} disabled={pending}>
              <legend>{t.file}</legend>
              {preview.files.map((f) => (
                <label key={f.name} className={reports.check}>
                  <input
                    type="radio"
                    name="log-share-file"
                    checked={file === f.name}
                    onChange={() => {
                      setFile(f.name);
                    }}
                  />
                  <span dir="ltr">{f.name}</span>
                  <span className={styles.size}>
                    {t.size({ lines: f.lines, size: formatBytes(f.bytes) })}
                  </span>
                </label>
              ))}
            </fieldset>
          )}
          {chosen !== null && (
            <details>
              <summary>
                {preview.files.length > 1 ? t.show : t.showOne({ name: chosen.name })}
              </summary>
              <pre className={reports.text} dir="ltr">
                {chosen.text.length > SHOWN_CHARS
                  ? `${chosen.text.slice(0, SHOWN_CHARS)}\n…`
                  : chosen.text}
              </pre>
            </details>
          )}
          {chosen !== null && chosen.bytes > preview.maxBytes && (
            <p className={dialog.hint}>{t.tail({ size: formatBytes(preview.maxBytes) })}</p>
          )}
        </>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={dialog.actions}>
        <Button variant="primary" size="small" onClick={make} disabled={chosen === null || pending}>
          <Icon name="link" size={16} />
          {pending ? t.making : t.make}
        </Button>
        <Button ref={cancelRef} variant="ghost" size="small" onClick={onClose} disabled={pending}>
          {t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}
