import { useEffect, useMemo, useState, type ReactNode } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import type {
  AppSnapshot,
  FavoriteFeed,
  FeedStream,
  FeedVideo,
  Gallery,
  InstanceSummary,
  LatestVersion,
  ModsHit,
  MonitorServer,
  Screenshot,
} from '../../lib/contracts';
import { gameVersionName } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { galleryUrl } from '../gallery/galleryUrl';
import { gameLabel } from '../instances/loaderLabel';
import { ServerIcon } from '../servers/ServerIcon';
import { Cell } from './Card';
import { type ItemActions, StreamItem, VideoItem } from './FeedList';
import { PersonalFrame } from './PersonalFrame';
import { channelOf, onList } from './list';
import { plain } from './plain';
import { cardDate, relativeTime } from './when';
import personalStyles from './Personal.module.css';
import styles from './ForYou.module.css';

const RECENT_SHOT_DAYS = 14;
const RECENT_SHOT_MS = RECENT_SHOT_DAYS * 24 * 3600 * 1000;
const MAX_FOR_YOU_VIDEOS = 6;
const MAX_FOR_YOU_STREAMS = 4;

interface RecentShot {
  instanceId: string;
  instanceName: string;
  shot: Screenshot;
}

export interface ForYouActions {
  onPlay: (instanceId: string) => void;
  onOpenMods: (instanceId: string) => void;
  onOpenInstallations: (instanceId: string | null) => void;
  onInstallVersion: (versionId: string) => void;
  onOpenProject?: ((projectId: string) => void) | undefined;
  onOpenModsCatalog?: ((instanceId: string | null) => void) | undefined;
  onOpenServers: (adId: string | null) => void;
  onOpenMonitorServer?: ((id: string, address: string) => void) | undefined;
  onOpenScreenshot: (instanceId: string, file: string) => void;
  onOpenScreenshots: () => void;
  onOpenFeedSettings?: (() => void) | undefined;
  onPlayVideo: (video: FeedVideo) => void;
  onPlayStream: (stream: FeedStream) => void;
}

export interface ForYouInput {
  active: boolean;
  snapshot: AppSnapshot;
  refreshes: number;
  latestRelease: LatestVersion | null;
  hasMemoryCard: boolean;
  own: readonly FeedVideo[];
  ownStreams: readonly FeedStream[];
  favorites: FavoriteFeed;
  itemActions: ItemActions;
  actions: ForYouActions;
}

export interface ForYouCells {
  resume: ReactNode[];
  mods: ReactNode[];
  servers: ReactNode[];
  recentShots: ReactNode[];
  channels: ReactNode[];
}

function recentInstances(
  instances: readonly InstanceSummary[],
  selectedId: string | null,
): InstanceSummary[] {
  const ready = instances.filter((i) => i.health === 'ready');
  const pool = ready.length > 0 ? ready : [...instances];
  return [...pool]
    .sort((a, b) => {
      const aTime = a.lastPlayedAt !== null ? Date.parse(a.lastPlayedAt) || 0 : 0;
      const bTime = b.lastPlayedAt !== null ? Date.parse(b.lastPlayedAt) || 0 : 0;
      if (aTime !== bTime) return bTime - aTime;
      if (a.id === selectedId && b.id !== selectedId) return -1;
      if (b.id === selectedId && a.id !== selectedId) return 1;
      return (Date.parse(b.createdAt) || 0) - (Date.parse(a.createdAt) || 0);
    })
    .slice(0, 2);
}

function pickModdedInstance(
  instances: readonly InstanceSummary[],
  selectedId: string | null,
): InstanceSummary | null {
  const selected = instances.find((i) => i.id === selectedId && i.loader !== null);
  if (selected !== undefined) return selected;
  const modded = instances.filter((i) => i.loader !== null);
  if (modded.length === 0) return null;
  return recentInstances(modded, selectedId)[0] ?? null;
}

