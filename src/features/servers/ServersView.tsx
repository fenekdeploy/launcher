import { ErrorLine } from '../../components/ErrorLine';
import { onPhone } from '../instances/onPhone';
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { Button } from '../../components/Button';
import { Fact, Facts } from '../../components/Facts';
import { Icon } from '../../components/Icon';
import { LoadFailed } from '../../components/LoadFailed';
import { Loading } from '../../components/Loading';
import { Screen } from '../../components/Screen';
import { Segmented } from '../../components/Segmented';
import { StateDot } from '../../components/StateDot';
import { Tag } from '../../components/Tag';
import a11y from '../../components/a11y.module.css';
import forms from '../../components/forms.module.css';
import type { AdSpot, AppSnapshot, ServerAd } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { useReturns } from '../../lib/useReturns';
import { QUERY_MAX_LENGTH, filterAds, sortAds, type Order } from './servers';
import { countAd, positionOf, useAdPlay, useAdShown, vanillaOf } from '../feed/useAdPlay';
import { useServerAdsState } from '../feed/useServerAds';
import { ServerIcon } from './ServerIcon';
import { PictureCard } from '../../components/PictureCard';
import { ServersPicture } from './ServersPicture';
import { FavoriteButton } from './FavoriteButton';
import { FavoritesView } from './FavoritesView';
import { favoriteEntries } from './favoriteEntries';
import { useFavorites } from './favorites';
import { useGameServers } from './gameServers';
import { ShareButton } from './ShareServer';
import { MonitorView } from './monitor/MonitorView';
import type { PlayLink } from '../../lib/siteLinks';
import styles from './Servers.module.css';
import { gameVersionName } from '../../lib/format';

const t = strings.servers;
const s = strings.feed.serverAd;

/** All the service sends (the core's MAX_ADS). */
const MAX_ADS = 50;
/** Rows in the list; «More servers…» opens the catalog with the rest. */
const LIST_SIZE = 15;
/** The first places of the service's own order stand out in the list. */
const TOP_PLACES = 3;

/** «4 812» online, «Offline», or nothing before the first ping. */
function Players({ ad }: { ad: ServerAd }) {
  if (ad.up === false) return <StateDot tone="neutral" label={s.downShort} />;
  if (ad.online === null) return null;
  return (
    <span
      className={styles.players}
      title={
        ad.max === null
          ? s.onlineOnly({ online: ad.online })
          : s.online({ online: ad.online, max: ad.max })
      }
    >
      <StateDot tone="success" label={s.players({ online: ad.online })} />
    </span>
  );
}

/** What the server is about, as a list in the interface's language. */
function types(ad: ServerAd): string {
  return ad.tags.map((tag) => s.tags[tag]).join(t.typesJoin);
}

function range(ad: ServerAd): string {
  const newest = ad.versions[0] ?? ad.version;
  const oldest = ad.versions[ad.versions.length - 1] ?? ad.version;
  return newest === oldest
    ? gameVersionName(newest)
    : t.range({ from: gameVersionName(oldest), to: gameVersionName(newest) });
}

/**
 * One server of the list: a view of it counts. The first three places of the
 * service's order take a taller row with a bigger icon, a marked
 * number and the first line of their text; they keep that look in any order or search.
 */
