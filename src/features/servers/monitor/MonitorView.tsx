import { ErrorLine } from '../../../components/ErrorLine';
import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import { Loading, LoadingGrid } from '../../../components/Loading';
import { LoadFailed } from '../../../components/LoadFailed';
import { Screen } from '../../../components/Screen';
import { Segmented } from '../../../components/Segmented';
import { StateDot } from '../../../components/StateDot';
import { Switch } from '../../../components/Switch';
import { Tag } from '../../../components/Tag';
import a11y from '../../../components/a11y.module.css';
import forms from '../../../components/forms.module.css';
import type {
  AdSpot,
  AppSnapshot,
  MonitorCategoryKey,
  MonitorDetails,
  MonitorProblem,
  MonitorQuery,
  MonitorServer,
  ServerAd,
  ServerBuild,
  ServerTag,
} from '../../../lib/contracts';
import { ipc, monitorProblem } from '../../../lib/ipc';
import { languageName, orderedLanguages } from '../../../lib/languageName';
import { numberLocale, strings } from '../../../lib/strings';
import { countAd, useAdPlay, useAdShown, useInSight } from '../../feed/useAdPlay';
import { openReview } from '../../reviews/openReview';
import {
  buildInstanceOf,
  useServerPlay,
  vanillaOf,
  type PlayTarget,
  type ServerPlay,
} from '../../feed/useServerPlay';
import { ServerIcon } from '../ServerIcon';
import { FavoriteButton } from '../FavoriteButton';
import { ShareButton, type ShareTarget } from '../ShareServer';
import { useCopy } from '../useCopy';
import { MoreMenu } from '../../../app/MoreMenu';
import { onPhone } from '../../instances/onPhone';
import {
  CATEGORIES,
  FIRST_QUERY,
  LANGS,
  PER_PAGE,
  SEARCH_MAX_LENGTH,
  narrowed,
  pageNumbers,
  rangeOf,
  rememberVersion,
  rememberedVersion,
} from './monitor';
import { AddServer } from './AddServer';
import { BuildDialog, BuildRows, ChangedDialog, Countdown } from './Builds';
import { advisedBuild, useBuildFacts } from './buildFacts';
import builds from './Builds.module.css';
import { MyServers } from './MyServers';
import { trust, useTrusted } from '../trusted';
import type { PlayLink } from '../../../lib/siteLinks';
import { Sparkline } from './Sparkline';
import { useMonitorDetails, useMonitorMenu, useMonitorPage, useReleases } from './useMonitor';
import { PictureCard } from '../../../components/PictureCard';
import { ServersPicture } from '../ServersPicture';
import { ConfirmEmail } from '../../accounts/ConfirmEmail';
import styles from './Monitor.module.css';

const m = strings.monitor;
const t = strings.servers;
const s = strings.feed.serverAd;

/** The search asks the catalog once typing stops this long. */
const SEARCH_AFTER_MS = 350;

const count = (value: number) => new Intl.NumberFormat(numberLocale()).format(value);

function range(server: MonitorServer): string {
  const found = rangeOf(server);
  return typeof found === 'string' ? found : t.range(found);
}

function types(tags: readonly ServerTag[]): string {
  return tags.map((tag) => s.tags[tag]).join(t.typesJoin);
}

function since(added: number): string {
  return new Intl.DateTimeFormat(numberLocale(), {
    day: 'numeric',
    month: 'long',
    year: 'numeric',
  }).format(added * 1000);
}

function Online({
  up,
  online,
  max,
}: {
  up: boolean | null;
  online: number | null;
  max: number | null;
}) {
  if (up === false) return <StateDot tone="neutral" label={m.down} />;
  if (online === null) return <span className={styles.muted}>—</span>;
  return (
    <span
      title={max === null ? s.onlineOnly({ online }) : s.online({ online, max })}
      className={styles.online}
    >
      <StateDot tone="success" label={count(online)} />
    </span>
  );
}

interface RowProps {
  number: number | null;
  name: string;
  address: string;
  icon: string | null;
  ad: boolean;
  verified: boolean;
  /** It plays with builds of its own mods. */
  builds?: boolean;
  tags: readonly ServerTag[];
  versions: string;
  up: boolean | null;
  online: number | null;
  max: number | null;
  votes: number | null;
  uptime: number | null;
  licensed: boolean | null;
  open: boolean;
  onToggle: () => void;
  /** Opens the line without counting it as the player's own opening; `onToggle` if absent. */
  onReveal?: () => void;
  play: {
    label: string;
    hint: string;
    disabled: boolean;
    working: boolean;
    /** What went wrong with Play, said in the open line. */
    error: string | null;
    onPlay: () => void;
  };
  children: ReactNode;
  itemRef?: (element: HTMLLIElement | null) => void;
}

