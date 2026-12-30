import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from 'react';
import { Button } from '../../components/Button';
import { Fact, Facts } from '../../components/Facts';
import { Icon } from '../../components/Icon';
import { StateDot } from '../../components/StateDot';
import { Tag } from '../../components/Tag';
import a11y from '../../components/a11y.module.css';
import forms from '../../components/forms.module.css';
import type { AppSnapshot, GameServer, GameServerStatus } from '../../lib/contracts';
import { sharedNumber } from '../../lib/serverShare';
import { strings } from '../../lib/strings';
import { useServerPlay, vanillaOf, type ServerPlay } from '../feed/useServerPlay';
import type { ServerFacts } from '../friends/sharedServers';
import { FavoriteButton } from './FavoriteButton';
import { ServerIcon } from './ServerIcon';
import { ShareButton } from './ShareServer';
import { favoriteFacts } from './favoriteFacts';
import { favoriteEntries, type FavoriteEntry } from './favoriteEntries';
import { useFavorites, type Favorite } from './favorites';
import {
  NAME_MAX,
  addGameServer,
  gameIcon,
  gameKey,
  gameName,
  moveGameServer,
  playedFrom,
  rememberPlayed,
  removeGameServer,
  renameGameServer,
  useGameServers,
  useGameStatuses,
} from './gameServers';
import { QUERY_MAX_LENGTH } from './servers';
import { useCopy } from './useCopy';
import { GameAddForm, Grip, type RowDrag } from './GameServerParts';
import styles from './Servers.module.css';
import { PictureCard } from '../../components/PictureCard';
import { ServersPicture } from './ServersPicture';
import { shownServerAddress } from '../../lib/serverAddress';
import { gameVersionName } from '../../lib/format';

/** A game server's name as shown; the game's own when it has none. */
function gameServerName(server: GameServer): string {
  const name = gameName(server.name);
  return name === '' ? t.gameDefaultName : name;
}

const t = strings.servers;
const s = strings.feed.serverAd;

/** Servers read at once: a long list does not ask the catalog for all of them together. */
const READS_AT_ONCE = 4;

type Read = { state: 'loading' } | { state: 'gone' } | { state: 'failed' } | ServerFacts;

const LOADING: Read = { state: 'loading' };

/** How far the read is; `ready` when the facts are in. */
function stateOf(read: Read): 'loading' | 'gone' | 'failed' | 'ready' {
  return 'name' in read ? 'ready' : read.state;
}

function factsIn(read: Read): ServerFacts | null {
  return 'name' in read ? read : null;
}

/** Reads every favourite, a few at a time; `retry` reads one again. */
function useFavoriteReads(list: readonly Favorite[]) {
  const [reads, setReads] = useState<ReadonlyMap<string, Read>>(() => new Map());
  const started = useRef(new Set<string>());
  const queue = useRef<{ favorite: Favorite; again: boolean }[]>([]);
  const active = useRef(0);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);

  const pump = useCallback(function next() {
    while (active.current < READS_AT_ONCE) {
      const job = queue.current.shift();
      if (job === undefined) return;
      const key = sharedNumber(job.favorite.server);
      active.current += 1;
      void favoriteFacts(job.favorite, job.again)
        .then(
          (facts): Read => facts ?? { state: 'gone' },
          (): Read => ({ state: 'failed' }),
        )
        .then((read) => {
          active.current -= 1;
          if (!live.current) return;
          setReads((was) => new Map(was).set(key, read));
          next();
        });
    }
  }, []);

  useEffect(() => {
    for (const favorite of list) {
      const key = sharedNumber(favorite.server);
      if (started.current.has(key)) continue;
      started.current.add(key);
      queue.current.push({ favorite, again: false });
    }
    pump();
  }, [list, pump]);

  const retry = (favorite: Favorite) => {
    const key = sharedNumber(favorite.server);
    setReads((was) => {
      const next = new Map(was);
      next.delete(key);
      return next;
    });
    queue.current.push({ favorite, again: true });
    pump();
  };

  return {
    readOf: (favorite: Favorite) => reads.get(sharedNumber(favorite.server)) ?? LOADING,
    retry,
  };
}

