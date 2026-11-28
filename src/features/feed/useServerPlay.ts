import { useEffect, useRef, useState } from 'react';
import type { AdEvent, AppSnapshot, BuildConsent } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { installationOf } from './installations';
import { gameVersionName } from '../../lib/format';

const t = strings.feed;
const s = strings.feed.serverAd;
const b = strings.monitor.build;

/** How long the catalog may take to prepare a build's files, asked every few seconds. */
const PREPARE_TRIES = 60;
const PREPARE_EVERY_MS = 3000;

/** A build of mods of a catalog server that Play installs and joins with. */
export interface BuildTarget {
  /** The catalog server's number. */
  server: string;
  /** The build's number on its card, 1 to 4. */
  n: number;
  name: string;
  /** Where the Play began, for the server's owners: a link's word or `shortcut`; else the catalog. */
  from?: string | undefined;
}

/** The installation linked to a server's build, if there is one. */
export function buildInstanceOf(snapshot: AppSnapshot, build: { server: string; n: number }) {
  return snapshot.instances.find(
    (instance) =>
      instance.serverBuild?.server === build.server && instance.serverBuild.build === build.n,
  );
}

/** A server Play joins: an ad or a server of the catalog. */
export interface PlayTarget {
  /** Tells apart what is played, such as `ad:7` or `monitor:7`. */
  key: string;
  /** What Play joins: `host`, `host:port` or `[IPv6]:port`. */
  address: string;
  /** The server wants a Microsoft sign-in; null when unknown. */
  licensed: boolean | null;
  /** The ad's number, which the run counts; null for a catalog server. */
  ad: string | null;
  /** Counts a press for the statistics; only ads count. */
  count?: (event: AdEvent) => void;
  /** Play goes with this build of the server's mods, in an installation of its own. */
  build?: BuildTarget;
}

/** A vanilla installation of `version`: Play joins servers without mods. */
export function vanillaOf(snapshot: AppSnapshot, version: string) {
  return installationOf(
    snapshot.instances.filter((instance) => instance.loader === null),
    version,
  );
}

type Stage = 'idle' | 'creating' | 'building' | 'preparing' | 'installing' | 'starting';

/**
 * Play of servers, one at a time: installs the chosen version when no vanilla
 * installation of it is ready, then starts the game straight into the server. Kept by
 * the screen, not by a row, so an install started from a row still joins when the row
 * has scrolled or paged away.
 */
