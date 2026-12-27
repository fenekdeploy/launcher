import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Dialog } from '../../components/Dialog';
import { Field } from '../../components/Field';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Segmented } from '../../components/Segmented';
import { Switch } from '../../components/Switch';
import forms from '../../components/forms.module.css';
import { leaveGuarded, useUnsaved } from '../../lib/unsaved';
import type {
  LocalWorld,
  SandboxSupport,
  WorldsCommandsMode,
  WorldsConsoleLine,
  WorldsDifficulty,
  WorldsGameMode,
  WorldsMember,
  WorldsRoom,
  WorldsSettingsChange,
  WorldsState,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { hintSeen, markHint } from '../../lib/onboarding';
import { SandboxIntro } from '../sandbox/SandboxIntro';
import { strings } from '../../lib/strings';
import { onPhone } from '../instances/onPhone';
import { isolate } from '../mods/helpers';
import { RoomIconDialog, RoomTile } from './RoomIcon';
import { worldsErrorText } from './useWorlds';
import styles from './Worlds.module.css';

const t = strings.worlds;
const m = strings.worlds.manage;

const MODES: WorldsGameMode[] = ['survival', 'creative', 'adventure'];
const DIFFICULTIES: WorldsDifficulty[] = ['peaceful', 'easy', 'normal', 'hard'];
const COMMANDS_MODES: WorldsCommandsMode[] = ['off', 'owner', 'friends'];
/** Up to the core's 20-player limit; a world made before keeps its own count too. */
const PLAYER_COUNTS = [2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 15, 20];
const DEFAULT_VIEW_DISTANCE = 10;
const VIEW_DISTANCES = [4, 6, 8, 10, 12, 14, 16];
const DEFAULT_SIM_DISTANCE = 10;
const SIM_DISTANCES = [4, 6, 8, 10, 12];
/** The console asks for new lines this often while it is open. */
const CONSOLE_EVERY_MS = 1000;
/** Lines the console shows at most, as the core keeps. */
const CONSOLE_KEPT = 500;

type Open = 'name' | 'icon' | 'server' | 'console' | 'delete' | null;

interface Props {
  room: WorldsRoom;
  /** The room's world when this computer keeps it (the owner's). */
  world: LocalWorld | null;
  state: WorldsState;
  /** The room's members, to choose friends with commands from; null while loading. */
  members: WorldsMember[] | null;
  /** The room's name or description changed. */
  onChanged: () => void;
  onLocal: (world: LocalWorld) => void;
  /** The room is gone. */
  onDeleted: () => void;
  /** Opens the host handoff dialog (desktop owners of a stopped world room). */
  onHandoff?: (() => void) | undefined;
}

/**
 * What a room's managers and owner can do with it besides members and invites: its
 * name and description; for the owner on the computer that keeps the world, the
 * server's settings, its console while it runs and the world's folder; and deleting
 * the room.
 */
export function RoomManage({
  room,
  world,
  state,
  members,
  onChanged,
  onLocal,
  onDeleted,
  onHandoff,
}: Props) {
  const [open, setOpen] = useState<Open>(null);
  const [error, setError] = useState<string | null>(null);
  const owner = room.role === 'owner';
  const hosted =
    state.hosting !== null && state.hosting.room === room.id && state.hosting.ended === null;
  const handoffActive =
    room.handoff != null ||
    (state.handoff != null && state.handoff.phase !== 'done' && state.handoff.phase !== 'failed');
  const close = () => {
    setOpen(null);
  };
  const settings = world?.settings;

  return (
    <Panel title={m.title} icon={<Icon name="sliders" size={18} />} level={3}>
      <ul className={styles.manage}>
        <li className={styles.manageRow}>
          <span className={styles.manageText}>
            <span className={styles.manageHead}>
              <span className={styles.manageTitle}>{m.nameTitle}</span>
              <HelpTip label={m.nameTitle}>{m.nameHint}</HelpTip>
            </span>
          </span>
          <Button
            size="small"
            aria-label={m.editName}
            onClick={() => {
              setOpen('name');
            }}
          >
            {m.edit}
          </Button>
        </li>
        <li className={styles.manageRow}>
          <RoomTile room={room} size={32} />
          <span className={styles.manageText}>
            <span className={styles.manageHead}>
              <span className={styles.manageTitle}>{m.iconTitle}</span>
              <HelpTip label={m.iconTitle}>{m.iconHint}</HelpTip>
            </span>
          </span>
          <Button
            size="small"
            aria-label={m.editIcon}
            onClick={() => {
              setOpen('icon');
            }}
          >
            {m.edit}
          </Button>
        </li>
        {owner && world !== null && settings !== undefined && (
          <>
            <li className={styles.manageRow}>
              <span className={styles.manageText}>
                <span className={styles.manageTitle}>{m.serverTitle}</span>
                <span className={styles.panelHint}>
                  {[
                    t.form.modes[settings.gameMode],
                    t.form.difficulties[settings.difficulty],
                    settings.pvp ? m.pvpOn : m.pvpOff,
                    m.most({ count: settings.maxPlayers }),
                  ].join(' · ')}
                </span>
              </span>
              <Button
                size="small"
                aria-label={m.editServer}
                onClick={() => {
                  setOpen('server');
                }}
              >
                {m.edit}
              </Button>
            </li>
            <li className={styles.manageRow}>
              <KeepOpen world={world} onSaved={onLocal} onError={setError} />
            </li>
            {world.sandboxSupport !== null && (
              <li className={styles.manageRow}>
                <WorldSandbox
                  world={world}
                  support={world.sandboxSupport}
                  onSaved={onLocal}
                  onError={setError}
                />
              </li>
            )}
            <li className={styles.manageBlock}>
              <GameCommands world={world} members={members} onSaved={onLocal} onError={setError} />
            </li>
            <li className={styles.manageRow}>
              <span className={styles.manageText}>
                <span className={styles.manageHead}>
                  <span className={styles.manageTitle}>{m.consoleTitle}</span>
                  <HelpTip label={m.consoleTitle}>{hosted ? m.consoleOn : m.consoleOff}</HelpTip>
                </span>
              </span>
              <Button
                size="small"
                disabled={!hosted}
                onClick={() => {
                  setOpen('console');
                }}
              >
                <Icon name="console" size={16} />
                {m.openConsole}
              </Button>
            </li>
            <li className={styles.manageRow}>
              <span className={styles.manageText}>
                <span className={styles.manageHead}>
                  <span className={styles.manageTitle}>{m.folderTitle}</span>
                  <HelpTip label={m.folderTitle}>{m.folderHint}</HelpTip>
                </span>
              </span>
              <Button
                size="small"
                onClick={() => {
                  setError(null);
                  ipc.worldsOpenFolder(world.id).catch((e: unknown) => {
                    setError(worldsErrorText(e));
                  });
                }}
              >
                <Icon name="folder" size={16} />
                {m.openFolder}
              </Button>
            </li>
            {room.kind !== 'single' && !onPhone() && onHandoff !== undefined && (
              <li className={styles.manageRow}>
                <span className={styles.manageText}>
                  <span className={styles.manageHead}>
                    <span className={styles.manageTitle}>{m.handoffTitle}</span>
                    <HelpTip label={m.handoffTitle}>{m.handoffHint}</HelpTip>
                  </span>
                </span>
                {hosted || handoffActive ? (
                  <HelpTip
                    trigger={(tip) => (
                      <Button size="small" aria-disabled="true" {...tip}>
                        <Icon name="share" size={16} />
                        {m.handoffAction}
                      </Button>
                    )}
                  >
                    {hosted ? m.handoffClose : m.handoffBusy}
                  </HelpTip>
                ) : (
                  <Button size="small" onClick={onHandoff}>
                    <Icon name="share" size={16} />
                    {m.handoffAction}
                  </Button>
                )}
              </li>
            )}
          </>
        )}
        {owner && (
          <li className={styles.manageRow}>
            <ShareQuests room={room} onSaved={onChanged} onError={setError} />
          </li>
        )}
        {owner && (
          <li className={styles.manageRow}>
            <span className={styles.manageText}>
              <span className={styles.manageTitle}>{m.deleteTitle}</span>
              {/* What a delete removes stays in sight ("Density"). */}
              {!hosted && (
                <span className={styles.panelHint}>
                  {world === null ? m.deleteHintElsewhere : m.deleteHint}
                </span>
              )}
            </span>
            {hosted ? (
              // Why it cannot delete now shows on the button itself.
              <HelpTip
                trigger={(tip) => (
                  <Button size="small" variant="danger" aria-disabled="true" {...tip}>
                    <Icon name="trash" size={16} />
                    {m.delete}
                  </Button>
                )}
              >
                {m.deleteClose}
              </HelpTip>
            ) : (
              <Button
                size="small"
                variant="danger"
                onClick={() => {
                  setOpen('delete');
                }}
              >
                <Icon name="trash" size={16} />
                {m.delete}
              </Button>
            )}
          </li>
        )}
      </ul>
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {open === 'name' && <NameDialog room={room} onClose={close} onSaved={onChanged} />}
      {open === 'icon' && <RoomIconDialog room={room} onClose={close} onSaved={onChanged} />}
      {open === 'server' && world !== null && (
        <ServerDialog world={world} onClose={close} onSaved={onLocal} />
      )}
      {open === 'console' && <ConsoleDialog room={room.id} hosted={hosted} onClose={close} />}
      {open === 'delete' && (
        <DeleteDialog room={room} kept={world !== null} onClose={close} onDeleted={onDeleted} />
      )}
    </Panel>
  );
}

/**
 * The mod sandbox for the world's server: off until the owner turns it on, with
 * what it does shown the first time; applies the next time the world opens.
 */
function WorldSandbox({
  world,
  support,
  onSaved,
  onError,
}: {
  world: LocalWorld;
  support: SandboxSupport;
  onSaved: (world: LocalWorld) => void;
  onError: (error: string | null) => void;
}) {
  const [pending, setPending] = useState(false);
  const [ask, setAsk] = useState(false);
  const { settings } = world;
  const save = (on: boolean) => {
    setPending(true);
    onError(null);
    ipc
      .worldsChangeSettings(world.id, {
        difficulty: settings.difficulty,
        gameMode: settings.gameMode,
        pvp: settings.pvp,
        maxPlayers: settings.maxPlayers,
        ...(settings.viewDistance !== undefined ? { viewDistance: settings.viewDistance } : {}),
        ...(settings.simulationDistance !== undefined
          ? { simulationDistance: settings.simulationDistance }
          : {}),
        ...(settings.allowFlight !== undefined ? { allowFlight: settings.allowFlight } : {}),
        keepOpen: settings.keepOpen === true,
        sandbox: on,
      })
      .then(onSaved)
      .catch((e: unknown) => {
        onError(worldsErrorText(e));
      })
      .finally(() => {
        setPending(false);
      });
  };
  return (
    <>
      <Switch
        label={m.sandbox}
        hint={
          // Never more than this computer closes in: nothing, where it cannot.
          support === 'none'
            ? m.sandboxNone
            : settings.sandbox === true
              ? m.sandboxOn
              : m.sandboxOff
        }
        checked={settings.sandbox === true}
        disabled={support === 'none' && settings.sandbox !== true}
        pending={pending}
        onChange={(on) => {
          if (on && !hintSeen('sandbox')) setAsk(true);
          else save(on);
        }}
      />
      {ask && (
        <SandboxIntro
          place="world"
          onYes={() => {
            setAsk(false);
            markHint('sandbox');
            save(true);
          }}
          onNo={() => {
            setAsk(false);
          }}
        />
      )}
    </>
  );
}

/**
 * "Show quests to members": the owner's, on any computer, saved at once. Off,
 * the service drops the book and every member's progress it kept.
 */
function ShareQuests({
  room,
  onSaved,
  onError,
}: {
  room: WorldsRoom;
  onSaved: () => void;
  onError: (error: string | null) => void;
}) {
  const [pending, setPending] = useState(false);
  // What this switch saved, until the room read again says otherwise.
  const [saved, setSaved] = useState<{ was: boolean | undefined; on: boolean } | null>(null);
  const shown =
    saved !== null && saved.was === room.questsShared ? saved.on : room.questsShared !== false;
  return (
    <Switch
      label={m.shareQuests}
      hint={m.shareQuestsHint}
      checked={shown}
      pending={pending}
      onChange={(on) => {
        setPending(true);
        onError(null);
        ipc
          .worldsShareQuests(room.id, on)
          .then(() => {
            setSaved({ was: room.questsShared, on });
            onSaved();
          })
          .catch((e: unknown) => {
            onError(worldsErrorText(e));
          })
          .finally(() => {
            setPending(false);
          });
      }}
    />
  );
}

/**
 * "Commands in the game": nobody, the owner, or the owner and friends chosen by
 * account; saved at once and applied at once to the world open now. Saving drops a
 * choice of someone who left the room.
 */
function GameCommands({
  world,
  members,
  onSaved,
  onError,
}: {
  world: LocalWorld;
  members: WorldsMember[] | null;
  onSaved: (world: LocalWorld) => void;
  onError: (error: string | null) => void;
}) {
  const [pending, setPending] = useState(false);
  const commands = world.settings.commands ?? { mode: 'off' };
  const chosen = new Set(commands.friends ?? []);
  const friends = (members ?? []).filter((f) => f.state === 'active' && f.role !== 'owner');
  const save = (mode: WorldsCommandsMode, picked: Set<string>) => {
    // Only while the members are known: else a choice would be dropped unseen.
    const kept =
      members === null ? [...picked] : friends.map((f) => f.account).filter((a) => picked.has(a));
    setPending(true);
    onError(null);
    ipc
      .worldsSetCommands(world.id, kept.length > 0 ? { mode, friends: kept } : { mode })
      .then(onSaved)
      .catch((e: unknown) => {
        onError(worldsErrorText(e));
      })
      .finally(() => {
        setPending(false);
      });
  };
  const hint =
    commands.mode === 'off'
      ? m.commandsOff
      : commands.mode === 'owner'
        ? m.commandsOwner
        : m.commandsFriends;
  return (
    <>
      <span className={styles.manageText}>
        <span className={styles.manageHead}>
          <span className={styles.manageTitle}>{m.commandsTitle}</span>
          <HelpTip label={m.commandsTitle}>{hint}</HelpTip>
        </span>
      </span>
      <Segmented<WorldsCommandsMode>
        label={m.commandsTitle}
        fill
        value={commands.mode}
        pending={pending}
        options={COMMANDS_MODES.map((mode) => ({ value: mode, label: m.commandsModes[mode] }))}
        onChange={(mode) => {
          save(mode, chosen);
        }}
      />
      {commands.mode === 'friends' && members !== null && (
        <fieldset className={styles.commandFriends}>
          <legend className={styles.manageTitle}>{m.commandsFriendsLabel}</legend>
          {friends.length === 0 && <span className={styles.panelHint}>{m.commandsNoFriends}</span>}
          {friends.map((friend) => (
            <Choice
              key={friend.account}
              type="checkbox"
              title={friend.nick}
              checked={chosen.has(friend.account)}
              aria-disabled={pending || undefined}
              onChange={(event) => {
                if (pending) return;
                const picked = new Set(chosen);
                if (event.target.checked) picked.add(friend.account);
                else picked.delete(friend.account);
                save('friends', picked);
              }}
            />
          ))}
        </fieldset>
      )}
    </>
  );
}

/** "Keep the world open": saved at once, without the server dialog. */
/** The one-time offer to start the launcher with the system was shown. */
const OFFERED_KEY = 'worlds.keepOpenAutostartOffered';

function offeredBefore(): boolean {
  try {
    return localStorage.getItem(OFFERED_KEY) === '1';
  } catch {
    return false;
  }
}

function markOffered() {
  try {
    localStorage.setItem(OFFERED_KEY, '1');
  } catch {
    // Not kept: offered again another time.
  }
}

function KeepOpen({
  world,
  onSaved,
  onError,
}: {
  world: LocalWorld;
  onSaved: (world: LocalWorld) => void;
  onError: (error: string | null) => void;
}) {
  const [pending, setPending] = useState(false);
  // Once, when the switch goes on and the launcher does not start with the
  // system: a world kept open stands by again only after the launcher starts.
  const [offer, setOffer] = useState(false);
  const [starting, setStarting] = useState(false);
  const { settings } = world;
  const offerOnce = () => {
    if (offeredBefore()) return;
    ipc
      .getAppSnapshot()
      .then((snapshot) => {
        if (snapshot.settings.startWithSystem) return;
        markOffered();
        setOffer(true);
      })
      .catch(() => undefined);
  };
  return (
    <>
      <Switch
        label={m.keepOpen}
        hint={m.keepOpenHint}
        checked={settings.keepOpen === true}
        pending={pending}
        onChange={(on) => {
          setPending(true);
          onError(null);
          if (!on) setOffer(false);
          ipc
            .worldsChangeSettings(world.id, {
              difficulty: settings.difficulty,
              gameMode: settings.gameMode,
              pvp: settings.pvp,
              maxPlayers: settings.maxPlayers,
              ...(settings.viewDistance !== undefined
                ? { viewDistance: settings.viewDistance }
                : {}),
              ...(settings.simulationDistance !== undefined
                ? { simulationDistance: settings.simulationDistance }
                : {}),
              ...(settings.allowFlight !== undefined ? { allowFlight: settings.allowFlight } : {}),
              keepOpen: on,
              sandbox: settings.sandbox === true,
            })
            .then((saved) => {
              onSaved(saved);
              if (on) offerOnce();
            })
            .catch((e: unknown) => {
              onError(worldsErrorText(e));
            })
            .finally(() => {
              setPending(false);
            });
        }}
      />
      {settings.keepOpen === true && <WakeNotifications onError={onError} />}
      {offer && (
        <Notice tone="info">
          <p>{m.autostartOffer}</p>
          <div className={styles.actionRow}>
            <Button
              size="small"
              variant="primary"
              aria-disabled={starting || undefined}
              onClick={() => {
                if (starting) return;
                setStarting(true);
                ipc
                  .setAppSettings({ startWithSystem: true })
                  .then(() => {
                    setOffer(false);
                  })
                  .catch((e: unknown) => {
                    onError(worldsErrorText(e));
                  })
                  .finally(() => {
                    setStarting(false);
                  });
              }}
            >
              {m.autostartOn}
            </Button>
            <Button
              size="small"
              onClick={() => {
                setOffer(false);
              }}
            >
              {m.autostartNo}
            </Button>
          </div>
        </Notice>
      )}
    </>
  );
}

/** Whether the owner hears when a friend wakes the world (an app setting). */
function WakeNotifications({ onError }: { onError: (error: string | null) => void }) {
  const [on, setOn] = useState<boolean | null>(null);
  const [pending, setPending] = useState(false);
  useEffect(() => {
    let live = true;
    ipc
      .getAppSnapshot()
      .then((snapshot) => {
        if (live) setOn(snapshot.settings.wakeNotifications);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  if (on === null) return null;
  return (
    <Switch
      label={m.wakeNotifications}
      checked={on}
      pending={pending}
      onChange={(next) => {
        setPending(true);
        onError(null);
        ipc
          .setAppSettings({ wakeNotifications: next })
          .then(() => {
            setOn(next);
          })
          .catch((e: unknown) => {
            onError(worldsErrorText(e));
          })
          .finally(() => {
            setPending(false);
          });
      }}
    />
  );
}

function NameDialog({
  room,
  onClose,
  onSaved,
}: {
  room: WorldsRoom;
  onClose: () => void;
  onSaved: () => void;
}) {
  const [name, setName] = useState(room.name);
  const [description, setDescription] = useState(room.description);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const save = () => {
    if (busy || name.trim() === '') return;
    setBusy(true);
    setError(null);
    ipc
      .worldsUpdateRoom(room.id, room.revision, name.trim(), description.trim())
      .then(() => {
        onSaved();
        onClose();
      })
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
        setBusy(false);
      });
  };

  return (
    <Dialog title={m.nameTitle} onClose={onClose}>
      <form
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
          save();
        }}
      >
        <Field label={t.form.name}>
          {(props) => (
            <input
              {...props}
              className={forms.input}
              value={name}
              maxLength={64}
              required
              readOnly={busy}
              onChange={(e) => {
                setName(e.target.value);
              }}
            />
          )}
        </Field>
        <Field label={t.form.description}>
          {(props) => (
            <textarea
              {...props}
              className={forms.input}
              value={description}
              maxLength={500}
              rows={3}
              readOnly={busy}
              onChange={(e) => {
                setDescription(e.target.value);
              }}
            />
          )}
        </Field>
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          <Button onClick={onClose}>{t.cancel}</Button>
          <Button
            type="submit"
            variant="primary"
            aria-disabled={busy || name.trim() === '' || undefined}
          >
            {busy ? m.saving : m.save}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function ServerDialog({
  world,
  onClose,
  onSaved,
}: {
  world: LocalWorld;
  onClose: () => void;
  onSaved: (world: LocalWorld) => void;
}) {
  const defaultFlight = world.loader !== null;
  const currentView = world.settings.viewDistance ?? DEFAULT_VIEW_DISTANCE;
  const currentSim = world.settings.simulationDistance ?? DEFAULT_SIM_DISTANCE;
  const [change, setChange] = useState<WorldsSettingsChange>({
    difficulty: world.settings.difficulty,
    gameMode: world.settings.gameMode,
    pvp: world.settings.pvp,
    maxPlayers: world.settings.maxPlayers,
    ...(world.settings.viewDistance !== undefined
      ? { viewDistance: world.settings.viewDistance }
      : {}),
    ...(world.settings.simulationDistance !== undefined
      ? { simulationDistance: world.settings.simulationDistance }
      : {}),
    ...(world.settings.allowFlight !== undefined
      ? { allowFlight: world.settings.allowFlight }
      : {}),
    keepOpen: world.settings.keepOpen === true,
    sandbox: world.settings.sandbox === true,
  });
  const [first] = useState(() => JSON.stringify(change));
  const dirty = JSON.stringify(change) !== first;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const counts = PLAYER_COUNTS.includes(world.settings.maxPlayers)
    ? PLAYER_COUNTS
    : [...PLAYER_COUNTS, world.settings.maxPlayers].sort((a, b) => a - b);
  const viewChoices = VIEW_DISTANCES.includes(currentView)
    ? VIEW_DISTANCES
    : [...VIEW_DISTANCES, currentView].sort((a, b) => a - b);
  const simChoices = SIM_DISTANCES.includes(currentSim)
    ? SIM_DISTANCES
    : [...SIM_DISTANCES, currentSim].sort((a, b) => a - b);
  const set = <K extends keyof WorldsSettingsChange>(key: K, value: WorldsSettingsChange[K]) => {
    setChange((current) => ({ ...current, [key]: value }));
  };

  const send = (): Promise<boolean> => {
    // A second save while one goes (the leave dialog's "Save") sends nothing again.
    if (busy) return Promise.resolve(false);
    setBusy(true);
    setError(null);
    return ipc
      .worldsChangeSettings(world.id, change)
      .then((saved) => {
        onSaved(saved);
        return true;
      })
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
        setBusy(false);
        return false;
      });
  };
  const save = () => {
    if (busy) return;
    void send().then((done) => {
      if (done) onClose();
    });
  };
  // Leaving with a choice not saved asks, as every settings screen does.
  useUnsaved(dirty, { save: send, discard: () => undefined });
  const leave = () => {
    leaveGuarded(onClose);
  };

  return (
    <Dialog title={m.serverTitle} onClose={leave} screen>
      <form
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
          save();
        }}
      >
        <Field label={t.form.gameMode}>
          {(props) => (
            <select
              {...props}
              className={forms.select}
              value={change.gameMode}
              onChange={(e) => {
                set('gameMode', e.target.value as WorldsGameMode);
              }}
            >
              {MODES.map((mode) => (
                <option key={mode} value={mode}>
                  {t.form.modes[mode]}
                </option>
              ))}
            </select>
          )}
        </Field>
        <Field label={t.form.difficulty}>
          {(props) => (
            <select
              {...props}
              className={forms.select}
              value={change.difficulty}
              onChange={(e) => {
                set('difficulty', e.target.value as WorldsDifficulty);
              }}
            >
              {DIFFICULTIES.map((difficulty) => (
                <option key={difficulty} value={difficulty}>
                  {t.form.difficulties[difficulty]}
                </option>
              ))}
            </select>
          )}
        </Field>
        <Field label={t.form.maxPlayers}>
          {(props) => (
            <select
              {...props}
              className={forms.select}
              value={change.maxPlayers}
              onChange={(e) => {
                set('maxPlayers', Number(e.target.value));
              }}
            >
              {counts.map((count) => (
                <option key={count} value={count}>
                  {count}
                </option>
              ))}
            </select>
          )}
        </Field>
        {change.maxPlayers > 10 && <p className={styles.muted}>{t.form.maxPlayersHigh}</p>}
        <div className={forms.row}>
          <Field label={t.form.viewDistance}>
            {(props) => (
              <select
                {...props}
                className={forms.select}
                value={change.viewDistance ?? DEFAULT_VIEW_DISTANCE}
                onChange={(e) => {
                  const next = Number(e.target.value);
                  setChange((current) => {
                    const copy = { ...current };
                    if (next === DEFAULT_VIEW_DISTANCE) delete copy.viewDistance;
                    else copy.viewDistance = next;
                    return copy;
                  });
                }}
              >
                {viewChoices.map((count) => (
                  <option key={count} value={count}>
                    {t.form.chunks({ count })}
                  </option>
                ))}
              </select>
            )}
          </Field>
          <Field label={t.form.simulationDistance}>
            {(props) => (
              <select
                {...props}
                className={forms.select}
                value={change.simulationDistance ?? DEFAULT_SIM_DISTANCE}
                onChange={(e) => {
                  const next = Number(e.target.value);
                  setChange((current) => {
                    const copy = { ...current };
                    if (next === DEFAULT_SIM_DISTANCE) delete copy.simulationDistance;
                    else copy.simulationDistance = next;
                    return copy;
                  });
                }}
              >
                {simChoices.map((count) => (
                  <option key={count} value={count}>
                    {t.form.chunks({ count })}
                  </option>
                ))}
              </select>
            )}
          </Field>
        </div>
        <label className={styles.check}>
          <input
            type="checkbox"
            checked={change.pvp}
            onChange={(e) => {
              set('pvp', e.target.checked);
            }}
          />
          {t.form.pvp}
        </label>
        <label className={styles.check}>
          <input
            type="checkbox"
            checked={change.allowFlight ?? defaultFlight}
            onChange={(e) => {
              const next = e.target.checked;
              setChange((current) => {
                const copy = { ...current };
                if (next === defaultFlight) delete copy.allowFlight;
                else copy.allowFlight = next;
                return copy;
              });
            }}
          />
          {t.form.allowFlight}
        </label>
        <p className={styles.muted}>{m.serverNote}</p>
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={[forms.actions, styles.stickyActions].join(' ')}>
          <Button onClick={leave}>{t.cancel}</Button>
          <Button type="submit" variant="primary" aria-disabled={busy || undefined}>
            {busy ? m.saving : m.save}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** The server's lines as they come, and a command line under them. */
function ConsoleDialog({
  room,
  hosted,
  onClose,
}: {
  room: string;
  hosted: boolean;
  onClose: () => void;
}) {
  const [lines, setLines] = useState<WorldsConsoleLine[]>([]);
  const [running, setRunning] = useState(true);
  const [command, setCommand] = useState('');
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const last = useRef(0);
  const log = useRef<HTMLOListElement>(null);
  /** The log was at its end: new lines keep it there. */
  const atEnd = useRef(true);

  useEffect(() => {
    let on = true;
    // One read at a time: two that overlap would bring the same lines twice.
    let reading = false;
    const read = () => {
      if (reading) return;
      reading = true;
      ipc
        .worldsConsole(room, last.current)
        .then((next) => {
          if (!on) return;
          if (next === null) {
            setRunning(false);
            return;
          }
          setRunning(true);
          if (next.last < last.current) {
            // Another start of the server: its lines from the first.
            last.current = 0;
            setLines([]);
            return;
          }
          last.current = next.last;
          if (next.lines.length > 0) {
            setLines((shown) => [...shown, ...next.lines].slice(-CONSOLE_KEPT));
          }
        })
        .catch(() => undefined)
        .finally(() => {
          reading = false;
        });
    };
    read();
    const timer = window.setInterval(read, CONSOLE_EVERY_MS);
    return () => {
      on = false;
      window.clearInterval(timer);
    };
  }, [room]);

  useLayoutEffect(() => {
    const box = log.current;
    if (box !== null && atEnd.current) box.scrollTop = box.scrollHeight;
  }, [lines]);

  const send = () => {
    const text = command.trim();
    if (sending || text === '') return;
    setSending(true);
    setError(null);
    ipc
      .worldsConsoleSend(room, text)
      .then(() => {
        setCommand('');
        atEnd.current = true;
      })
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
      })
      .finally(() => {
        setSending(false);
      });
  };

  const live = hosted && running;
  return (
    <Dialog title={m.consoleTitle} onClose={onClose} wide screen>
      <div className={styles.console}>
        <ol
          ref={log}
          className={styles.consoleLog}
          aria-label={m.output}
          tabIndex={0}
          onScroll={(event) => {
            const box = event.currentTarget;
            atEnd.current = box.scrollHeight - box.scrollTop - box.clientHeight < 8;
          }}
        >
          {lines.map((line) => (
            <li key={line.n} dir="auto">
              {line.text}
            </li>
          ))}
        </ol>
        {lines.length === 0 && live && <p className={styles.muted}>{m.consoleEmpty}</p>}
        {!live && <Notice tone="info">{m.consoleClosed}</Notice>}
        <form
          className={styles.consoleForm}
          onSubmit={(event) => {
            event.preventDefault();
            send();
          }}
        >
          <Field label={m.command}>
            {(props) => (
              <input
                {...props}
                className={[forms.input, styles.consoleInput].join(' ')}
                value={command}
                maxLength={256}
                placeholder={m.commandExample}
                autoComplete="off"
                spellCheck={false}
                dir="ltr"
                readOnly={sending}
                disabled={!live}
                onChange={(e) => {
                  setCommand(e.target.value);
                }}
              />
            )}
          </Field>
          <Button
            type="submit"
            variant="primary"
            disabled={!live}
            aria-disabled={sending || command.trim() === '' || undefined}
          >
            {m.send}
          </Button>
        </form>
        {error !== null && <Notice tone="danger">{error}</Notice>}
      </div>
    </Dialog>
  );
}