/** One line of the table; it opens in place to show the server in full. */
function Row({
  number,
  name,
  address,
  icon,
  ad,
  verified,
  builds = false,
  tags,
  versions,
  up,
  online,
  max,
  votes,
  uptime,
  licensed,
  open,
  onToggle,
  onReveal = onToggle,
  play,
  children,
  itemRef,
}: RowProps) {
  const panel = useId();
  // Play's answer (a server for licensed players only, an install that failed) is said in
  // the open line: the line's own Play button opens it, or the press would show nothing.
  const said = useRef<string | null>(null);
  useEffect(() => {
    if (play.error === said.current) return;
    said.current = play.error;
    if (play.error !== null && !open) onReveal();
  }, [play.error, open, onReveal]);
  return (
    <li ref={itemRef} className={styles.item} data-open={open || undefined}>
      <div
        className={styles.row}
        onClick={(event) => {
          if ((event.target as HTMLElement).closest('button') === null) onToggle();
        }}
      >
        <span className={[styles.number, styles.colNumber].join(' ')}>{number ?? ''}</span>
        <ServerIcon name={name} icon={icon} size="small" />
        <span className={styles.nameCell}>
          <button
            type="button"
            className={styles.toggle}
            aria-expanded={open}
            aria-controls={panel}
            aria-label={m.more({ name })}
            onClick={onToggle}
          >
            <span className={styles.nameLine}>
              <bdi className={styles.name}>{name}</bdi>
              {verified && (
                <span className={styles.verified} title={m.verified}>
                  <Icon name="check" size={14} />
                  <span className={a11y.visuallyHidden}>{m.verified}</span>
                </span>
              )}
              {builds && (
                <span className={styles.verified} title={m.build.tag}>
                  <Icon name="boxes" size={14} />
                  <span className={a11y.visuallyHidden}>{m.build.tag}</span>
                </span>
              )}
              {ad && <Tag tone="outline">{m.ad}</Tag>}
            </span>
            <span className={styles.address} dir="ltr">
              {address}
            </span>
          </button>
        </span>
        <span className={[styles.cell, styles.colType].join(' ')}>{types(tags)}</span>
        <span className={[styles.cell, styles.colVersions].join(' ')} dir="ltr">
          {versions}
        </span>
        <Online up={up} online={online} max={max} />
        <span className={[styles.cell, styles.colVotes].join(' ')}>
          {votes === null ? (
            <span className={styles.muted}>—</span>
          ) : (
            <span className={styles.votes} title={m.votesCount({ count: votes })}>
              <Icon name="heart" size={14} />
              {count(votes)}
            </span>
          )}
        </span>
        <span className={[styles.cell, styles.colUptime].join(' ')}>
          {uptime === null ? (
            <span className={styles.muted}>—</span>
          ) : (
            m.uptimeValue({ uptime: uptime })
          )}
        </span>
        <span className={styles.shield}>
          {licensed === true && (
            <span title={m.licensed}>
              <Icon name="shield" size={16} />
              <span className={a11y.visuallyHidden}>{m.licensed}</span>
            </span>
          )}
        </span>
        <Button
          variant="secondary"
          size="small"
          className={styles.rowPlay}
          aria-label={`${m.playIn({ name })}, ${play.hint}`}
          title={play.working ? play.label : play.hint}
          disabled={play.disabled}
          onClick={play.onPlay}
        >
          {play.working ? <LoadingGrid /> : <Icon name="play" size={16} />}
        </Button>
      </div>
      <div id={panel} className={styles.panel} hidden={!open}>
        {open && children}
      </div>
    </li>
  );
}

/** The version select and Play of an opened server, with the copy and share buttons. */
function PlayBlock({
  share,
  name,
  address,
  versions,
  version,
  serverVersion,
  snapshot,
  view,
  onPick,
  onPlay,
  children,
  after,
}: {
  name: string;
  address: string;
  versions: readonly string[];
  version: string;
  serverVersion: string;
  snapshot: AppSnapshot;
  view: { label: string; hint: string; disabled: boolean; error: string | null; note: boolean };
  onPick: (version: string) => void;
  onPlay: () => void;
  share: ShareTarget;
  /** What goes over Play: the server's builds, when it has them. */
  children?: ReactNode;
  /** What goes under it: the desktop shortcut of a build. */
  after?: ReactNode;
}) {
  const label = useId();
  const { copied, copy } = useCopy(address);
  return (
    <div className={styles.actions}>
      {children}
      <Button
        variant="primary"
        className={styles.play}
        aria-label={`${m.playIn({ name })}, ${view.hint}`}
        title={view.hint}
        disabled={view.disabled}
        onClick={onPlay}
      >
        <Icon name="play" size={16} />
        {view.label}
      </Button>
      {after}
      <div className={styles.actionLine}>
        {versions.length > 1 && (
          <>
            <span id={label} className={a11y.visuallyHidden}>
              {t.playVersion}
            </span>
            <select
              className={[forms.select, styles.versionSelect].join(' ')}
              aria-labelledby={label}
              value={version}
              disabled={view.disabled}
              onChange={(event) => {
                onPick(event.target.value);
              }}
            >
              {versions.map((choice) => {
                // The server's own version is starred here.
                const mark =
                  choice === serverVersion
                    ? null
                    : vanillaOf(snapshot, choice)?.health === 'ready'
                      ? s.installedMark
                      : '';
                return (
                  <option key={choice} value={choice}>
                    {mark === null ? `${choice} ★` : mark === '' ? choice : `${choice} · ${mark}`}
                  </option>
                );
              })}
            </select>
          </>
        )}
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
          <ShareButton className={styles.iconButton} target={share} />
          <FavoriteButton
            className={styles.iconButton}
            server={share.server}
            name={share.name}
            address={share.address}
          />
        </div>
      </div>
      <p className={styles.status} role="status">
        {copied ? s.copied : view.note ? strings.feed.gameRunning : ''}
      </p>
      {view.error !== null && <ErrorLine className={styles.error}>{view.error}</ErrorLine>}
    </div>
  );
}

