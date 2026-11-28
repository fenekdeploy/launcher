import { useEffect, useRef, useState } from 'react';
import { Button } from '../components/Button';
import { Icon } from '../components/Icon';
import type { SiteLink } from '../lib/contracts';
import { ipc, onSiteLinksSent } from '../lib/ipc';
import { isSiteLink } from '../lib/siteLinks';
import { strings } from '../lib/strings';
import styles from './SiteLinkCards.module.css';

/** Cards shown at once at most; older ones give way. */
export const MAX_CARDS = 3;
/** Links read from one event at most (the service keeps 20 an account). */
const MAX_TAKEN = 20;

interface Card {
  key: number;
  link: SiteLink;
  /** The project's name from our catalog, once read. */
  title: string | null;
}

/**
 * Projects the player sent from the website to their launchers: a card each,
 * which opens the project's page in Mods. Only a known kind and a catalog slug come
 * through; the name is read from our catalog, never from what was sent.
 */
export function SiteLinkCards({ onOpen }: { onOpen: (link: SiteLink) => void }) {
  const [cards, setCards] = useState<readonly Card[]>([]);
  const next = useRef(0);
  useEffect(() => {
    let gone = false;
    const stop = onSiteLinksSent((sent) => {
      const fresh = sent
        .slice(0, MAX_TAKEN)
        .filter(isSiteLink)
        .map((link) => ({
          key: (next.current += 1),
          link: { kind: link.kind, slug: link.slug },
          title: null,
        }));
      if (fresh.length === 0) return;
      setCards((shown) => [...shown, ...fresh].slice(-MAX_CARDS));
      for (const card of fresh.slice(-MAX_CARDS)) {
        ipc
          .modsProject(card.link.slug)
          .then((project) => {
            if (gone) return;
            setCards((shown) =>
              shown.map((c) => (c.key === card.key ? { ...c, title: project.title } : c)),
            );
          })
          .catch(() => undefined);
      }
    });
    return () => {
      gone = true;
      stop();
    };
  }, []);

  if (cards.length === 0) return null;
  const t = strings.siteLinks;
  const dismiss = (key: number) => {
    setCards((shown) => shown.filter((c) => c.key !== key));
  };
  return (
    <section className={styles.stack} aria-label={t.label}>
      {cards.map((card) => (
        <div key={card.key} className={styles.card} role="status">
          <span className={styles.icon}>
            <Icon name="link" size={18} />
          </span>
          <span className={styles.text}>
            <span className={styles.from}>{t.fromSite}</span>
            <span className={styles.name} dir="auto">
              {card.title ?? card.link.slug}
            </span>
          </span>
          <Button
            variant="primary"
            size="small"
            onClick={() => {
              dismiss(card.key);
              onOpen(card.link);
            }}
          >
            {t.open}
          </Button>
          <button
            type="button"
            className={styles.close}
            aria-label={t.dismiss}
            title={t.dismiss}
            onClick={() => {
              dismiss(card.key);
            }}
          >
            <Icon name="x" size={16} />
          </button>
        </div>
      ))}
    </section>
  );
}