export function useServerPlay(snapshot: AppSnapshot) {
  const [target, setTarget] = useState<PlayTarget | null>(null);
  const [version, setVersion] = useState('');
  const [stage, setStage] = useState<Stage>('idle');
  /** The installation being installed, to join once it is ready. */
  const [waiting, setWaiting] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** The run Play started, and for what: that one shows «In game». */
  const [joined, setJoined] = useState<{ key: string; runId: string } | null>(null);
  const requestId = useRef<string | null>(null);
  /** The install was seen running, so its end is its result. */
  const seen = useRef(false);
  /** The install's end is being handled: once. */
  const finishing = useRef(false);
  /** A build waits for the player's word before anything of it is installed. */
  const [consent, setConsent] = useState<{ to: PlayTarget; consent: BuildConsent } | null>(null);

  const join = async (to: PlayTarget, instanceId: string) => {
    setStage('starting');
    requestId.current ??= crypto.randomUUID();
    try {
      const run = await ipc.launchGame(
        instanceId,
        requestId.current,
        to.address,
        to.ad ?? undefined,
        to.key.startsWith('monitor:') ? to.key.slice('monitor:'.length) : undefined,
      );
      requestId.current = null;
      if (run !== null) setJoined({ key: to.key, runId: run.runId });
    } catch (failure) {
      requestId.current = null;
      setError(describeIpcError(failure));
    } finally {
      setStage('idle');
    }
  };

  // Joins once the installation started for it is ready; says so if the
  // install ended without making it ready.
  const waited = waiting === null ? null : snapshot.instances.find((i) => i.id === waiting);
  const installing =
    waiting !== null &&
    (snapshot.activeOperation?.instanceId === waiting ||
      snapshot.queue.some((queued) => queued.instanceId === waiting));
  useEffect(() => {
    if (waiting === null || target === null) return;
    if (installing) {
      seen.current = true;
      return;
    }
    const done = waited?.health === 'ready';
    if ((!done && !seen.current) || finishing.current) return;
    finishing.current = true;
    // After this render: the install's end is news from the core.
    void Promise.resolve().then(() => {
      setWaiting(null);
      if (done) {
        target.count?.('installed');
        void join(target, waiting);
      } else {
        target.count?.('installFailed');
        setStage('idle');
        setError(s.installFailed({ version: gameVersionName(version) }));
      }
    });
    // `join` changes every render; the effect runs on what the install did.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [waiting, installing, waited?.health]);

  const working = stage !== 'idle' || waiting !== null;

  /** Installs the build's installation with the core, then joins once it is ready. */
  const playBuild = async (to: PlayTarget, build: BuildTarget, accept?: string) => {
    try {
      for (let tries = 0; ; tries += 1) {
        setStage(tries === 0 ? 'building' : 'preparing');
        const found = await ipc.monitorBuildInstance(build.server, build.n, accept, build.from);
        if (found.consent !== null) {
          setStage('idle');
          setConsent({ to, consent: found.consent });
          return;
        }
        if (found.instanceId === null) {
          if (!found.preparing || tries >= PREPARE_TRIES) throw new Error(b.preparing);
          await new Promise((done) => setTimeout(done, PREPARE_EVERY_MS));
          continue;
        }
        if (found.ready) {
          await join(to, found.instanceId);
          return;
        }
        setStage('installing');
        seen.current = false;
        finishing.current = false;
        await ipc.installInstance(found.instanceId);
        setWaiting(found.instanceId);
        return;
      }
    } catch (failure) {
      setStage('idle');
      setError(describeIpcError(failure));
    }
  };

  /** Plays `to` in `chosen`; nothing when another Play is under way. */
  const play = async (to: PlayTarget, chosen: string, accept?: string) => {
    if (working) return;
    setTarget(to);
    setVersion(chosen);
    setError(null);
    setConsent(null);
    to.count?.('play');
    if (to.build !== undefined) {
      const linked = buildInstanceOf(snapshot, to.build);
      const player = linked?.profile ?? snapshot.account.defaultProfile;
      if (to.licensed === true && player?.kind !== 'microsoft') {
        setError(s.needsLicense);
        return;
      }
      await playBuild(to, to.build, accept);
      return;
    }
    const instance = vanillaOf(snapshot, chosen);
    // Who would play: the installation's profile, else the default one.
    const player = instance?.profile ?? snapshot.account.defaultProfile;
    // Nothing is downloaded for a server that would turn the player away.
    if (to.licensed === true && player?.kind !== 'microsoft') {
      to.count?.('license');
      setError(s.needsLicense);
      return;
    }
    if (instance?.health === 'ready') {
      await join(to, instance.id);
      return;
    }
    try {
      let id = instance?.id ?? null;
      if (id === null) {
        setStage('creating');
        const created = await ipc.createInstance({
          displayName: t.versionTitle({ version: chosen }),
          versionId: chosen,
          loader: null,
        });
        id = created.id;
      }
      setStage('installing');
      seen.current = false;
      finishing.current = false;
      await ipc.installInstance(id);
      setWaiting(id);
    } catch (failure) {
      to.count?.('installFailed');
      setStage('idle');
      setError(describeIpcError(failure));
    }
  };

  /**
   * Joins `to` from this installation as it is, nothing installed: a server of the
   * game's own list, whose version is not known.
   */
  const playIn = async (to: PlayTarget, instanceId: string): Promise<boolean> => {
    if (working) return false;
    setTarget(to);
    setVersion('');
    setError(null);
    setConsent(null);
    await join(to, instanceId);
    return true;
  };

  const running = snapshot.currentRun !== null;

  /** How Play of `key` in `chosen` looks now. */
  const view = (key: string, chosen: string) => {
    const mine = target?.key === key;
    const busy = mine && working;
    const inGame =
      !busy &&
      joined?.key === key &&
      snapshot.currentRun !== null &&
      snapshot.currentRun.runId === joined.runId;
    const ready = vanillaOf(snapshot, chosen)?.health === 'ready';
    const label =
      busy && stage === 'building'
        ? b.installing
        : busy && stage === 'preparing'
          ? b.preparing
          : busy && stage !== 'starting'
            ? s.installing({ version: gameVersionName(version) })
            : busy
              ? s.starting
              : inGame
                ? s.inGame
                : s.play;
    return {
      /** This one is being installed or started. */
      working: busy,
      /** Play waits: a game runs, or another Play is under way. */
      blocked: running || working,
      inGame,
      label,
      hint: ready
        ? s.installed({ version: gameVersionName(chosen) })
        : s.toDownload({ version: gameVersionName(chosen) }),
      error: mine ? error : null,
    };
  };

  return {
    play,
    playIn,
    view,
    working,
    running,
    idle: stage === 'idle',
    clearError: () => {
      setError(null);
    },
    /** What a build waits for the player to agree to, and for which Play. */
    consent,
    /**
     * The player's answer: no (null), or yes to `accept`, the version of the build `to`
     * shown: that one is installed and joined. The first time the player may pick
     * another build of the server in the same window.
     */
    answer: (to: PlayTarget | null, accept?: string) => {
      setConsent(null);
      if (to !== null && accept !== undefined) void play(to, version, accept);
    },
  };
}

export type ServerPlay = ReturnType<typeof useServerPlay>;