/** A server of the catalog: its line, and in full once opened. */
function CatalogRow({
  server,
  number,
  open,
  onToggle,
  snapshot,
  player,
  request,
}: {
  server: MonitorServer;
  number: number;
  open: boolean;
  onToggle: () => void;
  snapshot: AppSnapshot;
  player: ServerPlay;
  /** A link to play on this server: it asks, or counts down for a trusted one. */
  request?: PlayLink | undefined;
}) {
  const { details, failed } = useMonitorDetails(open ? server.id : null);
  const versions = details?.versions ?? [server.newest];
  const [picked, setPicked] = useState<string | null>(null);
  const version =
    picked !== null && versions.includes(picked)
      ? picked
      : (rememberedVersion(server.id, versions) ?? versions[0] ?? server.newest);
  // A vote counts on this screen at once: the votes the line had when it
  // was sent, plus one, until the catalog's own number catches up; a refusal takes it back.
  const [votedFrom, setVotedFrom] = useState<number | null>(null);
  const votes = votedFrom === null ? server.votes : Math.max(server.votes, votedFrom + 1);
  const key = `monitor:${server.id}`;
  // A server with builds of mods is played with one of them: the one played
  // last, else the one advised.
  const serverBuilds = details?.builds ?? [];
  const facts = useBuildFacts(server.id, serverBuilds);
  const advised = advisedBuild(serverBuilds, snapshot.memory.policy?.lowMemory === true);
  const [pickedBuild, setPickedBuild] = useState<number | null>(null);
  const playedBuild = serverBuilds.find(
    (build) => buildInstanceOf(snapshot, { server: server.id, n: build.n }) !== undefined,
  );
  const build = serverBuilds.find((one) => one.n === pickedBuild) ?? playedBuild ?? advised ?? null;
  const targetOf = (one: { n: number; name: string }, from?: string): PlayTarget => ({
    key,
    address: server.address,
    licensed: server.licensed,
    ad: null,
    build: { server: server.id, n: one.n, name: one.name, ...(from === undefined ? {} : { from }) },
  });
  // A link to play waits here until it is answered: the build it names, else the main one.
  const [linked, setLinked] = useState<PlayLink | null>(request ?? null);
  const linkedBuild =
    linked === null
      ? null
      : (serverBuilds.find((one) => one.n === linked.build) ??
        serverBuilds.find((one) => one.main) ??
        serverBuilds[0] ??
        null);
  // A trusted server joins with the build it was trusted for, after the countdown.
  const trustedList = useTrusted();
  const trustedEntry = trustedList.ask
    ? undefined
    : trustedList.list.find((one) => one.server === server.id);
  const trustedNow =
    linked === null || trustedEntry === undefined
      ? null
      : linked.build !== null && linked.build !== trustedEntry.build
        ? null
        : (serverBuilds.find((one) => one.n === trustedEntry.build) ?? null);
  const counting = trustedNow !== null && !player.running && !player.working;
  const remember = (one: ServerBuild) => {
    const given = trust({
      server: server.id,
      build: one.n,
      name: server.name,
      buildName: one.name,
      address: server.address,
    });
    if (given) void ipc.monitorBuildStep(server.id, 'trusted').catch(() => undefined);
  };
  // "Desktop shortcut": what came of it, said under the button.
  const [shortcut, setShortcut] = useState<{ ok: boolean; text: string } | null>(null);
  const makeShortcut = (one: ServerBuild) => {
    setShortcut(null);
    ipc
      .monitorBuildShortcut(server.id, one.n)
      .then((file) => {
        setShortcut({ ok: true, text: strings.monitor.build.shortcutMade({ name: file }) });
      })
      .catch(() => {
        setShortcut({ ok: false, text: strings.monitor.build.shortcutFailed });
      });
  };
  const view = player.view(key, build?.name ?? version);
  const withBuilds = server.verified && server.buildCount > 0;
  const asked = player.consent?.to.key === key ? player.consent : null;
  // A view of the row counts for its owners' "Statistics".
  const row = useRef<HTMLLIElement | null>(null);
  useInSight(row, server.id, () => {
    void ipc.monitorServerShown(server.id).catch(() => undefined);
  });
  const play = () => {
    if (build !== null) {
      void player.play(targetOf(build), build.name);
      return;
    }
    // Its builds show once it is open: the player picks there.
    if (withBuilds && details === null) {
      if (!open) onToggle();
      return;
    }
    void player.play(
      { key, address: server.address, licensed: server.licensed, ad: null },
      version,
    );
  };
  return (
    <Row
      itemRef={(element) => {
        row.current = element;
      }}
      number={number}
      name={server.name}
      address={server.address}
      icon={server.icon}
      ad={false}
      verified={server.verified}
      builds={withBuilds}
      tags={server.tags}
      versions={range(server)}
      up={server.up}
      online={server.online}
      max={server.max}
      votes={votes}
      uptime={server.uptime}
      licensed={server.licensed}
      open={open}
      onToggle={onToggle}
      play={{
        label: view.label,
        hint: view.hint,
        disabled: view.blocked,
        working: view.working,
        error: view.error,
        onPlay: play,
      }}
    >
      <div
        className={styles.full}
        data-banner={details?.server.banner != null || undefined}
        data-builds={build !== null || undefined}
      >
        {details?.server.banner != null && (
          <img className={styles.banner} src={details.server.banner} alt="" />
        )}
        <div className={styles.about}>
          {details === null ? (
            failed ? (
              <p className={styles.error}>{m.detailsFailed}</p>
            ) : (
              <p className={styles.muted}>{m.detailsLoading}</p>
            )
          ) : (
            <>
              <About details={details} votes={votes} />
              <Vote
                id={server.id}
                votes={votes}
                onVote={(sent) => {
                  setVotedFrom(sent ? server.votes : null);
                }}
              >
                <Button
                  variant="ghost"
                  size="small"
                  className={styles.voteReport}
                  onClick={() => {
                    report(server.id, server.name, server.address);
                  }}
                >
                  <Icon name="warn" size={16} />
                  {t.report}
                </Button>
              </Vote>
            </>
          )}
        </div>
        <PlayBlock
          share={{
            server: { kind: 'listing', id: server.id },
            name: server.name,
            address: server.address,
            icon: server.icon,
          }}
          name={server.name}
          address={server.address}
          versions={build === null ? versions : []}
          version={version}
          serverVersion={server.newest}
          snapshot={snapshot}
          view={{
            label: view.label,
            hint: view.hint,
            disabled: view.blocked,
            error: view.error,
            note: player.running && !view.inGame && !view.working,
          }}
          onPick={(choice) => {
            setPicked(choice);
            rememberVersion(server.id, choice, versions[0] ?? server.newest);
          }}
          onPlay={play}
          after={
            build !== null && (
              <>
                <Button
                  variant="ghost"
                  size="small"
                  className={builds.shortcut}
                  onClick={() => {
                    makeShortcut(build);
                  }}
                >
                  <Icon name="link" size={16} />
                  {strings.monitor.build.shortcut}
                </Button>
                {shortcut !== null && (
                  <p
                    className={shortcut.ok ? styles.status : styles.error}
                    role={shortcut.ok ? 'status' : 'alert'}
                  >
                    {shortcut.text}
                  </p>
                )}
              </>
            )
          }
        >
          {build !== null && (
            <>
              <span className={builds.title}>{strings.monitor.build.title}</span>
              <BuildRows
                builds={serverBuilds}
                facts={facts}
                value={build.n}
                advised={advised?.n ?? null}
                disabled={view.blocked}
                onChange={setPickedBuild}
              />
            </>
          )}
        </PlayBlock>
        {asked !== null && details !== null && build !== null && asked.consent.first && (
          <BuildDialog
            details={details}
            facts={facts}
            chosen={asked.to.build?.n ?? build.n}
            advised={advised?.n ?? null}
            online={
              server.online === null
                ? null
                : server.max === null
                  ? s.onlineOnly({ online: server.online })
                  : s.online({ online: server.online, max: server.max })
            }
            onPlay={(one, version, trusted) => {
              setPickedBuild(one.n);
              if (trusted) remember(one);
              player.answer(targetOf(one), version);
            }}
            onClose={() => {
              player.answer(null);
            }}
          />
        )}
        {linked !== null && details !== null && linkedBuild !== null && !counting && (
          <BuildDialog
            details={details}
            facts={facts}
            chosen={linkedBuild.n}
            advised={advised?.n ?? null}
            online={
              server.online === null
                ? null
                : server.max === null
                  ? s.onlineOnly({ online: server.online })
                  : s.online({ online: server.online, max: server.max })
            }
            onPlay={(one, version, trusted) => {
              setLinked(null);
              setPickedBuild(one.n);
              if (trusted) remember(one);
              void player.play(targetOf(one, linked.from), one.name, version);
            }}
            onClose={() => {
              setLinked(null);
            }}
          />
        )}
        {linked !== null && trustedNow !== null && counting && (
          <Countdown
            serverName={server.name}
            buildName={trustedNow.name}
            icon={server.icon}
            onGo={() => {
              setLinked(null);
              setPickedBuild(trustedNow.n);
              void player.play(targetOf(trustedNow, linked.from), trustedNow.name);
            }}
            onCancel={() => {
              setLinked(null);
              void ipc.monitorBuildStep(server.id, 'cancelled').catch(() => undefined);
            }}
          />
        )}
        {asked !== null && !asked.consent.first && (
          <ChangedDialog
            consent={asked.consent}
            onUpdate={() => {
              player.answer(asked.to, asked.consent.version);
            }}
            onClose={() => {
              player.answer(null);
            }}
          />
        )}
      </div>
    </Row>
  );
}

