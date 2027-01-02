import { ErrorLine } from '../components/ErrorLine';
import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { Button } from '../components/Button';
import { Icon, type IconName } from '../components/Icon';
import { LoadingGrid } from '../components/Loading';
import { InstanceTile } from '../components/InstanceTile';
import { PickList } from '../components/PickList';
import a11y from '../components/a11y.module.css';
import { ProgressBar } from '../components/ProgressBar';
import type { ActiveActivity, AppSnapshot, InstanceSummary, ParentalView } from '../lib/contracts';
import { Notice } from '../components/Notice';
import { MoreTimeDialog } from '../features/parental/MoreTimeDialog';
import { againText, minutesText } from '../features/parental/time';
import { progressPercent } from '../lib/format';
import { ipc, isLauncherError } from '../lib/ipc';
import { strings } from '../lib/strings';
import { leaveGuarded } from '../lib/unsaved';
import { useCommand } from '../lib/useCommand';
import { detailSentences, percentTail, stateLine } from '../features/downloads/operationText';
import {
  gamepadBlocked,
  launchAsked,
  noteLaunchAsked,
  useGamepad,
} from '../features/gamepad/gamepad';
import { showCrashSearch } from '../features/instances/crashSearchCard';
import { gameLabel } from '../features/instances/loaderLabel';
import { mainActionOf, type MainAction } from '../features/instances/mainAction';
import { tooBig, useInstallSize } from '../features/space/installSize';
import { openSpaceFor } from '../features/space/spaceStore';
import { PlayAs } from '../features/instances/PlayAs';
import { BarSnow } from '../features/themes/Snow';
import { SoloBarState } from '../features/worlds/Solo';
import { canInvite, soloOf } from '../features/worlds/soloState';
import { useWorldsState } from '../features/worlds/useWorlds';
import { isolate } from '../features/mods/helpers';
import styles from './LaunchBar.module.css';
import type { QuickPlay } from './useQuickPlay';
import { onPhone } from '../features/instances/onPhone';
import { useSideways } from '../lib/phoneScreen';
import { LaunchProgress } from './LaunchProgress';
import { startingRun } from './startView';

/** The bar on a phone's side: at the foot of the screens' column while pictures
 * say it all. With words to say it is the ordinary bar under the page, and the screens
 * take the column whole (`data-side-foot` in App.module.css). */
const barClass = (side: boolean) => [styles.bar, side && styles.side].filter(Boolean).join(' ');

/** What the square button draws when it does not play. */
const ACTION_ICONS: Partial<Record<MainAction['kind'], IconName>> = {
  repair: 'wrench',
  space: 'folder',
  retry: 'refresh',
};

/** A phone: Play is a square icon, so the installation's name keeps the room. */
const phone = onPhone();

/** A request to run an installation's main action in the bar, e.g. from the command palette. */
export interface LaunchRequest {
  instanceId: string;
  /** When it was asked (Date.now()): each request runs once. */
  at: number;
}

/** A request the bar has not reached in this long is dropped (its installation was never chosen). */
const REQUEST_LIFETIME_MS = 15_000;

interface LaunchBarProps {
  snapshot: AppSnapshot;
  /** Opens Installations; left out on Installations itself, where the bar links nowhere. */
  onOpenInstallations?: (() => void) | undefined;
  /**
   * Runs the main action of this installation once it is the chosen one, so its
   * pending state, error and progress show here.
   */
  request?: LaunchRequest | undefined;
  /** With no installation at all: the latest release, offered with Play. */
  latest?: string | null | undefined;
  quickPlay?: QuickPlay | undefined;
  /** Opens the console: a window on a computer, a screen of the main window on a phone. */
  onOpenConsole?: (() => void) | undefined;
}

/**
 * Concept A's launch bar at the foot of every screen: the chosen installation,
 * who plays it, and its main action (Play, Install or Repair). While an install or
 * repair runs it shows that instead (name, phase, bytes, files, a bar and Cancel),
 * unless the chosen installation can still be added to the queue.
 */
