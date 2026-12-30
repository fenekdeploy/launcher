import { useState, type ReactNode } from 'react';
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import type { HelperOutcome } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { FenekAvatar } from '../friends/FenekAvatar';
import { onPhone } from './onPhone';
import styles from './CrashHelp.module.css';

interface CrashHelperProps {
  instanceId: string;
  runId: string;
  kind: string;
  signature: string;
  outcome: HelperOutcome | null;
  onOutcome: (outcome: HelperOutcome | null) => void;
  /** The answer's one button, made by the crash window (its own actions). */
  action: ReactNode;
  /** How "Ask Fenek" looks: the main button where nothing else helps, quiet words where
   * the card has two buttons already. */
  look: 'primary' | 'secondary' | 'ghost';
  /** Opens Fenek's chat to ask more about this crash. */
  onMore: () => void;
}

/**
 * Fenek on the crash card (stage 3): the error's lines of this run and the
 * mod list go to the AI helper only when the player presses "Ask Fenek"; the "?" of the
 * card's cause says what is sent. Its answer is plain text, checked by the core, with at most
 * one of the crash window's own buttons, and "Ask more in chat" carries it into Fenek's
 * chat.
 */
export function CrashHelper({
  instanceId,
  runId,
  kind,
  signature,
  outcome,
  onOutcome,
  action,
  look,
  onMore,
}: CrashHelperProps) {
  const t = strings.crash.helper;
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [said, setSaid] = useState<'ask' | 'sending' | 'done'>('ask');

  const ask = () => {
    setAsking(true);
    setError(null);
    ipc
      .crashAsk(instanceId, runId, kind, signature, language())
      .then((answer) => {
        onOutcome(answer);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setAsking(false);
      });
  };
  const feedback = (helpful: boolean) => {
    setSaid('sending');
    ipc
      .sendExplanationFeedback(kind, signature, helpful, true)
      .then(() => {
        setSaid('done');
      })
      .catch(() => {
        setSaid('ask');
      });
  };

  if (outcome?.outcome === 'answer')
    return (
      <section className={styles.helper} aria-labelledby={`helper-${runId}`}>
        <h5 id={`helper-${runId}`} className={styles.helperTitle}>
          <FenekAvatar size={24} /> {t.answer}
        </h5>
        <p lang={outcome.lang} dir="auto">
          {outcome.cause}
        </p>
        <div className={styles.actions}>
          {action}
          <Button size="small" onClick={onMore}>
            {t.more}
          </Button>
        </div>
        <div className={styles.helperNote}>
          <span className={styles.muted}>{t.ai}</span>
          {said === 'done' ? (
            <span className={styles.muted} role="status">
              {t.thanks}
            </span>
          ) : (
            <>
              <span className={styles.muted}>{t.helped}</span>
              <Button
                size="small"
                variant="ghost"
                disabled={said === 'sending'}
                onClick={() => {
                  feedback(true);
                }}
              >
                {t.yes}
              </Button>
              <Button
                size="small"
                variant="ghost"
                disabled={said === 'sending'}
                onClick={() => {
                  feedback(false);
                }}
              >
                {t.no}
              </Button>
            </>
          )}
        </div>
      </section>
    );
  if (outcome?.outcome === 'report')
    return (
      <Notice tone="info">
        <p>{t.report}</p>
      </Notice>
    );
  if (outcome?.outcome === 'limit')
    return (
      <Notice tone="info">
        <p>{outcome.signedIn ? t.limitSigned : t.limit}</p>
        {!outcome.signedIn && (
          <p>
            <Button
              size="small"
              onClick={() => {
                // Signed in, the player may ask again.
                onOutcome(null);
                void ipc
                  .launcherAccountOpen('login', strings.windowTitles.accountLogin)
                  .catch(() => undefined);
              }}
            >
              {t.signIn}
            </Button>
          </p>
        )}
      </Notice>
    );
  return (
    <>
      <Button
        size="small"
        variant={look}
        disabled={asking}
        aria-busy={asking || undefined}
        onClick={ask}
      >
        {look !== 'ghost' && <FenekAvatar size={onPhone() ? 22 : 18} />}{' '}
        {asking ? t.reading : t.ask}
      </Button>
      {asking && (
        <span className={styles.muted} role="status">
          {t.wait}
        </span>
      )}
      {outcome?.outcome === 'busy' && <Notice tone="warning">{t.busy}</Notice>}
      {error !== null && <Notice tone="danger">{error}</Notice>}
    </>
  );
}
