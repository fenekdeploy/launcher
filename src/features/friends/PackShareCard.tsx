import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Tag } from '../../components/Tag';
import type { ModsSharedFile } from '../../lib/contracts';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { ProjectIcon } from '../mods/CatalogTile';
import styles from './Friends.module.css';
import { type SharedPack, sharedPackOf } from './packShare';
import { gameVersionName } from '../../lib/format';

type Read = { state: 'loading' } | { state: 'gone' } | { state: 'failed' } | SharedPack;

function useSharedPack(code: string): { read: Read; retry: () => void } {
  const [tries, setTries] = useState(0);
  // What was read, and for which code and try: anything else is still loading.
  const [got, setGot] = useState<{ for: string; read: Read } | null>(null);
  const asked = `${code} ${String(tries)}`;
  useEffect(() => {
    let live = true;
    sharedPackOf(code, tries > 0)
      .then((pack) => {
        if (live) setGot({ for: asked, read: pack ?? { state: 'gone' } });
      })
      .catch(() => {
        if (live) setGot({ for: asked, read: { state: 'failed' } });
      });
    return () => {
      live = false;
    };
  }, [asked, code, tries]);
  return {
    read: got?.for === asked ? got.read : { state: 'loading' },
    retry: () => {
      setTries((n) => n + 1);
    },
  };
}

/** "Minecraft 1.21.1 · Fabric · 42 mods", with what the catalog knows of it. */
function facts(pack: SharedPack): string {
  const t = strings.friends.pack;
  const { game, loader, mods, file } = pack.share;
  const names = strings.loaders.names as Record<string, string | undefined>;
  const own = strings.mods.ownShare;
  const kind =
    file === undefined
      ? null
      : file.kind === 'mod'
        ? own.kindMod
        : file.kind === 'resourcepack'
          ? own.kindResourcepack
          : own.kindShader;
  return [
    kind,
    game == null ? null : strings.loaders.game({ version: gameVersionName(game) }),
    loader == null ? null : (names[loader] ?? null),
    mods == null ? null : t.mods({ count: mods }),
  ]
    .filter((part) => part !== null)
    .join('\u00a0· ');
}

/** Whose and what a player's own file is. */
function fileTitle(file: ModsSharedFile, from: string, mine: boolean): string {
  const t = strings.friends.pack;
  if (mine) return t.youSharedFile;
  return file.kind === 'mod'
    ? t.sharedMod({ nick: from })
    : file.kind === 'resourcepack'
      ? t.sharedResourcepack({ nick: from })
      : t.sharedShader({ nick: from });
}

/**
 * A modpack a friend invites to by its code (stage 6): its icon, name, game
 * and number of mods as the catalog says them, never as the message does (it holds
 * the code alone), and for the friend "Install", which opens the code in Mods.
 * Installing stays a press there.
 */
export function PackShareCard({
  code,
  from,
  mine,
  onOpen,
}: {
  code: string;
  from: string;
  mine: boolean;
  /** Opens the code in Mods; a player's own file names its friend. */
  onOpen?: ((code: string, from: string) => void) | undefined;
}) {
  const t = strings.friends.pack;
  const { read, retry } = useSharedPack(code);
  const file = 'share' in read ? read.share.file : undefined;
  const title =
    file !== undefined
      ? fileTitle(file, from, mine)
      : mine
        ? t.youShared
        : t.shared({ nick: from });
  if (!('share' in read)) {
    return (
      <div className={styles.card}>
        <p className={styles.cardTitle}>{title}</p>
        {read.state === 'failed' ? (
          <div className={styles.inline}>
            <p className={styles.muted}>{strings.friends.projectFailed}</p>
            <Button size="small" variant="ghost" onClick={retry}>
              {strings.servers.retry}
            </Button>
          </div>
        ) : (
          <p className={styles.muted}>
            {read.state === 'loading' ? strings.friends.projectLoading : t.gone}
          </p>
        )}
      </div>
    );
  }
  const name = read.share.title || read.share.code;
  const detail = facts(read);
  return (
    <div className={[styles.card, styles.serverCard].join(' ')}>
      <p className={styles.cardTitle}>{title}</p>
      <div className={styles.serverHead}>
        <ProjectIcon
          hit={{
            icon: file?.icon ?? read.project?.icon ?? null,
            title: name,
            slug: read.share.code,
          }}
          className={styles.projectIcon}
        />
        <span className={styles.serverName}>
          <bdi>{name}</bdi>
          {detail !== '' && <span className={styles.packFacts}>{detail}</span>}
        </span>
      </div>
      {file !== undefined && file.summary !== '' && (
        <p className={styles.cardText}>
          <bdi>{file.summary}</bdi>
        </p>
      )}
      {file !== undefined && (
        <div className={styles.inline}>
          {file.checking ? (
            <>
              <Tag>{t.checking}</Tag>
              <HelpTip label={t.checking}>{t.checkingTip}</HelpTip>
            </>
          ) : (
            <>
              <Tag>{t.madeByPlayer}</Tag>
              <HelpTip label={t.madeByPlayer}>{t.madeByPlayerTip}</HelpTip>
            </>
          )}
        </div>
      )}
      {!mine && onOpen !== undefined && !(file?.checking === true && onPhone()) && (
        <div className={styles.inline}>
          <Button
            size="small"
            variant="secondary"
            onClick={() => {
              onOpen(read.share.code, from);
            }}
          >
            <Icon name="downloads" size={16} />
            {t.install}
          </Button>
        </div>
      )}
    </div>
  );
}
