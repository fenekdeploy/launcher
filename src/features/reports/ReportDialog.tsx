import { Loading } from '../../components/Loading';
import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import type { Delivery, ReportPreview, ReportSubject } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { emoteUrl } from '../friends/emotes';
import { openReview } from '../reviews/openReview';
import styles from './Reports.module.css';

const t = strings.reports;
/** Fenek beside what became of the report. */
const DELIVERY_EMOTES: Record<Delivery, string> = {
  sent: 'fenek_love_hands',
  queued: 'fenek_salute',
  refused: 'fenek_sad',
};

/** As much of a file as the preview shows; the whole file is sent. */
const SHOWN_CHARS = 200_000;
const MAX_NOTE = 2000;

interface ReportDialogProps {
  subject: ReportSubject;
  onClose: () => void;
  /** The report was sent or queued. */
  onSent?: (delivery: Delivery) => void;
}

/**
 * What a crash report would send, scrubbed, with a choice of files and a note
 * Nothing leaves the computer until Send is pressed.
 */
export function ReportDialog({ subject, onClose, onSent }: ReportDialogProps) {
  const noteId = useId();
  const [preview, setPreview] = useState<ReportPreview | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [note, setNote] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [delivery, setDelivery] = useState<Delivery | null>(null);
  const subjectKey = JSON.stringify(subject);

  useEffect(() => {
    let current = true;
    ipc
      .previewCrashReport(JSON.parse(subjectKey) as ReportSubject)
      .then((found) => {
        if (!current) return;
        setPreview(found);
        setChosen(new Set(found.files.filter((f) => f.optional !== true).map((f) => f.name)));
      })
      .catch((reason: unknown) => {
        if (current) setError(describeIpcError(reason));
      });
    return () => {
      current = false;
    };
  }, [subjectKey]);

  const send = () => {
    if (preview === null) return;
    setSending(true);
    setError(null);
    const files = preview.files.map((f) => f.name).filter((name) => chosen.has(name));
    ipc
      .sendCrashReport(preview.id, files, note.trim())
      .then((result) => {
        setDelivery(result);
        onSent?.(result);
      })
      .catch((reason: unknown) => {
        setError(describeIpcError(reason));
      })
      .finally(() => {
        setSending(false);
      });
  };

  const toggle = (name: string, on: boolean) => {
    setChosen((old) => {
      const next = new Set(old);
      if (on) next.add(name);
      else next.delete(name);
      return next;
    });
  };

  return (
    // The window itself takes the focus: only a press of Send sends anything.
    <Dialog
      title={t.title}
      wide
      sheet
      help={t.intro}
      initialFocus="dialog"
      closable={!sending}
      onClose={onClose}
    >
      {delivery !== null ? (
        <>
          <div className={styles.sent} role="status">
            <img src={emoteUrl(DELIVERY_EMOTES[delivery])} alt="" draggable={false} />
            <p>{t[delivery]}</p>
          </div>
          <div className={dialog.actions}>
            <Button variant="primary" size="small" onClick={onClose}>
              {strings.logShare.done}
            </Button>
            {/* A report has no answer: who wants one writes to us. */}
            {subject.type === 'game' && (
              <Button
                variant="ghost"
                size="small"
                onClick={() => {
                  onClose();
                  openReview({
                    kind: 'bug',
                    category: 'launch',
                    subcategory: 'crashes',
                    instanceId: subject.instanceId,
                    runId: subject.runId,
                  });
                }}
              >
                {strings.crash.tellMore}
              </Button>
            )}
          </div>
        </>
      ) : (
        <>
          <label htmlFor={noteId} className={styles.label}>
            {t.note}
          </label>
          <textarea
            id={noteId}
            className={styles.note}
            value={note}
            maxLength={MAX_NOTE}
            rows={3}
            placeholder={t.noteHint}
            disabled={sending}
            onChange={(event) => {
              setNote(event.target.value);
            }}
          />
          <p className={dialog.hint}>{t.privacy}</p>
          {preview === null && error === null && <Loading label={t.loading} />}
          {preview !== null && (
            <details className={styles.fold}>
              <summary>{t.files}</summary>
              <fieldset className={styles.files} disabled={sending} aria-label={t.files}>
                {preview.files.map((file) => (
                  <div key={file.name} className={styles.file}>
                    <label className={styles.check}>
                      <input
                        type="checkbox"
                        checked={chosen.has(file.name)}
                        onChange={(event) => {
                          toggle(file.name, event.target.checked);
                        }}
                      />
                      <span dir="ltr">{file.name}</span>
                    </label>
                    <details>
                      <summary>{t.show}</summary>
                      <pre className={styles.text} dir="ltr">
                        {file.text.length > SHOWN_CHARS
                          ? `${file.text.slice(0, SHOWN_CHARS)}\n…`
                          : file.text}
                      </pre>
                    </details>
                  </div>
                ))}
              </fieldset>
              <p className={dialog.hint}>{t.removed(preview.removed)}</p>
            </details>
          )}
          {error !== null && <Notice tone="danger">{error}</Notice>}
          <div className={dialog.actions}>
            <Button
              variant="primary"
              size="small"
              onClick={send}
              disabled={preview === null || chosen.size === 0 || sending}
            >
              {sending ? t.sending : t.send}
            </Button>
          </div>
        </>
      )}
    </Dialog>
  );
}
