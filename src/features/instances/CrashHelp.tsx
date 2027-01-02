import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon, type IconName } from '../../components/Icon';
import { LogLines } from '../../components/LogLines';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { StatusBadge } from '../../components/StatusBadge';
import type {
  CrashAction,
  CrashDiagnosis,
  CrashKind,
  DriverMaker,
  GameFolder,
  HelperOutcome,
  InstanceSummary,
  KnownSolution,
  ModsFix,
  RunSummary,
} from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { backendNames } from '../../lib/graphics';
import { describeIpcError, ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { crashText } from '../diagnostics/crashText';
import { AddDialog } from '../mods/AddDialog';
import { askFenek } from '../friends/fenekStore';
import { FenekAvatar } from '../friends/FenekAvatar';
import { CrashChanges } from './CrashChanges';
import { crashPlace } from './crashPlace';
import { CrashHelper } from './CrashHelper';
import { CrashSearchOffer } from './CrashSearch';
import { enqueueContent, whenContentOver } from '../downloads/contentJobs';
import { DriverDialog } from './DriverButton';
import { LogShareDialog } from '../logShare/LogShareDialog';
import { ExplanationFeedback } from '../reports/ExplanationFeedback';
import { ReportDialog } from '../reports/ReportDialog';
import { openUpdate } from '../updates/openUpdate';
import { useRestorePoint } from '../undo/restorePoint';
import { UndoChange } from '../undo/UndoChange';
import { onPhone } from './onPhone';
import styles from './CrashHelp.module.css';

const t = strings.crash;

/** The causes the AI helper takes (`src-tauri/src/reports/help.rs`). */
const HELPER_KINDS: readonly string[] = ['unknown', 'game_crash', 'mod_failed_to_load'];

/** Causes a report teaches us about: where the game says what went wrong but not
 * why. The others the window explains whole (a missing mod, a full disk, old Java). */
const REPORT_KINDS: readonly string[] = [
  'game_crash',
  'mod_failed_to_load',
  'mixin_failed',
  'native_crash',
  'phone_crash',
  'phone_graphics',
  'missing_native_library',
  'broken_installation',
  'world_load_failed',
  'server_hang',
  'file_access',
  'sandbox_denied',
];

/** Actions that only open a place to look in; the rest do something about the crash. */
const OPENS: readonly CrashAction[] = [
  'open_mods',
  'open_config',
  'open_crash_reports',
  'open_game_folder',
  'memory_settings',
  'java_settings',
  'loader_settings',
  'backups',
];

const folders: Partial<Record<CrashAction, GameFolder | null>> = {
  open_mods: 'mods',
  open_config: 'config',
  open_crash_reports: 'crash-reports',
  open_game_folder: null,
};

const actionIcons: Partial<Record<CrashAction, IconName>> = {
  open_mods: 'folder',
  open_config: 'folder',
  open_crash_reports: 'folder',
  open_game_folder: 'folder',
  memory_settings: 'memory',
  java_settings: 'java',
  loader_settings: 'sliders',
  backups: 'clock',
  repair: 'refresh',
  update_driver: 'downloads',
  update_mod: 'mods',
};

/** One more thing to do about the crash: a quiet word under the card's buttons, or a row of
 * "Details". */
interface Way {
  key: string;
  icon: IconName;
  label: string;
  disabled?: boolean;
  onClick: () => void;
}

function Ways({ ways }: { ways: readonly Way[] }) {
  return ways.map((way) => (
    <Button
      key={way.key}
      variant="ghost"
      size="small"
      className={styles.way}
      disabled={way.disabled}
      onClick={way.onClick}
    >
      <Icon name={way.icon} size={18} /> {way.label}
    </Button>
  ));
}

interface CrashHelpProps {
  instance: InstanceSummary;
  run: RunSummary & { diagnosis: CrashDiagnosis };
  /** Opens this installation's settings (memory, Java, loader). */
  onEditSettings: () => void;
  onOpenBackups: () => void;
  /** Something runs, so a repair cannot start now. */
  busy: boolean;
  /** Plays the installation, as Play on the launch bar does. */
  onPlay?: ((instanceId: string) => void) | undefined;
  /** A search for the culprit began: the window makes way for its progress. */
  onSearch?: (() => void) | undefined;
  /** Without its own frame and title: the window after a crash is the card. */
  bare?: boolean;
  /** The bare card's first line: the installation. */
  head?: ReactNode;
  /** Opens the mod the game needs once the catalog finds it. */
  install?: boolean;
  /** The fix the player already asked for, by the uninstaller's button that named it
   * pressed once here, then the game starts. */
  press?: CrashAction | null;
}

/** The fixes after which the game can start at once, when one was asked for with it. */
const PLAYS_AFTER: readonly CrashAction[] = ['update_mod', 'disable_mod', 'raise_memory'];

/** A line without its last word, and that word; a word too long for a phone's line stays
 * with the rest, where it may break. */
function lastWordOf(line: string): [string, string] {
  const cut = line.lastIndexOf(' ') + 1;
  return line.length - cut > 32 ? [line, ''] : [line.slice(0, cut), line.slice(cut)];
}

/** The maker whose page "Update the graphics driver" opens; others get Windows Update. */
function driverMaker(vendor: string | undefined): DriverMaker | null {
  return vendor === 'intel' || vendor === 'amd' || vendor === 'nvidia' ? vendor : null;
}

/** The crashes outside Java, whose words say which library stopped and with what signal. */
const NATIVE: readonly CrashKind[] = ['phone_crash', 'phone_graphics', 'native_crash'];

/** Whether the cause's own words may go to Fenek: a crash outside Java with a library's
 * plain name, never a path. */
function namesFile({ kind, details }: CrashDiagnosis): boolean {
  return NATIVE.includes(kind) && /^[\w.+-]{1,80}$/.test(details.module ?? '');
}

/** Why the last game of this installation stopped and what to do. */
export function CrashHelp({
  instance,
  run,
  onEditSettings,
  onOpenBackups,
  busy,
  onPlay,
  onSearch,
  bare = false,
  head,
  install = false,
  press = null,
}: CrashHelpProps) {
  const diagnosis = run.diagnosis;
  // A crash the launcher could not explain teaches the analyser most: its report
  // is the main thing to do.
  const unexplained = diagnosis.kind === 'unknown';
  // Our skins mod broke the game and the launcher has already eased it: nothing is
  // left to fix, so the game again comes first and the report beside it.
  const eased = diagnosis.skinsEased !== undefined && onPlay !== undefined;
  const openFolder = useCommand((requestId: string, folder: GameFolder | null) =>
    ipc.openInstanceFolder(instance.id, requestId, folder),
  );
  const repair = useCommand((requestId: string) => ipc.repairInstance(instance.id, requestId));
  const [repairing, setRepairing] = useState(false);
  const [reporting, setReporting] = useState(false);
  const [sharing, setSharing] = useState(false);
  const [linkError, setLinkError] = useState<string | null>(null);
  const text = crashText(diagnosis);
  const error = openFolder.error ?? repair.error;
  // The mod the game needs, from the catalog: offered once it is found. A mod
  // made for another loader: its own version for this installation's loader.
  const otherLoader = diagnosis.kind === 'mod_for_other_loader';
  const needed = diagnosis.actions.includes('update_mod')
    ? ((otherLoader ? diagnosis.details.modId : diagnosis.details.dependencyId) ?? null)
    : null;
  const key = needed === null ? null : `${instance.id} ${needed}`;
  const [found, setFound] = useState<{ key: string; fix: ModsFix | null } | null>(null);
  const fix = found !== null && found.key === key ? found.fix : null;
  const [adding, setAdding] = useState<ModsFix | null>(null);
  useEffect(() => {
    if (needed === null || key === null) return;
    let live = true;
    ipc
      .modsFix(instance.id, needed)
      .then((answer) => {
        if (!live) return;
        setFound({ key, fix: answer });
        if (install && answer !== null && answer.pinned !== true) setAdding(answer);
      })
      .catch(() => {
        // Offline or the catalog does not answer: the other actions stay.
      });
    return () => {
      live = false;
    };
  }, [instance.id, needed, key, install]);
  // The mod with which the game needs less memory: the button is there once the
  // catalog has a version of it that runs here, and the installation has none.
  const saverId = diagnosis.actions.includes('save_memory')
    ? (diagnosis.fix?.memoryMod ?? null)
    : null;
  const [saverFound, setSaverFound] = useState<{ run: string; fix: ModsFix | null } | null>(null);
  const saver =
    saverFound !== null && saverFound.run === run.runId && saverFound.fix?.installed === null
      ? saverFound.fix
      : null;
  useEffect(() => {
    if (saverId === null) return;
    let live = true;
    ipc
      .modsFix(instance.id, saverId)
      .then((fix) => {
        if (live) setSaverFound({ run: run.runId, fix });
      })
      .catch(() => {
        // Offline or the catalog does not answer: the other actions stay.
      });
    return () => {
      live = false;
    };
  }, [instance.id, saverId, run.runId]);
  // The owner's known solution of this crash: its words stand for the
  // general "what to do", its button comes first.
  const signature = diagnosis.signature ?? '';
  const [known, setKnown] = useState<{
    run: string;
    solution: KnownSolution | null;
    fixedIn: string | null;
    enough: boolean;
  } | null>(null);
  useEffect(() => {
    if (signature === '') return;
    let live = true;
    ipc
      .crashSolution(instance.id, diagnosis.kind, signature, language())
      .then((answer) => {
        if (live)
          setKnown({
            run: run.runId,
            solution: answer.known ?? null,
            fixedIn: answer.fixedIn ?? null,
            enough: answer.enough === true,
          });
      })
      .catch(() => {
        // Offline and nothing kept: the general explanation stays.
      });
    return () => {
      live = false;
    };
  }, [instance.id, run.runId, diagnosis.kind, signature]);
  const solution = known !== null && known.run === run.runId ? known.solution : null;
  // The crash is fixed in the update the launcher offers: taking it comes first,
  // the crash's own fixes wait under the buttons.
  const fixedIn = known !== null && known.run === run.runId ? known.fixedIn : null;
  // The AI helper (stage 3): for a crash without a known solution, only
  // on the player's press.
  const [helped, setHelped] = useState<{ run: string; outcome: HelperOutcome | null } | null>(null);
  const helper = helped !== null && helped.run === run.runId ? helped.outcome : null;
  const answer = helper?.outcome === 'answer' ? helper : null;
  // Once the known solutions were looked in, so the block does not come and go.
  const looked = signature === '' || (known !== null && known.run === run.runId);
  // Not for a crash the offered update fixes: the cure is known.
  const offersHelper =
    !eased &&
    HELPER_KINDS.includes(diagnosis.kind) &&
    looked &&
    fixedIn === null &&
    (solution === null || answer !== null);
  // One-click fixes (turn the mod off, more memory, the right Java): once
  // done, the button goes and a notice says what changed.
  const oneClick = diagnosis.fix ?? {};
  const [fixed, setFixed] = useState<{ run: string; action: CrashAction } | null>(null);
  const [turnedOff, setTurnedOff] = useState<string | null>(null);
  const [backOn, setBackOn] = useState(false);
  const [fixing, setFixing] = useState(false);
  const [working, setWorking] = useState<CrashAction | null>(null);
  const [fixError, setFixError] = useState<string | null>(null);
  const [driver, setDriver] = useState(false);
  const [more, setMore] = useState(false);
  // In a phone's window the details open under its edge: they are brought up (the owner,
  // 2026-12-28).
  const details = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!more || !bare || !onPhone()) return;
    const box = details.current;
    if (box !== null && typeof box.scrollIntoView === 'function')
      box.scrollIntoView({ block: 'nearest' });
  }, [more, bare]);
  const done = fixed !== null && fixed.run === run.runId ? fixed.action : null;
  const solved = solution?.disable !== undefined;
  const answered = !solved && answer?.disable !== undefined;
  const disabled = solution?.disable ?? answer?.disable ?? oneClick.disable ?? null;
  // The diagnosis's own name for the mod when the solution (or the helper's
  // answer) means the same one.
  const named = solved ? solution.mod : answered ? answer.mod : undefined;
  const modName =
    (named !== undefined && named !== diagnosis.details.modId ? named : diagnosis.details.mod) ??
    disabled ??
    '';
  const available = (action: CrashAction): boolean => {
    switch (action) {
      case 'update_mod':
        return fix !== null;
      case 'disable_mod':
        return disabled !== null && done !== action;
      case 'raise_memory':
        return oneClick.memoryMib !== undefined && done !== action;
      case 'save_memory':
        return saver !== null && done !== action;
      case 'install_java':
        return oneClick.javaMajor !== undefined && done !== action;
      case 'switch_graphics':
        return oneClick.graphics !== undefined && done !== action;
      // The mode the launcher turned on, or LLVMpipe after Direct3D 12, starts by itself:
      // no button for it.
      case 'compat_mode':
        return oneClick.compat !== undefined && oneClick.compatRetry !== true && done !== action;
      // Only a person's press turns the sandbox off, never the launcher.
      case 'without_sandbox':
        return instance.sandbox?.on === true && done !== action;
      default:
        return true;
    }
  };
  // A card without the OpenGL the game needs: the driver first, else the mode.
  const compatOffered =
    (diagnosis.kind === 'opengl_unsupported' || diagnosis.kind === 'graphics_driver') &&
    oneClick.compat !== undefined &&
    oneClick.compatRetry !== true;
  const first = solution?.action;
  // The helper's button stands in its answer, not again in the row.
  const shown = (
    first === undefined
      ? diagnosis.actions
      : [first, ...diagnosis.actions.filter((a) => a !== first)]
  ).filter((a) => available(a) && a !== answer?.action);
  // Through the queue in "Downloads", as any mod: the worlds are copied first.
  const putIn = (mod: ModsFix) =>
    enqueueContent(instance.id, mod.title, {
      kind: 'mods',
      version: mod.versionId,
      ...(mod.replaces === null ? {} : { replaces: mod.replaces }),
    })
      .then((job) => whenContentOver(job))
      .then((job) => {
        if (job?.state === 'done') return true;
        if (job?.error) throw job.error as unknown;
        // The player stopped it in "Downloads".
        return false;
      });
  const oneClickFix = (action: CrashAction): Promise<unknown> | null => {
    if (action === 'disable_mod' && disabled !== null)
      return ipc.modsSetEnabled(instance.id, `mods/${disabled}`, false).then(() => {
        setTurnedOff(disabled);
        setBackOn(false);
      });
    if (action === 'raise_memory' && oneClick.memoryMib !== undefined)
      return ipc.updateInstanceSettings({
        instanceId: instance.id,
        maxHeapMib: oneClick.memoryMib,
        resolution: instance.resolution,
        memoryAuto: false,
      });
    if (action === 'save_memory' && saver !== null) return putIn(saver);
    if (action === 'install_java' && oneClick.javaMajor !== undefined)
      return ipc
        .useLauncherJava({ instanceId: instance.id, major: oneClick.javaMajor })
        .then(() => repair.run());
    // The other backend: saved for the installation, then the game again.
    if (action === 'switch_graphics' && oneClick.graphics !== undefined)
      return ipc
        .updateInstanceSettings({
          instanceId: instance.id,
          maxHeapMib: instance.maxHeapMib,
          resolution: instance.resolution,
          graphics: oneClick.graphics,
        })
        .then(() => {
          onPlay?.(instance.id);
        });
    // The data out of a cloud or read-only folder: the launcher restarts by itself.
    if (action === 'move_data') return ipc.moveDataToSafety();
    // Compatibility mode: turned on for the installation, then the game again.
    if (action === 'compat_mode' && oneClick.compat !== undefined)
      return ipc
        .updateInstanceSettings({
          instanceId: instance.id,
          maxHeapMib: instance.maxHeapMib,
          resolution: instance.resolution,
          compat: true,
        })
        .then(() => {
          onPlay?.(instance.id);
        });
    // The sandbox off for this installation only, then the game again.
    if (action === 'without_sandbox')
      return ipc
        .updateInstanceSettings({
          instanceId: instance.id,
          maxHeapMib: instance.maxHeapMib,
          resolution: instance.resolution,
          sandbox: false,
        })
        .then(() => {
          onPlay?.(instance.id);
        });
    return null;
  };
  const runFix = (action: CrashAction, work: Promise<unknown>, then?: () => void) => {
    setFixing(true);
    setWorking(action);
    setFixError(null);
    work
      .then((went) => {
        if (went === false) return;
        setFixed({ run: run.runId, action });
        then?.();
      })
      .catch((e: unknown) => {
        setFixError(describeIpcError(e));
      })
      .finally(() => {
        setFixing(false);
        setWorking(null);
      });
  };
  const turnBackOn = () => {
    if (turnedOff === null) return;
    setFixing(true);
    setFixError(null);
    ipc
      .modsSetEnabled(instance.id, `mods/${turnedOff}.disabled`, true)
      .then(() => {
        setTurnedOff(null);
        setBackOn(true);
        setFixed(null);
      })
      .catch((e: unknown) => {
        setFixError(describeIpcError(e));
      })
      .finally(() => {
        setFixing(false);
      });
  };
  // A change of the mods within the week: "Put back as it was".
  const point = useRestorePoint(instance.id, run.runId);

  const act = (action: CrashAction) => {
    const work = oneClickFix(action);
    if (work !== null) {
      runFix(action, work);
      return;
    }
    const folder = folders[action];
    if (folder !== undefined) void openFolder.run(folder);
    else if (action === 'repair')
      void repair.run().then((started) => {
        if (started !== undefined) setRepairing(true);
      });
    else if (action === 'backups') onOpenBackups();
    else if (action === 'update_driver') setDriver(true);
    else if (action === 'update_mod' && fix?.pinned === true && fix.installed !== null) {
      // "Unpin and update": the pin goes first, then the update opens.
      const installed = fix.installed;
      setWorking(action);
      ipc
        .modsPin(instance.id, installed, false)
        .then(() => {
          setAdding(fix);
        })
        .catch((e: unknown) => {
          setFixError(describeIpcError(e));
        })
        .finally(() => {
          setWorking(null);
        });
    } else if (action === 'update_mod') setAdding(fix);
    else onEditSettings();
  };

  const blocked = (action: CrashAction): boolean =>
    ((action === 'repair' || action === 'install_java') && (busy || repair.pending || repairing)) ||
    ((action === 'disable_mod' ||
      action === 'raise_memory' ||
      action === 'save_memory' ||
      action === 'switch_graphics' ||
      action === 'compat_mode' ||
      action === 'without_sandbox' ||
      action === 'move_data') &&
      (busy || fixing)) ||
    (action === 'install_java' && fixing) ||
    (folders[action] !== undefined && openFolder.pending);

  // Asked for in the uninstaller: once the catalog has answered, the button is pressed
  // here. A pinned mod and a fix that is not on offer any more wait for the player.
  const pressed = useRef(false);
  const ready =
    press !== null &&
    available(press) &&
    !blocked(press) &&
    !(press === 'update_mod' && fix?.pinned === true);
  const pressNow = useRef<() => void>(() => undefined);
  useEffect(() => {
    pressNow.current = () => {
      if (press === null) return;
      const work = press === 'update_mod' && fix !== null ? putIn(fix) : oneClickFix(press);
      if (work === null) {
        act(press);
        return;
      }
      // The other graphics start the game themselves, a repair is waited for in the bar.
      const plays = PLAYS_AFTER.includes(press);
      runFix(
        press,
        work,
        plays
          ? () => {
              onPlay?.(instance.id);
            }
          : undefined,
      );
    };
  });
  useEffect(() => {
    if (!ready || pressed.current) return;
    pressed.current = true;
    pressNow.current();
  }, [ready]);

  const label = (action: CrashAction): string => {
    if (action === 'update_mod' && fix !== null && otherLoader && instance.loader !== null)
      return strings.mods.problems.replace({
        loader:
          (strings.mods.loaderNames as Record<string, string | undefined>)[instance.loader.kind] ??
          instance.loader.kind,
      });
    if (action === 'update_mod' && fix !== null)
      return (
        fix.installed === null ? t.installMod : fix.pinned === true ? t.unpinAndUpdate : t.updateMod
      )({ title: fix.title });
    if (action === 'disable_mod' && modName !== '') return t.disableMod({ name: modName });
    if (action === 'raise_memory' && oneClick.memoryMib !== undefined)
      return t.raiseMemory({ memory: formatBytes(oneClick.memoryMib * 1024 * 1024) });
    if (action === 'install_java' && oneClick.javaMajor !== undefined)
      return t.installJava({ major: oneClick.javaMajor });
    if (action === 'switch_graphics' && oneClick.graphics !== undefined)
      return t.switchGraphics({ backend: backendNames[oneClick.graphics] });
    return t.actions[action];
  };

  // Fixed: the next step is the game again, so Play is the one main button and the report
  // goes down to the quiet words.
  const fixedNow =
    onPlay !== undefined &&
    (done === 'disable_mod' || done === 'raise_memory' || done === 'save_memory');

  // Two buttons, the main action and Fenek, and one line of quiet words under them (the owner,
  // 2026-12-24): players passed a "⋯" by, and a list of every action was too much. The
  // folders, the log and the site's page open from "Details".
  // The report is the main action where the analysis has no cause.
  // So it is for a game crash without mods: the player has nothing to
  // remove, so the cause is almost always ours or the device's. 26.4 on phones closed at
  // start ("Loading JNA") for days, and with the report in a "⋯" nobody sent one.
  // So it is for a crash in our own code, whatever the game was running: only we can fix
  // it, and 1.2.3's crashes drawing an entity through the skins mod came with no report.
  const reportFirst =
    fixedIn === null &&
    !eased &&
    (unexplained ||
      diagnosis.ours === true ||
      (diagnosis.kind === 'game_crash' && instance.loader === null));
  // A crash in a world: its own fixes (stop the broken thing, the world's copy) come first.
  const worldFirst = diagnosis.inWorld?.world !== undefined;
  // A crash we have few reports of asks for one: with the main button, unless an
  // action fixes something; then the report is the first of the quiet words.
  const wanted =
    !eased &&
    !reportFirst &&
    !worldFirst &&
    REPORT_KINDS.includes(diagnosis.kind) &&
    fixedIn === null &&
    solution === null &&
    !(known !== null && known.run === run.runId && known.enough);
  const repairs = shown.filter((action) => !OPENS.includes(action)).slice(0, 1);
  // A folder fixes nothing: it waits with the log's lines.
  const steps = shown.filter((action) => !(action in folders));
  const main = steps.slice(0, 1);
  // Fenek's answer brings its own button, the main one.
  const answerActs = answer?.action !== undefined && available(answer.action);
  const visible =
    eased || reportFirst || worldFirst || fixedIn !== null || answer !== null || fixedNow
      ? []
      : wanted
        ? repairs
        : main;
  // The main one, unless a button that fixes something is there; turning the sandbox off
  // never is that.
  const reportMain = !visible.some((action) => action !== 'without_sandbox');
  const tucked = shown.filter((action) => !visible.includes(action));
  const wayOf = (action: CrashAction): Way => ({
    key: action,
    icon: actionIcons[action] ?? 'wrench',
    label: label(action),
    disabled: blocked(action),
    onClick: () => {
      act(action);
    },
  });
  const others = tucked.filter((action) => !(action in folders)).map(wayOf);
  const report: Way = {
    key: 'report',
    icon: 'send',
    label: strings.reports.offerShort,
    onClick: () => {
      setReporting(true);
    },
  };
  const reported = (reportFirst || wanted) && !answerActs && !fixedNow && reportMain;
  // The two buttons are taken by a broken world's own fixes, or by "Play again" and what
  // it goes back on: Fenek is a word under them then, and the report waits in "Details".
  const taken = worldFirst || fixedNow || eased;
  const ways: Way[] = taken ? [] : [...others.slice(0, 1), ...(reported ? [] : [report])];
  const files: Way[] = [
    ...(taken && !reported && !eased ? [report] : []),
    ...others.slice(taken ? 0 : 1),
    ...tucked.filter((action) => action in folders).map(wayOf),
    {
      key: 'log',
      icon: 'link',
      label: strings.logShare.action,
      onClick: () => {
        setSharing(true);
      },
    },
    {
      key: 'site',
      icon: 'help',
      label: t.moreOnSite,
      onClick: () => {
        setLinkError(null);
        ipc.openCrashHelp(diagnosis.kind, language()).catch((e: unknown) => {
          setLinkError(describeIpcError(e));
        });
      },
    },
  ];
  /** Opens Fenek's chat with what the analysis found written in: the game, the
   * cause, the library a crash outside Java names and the mods it points at, never a
   * folder or a nick; Fenek's answer on
   * the card, when there is one, joins the conversation. */
  const askAboutCrash = () => {
    const f = strings.friends.fenek;
    const game = [instance.versionId, instance.loader?.kind].filter(Boolean).join(' ');
    const mods = diagnosis.suspects
      .filter((mod) => /^[\p{L}\p{N} _.+'’()-]{1,60}$/u.test(mod))
      .slice(0, 5);
    askFenek(
      [
        f.crashGame({ version: game }),
        f.crashQuestion({ cause: text.title }),
        namesFile(diagnosis) && text.cause,
        mods.length > 0 && f.crashMods({ mods: mods.join(', ') }),
        f.crashWhat,
      ]
        .filter(Boolean)
        .join(' '),
      answer?.cause ?? '',
    );
  };
  // Where more memory can be given, the general words say that first.
  const generalFix =
    saver !== null && oneClick.memoryMib === undefined
      ? t.memorySaveFix({ mod: saver.title })
      : compatOffered
        ? t.compatFix
        : text.fix;
  const fixText = solution === null ? generalFix : solution.text;
  const place = crashPlace(diagnosis);
  const facts = [
    run.exitCode !== null && t.exitCode({ code: run.exitCode }),
    run.signal !== null && t.signal({ signal: run.signal }),
    diagnosis.report !== null && t.report({ file: diagnosis.report }),
  ]
    .filter(Boolean)
    .join(' · ');

  // A game closed while it still loaded needs only another start and patience.
  const unfinished =
    onPlay !== undefined &&
    diagnosis.kind === 'not_responding' &&
    diagnosis.details.area === 'loading' &&
    fixedIn === null;
  const playAgain = onPlay !== undefined && (
    <Button
      variant="primary"
      size="small"
      disabled={busy || fixing}
      onClick={() => {
        onPlay(instance.id);
      }}
    >
      <Icon name="play" size={14} /> {t.playAgain}
    </Button>
  );
  const again = fixedNow && playAgain;
  const phone = onPhone();
  const [lead, lastWord] = lastWordOf(text.cause);
  const reportButton = (reportFirst || wanted) && !fixedNow && reportMain && (
    <Button
      variant="primary"
      size="small"
      onClick={() => {
        setReporting(true);
      }}
    >
      {wanted ? strings.reports.offerShort : strings.reports.offer}
    </Button>
  );

  // A crash nothing here fixes has Fenek alone.
  const fenekLook = taken
    ? 'ghost'
    : fixedIn === null && !unfinished && visible.length === 0 && !reportFirst && !wanted
      ? 'primary'
      : 'secondary';
  const helperCard = offersHelper && (
    <CrashHelper
      key={`helper ${run.runId}`}
      instanceId={instance.id}
      runId={run.runId}
      kind={diagnosis.kind}
      signature={signature}
      outcome={helper}
      onOutcome={(outcome) => {
        setHelped({ run: run.runId, outcome });
      }}
      action={
        answer?.action !== undefined && answerActs ? (
          <Button
            variant="primary"
            size="small"
            onClick={() => {
              if (answer.action !== undefined) act(answer.action);
            }}
            disabled={blocked(answer.action)}
            aria-busy={working === answer.action || undefined}
          >
            {label(answer.action)}
          </Button>
        ) : (
          reportButton
        )
      }
      look={fenekLook}
      onMore={askAboutCrash}
    />
  );
  // Its answer stands over the buttons; the offer to ask is one of them.
  const helperSaid =
    helper?.outcome === 'answer' || helper?.outcome === 'report' || helper?.outcome === 'limit';

  // One Fenek on the card: where the helper is offered it is Fenek, until it can answer
  // no more; none until the known solutions were looked in, so the button does not
  // change under the player's press.
  const askButton = (
    <>
      {((looked && !offersHelper) ||
        helper?.outcome === 'report' ||
        helper?.outcome === 'limit') && (
        <Button size="small" variant={fenekLook} onClick={askAboutCrash}>
          {fenekLook !== 'ghost' && <FenekAvatar size={phone ? 22 : 18} />}
          {strings.friends.fenek.crashAsk}
        </Button>
      )}
      {!helperSaid && helperCard}
    </>
  );

  const search = (
    <CrashSearchOffer
      instanceId={instance.id}
      runId={run.runId}
      busy={busy}
      world={diagnosis.inWorld?.folder}
      worldName={diagnosis.inWorld?.world}
      onStarted={onSearch}
    />
  );

  const content = (
    <>
      {/* One line: the cause; what to do waits behind "?". */}
      <p className={styles.lead}>
        {lead}
        {/* The "?" never stands alone on a line: it wraps with the last word. */}
        <span className={styles.lastWord}>
          {lastWord}{' '}
          <HelpTip label={t.fix}>
            <span lang={solution?.lang} dir="auto">
              {fixText}
            </span>
            {solution !== null && <span className={styles.tipNote}> {t.known}</span>}
            {offersHelper && answer === null && (
              <p className={styles.tipNote}>{t.helper.privacy}</p>
            )}
          </HelpTip>
        </span>
      </p>
      {fixedIn !== null && <p className={styles.fixedIn}>{t.fixedIn({ version: fixedIn })}</p>}
      {run.untrusted === true && (
        <Notice tone="info">
          <p>
            <strong>
              {t.notes}: {t.untrustedTitle}
            </strong>
          </p>
          <p>{t.untrustedFix}</p>
        </Notice>
      )}
      {diagnosis.notes.map((note, index) => {
        const found = crashText(note);
        return (
          <Notice key={index} tone="info">
            <p>
              <strong>
                {t.notes}: {found.title}
              </strong>
            </p>
            <p>{found.cause}</p>
            <p>{found.fix}</p>
          </Notice>
        );
      })}
      <CrashChanges
        key={`changes ${run.runId}`}
        instance={instance}
        diagnosis={diagnosis}
        busy={busy}
        onOpenBackups={onOpenBackups}
      />
      {helperSaid && helperCard}
      {/* What a button did stands by the buttons, not below the list: on a phone that is
          past the screen's edge. */}
      {done === 'disable_mod' && turnedOff !== null && (
        <Notice
          tone="info"
          actions={
            <>
              {again}
              <Button size="small" disabled={busy || fixing} onClick={turnBackOn}>
                {t.modOn}
              </Button>
            </>
          }
        >
          <p dir="auto">{t.modOff({ name: modName })}</p>
        </Notice>
      )}
      {backOn && (
        <Notice tone="info">
          <span dir="auto">{t.modBackOn({ name: modName })}</span>
        </Notice>
      )}
      {done === 'raise_memory' && oneClick.memoryMib !== undefined && (
        <Notice tone="info" actions={again}>
          {t.memoryRaised({ memory: formatBytes(oneClick.memoryMib * 1024 * 1024) })}
        </Notice>
      )}
      {done === 'save_memory' && saver !== null && (
        <Notice tone="info" actions={again}>
          <span dir="auto">{t.memorySaved({ mod: saver.title })}</span>
        </Notice>
      )}
      {done === 'install_java' && oneClick.javaMajor !== undefined && (
        <Notice tone="info">{t.javaChosen({ major: oneClick.javaMajor })}</Notice>
      )}
      {done === 'switch_graphics' && oneClick.graphics !== undefined && (
        <Notice tone="info">
          {t.graphicsChosen({ backend: backendNames[oneClick.graphics] })}
        </Notice>
      )}
      {done === 'compat_mode' && <Notice tone="info">{t.compatOn}</Notice>}
      {done === 'without_sandbox' && <Notice tone="info">{t.sandboxOff}</Notice>}
      {oneClick.compatRetry === true && (
        <Notice tone="info">{oneClick.compat === 'fast' ? t.compatAuto : t.compatRetry}</Notice>
      )}
      {fixError !== null && <Notice tone="danger">{fixError}</Notice>}
      {repairing && <Notice tone="info">{t.repairStarted}</Notice>}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {linkError !== null && <Notice tone="danger">{linkError}</Notice>}
      {/* Turning the sandbox off is never the main action: a harmful mod could
            crash the game on purpose to make a child press it. Fenek is always there to ask. */}
      <div className={styles.actions}>
        {fixedIn !== null && (
          <Button variant="primary" size="small" onClick={openUpdate}>
            {t.updateLauncher}
          </Button>
        )}
        {(unfinished || eased) && !fixedNow && playAgain}
        {eased && (
          <Button size="small" onClick={report.onClick}>
            {report.label}
          </Button>
        )}
        {answer === null && reportMain && reportButton}
        {visible.map((action, index) => (
          <Button
            key={action}
            variant={index === 0 && action !== 'without_sandbox' ? 'primary' : 'secondary'}
            size="small"
            onClick={() => {
              act(action);
            }}
            disabled={blocked(action)}
            aria-busy={working === action || undefined}
          >
            {label(action)}
          </Button>
        ))}
        {!taken && askButton}
      </div>
      <div className={styles.links}>
        {taken && askButton}
        {ways.map((way) => (
          <Button
            key={way.key}
            variant="ghost"
            size="small"
            disabled={way.disabled}
            onClick={way.onClick}
          >
            {way.label}
          </Button>
        ))}
        {!eased && search}
        <Button
          variant="ghost"
          size="small"
          aria-expanded={more}
          onClick={() => {
            setMore(!more);
          }}
        >
          {t.details} <Icon name="chev" size={14} />
        </Button>
      </div>
      {more && (
        <div ref={details} className={styles.details}>
          {(place.what !== null || place.where !== null) && (
            <p className={styles.muted} dir="auto">
              {[place.what, place.where].filter((v) => v !== null).join(' · ')}
            </p>
          )}
          {diagnosis.suspects.length > 0 && (
            <p className={styles.muted} dir="auto">
              {t.suspects({ mods: diagnosis.suspects.join(', ') })}
            </p>
          )}
          {facts !== '' && <p className={styles.muted}>{facts}</p>}
          {diagnosis.evidence.length > 0 && (
            <LogLines lines={diagnosis.evidence} className={styles.evidence} />
          )}
          <div className={styles.ways}>
            <Ways ways={files} />
          </div>
        </div>
      )}
      {point !== null && (
        <Notice tone="warning">
          <p>{t.afterUpdate}</p>
          <UndoChange instanceId={instance.id} point={point} held={busy} />
        </Notice>
      )}
      {/* The helper's answer asks "Did it help?" itself. */}
      {answer === null && done !== null && (
        <ExplanationFeedback key={run.runId} diagnosis={diagnosis} />
      )}
      {adding !== null && (
        <AddDialog
          target={{
            instance,
            versionId: adding.versionId,
            title: adding.title,
            kind: 'mod',
            replaces: adding.replaces,
            world: null,
          }}
          // Opened by itself, it must not take a key still held from the window before.
          initialFocus={install ? 'dialog' : undefined}
          onClose={() => {
            setAdding(null);
          }}
          onDone={() => {
            setFound(null);
          }}
        />
      )}
      {driver && (
        <DriverDialog
          maker={driverMaker(diagnosis.details.vendor)}
          crash={diagnosis.details.vendor ?? 'other'}
          onClose={() => {
            setDriver(false);
          }}
        />
      )}
      {reporting && (
        <ReportDialog
          subject={{ type: 'game', runId: run.runId, instanceId: instance.id }}
          onClose={() => {
            setReporting(false);
          }}
        />
      )}
      {sharing && (
        <LogShareDialog
          subject={{ type: 'run', runId: run.runId, instanceId: instance.id }}
          cause={{ title: text.title, fix: `${text.cause} ${text.fix}` }}
          onClose={() => {
            setSharing(false);
          }}
        />
      )}
    </>
  );
  // In the window after a crash the window itself is the card: its title says the cause.
  if (bare)
    return (
      <div className={styles.bare}>
        {head !== undefined && <div className={styles.head}>{head}</div>}
        {content}
      </div>
    );
  return (
    // Inside the installation's section, under its name (h3).
    <Panel
      title={t.title}
      level={4}
      asideAtTitle
      aside={<StatusBadge tone="danger" label={text.title} dot={false} />}
    >
      {content}
    </Panel>
  );
}
