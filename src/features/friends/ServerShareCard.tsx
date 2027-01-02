import { ErrorLine } from '../../components/ErrorLine';
import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { StateDot } from '../../components/StateDot';
import { sharedNumber, type SharedServer } from '../../lib/serverShare';
import { strings } from '../../lib/strings';
import { ServerIcon } from '../servers/ServerIcon';
import styles from './Friends.module.css';
import type { GameForInvites } from './InviteCard';
import { factsOf, type ServerFacts } from './sharedServers';
import { gameVersionName } from '../../lib/format';

type Read = { state: 'loading' } | { state: 'gone' } | { state: 'failed' } | ServerFacts;

const t = strings.friends;

function useServerFacts(server: SharedServer): { read: Read; retry: () => void } {
  const key = sharedNumber(server);
  const [tries, setTries] = useState(0);
  // What was read, and for which number and try: anything else is still loading.
  const [got, setGot] = useState<{ for: string; read: Read } | null>(null);
  const asked = `${key} ${String(tries)}`;
  useEffect(() => {
    let live = true;
    factsOf(server, tries > 0)
      .then((facts) => {
        if (live) setGot({ for: asked, read: facts ?? { state: 'gone' } });
      })
      .catch(() => {
        if (live) setGot({ for: asked, read: { state: 'failed' } });
      });
    return () => {
      live = false;
    };
    // The number is the server; the object is new on each render.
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
 * A server a friend shared: its name, address, players and versions as
 * the catalog or the ads say them, never as the message does, and for the invited player
 * Play (installs the server's version when needed, then joins) and Open (shows it in
 * Servers). No «Ad» mark here: in a chat it is a friend's invite.
 */
export function ServerShareCard({
  server,
  from,
  mine,
  game,
}: {
  server: SharedServer;
  from: string;
  mine: boolean;
  game: GameForInvites;
}) {
  const { read, retry } = useServerFacts(server);
  const title = mine ? t.youInvited : t.invitedTo({ nick: from });
  if (!('name' in read)) {
    return (
      <div className={styles.card}>
        <p className={styles.cardTitle}>{title}</p>
        {read.state === 'failed' ? (
          <div className={styles.inline}>
            <p className={styles.muted}>{t.serverFailed}</p>
            <Button size="small" variant="ghost" onClick={retry}>
              {strings.servers.retry}
            </Button>
          </div>
        ) : (
          <p className={styles.muted}>
            {read.state === 'loading' ? t.serverLoading : t.serverGone}
          </p>
        )}
      </div>
    );
  }
  return <ServerCardBody server={server} facts={read} title={title} mine={mine} game={game} />;
}

function ServerCardBody({
  server,
  facts,
  title,
  mine,
  game,
}: {
  server: SharedServer;
  facts: ServerFacts;
  title: string;
  mine: boolean;
  game: GameForInvites;
}) {
  const servers = game.servers;
  const key = `share:${sharedNumber(server)}`;
  const view = servers?.play.view(key, facts.version);
  const online =
    facts.up === false
      ? null
      : facts.online === null
        ? null
        : facts.max === null
          ? t.serverOnline({ online: facts.online })
          : t.serverPlayers({ online: facts.online, max: facts.max });
  const versions =
    facts.oldest === facts.newest
      ? facts.newest
      : strings.servers.range({
          from: gameVersionName(facts.oldest),
          to: gameVersionName(facts.newest),
        });
  return (
    <div className={[styles.card, styles.serverCard].join(' ')}>
      <p className={styles.cardTitle}>{title}</p>
      <div className={styles.serverHead}>
        <ServerIcon name={facts.name} icon={facts.icon} size="large" />
        <span className={styles.serverName}>
          <bdi>{facts.name}</bdi>
          <span className={styles.serverAddress} dir="ltr">
            {facts.address}
          </span>
        </span>
      </div>
      <p className={styles.cardFacts}>
        {facts.up === false ? (
          <StateDot tone="neutral" label={t.serverOffline} />
        ) : (
          online !== null && <StateDot tone="success" label={online} />
        )}
        <span dir="ltr">{versions}</span>
      </p>
      {!mine && servers !== undefined && view !== undefined && (
        <>
          <div className={styles.inline}>
            <Button
              size="small"
              variant="primary"
              title={view.hint}
              aria-label={`${view.label}, ${view.hint}`}
              disabled={view.blocked && !view.working}
              aria-disabled={view.working ? 'true' : undefined}
              aria-busy={view.working ? 'true' : undefined}
              onClick={() => {
                void servers.play.play(
                  {
                    key,
                    address: facts.address,
                    licensed: facts.licensed,
                    ad: server.kind === 'ad' ? server.id : null,
                  },
                  facts.version,
                );
              }}
            >
              <Icon name="play" size={16} />
              {view.label}
            </Button>
            <Button
              size="small"
              variant="secondary"
              onClick={() => {
                servers.open(server, facts.address);
              }}
            >
              {t.serverOpen}
            </Button>
          </div>
          {view.error !== null && <ErrorLine className={styles.error}>{view.error}</ErrorLine>}
        </>
      )}
    </div>
  );
}
