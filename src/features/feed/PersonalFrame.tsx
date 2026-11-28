import { useId, type ReactNode } from 'react';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import { Icon } from '../../components/Icon';
import { strings } from '../../lib/strings';
import styles from './Personal.module.css';

/**
 * A personal card of the feed: the ⋯ menu and the head with its picture (an
 * installation's tile, a player's head), title, and line with when.
 */
export function PersonalFrame({
  when,
  menu,
  picture,
  title,
  line,
  children,
}: {
  when: string;
  menu: readonly MenuItem[];
  picture: ReactNode;
  title: string;
  /** A line under the title; null for none. */
  line: ReactNode;
  children: ReactNode;
}) {
  const titleId = useId();
  return (
    <article className={styles.card} aria-labelledby={titleId}>
      {menu.length > 0 && (
        <div className={styles.menu}>
          <MoreMenu
            label={strings.feed.itemMenu({ title })}
            ariaLabel={strings.feed.itemMenu({ title })}
            icon={<Icon name="more" size={18} />}
            buttonClassName={styles.menuButton}
            caret={false}
            current={false}
            entries={menu}
          />
        </div>
      )}
      <div className={styles.head}>
        {picture}
        <div className={styles.headText}>
          <h3 id={titleId} className={styles.title}>
            {title}
          </h3>
          {/* No kind chip above the title: the picture says what it is. */}
          {(line !== null || when !== '') && (
            <p className={styles.line}>
              {line}
              {line !== null && when !== '' && ' · '}
              {when}
            </p>
          )}
        </div>
      </div>
      {children}
    </article>
  );
}