export function LaunchBar({
  snapshot,
  onOpenInstallations,
  request,
  latest,
  quickPlay,
  onOpenConsole,
}: LaunchBarProps) {
  // The last request taken, kept here: the chosen bar below remounts with every choice.
  const [handledAt, setHandledAt] = useState<number | null>(null);
  const sideways = useSideways();
  const instance =
    snapshot.instances.find((i) => i.id === snapshot.settings.selectedInstanceId) ?? null;
  if (instance === null) {
    const operation = downloadOf(snapshot);
    if (operation !== null) {
      return <OperationStrip snapshot={snapshot} operation={operation} error={null} />;
    }
    // Nothing installed yet: the latest release, made and installed by Play.
    if (snapshot.instances.length === 0 && latest != null && quickPlay !== undefined) {
      const ts = strings.instances.start;
      const side = sideways && quickPlay.error === null;
      return (
        <section
          className={barClass(side)}
          data-side-foot={side ? '' : undefined}
          aria-label={strings.nav.launchBar}
        >
          {!side && <BarSnow />}
          <div className={styles.chosen}>
            <InstanceTile
              id=""
              size={40}
              look={{ kind: 'art', key: 'grass_block', ground: null }}
            />
            <span className={styles.what}>
              <span className={styles.name}>{ts.latest({ version: latest })}</span>
              <span className={styles.note}>
                {phone ? strings.mods.bringIn.latestRelease : ts.barLatest}
              </span>
            </span>
          </div>
          {quickPlay.error !== null && (
            <ErrorLine className={styles.error}>{quickPlay.error}</ErrorLine>
          )}
          <div className={styles.end}>
            <Button
              variant="primary"
              size="large"
              data-pad-play=""
              aria-disabled={quickPlay.pending || undefined}
              onClick={() => {
                quickPlay.play(latest);
              }}
              className={[styles.launch, phone && styles.playSquare].filter(Boolean).join(' ')}
              aria-label={phone ? ts.play : undefined}
              title={phone ? ts.play : undefined}
            >
              <Icon name="playStep" size={phone ? 22 : 18} className={styles.playIcon} />
              {!phone && ts.play}
            </Button>
          </div>
        </section>
      );
    }
    return (
      <section className={styles.bar} aria-label={strings.nav.launchBar}>
        <BarSnow />
        {/* A phone: the button alone, which says the same. */}
        {!phone && (
          <>
            <span className={styles.emptyTile} aria-hidden="true" />
            <p className={styles.what}>
              <span className={styles.name}>{strings.nav.noInstallation}</span>
            </p>
          </>
        )}
        {onOpenInstallations !== undefined && (
          <Button
            variant="primary"
            className={phone ? styles.alone : undefined}
            onClick={onOpenInstallations}
          >
            {snapshot.instances.length === 0
              ? strings.nav.openInstallations
              : strings.nav.chooseInstallation}
          </Button>
        )}
      </section>
    );
  }
  // Keyed by installation: an error or a pending label never carries over to another one.
  return (
    <ChosenBar
      key={instance.id}
      instance={instance}
      snapshot={snapshot}
      onOpenInstallations={onOpenInstallations}
      onOpenConsole={onOpenConsole}
      request={
        request !== undefined && request.instanceId === instance.id && request.at !== handledAt
          ? request
          : undefined
      }
      onRequestHandled={setHandledAt}
    />
  );
}