function recentShotsFrom(gallery: Gallery, instances: readonly InstanceSummary[]): RecentShot[] {
  const names = new Map(instances.map((i) => [i.id, i.displayName]));
  const cutoff = Date.now() - RECENT_SHOT_MS;
  const shots: RecentShot[] = [];
  for (const group of gallery.installations) {
    const instanceName = names.get(group.instanceId);
    if (instanceName === undefined) continue;
    for (const shot of group.screenshots) {
      const time = Date.parse(shot.takenAt) || 0;
      if (time >= cutoff) {
        shots.push({ instanceId: group.instanceId, instanceName, shot });
      }
    }
  }
  shots.sort((a, b) => (Date.parse(b.shot.takenAt) || 0) - (Date.parse(a.shot.takenAt) || 0));
  return shots;
}

function buildMenu(
  hideLabel: string,
  onHide: () => void,
  turnOffLabel: string,
  onTurnOff: () => void,
): MenuItem[] {
  return [
    { kind: 'item', key: 'hide', label: hideLabel, onSelect: onHide },
    { kind: 'separator', key: 's' },
    { kind: 'item', key: 'off', label: turnOffLabel, onSelect: onTurnOff },
  ];
}

/**
 * Expanded personal cards for the "For you" mosaic: continue playing, compatible
 * mods/modpacks & newer release, version-matched live servers, recent screenshots
 * (when no classic memory is due), and the player's favourite/added channels.
 */
