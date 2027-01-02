// "Invite friends to a single-player world": the player's own single-player game opened
// for friends while they play it. The button sits in the launch bar and on a band on top
// of the Worlds tab; the window is the one that shares servers and mods.

import { useCallback, useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import btn from '../../components/Button.module.css';
import { Dot } from '../../components/StateDot';
import type { InstanceSummary, WorldsSolo, WorldsState } from '../../lib/contracts';
import { blockedByHarmful, blockedByMods, canInvite, phoneLimit, phoneTooWeak } from './soloState';
import { ipc, worldsProblemOf } from '../../lib/ipc';
import { language, numberLocale, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { sitePageUrl } from '../../lib/sitePage';
import { ShareWithFriends } from '../friends/ShareWithFriends';
import { worldCallBody, worldInviteBody } from '../friends/worldInvite';
import { isolate } from '../mods/helpers';
import { failedText, worldsErrorText } from './useWorlds';
import { WorldIconFallback } from './WorldIconFallback';
import styles from './Solo.module.css';
import { BandPicture, BandRow, StateBand } from './StateBand';
import { ModNames } from './MissingMods';
import { modOfJar, showMods } from './modOfJar';
import { gameVersionName } from '../../lib/format';

/** The site's page for friends without the launcher. */
function downloadUrl(): string {
  return sitePageUrl(language(), 'download');
}

/** The most uses an invite has, as the service allows. */
const MAX_INVITE_USES = 10;

/**
 * Opens the world for friends (once) and makes a code for the chat's readers: one
 * friend, or everyone in a group, up to what the service allows. A friend who is in the
 * room already is called into it without a code.
 */
async function inviteBody(readers: number, manualMods = false, friend?: string): Promise<string> {
  const room = await ipc.worldsSoloOpen(manualMods);
  if (friend !== undefined) {
    const { members } = await ipc.worldsRoom(room);
    if (members.some((m) => m.account === friend && m.state === 'active'))
      return worldCallBody(room);
  }
  const uses = Math.min(MAX_INVITE_USES, Math.max(1, Math.floor(readers)));
  const made = await ipc.worldsInvite(room, 24, uses);
  return worldInviteBody(made.code);
}

/** "Invite friends": the window that sends the invite into a friend's or a group's chat. */
export function SoloInvite({
  solo,
  instance,
  primary,
  manualMods = false,
  label,
  startOpen = false,
  onStarted,
}: {
  solo: WorldsSolo;
  instance: InstanceSummary;
  primary: boolean;
  /** Open with uncatalogued mods without publishing a room pack; friends bring their own. */
  manualMods?: boolean;
  label?: string | undefined;
  /** The window is open from the start: the game's own menu asked for it. */
  startOpen?: boolean;
  /** It opened that way, once. */
  onStarted?: () => void;
}) {
  const t = strings.worlds.solo;
  useEffect(() => {
    if (startOpen) onStarted?.();
  }, [startOpen, onStarted]);
  const name = solo.world?.name ?? solo.open?.folder ?? instance.displayName;
  return (
    <ShareWithFriends
      labelled
      startOpen={startOpen}
      className={[btn.button, primary ? btn.primary : btn.secondary, btn.small, styles.invite].join(
        ' ',
      )}
      share={{
        body: (readers, friend) => inviteBody(readers, manualMods, friend),
        failedWhy: (error) =>
          worldsProblemOf(error) === 'limit' ? t.tooManyInvites : worldsErrorText(error),
        url: downloadUrl(),
        name,
        detail: `Minecraft ${gameVersionName(instance.versionId)}`,
        detailLtr: false,
        icon: <WorldIconFallback className={styles.shareIcon} />,
        words: {
          ...strings.servers.share,
          button: label ?? t.invite,
          title: t.shareTitle,
          lead: t.shareLead,
          signedOut: t.signedOut,
          noFriends: t.noFriends,
          noLauncherHint: t.noLauncherHint,
        },
      }}
    />
  );
}

/** In the launch bar while the game plays its own world: open or not, and the button. */
export function SoloBarState({ solo, instance }: { solo: WorldsSolo; instance: InstanceSummary }) {
  const t = strings.worlds.solo;
  if (!canInvite(solo)) return null;
  if (solo.open !== null) {
    return (
      <>
        <span className={styles.barState} role="status">
          <Dot tone="success" />
          {t.openState({ count: solo.open.players.length })}
        </span>
        <SoloInvite solo={solo} instance={instance} primary={false} />
      </>
    );
  }
  return <SoloInvite solo={solo} instance={instance} primary />;
}

function clock(ms: number): string {
  return new Date(ms).toLocaleTimeString(numberLocale(), { hour: '2-digit', minute: '2-digit' });
}

/**
 * The band on top of the Worlds tab while the game of an installation plays: the world
 * it plays and the button; open for friends with who came and Close; or why it cannot
 * be (the launcher mod is off, mods friends could not install, a weak phone).
 */
export function SoloBand({
  state,
  instances,
  inviteAsked = false,
}: {
  state: WorldsState;
  instances: readonly InstanceSummary[];
  /** The game's own menu asked for "Invite friends": its window opens once. */
  inviteAsked?: boolean;
}) {
  const t = strings.worlds.solo;
  const solo = state.solo ?? null;
  const [closing, setClosing] = useState(false);
  const [turnedOn, setTurnedOn] = useState<string | null>(null);
  const [turning, setTurning] = useState(false);
  const [asked, setAsked] = useState(inviteAsked);
  /** The world "Open anyway" was chosen for while the mods are looked for: its button and
   * window. */
  const [anywayFor, setAnywayFor] = useState<string | null>(null);
  const pass = useCommand(() => ipc.worldsPassMods(null));
  const started = useCallback(() => {
    setAsked(false);
  }, []);
  if (solo === null) return null;
  const instance = instances.find((i) => i.id === solo.instanceId);
  if (instance === undefined) return null;
  const here = `${solo.instanceId}/${solo.world?.folder ?? ''}`;
  const anyway = anywayFor === here;
  const picture = <BandPicture room={null} />;
  const files = {
    kind: 'item' as const,
    key: 'files',
    label: t.showFiles,
    onSelect: () => {
      showMods(instance.id);
    },
  };

  if (solo.reach === 'mod_off') {
    const done =
      turnedOn === instance.id || (instance.launcherSkins && instance.skinsAway !== true);
    return (
      <StateBand label={t.offTitle}>
        <BandRow
          picture={picture}
          title={t.offTitle}
          hint={done ? t.turnedOn : t.offHint}
          actions={
            done ? undefined : (
              <Button
                size="small"
                variant="primary"
                aria-disabled={turning || undefined}
                onClick={() => {
                  if (turning) return;
                  setTurning(true);
                  ipc
                    .updateInstanceSettings({
                      instanceId: instance.id,
                      maxHeapMib: instance.maxHeapMib,
                      resolution: instance.resolution,
                      launcherSkins: true,
                    })
                    .then(() => {
                      setTurnedOn(instance.id);
                    })
                    .catch(() => undefined)
                    .finally(() => {
                      setTurning(false);
                    });
                }}
              >
                {t.turnOn}
              </Button>
            )
          }
        />
      </StateBand>
    );
  }

  if (phoneTooWeak(solo) && solo.open === null) {
    return (
      <StateBand label={t.phoneWeakTitle}>
        <BandRow
          picture={picture}
          warn
          title={t.phoneWeakTitle}
          tip={t.phoneWeakHint}
          hint={t.phoneWeakShort}
        />
      </StateBand>
    );
  }

  if (blockedByHarmful(solo)) {
    const bad = (solo.harmfulMods ?? []).map((name) => ({
      name,
      state: 'not_found' as const,
      passed: false,
    }));
    const only = bad.length === 1 ? bad[0] : undefined;
    const title =
      only === undefined
        ? t.harmfulMany({ count: bad.length })
        : t.harmfulOne({ mod: isolate(modOfJar(only.name)) });
    return (
      <StateBand label={title}>
        <BandRow
          picture={picture}
          warn
          title={title}
          hint={
            <>
              {only === undefined && (
                <>
                  <ModNames mods={bad} instanceId={instance.id} states={false} />
                  <br />
                </>
              )}
              {t.harmfulRemove({ count: bad.length })}
            </>
          }
          facts={only === undefined ? null : isolate(only.name)}
          actions={
            <Button size="small" onClick={files.onSelect}>
              <Icon name="folder" size={16} />
              {t.showFiles}
            </Button>
          }
        />
      </StateBand>
    );
  }

  if (blockedByMods(solo)) {
    const mods = solo.missingMods;
    const only = mods.length === 1 ? mods[0] : undefined;
    const mod = only === undefined ? '' : isolate(modOfJar(only.name));
    const names = <ModNames mods={mods} instanceId={instance.id} />;
    const invite = (startOpen: boolean) => (
      <SoloInvite
        solo={solo}
        instance={instance}
        primary={false}
        manualMods
        label={t.openAnyway}
        startOpen={startOpen}
      />
    );
    const openAnyway = anyway
      ? []
      : [
          {
            kind: 'item' as const,
            key: 'anyway',
            label: t.openAnyway,
            onSelect: () => {
              setAnywayFor(here);
            },
          },
        ];
    // Some are still on their way: the others wait with them.
    if (mods.some((m) => m.state === 'searching' || m.state === 'checking')) {
      const ready = mods.filter((m) => m.state === 'ready').length;
      const title =
        only === undefined
          ? t.waitMany({ ready, total: mods.length })
          : only.passed
            ? t.checkOne({ mod })
            : t.waitOne({ mod });
      return (
        <StateBand label={title}>
          <BandRow
            picture={picture}
            title={title}
            hint={only === undefined ? names : t.waitHint}
            progress={only === undefined ? { value: ready, max: mods.length } : { value: null }}
            actions={anyway ? invite(true) : undefined}
            more={[...openAnyway, files]}
          />
        </StateBand>
      );
    }
    const refused = mods.filter((m) => m.state === 'refused');
    if (refused.length > 0) {
      const bad = refused.length === 1 ? refused[0] : undefined;
      const title =
        bad === undefined
          ? t.refusedMany({ count: refused.length })
          : t.refusedOne({ mod: isolate(modOfJar(bad.name)) });
      return (
        <StateBand label={title}>
          <BandRow
            picture={picture}
            warn
            title={title}
            hint={
              <>
                {bad === undefined && (
                  <>
                    <ModNames mods={refused} instanceId={instance.id} />
                    <br />
                  </>
                )}
                {t.harmfulRemove({ count: refused.length })}
              </>
            }
            actions={
              anyway ? (
                invite(true)
              ) : (
                <Button size="small" onClick={files.onSelect}>
                  <Icon name="folder" size={16} />
                  {t.showFiles}
                </Button>
              )
            }
            more={openAnyway}
          />
        </StateBand>
      );
    }
    const allLost = mods.filter((m) => m.state === 'not_found');
    const toPass = allLost.filter((m) => !m.passed);
    // Those the catalog does not take, once passed, friends install themselves.
    const offered = toPass.length > 0;
    const lost = offered ? toPass : allLost;
    const lostOne = lost.length === 1 ? lost[0] : undefined;
    const title =
      lostOne === undefined
        ? t.missingMany({ count: lost.length })
        : t.missingOne({ mod: isolate(modOfJar(lostOne.name)) });
    return (
      <StateBand label={title}>
        <BandRow
          picture={picture}
          warn
          title={title}
          hint={
            <>
              {lostOne === undefined && (
                <>
                  <ModNames mods={lost} instanceId={instance.id} />
                  <br />
                </>
              )}
              {pass.error ??
                (offered
                  ? t.passHint({ count: lost.length })
                  : t.missingHint({ count: lost.length }))}
            </>
          }
          actions={
            anyway || !offered ? (
              invite(anyway)
            ) : (
              <Button
                size="small"
                aria-disabled={pass.pending || undefined}
                onClick={() => {
                  if (!pass.pending) void pass.run();
                }}
              >
                {strings.worlds.waiting.pass({ count: lost.length })}
              </Button>
            )
          }
          more={[...(offered ? openAnyway : []), files]}
        />
      </StateBand>
    );
  }
  if (!canInvite(solo)) return null;
  const open = solo.open;
  const world = isolate(solo.world?.name ?? open?.folder ?? '');
  const limit = phoneLimit(solo);
  if (open !== null) {
    return (
      <StateBand label={t.tag}>
        <BandRow
          picture={picture}
          title={t.sharedTitle({ world })}
          hint={t.players({ count: open.players.length, names: open.players.join(', ') })}
          facts={open.backupAt === null ? null : t.copy({ time: clock(open.backupAt) })}
          actions={
            <>
              <SoloInvite
                solo={solo}
                instance={instance}
                primary
                startOpen={asked}
                onStarted={started}
              />
              <Button
                size="small"
                aria-disabled={closing || undefined}
                onClick={() => {
                  if (closing) return;
                  setClosing(true);
                  void ipc
                    .worldsSoloClose()
                    .catch(() => undefined)
                    .finally(() => {
                      setClosing(false);
                    });
                }}
              >
                {t.close}
              </Button>
            </>
          }
        />
      </StateBand>
    );
  }
  const failed = !solo.opening && solo.failed !== null ? failedText(solo.failed) : null;
  return (
    <StateBand label={t.tag}>
      <BandRow
        picture={picture}
        warn={failed !== null}
        title={failed === null ? t.youIn({ world }) : t.failedTitle}
        tip={limit === null ? undefined : t.phoneLimit({ count: limit })}
        hint={
          solo.opening
            ? t.opening
            : (failed ?? t.meta({ version: gameVersionName(instance.versionId) }))
        }
        alert={failed !== null}
        progress={solo.opening ? { value: null } : undefined}
        // Its window stays while the world opens: the press there waits for it.
        actions={
          <SoloInvite
            solo={solo}
            instance={instance}
            primary
            label={failed === null ? undefined : t.again}
            startOpen={asked}
            onStarted={started}
          />
        }
      />
    </StateBand>
  );
}
