import { useId, type ReactNode } from 'react';
import styles from './PictureCard.module.css';

interface Props {
  picture: ReactNode;
  title: string;
  text: ReactNode;
  /** The launcher's own words for what failed, small and gray under the line. */
  detail?: string | undefined;
  /** The buttons: the first one primary, at most two. */
  actions: ReactNode;
  /** Read out at once: the card took the place of what a player asked for. */
  alert?: boolean;
  /** What shows under the card, such as a form the card's button opened. */
  children?: ReactNode;
}

/**
 * A screen with nothing to show: the picture beside a heading, one line and the next
 * step; on a narrow column the picture on top.
 */
export function PictureCard({
  picture,
  title,
  text,
  detail,
  actions,
  alert = false,
  children,
}: Props) {
  const titleId = useId();
  return (
    <div className={styles.wrap}>
      <section className={styles.card} aria-labelledby={titleId} role={alert ? 'alert' : undefined}>
        <div className={styles.picture}>{picture}</div>
        <div className={styles.text}>
          <h3 id={titleId} className={styles.title}>
            {title}
          </h3>
          <p className={styles.lead}>{text}</p>
          {detail !== undefined && <p className={styles.detail}>{detail}</p>}
          <div className={styles.actions}>{actions}</div>
        </div>
      </section>
      {children}
    </div>
  );
}