export function useForYouCells({
  active,
  snapshot,
  refreshes,
  latestRelease,
  hasMemoryCard,
  own,
  ownStreams,
  favorites,
  itemActions,
  actions,
}: ForYouInput): ForYouCells {
  const feedSettings = snapshot.settings.feed;
  const online = snapshot.network !== 'offline';
  const [hidden, setHidden] = useState<ReadonlySet<string>>(() => new Set());
  const hideCard = (key: string) => {
    setHidden((prev) => new Set(prev).add(key));
  };

  const recent = useMemo(
    () => recentInstances(snapshot.instances, snapshot.settings.selectedInstanceId),
    [snapshot.instances, snapshot.settings.selectedInstanceId],
  );
  const activeInst = recent[0] ?? null;
  const moddedInst = useMemo(
    () => pickModdedInstance(snapshot.instances, snapshot.settings.selectedInstanceId),
    [snapshot.instances, snapshot.settings.selectedInstanceId],
  );

  // Recommended compatible mods (or popular modpacks if no modded installation exists).
  const [modHits, setModHits] = useState<ModsHit[]>([]);
  const modTargetId = moddedInst?.id ?? null;
  const modTargetVersion = moddedInst?.versionId ?? null;
  const modTargetLoader = moddedInst?.loader?.kind ?? null;
  const fetchMods = active && online && feedSettings.forYouMods && !hidden.has('mods');

  useEffect(() => {
    if (!fetchMods) return;
    let live = true;
    const load = async () => {
      const installedIds = new Set<string>();
      if (modTargetId !== null) {
        try {
          const content = await ipc.modsContent(modTargetId);
          for (const item of content.items) {
            if (item.projectId !== null) installedIds.add(item.projectId);
          }
        } catch {
          // Best-effort filtering; recommendations still work without installed list.
        }
      }
      try {
        const page = await ipc.modsSearch({
          text: '',
          kind: modTargetLoader !== null ? 'mod' : 'modpack',
          game: modTargetVersion,
          loader: modTargetLoader,
          category: null,
          sort: 'trending',
          offset: 0,
          limit: 8,
        });
        if (!live) return;
        const fresh = page.hits.filter((hit) => !installedIds.has(hit.id)).slice(0, 3);
        setModHits(fresh);
      } catch {
        if (live) setModHits([]);
      }
    };
    void load();
    return () => {
      live = false;
    };
  }, [fetchMods, modTargetId, modTargetVersion, modTargetLoader, refreshes]);

  // Live servers matching active installation version (fallback to top online servers).
  const [servers, setServers] = useState<MonitorServer[]>([]);
  const [serversMatchedVersion, setServersMatchedVersion] = useState(false);
  const serverVersion = activeInst?.versionId ?? '';
  const fetchServers = active && online && feedSettings.forYouServers && !hidden.has('servers');

  useEffect(() => {
    if (!fetchServers) return;
    let live = true;
    const queryBase = {
      category: 'all' as const,
      lang: '' as const,
      licensed: null,
      online: true,
      verified: false,
      search: '',
      sort: 'online' as const,
      page: 1,
    };
    const load = async () => {
      try {
        if (serverVersion !== '') {
          const matched = await ipc.monitorPage(
            { ...queryBase, version: serverVersion },
            refreshes > 0,
          );
          if (!live) return;
          if (matched.servers.length > 0) {
            setServers(matched.servers.slice(0, 3));
            setServersMatchedVersion(true);
            return;
          }
        }
        const general = await ipc.monitorPage({ ...queryBase, version: '' }, refreshes > 0);
        if (!live) return;
        setServers(general.servers.slice(0, 3));
        setServersMatchedVersion(false);
      } catch {
        if (live) setServers([]);
      }
    };
    void load();
    return () => {
      live = false;
    };
  }, [fetchServers, serverVersion, refreshes]);

  // Recent screenshots fallback when memories are enabled and no classic month/year memory is due.
  const [recentShots, setRecentShots] = useState<RecentShot[]>([]);
  const fetchShots =
    active && feedSettings.memories && !hasMemoryCard && !hidden.has('recentShots');

  useEffect(() => {
    if (!fetchShots) return;
    let live = true;
    ipc
      .listScreenshots()
      .then((gallery) => {
        if (!live) return;
        const shaped =
          (gallery as unknown) !== null &&
          Array.isArray((gallery as Partial<Gallery>).installations);
        setRecentShots(shaped ? recentShotsFrom(gallery, snapshot.instances) : []);
      })
      .catch(() => {
        if (live) setRecentShots([]);
      });
    return () => {
      live = false;
    };
  }, [fetchShots, snapshot.instances, refreshes]);

  const t = strings.feed.forYou;

  // 1. Continue playing
  const resume: ReactNode[] = [];
  if (feedSettings.forYouResume && recent.length > 0 && !hidden.has('resume')) {
    const busyGlobal = snapshot.activeOperation !== null;
    const first = recent[0];
    resume.push(
      <Cell key="forYou:resume">
        <PersonalFrame
          when=""
          menu={buildMenu(
            t.hide,
            () => {
              hideCard('resume');
            },
            t.resumeTurnOff,
            () => {
              void ipc.setAppSettings({ feed: { forYouResume: false } }).catch(() => undefined);
            },
          )}
          picture={
            <span className={personalStyles.statusIcon} data-tone="success" aria-hidden="true">
              <Icon name="play" size={20} />
            </span>
          }
          title={t.resumeTitle}
          line={t.resumeLine}
        >
          <ul className={styles.list}>
            {recent.map((inst, index) => {
              const running = snapshot.currentRun?.instanceId === inst.id;
              const disabled = busyGlobal || inst.busy || running || inst.health !== 'ready';
              const metaParts = [gameLabel(inst)];
              if (inst.lastPlayedAt !== null) metaParts.push(relativeTime(inst.lastPlayedAt));
              return (
                <li key={inst.id} className={styles.row}>
                  <InstanceTile id={inst.id} size={40} />
                  <span className={styles.info}>
                    <span className={styles.name}>{plain(inst.displayName)}</span>
                    <span className={styles.meta}>{metaParts.join(' · ')}</span>
                  </span>
                  <Button
                    variant={index === 0 ? 'primary' : 'secondary'}
                    size="small"
                    disabled={disabled}
                    aria-label={index === 0 ? undefined : `${t.resumePlay}: ${inst.displayName}`}
                    onClick={() => {
                      actions.onPlay(inst.id);
                    }}
                  >
                    <Icon name="play" size={14} />
                    {index === 0 && ` ${t.resumePlay}`}
                  </Button>
                </li>
              );
            })}
          </ul>
          <div className={personalStyles.actions}>
            {first !== undefined && (
              <Button
                variant="ghost"
                size="small"
                onClick={() => {
                  actions.onOpenMods(first.id);
                }}
              >
                <Icon name="mods" size={15} /> {t.resumeMods}
              </Button>
            )}
            <Button
              variant="ghost"
              size="small"
              onClick={() => {
                actions.onOpenInstallations(null);
              }}
            >
              {t.resumeAll}
            </Button>
          </div>
        </PersonalFrame>
      </Cell>,
    );
  }

  // 2. Compatible mods / popular packs + newer Minecraft release
  const mods: ReactNode[] = [];
  if (feedSettings.forYouMods && modHits.length > 0 && !hidden.has('mods')) {
    const loaderName =
      moddedInst?.loader !== null && moddedInst?.loader !== undefined
        ? strings.loaders.names[moddedInst.loader.kind]
        : '';
    const versionText = moddedInst !== null ? gameVersionName(moddedInst.versionId) : '';
    const title =
      moddedInst !== null
        ? t.modsTitle({ loader: loaderName, version: versionText })
        : t.packsTitle;
    const line =
      moddedInst !== null ? t.modsLine({ name: plain(moddedInst.displayName) }) : t.packsLine;
    mods.push(
      <Cell key="forYou:mods">
        <PersonalFrame
          when=""
          menu={buildMenu(
            t.hide,
            () => {
              hideCard('mods');
            },
            t.modsTurnOff,
            () => {
              void ipc.setAppSettings({ feed: { forYouMods: false } }).catch(() => undefined);
            },
          )}
          picture={
            <span className={personalStyles.statusIcon} data-tone="neutral" aria-hidden="true">
              <Icon name="mods" size={20} />
            </span>
          }
          title={title}
          line={line}
        >
          <ul className={styles.list}>
            {modHits.map((hit) => {
              const desc = hit.pitch ?? hit.summaryTranslated ?? hit.summary;
              return (
                <li key={hit.id} className={styles.row}>
                  {hit.icon !== null ? (
                    <img className={styles.thumb} src={hit.icon} alt="" loading="lazy" />
                  ) : (
                    <span className={styles.thumb} aria-hidden="true">
                      {hit.title.slice(0, 1).toUpperCase()}
                    </span>
                  )}
                  <span className={styles.info}>
                    <span className={styles.name}>{plain(hit.title)}</span>
                    {desc !== '' && <span className={styles.meta}>{plain(desc)}</span>}
                  </span>
                  <Button
                    size="small"
                    onClick={() => {
                      if (actions.onOpenProject !== undefined) actions.onOpenProject(hit.id);
                      else if (actions.onOpenModsCatalog !== undefined) {
                        actions.onOpenModsCatalog(moddedInst?.id ?? null);
                      }
                    }}
                  >
                    {t.modsOpen}
                  </Button>
                </li>
              );
            })}
          </ul>
          <div className={personalStyles.actions}>
            <Button
              variant="ghost"
              size="small"
              onClick={() => {
                if (actions.onOpenModsCatalog !== undefined) {
                  actions.onOpenModsCatalog(moddedInst?.id ?? null);
                } else if (moddedInst !== null) {
                  actions.onOpenMods(moddedInst.id);
                }
              }}
            >
              {moddedInst !== null ? t.modsMore({ version: versionText }) : t.modsCatalog}
            </Button>
          </div>
        </PersonalFrame>
      </Cell>,
    );
  }

  // Newer Minecraft release card (when player has installations, none on the latest release)
  if (
    feedSettings.forYouMods &&
    latestRelease !== null &&
    snapshot.instances.length > 0 &&
    !snapshot.instances.some((i) => i.versionId === latestRelease.id) &&
    !hidden.has(`release:${latestRelease.id}`)
  ) {
    const releaseId = latestRelease.id;
    mods.push(
      <Cell key={`forYou:release:${releaseId}`}>
        <PersonalFrame
          when={cardDate(latestRelease.date)}
          menu={buildMenu(
            t.hide,
            () => {
              hideCard(`release:${releaseId}`);
            },
            t.modsTurnOff,
            () => {
              void ipc.setAppSettings({ feed: { forYouMods: false } }).catch(() => undefined);
            },
          )}
          picture={
            <span className={personalStyles.statusIcon} data-tone="success" aria-hidden="true">
              <Icon name="downloads" size={20} />
            </span>
          }
          title={t.newVersionTitle({ version: gameVersionName(releaseId) })}
          line={t.newVersionLine}
        >
          <div className={personalStyles.actions}>
            <Button
              variant="primary"
              size="small"
              onClick={() => {
                actions.onInstallVersion(releaseId);
              }}
            >
              <Icon name="plus" size={14} /> {t.newVersionInstall}
            </Button>
          </div>
        </PersonalFrame>
      </Cell>,
    );
  }

  // 3. Version-matched live servers
  const serversCells: ReactNode[] = [];
  if (feedSettings.forYouServers && servers.length > 0 && !hidden.has('servers')) {
    const versionText = activeInst !== null ? gameVersionName(activeInst.versionId) : '';
    const title =
      serversMatchedVersion && activeInst !== null
        ? t.serversTitle({ version: versionText })
        : t.serversAllTitle;
    const line =
      serversMatchedVersion && activeInst !== null
        ? t.serversLine({ name: plain(activeInst.displayName) })
        : t.serversAllLine;
    serversCells.push(
      <Cell key="forYou:servers">
        <PersonalFrame
          when=""
          menu={buildMenu(
            t.hide,
            () => {
              hideCard('servers');
            },
            t.serversTurnOff,
            () => {
              void ipc.setAppSettings({ feed: { forYouServers: false } }).catch(() => undefined);
            },
          )}
          picture={
            <span className={personalStyles.statusIcon} data-tone="neutral" aria-hidden="true">
              <Icon name="server" size={20} />
            </span>
          }
          title={title}
          line={line}
        >
          <ul className={styles.list}>
            {servers.map((server) => (
              <li key={server.id} className={styles.row}>
                <ServerIcon name={server.name} icon={server.icon} size="small" />
                <span className={styles.info}>
                  <span className={styles.name}>{plain(server.name)}</span>
                  <span className={styles.meta}>
                    {server.oldest === server.newest
                      ? server.newest
                      : `${server.oldest}–${server.newest}`}
                  </span>
                </span>
                <span className={styles.right}>
                  {server.online !== null && <span className={styles.online}>{server.online}</span>}
                  <Button
                    size="small"
                    onClick={() => {
                      if (actions.onOpenMonitorServer !== undefined) {
                        actions.onOpenMonitorServer(server.id, server.address);
                      } else {
                        actions.onOpenServers(null);
                      }
                    }}
                  >
                    {t.serversOpen}
                  </Button>
                </span>
              </li>
            ))}
          </ul>
          <div className={personalStyles.actions}>
            <Button
              variant="ghost"
              size="small"
              onClick={() => {
                actions.onOpenServers(null);
              }}
            >
              {t.serversMore}
            </Button>
          </div>
        </PersonalFrame>
      </Cell>,
    );
  }

  // 4. Recent screenshots (only when classic memory card is absent)
  const recentShotCells: ReactNode[] = [];
  if (
    feedSettings.memories &&
    !hasMemoryCard &&
    recentShots.length > 0 &&
    !hidden.has('recentShots')
  ) {
    const preview = recentShots.slice(0, 3);
    recentShotCells.push(
      <Cell key="forYou:recentShots">
        <PersonalFrame
          when=""
          menu={buildMenu(
            t.hide,
            () => {
              hideCard('recentShots');
            },
            strings.feed.memories.turnOff,
            () => {
              void ipc.setAppSettings({ feed: { memories: false } }).catch(() => undefined);
            },
          )}
          picture={
            <span className={personalStyles.statusIcon} data-tone="neutral" aria-hidden="true">
              <Icon name="image" size={20} />
            </span>
          }
          title={t.recentShotsTitle({ count: recentShots.length })}
          line={t.recentShotsLine}
        >
          <div className={styles.shotStrip}>
            {preview.map((item) => (
              <button
                key={`${item.instanceId}/${item.shot.file}`}
                type="button"
                className={styles.shotButton}
                aria-label={strings.feed.memories.alt({ date: cardDate(item.shot.takenAt) })}
                onClick={() => {
                  actions.onOpenScreenshot(item.instanceId, item.shot.file);
                }}
              >
                <img
                  className={styles.shotImage}
                  src={galleryUrl('thumb', item.instanceId, item.shot)}
                  alt=""
                  loading="lazy"
                />
              </button>
            ))}
          </div>
          <div className={personalStyles.actions}>
            <Button size="small" onClick={actions.onOpenScreenshots}>
              {t.recentShotsOpen}
            </Button>
          </div>
        </PersonalFrame>
      </Cell>,
    );
  }

  // 5. Player's favourite and added channels (live streams first, then recent videos)
  const channels: ReactNode[] = [];
  if (active && feedSettings.forYouChannels) {
    const seenStreams = new Set<string>();
    const streamList: FeedStream[] = [];
    for (const stream of [...favorites.streams, ...ownStreams]) {
      const ch = channelOf({ type: 'stream', stream });
      if (onList(itemActions.marks.hidden, ch) || seenStreams.has(stream.login)) continue;
      seenStreams.add(stream.login);
      streamList.push(stream);
    }
    streamList.sort((a, b) => b.viewers - a.viewers);

    const seenVideos = new Set<string>();
    const videoList: FeedVideo[] = [];
    for (const video of [...favorites.videos, ...own]) {
      if (video.short && !feedSettings.shorts) continue;
      const ch = channelOf({ type: 'video', video });
      if (onList(itemActions.marks.hidden, ch) || seenVideos.has(video.id)) continue;
      seenVideos.add(video.id);
      videoList.push(video);
    }
    videoList.sort((a, b) => (Date.parse(b.date) || 0) - (Date.parse(a.date) || 0));

    for (const stream of streamList.slice(0, MAX_FOR_YOU_STREAMS)) {
      channels.push(
        <Cell key={`forYou:stream:${stream.login}`}>
          <StreamItem stream={stream} onPlay={actions.onPlayStream} actions={itemActions} />
        </Cell>,
      );
    }
    for (const video of videoList.slice(0, MAX_FOR_YOU_VIDEOS)) {
      channels.push(
        <Cell key={`forYou:video:${video.id}`}>
          <VideoItem video={video} onPlay={actions.onPlayVideo} actions={itemActions} />
        </Cell>,
      );
    }

    if (channels.length === 0 && !hidden.has('channelsEmpty')) {
      channels.push(
        <Cell key="forYou:channelsEmpty">
          <PersonalFrame
            when=""
            menu={buildMenu(
              t.hide,
              () => {
                hideCard('channelsEmpty');
              },
              t.channelsTurnOff,
              () => {
                void ipc.setAppSettings({ feed: { forYouChannels: false } }).catch(() => undefined);
              },
            )}
            picture={
              <span className={personalStyles.statusIcon} data-tone="neutral" aria-hidden="true">
                <Icon name="star" size={20} />
              </span>
            }
            title={t.channelsEmptyTitle}
            line={null}
          >
            <p className={personalStyles.note}>{t.channelsEmptyLine}</p>
            {actions.onOpenFeedSettings !== undefined && (
              <div className={personalStyles.actions}>
                <Button size="small" onClick={actions.onOpenFeedSettings}>
                  {t.channelsOpenSettings}
                </Button>
              </div>
            )}
          </PersonalFrame>
        </Cell>,
      );
    }
  }

  return {
    resume,
    mods,
    servers: serversCells,
    recentShots: recentShotCells,
    channels,
  };
}
