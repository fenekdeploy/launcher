import { onPhone } from '../instances/onPhone';
import {
  isValidElement,
  type ReactNode,
  type Ref,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { RefreshButton } from '../../components/RefreshButton';
import { LoadFailed } from '../../components/LoadFailed';
import { Notice } from '../../components/Notice';
import type {
  AppSnapshot,
  ChannelMark,
  FavoriteFeed,
  Feed,
  FeedProblem,
  FeedSettings,
  FeedStream,
  FeedTab,
  FeedVideo,
  FeedMarks,
  FeedView as FeedAnswer,
  MarkKind,
  MarkList,
  NoteCard,
  OurAction,
  ServerAd,
} from '../../lib/contracts';
import { feedProblem, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { AddChannel } from './AddChannel';
import { Mosaic } from './Card';
import { recallFeed, rememberFeed } from './feedMemory';
import { FeedList, FeedLoading, type ListHandle } from './FeedList';
import { type FeedFilter, forYouTabShown, resolveInitialFeedTab } from './list';
import { useForYouCells } from './forYouCells';
import { NotePanel } from './NotePanel';
import { useFriendCells } from './friendCells';
import { usePersonalCells } from './personal';
import { useEventCells } from './eventCells';
import { useOurCells, type OurTile } from './ourCells';
import { tipCell } from './tipCell';
import {
  isOurs,
  markOpened,
  ourNote,
  ourPlace,
  ourShown,
  ourVideoOf,
  systemOf,
  wasOpened,
} from './ours';
import { useAppInfo } from '../../app/useAppInfo';
import { useOutageCells } from './outageCells';
import { useServersTile } from './serverCells';
import { useWeekCells } from './weekCells';
import { useWorldCells } from './worldCells';
import { visibleParts } from './parts';
import { dateTime, relativeTime } from './when';
import { Flakes } from '../themes/Snow';
import styles from './Feed.module.css';
import forYouStyles from './ForYou.module.css';
import { pageScrollTop, scrollPageTo } from '../../lib/pageScroll';
import { gameVersionName } from '../../lib/format';

const t = strings.feed;

const FILTERS: readonly FeedFilter[] = ['all', 'versions', 'news', 'videos', 'shorts', 'streams'];
const NO_MARKS: FeedMarks = { hidden: [], favorite: [] };
const NO_FAVORITES: FavoriteFeed = { videos: [], streams: [] };
/** How long a short notice (link copied) stays. */
const NOTICE_MS = 4000;
/** How often live streams are asked again while the feed is shown. */
const LIVE_EVERY_MS = 3 * 60 * 1000;

/** A notice over the feed, with Undo when the step can be taken back. */
interface FeedNotice {
  text: string;
  undo: (() => void) | null;
}

/** What Refresh found, shown for a moment over the launch bar. */
interface Toast {
  text: string;
  failed: boolean;
}

interface FeedViewProps {
  snapshot: AppSnapshot;
  /** Opens Installations, with this installation selected when given. */
  onOpenInstallations: (instanceId: string | null) => void;
  /** Opens the new-installation form with this game version chosen. */
  onInstallVersion: (versionId: string) => void;
  /** Opens the Mods tab of an installation. */
  onOpenMods: (instanceId: string) => void;
  /** Opens the favourites' "Waiting for a version", with this installation chosen. */
  onOpenWaits?: ((instanceId: string | null) => void) | undefined;
  /** Starts the game of an installation. */
  onPlay: (instanceId: string) => void;
  /** Shows a room in Worlds. */
  onOpenWorld: (room: string) => void;
  /** Opens the accounts screen, where the launcher account signs in. */
  onOpenAccounts: () => void;
  /** Opens the Backups page. */
  onOpenBackups: () => void;
  /** Opens Screenshots at an installation's shot. */
  onOpenScreenshot: (instanceId: string, file: string) => void;
  /** Opens Screenshots. */
  onOpenScreenshots: () => void;
  /** Opens the Servers tab, at a server of its list or at its top. */
  onOpenServers: (adId: string | null) => void;
  /** Opens a catalog project page in Mods. */
  onOpenProject?: ((projectId: string) => void) | undefined;
  /** Opens the Mods catalog for an installation. */
  onOpenModsCatalog?: ((instanceId: string | null) => void) | undefined;
  /** Opens a server listing on the Servers screen. */
  onOpenMonitorServer?: ((id: string, address: string) => void) | undefined;
  /** Opens Settings → Feed. */
  onOpenFeedSettings?: (() => void) | undefined;
  /** Shown under the head: «Where to start» after the welcome. */
  start?: ReactNode;
  /**
   * Runs one of our cards' actions that opens a screen of the launcher: ray
   * tracing, a new installation, skins, worlds, friends, settings, a catalog project or a
   * version to install. Our article and links in the browser are the feed's own.
   */
  onOurAction?: ((action: OurAction) => void) | undefined;
}

/** A titled part of the feed. */
function Part({
  title,
  children,
  empty,
}: {
  title: string;
  children: ReactNode;
  /** Shown instead when there is nothing. */
  empty: string | null;
}) {
  const headingId = useId();
  return (
    <section className={styles.part} aria-labelledby={headingId}>
      <h2 id={headingId} className={styles.partTitle}>
        {title}
      </h2>
      {empty !== null ? <p className={styles.muted}>{empty}</p> : children}
    </section>
  );
}

/** The update cycle in one line, above the versions. */
function Cycle({ cycle }: { cycle: NonNullable<Feed['cycle']> }) {
  return (
    <p className={styles.muted}>
      {cycle.released
        ? t.cycleReleased({ version: gameVersionName(cycle.target) })
        : t.cycleTarget({ version: gameVersionName(cycle.target) })}{' '}
      ·{' '}
      {t.cycleLatest({
        version: gameVersionName(cycle.latest),
        when: relativeTime(cycle.date),
      })}
      {cycle.snapshots + cycle.pre + cycle.rc > 0 && ' · '}
      {[
        cycle.snapshots > 0 && t.cycleSnapshots({ count: cycle.snapshots }),
        cycle.pre > 0 && t.cyclePre({ count: cycle.pre }),
        cycle.rc > 0 && t.cycleRc({ count: cycle.rc }),
      ]
        .filter(Boolean)
        .join(', ')}
    </p>
  );
}

/** Our events and announcements. */
function Side({ feed, onLink }: { feed: Feed; onLink: (url: string) => void }) {
  if (feed.events.length === 0 && feed.announcements.length === 0) {
    return null;
  }
  return (
    <aside className={styles.side} aria-label={t.sideLabel}>
      {feed.events.length > 0 && (
        <Part title={t.eventsTitle} empty={null}>
          <ul className={styles.sideList}>
            {feed.events.map((event) => (
              <li key={event.id}>
                <p className={styles.sideItemTitle}>{event.title}</p>
                <p className={styles.muted}>
                  {t.eventWhen({ starts: dateTime(event.starts), ends: dateTime(event.ends) })}
                </p>
                {event.url !== null && (
                  <button
                    type="button"
                    className={styles.link}
                    onClick={() => {
                      if (event.url !== null) onLink(event.url);
                    }}
                  >
                    {t.openLink}
                  </button>
                )}
              </li>
            ))}
          </ul>
        </Part>
      )}
      {feed.announcements.length > 0 && (
        <Part title={t.announcementsTitle} empty={null}>
          <ul className={styles.sideList}>
            {feed.announcements.map((item) => (
              <li key={item.id}>
                <p className={styles.sideItemTitle}>{item.title}</p>
                {item.text !== '' && <p>{item.text}</p>}
                {item.url !== null && (
                  <button
                    type="button"
                    className={styles.link}
                    onClick={() => {
                      if (item.url !== null) onLink(item.url);
                    }}
                  >
                    {t.openLink}
                  </button>
                )}
              </li>
            ))}
          </ul>
        </Part>
      )}
    </aside>
  );
}

/**
 * The start page feed, as a mosaic: the newest version, patch
 * notes and news, videos and streams, and our own events and tips. Play for the
 * chosen installation is in the launch bar. Everything comes from the core,
 * which asks only feed.lapi.sh.
 */
export function FeedView({
  snapshot,
  onOpenInstallations,
  onInstallVersion,
  onOpenMods,
  onOpenWaits,
  onPlay,
  onOpenWorld,
  onOpenAccounts,
  onOpenBackups,
  onOpenScreenshot,
  onOpenScreenshots,
  onOpenServers,
  onOpenProject,
  onOpenModsCatalog,
  onOpenMonitorServer,
  onOpenFeedSettings,
  start,
  onOurAction,
}: FeedViewProps) {
  const settings = snapshot.settings.feed;
  // The feed as it was left earlier in this run: shown at once, then asked again
  // quietly, so going back to it does not build it anew.
  const [place] = useState(recallFeed);
  const [initialTab] = useState<FeedTab>(() =>
    place !== null ? (place.forYou ? 'mine' : place.filter) : resolveInitialFeedTab(settings),
  );
  const [result, setResult] = useState<{
    view: FeedAnswer | null;
    problem: FeedProblem | null;
  } | null>(place?.result ?? null);
  const [own, setOwn] = useState<FeedVideo[]>(place?.own ?? []);
  const [ownStreams, setOwnStreams] = useState<FeedStream[]>(place?.ownStreams ?? []);
  const [ads, setAds] = useState<ServerAd[]>(place?.ads ?? []);
  const [marks, setMarks] = useState<FeedMarks>(place?.marks ?? NO_MARKS);
  const [favorites, setFavorites] = useState<FavoriteFeed>(place?.favorites ?? NO_FAVORITES);
  const [notice, setNotice] = useState<FeedNotice | null>(null);
  const [toast, setToast] = useState<Toast | null>(null);
  const list = useRef<ListHandle>(null);
  // Each channel added from the + asks for the player's own videos and streams again.
  const [added, setAdded] = useState(0);
  // Every few minutes while the launcher is shown: live streams are asked again.
  const [liveTick, setLiveTick] = useState(0);
  const [watched, setWatched] = useState<ReadonlySet<string>>(place?.watched ?? new Set());
  const [chosen, setFilter] = useState<FeedFilter>(
    place !== null ? place.filter : initialTab === 'mine' ? 'all' : initialTab,
  );
  // Each Refresh asks for streams, favourites and ads again.
  const [refreshes, setRefreshes] = useState(0);
  const updates = usePersonalCells(snapshot, refreshes, { onOpenMods, onPlay, onOpenWaits });
  const friends = useFriendCells(snapshot, refreshes, { onOpenWorld, onOpenAccounts });
  const worlds = useWorldCells(snapshot, refreshes, { onOpenBackups, onOpenScreenshot });
  const week = useWeekCells(snapshot, refreshes, { onPlay, onOpenScreenshots });
  // The tip of the day, hidden for the text the player put away.
  const [hiddenTip, setHiddenTip] = useState<string | null>(null);
  const tipText = result?.view?.feed.tip ?? null;
  const tip = tipCell(tipText === hiddenTip || onPhone() ? null : tipText, () => {
    setHiddenTip(tipText);
  });
  const personal = [...updates, ...friends.cells, ...week, ...worlds, ...tip];
  // The Servers tab's list, repeated as the first tile under All (variant 4).
  const servers = useServersTile(snapshot, refreshes, { onOpenServers });
  // Outages stand before everything else, in All and in For you.
  const outages = useOutageCells(snapshot, refreshes, liveTick, { onOpenAccounts });
  // For you: the player's own cards alone, all of them.
  const [forYou, setForYou] = useState<boolean>(
    place !== null ? place.forYou : initialTab === 'mine',
  );
  const rememberLastTab = (tab: FeedTab) => {
    if (settings.startTab === 'last' && snapshot.settings.writable && settings.lastTab !== tab) {
      void ipc.setAppSettings({ feed: { lastTab: tab } }).catch(() => undefined);
    }
  };
  const [open, setOpen] = useState<NoteCard | null>(null);
  const [actionProblem, setActionProblem] = useState<FeedProblem | null>(null);
  const fetchFeed = useCallback((refresh: boolean, early = false) => {
    const ask = (quick: boolean): Promise<boolean> =>
      ipc
        .feedGet(refresh, quick)
        .then((view) => {
          setResult({ view, problem: null });
          // The copy on disk came first, to show at once: the fresh feed follows.
          return view.early ? ask(false) : true;
        })
        .catch((error: unknown) => {
          setResult((previous) => ({
            view: previous?.view ?? null,
            problem: feedProblem(error),
          }));
          return false;
        });
    return ask(early);
  }, []);

  // Kept for the rest of the run when the player goes to another screen, and
  // scrolled back to where they were when they return.
  const latest = useRef({
    result,
    own,
    ownStreams,
    ads,
    marks,
    favorites,
    watched,
    chosen,
    forYou,
  });
  useLayoutEffect(() => {
    latest.current = { result, own, ownStreams, ads, marks, favorites, watched, chosen, forYou };
  });
  useLayoutEffect(
    () => () => {
      const now = latest.current;
      if (now.result?.view == null) return;
      rememberFeed({
        ...now,
        result: { view: now.result.view, problem: null },
        filter: now.chosen,
        forYou: now.forYou,
        scrollY: pageScrollTop(),
      });
    },
    [],
  );
  useLayoutEffect(() => {
    if (place !== null && place.scrollY > 0) scrollPageTo(place.scrollY);
  }, [place]);
  // Asked again when its languages change or the connection returns.
  const languages = `${snapshot.settings.language} ${String(settings.machineTranslation)} ${settings.videoLanguages.join(',')}`;
  const online = snapshot.network !== 'offline';
  // The first time in a run the copy on disk comes first, so the feed shows at once.
  const asked = useRef(place !== null);
  useEffect(() => {
    void fetchFeed(false, !asked.current);
    asked.current = true;
  }, [fetchFeed, languages, online]);
  useEffect(() => {
    ipc
      .feedOwnVideos()
      .then((list) => {
        if (Array.isArray(list)) setOwn(list);
      })
      .catch(() => {
        setOwn([]);
      });
  }, [online, added]);
  // Live now: asked again on Refresh too.
  useEffect(() => {
    ipc
      .feedOwnStreams()
      .then((list) => {
        if (Array.isArray(list)) setOwnStreams(list);
      })
      .catch(() => {
        setOwnStreams([]);
      });
  }, [online, refreshes, added, liveTick]);
  const [marksReady, setMarksReady] = useState(false);
  useEffect(() => {
    ipc
      .feedMarks()
      .then((next) => {
        const shaped = next as Partial<FeedMarks> | null;
        if (shaped !== null && Array.isArray(shaped.favorite) && Array.isArray(shaped.hidden)) {
          setMarks(next);
        }
      })
      .catch(() => {
        setMarks(NO_MARKS);
      })
      .finally(() => {
        setMarksReady(true);
      });
  }, []);
  // The favourites' videos and streams: asked once marks are loaded and when they change.
  const favoriteKey = marks.favorite.map((mark) => `${mark.kind}:${mark.id}`).join(',');
  useEffect(() => {
    if (!marksReady) return;
    ipc
      .feedFavorites()
      .then((next) => {
        const shaped = next as Partial<FavoriteFeed> | null;
        if (shaped !== null && Array.isArray(shaped.videos) && Array.isArray(shaped.streams)) {
          setFavorites(next);
        }
      })
      .catch(() => {
        setFavorites(NO_FAVORITES);
      });
  }, [marksReady, favoriteKey, online, refreshes, liveTick]);
  useEffect(() => {
    if (!online) return;
    const timer = window.setInterval(() => {
      if (document.visibilityState === 'visible') setLiveTick((tick) => tick + 1);
    }, LIVE_EVERY_MS);
    return () => {
      window.clearInterval(timer);
    };
  }, [online]);
  useEffect(() => {
    ipc
      .feedWatched()
      .then((ids) => {
        setWatched(new Set(ids));
      })
      .catch(() => undefined);
  }, []);
  // A notice without Undo goes by itself, and so does what Refresh found.
  useEffect(() => {
    if (notice === null || notice.undo !== null) return;
    const timer = window.setTimeout(() => {
      setNotice(null);
    }, NOTICE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [notice]);
  useEffect(() => {
    if (toast === null) return;
    const timer = window.setTimeout(() => {
      setToast(null);
    }, NOTICE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [toast]);

  // Server ads: asked again on Refresh and when the connection
  // returns; each leaves the list the moment it ends.
  useEffect(() => {
    ipc
      .feedServerAds('feed', refreshes > 0)
      .then((view) => {
        setAds(view.ads);
      })
      .catch(() => {
        setAds((shown) => (shown.length === 0 ? shown : []));
      });
  }, [online, refreshes, languages]);
  useEffect(() => {
    if (ads.length === 0) return;
    const soonest = Math.min(...ads.map((ad) => ad.endsAt)) * 1000 - Date.now();
    const timer = window.setTimeout(
      () => {
        setAds((shown) => shown.filter((ad) => ad.endsAt * 1000 > Date.now()));
      },
      Math.max(0, Math.min(soonest, 2 ** 31 - 1)),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [ads]);

  const openLink = useCallback((url: string) => {
    setActionProblem(null);
    ipc.feedOpenLink(url).catch((error: unknown) => {
      setActionProblem(feedProblem(error));
    });
  }, []);
  const playVideo = (video: FeedVideo) => {
    setActionProblem(null);
    ipc
      .feedPlay('yt', video.id, strings.windowTitles.player)
      .then(() => {
        setWatched((seen) => new Set(seen).add(video.id));
      })
      .catch((error: unknown) => {
        setActionProblem(feedProblem(error));
      });
  };
  const playStream = (stream: FeedStream) => {
    setActionProblem(null);
    ipc.feedPlay('twitch', stream.login, strings.windowTitles.player).catch((error: unknown) => {
      setActionProblem(feedProblem(error));
    });
  };
  const closeNote = useCallback(() => {
    setOpen(null);
  }, []);
  const mark = useCallback(
    (channel: ChannelMark, list: MarkList | null) => {
      setActionProblem(null);
      // The list the channel was on, so Undo puts it back there.
      const same = (item: ChannelMark) => item.kind === channel.kind && item.id === channel.id;
      const before: MarkList | null = marks.favorite.some(same)
        ? 'favorite'
        : marks.hidden.some(same)
          ? 'hidden'
          : null;
      const undo = () => {
        setNotice(null);
        ipc
          .feedMark(channel, before)
          .then(setMarks)
          .catch((error: unknown) => {
            setActionProblem(feedProblem(error));
          });
      };
      ipc
        .feedMark(channel, list)
        .then((after) => {
          setMarks(after);
          setNotice(
            list === 'hidden' ? { text: t.channelHidden({ name: channel.name }), undo } : null,
          );
        })
        .catch((error: unknown) => {
          setActionProblem(feedProblem(error));
        });
    },
    [marks],
  );
  const copyLink = useCallback((url: string) => {
    setActionProblem(null);
    void navigator.clipboard
      .writeText(url)
      .then(() => {
        setNotice({ text: t.linkCopied, undo: null });
      })
      .catch(() => undefined);
  }, []);
  const channelAdded = useCallback((_place: MarkKind, name: string) => {
    setNotice({ text: t.channelAdded({ name }), undo: null });
    setAdded((count) => count + 1);
  }, []);

  const view = result?.view ?? null;
  // Our own news: its conditions are checked here, on this computer.
  const { state: appInfo } = useAppInfo();
  // A core that answered nothing knows no system: a card for some systems waits.
  const os: unknown =
    appInfo.status === 'ready' ? (appInfo.info as { os?: unknown } | null)?.os : null;
  const system = typeof os === 'string' ? systemOf(os) : null;
  const [now] = useState(Date.now);
  const here = ourPlace(
    snapshot.instances,
    system,
    snapshot.account.launcherAccount.id !== null,
    now,
  );
  const openOurLink = useCallback((id: string, url: string) => {
    setActionProblem(null);
    ipc.feedOpenOurLink(id, url).catch((error: unknown) => {
      setActionProblem(feedProblem(error));
    });
  }, []);
  const runOurAction = (id: string, action: OurAction) => {
    if (action.kind === 'link') openOurLink(id, action.url);
    else if (action.kind === 'article') {
      const card = view?.feed.ours?.find((item) => item.id === id);
      if (card !== undefined && card.article) setOpen(ourNote(card));
    } else onOurAction?.(action);
  };
  const ours = useOurCells(view?.feed.ours ?? null, here, {
    onAction: runOurAction,
    onOpen: setOpen,
  });
  // An article of ours that opens by itself once (`openOnce`), the first shown here.
  const firstOnce =
    view === null || view.early
      ? null
      : ((view.feed.ours ?? []).find(
          (card) => card.openOnce && card.article && !wasOpened(card.id) && ourShown(card, here),
        ) ?? null);
  const [onceShown, setOnceShown] = useState<string | null>(null);
  if (firstOnce !== null && onceShown !== firstOnce.id) {
    setOnceShown(firstOnce.id);
    setOpen((current) => current ?? ourNote(firstOnce));
  }
  // Remembered once shown: it never opens by itself again on this computer.
  useEffect(() => {
    if (onceShown !== null) markOpened(onceShown);
  }, [onceShown]);
  // The nearest Minecraft event, after outages and invites.
  const events = useEventCells(view?.feed.events ?? null, snapshot.settings.feed.alerts, {
    onLink: openLink,
    onWatch: (kind, id) => {
      setActionProblem(null);
      ipc.feedPlay(kind, id, strings.windowTitles.player).catch((error: unknown) => {
        setActionProblem(feedProblem(error));
      });
    },
  });
  const header = (
    <header className={styles.pageHead}>
      <h2 className={styles.pageTitle}>{t.title}</h2>
      <div className={styles.pageActions}>
        {!onPhone() && <AddChannel onAdded={channelAdded} />}
        <RefreshButton
          label={t.refresh}
          iconOnly={onPhone()}
          onRefresh={() => {
            setToast(null);
            // The cards stay: what is new comes in at the top, and a note says what was found.
            return fetchFeed(true)
              .then(async (fetched) => {
                // Without a list (no feed yet) only the feed itself was asked.
                const shown = list.current;
                const added = shown === null ? (fetched ? 0 : null) : await shown.freshen();
                // One answer for the note and the button: a part that failed is a failure.
                if (!fetched || added === null) {
                  setToast({ text: t.refreshFailed, failed: true });
                  return false;
                }
                setToast({ text: t.refreshed({ count: added }), failed: false });
                return true;
              })
              .finally(() => {
                setRefreshes((count) => count + 1);
              });
          }}
        />
      </div>
    </header>
  );

  const hasMemoryCard = worlds.some(
    (node) =>
      isValidElement(node) && typeof node.key === 'string' && node.key.startsWith('worlds:memory:'),
  );
  const forYouCards = useForYouCells({
    active: forYou,
    snapshot,
    refreshes,
    latestRelease: view?.feed.latest.release ?? null,
    hasMemoryCard,
    own,
    ownStreams,
    favorites,
    itemActions: { marks, onMark: mark, onCopyLink: copyLink, watched },
    actions: {
      onPlay,
      onOpenMods,
      onOpenInstallations,
      onInstallVersion,
      onOpenProject,
      onOpenModsCatalog,
      onOpenServers,
      onOpenMonitorServer,
      onOpenScreenshot,
      onOpenScreenshots,
      onOpenFeedSettings,
      onPlayVideo: playVideo,
      onPlayStream: playStream,
    },
  });
  const forYouTip = settings.forYouTip
    ? tipCell(
        tipText === hiddenTip ? null : tipText,
        () => {
          setHiddenTip(tipText);
        },
        {
          label: t.forYou.tipTurnOff,
          run: () => {
            void ipc.setAppSettings({ feed: { forYouTip: false } }).catch(() => undefined);
          },
        },
      )
    : [];

  const content =
    view === null ? null : (
      <FeedParts
        snapshot={snapshot}
        feed={view.feed}
        settings={settings}
        own={own}
        ownStreams={ownStreams}
        favorites={favorites}
        marks={marks}
        onMark={mark}
        onCopyLink={copyLink}
        watched={watched}
        liveTick={liveTick}
        chosen={chosen}
        reload={`${languages} ${String(online)} ${String(settings.snapshots)} ${String(settings.shorts)} ${settings.hidden.join(',')}`}
        listRef={list}
        onFilter={(next) => {
          setForYou(false);
          setFilter(next);
          rememberLastTab(next);
        }}
        forYou={forYou}
        onForYou={() => {
          setForYou(true);
          rememberLastTab('mine');
        }}
        everything={[
          ...outages,
          ...forYouCards.resume,
          ...updates,
          ...friends.all,
          ...week,
          ...worlds,
          ...forYouCards.recentShots,
          ...forYouCards.mods,
          ...forYouCards.servers,
          ...forYouCards.channels,
          ...forYouTip,
        ]}
        onOpenFeedSettings={onOpenFeedSettings}
        later={friends.later}
        onOpen={setOpen}
        onLink={openLink}
        onOpenInstallations={onOpenInstallations}
        onInstallVersion={onInstallVersion}
        onPlayVideo={playVideo}
        onPlayStream={playStream}
        ads={ads}
        personal={personal}
        pinned={[...outages, ...ours.pinned, ...friends.pinned, ...servers, ...events]}
        banners={ours.banners}
        ours={ours.tiles}
        onHideOurs={ours.hide}
      />
    );

  return (
    <div className={styles.screen}>
      <Flakes />
      {header}
      {start}
      {view?.stale === true && (
        <Notice tone="warning">{t.stale({ date: dateTime(view.feed.generated) })}</Notice>
      )}
      {view !== null && result?.problem != null && (
        <Notice tone="warning">{t.problems[result.problem]}</Notice>
      )}
      {actionProblem !== null && <Notice tone="danger">{t.problems[actionProblem]}</Notice>}
      {notice !== null && (
        <Notice tone="info">
          <span className={styles.noticeRow}>
            <span>{notice.text}</span>
            {notice.undo !== null && (
              <Button size="small" onClick={notice.undo}>
                {t.undo}
              </Button>
            )}
          </span>
        </Notice>
      )}
      {content ??
        (result?.problem != null ? (
          <LoadFailed
            asksItself
            network={snapshot.network}
            text={t.problems[result.problem]}
            report={
              result.problem === 'disabled' ? null : { category: 'feed', subcategory: 'news' }
            }
            onRetry={() => {
              setToast(null);
              void fetchFeed(true).finally(() => {
                setRefreshes((count) => count + 1);
              });
            }}
          />
        ) : (
          <FeedLoading />
        ))}
      {toast !== null && (
        <p
          className={[styles.toast, toast.failed && styles.toastFailed].filter(Boolean).join(' ')}
          role="status"
        >
          <Icon name={toast.failed ? 'warn' : 'check'} size={18} />
          {toast.text}
        </p>
      )}
      {open !== null && (
        <NotePanel
          key={open.id}
          card={open}
          snapshot={snapshot}
          onClose={closeNote}
          onLink={
            isOurs(open.id)
              ? (url) => {
                  openOurLink(open.id, url);
                }
              : openLink
          }
          onOpenInstallations={onOpenInstallations}
          onInstallVersion={onInstallVersion}
          onOurAction={runOurAction}
          onVideo={(id) => {
            playVideo({ ...ourVideoOf(id), title: open.title });
          }}
        />
      )}
    </div>
  );
}

interface FeedPartsProps {
  snapshot: AppSnapshot;
  feed: Feed;
  settings: FeedSettings;
  own: FeedVideo[];
  ownStreams: FeedStream[];
  favorites: FavoriteFeed;
  marks: FeedMarks;
  onMark: (channel: ChannelMark, list: MarkList | null) => void;
  onCopyLink: (url: string) => void;
  watched: ReadonlySet<string>;
  liveTick: number;
  chosen: FeedFilter;
  /** Changes when the list should start again. */
  reload: string;
  listRef: Ref<ListHandle>;
  onFilter: (filter: FeedFilter) => void;
  onOpen: (card: NoteCard) => void;
  /** Opens an event's or announcement's link in the browser. */
  onLink: (url: string) => void;
  onOpenInstallations: (instanceId: string | null) => void;
  onInstallVersion: (versionId: string) => void;
  onPlayVideo: (video: FeedVideo) => void;
  onPlayStream: (stream: FeedStream) => void;
  ads: ServerAd[];
  /** The player's own cards, after the newest version under All. */
  personal: ReactNode[];
  /** Cards before all others under All: invites to worlds. */
  pinned: ReactNode[];
  /** Friends cards past the first 20 under All. */
  later: ReactNode[];
  /** For you is chosen: every personal card, and nothing else. */
  forYou: boolean;
  onForYou: () => void;
  /** Every personal card, for For you. */
  everything: ReactNode[];
  onOpenFeedSettings?: (() => void) | undefined;
  /** Our banners: whole rows over the mosaic under All. */
  banners: ReactNode[];
  /** Our article and video tiles, among the news and the videos. */
  ours: readonly OurTile[];
  onHideOurs: (id: string) => void;
}

/**
 * Under All, updates, events and tips; then the filter pills and the endless
 * mosaic they choose, the newest version first.
 */
function FeedParts({
  snapshot,
  feed,
  settings,
  own,
  ownStreams,
  favorites,
  marks,
  onMark,
  onCopyLink,
  watched,
  liveTick,
  chosen,
  reload,
  listRef,
  onFilter,
  onOpen,
  onLink,
  onOpenInstallations,
  onInstallVersion,
  onPlayVideo,
  onPlayStream,
  ads,
  personal,
  pinned,
  later,
  forYou,
  onForYou,
  everything,
  onOpenFeedSettings,
  banners,
  ours,
  onHideOurs,
}: FeedPartsProps) {
  const filterLabel = useId();
  const parts = visibleParts(feed, settings);
  const filters = FILTERS.filter((item) =>
    item === 'all'
      ? true
      : item === 'shorts'
        ? settings.shorts && !parts.hidden.has('videos')
        : !parts.hidden.has(item),
  );
  const filter = filters.includes(chosen) ? chosen : 'all';
  // For you, while at least one personal card category is on.
  const mineShown = forYouTabShown(settings);
  const newest = parts.versions[0] ?? null;
  const featured =
    filter === 'all' && (newest !== null || feed.latest.release !== null)
      ? { note: newest, release: feed.latest.release }
      : null;

  return (
    <>
      {filter === 'all' && !forYou && <Side feed={feed} onLink={onLink} />}
      <div className={styles.pills} role="group" aria-labelledby={filterLabel}>
        <span id={filterLabel} className={styles.visuallyHidden}>
          {t.filters}
        </span>
        {filters.map((item) => [
          <button
            key={item}
            type="button"
            className={styles.pill}
            aria-pressed={!forYou && filter === item}
            onClick={() => {
              onFilter(item);
            }}
          >
            {t.filter[item]}
          </button>,
          item === 'all' && mineShown && (
            <button
              key="mine"
              type="button"
              className={styles.pill}
              aria-pressed={forYou}
              onClick={onForYou}
            >
              {t.filter.mine}
            </button>
          ),
        ])}
      </div>
      {filter === 'versions' && !forYou && settings.snapshots && feed.cycle !== null && (
        <Cycle cycle={feed.cycle} />
      )}
      {filter === 'all' && !forYou && banners.length > 0 && (
        <div className={styles.banners}>{banners}</div>
      )}
      {forYou && mineShown ? (
        <>
          {everything.length > 0 && <Mosaic label={t.filter.mine}>{everything}</Mosaic>}
          {everything.length === 0 && (
            <div className={forYouStyles.empty}>
              <p className={styles.muted}>{t.mineEmpty}</p>
              {onOpenFeedSettings !== undefined && (
                <Button size="small" onClick={onOpenFeedSettings}>
                  {t.forYou.configure}
                </Button>
              )}
            </div>
          )}
        </>
      ) : (
        <FeedList
          feed={feed}
          settings={settings}
          own={own}
          ownStreams={ownStreams}
          favorites={favorites}
          marks={marks}
          onMark={onMark}
          onCopyLink={onCopyLink}
          watched={watched}
          liveTick={liveTick}
          filter={filter}
          key={`${filter} ${reload}`}
          memoryKey={`${filter} ${reload}`}
          ref={listRef}
          featured={featured}
          onOpen={onOpen}
          onOpenInstallations={onOpenInstallations}
          onInstallVersion={onInstallVersion}
          onPlayVideo={onPlayVideo}
          onPlayStream={onPlayStream}
          ads={ads}
          personal={personal}
          pinned={pinned}
          later={later}
          ours={ours}
          onHideOurs={onHideOurs}
          snapshot={snapshot}
        />
      )}
    </>
  );
}