function ChosenBar({
  instance,
  snapshot,
  onOpenInstallations,
  onOpenConsole,
  request,
  onRequestHandled,
}: LaunchBarProps & {
  instance: InstanceSummary;
  onRequestHandled: (at: number) => void;
}) {
  const install = useCommand((requestId: string, id: string) => ipc.installInstance(id, requestId));
  const repair = useCommand((requestId: string, id: string) => ipc.repairInstance(id, requestId));
  // The sandbox could not prepare the files: only the player's press starts without it.
  const [sandboxFailed, setSandboxFailed] = useState(false);
  const play = useCommand(async (requestId: string, id: string) => {
    setSandboxFailed(false);
    try {
      return await ipc.launchGame(id, requestId);
    } catch (e) {
      if (isLauncherError(e) && e.safeDetails?.sandbox === 'failed') setSandboxFailed(true);
      // Mods an unfinished crash search turned off are not back: its card has the way.
      if (isLauncherError(e) && e.safeDetails?.crashSearch === 'held') {
        onOpenInstallations?.();
        requestAnimationFrame(showCrashSearch);
      }
      throw e;
    }
  });
  const unsandbox = useCommand((requestId: string, chosen: InstanceSummary) =>
    ipc.updateInstanceSettings(
      {
        instanceId: chosen.id,
        maxHeapMib: chosen.maxHeapMib,
        resolution: chosen.resolution,
        sandbox: false,
      },
      requestId,
    ),
  );
  // Settings edited and not saved yet would not be in the game: Play asks first, as
  // leaving the screen does, and starts once they are saved or dropped.
  const launch = () => {
    leaveGuarded(() => void play.run(instance.id));
  };
  // "Gamepad": once per installation, Play with a gamepad connected asks first.
  const pad = useGamepad();
  const [padAsk, setPadAsk] = useState(false);
  const padOn = useCommand((requestId: string, id: string) =>
    ipc.gamepadOn({ instanceId: id, asked: true }, requestId),
  );
  const sideways = useSideways();
  // "Invite friends" while the game plays its own world.
  const worlds = useWorldsState();
  const offline = snapshot.network === 'offline';
  const health = instance.health;
  const error = unsandbox.error ?? play.error ?? install.error ?? repair.error ?? padOn.error;
  // A disk already too full for this install offers room first.
  const size = useInstallSize(instance.id, health === 'not_installed');
  const main = mainActionOf(instance, snapshot, {
    play: play.pending,
    install: install.pending,
    repair: repair.pending,
    full: tooBig(size),
    fits: size !== null && !tooBig(size),
  });
  // A press of Play: the first one with a gamepad connected asks about it first.
  const pressMain = () => {
    if (
      main.command === 'launch' &&
      pad !== null &&
      instance.gamepad === null &&
      gamepadBlocked(instance) === null &&
      !launchAsked(instance.id)
    ) {
      noteLaunchAsked(instance.id);
      setPadAsk(true);
      return;
    }
    runMain();
  };
  const runMain = () => {
    if (main.command === 'launch') launch();
    else if (main.command === 'install') void install.run(instance.id);
    else if (main.command === 'repair') void repair.run(instance.id);
    else if (main.command === 'space') openSpaceFor(instance, snapshot, size);
  };

  // A request from elsewhere runs once, while it is fresh and the action can run;
  // `taken` also keeps a development double run of effects from running it twice.
  const taken = useRef<number | null>(null);
  useEffect(() => {
    if (request === undefined || taken.current === request.at) return;
    taken.current = request.at;
    onRequestHandled(request.at);
    if (main.enabled && Date.now() - request.at < REQUEST_LIFETIME_MS) runMain();
  });

  // The install or repair that runs, in place of the chosen installation, unless that
  // one offers Add to queue. The hooks above stay: a request is taken (and dropped)
  // now, never run later.
  const operation = downloadOf(snapshot);
  if (
    operation !== null &&
    (operation.instanceId === instance.id ||
      main.kind === 'play' ||
      main.kind === 'busy' ||
      main.kind === 'none')
  ) {
    return <OperationStrip snapshot={snapshot} operation={operation} error={error} />;
  }

  // The game starting, until its window opens.
  const run = snapshot.currentRun;
  if (startingRun(run, instance.id))
    return <LaunchProgress run={run} instance={instance} onOpenConsole={onOpenConsole} />;

  // Parental control: play closed for today or for the night.
  const closed = main.kind === 'play' ? snapshot.parental.closed : null;
  const left = snapshot.parental.leftMinutes;
  const solo = main.kind === 'running' ? soloOf(worlds, instance.id) : null;
  const inWorld = solo !== null && canInvite(solo) ? (solo.world?.name ?? null) : null;
  const withoutSandbox =
    sandboxFailed && main.kind === 'play' && closed === null && instance.sandbox?.on === true;
  const choosesPlayer =
    main.kind === 'play' && closed === null && !withoutSandbox && !padAsk && !padOn.pending;
  const side =
    sideways &&
    error === null &&
    !main.queued &&
    (choosesPlayer || (main.command !== null && main.kind !== 'play'));
  let action: ReactNode = null;
  if (solo !== null && canInvite(solo)) {
    action = (
      <>
        {solo.open === null && (
          <p className={styles.state} role="status">
            {main.label}
          </p>
        )}
        <SoloBarState solo={solo} instance={instance} />
      </>
    );
  } else if (phone && main.kind === 'running' && main.label === strings.install.gameRunning) {
    // On a phone the game is a screen of its own the launcher hides: one press goes back to it.
    action = (
      <Button
        variant="primary"
        size="large"
        className={styles.launch}
        onClick={() => {
          void ipc.phoneBackToGame().catch(() => false);
        }}
      >
        <Icon name="play" size={18} />
        {strings.install.backToGame}
      </Button>
    );
  } else if (main.kind === 'running' || main.kind === 'busy') {
    action = (
      <p className={styles.state} role="status">
        {main.label}
      </p>
    );
  } else if (main.queued && main.kind !== 'play' && main.kind !== 'none') {
    // It waits its turn: a state in place of the button, as while the game runs.
    action = (
      <p
        className={styles.state}
        role="status"
        title={offline ? strings.downloads.waitingForNetwork : strings.downloads.queued}
      >
        {offline ? strings.downloads.waitsShort : strings.downloads.inQueue}
      </p>
    );
  } else if (closed !== null) {
    action = <ClosedForToday closed={closed} />;
  } else if (withoutSandbox) {
    action = (
      <div className={[styles.padAsk, styles.noSandbox].join(' ')}>
        <span className={styles.error} role="alert">
          {error}
        </span>
        <Button
          size="small"
          aria-disabled={unsandbox.pending || undefined}
          aria-busy={unsandbox.pending || undefined}
          onClick={() => {
            if (unsandbox.pending) return;
            void unsandbox.run(instance).then((done) => {
              if (done === undefined) return;
              setSandboxFailed(false);
              launch();
            });
          }}
        >
          {strings.crash.actions.without_sandbox}
        </Button>
        <Button
          size="small"
          aria-disabled={unsandbox.pending || undefined}
          onClick={() => {
            if (unsandbox.pending) return;
            setSandboxFailed(false);
            launch();
          }}
        >
          {strings.bootstrap.retry}
        </Button>
      </div>
    );
  } else if (main.kind === 'play' && (padAsk || padOn.pending)) {
    const g = strings.gamepad;
    action = (
      <div className={styles.padAsk} role="group" aria-label={g.title}>
        <span>
          {g.launchHint}
          {instance.loader === null && ` ${g.launchHintFabric}`}
        </span>
        <Button
          variant="primary"
          size="small"
          aria-busy={padOn.pending || undefined}
          aria-disabled={padOn.pending || undefined}
          onClick={() => {
            if (padOn.pending) return;
            void padOn.run(instance.id).then((done) => {
              setPadAsk(false);
              if (done?.health === 'ready') launch();
            });
          }}
        >
          <Icon name="gamepad" size={16} />
          {padOn.pending ? g.turningOn : g.launchOn}
        </Button>
        <Button
          size="small"
          aria-disabled={padOn.pending || undefined}
          onClick={() => {
            if (padOn.pending) return;
            setPadAsk(false);
            launch();
          }}
        >
          {g.launchSkip}
        </Button>
      </div>
    );
  } else if (main.kind === 'play') {
    // While the launch is asked: the crafting grid and «Starting…», and a second press does
    // nothing; the focus stays on the button.
    const starting = play.pending;
    const name = starting ? strings.nav.starting : main.label;
    action = (
      <Button
        variant="primary"
        size="large"
        data-pad-play=""
        disabled={!main.enabled && !starting}
        aria-disabled={starting || undefined}
        aria-busy={starting || undefined}
        onClick={starting ? undefined : pressMain}
        className={[styles.launch, phone && styles.playSquare].filter(Boolean).join(' ')}
        aria-label={phone ? name : undefined}
        title={phone ? name : undefined}
      >
        {starting ? (
          <LoadingGrid />
        ) : (
          <Icon name="playStep" size={phone ? 22 : 18} className={styles.playIcon} />
        )}
        {!phone && name}
      </Button>
    );
  } else if (main.kind !== 'none') {
    action = (
      <Button
        variant="primary"
        size="large"
        data-pad-play=""
        disabled={!main.enabled}
        onClick={pressMain}
        className={[styles.launch, side && styles.playSquare].filter(Boolean).join(' ')}
        aria-label={side || (phone && main.kind === 'queue') ? main.label : undefined}
        title={side ? main.label : undefined}
      >
        {side ? (
          <Icon name={ACTION_ICONS[main.kind] ?? 'downloads'} size={22} />
        ) : phone && main.kind === 'queue' ? (
          strings.downloads.toQueue
        ) : phone && main.label === strings.install.retry ? (
          strings.bootstrap.retry
        ) : (
          main.label
        )}
      </Button>
    );
  }

  const chosen = (
    <>
      <InstanceTile id={instance.id} size={40} />
      <span className={styles.what}>
        <span className={styles.name}>{instance.displayName}</span>
        <span className={styles.note}>
          {inWorld !== null ? (
            strings.worlds.solo.inWorld({ world: isolate(inWorld) })
          ) : (
            <>
              <bdi>{gameLabel(instance)}</bdi>
              {/* On a phone the button beside it says what is needed. */}
              {health !== 'ready' && !phone && <> · {strings.instances.health[health]}</>}
              {closed === null && left !== null && left <= LEFT_SHOWN && (
                <> · {strings.parental.left({ time: minutesText(left) })}</>
              )}
            </>
          )}
        </span>
      </span>
    </>
  );

  return (
    <section
      className={barClass(side)}
      data-side-foot={side ? '' : undefined}
      aria-label={strings.nav.launchBar}
    >
      {!side && <BarSnow />}
      {side ? (
        <PickInstallation snapshot={snapshot} instance={instance} />
      ) : onOpenInstallations !== undefined ? (
        <button
          type="button"
          className={styles.chosen}
          aria-label={`${strings.nav.openInstallations}: ${instance.displayName}, ${gameLabel(instance)} · ${strings.instances.health[health]}`}
          title={strings.nav.openInstallations}
          onClick={onOpenInstallations}
        >
          {chosen}
        </button>
      ) : (
        <div className={styles.chosen}>{chosen}</div>
      )}
      {error !== null && !withoutSandbox && <ErrorLine className={styles.error}>{error}</ErrorLine>}
      <div className={[styles.end, choosesPlayer && styles.withPlayer].filter(Boolean).join(' ')}>
        {choosesPlayer && (
          <PlayAs
            instance={instance}
            account={snapshot.account}
            compact
            label={strings.accounts.playAs}
          />
        )}
        {action}
      </div>
    </section>
  );
}