function ServerRow({
  ad,
  number,
  place,
  position,
  chosen,
  onChoose,
  rowRef,
}: {
  ad: ServerAd;
  number: number;
  place: number | null;
  /** Its place in the service's order, for the statistics. */
  position: number | null;
  chosen: boolean;
  onChoose: () => void;
  rowRef: (element: HTMLLIElement | null) => void;
}) {
  const row = useRef<HTMLLIElement>(null);
  const spot = useMemo<AdSpot>(() => ({ surface: 'list', position }), [position]);
  useAdShown(row, ad, spot);
  return (
    <li
      ref={(element) => {
        row.current = element;
        rowRef(element);
      }}
      role="option"
      aria-selected={chosen}
      tabIndex={chosen ? 0 : -1}
      className={styles.row}
      data-place={place ?? undefined}
      onClick={() => {
        // Pressing the chosen row again opens nothing new.
        if (!chosen) countAd(ad, 'open', spot);
        onChoose();
      }}
    >
      {place === null ? (
        <span className={styles.number}>{number}</span>
      ) : (
        <span className={styles.place} title={t.place({ place })}>
          {number}
          <span className={a11y.visuallyHidden}>, {t.place({ place })}</span>
        </span>
      )}
      <ServerIcon name={ad.name} icon={ad.icon} size={place === null ? 'small' : 'large'} />
      <span className={styles.nameCell}>
        <span className={styles.name}>
          <bdi className={styles.nameText}>{ad.name}</bdi>
          <span className={styles.address} dir="ltr">
            {ad.address}
          </span>
        </span>
        {place !== null && ad.text !== '' && (
          <span className={styles.lead} dir="auto">
            {ad.text}
          </span>
        )}
      </span>
      <span className={styles.type}>{types(ad)}</span>
      <span className={styles.versions} dir="ltr" title={t.versionHint({ range: range(ad) })}>
        {ad.version}
        <span className={a11y.visuallyHidden}>, {t.versionHint({ range: range(ad) })}</span>
      </span>
      <Players ad={ad} />
      <span className={styles.vetted}>
        {ad.vetted && (
          <span title={t.vettedHint}>
            <Icon name="verified" size={16} />
            <span className={a11y.visuallyHidden}>{t.vetted}</span>
          </span>
        )}
      </span>
    </li>
  );
}

/**
 * The chosen server in full: its banner, text and facts, the version to play and
 * Play, which installs that version when needed and joins the server. Every
 * card of the list stays mounted, hidden while another is chosen, so an install
 * started from one still joins when it is done.
 */
