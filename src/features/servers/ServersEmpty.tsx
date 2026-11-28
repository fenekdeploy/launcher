import { useId, type ReactNode } from 'react';
import styles from './Servers.module.css';
import { ServersPicture } from './ServersPicture';

interface Props {
  title: string;
  text: string;
  /** The buttons: the first one primary, at most two. */
  actions: ReactNode;
  /** What shows under the card, such as a form the card's button opened. */
  children?: ReactNode;
}

/**
 * The Servers screen with no server to show (the list, or the favourites): the picture
 * beside a heading, one line and the next step; on a narrow column the picture on top.
 */
export function ServersEmpty({ title, text, actions, children }: Props) {
  const titleId = useId();
  return (
    <div className={styles.emptyWrap}>
      <section className={styles.empty} aria-labelledby={titleId}>
        <div className={styles.emptyPicture}>
          <ServersPicture />
        </div>
        <div className={styles.emptyText}>
          <h3 id={titleId} className={styles.emptyTitle}>
            {title}
          </h3>
          <p className={styles.emptyLead}>{text}</p>
          <div className={styles.emptyActions}>{actions}</div>
        </div>
      </section>
      {children}
    </div>
  );
}
