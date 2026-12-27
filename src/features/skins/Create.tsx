import { type CSSProperties, useCallback, useEffect, useId, useRef, useState } from 'react';
import { usePhoneBack } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import forms from '../../components/forms.module.css';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Segmented } from '../../components/Segmented';
import type {
  CapeAnimation,
  CapeFinish,
  CapeRecipe,
  CreateKind,
  SkinCreateAsked,
  SkinCreateState,
  SkinFinish,
  SkinPartChoice,
  SkinRecipe,
  SkinsProblem,
} from '../../lib/contracts';
import { CapeParts } from './CapeParts';
import {
  type CreateKit,
  CreateKitContext,
  type CreateSessionStore,
  type CreateTrial,
  type CreateVariant,
  useCreateKit,
} from './createKit';
import { ColorPicker } from './editor/ColorPicker';
import { hexOf, parseHex } from './editor/picture';
import { ConfirmEmail } from '../accounts/ConfirmEmail';
import { SkinPreview } from './SkinPreview';
import styles from './Skins.module.css';
import type { Texture } from './textures';

export type { CreateTrial };

const STILL_64: SkinFinish = { size: 64, animation: 'none' };
const STILL_CAPE_64: CapeFinish = { size: 64, animation: 'none' };
const SIZES: readonly SkinFinish['size'][] = [64, 128, 256];
const ANIMATIONS: readonly SkinFinish['animation'][] = ['none', 'blink', 'glow'];
const CAPE_ANIMATIONS: readonly CapeAnimation[] = [
  'none',
  'twinkle',
  'shine',
  'flame',
  'wave',
  'pulse',
];

function plain(finish: SkinFinish): boolean {
  return finish.size === 64 && finish.animation === 'none';
}

function plainCape(finish: CapeFinish): boolean {
  return finish.size === 64 && finish.animation === 'none';
}

/** A trial as drawn, without a finish: its still pictures back. */
function still(trial: CreateTrial): CreateTrial {
  const out = { ...trial };
  if (out.finish !== undefined && out.stillTexture !== undefined) out.texture = out.stillTexture;
  if (out.capeFinish !== undefined && out.stillCapeTexture !== undefined) {
    out.capeTexture = out.stillCapeTexture;
  }
  delete out.finish;
  delete out.capeFinish;
  delete out.stillTexture;
  delete out.stillCapeTexture;
  return out;
}

/** The longest description the service takes (the site's mockup A says so too). */
export const DESCRIBE_MAX = 200;
/** Main colours the player may ask for, at most. */
const COLORS_MAX = 3;
/** How often an ask is looked at, and how long it is waited for. */
const ASK_EVERY_MS = 2000;
/** As long as the service itself works on an ask. */
const ASK_WAIT_MS = 600_000;
/** Earlier sets of four kept under "Earlier". */
const EARLIER_MAX = 2;
/** Changes by parts that "Undo" goes back through. */
const UNDO_MAX = 30;
/** How long a colour from the palette rests before it is drawn. */
const COLOR_REST_MS = 200;

/** The generator's styles (scripts/skins-ask.mjs CATEGORIES), named as the catalog
 * names them. */
const STYLES = [
  'animals',
  'warriors',
  'mages',
  'fantasy',
  'simple',
  'holidays',
  'anime',
  'robots',
  'military',
  'cats',
  'girls',
  'hoodies',
] as const;

/** The colours by the names the service takes (describe.rs COLORS), each with
 * the shade it is drawn in for the swatches and "By parts". */
const PALETTE = [
  ['black', '#151515'],
  ['white', '#f4f4f4'],
  ['grey', '#7a7f87'],
  ['brown', '#6b4226'],
  ['red', '#e51d2a'],
  ['orange', '#f28c1e'],
  ['yellow', '#f2c12e'],
  ['green', '#3f9d3a'],
  ['blue', '#1f7fd6'],
  ['purple', '#7b3fc4'],
  ['pink', '#ff39a7'],
  ['beige', '#d8c3a0'],
] as const;
type ColorName = (typeof PALETTE)[number][0];

/** Skin tones, light to dark (make.rs SKIN_TONES), and a robot's and a zombie's. */
const TONES = [
  '#f6d7c3',
  '#f1c8a8',
  '#e0ac85',
  '#c68863',
  '#a0663f',
  '#7a4a2c',
  '#5a3622',
  '#9aa3ad',
  '#6f9a5b',
] as const;

type PartField =
  | 'hair'
  | 'headwear'
  | 'eyes'
  | 'brows'
  | 'face'
  | 'mouth'
  | 'top'
  | 'pattern'
  | 'bottom'
  | 'shoes'
  | 'gloves'
  | 'extra'
  | 'ears'
  | 'wings'
  | 'tail'
  | 'odd'
  | 'body';
type ColorKey = keyof SkinRecipe['colors'];
type Section = 'head' | 'face' | 'clothes' | 'things' | 'body';

/** "By parts": each section's parts, each with the colour it is drawn in (none
 * for a part drawn in the colours of others). */
const SECTIONS: readonly { key: Section; groups: readonly [PartField, ColorKey | null][] }[] = [
  {
    key: 'head',
    groups: [
      ['hair', 'hair'],
      ['headwear', 'accent'],
      ['ears', 'hair'],
    ],
  },
  {
    key: 'face',
    groups: [
      ['eyes', 'eyes'],
      ['brows', null],
      ['face', 'accent'],
      ['mouth', null],
    ],
  },
  {
    key: 'clothes',
    groups: [
      ['top', 'top'],
      ['pattern', 'top2'],
      ['bottom', 'bottom'],
    ],
  },
  {
    key: 'things',
    groups: [
      ['shoes', 'shoes'],
      ['gloves', 'accent'],
      ['odd', 'accent'],
      ['extra', 'accent'],
      ['wings', 'accent'],
      ['tail', 'hair'],
    ],
  },
  { key: 'body', groups: [['body', 'skin']] },
];

/** How a part is shown: the head at three quarters, the face flat, the clothes, or
 * the back (wings and tails lie on it). */
type PartView = 'head' | 'face' | 'clothes' | 'back';
function viewOf(field: PartField): PartView {
  if (field === 'hair' || field === 'headwear' || field === 'ears' || field === 'body') {
    return 'head';
  }
  if (field === 'wings' || field === 'tail') return 'back';
  if (field === 'eyes' || field === 'brows' || field === 'face' || field === 'mouth') {
    return 'face';
  }
  return 'clothes';
}

type Variant = CreateVariant;

const REFUSALS = new Set<string>([
  'unavailable',
  'new_account',
  'limit',
  'rate_limited',
  'busy',
  'refused',
  'failed',
]);

/** A skin drawn here, as the character wears it. */
function drawnTexture(preview: string, slim: boolean): Texture {
  return { src: preview, kind: 'skin', slim, width: 64, height: 64, frames: 1, frameMs: [] };
}

/** A cape drawn here, as the character wears it. */
function drawnCapeTexture(
  preview: string,
  size = 64,
  frames = 1,
  frameMs: readonly number[] = [],
): Texture {
  const height = (size / 2) * frames;
  return { src: preview, kind: 'cape', slim: false, width: size, height, frames, frameMs };
}

const isColor = (text: string) => /^#[0-9a-f]{6}$/.test(text);

/** Draws skin recipes; those the core refuses are left out. */
async function drawAll(
  kit: CreateKit,
  recipes: readonly SkinRecipe[],
  by: Variant['by'],
  titles: readonly string[] = [],
): Promise<Variant[]> {
  const drawn = await Promise.allSettled(recipes.map((r) => kit.draw(r)));
  const out: Variant[] = [];
  drawn.forEach((answer, i) => {
    const recipe = recipes[i];
    if (answer.status !== 'fulfilled' || recipe === undefined) return;
    const { preview, slim } = answer.value;
    if (typeof preview !== 'string' || !preview.startsWith('data:image/png;base64,')) return;
    out.push({ kind: 'skin', recipe, preview, slim, by, title: titles[i] ?? '' });
  });
  return out;
}

/** Draws cape recipes statically at 64×32 for variant cards. */
async function drawAllCapes(
  kit: CreateKit,
  capes: readonly CapeRecipe[],
  by: Variant['by'],
  titles: readonly string[] = [],
): Promise<Variant[]> {
  const capeKit = kit.cape;
  if (capeKit == null) return [];
  const drawn = await Promise.allSettled(capes.map((r) => capeKit.draw(r, STILL_CAPE_64)));
  const out: Variant[] = [];
  drawn.forEach((answer, i) => {
    const cape = capes[i];
    if (answer.status !== 'fulfilled' || cape === undefined) return;
    const { preview, size, frames, frameMs } = answer.value;
    if (typeof preview !== 'string' || !preview.startsWith('data:image/png;base64,')) return;
    out.push({
      kind: 'cape',
      cape,
      capePreview: preview,
      capeSize: size,
      capeFrames: frames,
      capeFrameMs: frameMs,
      by,
      title: titles[i] ?? '',
    });
  });
  return out;
}