/** The name and address to show: the server's own now, else the kept ones. */
function shownOf(favorite: Favorite, read: Read) {
  const facts = factsIn(read);
  return {
    name: facts?.name ?? favorite.name,
    address: facts?.address ?? favorite.address,
    icon: facts?.icon ?? null,
  };
}

function matches(favorite: Favorite, read: Read, query: string): boolean {
  if (query === '') return true;
  const { name, address } = shownOf(favorite, read);
  return name.toLocaleLowerCase().includes(query) || address.toLowerCase().includes(query);
}

function rangeOf(facts: ServerFacts): string {
  return facts.oldest === facts.newest
    ? facts.newest
    : t.range({ from: gameVersionName(facts.oldest), to: gameVersionName(facts.newest) });
}

function onlineLabel(facts: ServerFacts): string | null {
  if (facts.online === null) return null;
  return facts.max === null
    ? s.onlineOnly({ online: facts.online })
    : s.online({ online: facts.online, max: facts.max });
}

function FavoriteRow({
  favorite,
  read,
  number,
  chosen,
  onChoose,
  rowRef,
  grip,
  drag,
}: {
  favorite: Favorite;
  read: Read;
  number: number;
  chosen: boolean;
  onChoose: () => void;
  rowRef: (element: HTMLLIElement | null) => void;
  grip: ReactNode;
  drag: RowDrag | undefined;
}) {
  const facts = factsIn(read);
  const { name, address, icon } = shownOf(favorite, read);
  const online = facts === null ? null : onlineLabel(facts);
  return (
    <li
      ref={rowRef}
      role="option"
      aria-selected={chosen}
      tabIndex={chosen ? 0 : -1}
      className={styles.row}
      data-movable={grip === null ? undefined : true}
      data-drag={drag}
      onClick={onChoose}
    >
      <span className={styles.number}>
        <span className={styles.numberText}>{number}</span>
        {grip}
      </span>
      <ServerIcon name={name} icon={icon} size="small" />
      <span className={styles.nameCell}>
        <span className={styles.name}>
          <bdi className={styles.nameText}>{name}</bdi>
          <span className={styles.address} dir="ltr">
            {shownServerAddress(address)}
          </span>
        </span>
      </span>
      <span className={styles.type}>{facts?.tags.map((tag) => s.tags[tag]).join(t.typesJoin)}</span>
      <span className={styles.versions} dir="ltr">
        {facts?.version}
      </span>
      <span className={styles.players}>
        {facts === null ? (
          stateOf(read) === 'loading' ? null : (
            <span title={stateOf(read) === 'gone' ? t.favoriteGone : t.favoriteFailed}>—</span>
          )
        ) : facts.up === false ? (
          <StateDot tone="neutral" label={s.downShort} />
        ) : (
          facts.online !== null &&
          online !== null && <StateDot tone="success" label={s.players({ online: facts.online })} />
        )}
      </span>
      <span className={styles.vetted} />
    </li>
  );
}

/**
 * A favourite in full: what the ads or the catalog say of it now, the version to play
 * and Play. A server that is gone keeps its name and address, to copy or take out.
 */