/** A complaint about a catalog server, filled in so it needs no typing to send. */
function report(id: string, name: string, address: string) {
  const listing = Number(id);
  openReview({
    kind: 'bug',
    category: 'feed',
    subcategory: 'servers_catalog',
    listing: Number.isSafeInteger(listing) && listing > 0 ? listing : null,
    subject: m.reportSubject({ name }),
    message: m.reportMessage({ name, address }),
    logs: false,
    complaint: name,
  });
}

/**
 * A vote for an opened server: one a day, never for one's own. `onVote(true)` adds it to
 * the numbers shown as it is sent, `onVote(false)` takes it back when it is refused.
 * `children` go at the line's far end: the complaint, on the vote's line.
 */
function Vote({
  id,
  votes,
  onVote,
  children,
}: {
  id: string;
  /** The votes shown, this one counted. */
  votes: number;
  onVote: (sent: boolean) => void;
  children?: ReactNode;
}) {
  const [state, setState] = useState<
    { kind: 'idle' } | { kind: 'voted' } | { kind: 'refused'; problem: MonitorProblem }
  >({ kind: 'idle' });
  const vote = () => {
    if (state.kind === 'voted') return;
    setState({ kind: 'voted' });
    onVote(true);
    ipc.monitorVote(id).catch((error: unknown) => {
      onVote(false);
      setState({ kind: 'refused', problem: monitorProblem(error) });
    });
  };
  const unconfirmed = state.kind === 'refused' && state.problem === 'email_not_confirmed';
  return (
    <>
      <div className={styles.vote}>
        <Button
          variant="secondary"
          size="small"
          aria-disabled={state.kind === 'voted' || undefined}
          onClick={vote}
        >
          <Icon name={state.kind === 'voted' ? 'check' : 'heart'} size={16} />
          {m.vote}
        </Button>
        <span className={styles.voteLine} role="status">
          {state.kind === 'voted'
            ? m.voted({ votes })
            : state.kind === 'refused' && !unconfirmed
              ? m.problems[state.problem]
              : ''}
        </span>
        {children}
      </div>
      {unconfirmed && (
        <ConfirmEmail
          text={m.problems.email_not_confirmed}
          onConfirmed={() => {
            setState({ kind: 'idle' });
            vote();
          }}
        />
      )}
    </>
  );
}