/** Draws matching skin + cape pairs for variant cards. */
async function drawAllSets(
  kit: CreateKit,
  pairs: readonly { recipe: SkinRecipe; cape: CapeRecipe }[],
  by: Variant['by'],
  titles: readonly string[] = [],
): Promise<Variant[]> {
  const capeKit = kit.cape;
  if (capeKit == null) return [];
  const drawn = await Promise.allSettled(
    pairs.map(async (p) => {
      const [skin, cape] = await Promise.all([
        kit.draw(p.recipe),
        capeKit.draw(p.cape, STILL_CAPE_64),
      ]);
      return { skin, cape };
    }),
  );
  const out: Variant[] = [];
  drawn.forEach((answer, i) => {
    const pair = pairs[i];
    if (answer.status !== 'fulfilled' || pair === undefined) return;
    const { skin, cape } = answer.value;
    if (
      typeof skin.preview !== 'string' ||
      !skin.preview.startsWith('data:image/png;base64,') ||
      typeof cape.preview !== 'string' ||
      !cape.preview.startsWith('data:image/png;base64,')
    ) {
      return;
    }
    out.push({
      kind: 'set',
      recipe: pair.recipe,
      preview: skin.preview,
      slim: skin.slim,
      cape: pair.cape,
      capePreview: cape.preview,
      capeSize: cape.size,
      capeFrames: cape.frames,
      capeFrameMs: cape.frameMs,
      by,
      title: titles[i] ?? '',
    });
  });
  return out;
}

function variantKey(variant: Variant, index: number): string {
  const s = variant.recipe?.seed ?? 0;
  const c = variant.cape?.seed ?? 0;
  return `${variant.kind}-${String(index)}-${String(s)}-${String(c)}`;
}

/** Why words are not taken now, as the composer says it. */
type Refusal = Exclude<Extract<SkinCreateAsked, { state: 'refused' }>['reason'], 'waiting'>;

function refusalOf(value: string | null | undefined): Refusal | 'refused' | 'failed' | null {
  return value !== null && value !== undefined && REFUSALS.has(value)
    ? (value as Refusal | 'refused' | 'failed')
    : null;
}

/** "Similar" of a wardrobe skin or cape made here; a new `key` starts again. */
export type CreateStart =
  | { kind?: 'skin'; recipe: SkinRecipe; finish: SkinFinish | null; key: number }
  | { kind: 'cape'; cape: CapeRecipe; size?: 64 | 128 | 256; key: number };

interface Props {
  tried: CreateTrial | null;
  onTry: (trial: CreateTrial | null) => void;
  /** Four like a kept skin, drawn when this changes. */
  start?: CreateStart | null;
  /** Four random ones as soon as it opens, so the try-on is not empty (the site). */
  rollFirst?: boolean;
  /** How it draws and what it says: the launcher's core, or the site's module. */
  kit: CreateKit;
  /** Account-scoped session holder so leaving the screen keeps generated variants. */
  session?: CreateSessionStore | undefined;
  /** Account key for `session`. */
  sessionId?: string | null | undefined;
  /** "Create" is the tab shown (it stays mounted under the others): leaving the screen
   * with work here opens it again. */
  open?: boolean | undefined;
}

/**
 * "Create" (stage 3), after the site's variant A
 * (/mnt/project-files/skins-site-mockups/a-light.png): one framed box with the words
 * and the settings, then "What came out", and each variant "By parts". The skins are
 * drawn on this computer from our parts; nothing leaves it until one is kept or worn,
 * which is an ordinary upload.
 */
export function Create({ kit, ...props }: Props) {
  return (
    <CreateKitContext.Provider value={kit}>
      <Composer {...props} />
    </CreateKitContext.Provider>
  );
}

