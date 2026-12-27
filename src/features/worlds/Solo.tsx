// "Invite friends to a single-player world": the player's own single-player game opened
// for friends while they play it. The button sits in the launch bar and on a band on top
// of the Worlds tab; the window is the one that shares servers and mods.

import { useCallback, useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Tag } from '../../components/Tag';
import btn from '../../components/Button.module.css';
import { Dot } from '../../components/StateDot';
import type { InstanceSummary, WorldsSolo, WorldsState } from '../../lib/contracts';
import { blockedByHarmful, blockedByMods, canInvite, phoneLimit, phoneTooWeak } from './soloState';
import { ipc, worldsProblemOf } from '../../lib/ipc';
import { language, numberLocale, strings } from '../../lib/strings';
import { sitePageUrl } from '../../lib/sitePage';
import { ShareWithFriends } from '../friends/ShareWithFriends';
import { worldCallBody, worldInviteBody } from '../friends/worldInvite';
import { isolate } from '../mods/helpers';
import { failedText, worldsErrorText } from './useWorlds';
import { WorldIconFallback } from './WorldIconFallback';
import styles from './Solo.module.css';
import ws from './Worlds.module.css';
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
  label?: string;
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
 * be (the launcher mod is off).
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
  const started = useCallback(() => {
    setAsked(false);
  }, []);
  if (solo === null) return null;
  const instance = instances.find((i) => i.id === solo.instanceId);
  if (instance === undefined) return null;
  const failed = solo.failed !== null && !solo.opening && solo.open === null && (
    <div className={ws.bandWide}>
      <p className={ws.bandHint} role="alert">
        {failedText(solo.failed)}
      </p>
    </div>
  );

  if (solo.reach === 'mod_off') {
    const done = turnedOn === instance.id || instance.launcherSkins;
    return (
      <section className={[ws.band, ws.bandWarning].join(' ')} aria-label={t.offTitle}>
        <div className={ws.bandRow}>
          <WorldIconFallback className={styles.bandIcon} />
          <div className={ws.bandText}>
            <p className={ws.bandTitle}>{t.offTitle}</p>
            <p className={ws.bandHint} role="status">
              {done ? t.turnedOn : t.offHint}
            </p>
          </div>
          {!done && (
            <div className={ws.bandActions}>
              <Button
                size="small"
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
            </div>
          )}
        </div>
      </section>
    );
  }

  if (phoneTooWeak(solo) && solo.open === null) {
    return (
      <section className={[ws.band, ws.bandWarning].join(' ')} aria-label={t.phoneWeakTitle}>
        <div className={ws.bandRow}>
          <WorldIconFallback className={styles.bandIcon} />
          <div className={ws.bandText}>
            <p className={ws.bandTitle}>{t.phoneWeakTitle}</p>
            <p className={ws.bandHint}>{t.phoneWeakHint}</p>
          </div>
        </div>
      </section>
    );
  }

  if (blockedByHarmful(solo)) {
    return (
      <section className={[ws.band, ws.bandWarning].join(' ')} aria-label={t.harmfulTitle}>
        <div className={ws.bandRow}>
          <WorldIconFallback className={styles.bandIcon} />
          <div className={ws.bandText}>
            <p className={ws.bandTitle}>{t.harmfulTitle}</p>
            <p className={ws.bandHint}>{t.harmfulHint}</p>
            <ul className={ws.chipList}>
              {(solo.harmfulMods ?? []).map((name, index) => (
                <li key={`${String(index)}:${name}`}>
                  <Tag tone="outline">
                    <bdi>{name}</bdi>
                  </Tag>
                </li>
              ))}
            </ul>
          </div>
          <div className={ws.bandActions}>
            <Button
              size="small"
              onClick={() => {
                void ipc.openInstanceFolder(instance.id, undefined, 'mods').catch(() => undefined);
              }}
            >
              <Icon name="folder" size={16} />
              {t.showFiles}
            </Button>
          </div>
        </div>
      </section>
    );
  }

  if (blockedByMods(solo)) {
    return (
      <section className={[ws.band, ws.bandWarning].join(' ')} aria-label={t.modsTitle}>
        <div className={ws.bandRow}>
          <WorldIconFallback className={styles.bandIcon} />
          <div className={ws.bandText}>
            <p className={ws.bandTitle}>{t.modsTitle}</p>
            <p className={ws.bandHint}>{t.modsHint}</p>
            <ul className={ws.chipList}>
              {solo.notInCatalog.map((name, index) => (
                <li key={`${String(index)}:${name}`}>
                  <Tag tone="outline">
                    <bdi>{name}</bdi>
                  </Tag>
                </li>
              ))}
            </ul>
          </div>
          <div className={ws.bandActions}>
            <SoloInvite
              solo={solo}
              instance={instance}
              primary={false}
              manualMods
              label={t.openAnyway}
            />
            <Button
              size="small"
              onClick={() => {
                void ipc.openInstanceFolder(instance.id, undefined, 'mods').catch(() => undefined);
              }}
            >
              <Icon name="folder" size={16} />
              {t.showFiles}
            </Button>
          </div>
        </div>
      </section>
    );
  }
  if (!canInvite(solo)) return null;
  const open = solo.open;
  const world = isolate(solo.world?.name ?? open?.folder ?? '');
  const limit = phoneLimit(solo);
  if (open !== null) {
    return (
      <section className={[ws.band, ws.bandSuccess].join(' ')} aria-label={t.tag}>
        <div className={ws.bandRow}>
          <WorldIconFallback className={styles.bandIcon} />
          <div className={ws.bandText}>
            <p className={ws.bandTitle}>{t.sharedTitle({ world })}</p>
            <p className={ws.bandHint} role="status">
              {t.players({ count: open.players.length, names: open.players.join(', ') })}
            </p>
            {open.backupAt !== null && (
              <p className={ws.bandHint}>{t.copy({ time: clock(open.backupAt) })}</p>
            )}
          </div>
          <div className={ws.bandActions}>
            <SoloInvite
              solo={solo}
              instance={instance}
              primary={false}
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
          </div>
        </div>
      </section>
    );
  }
  return (
    <section className={ws.band} aria-label={t.tag}>
      <div className={ws.bandRow}>
        <WorldIconFallback className={styles.bandIcon} />
        <div className={ws.bandText}>
          <p className={ws.bandTitle}>{t.youIn({ world })}</p>
          <p className={ws.bandHint} role="status">
            {solo.opening ? t.opening : t.meta({ version: gameVersionName(instance.versionId) })}
          </p>
          {limit !== null && <p className={ws.bandHint}>{t.phoneLimit({ count: limit })}</p>}
        </div>
        <div className={ws.bandActions}>
          <SoloInvite
            solo={solo}
            instance={instance}
            primary
            startOpen={asked}
            onStarted={started}
          />
        </div>
        {failed}
      </div>
    </section>
  );
}
