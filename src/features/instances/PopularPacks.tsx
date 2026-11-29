import { useId } from 'react';
import { Icon } from '../../components/Icon';
import { strings } from '../../lib/strings';
import { ProjectIcon } from '../mods/CatalogTile';
import { compact } from '../mods/helpers';
import styles from './InstallationsStart.module.css';
import { usePopularPacks } from './usePopularPacks';

interface PopularPacksProps {
  onOpen: (projectId?: string) => void;
  /** A column beside the own installation, or a row of cards under the new one. */
  layout?: 'column' | 'row';
  /** The heading; the column's own by default. */
  title?: string;
}

/**
 * The catalog's most downloaded modpacks, beside the own installation while there is
 * no installation yet and under the new-installation page: each opens its page in
 * the catalog, where it installs. Not shown when the catalog cannot be reached or has
 * none.
 */
export function PopularPacks({ onOpen, layout = 'column', title }: PopularPacksProps) {
  const t = strings.instances.start;
  const row = layout === 'row';
  const headingId = useId();
  const { packs } = usePopularPacks();

  if (packs.length === 0) return null;
  const all = (
    <button
      type="button"
      className={styles.link}
      onClick={() => {
        onOpen();
      }}
    >
      {t.popularAll}
    </button>
  );
  return (
    <section className={row ? styles.popularRow : styles.popular} aria-labelledby={headingId}>
      <div className={styles.popularHead}>
        <h3 id={headingId} className={row ? styles.serversTitle : styles.kicker}>
          {title ?? t.popularTitle}
        </h3>
        {row && all}
      </div>
      <ul className={row ? styles.packsRow : styles.packs}>
        {packs.map((hit) => (
          <li key={hit.id}>
            <button
              type="button"
              className={row ? styles.packCard : styles.pack}
              onClick={() => {
                onOpen(hit.id);
              }}
            >
              <ProjectIcon hit={hit} className={styles.packIcon} />
              <span className={styles.packText}>
                <span className={styles.packTitle} dir="auto">
                  {hit.title}
                </span>
                <span className={styles.packSummary} dir="auto">
                  {hit.summary}
                </span>
              </span>
              <span className={styles.packDownloads}>
                <Icon name="downloads" size={14} />
                <span aria-hidden="true">{compact(hit.downloads)}</span>
                <span className={styles.visuallyHidden}>
                  {strings.mods.downloads({ count: compact(hit.downloads) })}
                </span>
              </span>
            </button>
          </li>
        ))}
      </ul>
      {!row && all}
    </section>
  );
}
