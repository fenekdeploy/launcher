import { ErrorLine } from '../../components/ErrorLine';
import { useMemo, useRef } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { StateDot } from '../../components/StateDot';
import a11y from '../../components/a11y.module.css';
import type { AdSpot, AppSnapshot, ServerAd } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { ServerIcon } from '../servers/ServerIcon';
import { countAd, useAdPlay, useAdShown } from './useAdPlay';
import styles from './ServersTile.module.css';

/** The first places of the service's order stand out, as on the Servers tab. */
const TOP_PLACES = 3;

function Online({ ad }: { ad: ServerAd }) {
  const s = strings.feed.serverAd;
  if (ad.up === false) return <StateDot tone="neutral" label={s.downShort} />;
  if (ad.online === null) return null;
  return <StateDot tone="success" label={s.players({ online: ad.online })} />;
}

/** The number of a row, marked for the first three places. */
function Place({ number }: { number: number }) {
  if (number > TOP_PLACES) return <span className={styles.number}>{number}</span>;
  const place = strings.servers.place({ place: number });
  return (
    <span className={styles.place} data-first={number === 1 || undefined} title={place}>
      {number}
      <span className={a11y.visuallyHidden}>, {place}</span>
    </span>
  );
}

/** Where a row of the tile is, for the statistics: the feed's list, at its number. */
function useSpot(number: number): AdSpot {
  return useMemo(() => ({ surface: 'feedList', position: number }), [number]);
}

/** A row of the tile: a view of it counts; it opens the server on the tab. */
function Row({ ad, number, onOpen }: { ad: ServerAd; number: number; onOpen: () => void }) {
  const row = useRef<HTMLLIElement>(null);
  const spot = useSpot(number);
  useAdShown(row, ad, spot);
  return (
    <li ref={row} className={styles.row}>
      <Place number={number} />
      <button
        type="button"
        className={styles.open}
        onClick={() => {
          countAd(ad, 'open', spot);
          onOpen();
        }}
      >
        <ServerIcon name={ad.name} icon={ad.icon} size="small" />
        <bdi className={styles.name}>{ad.name}</bdi>
      </button>
      <Online ad={ad} />
    </li>
  );
}

/** The first place: its text under the name, and Play straight into the server. */
function FirstRow({
  ad,
  snapshot,
  onOpen,
}: {
  ad: ServerAd;
  snapshot: AppSnapshot;
  onOpen: () => void;
}) {
  const row = useRef<HTMLLIElement>(null);
  const spot = useSpot(1);
  const play = useAdPlay(ad, snapshot, spot);
  useAdShown(row, ad, spot);
  const { error, working, running, inGame, idle, label, hint } = play;
  return (
    <li ref={row} className={styles.row} data-first="">
      <Place number={1} />
      <button
        type="button"
        className={styles.open}
        onClick={() => {
          countAd(ad, 'open', spot);
          onOpen();
        }}
      >
        <ServerIcon name={ad.name} icon={ad.icon} size="large" />
        <span className={styles.nameCell}>
          <bdi className={styles.name}>{ad.name}</bdi>
          {ad.text !== '' && (
            <span className={styles.lead} dir="auto">
              {ad.text}
            </span>
          )}
        </span>
      </button>
      <Button
        variant="primary"
        size="small"
        className={styles.play}
        aria-label={`${label}, ${hint}`}
        title={`${label}, ${hint}`}
        disabled={working || running}
        onClick={() => void play.play()}
      >
        <Icon name="play" size={16} />
        <span className={styles.playLabel}>{label}</span>
      </Button>
      {running && !inGame && idle && (
        <p className={styles.note} role="status">
          {strings.feed.gameRunning}
        </p>
      )}
      {error !== null && <ErrorLine className={styles.error}>{error}</ErrorLine>}
    </li>
  );
}

/**
 * The Servers tab's list as one tile of the feed: the
 * first place with its text and Play, more rows that open the server on the tab, and
 * More servers…
 */
export function ServersTile({
  first,
  rest,
  snapshot,
  onOpenServers,
}: {
  first: ServerAd;
  rest: readonly ServerAd[];
  snapshot: AppSnapshot;
  onOpenServers: (adId: string | null) => void;
}) {
  const t = strings.servers;
  return (
    <article className={styles.tile} aria-label={t.title}>
      <div className={styles.head}>
        <h3 className={styles.title}>
          <Icon name="server" size={18} />
          {t.title}
        </h3>
        <span className={styles.adMark}>{strings.feed.serverAd.label}</span>
      </div>
      <ol className={styles.list} aria-label={t.list}>
        <FirstRow
          ad={first}
          snapshot={snapshot}
          onOpen={() => {
            onOpenServers(first.id);
          }}
        />
        {rest.map((ad, index) => (
          <Row
            key={ad.id}
            ad={ad}
            number={index + 2}
            onOpen={() => {
              onOpenServers(ad.id);
            }}
          />
        ))}
      </ol>
      <button
        type="button"
        className={styles.more}
        onClick={() => {
          onOpenServers(null);
        }}
      >
        {t.more}
        <Icon name="next" size={16} mirror />
      </button>
    </article>
  );
}