function FavoriteCard({
  favorite,
  read,
  snapshot,
  play,
  shown,
  gameFull,
  onRetry,
  onOpen,
  playRef,
}: {
  favorite: Favorite;
  read: Read;
  snapshot: AppSnapshot;
  play: ServerPlay;
  shown: boolean;
  /** The game's full list could not take it. */
  gameFull: boolean;
  onRetry: () => void;
  onOpen: (listing: { id: string; address: string }) => void;
  playRef: (element: HTMLButtonElement | null) => void;
}) {
  const facts = factsIn(read);
  const { name, address, icon } = shownOf(favorite, read);
  const [picked, setPicked] = useState<string | null>(null);
  const versionLabel = useId();
  const { copied, copy } = useCopy(address);
  return (
    <aside className={styles.card} aria-label={name} hidden={!shown}>
      <div className={styles.cardHead}>
        <ServerIcon name={name} icon={icon} size="large" />
        <div className={styles.cardTitle}>
          <h3>
            <bdi>{name}</bdi>
          </h3>
          <span className={styles.address} dir="ltr">
            {shownServerAddress(address)}
          </span>
        </div>
        <div className={styles.iconPair}>
          <Button
            variant="ghost"
            size="small"
            className={styles.iconButton}
            aria-label={t.copyAddress}
            title={t.copyAddress}
            onClick={copy}
          >
            <Icon name={copied ? 'check' : 'copy'} size={16} />
          </Button>
          {stateOf(read) !== 'gone' && (
            <ShareButton
              className={styles.iconButton}
              target={{ server: favorite.server, name, address, icon }}
            />
          )}
          <FavoriteButton
            className={styles.iconButton}
            server={favorite.server}
            name={name}
            address={address}
          />
        </div>
      </div>
      <p className={styles.copied} role="status">
        {copied ? s.copied : ''}
      </p>
      {gameFull && <p className={styles.note}>{t.gameFull}</p>}
      {facts === null ? (
        stateOf(read) === 'failed' ? (
          <div className={styles.failed}>
            <p className={styles.note}>{t.favoriteFailed}</p>
            <Button size="small" variant="secondary" onClick={onRetry}>
              {t.retry}
            </Button>
          </div>
        ) : (
          <p className={styles.note} role={stateOf(read) === 'loading' ? 'status' : undefined}>
            {stateOf(read) === 'loading' ? t.favoritesLoading : t.favoriteGone}
          </p>
        )
      ) : (
        <FavoritePlay
          favorite={favorite}
          facts={facts}
          snapshot={snapshot}
          play={play}
          picked={picked}
          onPick={setPicked}
          versionLabel={versionLabel}
          playRef={playRef}
          onOpen={onOpen}
        />
      )}
    </aside>
  );
}

