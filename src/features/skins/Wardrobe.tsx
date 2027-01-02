import { Loading } from '../../components/Loading';
import {
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { Button } from '../../components/Button';
import { MicrosoftMark } from '../../components/MicrosoftMark';
import { Icon } from '../../components/Icon';
import { FailedCard, RetryButton } from '../../components/LoadFailed';
import { Notice } from '../../components/Notice';
import { Screen } from '../../components/Screen';
import type {
  Trophy,
  BasedOn,
  CatalogEntry,
  CatalogReportReason,
  Closet,
  LauncherAccountView,
  McPerson,
  McSkinProblem,
  McSkinSource,
  PickedTexture,
  ProfileRef,
  SkinKind,
  SkinsProblem,
  WardrobeChange,
  WardrobeItem,
  WardrobeSet,
  DecorMine,
} from '../../lib/contracts';
import { ipc, skinsProblem } from '../../lib/ipc';
import { markStep } from '../../lib/onboarding';
import { strings } from '../../lib/strings';
import { shortWhen } from '../../lib/time';
import { ByNick } from './ByNick';
import { Catalog } from './Catalog';
import { DecorPicker, DecorStage } from './Decor';
import {
  NO_LOOKS,
  pushedByLocked,
  removeTriedTrophy,
  sameTrophies,
  trophiesOf,
  useTrophyView,
  wearableTrophiesOf,
  withWornTrophies,
} from '../achievements/trophies';
import {
  decorName,
  decorOpen as decorOpenFor,
  decorTitle,
  handOverDecor,
  removeTriedDecor,
  sameDecorSet,
  takeHandedDecor,
  useDecorCatalog,
  wearableDecorOf,
  withWornDecor,
} from './decorData';
import { Create, type CreateStart, type CreateTrial } from './Create';
import { CreateSessionStore } from './createKit';
import { launcherCreate } from './launcherCreate';
import { catalogAuthor, catalogWardrobeName, licenseName, sentProblemText } from './catalogEntries';
import { type Draft, durationsToSend, newDraft, pickedOf, trialTexture } from './draft';
import { type EditorStart, SkinEditor } from './editor/SkinEditor';
import { type AnimationImport, IMPORT_MAX_BYTES, animatedKind } from './editor/animated';
import { openPng, readDataUrl } from './editor/io';
import { NewSkin } from './NewSkin';
import { MinecraftTab } from './MinecraftTab';
import { TryBar, type TryAction, type TryLockedItem } from './TryBar';
import {
  firstMcAccount,
  mcProblemText,
  mcSkinProblem,
  shrinksForMinecraft,
  wearInMinecraft,
} from './minecraft';
import { ownSkinChanged } from './ownSkin';
import { SendToCatalog, type ToSend } from './SendToCatalog';
import type { Outfit } from './SkinStage';
import styles from './Skins.module.css';
import { DEFAULT_FRAME_MS, type Texture, cutFrames, loadImage, looksSlim } from './textures';
import { PICKED_NAME } from './fixFile';
import { pickFixed, takeFixed } from './takeFixed';
import { useTextures } from './useTextures';
import { GuestBar } from './GuestBar';
import { SHOWCASE_PICTURES, showcaseCloset, showcaseOf } from './showcase';
import { Picture, UploadCard, WardrobeCard } from './WardrobeCard';
import {
  type Trial,
  type WardrobeSort,
  type WardrobeTab,
  WARDROBE_SORTS,
  WARDROBE_TABS,
  chipsOf,
  closetOf,
  displayName,
  keepLastCloset,
  lastCloset,
  isTried,
  room,
  sameTexture,
  sortedEntries,
  textureOf,
  toggleItem,
  toggleSet,
  trialChanges,
  trialPieces,
  blockedLine,
  uploadsLine,
  wardrobeName,
  nameFromFile,
} from './closet';

/** The largest file the core imports (a GIF or APNG before it becomes a strip). */
const DROP_MAX_BYTES = 8 * 1024 * 1024;
/** Files that can be dropped: the core checks what they really are. */

/** Top-level tabs: Wardrobe groups Skins/Capes/Sets as sub-chips so all 5 tabs stay on one line. */
type Tab = 'wardrobe' | 'decor' | 'catalog' | 'create' | 'minecraft';
const NO_TROPHIES: readonly Trophy[] = [];
const TABS: readonly Tab[] = ['wardrobe', 'decor', 'catalog', 'create', 'minecraft'];

/** The hashes whose pictures the screen shows: the character's first (and what is
 * tried on from the catalog), then the tab's cards in their order, then the rest. */
/** Whether two JSON values are the same, whatever the order of their keys. */
function sameJson(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const ka = Object.keys(a).filter((k) => (a as Record<string, unknown>)[k] !== undefined);
  const kb = Object.keys(b).filter((k) => (b as Record<string, unknown>)[k] !== undefined);
  return (
    ka.length === kb.length &&
    ka.every((k) => sameJson((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k]))
  );
}

function picturesWanted(
  closet: Closet,
  tab: WardrobeTab,
  sort: WardrobeSort,
  fromCatalog: CatalogEntry | null,
): string[] {
  const hashes: string[] = [];
  const add = (texture: { hash: string } | null) => {
    if (texture !== null) hashes.push(texture.hash);
  };
  if (fromCatalog !== null) add(fromCatalog.texture);
  add(closet.worn.skin);
  add(closet.worn.cape);
  const items = closet.items.filter((item) => item.kind === tab);
  for (const item of sortedEntries(items, sort)) add(item.texture);
  if (tab === 'set') {
    for (const set of sortedEntries(closet.sets, sort)) {
      add(set.skin);
      add(set.cape);
    }
  }
  for (const item of closet.items) add(item.texture);
  for (const set of closet.sets) {
    add(set.skin);
    add(set.cape);
  }
  return hashes;
}

interface Props {
  /** The launcher account's nick, over the character's head. */
  nick: string;
  /** A file tried on before the account was signed in, kept by the core as a picked
   * one: the wardrobe opens on its screen. */
  picked?: PickedTexture | null | undefined;
  /** A catalog entry tried on before the account was signed in: the wardrobe opens
   * on the catalog with it tried on. */
  entry?: CatalogEntry | null | undefined;
  /** The picked file or entry is open, so it is not opened again. */
  onPickedOpened?: (() => void) | undefined;
  /** The screen's one-time hint, under the head. */
  hint?: ReactNode;
  /** The saved Microsoft accounts, whose skin in Minecraft itself can change. */
  mcAccounts?: readonly McPerson[];
  /** Who the launcher plays as: the Microsoft account changes go to first. */
  played?: ProfileRef | null;
  /** The launcher account's id, used to scope the in-memory Create session. */
  accountId?: string | null | undefined;
  /** Account-scoped holder keeping Create's variants across screen switches. */
  createSession?: CreateSessionStore | undefined;
  /** The launcher account while it is not signed in: the wardrobe then holds
   * our own skins and capes to try on, and keeping or wearing asks to sign in. */
  guest?: LauncherAccountView | null;
  /** Before the account's window opens: a file of what is tried on, for the wardrobe
   * to open on once signed in. */
  onHandOver?: ((picked: PickedTexture | null) => void) | undefined;
  /** Before the account's window opens: the catalog entry tried on. */
  onHandOverEntry?: ((entry: CatalogEntry) => void) | undefined;
  /** The Create session of the screen before signing in (its id), whose tried
   * set the wardrobe opens "Create" on once signed in. */
  createFrom?: string | null | undefined;
  /** Before the account's window opens: a set made in "Create" is tried on, so its
   * session (by this id) goes with it. */
  onHandOverCreate?: ((sessionId: string) => void) | undefined;
}

/**
 * The Skins tab for a signed-in launcher account (board A-Wardrobe): the
 * character on the left; on the right the wardrobe the account keeps on every computer,
 * skins, capes and sets to try on and wear (never an upload), and new ones from a file
 * or another player's nick, looked at on their own screen (board A-SkinNew).
 */
export function Wardrobe({
  nick,
  picked: handed = null,
  entry: handedEntry = null,
  onPickedOpened,
  hint,
  mcAccounts = [],
  played = null,
  accountId = null,
  createSession,
  guest = null,
  onHandOver,
  onHandOverEntry,
  createFrom = null,
  onHandOverCreate,
}: Props) {
  const s = strings.accounts.skins;
  const w = s.wardrobe;
  const [localSession] = useState(() => new CreateSessionStore());
  const session = createSession ?? localSession;
  const sessionId = accountId ?? nick;
  const [savedCreate] = useState(() =>
    handed !== null || handedEntry !== null
      ? null
      : createFrom !== null
        ? session.carry(createFrom, sessionId)
        : session.get(sessionId),
  );
  const reopenCreate = savedCreate !== null && savedCreate.returnToCreate;
  // Before the account: the wardrobe last read here for a lapsed sign-in, or ours.
  const [guestCloset] = useState(() =>
    guest === null ? null : (lastCloset(accountId) ?? showcaseCloset()),
  );
  const [closet, setCloset] = useState<Closet | null>(guestCloset);
  const [loading, setLoading] = useState(guest === null);
  const [attempt, setAttempt] = useState(0);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<SkinsProblem | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [tab, setTab] = useState<WardrobeTab>(handedEntry?.kind ?? 'skin');
  const [sort, setSort] = useState<WardrobeSort>('worn');
  const [trial, setTrial] = useState<Trial | null>(() => {
    // Ours start with the first skin on the character: signing in opens it to wear.
    if (guestCloset === null || handed !== null || handedEntry !== null) return null;
    const first = guestCloset.items.find((item) => item.kind === 'skin');
    return first === undefined || !SHOWCASE_PICTURES.has(first.texture.hash)
      ? null
      : { of: 'items', skin: first.id, cape: null };
  });
  /** The catalog's tab is open (the closet's tab stays what it was). */
  const [catalogOpen, setCatalogOpen] = useState(handedEntry !== null);
  // The 3D cosmetics: those tried on before signing in come along.
  const [handedDecor] = useState(takeHandedDecor);
  const [decorOpen, setDecorOpen] = useState(handedDecor.length > 0);
  const [decorTried, setDecorTried] = useState<string[] | null>(
    handedDecor.length > 0 ? handedDecor : null,
  );
  const [decorMine, setDecorMine] = useState<DecorMine | null>(null);
  // Tried on without knowing what the account wears (handed over, or before it loaded):
  // once it is known, what is worn stays on in the slots the trial leaves free.
  const decorBlind = useRef(handedDecor.length > 0);
  const trophyBlind = useRef(false);
  // Trophies: those tried on, and the achievements screen they come from.
  const [trophyTried, setTrophyTried] = useState<Trophy[] | null>(null);
  // Worn trophies a locked try-on pushed off by the cap: they come back first.
  const [trophyPushed, setTrophyPushed] = useState<string[]>([]);
  const trophyView = useTrophyView(decorOpen || (decorMine?.trophies.length ?? 0) > 0);
  const decorCatalog = useDecorCatalog(
    decorOpen || decorTried !== null || (decorMine?.worn.length ?? 0) > 0,
  );
  const blindItems =
    typeof decorCatalog === 'object' && decorCatalog !== null ? decorCatalog.items : null;
  useEffect(() => {
    if (decorMine === null) return;
    if (decorBlind.current && blindItems !== null) {
      decorBlind.current = false;
      setDecorTried((prev) => {
        if (prev === null) return null;
        const next = withWornDecor(prev, decorMine.worn, blindItems);
        return sameDecorSet(next, decorMine.worn) ? null : next;
      });
    }
    if (trophyBlind.current) {
      trophyBlind.current = false;
      setTrophyTried((prev) => {
        if (prev === null) return null;
        const next = withWornTrophies(prev, decorMine.trophies);
        return sameTrophies(next, decorMine.trophies) ? null : next;
      });
    }
  }, [decorMine, blindItems]);
  useEffect(() => {
    let live = true;
    ipc
      .skinsDecorMine()
      .then((mine) => {
        if (live) setDecorMine(mine);
      })
      // Without them the stage shows none; the tab can still try them on.
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  /** What is tried on from the catalog, instead of a trial of the wardrobe's. */
  const [fromCatalog, setFromCatalog] = useState<CatalogEntry | null>(handedEntry);
  /** "Create" is open, and has been (it keeps its variants from one visit to the next). */
  const [createOpen, setCreateOpen] = useState(reopenCreate);
  const [createSeen, setCreateSeen] = useState(reopenCreate);
  /** The "Minecraft" tab is open. */
  const [mcOpen, setMcOpen] = useState(false);
  /** What the Minecraft tab shows on the character: worn there now, or a skin it wore. */
  const [mcOutfit, setMcOutfit] = useState<Outfit | null>(null);
  /** The Microsoft account whose Minecraft skin changes. */
  const [mcChosen, setMcChosen] = useState<string | null>(() => firstMcAccount(mcAccounts, played));
  /** Counts changes made from the try bars, for the "Minecraft" tab to ask again. */
  const [mcChanges, setMcChanges] = useState(0);
  const [mcProblem, setMcProblem] = useState<McSkinProblem | null>(null);
  const mcAccount =
    mcAccounts.find((a) => a.id === mcChosen) ??
    mcAccounts.find((a) => a.id === firstMcAccount(mcAccounts, played)) ??
    null;
  /** "Similar" of a kept skin, handed to "Create". */
  const [createStart, setCreateStart] = useState<CreateStart | null>(null);
  /** What is tried on from "Create", drawn here. */
  const [fromCreate, setFromCreate] = useState<CreateTrial | null>(() =>
    reopenCreate ? savedCreate.tried : null,
  );
  /** Incremented when trying on a generated cape so the 3D stage turns to the back. */
  const [showBack, setShowBack] = useState(0);
  useEffect(() => {
    const current = session.get(sessionId);
    if (current === null) return;
    const hasWork =
      current.variants.length > 0 ||
      current.earlier.length > 0 ||
      current.asking !== null ||
      current.text.trim() !== '' ||
      fromCreate !== null;
    session.patch(sessionId, {
      tried: fromCreate,
      returnToCreate: createOpen && hasWork,
    });
  }, [session, sessionId, fromCreate, createOpen]);
  /** What is being sent to the catalog: its dialog is open. */
  const [toSend, setToSend] = useState<ToSend | null>(null);
  /** The report's reasons are open for what is tried on from the catalog. */
  const [reporting, setReporting] = useState(false);
  const [draft, setDraft] = useState<Draft | null>(() => {
    const picked = handed === null ? null : pickedOf(handed);
    return picked === null
      ? null
      : newDraft(picked, picked.kind === 'skin' && picked.slim === true);
  });
  /** The by-nick panel: what it takes first, and a count that opens it anew. */
  const [byNick, setByNick] = useState<{ kind: SkinKind; opened: number } | null>(null);
  const [toHeading, setToHeading] = useState(0);
  /** The editor (stage 4): open with a skin, or with null for a new one. */
  const [editing, setEditing] = useState<{
    start: EditorStart | null;
    /** The catalog entry it is made from: a remix names both authors. */
    basedOn: BasedOn | null;
  } | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const tabs = useRef<HTMLDivElement>(null);
  const byNickButton = useRef<HTMLButtonElement>(null);
  /** What had the focus when an action started, to give it back if the action moved
   * or removed it. */
  const focusBack = useRef<HTMLElement | null>(null);
  /** Counts the by-nick panel's openings and closings: an answer to a panel since closed
   * or opened again is not opened. */
  const byNickAsk = useRef(0);
  const tabsId = useId();
  const sortId = useId();

  const fetched = useTextures(
    closet === null
      ? []
      : picturesWanted(closet, tab, sort, fromCatalog).filter((h) => !SHOWCASE_PICTURES.has(h)),
  );
  const urls = useMemo(
    () => (guest === null ? fetched : new Map([...fetched, ...SHOWCASE_PICTURES])),
    [guest, fetched],
  );

  useEffect(() => {
    if (guest !== null) return;
    let live = true;
    ipc
      .skinsWardrobe()
      .then((answer: unknown) => {
        if (!live) return;
        const read = closetOf(answer);
        if (read === null) setProblem('server');
        else setCloset(read);
      })
      .catch((e: unknown) => {
        if (live) setProblem(skinsProblem(e));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
    // Signed in or not is the screen's key: it does not change while this one lives.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [attempt]);

  // The wardrobe as last read stays on this computer for an account signed out on its own.
  useEffect(() => {
    if (guest === null && accountId !== null && closet !== null) keepLastCloset(accountId, closet);
  }, [guest, accountId, closet]);

  // The handed file is open now: it is not opened again on the next visit. One handed
  // over later, before signing in, is for the wardrobe that opens once signed in.
  const [openedHanded] = useState(handed !== null || handedEntry !== null || createFrom !== null);
  useEffect(() => {
    if (openedHanded) onPickedOpened?.();
  }, [openedHanded, onPickedOpened]);

  // A new view (the new skin's screen, or back to the wardrobe) starts at its title.
  useEffect(() => {
    if (toHeading > 0) heading.current?.focus();
  }, [toHeading]);

  // An action that moved the focused card keeps its focus; one that removed it (or
  // closed the fitting) sends it to the tab shown.
  useLayoutEffect(() => {
    const was = focusBack.current;
    if (was === null || busy) return;
    focusBack.current = null;
    const active = document.activeElement;
    if (active !== null && active !== document.body) return;
    if (was.isConnected) was.focus();
    else tabs.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
  }, [closet, trial, fromCatalog, fromCreate, busy]);

  // A picked skin's arms: what the file looks like it has (one taken by nick comes
  // with its owner's).
  const guessSrc =
    draft !== null && draft.picked.kind === 'skin' && draft.picked.slim === null
      ? draft.picked.preview
      : null;
  useEffect(() => {
    if (guessSrc === null) return;
    let live = true;
    loadImage(guessSrc)
      .then((image) => {
        if (!live) return;
        setDraft((old) => {
          if (old?.picked.preview !== guessSrc) return old;
          const [first] = cutFrames(image, trialTexture(old));
          if (first === undefined) return old;
          const slim = looksSlim(first);
          return { ...old, slim, slimGuess: slim };
        });
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [guessSrc]);

  const remember = () => {
    const active = document.activeElement;
    focusBack.current = active instanceof HTMLElement && active !== document.body ? active : null;
  };

  const start = () => {
    setBusy(true);
    setDone(null);
    setProblem(null);
    setMcProblem(null);
  };

  const signInButton = useRef<HTMLDivElement>(null);
  /** Keeping and wearing need the launcher account: before it, the screen says so and
   * takes the player to its sign-in, with what is tried on still on. */
  /** The editor's picture kept by the core before the account, to go with signing in. */
  const [edited, setEdited] = useState<PickedTexture | null>(null);
  const needsAccount = (): boolean => {
    if (guest === null) return false;
    setDone(null);
    setProblem('signed_out');
    const button = signInButton.current?.querySelector<HTMLElement>('button') ?? null;
    if (button !== null && typeof button.scrollIntoView === 'function') {
      button.scrollIntoView({ block: 'nearest' });
    }
    button?.focus();
    return true;
  };

  /** Puts a skin on in Minecraft itself; whether it went. `source` may prepare
   * the core's picked file first. */
  const wearMc = async (
    source: McSkinSource | (() => Promise<McSkinSource>),
    line?: string,
  ): Promise<boolean> => {
    if (busy || mcAccount === null) return false;
    remember();
    start();
    try {
      const named = typeof source === 'function' ? await source() : source;
      const worn = await wearInMinecraft(mcAccount, mcAccounts.length > 1, named);
      setMcChanges((n) => n + 1);
      setDone(line ?? worn.line);
      return true;
    } catch (e) {
      setMcProblem(mcSkinProblem(e));
      return false;
    } finally {
      setBusy(false);
    }
  };

  /** Opens a picked or taken file on its own screen. */
  const begin = (answer: PickedTexture | null) => {
    if (answer === null) return;
    const picked = pickedOf(answer);
    if (picked === null) {
      setProblem('server');
      return;
    }
    const slim = picked.kind === 'skin' && (picked.slim ?? closet?.worn.skin?.slim ?? false);
    setDraft(newDraft(picked, slim));
    setByNick(null);
    setTrial(null);
    setFromCatalog(null);
    setFromCreate(null);
    setToHeading((n) => n + 1);
  };

  const pick = async (kind: SkinKind) => {
    start();
    try {
      begin(
        await pickFixed(
          kind,
          kind === 'skin' ? strings.windowTitles.pickSkin : strings.windowTitles.pickCape,
        ),
      );
    } catch (e) {
      setProblem(skinsProblem(e));
    } finally {
      setBusy(false);
    }
  };

  /** The file dropped on a tab's first card, read by the core. */
  const take = async (kind: SkinKind) => {
    start();
    try {
      const [file] = await ipc.droppedFiles(DROP_MAX_BYTES, 0);
      if (file === undefined) return;
      if (!PICKED_NAME.test(file.name)) {
        setProblem('bad_png');
        return;
      }
      if (file.data === null) {
        setProblem('too_large');
        return;
      }
      begin(await takeFixed(kind, file.name, file.data));
    } catch (e) {
      setProblem(skinsProblem(e));
    } finally {
      setBusy(false);
    }
  };

  const openByNick = (kind: SkinKind) => {
    byNickAsk.current += 1;
    setByNick((old) => ({ kind, opened: (old?.opened ?? 0) + 1 }));
  };

  const closeByNick = () => {
    byNickAsk.current += 1;
    setByNick(null);
  };

  /** Asks what a nick wears and opens it; the screen waits meanwhile, so nothing else is
   * picked while the core keeps the answer as this kind's file. */
  const takeByNick = async (kind: SkinKind, nick: string): Promise<SkinsProblem | null> => {
    if (busy) return null;
    const ask = byNickAsk.current;
    start();
    try {
      const answer: unknown = await ipc.skinsByNick(kind, nick);
      if (ask !== byNickAsk.current) return null;
      const picked = pickedOf(answer);
      if (picked === null) return 'server';
      begin(picked);
      return null;
    } catch (e) {
      return ask === byNickAsk.current ? skinsProblem(e) : null;
    } finally {
      setBusy(false);
    }
  };

  /** Sends a change; the wardrobe as it is then. */
  const change = async (next: WardrobeChange, message: string | null): Promise<boolean> => {
    if (busy || needsAccount()) return false;
    remember();
    start();
    try {
      const read = closetOf(await ipc.skinsWardrobeChange(next));
      if (read === null) {
        setProblem('server');
        return false;
      }
      setCloset(read);
      if (next.action === 'wear' || next.action === 'catalogWear') {
        ownSkinChanged();
        markStep('skin');
      }
      setDone(message);
      return true;
    } catch (e) {
      setProblem(skinsProblem(e));
      return false;
    } finally {
      setBusy(false);
    }
  };

  /** "Wear everywhere": Minecraft first (a picked file is gone from the core once the
   * launcher uploads it), then the launcher; nothing more when Minecraft refused. */
  const wearEverywhere = async (
    source: McSkinSource | (() => Promise<McSkinSource>),
    launcher: () => Promise<boolean>,
  ) => {
    // Before the account, "everywhere" asks to sign in first, and Minecraft waits too.
    if (busy || needsAccount() || !(await wearMc(source))) return;
    if (await launcher()) setDone(s.minecraft.wornEverywhere);
  };

  /** Why the last report did not go, in the catalog's words. */
  const [reportProblem, setReportProblem] = useState<string | null>(null);

  /** Reports what is tried on from the catalog: someone else's work, or a picture
   * not fit to show. */
  const reportEntry = async (entry: CatalogEntry, reason: CatalogReportReason) => {
    if (busy || needsAccount()) return;
    remember();
    start();
    setReportProblem(null);
    try {
      await ipc.skinsCatalogReport(entry.id, reason);
      setReporting(false);
      setDone(s.catalog.report.sent);
    } catch (e) {
      setReportProblem(sentProblemText(skinsProblem(e), 'report'));
    } finally {
      setBusy(false);
    }
  };

  const takeOff = async (kind: SkinKind) => {
    if (busy || closet === null || needsAccount()) return;
    remember();
    start();
    try {
      const read = closetOf({ ...closet, worn: await ipc.skinsRemove(kind) });
      if (read === null) {
        setProblem('server');
        return;
      }
      setCloset(read);
      ownSkinChanged();
      setDone(kind === 'skin' ? s.skinRemoved : s.capeRemoved);
    } catch (e) {
      setProblem(skinsProblem(e));
    } finally {
      setBusy(false);
    }
  };

  /** Puts on what is tried on: from the wardrobe, so never an upload. */
  const wearTrial = async (): Promise<boolean> => {
    if (busy || closet === null || needsAccount()) return false;
    const changes = trialChanges(closet, trial);
    remember();
    start();
    let latest = closet;
    let failed = false;
    try {
      for (const next of changes) {
        const read = closetOf(await ipc.skinsWardrobeChange(next));
        if (read === null) {
          setProblem('server');
          failed = true;
          break;
        }
        latest = read;
      }
    } catch (e) {
      setProblem(skinsProblem(e));
      failed = true;
    } finally {
      setBusy(false);
    }
    if (latest !== closet) {
      setCloset(latest);
      ownSkinChanged();
      markStep('skin');
    }
    if (!failed) {
      setTrial(null);
      setDone(w.worn);
    }
    return !failed;
  };

  /** Wears or keeps what is tried on from the catalog: never an upload. */
  const takeFromCatalog = async (wear: boolean): Promise<boolean> => {
    if (fromCatalog === null) return false;
    const done = await change(
      wear
        ? { action: 'catalogWear', id: fromCatalog.id }
        : { action: 'catalogKeep', id: fromCatalog.id, name: catalogWardrobeName(fromCatalog) },
      wear ? w.worn : w.kept,
    );
    if (done) setFromCatalog(null);
    return done;
  };

  /** Keeps the new file in the wardrobe, and wears it if asked (an upload either way). */
  const keepDraft = async (wear: boolean): Promise<boolean> => {
    if (draft === null) return false;
    const frameMs = durationsToSend(draft);
    const name = wardrobeName(draft.name);
    if (frameMs === undefined || name === null) return false;
    const { kind } = draft.picked;
    const ok = await keepPicked(kind, kind === 'skin' && draft.slim, frameMs, name, wear);
    if (!ok) return false;
    setDraft(null);
    setToHeading((n) => n + 1);
    return true;
  };

  /** What is tried on from "Create", drawn by the core into the picked file for
   * Minecraft. */
  const createdSource = (made: CreateTrial) => async (): Promise<McSkinSource> => {
    if (made.recipe === undefined) throw new Error('missing skin recipe');
    const name = wardrobeName(made.title ?? '') || (wardrobeName(s.create.defaultName) ?? '');
    await ipc.skinsCreateTake(made.recipe, name, made.finish ?? null);
    return { from: 'picked', slim: made.recipe.arms === 'slim' };
  };

  /** Keeps (and optionally wears) what is tried on from "Create": a skin, a cape, or a
   * matching set (Option B: uploads both items and saves a Set card without changing worn
   * items when clicking "To wardrobe"). */
  const keepCreated = async (wear: boolean): Promise<boolean> => {
    if (fromCreate === null || closet === null || needsAccount()) return false;
    if (fromCreate.kind === 'cape') {
      if (fromCreate.cape === undefined) return false;
      const name =
        wardrobeName(fromCreate.title ?? '') || (wardrobeName(s.create.defaultCapeName) ?? '');
      const { cape } = fromCreate;
      const ok = await keepPicked('cape', false, null, name, wear, async () => {
        await ipc.skinsCreateCapeTake(cape, name, fromCreate.capeFinish ?? null);
      });
      if (ok) setFromCreate(null);
      return ok;
    }
    if (fromCreate.kind === 'set') {
      if (busy || fromCreate.recipe === undefined || fromCreate.cape === undefined) return false;
      const { recipe, cape } = fromCreate;
      const skinName =
        wardrobeName(fromCreate.title ?? '') || (wardrobeName(s.create.defaultName) ?? '');
      const capeName =
        wardrobeName(fromCreate.title ?? '') || (wardrobeName(s.create.defaultCapeName) ?? '');
      const setName =
        wardrobeName(fromCreate.title ?? '') || (wardrobeName(s.create.defaultSetName) ?? '');
      remember();
      start();
      /** The wardrobe as the server has it after the last step that went through: a
       * later step failing still shows what was kept or worn before it. */
      let latest: Closet | null = null;
      let woreSkin = false;
      try {
        if (!wear) {
          const prevSkinIds = new Set(
            closet.items.filter((i) => i.kind === 'skin').map((i) => i.id),
          );
          const prevCapeIds = new Set(
            closet.items.filter((i) => i.kind === 'cape').map((i) => i.id),
          );
          await ipc.skinsCreateTake(recipe, skinName, fromCreate.finish ?? null);
          let next = closetOf(await ipc.skinsKeep('skin', recipe.arms === 'slim', null, skinName));
          if (next === null) {
            setProblem('server');
            return false;
          }
          latest = next;
          // New, or the same picture kept before (found by the recipe it was drawn from).
          const keptSkin =
            next.items.find((i) => i.kind === 'skin' && !prevSkinIds.has(i.id)) ??
            next.items.find(
              (i) =>
                i.kind === 'skin' &&
                i.recipe != null &&
                'recipe' in i.recipe &&
                sameJson(i.recipe.recipe, recipe),
            );
          await ipc.skinsCreateCapeTake(cape, capeName, fromCreate.capeFinish ?? null);
          next = closetOf(await ipc.skinsKeep('cape', false, null, capeName));
          if (next === null) {
            setProblem('server');
            return false;
          }
          latest = next;
          const keptCape =
            next.items.find((i) => i.kind === 'cape' && !prevCapeIds.has(i.id)) ??
            next.items.find(
              (i) =>
                i.kind === 'cape' &&
                i.recipe != null &&
                'cape' in i.recipe &&
                sameJson(i.recipe.cape, cape),
            );
          const setSpace = room(next, 'set');
          if (keptSkin !== undefined && keptCape !== undefined && setSpace.count < setSpace.limit) {
            const withSet = closetOf(
              await ipc.skinsWardrobeChange({
                action: 'keepSet',
                name: setName,
                skinId: keptSkin.id,
                capeId: keptCape.id,
              }),
            );
            if (withSet !== null) next = withSet;
          }
          setCloset(next);
          setTab('set');
          setDone(w.setSaved);
          setFromCreate(null);
          return true;
        }
        // Wear both skin and cape, keeping each item and saving the pair as a Set when room allows.
        await ipc.skinsCreateTake(recipe, skinName, fromCreate.finish ?? null);
        let next = closetOf({
          ...closet,
          worn: await ipc.skinsUpload('skin', recipe.arms === 'slim', null),
        });
        if (next === null) {
          setProblem('server');
          return false;
        }
        latest = next;
        woreSkin = true;
        if (room(next, 'skin').count < room(next, 'skin').limit) {
          const kept = closetOf(
            await ipc.skinsWardrobeChange({ action: 'keepWorn', kind: 'skin', name: skinName }),
          );
          if (kept !== null) next = kept;
          latest = next;
        }
        await ipc.skinsCreateCapeTake(cape, capeName, fromCreate.capeFinish ?? null);
        next = closetOf({
          ...next,
          worn: await ipc.skinsUpload('cape', false, null),
        });
        if (next === null) {
          setProblem('server');
          return false;
        }
        latest = next;
        if (room(next, 'cape').count < room(next, 'cape').limit) {
          const kept = closetOf(
            await ipc.skinsWardrobeChange({ action: 'keepWorn', kind: 'cape', name: capeName }),
          );
          if (kept !== null) next = kept;
        }
        if (room(next, 'set').count < room(next, 'set').limit) {
          const withSet = closetOf(
            await ipc.skinsWardrobeChange({ action: 'keepSet', name: setName }),
          );
          if (withSet !== null) next = withSet;
        }
        ownSkinChanged();
        markStep('skin');
        setCloset(next);
        setTab('set');
        setDone(w.worn);
        setFromCreate(null);
        return true;
      } catch (e) {
        if (latest !== null) setCloset(latest);
        if (woreSkin) ownSkinChanged();
        setProblem(skinsProblem(e));
        return false;
      } finally {
        setBusy(false);
      }
    }
    if (fromCreate.recipe === undefined) return false;
    // The model's name when there is one and it may be a wardrobe name.
    const name = wardrobeName(fromCreate.title ?? '') || (wardrobeName(s.create.defaultName) ?? '');
    const { recipe } = fromCreate;
    const ok = await keepPicked('skin', recipe.arms === 'slim', null, name, wear, async () => {
      await ipc.skinsCreateTake(recipe, name, fromCreate.finish ?? null);
    });
    if (ok) setFromCreate(null);
    return ok;
  };

  /** Opens a skin in the editor: one from the wardrobe, from "Create", from the
   * catalog (a remix, `basedOn`), or none. */
  const openEditor = async (
    src: string | null,
    name: string,
    basedOn: BasedOn | null = null,
    /** What is known of it; the arms are guessed from the picture otherwise. */
    known: { frameMs: readonly number[]; slim: boolean } | null = null,
  ) => {
    setProblem(null);
    // A picture taken for signing in belongs to the editor session it came from.
    setEdited(null);
    if (src === null) {
      setEditing({ start: null, basedOn: null });
      setToHeading((n) => n + 1);
      return;
    }
    try {
      const opened = await openPng(src);
      if (opened === null) {
        setProblem('bad_png');
        return;
      }
      const notes = (['legacy', 'shrunk'] as const).filter((n) => opened[n]);
      setEditing({
        start: {
          picture: opened.picture,
          frames: opened.frames,
          frameMs: known?.frameMs ?? null,
          slim: known?.slim ?? opened.slim,
          name,
          notes,
          basedOn,
        },
        basedOn,
      });
      setToHeading((n) => n + 1);
    } catch {
      setProblem('bad_png');
    }
  };

  /** Keeps (and wears, if asked) what the editor made: taken in as a dropped file. */
  const keepEdited = async (
    png: string,
    name: string,
    slim: boolean,
    wear: boolean,
    frameMs: number[] | null,
  ) => {
    // A catalog title may be longer than a wardrobe name: cut, not lost.
    const kept =
      wardrobeName(name) ||
      wardrobeName(nameFromFile(name)) ||
      (wardrobeName(s.editor.defaultName) ?? '');
    const data = png.slice(png.indexOf(',') + 1);
    const basedOn = editing?.basedOn?.id ?? null;
    if (guest !== null) {
      // Before the account: the picture is kept by the core to go with signing in.
      // Busy while the core takes it: the editor can't be left or changed meanwhile.
      if (busy) return;
      setBusy(true);
      setEdited(null);
      try {
        const picked = pickedOf(await ipc.skinsTake('skin', 'editor.png', data, basedOn));
        // With what the editor was told: the file holds only the pixels.
        setEdited(
          picked === null
            ? null
            : {
                ...picked,
                name: kept,
                slim,
                frameMs:
                  frameMs?.length === 1
                    ? Array.from({ length: picked.frames }, () => frameMs[0] ?? DEFAULT_FRAME_MS)
                    : (frameMs ?? picked.frameMs),
              },
        );
      } catch {
        // Signing in then opens the wardrobe as it is.
      } finally {
        setBusy(false);
      }
      needsAccount();
      return;
    }
    const ok = await keepPicked('skin', slim, frameMs, kept, wear, async () => {
      await ipc.skinsTake('skin', 'editor.png', data, basedOn);
    });
    if (!ok) return;
    setEditing(null);
    setToHeading((n) => n + 1);
  };

  /** A GIF or animated PNG opened in the editor, read by the core's import (the
   * file it picks is taken again when the editor saves). */
  const importAnimation: AnimationImport = async (file) => {
    if (file.size > IMPORT_MAX_BYTES) throw new Error('too large');
    const url = await readDataUrl(file);
    // The name's ending is all the core reads from it.
    const kind = animatedKind(new Uint8Array(await file.arrayBuffer()));
    const picked = await ipc.skinsTake(
      'skin',
      kind === 'gif' ? 'import.gif' : 'import.png',
      url.slice(url.indexOf(',') + 1),
    );
    // The core's picked file is this one now, not a picture taken for signing in.
    setEdited(null);
    const thinned = picked.notes.find((n) => n.kind === 'everyNth');
    return {
      png: picked.preview,
      frameMs: picked.frameMs,
      from: thinned?.kind === 'everyNth' ? thinned.from : picked.frames,
    };
  };

  const downloadEdited = async (png: string, name: string) => {
    try {
      await ipc.skinsSaveTexture(
        'skin',
        png.slice(png.indexOf(',') + 1),
        name,
        strings.windowTitles.saveSkinFile,
      );
    } catch (e) {
      setProblem(skinsProblem(e));
    }
  };

  /** Uploads the picked file to keep, or to wear and keep; whether it went. */
  const keepPicked = async (
    kind: SkinKind,
    slim: boolean,
    frameMs: number[] | null,
    name: string,
    wear: boolean,
    prepare?: () => Promise<void>,
  ): Promise<boolean> => {
    if (busy || closet === null || needsAccount()) return false;
    const space = room(closet, kind);
    start();
    try {
      if (prepare !== undefined) await prepare();
      let next: Closet | null;
      let message: string = w.kept;
      if (!wear) {
        next = closetOf(await ipc.skinsKeep(kind, slim, frameMs, name));
      } else {
        // Worn first: the upload is what counts; keeping what is worn is not one.
        next = closetOf({ ...closet, worn: await ipc.skinsUpload(kind, slim, frameMs) });
        ownSkinChanged();
        markStep('skin');
        message = w.worn;
        if (next !== null && space.count < space.limit) {
          try {
            const kept = closetOf(
              await ipc.skinsWardrobeChange({ action: 'keepWorn', kind, name }),
            );
            if (kept !== null) next = kept;
            else message = s.newSkin.wornNotSaved;
          } catch (e) {
            message = s.newSkin.wornNotSaved;
            setProblem(skinsProblem(e));
          }
        }
      }
      if (next === null) {
        setProblem('server');
        return false;
      }
      setCloset(next);
      setTab(kind);
      setDone(message);
      return true;
    } catch (e) {
      setProblem(skinsProblem(e));
      return false;
    } finally {
      setBusy(false);
    }
  };

  // One status region for every view, so a message that comes with a new view (a skin
  // kept, back in the wardrobe) is said, not mounted with it.
  const status = (
    <p role="status" className={styles.visuallyHidden}>
      {done}
    </p>
  );

  // The head's actions show while the wardrobe loads too, so the title stays where it is.
  const headActions = (
    <>
      {guest === null && (
        <span className={styles.accountChip} dir="auto">
          {w.account({ nick })}
        </span>
      )}
      <Button
        className={styles.headAction}
        aria-disabled={closet === null || undefined}
        onClick={() => {
          if (closet !== null) void openEditor(null, '');
        }}
      >
        <Icon name="edit" size={18} />
        {s.editor.open}
      </Button>
      <Button
        className={styles.headAction}
        ref={byNickButton}
        aria-expanded={byNick !== null}
        aria-disabled={closet === null || undefined}
        onClick={() => {
          if (closet === null) return;
          if (byNick === null) openByNick(tab === 'cape' ? 'cape' : 'skin');
          else closeByNick();
        }}
      >
        <Icon name="search" size={18} />
        {w.byNick}
      </Button>
    </>
  );

  if (closet === null) {
    return (
      <>
        <Screen title={strings.nav.skins} headingRef={heading} actions={headActions}>
          {loading ? (
            <Loading label={s.loading} />
          ) : (
            <FailedCard
              calm={problem === 'signed_out'}
              title={problem === 'signed_out' ? w.signedOutTitle : strings.loadFailed.title}
              text={s.problems[problem ?? 'server']}
              report={
                problem === 'signed_out' ? null : { category: 'skins', subcategory: 'upload' }
              }
              actions={
                problem === 'signed_out' ? (
                  <Button
                    variant="primary"
                    onClick={() => {
                      ipc
                        .launcherAccountOpen('login', strings.windowTitles.accountLogin)
                        .catch(() => {
                          setProblem('server');
                        });
                    }}
                  >
                    {strings.accounts.launcherSignIn}
                  </Button>
                ) : (
                  <RetryButton
                    onRetry={() => {
                      setLoading(true);
                      setProblem(null);
                      setAttempt((n) => n + 1);
                    }}
                  />
                )
              }
            />
          )}
        </Screen>
        {status}
      </>
    );
  }

  const textureFor = (kind: SkinKind, piece: Closet['worn']['skin']) =>
    textureOf(kind, piece, piece === null ? undefined : urls.get(piece.hash));
  const worn: Outfit = {
    skin: textureFor('skin', closet.worn.skin),
    cape: textureFor('cape', closet.worn.cape),
  };

  /** Before the account, on the file's and the editor's own screens: the sign-in that
   * takes what is there along (the wardrobe asks for it when keeping or wearing). */
  const guestBar = (handing: () => PickedTexture | null) =>
    guest === null ? null : (
      <GuestBar
        account={guest}
        buttonsRef={signInButton}
        onOpen={() => {
          handOverDecor(decorTried ?? []);
          onHandOver?.(handing());
        }}
      />
    );

  if (draft !== null) {
    const space = room(closet, draft.picked.kind);
    return (
      <>
        <NewSkin
          draft={draft}
          worn={worn}
          nick={nick}
          uploads={closet.worn.uploads}
          full={space.count >= space.limit}
          busy={busy}
          problem={problem}
          headingRef={heading}
          onChange={setDraft}
          onCancel={() => {
            setDraft(null);
            setProblem(null);
            setToHeading((n) => n + 1);
          }}
          onKeep={() => void keepDraft(false)}
          onKeepAndWear={() => void keepDraft(true)}
          minecraft={
            mcAccount === null
              ? null
              : {
                  problem: mcProblem === null ? null : mcProblemText(mcProblem),
                  onWear: () => void wearMc({ from: 'picked', slim: draft.slim }),
                  onEverywhere: () =>
                    void wearEverywhere({ from: 'picked', slim: draft.slim }, () =>
                      keepDraft(true),
                    ),
                }
          }
        />
        {status}
        {guestBar(() => draft.picked)}
      </>
    );
  }

  if (editing !== null) {
    const leaveEditor = () => {
      if (busy) return false;
      setEditing(null);
      setEdited(null);
      setProblem(null);
      setToHeading((n) => n + 1);
    };
    return (
      <>
        <Screen
          title={s.editor.title}
          headingRef={heading}
          onBack={leaveEditor}
          back={
            <button
              type="button"
              className={styles.back}
              aria-disabled={busy || undefined}
              onClick={() => {
                leaveEditor();
              }}
            >
              <Icon name="back" size={18} className={styles.mirror} />
              {s.editor.back}
            </button>
          }
        >
          {editing.basedOn !== null && (
            <div className={styles.remixNote}>
              <p className={styles.tryTitle} dir="auto">
                {s.editor.remixOf({ title: editing.basedOn.title })}
              </p>
              <BaseCredit base={editing.basedOn} />
              <p className={styles.hint}>{s.editor.remixRule}</p>
            </div>
          )}
          {guestBar(() => edited)}
          <SkinEditor
            texts={s.editor}
            start={editing.start}
            busy={busy}
            message={problem === null ? null : { tone: 'danger', text: s.problems[problem] }}
            time={(at) => shortWhen(new Date(at).toISOString())}
            onDownload={(png, name) => void downloadEdited(png, name)}
            onImport={importAnimation}
            onSave={(png, name, slim, wear, frameMs) =>
              void keepEdited(png, name, slim, wear, frameMs)
            }
            onBasedOn={(basedOn) => {
              setEditing((e) => (e === null || e.basedOn === basedOn ? e : { ...e, basedOn }));
            }}
          />
        </Screen>
        {status}
      </>
    );
  }

  const pieces = trialPieces(closet, trial);
  const shown = (kind: SkinKind): Texture | null => {
    const piece = pieces?.[kind];
    if (piece === undefined) return worn[kind];
    // A picture still on its way: what is worn stays until it comes.
    return piece === null ? null : (textureFor(kind, piece) ?? worn[kind]);
  };
  const catalogTexture =
    fromCatalog === null ? null : textureFor(fromCatalog.kind, fromCatalog.texture);
  const trialOutfit: Outfit | null =
    fromCatalog !== null
      ? {
          skin: fromCatalog.kind === 'skin' ? (catalogTexture ?? worn.skin) : worn.skin,
          cape: fromCatalog.kind === 'cape' ? (catalogTexture ?? worn.cape) : worn.cape,
        }
      : fromCreate !== null
        ? {
            skin: fromCreate.kind === 'cape' ? worn.skin : (fromCreate.texture ?? worn.skin),
            cape: fromCreate.kind === 'skin' ? worn.cape : (fromCreate.capeTexture ?? worn.cape),
          }
        : pieces === null
          ? null
          : { skin: shown('skin'), cape: shown('cape') };
  const nothingWorn = closet.worn.skin === null && closet.worn.cape === null;
  const decorWorn = decorMine?.worn ?? [];
  const decorOpenList = decorMine?.open ?? [];
  const decorShown = decorTried ?? decorWorn;
  const decorChanged = decorTried !== null && !sameDecorSet(decorTried, decorWorn);
  const decorItems =
    typeof decorCatalog === 'object' && decorCatalog !== null ? decorCatalog.items : [];
  const trophiesWorn = decorMine?.trophies ?? NO_TROPHIES;
  const trophiesShown = trophyTried ?? trophiesWorn;
  const trophyChanged = trophyTried !== null && !sameTrophies(trophyTried, trophiesWorn);
  const trophyEntries =
    trophyView === null
      ? null
      : trophiesOf(trophyView.view, trophyView.name, (id) =>
          decorItems.some((i) => i.achievement === id),
        );
  const wearableDecorIds =
    decorTried === null
      ? decorWorn
      : wearableDecorOf(decorTried, decorWorn, decorItems, decorOpenList);
  const wearableDecorChanged = decorTried !== null && !sameDecorSet(wearableDecorIds, decorWorn);
  const wearableTrophies: Trophy[] | undefined =
    trophyTried === null
      ? undefined
      : wearableTrophiesOf(trophyTried, trophiesWorn, trophyEntries, trophyPushed);
  const wearableTrophyChanged =
    wearableTrophies !== undefined && !sameTrophies(wearableTrophies, trophiesWorn);
  const canWearDecor = wearableDecorChanged || wearableTrophyChanged;
  const lockedChips: TryLockedItem[] = [
    ...(decorTried ?? []).flatMap((id): TryLockedItem[] => {
      const item = decorItems.find((i) => i.id === id);
      if (item === undefined || decorOpenFor(item, decorOpenList)) return [];
      return [
        {
          key: `decor:${id}`,
          name: decorName(id),
          special: item.unlock === 'special',
          onRemove: () => {
            setProblem(null);
            setDecorTried((prev) =>
              prev === null ? null : removeTriedDecor(prev, id, decorWorn, decorItems),
            );
          },
        },
      ];
    }),
    ...(trophyTried ?? []).flatMap((t): TryLockedItem[] => {
      const entry = trophyEntries?.find((e) => e.of === t.of);
      if (entry === undefined || entry.held) return [];
      return [
        {
          key: `trophy:${t.of}`,
          name: entry.name ?? s.decor.filters.trophies,
          onRemove: () => {
            setProblem(null);
            setTrophyTried((prev) =>
              prev === null ? null : removeTriedTrophy(prev, t.of, trophiesWorn, trophyPushed),
            );
          },
        },
      ];
    }),
  ];
  /** Wears the unlocked cosmetics and held trophies tried on, skipping locked previews. */
  const wearDecor = async (ignoreBusy = false): Promise<boolean> => {
    if ((!ignoreBusy && busy) || !canWearDecor || needsAccount()) return false;
    setBusy(true);
    setProblem(null);
    setDone(null);
    try {
      // The server wears exactly the list sent: without the worn list (it failed or is
      // still on its way) it is read first, so nothing else worn is taken off.
      const mine = decorMine ?? (await ipc.skinsDecorMine());
      const tried =
        decorTried !== null && decorBlind.current
          ? withWornDecor(decorTried, mine.worn, decorItems)
          : decorTried;
      const triedTrophies =
        trophyTried !== null && trophyBlind.current
          ? withWornTrophies(trophyTried, mine.trophies)
          : trophyTried;
      const ids =
        tried === null ? mine.worn : wearableDecorOf(tried, mine.worn, decorItems, mine.open);
      const trophies =
        triedTrophies === null
          ? undefined
          : wearableTrophiesOf(triedTrophies, mine.trophies, trophyEntries, trophyPushed);
      const idsChanged = !sameDecorSet(ids, mine.worn);
      const trophiesChanged = trophies !== undefined && !sameTrophies(trophies, mine.trophies);
      setDecorMine(
        idsChanged || trophiesChanged
          ? await ipc.skinsDecorWear(
              idsChanged ? ids : mine.worn,
              trophiesChanged ? trophies : undefined,
            )
          : mine,
      );
      decorBlind.current = false;
      trophyBlind.current = false;
      setDecorTried(null);
      setTrophyTried(null);
      setTrophyPushed([]);
      setDone(s.decor.worn);
      return true;
    } catch (e) {
      setProblem(skinsProblem(e));
      return false;
    } finally {
      setBusy(false);
    }
  };
  const sets = room(closet, 'set');
  const space = room(closet, tab);
  const shownTab: Tab = decorOpen
    ? 'decor'
    : catalogOpen
      ? 'catalog'
      : createOpen
        ? 'create'
        : mcOpen
          ? 'minecraft'
          : 'wardrobe';
  const openTab = (next: Tab) => {
    setDecorOpen(next === 'decor');
    setCatalogOpen(next === 'catalog');
    setCreateOpen(next === 'create');
    setMcOpen(next === 'minecraft');
    if (next === 'create') setCreateSeen(true);
  };
  /** The skin tried on as Minecraft would take it: a texture of ours, by hash, or one
   * of the showcase, handed to the core as a picked file first. */
  const mcSource = (texture: {
    hash: string;
    slim: boolean;
  }): McSkinSource | (() => Promise<McSkinSource>) => {
    const own = showcaseOf(texture.hash);
    if (own === null) return { from: 'texture', hash: texture.hash, slim: texture.slim };
    return async () => {
      await ipc.skinsTake(own.kind, own.file, own.data);
      return { from: 'picked', slim: texture.slim };
    };
  };
  /** Before the account's window opens: what is tried on goes with it, for the
   * wardrobe to open on once signed in (a file the core keeps, or the catalog's entry). */
  const handOver = () => {
    handOverDecor(decorTried ?? []);
    if (fromCatalog !== null) {
      onHandOverEntry?.(fromCatalog);
      return;
    }
    const made = fromCreate;
    // A set is two pictures: "Create" opens on it again, its session carried over.
    if (made?.kind === 'set') {
      session.patch(sessionId, { tried: made, returnToCreate: true });
      onHandOverCreate?.(sessionId);
      return;
    }
    const own = [pieces?.skin, pieces?.cape]
      .map((piece) => (piece === null || piece === undefined ? null : showcaseOf(piece.hash)))
      .find((found) => found !== null);
    const taking: Promise<PickedTexture> | null =
      made?.kind === 'skin' && made.recipe !== undefined
        ? ipc.skinsCreateTake(
            made.recipe,
            wardrobeName(made.title ?? '') || (wardrobeName(s.create.defaultName) ?? ''),
            made.finish ?? null,
          )
        : made?.kind === 'cape' && made.cape !== undefined
          ? ipc.skinsCreateCapeTake(
              made.cape,
              wardrobeName(made.title ?? '') || (wardrobeName(s.create.defaultCapeName) ?? ''),
              made.capeFinish ?? null,
            )
          : own === undefined
            ? null
            : ipc.skinsTake(own.kind, own.file, own.data);
    // Nothing to take along: what an earlier, cancelled sign-in handed is let go.
    if (taking === null) {
      onHandOver?.(null);
      return;
    }
    taking
      .then((answer: unknown) => {
        onHandOver?.(pickedOf(answer));
      })
      // The wardrobe then opens as it is; it can be tried on again there.
      .catch(() => undefined);
  };
  const trialSkin = pieces?.skin ?? null;
  const skinsRoom = room(closet, 'skin');
  const capesRoom = room(closet, 'cape');
  const catalogName = fromCatalog === null ? null : fromCatalog.title;
  const catalogBy = fromCatalog === null ? null : catalogAuthor(fromCatalog);
  const catalogRoom = fromCatalog === null ? null : room(closet, fromCatalog.kind);
  const wornLoose =
    tab !== 'set' &&
    closet.worn[tab] !== null &&
    !closet.items.some((item) => item.kind === tab && sameTexture(item.texture, closet.worn[tab]));

  const trialTitle =
    pieces === null
      ? null
      : pieces.names.set !== null
        ? w.trying.set({ name: pieces.names.set })
        : pieces.names.skin !== null && pieces.names.cape !== null
          ? w.trying.both({ skin: pieces.names.skin, cape: pieces.names.cape })
          : pieces.names.skin !== null
            ? w.trying.skin({ skin: pieces.names.skin })
            : w.trying.cape({ cape: pieces.names.cape ?? '' });

  const itemCard = (item: WardrobeItem) => {
    const name = displayName(item);
    // The same picture with the other arms is another item.
    const wornNow = sameTexture(item.texture, closet.worn[item.kind]);
    return (
      <WardrobeCard
        key={item.id}
        name={name}
        kept={item.name}
        picture={
          <Picture kind={item.kind} texture={item.texture} src={urls.get(item.texture.hash)} />
        }
        chips={chipsOf(item.kind, item.texture)}
        favourite={item.favourite}
        worn={wornNow}
        trying={isTried(trial, item) && pieces?.[item.kind] !== undefined}
        busy={busy}
        entries={[
          wornNow
            ? {
                kind: 'item',
                key: 'off',
                label: w.takeOff,
                onSelect: () => void takeOff(item.kind),
              }
            : {
                kind: 'item',
                key: 'wear',
                label: w.wear,
                onSelect: () => void change({ action: 'wear', of: 'item', id: item.id }, w.worn),
              },
          ...(item.kind === 'skin' && mcAccount !== null
            ? [
                {
                  kind: 'item' as const,
                  key: 'minecraft',
                  label: s.minecraft.wearMenu,
                  onSelect: () => void wearMc(mcSource(item.texture)),
                },
              ]
            : []),
          ...(item.recipe != null &&
          ((item.kind === 'skin' && 'recipe' in item.recipe) ||
            (item.kind === 'cape' && 'cape' in item.recipe))
            ? [
                {
                  kind: 'item' as const,
                  key: 'similar',
                  label: s.create.similar,
                  onSelect: () => {
                    const kept = item.recipe;
                    if (kept == null) return;
                    if ('cape' in kept) {
                      setCreateStart({
                        kind: 'cape',
                        cape: kept.cape,
                        ...(kept.size !== undefined ? { size: kept.size } : {}),
                        key: Date.now(),
                      });
                    } else {
                      setCreateStart({
                        kind: 'skin',
                        recipe: kept.recipe,
                        finish: kept.finish ?? null,
                        key: Date.now(),
                      });
                    }
                    openTab('create');
                  },
                },
              ]
            : []),
          ...(item.kind === 'skin'
            ? [
                {
                  kind: 'item' as const,
                  key: 'edit',
                  label: s.editor.edit,
                  onSelect: () => {
                    // Not until its picture is here: the editor would open empty.
                    const src = urls.get(item.texture.hash);
                    if (src === undefined || src === '') return;
                    // A remix stays one when edited.
                    void openEditor(src, name, item.basedOn, item.texture);
                  },
                },
              ]
            : []),
          // Ours before the account are not the player's to send.
          ...(guest === null
            ? [
                {
                  kind: 'item' as const,
                  key: 'catalog',
                  label: s.catalog.send.menu,
                  onSelect: () => {
                    setToSend({
                      from: 'item',
                      id: item.id,
                      name: catalogSendName(item.name, name),
                      basedOn: item.basedOn,
                    });
                  },
                },
              ]
            : []),
        ]}
        onTry={() => {
          setFromCatalog(null);
          setFromCreate(null);
          setTrial((old) => toggleItem(old, item));
        }}
        onFavourite={() =>
          void change(
            { action: 'favourite', of: 'item', id: item.id, favourite: !item.favourite },
            null,
          )
        }
        onRename={(next) =>
          change({ action: 'rename', of: 'item', id: item.id, name: next }, w.renamed)
        }
        onRemove={() => void change({ action: 'delete', of: 'item', id: item.id }, w.removed)}
      />
    );
  };

  const setCard = (set: WardrobeSet) => {
    const name = displayName(set);
    return (
      <WardrobeCard
        key={set.id}
        name={name}
        kept={set.name}
        picture={
          <span className={styles.setPicture}>
            <Picture
              kind="skin"
              texture={set.skin}
              src={set.skin === null ? undefined : urls.get(set.skin.hash)}
            />
            <Picture
              kind="cape"
              texture={set.cape}
              src={set.cape === null ? undefined : urls.get(set.cape.hash)}
            />
          </span>
        }
        chips={[
          set.skin !== null && set.cape !== null
            ? w.setOf.both
            : set.skin !== null
              ? w.setOf.skin
              : w.setOf.cape,
        ]}
        favourite={set.favourite}
        worn={sameTexture(set.skin, closet.worn.skin) && sameTexture(set.cape, closet.worn.cape)}
        trying={isTried(trial, set) && pieces !== null}
        busy={busy}
        entries={[
          {
            kind: 'item',
            key: 'wear',
            label: w.wear,
            onSelect: () => void change({ action: 'wear', of: 'set', id: set.id }, w.worn),
          },
          // One picture alone is sent as a skin or a cape, not as a set.
          ...(guest === null && set.skin !== null && set.cape !== null
            ? [
                {
                  kind: 'item' as const,
                  key: 'catalog',
                  label: s.catalog.send.menu,
                  onSelect: () => {
                    setToSend({
                      from: 'set',
                      id: set.id,
                      name: catalogSendName(set.name, name),
                      basedOn: setBase(closet, set),
                    });
                  },
                },
              ]
            : []),
        ]}
        onTry={() => {
          setFromCatalog(null);
          setFromCreate(null);
          setTrial((old) => toggleSet(old, set));
        }}
        onFavourite={() =>
          void change(
            { action: 'favourite', of: 'set', id: set.id, favourite: !set.favourite },
            null,
          )
        }
        onRename={(next) =>
          change({ action: 'rename', of: 'set', id: set.id, name: next }, w.renamed)
        }
        onRemove={() => void change({ action: 'delete', of: 'set', id: set.id }, w.removed)}
      />
    );
  };

  const cards =
    tab === 'set'
      ? sortedEntries(closet.sets, sort).map(setCard)
      : sortedEntries(
          closet.items.filter((item) => item.kind === tab),
          sort,
        ).map(itemCard);

  return (
    <>
      <Screen title={strings.nav.skins} headingRef={heading} actions={headActions}>
        {guest === null ? (
          hint
        ) : (
          <GuestBar account={guest} buttonsRef={signInButton} onOpen={handOver} />
        )}
        {byNick !== null && (
          <ByNick
            key={byNick.opened}
            kind={byNick.kind}
            busy={busy}
            onTake={takeByNick}
            onClose={() => {
              closeByNick();
              byNickButton.current?.focus();
            }}
          />
        )}
        <div className={styles.wardrobeColumns}>
          <DecorStage
            catalog={typeof decorCatalog === 'object' ? decorCatalog : null}
            shownIds={decorShown}
            wornIds={decorWorn}
            shownTrophies={trophiesShown}
            wornTrophies={trophiesWorn}
            looks={trophyView?.view.collection ?? NO_LOOKS}
            worn={worn}
            trial={
              mcOpen && trialOutfit === null
                ? mcOutfit
                : (trialOutfit ?? (decorChanged || trophyChanged ? worn : null))
            }
            nick={nick}
            frame={null}
            focusBack={showBack}
            below={<CheckNotes worn={closet.worn} />}
            headEnd={
              <Button
                size="small"
                disabled={nothingWorn || sets.count >= sets.limit}
                aria-disabled={busy || undefined}
                onClick={() => {
                  void change({ action: 'keepSet', name: '' }, w.setSaved).then((ok) => {
                    if (!ok) return;
                    // The sets are shown, and this button may close when they are full.
                    setTab('set');
                    openTab('wardrobe');
                    tabs.current?.querySelector<HTMLElement>('[data-tab="wardrobe"]')?.focus();
                  });
                }}
              >
                <Icon name="bookmark" size={16} />
                {w.saveSet}
              </Button>
            }
          />
          <div className={styles.closet}>
            <div className={styles.closetHead}>
              <div
                ref={tabs}
                role="tablist"
                aria-label={w.tabsLabel}
                className={styles.tabs}
                onKeyDown={(event) => {
                  const keys: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1 };
                  let step = keys[event.key];
                  const at = TABS.indexOf(shownTab);
                  let next: Tab | undefined;
                  if (event.key === 'Home') next = TABS[0];
                  else if (event.key === 'End') next = TABS[TABS.length - 1];
                  else if (step !== undefined) {
                    if (getComputedStyle(event.currentTarget).direction === 'rtl') step = -step;
                    next = TABS[(at + step + TABS.length) % TABS.length];
                  }
                  if (next === undefined) return;
                  event.preventDefault();
                  openTab(next);
                  event.currentTarget.querySelector<HTMLElement>(`[data-tab="${next}"]`)?.focus();
                }}
              >
                {TABS.map((item) => (
                  <button
                    key={item}
                    type="button"
                    role="tab"
                    id={`${tabsId}-${item}`}
                    data-tab={item}
                    aria-selected={shownTab === item}
                    aria-controls={`${tabsId}-panel`}
                    tabIndex={shownTab === item ? 0 : -1}
                    className={styles.tab}
                    onClick={() => {
                      openTab(item);
                    }}
                  >
                    {item === 'decor' ? (
                      <>
                        <Icon name="star" size={16} />
                        {s.decor.tab}
                      </>
                    ) : item === 'catalog' ? (
                      <>
                        <Icon name="sparkles" size={16} />
                        {s.catalog.tab}
                      </>
                    ) : item === 'create' ? (
                      <>
                        <Icon name="wand" size={16} />
                        {s.create.tab}
                      </>
                    ) : item === 'minecraft' ? (
                      <>
                        <MicrosoftMark size={14} />
                        {s.minecraft.tab}
                      </>
                    ) : (
                      <>
                        {w.tabsLabel}{' '}
                        <span className={styles.tabCount}>
                          {closet.items.length + closet.sets.length}
                        </span>
                      </>
                    )}
                  </button>
                ))}
              </div>
            </div>
            {shownTab === 'wardrobe' && (
              <div className={styles.wardrobeBar}>
                <div className={styles.chips} role="group" aria-label={w.tabsLabel}>
                  {WARDROBE_TABS.map((item) => (
                    <button
                      key={item}
                      type="button"
                      data-wardrobe-kind={item}
                      className={styles.chip}
                      aria-pressed={tab === item}
                      onClick={() => {
                        setTab(item);
                      }}
                    >
                      {w.tabs[item]}{' '}
                      <span className={styles.tabCount}>{room(closet, item).count}</span>
                    </button>
                  ))}
                </div>
                <div className={styles.sort} role="group" aria-labelledby={sortId}>
                  <span id={sortId} className={styles.hint}>
                    {w.sort}
                  </span>
                  <div className={styles.chips}>
                    {WARDROBE_SORTS.map((item) => (
                      <button
                        key={item}
                        type="button"
                        className={styles.chip}
                        aria-pressed={sort === item}
                        onClick={() => {
                          setSort(item);
                        }}
                      >
                        {w.sorts[item]}
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            )}
            <div
              role="tabpanel"
              id={`${tabsId}-panel`}
              aria-labelledby={`${tabsId}-${shownTab}`}
              className={styles.closetPanel}
            >
              {createSeen && (
                <div hidden={!createOpen}>
                  <Create
                    kit={launcherCreate}
                    start={createStart}
                    tried={fromCreate}
                    session={session}
                    sessionId={sessionId}
                    open={createOpen}
                    onTry={(made) => {
                      setTrial(null);
                      setFromCatalog(null);
                      setReporting(false);
                      setFromCreate(made);
                      if (made?.kind === 'cape') setShowBack((n) => n + 1);
                    }}
                  />
                </div>
              )}
              {createOpen ? null : mcOpen ? (
                mcAccount === null ? (
                  <p className={styles.hint}>{s.minecraft.noAccount}</p>
                ) : (
                  <MinecraftTab
                    onShow={setMcOutfit}
                    account={mcAccount.id}
                    accounts={mcAccounts}
                    onChoose={setMcChosen}
                    changes={mcChanges}
                    onDone={setDone}
                  />
                )
              ) : decorOpen ? (
                typeof decorCatalog === 'object' && decorCatalog !== null ? (
                  <DecorPicker
                    catalog={decorCatalog}
                    tried={decorShown}
                    open={decorMine?.open ?? []}
                    onTry={(next) => {
                      setProblem(null);
                      if (decorMine === null) decorBlind.current = true;
                      setDecorTried(next);
                    }}
                    trophies={
                      trophyEntries === null || trophyView === null
                        ? null
                        : {
                            entries: trophyEntries,
                            looks: trophyView.view.collection,
                            tried: trophiesShown,
                            onTry: (next) => {
                              setProblem(null);
                              if (decorMine === null) trophyBlind.current = true;
                              setTrophyPushed((now) => [
                                ...now,
                                ...pushedByLocked(trophiesShown, next, trophyEntries),
                              ]);
                              setTrophyTried(next);
                            },
                          }
                    }
                  />
                ) : decorCatalog === 'failed' ? (
                  <div className={styles.panelNotice}>
                    <Notice tone="warning">{s.problems.network}</Notice>
                  </div>
                ) : null
              ) : catalogOpen ? (
                <Catalog
                  tried={fromCatalog?.id ?? null}
                  mine={guest === null}
                  onTry={(entry) => {
                    setTrial(null);
                    setFromCreate(null);
                    setReporting(false);
                    setReportProblem(null);
                    setFromCatalog(entry);
                  }}
                />
              ) : (
                <>
                  <ul className={styles.grid}>
                    {tab !== 'set' && (
                      <UploadCard
                        kind={tab}
                        busy={busy}
                        onPick={() => void pick(tab)}
                        onDrop={() => void take(tab)}
                        onByNick={() => {
                          openByNick(tab);
                        }}
                      />
                    )}
                    {wornLoose && (
                      <li className={styles.card}>
                        <span className={styles.cardTry}>
                          <span className={styles.cardPicture} aria-hidden="true">
                            <Picture
                              kind={tab}
                              texture={closet.worn[tab]}
                              src={urls.get(closet.worn[tab]?.hash ?? '')}
                            />
                          </span>
                          <span className={styles.cardName}>{w.wornNotKept}</span>
                        </span>
                        <span className={styles.wornTag}>{w.wornTag}</span>
                        <div className={styles.cardFoot}>
                          <Button
                            size="small"
                            disabled={space.count >= space.limit}
                            aria-disabled={busy || undefined}
                            onClick={() =>
                              void change({ action: 'keepWorn', kind: tab, name: '' }, w.kept)
                            }
                          >
                            {w.keepWorn}
                          </Button>
                          <Button
                            size="small"
                            aria-disabled={busy || undefined}
                            onClick={() => void takeOff(tab)}
                          >
                            {w.takeOff}
                          </Button>
                        </div>
                      </li>
                    )}
                    {cards}
                  </ul>
                  {cards.length === 0 && <p className={styles.hint}>{w.empty[tab]}</p>}
                  {space.count >= space.limit && <p className={styles.hint}>{w.full[tab]}</p>}
                </>
              )}
            </div>
            {/* Nothing about limits until one is reached: the hour's
                uploads only once none is left, and a ban says itself under the
                character, with until when. */}
            {closet.worn.uploads !== null &&
              closet.worn.uploads.left === 0 &&
              blockedLine(closet.worn.uploads) === null && (
                <p className={styles.hint}>{uploadsLine(closet.worn.uploads)}</p>
              )}
            {(() => {
              interface SkinBarSpec {
                title: string;
                credit?: ReactNode;
                help: string;
                notes: string[];
                onCancel: () => void;
                onWear: () => Promise<boolean>;
                keep?: TryAction | undefined;
                more: TryAction[];
                minecraft?: { onWear: () => void; onEverywhere: () => void } | undefined;
                below?: ReactNode;
              }
              let skinBar: SkinBarSpec | null = null;
              if (pieces !== null && trialTitle !== null) {
                skinBar = {
                  title: trialTitle,
                  help: w.trying.text,
                  notes: [
                    ...(pieces.skin === null && closet.worn.skin !== null ? [w.trying.noSkin] : []),
                    ...(pieces.cape === null && closet.worn.cape !== null ? [w.trying.noCape] : []),
                    ...(mcAccount !== null && trialSkin !== null && shrinksForMinecraft(trialSkin)
                      ? [s.minecraft.smaller]
                      : []),
                  ],
                  onCancel: () => {
                    remember();
                    setTrial(null);
                  },
                  onWear: wearTrial,
                  more: [],
                  minecraft:
                    mcAccount !== null && trialSkin !== null
                      ? {
                          onWear: () => void wearMc(mcSource(trialSkin)),
                          onEverywhere: () => void wearEverywhere(mcSource(trialSkin), wearTrial),
                        }
                      : undefined,
                };
              } else if (fromCreate !== null) {
                skinBar = {
                  title: fromCreate.changed
                    ? s.create.tryingChanged({ n: fromCreate.n })
                    : s.create.trying({ n: fromCreate.n }),
                  help:
                    fromCreate.kind === 'cape'
                      ? s.create.tryingCapeText
                      : fromCreate.kind === 'set'
                        ? s.create.tryingSetText
                        : s.create.tryingText,
                  notes: [
                    ...(fromCreate.kind !== 'cape' && skinsRoom.count >= skinsRoom.limit
                      ? [w.full.skin]
                      : []),
                    ...(fromCreate.kind !== 'skin' && capesRoom.count >= capesRoom.limit
                      ? [w.full.cape]
                      : []),
                    ...(mcAccount !== null &&
                    fromCreate.texture !== undefined &&
                    shrinksForMinecraft(fromCreate.texture)
                      ? [s.minecraft.smaller]
                      : []),
                  ],
                  onCancel: () => {
                    setFromCreate(null);
                  },
                  onWear: () => keepCreated(true),
                  keep: {
                    key: 'keep',
                    label: s.create.keep,
                    icon: 'bookmark',
                    disabled:
                      fromCreate.kind === 'cape'
                        ? capesRoom.count >= capesRoom.limit
                        : fromCreate.kind === 'set'
                          ? skinsRoom.count >= skinsRoom.limit || capesRoom.count >= capesRoom.limit
                          : skinsRoom.count >= skinsRoom.limit,
                    onSelect: () => void keepCreated(false),
                  },
                  more:
                    fromCreate.texture !== undefined
                      ? [
                          {
                            key: 'edit',
                            label: s.editor.edit,
                            onSelect: () => {
                              const tex = fromCreate.texture;
                              if (tex === undefined) return;
                              const title = fromCreate.title ?? '';
                              setFromCreate(null);
                              void openEditor(tex.src, title, null, tex);
                            },
                          },
                        ]
                      : [],
                  minecraft:
                    mcAccount !== null && fromCreate.recipe !== undefined
                      ? {
                          onWear: () => void wearMc(createdSource(fromCreate)),
                          onEverywhere: () =>
                            void wearEverywhere(createdSource(fromCreate), () => keepCreated(true)),
                        }
                      : undefined,
                };
              } else if (fromCatalog !== null && catalogName !== null && catalogRoom !== null) {
                skinBar = {
                  title:
                    fromCatalog.kind === 'skin'
                      ? w.trying.skin({ skin: catalogName })
                      : w.trying.cape({ cape: catalogName }),
                  credit: (
                    <>
                      {(catalogBy !== null || fromCatalog.license !== null) && (
                        <p className={styles.tryCredit}>
                          {catalogBy !== null && (
                            <span dir="auto">{s.catalog.by({ name: catalogBy })}</span>
                          )}
                          {fromCatalog.license !== null && (
                            <span>
                              {s.catalog.license({ license: licenseName(fromCatalog.license) })}
                            </span>
                          )}
                        </p>
                      )}
                      {fromCatalog.basedOn !== null && (
                        <p className={styles.tryCredit}>
                          <span dir="auto">
                            {s.catalog.basedOn({ title: fromCatalog.basedOn.title })}
                          </span>
                          {catalogAuthor(fromCatalog.basedOn) !== null && (
                            <span dir="auto">
                              {s.catalog.by({ name: catalogAuthor(fromCatalog.basedOn) ?? '' })}
                            </span>
                          )}
                        </p>
                      )}
                    </>
                  ),
                  help: s.catalog.tryText,
                  notes: [
                    ...(catalogRoom.count >= catalogRoom.limit ? [w.full[fromCatalog.kind]] : []),
                    ...(mcAccount !== null &&
                    fromCatalog.kind === 'skin' &&
                    shrinksForMinecraft(fromCatalog.texture)
                      ? [s.minecraft.smaller]
                      : []),
                  ],
                  onCancel: () => {
                    setFromCatalog(null);
                    setReporting(false);
                  },
                  onWear: () => takeFromCatalog(true),
                  keep: {
                    key: 'keep',
                    label: s.catalog.keep,
                    icon: 'bookmark',
                    disabled: catalogRoom.count >= catalogRoom.limit,
                    onSelect: () => void takeFromCatalog(false),
                  },
                  more: [
                    ...(fromCatalog.kind === 'skin'
                      ? [
                          {
                            key: 'edit',
                            label: s.editor.edit,
                            onSelect: () => {
                              const entry = fromCatalog;
                              const src = urls.get(entry.texture.hash);
                              // The picture is still on its way.
                              if (src === undefined) return;
                              const base: BasedOn = {
                                id: entry.id,
                                title: catalogName,
                                author: entry.author,
                                credit: entry.credit,
                                license: entry.license,
                              };
                              setFromCatalog(null);
                              setReporting(false);
                              void openEditor(src, catalogName, base, entry.texture);
                            },
                          },
                        ]
                      : []),
                    ...(catalogBy !== nick
                      ? [
                          {
                            key: 'report',
                            label: strings.accounts.skins.catalog.report.open,
                            onSelect: () => {
                              setReporting(true);
                            },
                          },
                        ]
                      : []),
                  ],
                  minecraft:
                    mcAccount !== null && fromCatalog.kind === 'skin'
                      ? {
                          onWear: () => void wearMc(mcSource(fromCatalog.texture)),
                          onEverywhere: () =>
                            void wearEverywhere(mcSource(fromCatalog.texture), () =>
                              takeFromCatalog(true),
                            ),
                        }
                      : undefined,
                  below:
                    reporting && catalogBy !== nick ? (
                      <ReportEntry
                        key={fromCatalog.id}
                        open
                        busy={busy}
                        onOpen={setReporting}
                        onReport={(reason) => void reportEntry(fromCatalog, reason)}
                      />
                    ) : null,
                };
              }

              const hasDecorTrial = decorChanged || trophyChanged;
              const decorSummary = decorChanged ? decorTitle(decorTried) : s.decor.filters.trophies;
              const hasDock =
                skinBar !== null ||
                hasDecorTrial ||
                done !== null ||
                problem !== null ||
                mcProblem !== null ||
                reportProblem !== null;
              if (!hasDock) return null;

              const activeSkinBar = skinBar;
              const clearDecorTrial = () => {
                setDecorTried(null);
                setTrophyTried(null);
                setTrophyPushed([]);
                setProblem(null);
              };

              return (
                <div className={styles.tryDock}>
                  {activeSkinBar !== null ? (
                    <TryBar
                      title={
                        hasDecorTrial
                          ? `${activeSkinBar.title} · ${decorSummary}`
                          : activeSkinBar.title
                      }
                      credit={activeSkinBar.credit}
                      help={activeSkinBar.help}
                      notes={activeSkinBar.notes}
                      locked={hasDecorTrial ? lockedChips : []}
                      busy={busy}
                      onCancel={() => {
                        activeSkinBar.onCancel();
                        if (hasDecorTrial) clearDecorTrial();
                      }}
                      onWear={() => {
                        void (async () => {
                          const ok = await activeSkinBar.onWear();
                          if (!ok || !hasDecorTrial) return;
                          if (canWearDecor) {
                            await wearDecor(true);
                          } else {
                            setDecorTried(null);
                            setTrophyTried(null);
                            setTrophyPushed([]);
                          }
                        })();
                      }}
                      keep={activeSkinBar.keep}
                      more={activeSkinBar.more}
                      minecraft={activeSkinBar.minecraft}
                      below={activeSkinBar.below}
                    />
                  ) : hasDecorTrial ? (
                    <TryBar
                      title={decorSummary}
                      help={s.decor.tryingHelp}
                      notes={[]}
                      locked={lockedChips}
                      busy={busy}
                      wearDisabled={!canWearDecor}
                      onCancel={clearDecorTrial}
                      onWear={() => void wearDecor()}
                      more={[]}
                    />
                  ) : null}
                  {done !== null && (
                    // Said by the status region, which stays from one view to the next.
                    <p className={styles.doneBar} aria-hidden="true">
                      {done}
                    </p>
                  )}
                  {problem !== null && (
                    <Notice
                      tone="warning"
                      onDismiss={() => {
                        setProblem(null);
                      }}
                    >
                      {s.problems[problem]}
                    </Notice>
                  )}
                  {mcProblem !== null && (
                    <Notice
                      tone="warning"
                      onDismiss={() => {
                        setMcProblem(null);
                      }}
                    >
                      {mcProblemText(mcProblem)}
                    </Notice>
                  )}
                  {reportProblem !== null && (
                    <Notice
                      tone="warning"
                      onDismiss={() => {
                        setReportProblem(null);
                      }}
                    >
                      {reportProblem}
                    </Notice>
                  )}
                </div>
              );
            })()}
          </div>
        </div>
      </Screen>
      {status}
      {/* After the status region, which keeps its place from one view to the next. */}
      {toSend !== null && (
        <SendToCatalog
          what={toSend}
          onSent={() => {
            setToSend(null);
            setDone(s.catalog.send.sent);
          }}
          onClose={() => {
            setToSend(null);
          }}
        />
      )}
    </>
  );
}

/**
 * Under the character: what the skin check is doing with what the account
 * wears, and why uploads are stopped. Nothing while the check is off or all passed.
 */
function CheckNotes({ worn }: { worn: Closet['worn'] }) {
  const c = strings.accounts.skins.check;
  const words = {
    skin: { waiting: c.skinWaiting, held: c.skinHeld },
    cape: { waiting: c.capeWaiting, held: c.capeHeld },
  } as const;
  const notes = (['skin', 'cape'] as const).flatMap((kind) => {
    const check = worn[kind]?.check ?? null;
    return check === null ? [] : [{ kind, text: words[kind][check] }];
  });
  const blocked = blockedLine(worn.uploads);
  if (notes.length === 0 && blocked === null) return null;
  return (
    <div className={styles.checkNotes} role="status">
      {notes.map((note) => (
        <Notice key={note.kind} tone="info">
          {note.text}
        </Notice>
      ))}
      {blocked !== null && <Notice tone="warning">{blocked}</Notice>}
    </div>
  );
}

/** The name a wardrobe card starts its catalog title from: its own, or the one the
 * screen gives it. */
/** A set's remix base: its skin's (or else its cape's) as the wardrobe item names it. */
function setBase(closet: Closet, set: WardrobeSet): BasedOn | null {
  const of = (hash: string | undefined) =>
    hash === undefined
      ? null
      : (closet.items.find((i) => i.texture.hash === hash)?.basedOn ?? null);
  return of(set.skin?.hash) ?? of(set.cape?.hash);
}

/** Who made what a remix is based on, and its licence. */
function BaseCredit({ base }: { base: BasedOn }) {
  const c = strings.accounts.skins.catalog;
  const by = catalogAuthor(base);
  if (by === null && base.license === null) return null;
  return (
    <p className={styles.tryCredit}>
      {by !== null && <span dir="auto">{c.by({ name: by })}</span>}
      {base.license !== null && <span>{c.license({ license: licenseName(base.license) })}</span>}
    </p>
  );
}

function catalogSendName(kept: string, shown: string): string {
  return kept.trim() === '' ? shown : kept;
}

/**
 * Under what is tried on from the catalog: a report, its two reasons asked first
 * (someone else's work, or a picture not fit to show).
 */
function ReportEntry({
  open,
  busy,
  onOpen,
  onReport,
}: {
  open: boolean;
  busy: boolean;
  onOpen: (open: boolean) => void;
  onReport: (reason: CatalogReportReason) => void;
}) {
  const r = strings.accounts.skins.catalog.report;
  const labelId = useId();
  if (!open) {
    return (
      <button
        type="button"
        className={styles.link}
        onClick={() => {
          onOpen(true);
        }}
      >
        {r.open}
      </button>
    );
  }
  return (
    <div className={styles.reportBox} role="group" aria-labelledby={labelId}>
      <p id={labelId} className={styles.hint}>
        {r.label}
      </p>
      <div className={styles.reportChoices}>
        <Button
          size="small"
          title={r.rightsHint}
          aria-disabled={busy || undefined}
          autoFocus
          onClick={() => {
            if (!busy) onReport('rights');
          }}
        >
          {r.rights}
        </Button>
        <Button
          size="small"
          title={r.pictureHint}
          aria-disabled={busy || undefined}
          onClick={() => {
            if (!busy) onReport('picture');
          }}
        >
          {r.picture}
        </Button>
        <Button
          size="small"
          onClick={() => {
            onOpen(false);
          }}
        >
          {r.cancel}
        </Button>
      </div>
    </div>
  );
}