/** What an opened server says about itself, its facts and a day of players. */
function About({ details, votes }: { details: MonitorDetails; votes: number }) {
  const { server } = details;
  const facts = [
    range(server),
    server.uptime === null ? null : m.uptimeWeek({ uptime: server.uptime }),
    m.votesMonth({ count: Math.max(server.votes, votes) }),
    m.since({ date: since(server.added) }),
  ].filter((fact): fact is string => fact !== null);
  return (
    <>
      {details.text !== '' && (
        <p className={styles.text} dir="auto">
          {details.text}
        </p>
      )}
      <ul className={styles.tags} aria-label={s.tagsLabel}>
        {server.tags.map((tag) => (
          <li key={tag}>
            <Tag tone="neutral">{s.tags[tag]}</Tag>
          </li>
        ))}
        {server.modded && (
          <li>
            <Tag tone="neutral">{m.modded}</Tag>
          </li>
        )}
        {server.langs.map((lang) => (
          <li key={lang}>
            <Tag tone="outline">{languageName(lang)}</Tag>
          </li>
        ))}
      </ul>
      <p className={styles.facts}>{facts.join(' · ')}</p>
      {details.place > 0 && (
        <p className={styles.facts}>
          {m.place({ place: details.place, category: m.category[details.category] })}
        </p>
      )}
      {details.hours.length > 1 && <Sparkline hours={details.hours} />}
    </>
  );
}

/** A paid server over the first page: its view counts, like everywhere. */
function AdRow({
  ad,
  position,
  open,
  onToggle,
  snapshot,
}: {
  ad: ServerAd;
  /** Its place among the paid rows, 1 first, for the statistics. */
  position: number;
  open: boolean;
  onToggle: () => void;
  snapshot: AppSnapshot;
}) {
  const spot = useMemo<AdSpot>(() => ({ surface: 'catalog', position }), [position]);
  const play = useAdPlay(ad, snapshot, spot);
  const row = useRef<HTMLLIElement | null>(null);
  useAdShown(row, ad, spot);
  const oldest = ad.versions[ad.versions.length - 1] ?? ad.version;
  const newest = ad.versions[0] ?? ad.version;
  return (
    <Row
      itemRef={(element) => {
        row.current = element;
      }}
      number={null}
      name={ad.name}
      address={ad.address}
      icon={ad.icon}
      ad
      verified={false}
      tags={ad.tags}
      versions={oldest === newest ? newest : t.range({ from: oldest, to: newest })}
      up={ad.up}
      online={ad.online}
      max={ad.max}
      votes={null}
      uptime={null}
      licensed={ad.licensed}
      open={open}
      onToggle={() => {
        if (!open) countAd(ad, 'open', spot);
        onToggle();
      }}
      onReveal={onToggle}
      play={{
        label: play.label,
        hint: play.hint,
        disabled: play.working || play.running,
        working: play.working,
        error: play.error,
        onPlay: () => void play.play(),
      }}
    >
      <div className={styles.full} data-banner={ad.banner !== null || undefined}>
        {ad.banner !== null && <img className={styles.banner} src={ad.banner} alt="" />}
        <div className={styles.about}>
          <p className={styles.text} dir="auto">
            {ad.text}
          </p>
          {ad.tags.length > 0 && (
            <ul className={styles.tags} aria-label={s.tagsLabel}>
              {ad.tags.map((tag) => (
                <li key={tag}>
                  <Tag tone="neutral">{s.tags[tag]}</Tag>
                </li>
              ))}
            </ul>
          )}
          <div className={styles.vote}>
            <p className={styles.facts}>
              {s.label}
              {ad.erid !== null && (
                <>
                  {' · '}
                  <bdi>{s.erid({ erid: ad.erid })}</bdi>
                </>
              )}
            </p>
            <Button
              variant="ghost"
              size="small"
              className={styles.voteReport}
              onClick={play.report}
            >
              <Icon name="warn" size={16} />
              {t.report}
            </Button>
          </div>
        </div>
        <PlayBlock
          share={{
            server: { kind: 'ad', id: ad.id },
            name: ad.name,
            address: ad.address,
            icon: ad.icon,
          }}
          name={ad.name}
          address={ad.address}
          versions={ad.versions}
          version={play.version}
          serverVersion={ad.version}
          snapshot={snapshot}
          view={{
            label: play.label,
            hint: play.hint,
            disabled: play.working || play.running,
            error: play.error,
            note: play.running && !play.inGame && play.idle,
          }}
          onPick={play.pick}
          onPlay={() => void play.play()}
        />
      </div>
    </Row>
  );
}