/** A phone on its side: which installation Play starts, chosen where Play is. */
function PickInstallation({
  snapshot,
  instance,
}: {
  snapshot: AppSnapshot;
  instance: InstanceSummary;
}) {
  const labelId = useId();
  return (
    <div className={styles.pick}>
      <span id={labelId} className={a11y.visuallyHidden}>
        {strings.nav.openInstallations}
      </span>
      <PickList
        labelledBy={labelId}
        className={styles.pickButton}
        value={instance.id}
        options={snapshot.instances.map((item) => ({
          value: item.id,
          text: `${item.displayName}, ${gameLabel(item)}`,
          face: <InstanceTile id={item.id} size={32} />,
          label: (
            <span className={styles.pickRow}>
              <InstanceTile id={item.id} size={32} />
              <span>
                <strong>{item.displayName}</strong>
                <small>{gameLabel(item)}</small>
              </span>
            </span>
          ),
        }))}
        onChange={(id) => {
          void ipc.setAppSettings({ selectedInstanceId: id }).catch(() => undefined);
        }}
      />
    </div>
  );
}

/** Minutes left today the bar says, from this many on. */
const LEFT_SHOWN = 30;

/** "That's all for today" in place of Play, and "More time" for a parent. */
function ClosedForToday({ closed }: { closed: NonNullable<ParentalView['closed']> }) {
  const t = strings.parental;
  const [asking, setAsking] = useState(false);
  const [triesLeft, setTriesLeft] = useState<number | null>(null);
  const more = useCommand((requestId: string, minutes: 15 | 30 | 60, pin: string) =>
    ipc.parentalMoreTime({ minutes, pin }, requestId),
  );
  return (
    <div className={styles.closed} role="status">
      <span className={styles.closedText}>
        <strong>{closed.reason === 'bedtime' ? t.closedBedtime : t.closedLimit}</strong>
        <span className={styles.note}>{againText(closed.until)}</span>
      </span>
      <Button
        size="large"
        onClick={() => {
          setAsking(true);
        }}
      >
        <Icon name="clock" size={18} />
        {t.moreTime}
      </Button>
      {asking && (
        <MoreTimeDialog
          pending={more.pending}
          error={
            more.error !== null ? (
              <Notice tone="danger">{more.error}</Notice>
            ) : triesLeft !== null ? (
              <Notice tone="danger">{t.wrong({ left: triesLeft })}</Notice>
            ) : null
          }
          onClose={() => {
            setAsking(false);
            setTriesLeft(null);
          }}
          onGive={(minutes, pin) => {
            void more.run(minutes, pin).then((answer) => {
              if (answer === undefined) return;
              if (!answer.ok) {
                setTriesLeft(answer.triesLeft);
                return;
              }
              setAsking(false);
            });
          }}
        />
      )}
    </div>
  );
}

