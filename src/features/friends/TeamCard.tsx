import type { ReactNode } from 'react';
import { Logo } from '../../components/Logo';
import styles from './Friends.module.css';

/** What the team wrote, a card of its own look, never taken for an answer of Fenek's: a
 * reply to the player's complaint with the question it is about, or a message. The team's
 * panel draws the same one while a message is written. */
export function TeamCard({
  name,
  role,
  question = '',
  text,
  children,
}: {
  name: string;
  /** Under the name: what the card is. */
  role: string;
  question?: string;
  text: string;
  /** The "Show me" button, if any. */
  children?: ReactNode;
}) {
  return (
    <div className={`${styles.bubble ?? ''} ${styles.teamReply ?? ''}`}>
      <span className={styles.teamHead}>
        <Logo className={styles.teamLogo} />
        <span className={styles.teamWho}>
          <strong className={styles.teamName}>{name}</strong>
          <span className={styles.fenekRole}>{role}</span>
        </span>
      </span>
      {question !== '' && (
        <blockquote className={`${styles.replyQuote ?? ''} ${styles.teamQuote ?? ''}`} dir="auto">
          <span className={styles.replyQuoteBody}>{question}</span>
        </blockquote>
      )}
      <p className={styles.teamText} dir="auto">
        {text}
      </p>
      {children !== undefined && children !== null && children !== false && <span>{children}</span>}
    </div>
  );
}