type Licence = 'any' | 'yes' | 'no';
const licenceOf = (licensed: boolean | null): Licence =>
  licensed === null ? 'any' : licensed ? 'yes' : 'no';

/** The menu and the filters, beside the table or over it on a narrow screen. */
function Filters({
  query,
  set,
  counts,
}: {
  query: MonitorQuery;
  set: (change: Partial<MonitorQuery>) => void;
  counts: Map<MonitorCategoryKey, number> | null;
}) {
  const releases = useReleases();
  const versionId = useId();
  const langId = useId();
  return (
    <div className={styles.side}>
      <nav aria-label={m.categories} className={styles.menu}>
        <ul>
          {CATEGORIES.map(({ key, icon }) => (
            <li key={key}>
              <button
                type="button"
                className={styles.category}
                aria-current={key === query.category ? 'true' : undefined}
                onClick={() => {
                  set({ category: key });
                }}
              >
                <Icon name={icon} size={16} />
                <span className={styles.categoryName}>{m.category[key]}</span>
                <span className={styles.categoryCount}>
                  {counts?.has(key) === true ? count(counts.get(key) ?? 0) : ''}
                </span>
              </button>
            </li>
          ))}
        </ul>
      </nav>
      <div className={styles.filters}>
        <label className={[styles.field, styles.menuSelect].join(' ')}>
          <span>{m.categories}</span>
          <select
            className={forms.select}
            value={query.category}
            onChange={(event) => {
              const found = CATEGORIES.find(({ key }) => key === event.target.value);
              if (found !== undefined) set({ category: found.key });
            }}
          >
            {CATEGORIES.map(({ key }) => (
              <option key={key} value={key}>
                {counts?.has(key) === true
                  ? `${m.category[key]} · ${count(counts.get(key) ?? 0)}`
                  : m.category[key]}
              </option>
            ))}
          </select>
        </label>
        <div className={styles.field}>
          <label htmlFor={versionId}>{m.version}</label>
          <select
            id={versionId}
            className={forms.select}
            value={query.version}
            onChange={(event) => {
              set({ version: event.target.value });
            }}
          >
            <option value="">{m.anyVersion}</option>
            {query.version !== '' && !releases.includes(query.version) && (
              <option value={query.version}>{query.version}</option>
            )}
            {releases.map((release) => (
              <option key={release} value={release}>
                {release}
              </option>
            ))}
          </select>
        </div>
        <div className={styles.field}>
          <label htmlFor={langId}>{m.lang}</label>
          <select
            id={langId}
            className={forms.select}
            value={query.lang}
            onChange={(event) => {
              set({ lang: LANGS.find((lang) => lang === event.target.value) ?? '' });
            }}
          >
            <option value="">{m.anyLang}</option>
            {orderedLanguages().map((item) => (
              <option key={item.tag} value={item.tag} lang={item.tag} dir={item.dir}>
                {item.name}
              </option>
            ))}
          </select>
        </div>
        <div className={[styles.field, styles.licence].join(' ')}>
          <span aria-hidden="true">{m.license}</span>
          <Segmented<Licence>
            label={m.license}
            fill
            value={licenceOf(query.licensed)}
            options={[
              { value: 'any', label: m.licenseAny },
              { value: 'yes', label: m.licenseNeeded },
              { value: 'no', label: m.licenseNot },
            ]}
            onChange={(value) => {
              set({ licensed: value === 'any' ? null : value === 'yes' });
            }}
          />
        </div>
        <div className={styles.switches}>
          <Switch
            label={m.onlineOnly}
            checked={query.online}
            onChange={(online) => {
              set({ online });
            }}
          />
          <Switch
            label={m.verifiedOnly}
            checked={query.verified}
            onChange={(verified) => {
              set({ verified });
            }}
          />
        </div>
      </div>
    </div>
  );
}

/**
 * The server catalog: the menu of categories with counts
 * and the filters on the start side, a wide table of servers that open in place, the
 * fitting ads over the first page. Play joins a server the way an ad's Play does, but
 * only ads are counted.
 */