function Composer({
  tried,
  onTry,
  start = null,
  rollFirst = false,
  session,
  sessionId = null,
  open = true,
}: Omit<Props, 'kit'>) {
  const kit = useCreateKit();
  const t = kit.texts;
  const c = t.create;
  const words = kit.words;
  const capeKit = kit.cape ?? null;
  const [saved] = useState(() => session?.get(sessionId) ?? null);
  const [text, setText] = useState(() => saved?.text ?? '');
  const [what, setWhat] = useState<CreateKind>(() => saved?.what ?? 'skin');
  const [style, setStyle] = useState<'' | (typeof STYLES)[number]>(
    () => STYLES.find((x) => x === saved?.style) ?? '',
  );
  const [arms, setArms] = useState<'classic' | 'slim'>(() => saved?.arms ?? 'classic');
  const [colors, setColors] = useState<readonly ColorName[]>(() =>
    (saved?.colors ?? []).filter((x): x is ColorName => PALETTE.some(([n]) => n === x)),
  );
  const [freedom, setFreedom] = useState<'close' | 'bold'>(() => saved?.freedom ?? 'close');
  const [variants, setVariants] = useState<readonly Variant[]>(() => saved?.variants ?? []);
  /** Sets of four from before, newest first: "Earlier". */
  const [earlier, setEarlier] = useState<readonly (readonly Variant[])[]>(
    () => saved?.earlier ?? [],
  );
  const variantsRef = useRef(variants);
  useEffect(() => {
    variantsRef.current = variants;
  });
  /** Shows a new set of four; the one before goes under "Earlier". */
  const showSet = useCallback((made: readonly Variant[]) => {
    const before = variantsRef.current;
    if (before.length > 0) setEarlier((was) => [before, ...was].slice(0, EARLIER_MAX));
    variantsRef.current = made;
    setVariants(made);
  }, []);
  /** The variant open by parts, by its index. */
  const [tuning, setTuning] = useState<number | null>(() => saved?.tuning ?? null);
  /** Inside a Set's "By parts", whether the player is tuning the skin or the cape. */
  const [partTarget, setPartTarget] = useState<'skin' | 'cape'>('skin');
  const [working, setWorking] = useState(false);
  const [problem, setProblem] = useState<SkinsProblem | null>(null);
  /** Whether words are taken now; null until the service answers (or when it does not). */
  const [state, setState] = useState<SkinCreateState | null>(null);
  /** Counts the times the state is read again (after "Check again" confirms the email). */
  const [stateRead, setStateRead] = useState(0);
  /** The ask being made, followed until it is done. */
  const [asking, setAsking] = useState<string | null>(() => saved?.asking ?? null);
  /** Poll immediately when returning to an already-submitted ask. */
  const resumedAsk = useRef<string | null>(saved?.asking ?? null);
  /** Why the last words were not taken, or came to nothing. */
  const [refusal, setRefusal] = useState<Refusal | 'refused' | 'failed' | null>(() =>
    refusalOf(saved?.refusal),
  );
  const resultsId = useId();
  const setPartsTitleId = useId();
  const tryRef = useRef(onTry);
  useEffect(() => {
    tryRef.current = onTry;
  });
  /** How large and how moving what is tried on is drawn (stage 5). */
  const [finish, setFinish] = useState<SkinFinish>(() => saved?.finish ?? STILL_64);
  const [capeFinish, setCapeFinish] = useState<CapeFinish>(
    () => saved?.capeFinish ?? STILL_CAPE_64,
  );
  const finishRef = useRef(finish);
  const prevFinish = useRef(finish);
  const capeFinishRef = useRef(capeFinish);
  const prevCapeFinish = useRef(capeFinish);
  const triedRef = useRef(tried);
  useEffect(() => {
    finishRef.current = finish;
    capeFinishRef.current = capeFinish;
    triedRef.current = tried;
  });

  // Keep the composer's working set in the account-scoped store so leaving Skins or
  // opening the editor never loses generated variants or an in-flight ask.
  useEffect(() => {
    if (session === undefined || sessionId === null) return;
    const hasWork =
      variants.length > 0 ||
      earlier.length > 0 ||
      asking !== null ||
      text.trim() !== '' ||
      tried !== null;
    session.set({
      accountId: sessionId,
      text,
      what,
      style,
      arms,
      colors,
      freedom,
      finish,
      capeFinish,
      variants,
      earlier,
      tuning,
      asking,
      refusal,
      tried,
      returnToCreate: open && hasWork,
    });
  }, [
    session,
    sessionId,
    text,
    what,
    style,
    arms,
    colors,
    freedom,
    finish,
    capeFinish,
    variants,
    earlier,
    tuning,
    asking,
    refusal,
    tried,
    open,
  ]);
  /** The last trial asked to be finished: an older answer is dropped. */
  const finishing = useRef(0);
  /** Tries a variant on: at once as drawn, then larger or moving when asked. */
  const tryOn = useCallback(
    (trial: CreateTrial | null) => {
      const ask = (finishing.current += 1);
      if (trial === null) {
        tryRef.current(null);
        return;
      }
      const f = finishRef.current;
      const cf = capeFinishRef.current;
      const needSkin = trial.recipe !== undefined && kit.finish !== null && !plain(f);
      const needCape =
        trial.cape !== undefined && kit.finish !== null && kit.cape != null && !plainCape(cf);
      // A side no longer finished goes back to its still picture.
      const base = still(trial);
      if (!needSkin && !needCape) {
        tryRef.current(base);
        return;
      }
      tryRef.current(trial);
      const skinTask =
        needSkin && trial.recipe !== undefined && kit.finish !== null
          ? kit.finish(trial.recipe, f).catch(() => null)
          : Promise.resolve<Texture | null>(null);
      const capeTask =
        needCape && trial.cape !== undefined && kit.cape != null
          ? kit.cape
              .draw(trial.cape, cf)
              .then((d) => drawnCapeTexture(d.preview, d.size, d.frames, d.frameMs))
              .catch(() => null)
          : Promise.resolve<Texture | null>(null);
      void Promise.all([skinTask, capeTask]).then(([texture, capeTexture]) => {
        if (ask !== finishing.current) return;
        const next: CreateTrial = { ...base };
        if (texture !== null) {
          if (base.texture !== undefined) next.stillTexture = base.texture;
          next.texture = texture;
          next.finish = f;
        }
        if (capeTexture !== null) {
          if (base.capeTexture !== undefined) next.stillCapeTexture = base.capeTexture;
          next.capeTexture = capeTexture;
          next.capeFinish = cf;
        }
        tryRef.current(next);
      });
    },
    [kit],
  );
  // A new size or animation is drawn into what is tried on now.
  useEffect(() => {
    const skinChanged =
      prevFinish.current.size !== finish.size || prevFinish.current.animation !== finish.animation;
    const capeChanged =
      prevCapeFinish.current.size !== capeFinish.size ||
      prevCapeFinish.current.animation !== capeFinish.animation;
    if (!skinChanged && !capeChanged) return;
    prevFinish.current = finish;
    prevCapeFinish.current = capeFinish;
    const now = triedRef.current;
    if (now !== null) tryOn(now);
  }, [finish, capeFinish, tryOn]);

  const tryVariant = useCallback(
    (variant: Variant, n: number) => {
      const next: CreateTrial = {
        kind: variant.kind,
        n,
        changed: false,
        title: variant.title,
      };
      if (variant.recipe !== undefined && variant.preview !== undefined) {
        next.recipe = variant.recipe;
        next.texture = drawnTexture(variant.preview, variant.slim ?? false);
      }
      if (variant.cape !== undefined && variant.capePreview !== undefined) {
        next.cape = variant.cape;
        next.capeTexture = drawnCapeTexture(
          variant.capePreview,
          variant.capeSize ?? 64,
          variant.capeFrames ?? 1,
          variant.capeFrameMs ?? [],
        );
      }
      tryOn(next);
    },
    [tryOn],
  );

  useEffect(() => {
    if (words === null) return;
    let live = true;
    words.state().then(
      (next: SkinCreateState | null) => {
        if (!live || next === null) return;
        setState(next);
        if (next.waiting !== null) setAsking(next.waiting);
      },
      () => {
        // Without the service only words are off: "Random" works.
      },
    );
    return () => {
      live = false;
    };
  }, [words, stateRead]);

  // The ask is looked at every two seconds until it is done, failed or too old.
  useEffect(() => {
    if (asking === null || words === null) return;
    // Whether this ask is still followed (an object: it changes across awaits).
    const followed = { live: true };
    const stopped = () => !followed.live;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const started = Date.now();
    const end = (why: 'refused' | 'failed' | null) => {
      setRefusal(why);
      setAsking(null);
    };
    const look = async () => {
      try {
        const out = await words.result(asking);
        if (stopped()) return;
        if (out.state === 'waiting') {
          if (Date.now() - started > ASK_WAIT_MS) end('failed');
          else timer = setTimeout(() => void look(), ASK_EVERY_MS);
          return;
        }
        if (out.state === 'failed') {
          end(out.reason === 'refused' ? 'refused' : 'failed');
          return;
        }
        const kind = out.kind ?? 'skin';
        let made: Variant[] = [];
        if (kind === 'cape') {
          const capes: CapeRecipe[] = [];
          const titles: string[] = [];
          for (const one of out.skins) {
            if (one.cape !== undefined) {
              capes.push(one.cape);
              titles.push(one.title);
            }
          }
          made = await drawAllCapes(kit, capes, 'text', titles);
        } else if (kind === 'set') {
          const pairs: { recipe: SkinRecipe; cape: CapeRecipe }[] = [];
          const titles: string[] = [];
          for (const one of out.skins) {
            if (one.recipe !== undefined && one.cape !== undefined) {
              pairs.push({ recipe: one.recipe, cape: one.cape });
              titles.push(one.title);
            }
          }
          made = await drawAllSets(kit, pairs, 'text', titles);
        } else {
          const recipes: SkinRecipe[] = [];
          const titles: string[] = [];
          for (const one of out.skins) {
            if (one.recipe !== undefined) {
              recipes.push(one.recipe);
              titles.push(one.title);
            }
          }
          made = await drawAll(kit, recipes, 'text', titles);
        }
        if (stopped()) return;
        if (made.length === 0) {
          end('failed');
          return;
        }
        showSet(made);
        setTuning(null);
        const first = made[0];
        if (first !== undefined) tryVariant(first, 1);
        end(null);
      } catch (e) {
        if (stopped()) return;
        const problem = kit.problemOf(e);
        // The network or the service was away for a moment: the ask is still being made.
        const passes = problem === 'network' || problem === 'server';
        if (passes && Date.now() - started <= ASK_WAIT_MS) {
          timer = setTimeout(() => void look(), ASK_EVERY_MS);
          return;
        }
        setProblem(problem);
        setAsking(null);
      }
    };
    const immediate = resumedAsk.current === asking;
    resumedAsk.current = null;
    timer = setTimeout(() => void look(), immediate ? 0 : ASK_EVERY_MS);
    return () => {
      followed.live = false;
      clearTimeout(timer);
    };
  }, [asking, kit, words, tryVariant, showSet]);

  /** An ask is on its way to the service: a second press sends nothing. */
  const sending = useRef(false);
  const ask = async () => {
    if (words === null || asking !== null || working || text.trim() === '') return;
    if (sending.current) return;
    sending.current = true;
    setProblem(null);
    setRefusal(null);
    try {
      const out = await words.ask({ text, kind: what, style, arms, freedom, colors: [...colors] });
      if (out.state === 'asked') {
        setAsking(out.id);
        setState((was) => (was === null ? was : { ...was, left: out.left }));
        return;
      }
      if (out.reason === 'waiting') {
        // One is being made already (another window, or before a restart): follow it.
        const next = await words.state();
        setState(next);
        if (next.waiting !== null) setAsking(next.waiting);
        return;
      }
      setRefusal(out.reason);
      if (out.reason === 'unavailable') {
        setState((was) => (was === null ? was : { ...was, available: false }));
      }
      if (out.reason === 'limit') setState((was) => (was === null ? was : { ...was, left: 0 }));
    } catch (e) {
      setProblem(kit.problemOf(e));
    } finally {
      sending.current = false;
    }
  };

  const run = async (make: () => Promise<Variant[]>, first: number) => {
    if (working) return;
    setWorking(true);
    setProblem(null);
    try {
      const made = await make();
      if (made.length === 0) {
        setProblem('server');
        return;
      }
      showSet(made);
      setTuning(null);
      const shown = made[first];
      if (shown !== undefined) tryVariant(shown, first + 1);
    } catch (e) {
      setProblem(kit.problemOf(e));
    } finally {
      setWorking(false);
    }
  };

  const random = () =>
    run(async () => {
      if (what === 'cape') {
        if (capeKit === null) return [];
        return drawAllCapes(kit, await capeKit.random(), 'random');
      }
      if (what === 'set') {
        if (capeKit === null) return [];
        const recipes = (await kit.random()).map((r) => ({ ...r, arms }));
        const capes = await Promise.all(recipes.map((r) => capeKit.forSkin(r)));
        const pairs: { recipe: SkinRecipe; cape: CapeRecipe }[] = [];
        recipes.forEach((recipe, i) => {
          const cape = capes[i];
          if (cape !== undefined) pairs.push({ recipe, cape });
        });
        return drawAllSets(kit, pairs, 'random');
      }
      const recipes = (await kit.random()).map((r) => ({ ...r, arms }));
      return drawAll(kit, recipes, 'random');
    }, 0);

  /** Four like this one: it stays first, three new ones after it. */
  const similar = (index: number) => {
    const base = variants[index];
    if (base === undefined) return;
    const edited = tried !== null && tried.n === index + 1 && tried.changed;
    // The card shows the still 64 picture, not one drawn larger or moving.
    const skinStill = edited ? still(tried).texture : undefined;
    const capeStill = edited ? still(tried).capeTexture : undefined;
    const own: Variant = edited
      ? {
          ...base,
          ...(tried.recipe !== undefined && skinStill !== undefined
            ? { recipe: tried.recipe, preview: skinStill.src, slim: skinStill.slim }
            : {}),
          ...(tried.cape !== undefined && capeStill !== undefined
            ? {
                cape: tried.cape,
                capePreview: capeStill.src,
                capeSize: capeStill.width,
                capeFrames: capeStill.frames,
                capeFrameMs: [...capeStill.frameMs],
              }
            : {}),
          title: '',
        }
      : base;
    if (own.kind === 'cape' && own.cape !== undefined && capeKit !== null) {
      const baseCape = own.cape;
      void run(async () => {
        const others = await drawAllCapes(kit, await capeKit.similar(baseCape), 'similar');
        return [own, ...others.slice(0, 3)];
      }, 0);
      return;
    }
    if (
      own.kind === 'set' &&
      own.recipe !== undefined &&
      own.cape !== undefined &&
      capeKit !== null
    ) {
      const baseRecipe = own.recipe;
      const baseCape = own.cape;
      void run(async () => {
        const [skinOthers, capeOthers] = await Promise.all([
          kit.similar(baseRecipe),
          capeKit.similar(baseCape),
        ]);
        const pairs: { recipe: SkinRecipe; cape: CapeRecipe }[] = [];
        const count = Math.min(3, skinOthers.length, capeOthers.length);
        for (let i = 0; i < count; i += 1) {
          const r = skinOthers[i];
          const cp = capeOthers[i];
          if (r !== undefined && cp !== undefined) pairs.push({ recipe: r, cape: cp });
        }
        const others = await drawAllSets(kit, pairs, 'similar');
        return [own, ...others.slice(0, 3)];
      }, 0);
      return;
    }
    if (own.recipe === undefined) return;
    const baseRecipe = own.recipe;
    void run(async () => {
      const others = await drawAll(kit, await kit.similar(baseRecipe), 'similar');
      return [own, ...others.slice(0, 3)];
    }, 0);
  };

  /** Generates a matching cape for a skin card and turns it into a Set in place. */
  const matchCape = async (index: number) => {
    const base = variants[index];
    if (working || capeKit === null || base === undefined || base.kind !== 'skin') return;
    const edited = tried !== null && tried.n === index + 1 && tried.changed;
    const skinStill = edited ? still(tried).texture : undefined;
    const recipe = edited && tried.recipe !== undefined ? tried.recipe : base.recipe;
    const preview = skinStill !== undefined ? skinStill.src : base.preview;
    const slim = skinStill !== undefined ? skinStill.slim : (base.slim ?? false);
    if (recipe === undefined || preview === undefined) return;
    setWorking(true);
    setProblem(null);
    try {
      const cape = await capeKit.forSkin(recipe);
      const drawn = await capeKit.draw(cape, STILL_CAPE_64);
      const upgraded: Variant = {
        kind: 'set',
        recipe,
        preview,
        slim,
        cape,
        capePreview: drawn.preview,
        capeSize: drawn.size,
        capeFrames: drawn.frames,
        capeFrameMs: drawn.frameMs,
        by: base.by,
        title: base.title,
      };
      // The cards changed meanwhile (a new four): this one is no longer there.
      if (variantsRef.current[index] !== base) return;
      const next = variantsRef.current.map((v, i) => (i === index ? upgraded : v));
      variantsRef.current = next;
      setVariants(next);
      tryVariant(upgraded, index + 1);
    } catch (e) {
      setProblem(kit.problemOf(e));
    } finally {
      setWorking(false);
    }
  };

  // "Similar" from the wardrobe: the kept skin or cape first, at its finish, three like it after.
  const startKey = start?.key ?? null;
  const startRef = useRef(start);
  useEffect(() => {
    startRef.current = start;
  });
  useEffect(() => {
    const from = startRef.current;
    if (startKey === null || from === null) return;
    if (from.kind === 'cape') {
      if (capeKit === null) return;
      const cf: CapeFinish = { size: from.size ?? 64, animation: 'none' };
      capeFinishRef.current = cf;
      setCapeFinish(cf);
      setWhat('cape');
      void run(async () => {
        const own = await drawAllCapes(kit, [from.cape], 'similar');
        if (own.length === 0) return [];
        const others = await drawAllCapes(kit, await capeKit.similar(from.cape), 'similar');
        return [...own, ...others.slice(0, 3)];
      }, 0);
      return;
    }
    const f = kit.finish === null ? STILL_64 : (from.finish ?? STILL_64);
    finishRef.current = f;
    setFinish(f);
    setWhat('skin');
    void run(async () => {
      const own = await drawAll(kit, [from.recipe], 'similar');
      if (own.length === 0) return [];
      const others = await drawAll(kit, await kit.similar(from.recipe), 'similar');
      return [...own, ...others.slice(0, 3)];
    }, 0);
    // Only a new start draws: `run` and `kit` are the same for its life.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [startKey]);

  // The first four, once, unless the wardrobe's "Similar" draws them.
  const rolled = useRef(false);
  useEffect(() => {
    if (!rollFirst || rolled.current || startRef.current !== null) return;
    rolled.current = true;
    void random();
    // Only once, when it opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /** Brings a set from "Earlier" back, the one shown now going there instead. */
  const restore = (set: number, index: number) => {
    const back = earlier[set];
    const variant = back?.[index];
    if (back === undefined || variant === undefined) return;
    setEarlier((was) =>
      [...(variants.length > 0 ? [variants] : []), ...was.filter((_, k) => k !== set)].slice(
        0,
        EARLIER_MAX,
      ),
    );
    variantsRef.current = back;
    setVariants(back);
    setTuning(null);
    tryVariant(variant, index + 1);
  };

  const toggleColor = (name: ColorName) => {
    setColors((now) =>
      now.includes(name)
        ? now.filter((x) => x !== name)
        : now.length < COLORS_MAX
          ? [...now, name]
          : now,
    );
  };

  const available = state?.available === true;
  const supportedKinds = state?.kinds ?? ['skin'];
  const kindAllowed = supportedKinds.includes(what);
  const canAsk = available && state.allowed && state.left > 0 && kindAllowed && asking === null;
  /** What the composer says under the buttons, the most pressing first. */
  const said =
    refusal !== null
      ? {
          unavailable: c.unavailable,
          new_account: c.newAccount,
          limit: c.limit,
          rate_limited: c.rateLimited,
          busy: c.busy,
          refused: c.refused,
          failed: c.failed,
        }[refusal]
      : !available
        ? c.unavailable
        : !state.allowed
          ? c.newAccount
          : state.left <= 0
            ? c.limit
            : !kindAllowed
              ? c.onlySkin
              : null;

  /** Words wait for a day-old account or a confirmed email. */
  const waitsForEmail =
    refusal === 'new_account' || (refusal === null && available && !state.allowed);

  const describeLabel =
    what === 'cape' ? c.describeCape : what === 'set' ? c.describeSet : c.describe;
  const describePlaceholder =
    what === 'cape'
      ? c.describeCapePlaceholder
      : what === 'set'
        ? c.describeSetPlaceholder
        : c.describePlaceholder;
  const examples =
    what === 'cape'
      ? [c.capeExample1, c.capeExample2, c.capeExample3, c.capeExample4]
      : what === 'set'
        ? [c.setExample1, c.setExample2, c.setExample3, c.setExample4]
        : [c.example1, c.example2, c.example3, c.example4];
  const emptyText =
    words === null
      ? c.emptyNoWords
      : what === 'cape'
        ? c.emptyCape
        : what === 'set'
          ? c.emptySet
          : c.empty;
  const modHint =
    kit.finish === null
      ? null
      : what === 'cape'
        ? !plainCape(capeFinish)
          ? c.modOnlyCape
          : null
        : what === 'set'
          ? !plain(finish) || !plainCape(capeFinish)
            ? c.modOnlySet
            : null
          : !plain(finish)
            ? c.modOnly
            : null;

  const tunedIndex = tuning !== null && variants[tuning] !== undefined ? tuning : null;
  const tunedVariant = tunedIndex === null ? undefined : variants[tunedIndex];
  const tuningSet =
    tunedVariant !== undefined &&
    tunedVariant.kind === 'set' &&
    tunedVariant.recipe !== undefined &&
    tunedVariant.preview !== undefined &&
    tunedVariant.cape !== undefined &&
    tunedVariant.capePreview !== undefined;
  usePhoneBack(
    tuningSet,
    () => {
      setTuning(null);
    },
    'subscreen',
  );

  const renderTuned = () => {
    if (tunedVariant === undefined || tunedIndex === null) return null;
    const n = tunedIndex + 1;
    const active = tried !== null && tried.n === n;
    if (tunedVariant.kind === 'cape' && tunedVariant.cape !== undefined) {
      const capeRecipe = active && tried.cape !== undefined ? tried.cape : tunedVariant.cape;
      return (
        <CapeParts
          n={n}
          recipe={capeRecipe}
          onBack={() => {
            setTuning(null);
          }}
          onChange={(cape, drawn) => {
            tryOn({
              kind: 'cape',
              cape,
              capeTexture: drawnCapeTexture(drawn.preview, drawn.size, drawn.frames, drawn.frameMs),
              n,
              changed: true,
              title: tunedVariant.title,
            });
          }}
        />
      );
    }
    if (
      tunedVariant.kind === 'set' &&
      tunedVariant.recipe !== undefined &&
      tunedVariant.preview !== undefined &&
      tunedVariant.cape !== undefined &&
      tunedVariant.capePreview !== undefined
    ) {
      const skinRecipe = active && tried.recipe !== undefined ? tried.recipe : tunedVariant.recipe;
      // The still pictures: a finish is drawn over them again.
      const now = active ? still(tried) : null;
      const skinTexture =
        now?.texture !== undefined
          ? now.texture
          : drawnTexture(tunedVariant.preview, tunedVariant.slim ?? false);
      const capeRecipe = active && tried.cape !== undefined ? tried.cape : tunedVariant.cape;
      const capeTexture =
        now?.capeTexture !== undefined
          ? now.capeTexture
          : drawnCapeTexture(
              tunedVariant.capePreview,
              tunedVariant.capeSize ?? 64,
              tunedVariant.capeFrames ?? 1,
              tunedVariant.capeFrameMs ?? [],
            );
      return (
        <section className={styles.create} aria-labelledby={setPartsTitleId}>
          <div className={styles.partsHead}>
            <Button
              variant="ghost"
              size="small"
              onClick={() => {
                setTuning(null);
              }}
            >
              <Icon name="back" size={16} className={styles.mirror} />
              {c.back}
            </Button>
            <h3 id={setPartsTitleId}>{c.partsTitle({ n })}</h3>
            <span className={styles.pushEnd}>
              <Segmented
                label={c.partTarget}
                compact
                options={[
                  { value: 'skin', label: c.whatSkin },
                  { value: 'cape', label: c.whatCape },
                ]}
                value={partTarget}
                onChange={setPartTarget}
              />
            </span>
          </div>
          <p className={styles.hint}>{c.partsHint}</p>
          {partTarget === 'skin' ? (
            <Parts
              n={n}
              recipe={skinRecipe}
              embedded
              onBack={() => {
                setTuning(null);
              }}
              onChange={(recipe, preview) => {
                tryOn({
                  kind: 'set',
                  recipe,
                  texture: drawnTexture(preview, recipe.arms === 'slim'),
                  cape: capeRecipe,
                  capeTexture,
                  n,
                  changed: true,
                  title: tunedVariant.title,
                });
              }}
            />
          ) : (
            <CapeParts
              n={n}
              recipe={capeRecipe}
              embedded
              onBack={() => {
                setTuning(null);
              }}
              onChange={(cape, drawn) => {
                tryOn({
                  kind: 'set',
                  recipe: skinRecipe,
                  texture: skinTexture,
                  cape,
                  capeTexture: drawnCapeTexture(
                    drawn.preview,
                    drawn.size,
                    drawn.frames,
                    drawn.frameMs,
                  ),
                  n,
                  changed: true,
                  title: tunedVariant.title,
                });
              }}
            />
          )}
        </section>
      );
    }
    if (tunedVariant.recipe === undefined) return null;
    const skinRecipe = active && tried.recipe !== undefined ? tried.recipe : tunedVariant.recipe;
    return (
      <Parts
        n={n}
        recipe={skinRecipe}
        onBack={() => {
          setTuning(null);
        }}
        onChange={(recipe, preview) => {
          tryOn({
            kind: 'skin',
            recipe,
            texture: drawnTexture(preview, recipe.arms === 'slim'),
            n,
            changed: true,
            title: tunedVariant.title,
          });
        }}
      />
    );
  };

  return (
    <div className={styles.create}>
      <div className={styles.composer}>
        {words !== null && (
          <>
            <Field label={describeLabel} hint={c.describeHint}>
              {(props) => (
                <textarea
                  {...props}
                  className={forms.input}
                  rows={2}
                  maxLength={DESCRIBE_MAX}
                  dir="auto"
                  placeholder={describePlaceholder}
                  value={text}
                  onChange={(event) => {
                    setText(event.target.value.slice(0, DESCRIBE_MAX));
                  }}
                />
              )}
            </Field>
            <div className={styles.chips} role="group" aria-label={c.examplesLabel}>
              {examples.map((example) => (
                <button
                  key={example}
                  type="button"
                  className={styles.chip}
                  onClick={() => {
                    setText(example);
                  }}
                >
                  {example}
                </button>
              ))}
            </div>
          </>
        )}
        {words !== null && (
          <div className={styles.settings}>
            <Field label={c.what}>
              {(props) => (
                <select
                  {...props}
                  className={forms.select}
                  value={what}
                  onChange={(event) => {
                    const next = event.target.value;
                    if (next === 'skin' || next === 'cape' || next === 'set') setWhat(next);
                  }}
                >
                  <option value="skin">{c.whatSkin}</option>
                  <option value="cape">{c.whatCape}</option>
                  <option value="set">{c.whatSet}</option>
                </select>
              )}
            </Field>
            <Field label={c.style}>
              {(props) => (
                <select
                  {...props}
                  className={forms.select}
                  value={style}
                  onChange={(event) => {
                    const next = STYLES.find((x) => x === event.target.value);
                    setStyle(next ?? '');
                  }}
                >
                  <option value="">{c.styleAny}</option>
                  {STYLES.map((item) => (
                    <option key={item} value={item}>
                      {t.categories[item]}
                    </option>
                  ))}
                </select>
              )}
            </Field>
            {what !== 'cape' && (
              <Field label={c.arms}>
                {(props) => (
                  <select
                    {...props}
                    className={forms.select}
                    value={arms}
                    onChange={(event) => {
                      setArms(event.target.value === 'slim' ? 'slim' : 'classic');
                    }}
                  >
                    <option value="classic">{c.armsClassic}</option>
                    <option value="slim">{c.armsSlim}</option>
                  </select>
                )}
              </Field>
            )}
            {kit.finish !== null && (
              <>
                <Field label={c.size} hint={c.sizeTip}>
                  {(props) => (
                    <select
                      {...props}
                      className={forms.select}
                      value={what === 'cape' ? capeFinish.size : finish.size}
                      onChange={(event) => {
                        const next = SIZES.find((x) => String(x) === event.target.value);
                        if (next !== undefined) {
                          setFinish((was) => ({ ...was, size: next }));
                          setCapeFinish((was) => ({ ...was, size: next }));
                        }
                      }}
                    >
                      {SIZES.map((size) => (
                        <option key={size} value={size}>
                          {size === 64 ? c.size64 : c.sizeHd({ size })}
                        </option>
                      ))}
                    </select>
                  )}
                </Field>
                {what !== 'cape' && (
                  <Field label={what === 'set' ? c.skinAnimation : c.animation}>
                    {(props) => (
                      <select
                        {...props}
                        className={forms.select}
                        value={finish.animation}
                        onChange={(event) => {
                          const next = ANIMATIONS.find((x) => x === event.target.value);
                          if (next !== undefined) setFinish((was) => ({ ...was, animation: next }));
                        }}
                      >
                        {ANIMATIONS.map((a) => (
                          <option key={a} value={a}>
                            {c.animations[a]}
                          </option>
                        ))}
                      </select>
                    )}
                  </Field>
                )}
                {what !== 'skin' && capeKit !== null && (
                  <Field label={what === 'set' ? c.capeAnimation : c.animation}>
                    {(props) => (
                      <select
                        {...props}
                        className={forms.select}
                        value={capeFinish.animation}
                        onChange={(event) => {
                          const next = CAPE_ANIMATIONS.find((x) => x === event.target.value);
                          if (next !== undefined) {
                            setCapeFinish((was) => ({ ...was, animation: next }));
                          }
                        }}
                      >
                        {CAPE_ANIMATIONS.map((a) => (
                          <option key={a} value={a}>
                            {c.capeAnimations[a]}
                          </option>
                        ))}
                      </select>
                    )}
                  </Field>
                )}
              </>
            )}
          </div>
        )}
        {modHint !== null && <p className={styles.hint}>{modHint}</p>}
        {words !== null && (
          <>
            <div className={styles.composerRow}>
              <span className={styles.label}>
                {c.colors} <span className={styles.hint}>{c.colorsHint}</span>
              </span>
              <div
                className={styles.swatches}
                role="group"
                aria-label={`${c.colors}: ${c.colorsHint}`}
              >
                <button
                  type="button"
                  className={styles.chip}
                  aria-pressed={colors.length === 0}
                  onClick={() => {
                    setColors([]);
                  }}
                >
                  {c.colorsAi}
                </button>
                {PALETTE.map(([name, hex]) => (
                  <button
                    key={name}
                    type="button"
                    className={styles.swatch}
                    style={{ '--swatch': hex } as CSSProperties}
                    aria-label={c.colorNames[name]}
                    title={c.colorNames[name]}
                    aria-pressed={colors.includes(name)}
                    onClick={() => {
                      toggleColor(name);
                    }}
                  />
                ))}
              </div>
            </div>
            <div className={styles.composerRow}>
              <span className={styles.label} aria-hidden="true">
                {c.freedom}
              </span>
              <Segmented
                label={c.freedom}
                compact
                options={[
                  { value: 'close', label: c.freedomClose },
                  { value: 'bold', label: c.freedomBold },
                ]}
                value={freedom}
                onChange={setFreedom}
              />
            </div>
          </>
        )}
        <div className={styles.composerRow}>
          {words !== null && (
            <Button
              variant="primary"
              disabled={!canAsk || text.trim() === ''}
              aria-disabled={asking !== null || working || undefined}
              onClick={() => void ask()}
            >
              <Icon name="sparkles" size={18} />
              {asking !== null ? c.waiting : c.ask}
            </Button>
          )}
          <Button
            variant={words === null ? 'primary' : 'secondary'}
            aria-disabled={working || undefined}
            onClick={() => void random()}
          >
            <Icon name="die" size={18} />
            {c.random}
          </Button>
          {words === null && (
            <Button
              disabled={tried === null || variants[tried.n - 1] === undefined}
              aria-disabled={working || undefined}
              onClick={() => {
                if (tried !== null) similar(tried.n - 1);
              }}
            >
              <Icon name="copy" size={18} />
              {c.similarTried}
            </Button>
          )}
          {words === null && (
            <span className={[styles.armsRow, styles.pushEnd].join(' ')}>
              <span className={styles.label} aria-hidden="true">
                {c.arms}
              </span>
              <Segmented
                label={c.arms}
                compact
                options={[
                  { value: 'classic', label: c.armsClassic },
                  { value: 'slim', label: c.armsSlim },
                ]}
                value={arms}
                onChange={setArms}
              />
            </span>
          )}
          {available && state.allowed && (
            <span className={styles.hint}>{c.left({ left: state.left, day: state.day })}</span>
          )}
        </div>
        {words === null && <p className={styles.hint}>{c.wordsElsewhere}</p>}
        {words !== null && said !== null && waitsForEmail ? (
          // Words wait for a day-old account or a confirmed email: the confirm block.
          <ConfirmEmail
            text={said}
            onConfirmed={() => {
              setRefusal(null);
              setStateRead((n) => n + 1);
            }}
          />
        ) : (
          words !== null &&
          said !== null && (
            <Notice tone={refusal === null ? 'info' : 'warning'} live={refusal !== null}>
              {said}
            </Notice>
          )
        )}
      </div>
      {tunedVariant !== undefined && tunedIndex !== null ? (
        renderTuned()
      ) : (
        <section className={styles.create} aria-labelledby={resultsId}>
          <div className={styles.resultsHead}>
            <h3 id={resultsId}>{c.results}</h3>
            {variants.length > 0 && (
              <span className={[styles.hint, styles.pushEnd].join(' ')}>{c.resultsHint}</span>
            )}
          </div>
          {variants.length === 0 ? (
            <p className={styles.hint}>{emptyText}</p>
          ) : (
            <ul className={styles.variants}>
              {variants.map((variant, i) => {
                const n = i + 1;
                const on = tried !== null && tried.n === n;
                const skinShown =
                  variant.preview !== undefined
                    ? on &&
                      tried.texture !== undefined &&
                      (tried.finish !== undefined || tried.changed)
                      ? tried.texture
                      : drawnTexture(variant.preview, variant.slim ?? false)
                    : null;
                const capeShown =
                  variant.capePreview !== undefined
                    ? on &&
                      tried.capeTexture !== undefined &&
                      (tried.capeFinish !== undefined || tried.changed)
                      ? tried.capeTexture
                      : drawnCapeTexture(
                          variant.capePreview,
                          variant.capeSize ?? 64,
                          variant.capeFrames ?? 1,
                          variant.capeFrameMs ?? [],
                        )
                    : null;
                return (
                  <li key={variantKey(variant, i)} className={styles.variant} data-tried={on}>
                    <button
                      type="button"
                      className={styles.cardTry}
                      aria-pressed={on}
                      aria-label={c.tryVariant({ n })}
                      onClick={() => {
                        if (on) tryOn(null);
                        else tryVariant(variant, n);
                      }}
                    >
                      <span className={styles.cardPicture} aria-hidden="true">
                        {variant.kind === 'set' && skinShown !== null && capeShown !== null ? (
                          <span className={styles.setCardPreview}>
                            <SkinPreview label={c.variant({ n })} {...skinShown} />
                            <span className={styles.setCardCape}>
                              <SkinPreview label="" {...capeShown} small />
                            </span>
                          </span>
                        ) : variant.kind === 'cape' && capeShown !== null ? (
                          <SkinPreview label={c.variant({ n })} {...capeShown} />
                        ) : skinShown !== null ? (
                          <SkinPreview label={c.variant({ n })} {...skinShown} />
                        ) : null}
                      </span>
                      {on && <span className={styles.wornTag}>{t.tryingTag}</span>}
                    </button>
                    <div className={styles.variantMeta}>
                      <strong>{c.variant({ n })}</strong>
                      <span className={styles.hint} dir="auto">
                        {variant.title !== ''
                          ? variant.title
                          : variant.by === 'text'
                            ? c.byText
                            : variant.by === 'similar'
                              ? c.bySimilar
                              : c.byRandom}
                      </span>
                    </div>
                    <div className={styles.variantFoot}>
                      <Button
                        size="small"
                        aria-disabled={working || undefined}
                        onClick={() => {
                          similar(i);
                        }}
                      >
                        <Icon name="copy" size={16} />
                        {c.similar}
                      </Button>
                      <Button
                        size="small"
                        onClick={() => {
                          if (!on) tryVariant(variant, n);
                          setPartTarget('skin');
                          setTuning(i);
                        }}
                      >
                        <Icon name="sliders" size={16} />
                        {c.parts}
                      </Button>
                      {variant.kind === 'skin' && capeKit !== null && (
                        <Button
                          size="small"
                          aria-disabled={working || undefined}
                          onClick={() => {
                            void matchCape(i);
                          }}
                        >
                          <Icon name="sparkles" size={16} />
                          {c.matchCape}
                        </Button>
                      )}
                    </div>
                  </li>
                );
              })}
            </ul>
          )}
          {earlier.length > 0 && (
            <div className={styles.earlier}>
              <h4>{c.earlier}</h4>
              {earlier.map((set, k) => {
                const head = set[0];
                const setKey =
                  head !== undefined ? `${String(k)}-${variantKey(head, 0)}` : String(k);
                return (
                  <ul key={setKey}>
                    {set.map((variant, i) => {
                      const previewTex =
                        variant.kind === 'cape' && variant.capePreview !== undefined
                          ? drawnCapeTexture(
                              variant.capePreview,
                              variant.capeSize ?? 64,
                              variant.capeFrames ?? 1,
                              variant.capeFrameMs ?? [],
                            )
                          : variant.preview !== undefined
                            ? drawnTexture(variant.preview, variant.slim ?? false)
                            : null;
                      return (
                        <li key={variantKey(variant, i)}>
                          <button
                            type="button"
                            className={styles.earlierTry}
                            aria-label={c.earlierPick({ n: i + 1 })}
                            title={c.earlierPick({ n: i + 1 })}
                            onClick={() => {
                              restore(k, i);
                            }}
                          >
                            {previewTex !== null && <SkinPreview label="" {...previewTex} small />}
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                );
              })}
            </div>
          )}
        </section>
      )}
      {problem !== null && (
        <Notice tone="warning">{problem === 'invalid' ? c.drawFailed : t.problems[problem]}</Notice>
      )}
      {words !== null && (
        <Notice tone="info" live={false} dismissKey="skins.createNotice">
          {c.notice}
        </Notice>
      )}
    </div>
  );
}

/** One variant by parts: every choice of a part drawn into the skin it would make. */
function Parts({
  n,
  recipe,
  onBack,
  onChange,
  embedded = false,
}: {
  n: number;
  recipe: SkinRecipe;
  onBack: () => void;
  onChange: (recipe: SkinRecipe, preview: string) => void;
  embedded?: boolean;
}) {
  const kit = useCreateKit();
  usePhoneBack(!embedded, onBack, 'subscreen');
  const c = kit.texts.create;
  const [section, setSection] = useState<Section>('head');
  const [refused, setRefused] = useState<string | null>(null);
  /** The recipes before and after this one, for "Undo" and "Redo". */
  const [past, setPast] = useState<readonly SkinRecipe[]>([]);
  const [ahead, setAhead] = useState<readonly SkinRecipe[]>([]);
  const titleId = useId();
  const shown = SECTIONS.find((x) => x.key === section) ?? SECTIONS[0];

  /** Counts the changes asked: a drawing that comes back after a newer one is dropped. */
  const asked = useRef(0);
  /** An "Undo" or "Redo" is being drawn: another waits for it. */
  const stepping = useRef(false);
  /** A change by parts: the recipe before it can be gone back to. */
  const change = (next: SkinRecipe, preview: string) => {
    asked.current += 1;
    setPast((was) => [...was, recipe].slice(-UNDO_MAX));
    setAhead([]);
    onChange(next, preview);
  };

  /** A change the parts' pictures do not show (a colour, the arms, the look):
   * drawn first, and kept only if the core takes it. */
  const redraw = (next: SkinRecipe, what: string) => {
    setRefused(null);
    const ask = (asked.current += 1);
    kit
      .draw(next)
      .then((drawn) => {
        if (ask === asked.current) change(next, drawn.preview);
      })
      .catch(() => {
        if (ask === asked.current) setRefused(what);
      });
  };

  /** Goes one change back or forth: drawn again, as it was. */
  const step = (back: boolean) => {
    const from = back ? past : ahead;
    const to = from[from.length - 1];
    if (to === undefined || stepping.current) return;
    setRefused(null);
    const ask = (asked.current += 1);
    stepping.current = true;
    kit
      .draw(to)
      .then((drawn) => {
        if (ask !== asked.current) return;
        if (back) {
          setPast(from.slice(0, -1));
          setAhead((was) => [...was, recipe]);
        } else {
          setAhead(from.slice(0, -1));
          setPast((was) => [...was, recipe]);
        }
        onChange(to, drawn.preview);
      })
      .catch(() => undefined)
      .finally(() => {
        stepping.current = false;
      });
  };

  const tools = (
    <span className={[styles.partsTools, styles.pushEnd].join(' ')}>
      <Button
        variant="ghost"
        size="small"
        disabled={past.length === 0}
        aria-label={c.undo}
        title={c.undo}
        onClick={() => {
          step(true);
        }}
      >
        <Icon name="undo" size={16} className={styles.mirror} />
      </Button>
      <Button
        variant="ghost"
        size="small"
        disabled={ahead.length === 0}
        aria-label={c.redo}
        title={c.redo}
        onClick={() => {
          step(false);
        }}
      >
        <Icon name="redo" size={16} className={styles.mirror} />
      </Button>
    </span>
  );

  const body = (
    <>
      <Segmented
        label={c.sectionsLabel}
        options={SECTIONS.map((x) => ({ value: x.key, label: c.sections[x.key] }))}
        value={shown?.key ?? 'head'}
        onChange={(next) => {
          setRefused(null);
          setSection(next);
        }}
      />
      {shown?.groups.map(([field, color]) => (
        <PartGroup
          key={field}
          field={field}
          color={color}
          recipe={recipe}
          refused={refused === field}
          onPick={(value, preview) => {
            setRefused(null);
            change({ ...recipe, [field]: value }, preview);
          }}
          onColor={(key, hex) => {
            redraw({ ...recipe, colors: { ...recipe.colors, [key]: hex } }, field);
          }}
        />
      ))}
      {section === 'body' && (
        <>
          <div className={styles.composerRow}>
            <span className={styles.label}>{c.arms}</span>
            <Segmented
              label={c.arms}
              compact
              options={[
                { value: 'classic', label: c.armsClassic },
                { value: 'slim', label: c.armsSlim },
              ]}
              value={recipe.arms === 'slim' ? 'slim' : 'classic'}
              onChange={(next) => {
                redraw({ ...recipe, arms: next }, 'arms');
              }}
            />
          </div>
          <div className={styles.composerRow}>
            <span className={styles.label}>{c.look}</span>
            <Segmented
              label={c.look}
              compact
              options={[
                { value: 'flat', label: c.lookFlat },
                { value: 'shaded', label: c.lookShaded },
              ]}
              value={recipe.style === 'shaded' ? 'shaded' : 'flat'}
              onChange={(next) => {
                redraw({ ...recipe, style: next }, 'style');
              }}
            />
          </div>
          {(refused === 'arms' || refused === 'style') && <p className={styles.hint}>{c.notFit}</p>}
        </>
      )}
    </>
  );

  if (embedded) {
    return (
      <div className={styles.create}>
        <div className={styles.composerRow}>{tools}</div>
        {body}
      </div>
    );
  }

  return (
    <section className={styles.create} aria-labelledby={titleId}>
      <div className={styles.partsHead}>
        <Button variant="ghost" size="small" onClick={onBack}>
          <Icon name="back" size={16} className={styles.mirror} />
          {c.back}
        </Button>
        <h3 id={titleId}>{c.partsTitle({ n })}</h3>
        {tools}
      </div>
      <p className={styles.hint}>{c.partsHint}</p>
      {body}
    </section>
  );
}

function PartGroup({
  field,
  color,
  recipe,
  refused,
  onPick,
  onColor,
}: {
  field: PartField;
  color: ColorKey | null;
  recipe: SkinRecipe;
  refused: boolean;
  onPick: (value: string, preview: string) => void;
  onColor: (key: ColorKey, hex: string) => void;
}) {
  const kit = useCreateKit();
  const c = kit.texts.create;
  const names = c.partNames[field] as Record<string, string | undefined>;
  const label = c.groups[field];
  const [choices, setChoices] = useState<readonly SkinPartChoice[]>([]);
  const key = JSON.stringify(recipe);
  const headId = useId();
  const pickerId = useId();
  /** The palette of any colour is open, with the colour being chosen. */
  const [picking, setPicking] = useState<string | null>(null);
  const rest = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const anyRef = useRef<HTMLButtonElement>(null);
  const paletteRef = useRef<HTMLDivElement>(null);
  useEffect(
    () => () => {
      clearTimeout(rest.current);
    },
    [],
  );
  // The palette opens over the parts at the «+», and closes on a press elsewhere.
  const open = picking !== null;
  useEffect(() => {
    if (!open) return;
    const away = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (paletteRef.current?.contains(target) || anyRef.current?.contains(target)) return;
      setPicking(null);
    };
    document.addEventListener('pointerdown', away);
    return () => {
      document.removeEventListener('pointerdown', away);
    };
  }, [open]);

  // Every choice drawn into this recipe, again when it changes; the old pictures
  // stay until the new ones come.
  useEffect(() => {
    let live = true;
    const asked = JSON.parse(key) as SkinRecipe;
    kit
      .choices(asked, field)
      .then((answer) => {
        if (live) setChoices(answer);
      })
      .catch(() => {
        if (live) setChoices([]);
      });
    return () => {
      live = false;
    };
  }, [key, field, kit]);

  // Parts that came later are left out of older recipes: none.
  const current = recipe[field] ?? 'none';
  const now = color === null ? null : recipe.colors[color].toLowerCase();
  const swatches: readonly [string, string][] =
    color === null || now === null
      ? []
      : [
          [now, c.colorNow],
          ...(color === 'skin'
            ? TONES.map((hex, i) => [hex, c.tone({ n: i + 1 })] as [string, string])
            : PALETTE.map(([name, hex]) => [hex, c.colorNames[name]] as [string, string])
          ).filter(([hex]) => hex !== now),
        ];

  return (
    <section className={styles.partGroup} aria-labelledby={headId}>
      <div className={styles.partGroupHead}>
        <h4 id={headId}>{label}</h4>
        {swatches.length > 0 && color !== null && (
          <div
            className={styles.swatches}
            role="radiogroup"
            aria-label={c.colorPart({ part: label })}
          >
            {swatches.map(([hex, name], i) => (
              <button
                key={hex}
                type="button"
                role="radio"
                aria-checked={i === 0}
                className={[styles.swatch, styles.small].join(' ')}
                style={{ '--swatch': hex } as CSSProperties}
                aria-label={c.colorPick({ color: name })}
                title={name}
                onClick={() => {
                  clearTimeout(rest.current);
                  if (i !== 0 && isColor(hex)) onColor(color, hex);
                }}
              />
            ))}
            <button
              type="button"
              ref={anyRef}
              className={[styles.swatch, styles.small, styles.anyColor].join(' ')}
              aria-label={c.colorAny}
              title={c.colorAny}
              aria-expanded={picking !== null}
              aria-controls={pickerId}
              onClick={() => {
                setPicking((was) => (was === null ? now : null));
              }}
            >
              <Icon name="plus" size={14} />
            </button>
          </div>
        )}
        {picking !== null && color !== null && (
          <div
            id={pickerId}
            ref={paletteRef}
            className={styles.anyColorBox}
            role="group"
            aria-label={c.colorPart({ part: label })}
            onKeyDown={(event) => {
              if (event.key === 'Escape') {
                event.stopPropagation();
                setPicking(null);
              }
            }}
          >
            <ColorPicker
              texts={{ shade: c.shade, hue: c.hue, hex: c.hex }}
              color={parseHex(picking) ?? { r: 0, g: 0, b: 0, a: 255 }}
              opaque
              onChange={(next) => {
                const hex = hexOf({ ...next, a: 255 }).toLowerCase();
                setPicking(hex);
                clearTimeout(rest.current);
                rest.current = setTimeout(() => {
                  if (isColor(hex) && hex !== now) onColor(color, hex);
                }, COLOR_REST_MS);
              }}
            />
            <Button
              size="small"
              onClick={() => {
                setPicking(null);
              }}
            >
              <Icon name="check" size={16} />
              {c.colorDone}
            </Button>
          </div>
        )}
      </div>
      {refused && <p className={styles.hint}>{c.notFit}</p>}
      <ul className={styles.partTiles}>
        {choices.map((choice) => {
          const on = choice.value === current;
          const name = names[choice.value] ?? choice.value;
          return (
            <li key={choice.value}>
              <button
                type="button"
                className={styles.partTile}
                aria-pressed={on}
                disabled={choice.preview === null}
                title={choice.preview === null ? c.notFit : undefined}
                onClick={() => {
                  clearTimeout(rest.current);
                  if (choice.preview !== null && !on) onPick(choice.value, choice.preview);
                }}
              >
                <span className={styles.partPicture}>
                  {choice.preview !== null && (
                    <PartPicture
                      src={choice.tile ?? choice.preview}
                      view={viewOf(field)}
                      slim={recipe.arms === 'slim'}
                    />
                  )}
                </span>
                <span dir="auto">{name}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** The canvas of a part's tile, in CSS pixels. */
const TILE = 80;

/** A part as the player will see it: the head at three quarters, the face, or the
 * front from the chest down, each with its second layer. Drawn at the screen's own
 * pixel density, the head texel by texel as flat quads, so its edges stay straight. */
function PartPicture({ src, view, slim }: { src: string; view: PartView; slim: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    let live = true;
    const image = new Image();
    image.onload = () => {
      const canvas = ref.current;
      if (!live || canvas === null) return;
      const scale = Math.min(4, Math.max(1, Math.ceil(window.devicePixelRatio || 1)));
      canvas.width = TILE * scale;
      canvas.height = TILE * scale;
      const context = canvas.getContext('2d');
      if (context === null) return;
      drawPart(context, image, view, scale, slim);
    };
    image.src = src;
    return () => {
      live = false;
    };
  }, [src, view, slim]);
  return <canvas ref={ref} width={TILE} height={TILE} aria-hidden="true" />;
}

/** The texture's pixels, or null when the browser will not give them. */
function pixelsOf(image: HTMLImageElement): Uint8ClampedArray | null {
  const canvas = document.createElement('canvas');
  canvas.width = 64;
  canvas.height = 64;
  const c = canvas.getContext('2d', { willReadFrequently: true });
  if (c === null) return null;
  c.drawImage(image, 0, 0, 64, 64, 0, 0, 64, 64);
  try {
    return c.getImageData(0, 0, 64, 64).data;
  } catch {
    return null;
  }
}

/** One face of the head: where its 8×8 texels lie on the texture, how the face's
 * u and v run in the cube (a to the front, b to the right, d down) and from where. */
interface HeadFace {
  sx: number;
  sy: number;
  u: readonly [number, number, number];
  v: readonly [number, number, number];
  from: readonly [number, number, number];
  shade: number;
}

const HEAD_FACES: readonly HeadFace[] = [
  { sx: 8, sy: 0, u: [0, 1, 0], v: [1, 0, 0], from: [0, 0, 0], shade: 0.1 },
  { sx: 0, sy: 8, u: [1, 0, 0], v: [0, 0, 1], from: [0, 0, 0], shade: -0.22 },
  { sx: 8, sy: 8, u: [0, 1, 0], v: [0, 0, 1], from: [8, 0, 0], shade: 0 },
];

/** How many times finer the head is drawn before it is brought down to the tile. */
const FINER = 4;

/** An 8×8 face of the texture with its light or shade, as its own small canvas. */
function faceOf(pixels: Uint8ClampedArray, sx: number, sy: number, shade: number) {
  const canvas = document.createElement('canvas');
  canvas.width = 8;
  canvas.height = 8;
  const c = canvas.getContext('2d');
  if (c === null) return null;
  const out = c.createImageData(8, 8);
  for (let y = 0; y < 8; y += 1) {
    for (let x = 0; x < 8; x += 1) {
      const from = ((sy + y) * 64 + sx + x) * 4;
      const to = (y * 8 + x) * 4;
      for (let n = 0; n < 3; n += 1) {
        const value = pixels[from + n] ?? 0;
        out.data[to + n] = shade >= 0 ? value + (255 - value) * shade : value * (1 + shade);
      }
      // The second layer is either there or not, as in the game.
      out.data[to + 3] = (pixels[from + 3] ?? 0) < 128 ? 0 : 255;
    }
  }
  c.putImageData(out, 0, 0);
  return canvas;
}

/** The head at three quarters, each face drawn whole with its second layer half a texel
 * out on every side as in the game, finer than the tile and then brought down, so its
 * edges are straight lines. */
function headOf(c: CanvasRenderingContext2D, pixels: Uint8ClampedArray, scale: number) {
  const size = TILE * scale * FINER;
  const fine = document.createElement('canvas');
  fine.width = size;
  fine.height = size;
  const f = fine.getContext('2d');
  if (f === null) return;
  f.imageSmoothingEnabled = false;
  const k = 4.1 * scale * FINER;
  const unit = scale * FINER;
  const x0 = 40 * unit - 6.928 * k;
  const y0 = 40 * unit - 4 * k;
  const screen = (p: readonly [number, number, number]): readonly [number, number] => [
    0.866 * k * (p[0] + p[1]),
    0.5 * k * (p[0] - p[1]) + k * p[2],
  ];
  for (const [layer, grow] of [
    [0, 1],
    [32, 9 / 8],
  ] as const) {
    for (const face of HEAD_FACES) {
      const picture = faceOf(pixels, face.sx + layer, face.sy, face.shade);
      if (picture === null) continue;
      const from = face.from.map((x) => 4 + (x - 4) * grow) as unknown as readonly [
        number,
        number,
        number,
      ];
      const [ox, oy] = screen(from);
      const [ux, uy] = screen(
        face.u.map((x) => x * grow) as unknown as readonly [number, number, number],
      );
      const [vx, vy] = screen(
        face.v.map((x) => x * grow) as unknown as readonly [number, number, number],
      );
      f.setTransform(ux, uy, vx, vy, x0 + ox, y0 + oy);
      f.drawImage(picture, 0, 0);
    }
  }
  // Down in halves, each a fair average of the one before.
  let from: HTMLCanvasElement = fine;
  for (let side = size / 2; side >= TILE * scale; side /= 2) {
    const half = document.createElement('canvas');
    half.width = side;
    half.height = side;
    const h = half.getContext('2d');
    if (h === null) return;
    h.imageSmoothingEnabled = true;
    h.imageSmoothingQuality = 'high';
    h.drawImage(from, 0, 0, side, side);
    from = half;
  }
  c.setTransform(1, 0, 0, 1, 0, 0);
  c.drawImage(from, 0, 0);
}

function drawPart(
  c: CanvasRenderingContext2D,
  image: HTMLImageElement,
  view: PartView,
  scale: number,
  slim: boolean,
) {
  c.setTransform(scale, 0, 0, scale, 0, 0);
  c.clearRect(0, 0, TILE, TILE);
  c.imageSmoothingEnabled = false;
  if (view === 'head') {
    const pixels = pixelsOf(image);
    if (pixels !== null) {
      headOf(c, pixels, scale);
      return;
    }
    view = 'face';
  }
  if (view === 'face') {
    c.drawImage(image, 8, 8, 8, 8, 12, 12, 56, 56);
    c.drawImage(image, 40, 8, 8, 8, 12, 12, 56, 56);
    return;
  }
  // The front (or the back) from the chest to the shins, 3 px a texel: body, arms,
  // legs, each with its second layer.
  const k = 3;
  const part = (sx: number, sy: number, w: number, h: number, dx: number, dy: number) => {
    c.drawImage(image, sx, sy, w, h, dx * k + 16, dy * k + 10, w * k, h * k);
  };
  if (view === 'back') {
    // From behind the left arm and leg are on the left; arms three texels wide
    // from their outer edge, as on the front.
    const w = slim ? 3 : 4;
    part(32, 20, 8, 12, 4, 0);
    part(32, 36, 8, 12, 4, 0);
    part(40 + w, 52, 3, 12, 1, 0);
    part(56 + w, 52, 3, 12, 1, 0);
    part(48 + w + (w - 3), 20, 3, 12, 12, 0);
    part(48 + w + (w - 3), 36, 3, 12, 12, 0);
    part(28, 52, 4, 8, 4, 12);
    part(12, 52, 4, 8, 4, 12);
    part(12, 20, 4, 8, 8, 12);
    part(12, 36, 4, 8, 8, 12);
    return;
  }
  part(20, 20, 8, 12, 4, 0);
  part(20, 36, 8, 12, 4, 0);
  part(44, 20, 3, 12, 1, 0);
  part(44, 36, 3, 12, 1, 0);
  part(36, 52, 3, 12, 12, 0);
  part(52, 52, 3, 12, 12, 0);
  part(4, 20, 4, 8, 4, 12);
  part(4, 36, 4, 8, 4, 12);
  part(20, 52, 4, 8, 8, 12);
  part(4, 52, 4, 8, 8, 12);
}
