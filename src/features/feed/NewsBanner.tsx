import type { ReactNode } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import styles from './NewsBanner.module.css';
import { cardDate } from './when';

/**
 * A banner of our own news: a wide picture over the whole row, a title, a line, the
 * card's own action and "More", which opens the article. Every word comes in from the caller,
 * so the panel shows the same banner in the language it previews.
 */
export function NewsBanner({
  picture,
  chip,
  date = null,
  title,
  text,
  action,
  site = null,
  siteHint,
  more,
  menu,
  onAction,
  onMore,
}: {
  /** The picture's address, or null while it is not there. */
  picture: string | null;
  chip: string;
  /** When it was published (ISO), shown after the chip; null in the panel's preview. */
  date?: string | null;
  title: string;
  text: string;
  /** The action's button label, or null for none. */
  action: string | null;
  /** The site the action opens in the browser, shown beside it: its ASCII host. */
  site?: string | null;
  /** The action button's hint when it opens a site ("Opens site.com in your browser"). */
  siteHint?: string | undefined;
  /** The "More" button's label, or null for none. */
  more: string | null;
  /** The ⋯ menu, drawn in the top corner. */
  menu?: ReactNode;
  onAction?: (() => void) | undefined;
  onMore?: (() => void) | undefined;
}) {
  return (
    <article className={styles.banner} aria-label={title}>
      {picture !== null && <img className={styles.picture} src={picture} alt="" />}
      <div className={styles.shade} />
      <div className={styles.body}>
        <h3 className={styles.title} dir="auto">
          {title}
        </h3>
        {/* The chip goes after the title, in its facts line: never a line above it. */}
        <p className={styles.facts}>
          <span className={styles.chip}>{chip}</span>
          {date !== null && <span>{cardDate(date)}</span>}
        </p>
        {text !== '' && (
          <p className={styles.text} dir="auto">
            {text}
          </p>
        )}
        {(action !== null || more !== null) && (
          <div className={styles.actions}>
            {action !== null && (
              <Button
                variant="primary"
                onClick={onAction}
                title={site === null ? undefined : siteHint}
              >
                <Icon name={site === null ? 'play' : 'link'} size={18} /> {action}
              </Button>
            )}
            {action !== null && site !== null && (
              <span className={styles.site} dir="ltr">
                {site}
              </span>
            )}
            {more !== null && <Button onClick={onMore}>{more}</Button>}
          </div>
        )}
      </div>
      {menu !== undefined && <div className={styles.menu}>{menu}</div>}
    </article>
  );
}