export function MonitorView({
  snapshot,
  start = 'catalog',
  show = null,
  onBack,
}: {
  snapshot: AppSnapshot;
  /** «Add a server for free» on the Servers tab opens adding at once. */
  start?: 'catalog' | 'add';
  /** A server to open at once, found by its address: one a friend shared. */
  show?: { id: string; address: string; play?: PlayLink | undefined } | null;
  onBack: () => void;
}) {
  const [query, setQuery] = useState<MonitorQuery>(() =>
    show === null ? FIRST_QUERY : { ...FIRST_QUERY, search: show.address, keep: show.id },
  );
  const [search, setSearch] = useState(show?.address ?? '');
  const [refreshes, setRefreshes] = useState(0);
  const [openId, setOpenId] = useState<string | null>(show?.id ?? null);
  // The asked server itself, by its number, for when its address finds no line.
  const [linkedServer, setLinkedServer] = useState<MonitorServer | null>(null);
  const showId = show?.id ?? null;
  useEffect(() => {
    if (showId === null) return;
    let live = true;
    ipc
      .monitorServer(showId)
      .then(({ server }) => {
        if (live) setLinkedServer(server);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [showId]);
  const { page, state } = useMonitorPage(query, refreshes);
  const menu = useMonitorMenu(refreshes);
  const player = useServerPlay(snapshot);
  const [sub, setSub] = useState<'catalog' | 'add' | 'mine'>(start);
  /** Adding was opened from the Servers tab: its Back goes there. */
  const [fromTab, setFromTab] = useState(start === 'add');
  // Adding opened from «My servers» goes back there, maybe with an open code's address.
  const [fromMine, setFromMine] = useState<{ address: string; at: number } | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const table = useRef<HTMLDivElement>(null);

  // The title takes the focus on opening and on coming back from a page of its own.
  useEffect(() => {
    if (sub === 'catalog') heading.current?.focus();
  }, [sub]);

  // The search goes once typing stops.
  useEffect(() => {
    const words = search.trim().replace(/\s+/g, ' ');
    if (words === query.search) return;
    const timer = window.setTimeout(() => {
      setQuery((now) => ({ ...now, search: words, page: 1 }));
    }, SEARCH_AFTER_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [search, query.search]);

  const set = (change: Partial<MonitorQuery>) => {
    setQuery((now) => ({ ...now, ...change, page: change.page ?? 1 }));
    setOpenId(null);
  };
  const goTo = (number: number) => {
    set({ page: number });
    const top = table.current;
    if (top !== null && typeof top.scrollIntoView === 'function') {
      top.scrollIntoView({ block: 'start' });
    }
  };

  const counts = menu === null ? null : new Map(menu.map((item) => [item.key, item.count]));
  // The server a link asked for heads the list while its address is searched, even
  // where the search leaves it out: one shown "only by link" is never in it.
  const linkedFirst =
    linkedServer !== null &&
    page !== null &&
    page.page === 1 &&
    query.search === show?.address &&
    !page.servers.some((server) => server.id === linkedServer.id);
  const servers = linkedFirst ? [linkedServer, ...page.servers] : (page?.servers ?? []);
  const ads = page?.page === 1 ? page.ads : [];
  const first = page === null ? 0 : (page.page - 1) * PER_PAGE;
  const nothing = page !== null && servers.length === 0 && ads.length === 0;
  // The whole catalog is empty, not just a search or a filter: no table and no filters,
  // the picture and the adding instead.
  const none = nothing && !narrowed(query) && query.category === 'all';
  const add = () => {
    setSub('add');
  };
  // A phone: the servers first; the filters fold behind one button by the
  // search, "My servers" into "⋯" and adding into an icon.
  const phone = onPhone();
  const [filtersOpen, setFiltersOpen] = useState(false);
  const filtersId = useId();
  const backButton = (
    <button
      type="button"
      className={styles.back}
      aria-label={m.back}
      title={m.back}
      onClick={onBack}
    >
      <Icon name="back" size={18} mirror />
      <span className={phone ? undefined : styles.backWord}>{m.back}</span>
    </button>
  );
  const filterCount =
    (query.category !== 'all' ? 1 : 0) +
    (query.version !== '' ? 1 : 0) +
    (query.lang !== '' ? 1 : 0) +
    (query.licensed !== null ? 1 : 0) +
    (query.online ? 1 : 0) +
    (query.verified ? 1 : 0);

  if (sub === 'add') {
    return (
      <AddServer
        key={fromMine?.at ?? 0}
        snapshot={snapshot}
        backLabel={fromTab ? m.back : fromMine !== null ? m.mine.title : undefined}
        initialAddress={fromMine?.address}
        onBack={() => {
          if (fromTab) onBack();
          else setSub(fromMine !== null ? 'mine' : 'catalog');
          setFromMine(null);
        }}
        onMine={() => {
          setFromTab(false);
          setFromMine(null);
          setSub('mine');
        }}
      />
    );
  }
  if (sub === 'mine') {
    return (
      <MyServers
        snapshot={snapshot}
        onBack={() => {
          setSub('catalog');
        }}
        onAdd={(address) => {
          setFromMine({ address: address ?? '', at: Date.now() });
          setSub('add');
        }}
      />
    );
  }

  return (
    <Screen
      title={m.title}
      headingRef={heading}
      onBack={onBack}
      // A phone: the way back on its own line, so the title, its count and "⋯" share one.
      {...(phone ? { top: backButton } : { back: backButton })}
      className={phone ? styles.phoneScreen : undefined}
      aside={
        page === null || none ? undefined : phone ? (
          <Tag tone="neutral">{count(counts?.get('all') ?? page.total)}</Tag>
        ) : (
          <span className={styles.headCount}>
            <Tag tone="neutral">{m.total({ count: counts?.get('all') ?? page.total })}</Tag>
          </span>
        )
      }
      actions={
        phone ? (
          <MoreMenu
            label={strings.nav.more}
            iconOnly
            icon={<Icon name="more" size={18} />}
            caret={false}
            current={false}
            entries={[
              {
                kind: 'item',
                key: 'mine',
                label: m.mineOpen,
                onSelect: () => {
                  setSub('mine');
                },
              },
            ]}
          />
        ) : (
          <>
            <Button
              variant="secondary"
              size="small"
              onClick={() => {
                setSub('mine');
              }}
            >
              {m.mineOpen}
            </Button>
            {!none && (
              <Button variant="primary" size="small" onClick={add}>
                <Icon name="plus" size={16} />
                {m.addOpen}
              </Button>
            )}
          </>
        )
      }
    >
      {none ? (
        <PictureCard
          picture={<ServersPicture />}
          title={m.emptyTitle}
          text={m.emptyText}
          actions={
            <Button variant="primary" onClick={add}>
              <Icon name="plus" size={18} />
              {m.addOpen}
            </Button>
          }
        />
      ) : (
        <div className={styles.layout}>
          {!phone && <Filters query={query} set={set} counts={counts} />}
          <div className={styles.main} ref={table}>
            <div className={styles.toolbar}>
              <div className={styles.search}>
                <Icon name="search" size={16} className={styles.searchIcon} />
                <input
                  type="search"
                  className={[forms.input, styles.searchInput].join(' ')}
                  aria-label={m.find}
                  placeholder={m.find}
                  value={search}
                  maxLength={SEARCH_MAX_LENGTH}
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(event) => {
                    setSearch(event.target.value.slice(0, SEARCH_MAX_LENGTH));
                  }}
                />
              </div>
              {phone && (
                <Button
                  className={styles.filterToggle}
                  aria-label={strings.mods.filterToggle}
                  title={strings.mods.filterToggle}
                  aria-expanded={filtersOpen}
                  aria-controls={filtersId}
                  onClick={() => {
                    setFiltersOpen(!filtersOpen);
                  }}
                >
                  <Icon name="sliders" size={18} />
                  {filterCount > 0 && <span className={styles.filterCount}>{filterCount}</span>}
                </Button>
              )}
              {phone && (
                <Button
                  variant="primary"
                  className={styles.filterToggle}
                  aria-label={m.addOpen}
                  title={m.addOpen}
                  onClick={add}
                >
                  <Icon name="plus" size={18} />
                </Button>
              )}
            </div>
            {phone && filtersOpen && (
              <div id={filtersId} className={styles.filterBox}>
                <Filters query={query} set={set} counts={counts} />
              </div>
            )}
            {state === 'failed' || state === 'busy' ? (
              <LoadFailed
                strip={page !== null}
                network={snapshot.network}
                text={state === 'busy' ? m.busy : m.failed}
                report={
                  state === 'busy' ? null : { category: 'feed', subcategory: 'servers_catalog' }
                }
                onRetry={() => {
                  setRefreshes((n) => n + 1);
                }}
              />
            ) : page === null ? (
              <Loading label={m.loading} />
            ) : null}
            {page !== null && (
              <div className={styles.table} aria-busy={state === 'loading'}>
                <div className={styles.columns} aria-hidden="true">
                  <span className={styles.colNumber} />
                  <span />
                  <span>{m.server}</span>
                  <span className={styles.colType}>{m.type}</span>
                  <span className={styles.colVersions}>{m.versions}</span>
                  <span>{m.online}</span>
                  <span className={styles.colVotes}>{m.votes}</span>
                  <span className={styles.colUptime}>{m.uptime}</span>
                  <span className={styles.shield} title={m.licensed}>
                    <Icon name="shield" size={14} />
                  </span>
                  <span />
                </div>
                {nothing ? (
                  <div className={styles.nothing}>
                    <p>{m.nothing}</p>
                    <Button
                      size="small"
                      variant="secondary"
                      onClick={() => {
                        setSearch('');
                        set({ ...FIRST_QUERY, sort: query.sort });
                      }}
                    >
                      {m.reset}
                    </Button>
                  </div>
                ) : (
                  <ul className={styles.list} aria-label={m.list}>
                    {ads.map((ad, index) => (
                      <AdRow
                        key={`ad:${ad.id}`}
                        ad={ad}
                        position={index + 1}
                        open={openId === `ad:${ad.id}`}
                        onToggle={() => {
                          setOpenId((now) => (now === `ad:${ad.id}` ? null : `ad:${ad.id}`));
                        }}
                        snapshot={snapshot}
                      />
                    ))}
                    {servers.map((server, index) => (
                      <CatalogRow
                        key={server.id}
                        server={server}
                        number={first + index + 1}
                        open={openId === server.id}
                        onToggle={() => {
                          setOpenId((now) => (now === server.id ? null : server.id));
                        }}
                        snapshot={snapshot}
                        player={player}
                        request={show?.id === server.id ? show.play : undefined}
                      />
                    ))}
                  </ul>
                )}
                {page.total > 0 && (
                  <div className={styles.footer}>
                    <p className={styles.shown}>
                      {m.pages({
                        from: Math.min(page.total, first + 1),
                        // The servers moved up among the ads still count.
                        to: Math.min(page.total, first + servers.length + page.moved),
                        total: page.total,
                      })}
                    </p>
                    {page.pages > 1 && (
                      <nav aria-label={m.paging} className={styles.pager}>
                        <Button
                          variant="ghost"
                          size="small"
                          className={styles.iconButton}
                          aria-label={m.previous}
                          disabled={page.page <= 1}
                          onClick={() => {
                            goTo(page.page - 1);
                          }}
                        >
                          <Icon name="prev" size={16} mirror />
                        </Button>
                        {pageNumbers(page.page, page.pages).map((number, index) =>
                          number === null ? (
                            <span key={`gap${String(index)}`} className={styles.gap}>
                              …
                            </span>
                          ) : (
                            <button
                              key={number}
                              type="button"
                              className={styles.pageNumber}
                              aria-label={m.page({ page: number })}
                              aria-current={number === page.page ? 'page' : undefined}
                              onClick={() => {
                                goTo(number);
                              }}
                            >
                              {count(number)}
                            </button>
                          ),
                        )}
                        <Button
                          variant="ghost"
                          size="small"
                          className={styles.iconButton}
                          aria-label={m.next}
                          disabled={page.page >= page.pages}
                          onClick={() => {
                            goTo(page.page + 1);
                          }}
                        >
                          <Icon name="next" size={16} mirror />
                        </Button>
                      </nav>
                    )}
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      )}
    </Screen>
  );
}
