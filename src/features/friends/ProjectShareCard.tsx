import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import type { ModsProject, SiteLink } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { ProjectIcon } from '../mods/CatalogTile';
import styles from './Friends.module.css';
import { sharedProjectOf } from './sharedProjects';

type Read = { state: 'loading' } | { state: 'gone' } | { state: 'failed' } | ModsProject;

const t = strings.friends;

function useSharedProject(link: SiteLink): { read: Read; retry: () => void } {
  const [tries, setTries] = useState(0);
  // What was read, and for which project and try: anything else is still loading.
  const [got, setGot] = useState<{ for: string; read: Read } | null>(null);
  const asked = `${link.kind}/${link.slug} ${String(tries)}`;
  useEffect(() => {
    let live = true;
    sharedProjectOf(link, tries > 0)
      .then((project) => {
        if (live) setGot({ for: asked, read: project ?? { state: 'gone' } });
      })
      .catch(() => {
        if (live) setGot({ for: asked, read: { state: 'failed' } });
      });
    return () => {
      live = false;
    };
    // The kind and slug are the project; the object is new on each render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [asked]);
  return {
    read: got?.for === asked ? got.read : { state: 'loading' },
    retry: () => {
      setTries((n) => n + 1);
    },
  };
}

/**
 * A catalog project a friend shared: its icon, name, kind and summary as
 * the catalog says them, never as the message does, and for the friend "Open", which
 * shows it in Mods.
 */
export function ProjectShareCard({
  project: link,
  from,
  mine,
  onOpen,
}: {
  project: SiteLink;
  from: string;
  mine: boolean;
  onOpen?: ((link: SiteLink) => void) | undefined;
}) {
  const { read, retry } = useSharedProject(link);
  const title = mine ? t.projectYouShared : t.projectShared({ nick: from });
  if (!('id' in read)) {
    return (
      <div className={styles.card}>
        <p className={styles.cardTitle}>{title}</p>
        {read.state === 'failed' ? (
          <div className={styles.inline}>
            <p className={styles.muted}>{t.projectFailed}</p>
            <Button size="small" variant="ghost" onClick={retry}>
              {strings.servers.retry}
            </Button>
          </div>
        ) : (
          <p className={styles.muted}>
            {read.state === 'loading' ? t.projectLoading : t.projectGone}
          </p>
        )}
      </div>
    );
  }
  const name = read.title || read.slug;
  const summary =
    read.translation?.state === 'machine' && read.translation.summary !== ''
      ? read.translation.summary
      : read.summary;
  return (
    <div className={[styles.card, styles.serverCard].join(' ')}>
      <p className={styles.cardTitle}>{title}</p>
      <div className={styles.serverHead}>
        <ProjectIcon hit={read} className={styles.projectIcon} />
        <span className={styles.serverName}>
          <bdi>{name}</bdi>
          <span className={styles.serverAddress}>{strings.mods.project.kinds[read.kind]}</span>
        </span>
      </div>
      {summary !== '' && (
        <p className={styles.projectSummary} dir="auto">
          {summary}
        </p>
      )}
      {!mine && onOpen !== undefined && (
        <div className={styles.inline}>
          <Button
            size="small"
            variant="secondary"
            onClick={() => {
              onOpen({ kind: read.kind, slug: read.slug });
            }}
          >
            {t.projectOpen}
          </Button>
        </div>
      )}
    </div>
  );
}