function DeleteDialog({
  room,
  kept,
  onClose,
  onDeleted,
}: {
  room: WorldsRoom;
  kept: boolean;
  onClose: () => void;
  onDeleted: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The final copy's file name once the room is gone.
  const [saved, setSaved] = useState<string | null>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const done = useRef<HTMLButtonElement>(null);
  const textId = useId();

  const remove = () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    ipc
      .worldsDeleteRoom(room.id)
      .then((deleted) => {
        if (deleted.kept === null) onDeleted();
        else setSaved(deleted.kept);
      })
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
        setBusy(false);
      });
  };

  if (saved !== null) {
    return (
      <Dialog title={m.deletedTitle} onClose={onDeleted} describedBy={textId} initialFocus={done}>
        <p id={textId} className={styles.deleteText}>
          {m.deletedKept({ file: isolate(saved) })}
        </p>
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          <Button
            onClick={() => {
              setError(null);
              ipc.worldsOpenDeleted().catch((e: unknown) => {
                setError(worldsErrorText(e));
              });
            }}
          >
            <Icon name="folder" size={16} />
            {m.openDeleted}
          </Button>
          <Button ref={done} variant="primary" onClick={onDeleted}>
            {m.done}
          </Button>
        </div>
      </Dialog>
    );
  }

  const values = { room: isolate(room.name) };
  return (
    <Dialog
      title={m.deleteAction}
      onClose={onClose}
      closable={!busy}
      describedBy={textId}
      initialFocus={cancel}
    >
      <p id={textId} className={styles.deleteText}>
        {kept ? m.deleteConfirm(values) : m.deleteConfirmElsewhere(values)}
      </p>
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={forms.actions}>
        <Button
          ref={cancel}
          aria-disabled={busy || undefined}
          onClick={() => {
            if (!busy) onClose();
          }}
        >
          {t.cancel}
        </Button>
        <Button variant="danger" aria-disabled={busy || undefined} onClick={remove}>
          <Icon name="trash" size={16} />
          {busy ? m.deleting : m.deleteAction}
        </Button>
      </div>
    </Dialog>
  );
}