/** The install or repair that runs, if one does. */
function downloadOf(snapshot: AppSnapshot): ActiveActivity | null {
  const active = snapshot.activeOperation;
  return active !== null && (active.kind === 'install' || active.kind === 'repair') ? active : null;
}

/** An install or repair in progress: name, phase, bytes, files, a bar and Cancel. */
function OperationStrip({
  snapshot,
  operation,
  error,
}: {
  snapshot: AppSnapshot;
  operation: ActiveActivity;
  /** What the chosen installation's last command answered. */
  error: string | null;
}) {
  const cancel = useCommand((requestId: string, id: string) => ipc.cancelOperation(id, requestId));
  const progress =
    snapshot.operationProgress?.operationId === operation.operationId
      ? snapshot.operationProgress
      : null;
  const running = snapshot.instances.find((i) => i.id === operation.instanceId);
  const cancelling = progress?.phase === 'cancel_requested';
  const problem = cancel.error ?? error;
  const side = useSideways() && problem === null;
  const compact = phone && !side;
  const percent = percentTail(progress).replace(/^[\s,،、·]+/, '');
  const name = (
    <span className={styles.name} dir="auto">
      {running?.displayName ?? strings.downloads.unknown}
    </span>
  );
  return (
    <section
      className={[barClass(side), compact && styles.compact].filter(Boolean).join(' ')}
      data-side-foot={side ? '' : undefined}
      aria-label={strings.nav.launchBar}
    >
      {!side && <BarSnow />}
      {running === undefined ? (
        <span className={styles.emptyTile} aria-hidden="true" />
      ) : (
        <InstanceTile id={running.id} size={40} />
      )}
      <div className={styles.operation}>
        <p className={styles.line}>
          {/* An upright phone: what runs, then where, then the percent; the step and the
              numbers are in Downloads. */}
          {!compact && name}
          <span className={styles.phase}>
            {/* Read out when the phase changes, not with every percent. */}
            <span role="status">
              {!compact
                ? stateLine(operation.kind, progress)
                : cancelling
                  ? strings.install.cancelling
                  : strings.downloads.operation({ kind: operation.kind })}
            </span>
            {side ? <b>{percent}</b> : !compact && percentTail(progress)}
          </span>
          {compact ? (
            <>
              {name}
              <span className={styles.percent}>{percent}</span>
            </>
          ) : (
            <span className={styles.details}>{detailSentences(progress)[0]}</span>
          )}
        </p>
        <ProgressBar
          value={progressPercent(progress)}
          label={strings.downloads.progress}
          className={styles.progress}
        />
      </div>
      {problem !== null && (
        <p
          className={[styles.error, styles.stripError].filter(Boolean).join(' ')}
          role="alert"
          title={problem}
        >
          {problem}
        </p>
      )}
      <div className={styles.end}>
        {snapshot.queue.length > 0 && (
          <p className={styles.queue}>
            {strings.downloads.queue({ count: snapshot.queue.length })}
          </p>
        )}
        <Button
          variant="secondary"
          className={compact ? styles.playSquare : undefined}
          aria-label={compact ? strings.install.cancel : undefined}
          title={compact ? strings.install.cancel : undefined}
          aria-disabled={cancel.pending || cancelling || undefined}
          onClick={() => {
            if (!cancel.pending && !cancelling) void cancel.run(operation.operationId);
          }}
        >
          {compact ? (
            <Icon name="x" size={18} />
          ) : cancelling ? (
            strings.install.cancelling
          ) : (
            strings.install.cancel
          )}
        </Button>
      </div>
    </section>
  );
}