function ServerCard({
  ad,
  snapshot,
  shown,
  position,
  playRef,
}: {
  ad: ServerAd;
  snapshot: AppSnapshot;
  shown: boolean;
  /** Its place in the service's order, for the statistics. */
  position: number | null;
  playRef: (element: HTMLButtonElement | null) => void;
}) {
  const spot = useMemo<AdSpot>(() => ({ surface: 'card', position }), [position]);
  const play = useAdPlay(ad, snapshot, spot);
  const card = useRef<HTMLElement>(null);
  const versionLabel = useId();
  useAdShown(card, ad, spot);
  const { version, error, working, running, inGame, idle, label, hint, copied } = play;
  return (
    <aside ref={card} className={styles.card} aria-label={ad.name} hidden={!shown}>
      {ad.banner !== null && <img className={styles.banner} src={ad.banner} alt="" />}
      <div className={styles.cardHead}>
        <ServerIcon name={ad.name} icon={ad.icon} size="large" />
        <div className={styles.cardTitle}>
          <h3>
            <bdi>{ad.name}</bdi>
          </h3>
          <span className={styles.address} dir="ltr">
            {ad.address}
          </span>
        </div>
        <div className={styles.iconPair}>
          <Button
            variant="ghost"
            size="small"
            className={styles.iconButton}
            aria-label={t.copyAddress}
            title={t.copyAddress}
            onClick={play.copy}
          >
            <Icon name={copied ? 'check' : 'copy'} size={16} />
          </Button>
          <ShareButton
            className={styles.iconButton}
            target={{
              server: { kind: 'ad', id: ad.id },
              name: ad.name,
              address: ad.address,
              icon: ad.icon,
            }}
          />
          <FavoriteButton
            className={styles.iconButton}
            server={{ kind: 'ad', id: ad.id }}
            name={ad.name}
            address={ad.address}
          />
        </div>
      </div>
      <p className={styles.copied} role="status">
        {copied ? s.copied : ''}
      </p>
      <p className={styles.text} dir="auto">
        {ad.text}
      </p>
      {(ad.tags.length > 0 || ad.licensed === true || ad.vetted) && (
        <ul className={styles.tags} aria-label={s.tagsLabel}>
          {ad.vetted && (
            <li>
              <Tag tone="success">
                <span className={styles.tagWords} title={t.vettedHint}>
                  <Icon name="verified" size={14} />
                  {t.vetted}
                </span>
              </Tag>
            </li>
          )}
          {!onPhone() &&
            ad.tags.map((tag) => (
              <li key={tag}>
                <Tag tone="neutral">{s.tags[tag]}</Tag>
              </li>
            ))}
          {ad.licensed === true && (
            <li>
              <Tag tone="success">
                <span className={styles.tagWords}>
                  <Icon name="shield" size={14} />
                  {t.licensed}
                </span>
              </Tag>
            </li>
          )}
        </ul>
      )}
      <Facts>
        <Fact term={t.online}>
          {ad.up === false ? (
            <StateDot tone="neutral" label={s.down} />
          ) : ad.online === null ? (
            '—'
          ) : (
            <StateDot
              tone="success"
              label={
                ad.max === null
                  ? s.onlineOnly({ online: ad.online })
                  : s.online({ online: ad.online, max: ad.max })
              }
            />
          )}
        </Fact>
        {!onPhone() && (
          <Fact term={t.versions} dir="ltr">
            {range(ad)}
          </Fact>
        )}
      </Facts>
      <div className={styles.playArea}>
        {ad.versions.length > 1 && (
          <>
            <span id={versionLabel} className={a11y.visuallyHidden}>
              {t.playVersion}
            </span>
            <select
              className={forms.select}
              aria-labelledby={versionLabel}
              value={version}
              disabled={working}
              onChange={(event) => {
                play.pick(event.target.value);
              }}
            >
              {ad.versions.map((choice) => {
                const mark =
                  choice === ad.version
                    ? s.serverVersion
                    : vanillaOf(snapshot, choice)?.health === 'ready'
                      ? s.installedMark
                      : '';
                return (
                  <option key={choice} value={choice}>
                    {mark === '' ? choice : `${choice} · ${mark}`}
                  </option>
                );
              })}
            </select>
          </>
        )}
        <Button
          ref={playRef}
          variant="primary"
          className={styles.play}
          aria-label={`${label}, ${hint}`}
          title={hint}
          disabled={working || running}
          onClick={() => void play.play()}
        >
          <Icon name="play" size={16} />
          <span className={styles.playText}>{label}</span>
        </Button>
        {running && !inGame && idle && (
          <p className={styles.note} role="status">
            {strings.feed.gameRunning}
          </p>
        )}
        {error !== null && <ErrorLine className={styles.error}>{error}</ErrorLine>}
      </div>
      <div className={styles.cardEnd}>
        <span>
          {s.label}
          {ad.erid !== null && (
            <>
              {' · '}
              <bdi>{s.erid({ erid: ad.erid })}</bdi>
            </>
          )}
        </span>
        <Button variant="ghost" size="small" onClick={play.report}>
          <Icon name="warn" size={16} />
          {t.report}
        </Button>
      </div>
    </aside>
  );
}

/**
 * The Servers tab (the place `servers`): the advertised servers as a dense list
 * on the start side, the chosen one in full beside it.
 * Search, order and filters work on what the service sent; «More servers…» is a
 * placeholder for now.
 */