function FavoritePlay({
  favorite,
  facts,
  snapshot,
  play,
  picked,
  onPick,
  versionLabel,
  playRef,
  onOpen,
}: {
  favorite: Favorite;
  facts: ServerFacts;
  snapshot: AppSnapshot;
  play: ServerPlay;
  picked: string | null;
  onPick: (version: string) => void;
  versionLabel: string;
  playRef: (element: HTMLButtonElement | null) => void;
  onOpen: (listing: { id: string; address: string }) => void;
}) {
  const server = favorite.server;
  const version = picked !== null && facts.versions.includes(picked) ? picked : facts.version;
  const key = server.kind === 'ad' ? `ad:${server.id}` : `monitor:${server.id}`;
  const view = play.view(key, version);
  const online = onlineLabel(facts);
  return (
    <>
      {(facts.tags.length > 0 || facts.licensed === true) && (
        <ul className={styles.tags} aria-label={s.tagsLabel}>
          {facts.tags.map((tag) => (
            <li key={tag}>
              <Tag tone="neutral">{s.tags[tag]}</Tag>
            </li>
          ))}
          {facts.licensed === true && (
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
          {facts.up === false ? (
            <StateDot tone="neutral" label={s.down} />
          ) : online === null ? (
            '—'
          ) : (
            <StateDot tone="success" label={online} />
          )}
        </Fact>
        <Fact term={t.versions} dir="ltr">
          {rangeOf(facts)}
        </Fact>
      </Facts>
      <div className={styles.playArea}>
        {facts.versions.length > 1 && (
          <>
            <span id={versionLabel} className={a11y.visuallyHidden}>
              {t.playVersion}
            </span>
            <select
              className={forms.select}
              aria-labelledby={versionLabel}
              value={version}
              disabled={view.working}
              onChange={(event) => {
                onPick(event.target.value);
              }}
            >
              {facts.versions.map((choice) => {
                const mark =
                  choice === facts.version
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
          aria-label={`${view.label}, ${view.hint}`}
          title={view.hint}
          disabled={view.blocked}
          onClick={() => {
            void play.play(
              {
                key,
                address: facts.address,
                licensed: facts.licensed,
                ad: server.kind === 'ad' ? server.id : null,
              },
              version,
            );
          }}
        >
          <Icon name="play" size={16} />
          {view.label}
        </Button>
        {play.running && !view.inGame && play.idle && (
          <p className={styles.note} role="status">
            {strings.feed.gameRunning}
          </p>
        )}
        {view.error !== null && (
          <p className={styles.error} role="alert">
            {view.error}
          </p>
        )}
      </div>
      {server.kind === 'listing' && (
        <div className={styles.cardEnd}>
          <Button
            variant="ghost"
            size="small"
            onClick={() => {
              onOpen({ id: server.id, address: facts.address });
            }}
          >
            {t.favoriteOpen}
            <Icon name="next" size={16} mirror />
          </Button>
        </div>
      )}
    </>
  );
}

/** A server of the game's own list: its picture, name and address, no facts. */
function GameRow({
  server,
  status,
  number,
  chosen,
  onChoose,
  rowRef,
  grip,
  drag,
}: {
  server: GameServer;
  status: GameServerStatus | undefined;
  number: number;
  chosen: boolean;
  onChoose: () => void;
  rowRef: (element: HTMLLIElement | null) => void;
  grip: ReactNode;
  drag: RowDrag | undefined;
}) {
  const name = gameServerName(server);
  return (
    <li
      ref={rowRef}
      role="option"
      aria-selected={chosen}
      tabIndex={chosen ? 0 : -1}
      className={styles.row}
      data-movable={grip === null ? undefined : true}
      data-drag={drag}
      onClick={onChoose}
    >
      <span className={styles.number}>
        <span className={styles.numberText}>{number}</span>
        {grip}
      </span>
      <ServerIcon name={name} icon={gameIcon(server)} size="small" />
      <span className={styles.nameCell}>
        <span className={styles.name}>
          <bdi className={styles.nameText}>{name}</bdi>
          <span className={styles.address} dir="ltr">
            {shownServerAddress(server.address)}
          </span>
        </span>
      </span>
      <span className={styles.type} />
      <span className={styles.versions} dir="ltr">
        {status?.state === 'up' ? <bdi>{status.version}</bdi> : null}
      </span>
      <span className={styles.players}>
        <GameOnline status={status} short />
      </span>
      <span className={styles.vetted} />
    </li>
  );
}

/** A game server's players as the list or the card shows them (stage 3). */
function GameOnline({ status, short }: { status: GameServerStatus | undefined; short: boolean }) {
  if (status === undefined) return short ? null : <>—</>;
  if (status.state === 'down')
    return <StateDot tone="neutral" label={short ? s.downShort : s.down} />;
  if (status.state === 'unknown' || status.online === undefined)
    return <span title={status.state === 'unknown' ? t.gameUnknown : undefined}>—</span>;
  const label = short
    ? s.players({ online: status.online })
    : status.max === undefined
      ? s.onlineOnly({ online: status.online })
      : s.online({ online: status.online, max: status.max });
  return <StateDot tone="success" label={label} />;
}

/** What the game server said of itself, in the card. */
function GameFacts({ status }: { status: GameServerStatus | undefined }) {
  if (status === undefined) return null;
  return (
    <>
      <Facts>
        <Fact term={t.online}>
          <GameOnline status={status} short={false} />
        </Fact>
        {status.state === 'up' && status.version !== undefined && (
          <Fact term={t.version} dir="ltr">
            <bdi>{status.version}</bdi>
          </Fact>
        )}
        {status.state === 'up' && status.pingMs !== undefined && (
          <Fact term={t.gamePing}>{t.gamePingMs({ ms: status.pingMs })}</Fact>
        )}
      </Facts>
      {status.state === 'up' && status.motd !== undefined && (
        <p className={styles.note} dir="auto">
          {status.motd}
        </p>
      )}
      <p className={styles.note}>{status.state === 'unknown' ? t.gameUnknown : t.gameStatusNote}</p>
    </>
  );
}

/** The installations a game server can be joined from: ready, with the shared list. */
function joinable(snapshot: AppSnapshot) {
  return snapshot.instances
    .filter((instance) => !instance.ownGameSettings && instance.health === 'ready')
    .sort((a, b) => (b.lastPlayedAt ?? '').localeCompare(a.lastPlayedAt ?? ''));
}

/**
 * A server of the game's list in full: its address to copy, the bookmark that
 * takes it out of the game too, and Play from an installation: the one it was last
 * joined from here, else the one played most recently.
 */
function GameCard({
  server,
  status,
  snapshot,
  play,
  shown,
  playRef,
}: {
  server: GameServer;
  status: GameServerStatus | undefined;
  snapshot: AppSnapshot;
  play: ServerPlay;
  shown: boolean;
  playRef: (element: HTMLButtonElement | null) => void;
}) {
  const name = gameServerName(server);
  const { copied, copy } = useCopy(server.address);
  const [picked, setPicked] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const label = useId();
  const choices = joinable(snapshot);
  const remembered = playedFrom(server.address);
  const chosen =
    [picked, remembered].find(
      (id): id is string => id !== null && choices.some((one) => one.id === id),
    ) ??
    choices[0]?.id ??
    null;
  const key = `game:${gameKey(server.address)}`;
  const view = play.view(key, '');
  const instance = choices.find((one) => one.id === chosen);
  const [naming, setNaming] = useState<string | null>(null);
  const pencil = useRef<HTMLButtonElement>(null);
  const stopNaming = () => {
    setNaming(null);
    requestAnimationFrame(() => pencil.current?.focus());
  };
  const saveName = () => {
    if (naming === null) return;
    const wanted = naming;
    setFailed(false);
    stopNaming();
    void renameGameServer(server.address, wanted).then((done) => {
      if (done === 'failed' || done === 'off') setFailed(true);
    });
  };
  return (
    <aside className={styles.card} aria-label={name} hidden={!shown}>
      <div className={styles.cardHead}>
        <ServerIcon name={name} icon={gameIcon(server)} size="large" />
        {naming !== null ? (
          <form
            className={styles.renameHead}
            onSubmit={(event) => {
              event.preventDefault();
              saveName();
            }}
          >
            <input
              className={forms.input}
              dir="auto"
              value={naming}
              maxLength={NAME_MAX}
              aria-label={t.gameRenameName}
              autoComplete="off"
              autoFocus
              onChange={(event) => {
                setNaming(event.target.value);
              }}
              onKeyDown={(event) => {
                if (event.key === 'Escape') {
                  event.preventDefault();
                  event.stopPropagation();
                  stopNaming();
                }
              }}
            />
            <div className={styles.formActions}>
              <Button type="submit" size="small" variant="primary">
                {t.gameRenameSave}
              </Button>
              <Button type="button" size="small" variant="secondary" onClick={stopNaming}>
                {t.gameCancel}
              </Button>
            </div>
          </form>
        ) : (
          <div className={styles.cardTitle}>
            <h3>
              <bdi>{name}</bdi>
            </h3>
            <span className={styles.address} dir="ltr">
              {shownServerAddress(server.address)}
            </span>
          </div>
        )}
        {naming === null && (
          <div className={styles.iconPair}>
            <Button
              ref={pencil}
              variant="ghost"
              size="small"
              className={styles.iconButton}
              aria-label={t.gameRename}
              title={t.gameRename}
              onClick={() => {
                setNaming(name === t.gameDefaultName && gameName(server.name) === '' ? '' : name);
              }}
            >
              <Icon name="edit" size={16} />
            </Button>
            <Button
              variant="ghost"
              size="small"
              className={styles.iconButton}
              aria-label={t.copyAddress}
              title={t.copyAddress}
              onClick={copy}
            >
              <Icon name={copied ? 'check' : 'copy'} size={16} />
            </Button>
            <Button
              variant="ghost"
              size="small"
              className={[styles.iconButton, styles.favoriteOn].join(' ')}
              aria-label={t.gameRemove}
              aria-pressed={true}
              title={t.gameRemove}
              onClick={() => {
                setFailed(false);
                void removeGameServer(server.address).then((done) => {
                  if (done === 'failed' || done === 'off') setFailed(true);
                });
              }}
            >
              <Icon name="bookmark" size={16} />
            </Button>
          </div>
        )}
      </div>
      <p className={styles.copied} role="status">
        {copied ? s.copied : ''}
      </p>
      <GameFacts status={status} />
      {failed && (
        <p className={styles.error} role="alert">
          {t.gameFailed}
        </p>
      )}
      <div className={styles.playArea}>
        {choices.length === 0 ? (
          <p className={styles.note}>{t.gameNoInstallation}</p>
        ) : (
          <>
            <span id={label} className={a11y.visuallyHidden}>
              {t.gameInstallation}
            </span>
            <select
              className={forms.select}
              aria-labelledby={label}
              value={chosen ?? ''}
              disabled={view.working}
              onChange={(event) => {
                setPicked(event.target.value);
              }}
            >
              {choices.map((one) => {
                const text = `${one.displayName} · ${gameVersionName(one.versionId)}`;
                return (
                  <option key={one.id} value={one.id}>
                    {one.id === remembered ? t.gameRecent({ name: text }) : text}
                  </option>
                );
              })}
            </select>
            <Button
              ref={playRef}
              variant="primary"
              className={styles.play}
              aria-label={
                instance === undefined ? view.label : `${view.label}, ${instance.displayName}`
              }
              disabled={view.blocked || chosen === null}
              onClick={() => {
                if (chosen === null) return;
                rememberPlayed(
                  server.address,
                  chosen,
                  snapshot.instances.map((one) => one.id),
                );
                void play.playIn(
                  { key, address: server.address, licensed: null, ad: null },
                  chosen,
                );
              }}
            >
              <Icon name="play" size={16} />
              {view.label}
            </Button>
          </>
        )}
        {play.running && !view.inGame && play.idle && (
          <p className={styles.note} role="status">
            {strings.feed.gameRunning}
          </p>
        )}
        {view.error !== null && (
          <p className={styles.error} role="alert">
            {view.error}
          </p>
        )}
      </div>
    </aside>
  );
}

function entryMatches(entry: FavoriteEntry, read: Read | null, query: string): boolean {
  if (entry.kind === 'favorite') return matches(entry.favorite, read ?? LOADING, query);
  if (query === '') return true;
  return (
    gameServerName(entry.server).toLocaleLowerCase().includes(query) ||
    entry.server.address.toLowerCase().includes(query)
  );
}

/**
 * "Favourites" of the Servers tab: the game's own
 * server list as it is, the servers the player bookmarked among them; then the
 * bookmarks the game lacks, ads and catalog alike, offline or gone too. With the list
 * and the card of the tab. `query` is the tab's search; `under` sits below the list,
 * as under the ads; with no bookmark yet `catalog` leads the empty tab.
 */
export function FavoritesView({
  snapshot,
  query,
  onReset,
  onOpen,
  onOpenGameSettings,
  under,
  catalog,
}: {
  snapshot: AppSnapshot;
  query: string;
  onReset: () => void;
  onOpen: (listing: { id: string; address: string }) => void;
  /** Settings → Game, where the shared server list is turned on. */
  onOpenGameSettings: () => void;
  under: ReactNode;
  /** The primary button that opens the server catalog, for the empty tab. */
  catalog: ReactNode;
}) {
  const list = useFavorites();
  const game = useGameServers(snapshot);
  const { readOf, retry } = useFavoriteReads(list);
  const play = useServerPlay(snapshot);
  const [chosenKey, setChosenKey] = useState<string | null>(null);
  const rows = useRef(new Map<string, HTMLLIElement>());
  const plays = useRef(new Map<string, HTMLButtonElement>());

  const entries = favoriteEntries(list, game);
  const statuses = useGameStatuses(
    entries.flatMap((entry) => (entry.kind === 'game' ? [entry.server.address] : [])),
  );
  const wanted = query.trim().slice(0, QUERY_MAX_LENGTH).toLocaleLowerCase();
  const shown = entries.filter((entry) =>
    entryMatches(entry, entry.kind === 'favorite' ? readOf(entry.favorite) : null, wanted),
  );
  const chosen = shown.find((entry) => entry.key === chosenKey) ?? shown[0];
  const [adding, setAdding] = useState(false);

  // The order is the game's (stage 4): a line of its list moves among them,
  // not while a search shows only some.
  const gameAddress = new Map(game.servers.map((one) => [gameKey(one.address), one.address]));
  const placeOf = new Map<string, { address: string; place: number }>();
  if (game.on && wanted === '') {
    for (const entry of entries) {
      const key = gameKey(entry.kind === 'game' ? entry.server.address : entry.favorite.address);
      const address = gameAddress.get(key);
      if (address !== undefined) placeOf.set(entry.key, { address, place: placeOf.size });
    }
  }
  const movable = placeOf.size > 1;
  const [drag, setDrag] = useState<{ key: string; over: number } | null>(null);
  const move = (key: string, to: number) => {
    const at = placeOf.get(key);
    if (at === undefined || to < 0 || to >= placeOf.size || to === at.place) return;
    void moveGameServer(at.address, to);
  };
  const dropAt = (clientY: number): number | null => {
    let over: number | null = null;
    for (const [key, at] of placeOf) {
      const box = rows.current.get(key)?.getBoundingClientRect();
      if (box === undefined) continue;
      if (over === null || clientY >= box.top + box.height / 2) over = at.place;
      if (clientY < box.bottom) break;
    }
    return over;
  };
  const gripFor = (key: string): ReactNode =>
    movable && placeOf.has(key) ? (
      <Grip
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          const at = placeOf.get(key);
          if (at === undefined) return;
          event.preventDefault();
          event.stopPropagation();
          const target = event.currentTarget;
          target.setPointerCapture(event.pointerId);
          setChosenKey(key);
          setDrag({ key, over: at.place });
          const onMove = (moved: globalThis.PointerEvent) => {
            const over = dropAt(moved.clientY);
            if (over !== null) setDrag({ key, over });
          };
          const onEnd = (ended: globalThis.PointerEvent) => {
            target.removeEventListener('pointermove', onMove);
            target.removeEventListener('pointerup', onEnd);
            target.removeEventListener('pointercancel', onEnd);
            setDrag(null);
            if (ended.type !== 'pointerup') return;
            const over = dropAt(ended.clientY);
            if (over !== null) move(key, over);
          };
          target.addEventListener('pointermove', onMove);
          target.addEventListener('pointerup', onEnd);
          target.addEventListener('pointercancel', onEnd);
        }}
      />
    ) : null;
  const dragOf = (key: string): RowDrag | undefined => {
    if (drag === null) return undefined;
    if (key === drag.key) return 'moving';
    const from = placeOf.get(drag.key)?.place;
    const here = placeOf.get(key)?.place;
    if (from === undefined || here !== drag.over) return undefined;
    return here < from ? 'before' : 'after';
  };

  const go = (index: number) => {
    const entry = shown[Math.max(0, Math.min(shown.length - 1, index))];
    if (entry === undefined) return;
    setChosenKey(entry.key);
    rows.current.get(entry.key)?.focus();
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
    if (event.altKey && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
      event.preventDefault();
      const at = chosen === undefined ? undefined : placeOf.get(chosen.key);
      if (chosen !== undefined && at !== undefined && movable)
        move(chosen.key, at.place + (event.key === 'ArrowUp' ? -1 : 1));
      return;
    }
    if (next !== undefined) {
      event.preventDefault();
      go(next);
    } else if (event.key === 'Enter' && chosen !== undefined) {
      event.preventDefault();
      plays.current.get(chosen.key)?.focus();
    }
  };

  const off =
    game.state === 'ready' && !game.on ? (
      <p className={styles.count}>
        {t.gameListOff}{' '}
        <Button variant="ghost" size="small" onClick={onOpenGameSettings}>
          {t.gameListOn}
        </Button>
      </p>
    ) : null;

  const addButton =
    game.state === 'ready' && game.on ? (
      <Button
        variant="secondary"
        aria-expanded={adding}
        onClick={() => {
          setAdding(true);
        }}
      >
        <Icon name="plus" size={16} />
        {t.gameAdd}
      </Button>
    ) : null;
  const addForm = (
    <GameAddForm
      onAdd={addGameServer}
      note={t.gameAddNote}
      onDone={(address) => {
        setAdding(false);
        const key = gameKey(address);
        const entry = favoriteEntries(list, { ...game, servers: [] }).find(
          (one) => one.kind === 'favorite' && gameKey(one.favorite.address) === key,
        );
        setChosenKey(entry?.key ?? `game:${key}`);
      }}
      onCancel={() => {
        setAdding(false);
      }}
    />
  );

  if (entries.length === 0) {
    return (
      <PictureCard
        picture={<ServersPicture />}
        title={t.favoritesEmptyTitle}
        text={t.favoritesEmptyText}
        actions={
          <>
            {catalog}
            {addButton}
          </>
        }
      >
        {off}
        {adding && addForm}
      </PictureCard>
    );
  }

  return (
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
            <span />
          </div>
          {shown.length === 0 ? (
            <div className={styles.nothing}>
              <p>{t.nothing}</p>
              <Button size="small" variant="secondary" onClick={onReset}>
                {t.reset}
              </Button>
            </div>
          ) : (
            <ul
              role="listbox"
              aria-label={t.favoritesList}
              className={styles.list}
              data-pad-move={movable || undefined}
              onKeyDown={onKey}
            >
              {shown.map((entry, index) => {
                const rowRef = (element: HTMLLIElement | null) => {
                  if (element === null) rows.current.delete(entry.key);
                  else rows.current.set(entry.key, element);
                };
                const onChoose = () => {
                  setChosenKey(entry.key);
                };
                const isChosen = entry.key === chosen?.key;
                return entry.kind === 'favorite' ? (
                  <FavoriteRow
                    key={entry.key}
                    favorite={entry.favorite}
                    read={readOf(entry.favorite)}
                    number={index + 1}
                    chosen={isChosen}
                    onChoose={onChoose}
                    rowRef={rowRef}
                    grip={gripFor(entry.key)}
                    drag={dragOf(entry.key)}
                  />
                ) : (
                  <GameRow
                    key={entry.key}
                    server={entry.server}
                    status={statuses.get(gameKey(entry.server.address))}
                    number={index + 1}
                    chosen={isChosen}
                    onChoose={onChoose}
                    rowRef={rowRef}
                    grip={gripFor(entry.key)}
                    drag={dragOf(entry.key)}
                  />
                );
              })}
            </ul>
          )}
        </div>
        <div className={styles.under}>
          <div className={styles.underButtons}>
            {addButton}
            {under}
          </div>
          <p className={styles.count}>
            {wanted !== '' ? t.shown({ shown: shown.length, total: entries.length }) : null}
          </p>
        </div>
        {movable && <p className={styles.count}>{t.gameMoveHint}</p>}
        {off}
      </div>
      {adding ? (
        <div className={styles.cards}>{addForm}</div>
      ) : (
        shown.length > 0 && (
          <div className={styles.cards}>
            {shown.map((entry) => {
              const playRef = (element: HTMLButtonElement | null) => {
                if (element === null) plays.current.delete(entry.key);
                else plays.current.set(entry.key, element);
              };
              const isShown = entry.key === chosen?.key;
              return entry.kind === 'favorite' ? (
                <FavoriteCard
                  key={entry.key}
                  favorite={entry.favorite}
                  read={readOf(entry.favorite)}
                  snapshot={snapshot}
                  play={play}
                  shown={isShown}
                  gameFull={game.on && entry.favorite.inGame === false}
                  onRetry={() => {
                    retry(entry.favorite);
                  }}
                  onOpen={onOpen}
                  playRef={playRef}
                />
              ) : (
                <GameCard
                  key={entry.key}
                  server={entry.server}
                  status={statuses.get(gameKey(entry.server.address))}
                  snapshot={snapshot}
                  play={play}
                  shown={isShown}
                  playRef={playRef}
                />
              );
            })}
          </div>
        )
      )}
    </div>
  );
}