export function ServersView({
  snapshot,
  initialServer = null,
  initialListing = null,
  onOpenGameSettings = () => undefined,
}: {
  snapshot: AppSnapshot;
  /** A server to show first, as the feed's servers tile asked. */
  initialServer?: string | null;
  /** A server of the catalog to open at once, as a friend's invite asked. */
  initialListing?: { id: string; address: string; play?: PlayLink | undefined } | null;
  /** Settings → Game, where the game's shared server list is turned on. */
  onOpenGameSettings?: () => void;
}) {
  const [refreshes, setRefreshes] = useState(0);
  // Back online: the list is asked for again.
  const returns = useReturns(snapshot.network);
  const { ads, state } = useServerAdsState('servers', MAX_ADS, refreshes + returns);
  const [query, setQuery] = useState('');
  const [order, setOrder] = useState<Order | 'favorites'>('popular');
  const favorites = useFavorites();
  const gameServers = useGameServers(snapshot);
  const favoriteCount = favoriteEntries(favorites, gameServers).length;
  const [chosenId, setChosenId] = useState<string | null>(initialServer);
  /** The catalog open, at its list or at adding a server. */
  const [catalog, setCatalog] = useState<'list' | 'add' | null>(
    initialListing === null ? null : 'list',
  );
  /** The shared server the catalog opens on; once only. */
  const [listing, setListing] = useState(initialListing);
  /** The catalog was left: the focus goes back to what opened it. */
  const [back, setBack] = useState<'list' | 'add' | null>(null);
  const rows = useRef(new Map<string, HTMLLIElement>());
  const plays = useRef(new Map<string, HTMLButtonElement>());
  const more = useRef<HTMLButtonElement>(null);
  const add = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (catalog !== null || back === null) return;
    (back === 'add' ? add : more).current?.focus();
  }, [catalog, back]);

  const found = sortAds(filterAds(ads, query), order === 'favorites' ? 'popular' : order);
  const shown = found.slice(0, LIST_SIZE);
  const chosen = shown.find((ad) => ad.id === chosenId) ?? shown[0];
  const filtered = query.trim() !== '';
  const places = new Map(ads.slice(0, TOP_PLACES).map((ad, index) => [ad.id, index + 1]));

  /** Chooses the row `index` of the list and moves the focus to it. */
  const go = (index: number) => {
    const ad = shown[Math.max(0, Math.min(shown.length - 1, index))];
    if (ad === undefined) return;
    setChosenId(ad.id);
    rows.current.get(ad.id)?.focus();
  };
  const onKey = (event: KeyboardEvent<HTMLUListElement>) => {
    const at = chosen === undefined ? -1 : shown.indexOf(chosen);
    const moves: Record<string, number> = {
      ArrowDown: at + 1,
      ArrowUp: at - 1,
      Home: 0,
      End: shown.length - 1,
    };
    const next = moves[event.key];
    if (next !== undefined) {
      event.preventDefault();
      go(next);
    } else if (event.key === 'Enter' && chosen !== undefined) {
      event.preventDefault();
      plays.current.get(chosen.id)?.focus();
    }
  };

  if (catalog !== null) {
    return (
      <MonitorView
        snapshot={snapshot}
        start={catalog === 'add' ? 'add' : 'catalog'}
        show={catalog === 'list' ? listing : null}
        onBack={() => {
          setListing(null);
          setBack(catalog);
          setCatalog(null);
        }}
      />
    );
  }

  const moreButton = (
    <div className={styles.moreButtons}>
      <Button
        ref={more}
        variant="secondary"
        onClick={() => {
          setCatalog('list');
        }}
      >
        {t.more}
        <Icon name="next" size={18} mirror />
      </Button>
      {!onPhone() && (
        <Button
          ref={add}
          variant="secondary"
          onClick={() => {
            setCatalog('add');
          }}
        >
          <Icon name="plus" size={18} />
          {t.addFree}
        </Button>
      )}
    </div>
  );

  // What leads a tab with no server to show: the whole catalog.
  const catalogButton = (
    <Button
      ref={more}
      variant="primary"
      onClick={() => {
        setCatalog('list');
      }}
    >
      <Icon name="compass" size={18} />
      {t.openCatalog}
    </Button>
  );

  return (
    <Screen
      title={t.title}
      className={styles.screen}
      actions={
        <>
          <div className={styles.search}>
            <Icon name="search" size={16} className={styles.searchIcon} />
            <input
              type="search"
              className={[forms.input, styles.searchInput].join(' ')}
              aria-label={t.find}
              placeholder={onPhone() ? strings.mods.search : t.find}
              value={query}
              maxLength={QUERY_MAX_LENGTH}
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => {
                setQuery(event.target.value.slice(0, QUERY_MAX_LENGTH));
              }}
            />
          </div>
          <Segmented
            label={t.order}
            compact
            value={order}
            options={[
              { value: 'popular', label: t.popular },
              { value: 'newest', label: t.newest },
              {
                value: 'favorites',
                label: favoriteCount > 0 ? t.favoritesCount({ count: favoriteCount }) : t.favorites,
              },
            ]}
            onChange={setOrder}
          />
        </>
      }
    >
      {order === 'favorites' ? (
        <FavoritesView
          snapshot={snapshot}
          query={query}
          onReset={() => {
            setQuery('');
          }}
          onOpenGameSettings={onOpenGameSettings}
          onOpen={(shared) => {
            setListing(shared);
            setCatalog('list');
          }}
          under={moreButton}
          catalog={catalogButton}
        />
      ) : state === 'loading' && ads.length === 0 ? (
        <Loading label={t.loading} />
      ) : state === 'failed' ? (
        <>
          <LoadFailed
            asksItself
            network={snapshot.network}
            text={t.failed}
            report={{ category: 'feed', subcategory: 'server_ads' }}
            onRetry={() => {
              setRefreshes((count) => count + 1);
            }}
          />
          {/* The catalog behind the button needs the internet too. */}
          {snapshot.network !== 'offline' && <div className={styles.footer}>{moreButton}</div>}
        </>
      ) : ads.length === 0 ? (
        <PictureCard
          picture={<ServersPicture />}
          title={t.emptyTitle}
          text={t.emptyText}
          actions={
            <>
              {catalogButton}
              {!onPhone() && (
                <Button
                  ref={add}
                  variant="secondary"
                  onClick={() => {
                    setCatalog('add');
                  }}
                >
                  <Icon name="plus" size={18} />
                  {t.addFree}
                </Button>
              )}
            </>
          }
        />
      ) : (
        <>
          <div className={styles.layout}>
            <div className={styles.listColumn}>
              <div className={styles.listPanel}>
                <div className={styles.columns} aria-hidden="true">
                  <span />
                  <span />
                  <span>{t.server}</span>
                  <span className={styles.type}>{t.type}</span>
                  <span className={styles.versions}>{t.version}</span>
                  <span>{t.online}</span>
                  <span className={styles.vetted} title={t.vetted}>
                    <Icon name="verified" size={14} />
                  </span>
                </div>
                {shown.length === 0 ? (
                  <div className={styles.nothing}>
                    <p>{t.nothing}</p>
                    <Button
                      size="small"
                      variant="secondary"
                      onClick={() => {
                        setQuery('');
                      }}
                    >
                      {t.reset}
                    </Button>
                  </div>
                ) : (
                  <ul role="listbox" aria-label={t.list} className={styles.list} onKeyDown={onKey}>
                    {shown.map((ad, index) => (
                      <ServerRow
                        key={ad.id}
                        ad={ad}
                        number={index + 1}
                        place={places.get(ad.id) ?? null}
                        position={positionOf(ads, ad)}
                        chosen={ad.id === chosen?.id}
                        onChoose={() => {
                          setChosenId(ad.id);
                        }}
                        rowRef={(element) => {
                          if (element === null) rows.current.delete(ad.id);
                          else rows.current.set(ad.id, element);
                        }}
                      />
                    ))}
                  </ul>
                )}
              </div>
              <div className={styles.under}>
                {moreButton}
                <p className={styles.count}>
                  {filtered || found.length > shown.length
                    ? t.shown({ shown: shown.length, total: found.length })
                    : null}
                </p>
              </div>
            </div>
            {shown.length > 0 && (
              <div className={styles.cards}>
                {shown.map((ad) => (
                  <ServerCard
                    key={ad.id}
                    ad={ad}
                    snapshot={snapshot}
                    shown={ad.id === chosen?.id}
                    position={positionOf(ads, ad)}
                    playRef={(element) => {
                      if (element === null) plays.current.delete(ad.id);
                      else plays.current.set(ad.id, element);
                    }}
                  />
                ))}
              </div>
            )}
          </div>
        </>
      )}
    </Screen>
  );
}
