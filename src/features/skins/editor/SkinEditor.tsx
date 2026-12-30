// The skin editor (stage 4, the doc's "The editor in detail"; frames and 256 in
// stage 5): painting on the figure and on the texture, the parts and two layers,
// colour, checks, drafts, the frames of an animation. The same component runs in the
// launcher and on the site; each gives it its texts and what "Download", "To the wardrobe"
// and "Wear" do.
import {
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from 'react';
import { MoreMenu } from '../../../app/MoreMenu';
import { usePhoneBack } from '../../../app/useBackCloses';
import { Button } from '../../../components/Button';
import { HelpTip } from '../../../components/HelpTip';
import { Icon, type IconName } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { Segmented } from '../../../components/Segmented';
import a11y from '../../../components/a11y.module.css';
import forms from '../../../components/forms.module.css';
import { typing } from '../../../lib/focus';
import type { BasedOn } from '../../../lib/contracts';
import type { Messages } from '../../../lib/strings';
import { firstChars } from '../closet';
import { dataUrlBytes } from '../textures';
import { type AnimationImport, animatedKind } from './animated';
import { check, clean, fixHoles } from './checks';
import { COLOR_SETS, setColors, withRecent } from './color';
import { ColorPicker } from './ColorPicker';
import { resized, withArms } from './convert';
import {
  FRAMES_MAX,
  FRAME_MS_MAX,
  FRAME_MS_MIN,
  framesOf,
  frameMs,
  moved,
  removed,
  repeated,
  timed,
  timesOf,
} from './frames';
import {
  DRAFTS_MAX,
  type EditorDraft,
  SKIN_MAX_BYTES,
  framesFile,
  framesPng,
  newDraftId,
  openPng,
  readDataUrl,
  readDrafts,
  removeDraft,
  saveDraft,
  toCanvas,
} from './io';
import {
  type EditorSize,
  EDITOR_SIZES,
  Layout,
  PART_NAMES,
  type PartName,
  isEditorSize as isSize,
} from './layout';
import { type Hit, texel } from './pick';
import {
  type Frame,
  Frames,
  GLOW_FULL,
  History,
  type Picture,
  type Rgba,
  Step,
  hexOf,
  joined,
  pack,
} from './picture';
import { EDITOR_VIEWS, EditorStage, type EditorView, POSES, type Pose } from './stage';
import { blankSkin } from './template';
import {
  BRUSH_SIZES,
  type FillScope,
  type Ink,
  type Target,
  brush,
  clearGlow,
  fill,
  glowCount,
  line,
  pick,
  pickGlow,
  replaceColor,
  skinColors,
} from './tools';
import styles from './Editor.module.css';

export type EditorTexts = Messages['accounts']['skins']['editor'];

type Tool = 'pencil' | 'eraser' | 'fill' | 'picker';
type LayerChoice = 'base' | 'outer' | 'both';
type Backdrop = 'light' | 'dark' | 'grass' | 'night';
/** What the tools paint: colours, or how much pixels glow in the dark. */
type Paint = 'color' | 'glow';

const GLOW_LEVELS = Array.from({ length: GLOW_FULL }, (_, i) => i + 1);
/** How bright a pixel that does not glow looks on the night preview. */
const NIGHT = 0.25;

/** The picture as the game shows it at night: each pixel as bright as its glow,
 * the rest dark. */
function atNight(picture: Picture) {
  const d = picture.data;
  for (let i = 0; i < picture.pixels; i++) {
    const k = NIGHT + ((1 - NIGHT) * picture.level(i)) / GLOW_FULL;
    d[i * 4] = Math.round((d[i * 4] ?? 0) * k);
    d[i * 4 + 1] = Math.round((d[i * 4 + 1] ?? 0) * k);
    d[i * 4 + 2] = Math.round((d[i * 4 + 2] ?? 0) * k);
  }
}

const TOOLS: readonly { id: Tool; icon: IconName; key: string }[] = [
  { id: 'pencil', icon: 'edit', key: 'b' },
  { id: 'eraser', icon: 'eraser', key: 'e' },
  { id: 'fill', icon: 'bucket', key: 'g' },
  { id: 'picker', icon: 'picker', key: 'i' },
];

/** Texture pixels per screen pixel of the texture's canvas: 8 at 64, 6 at 128, 3 at 256. */
const UNWRAP_PX: Record<EditorSize, number> = { 64: 8, 128: 6, 256: 3 };
const DRAFT_DELAY_MS = 2500;
/** The file is made again this long after the last change (its size, the draft). */
const PNG_DELAY_MS = 400;
const SHOW_HOLES_MS = 4000;
const STAGE_HEIGHT = 420;

/** What the editor opens with. */
export interface EditorStart {
  picture: Picture;
  /** Every frame of an animation (the first is `picture`); absent for a still skin. */
  frames?: readonly Picture[];
  /** Each frame's time, when known. */
  frameMs?: readonly number[] | null;
  slim: boolean;
  name: string;
  /** What to tell about the picture (an old layout, a larger size…). */
  notes?: readonly ('legacy' | 'shrunk')[];
  /** The catalog entry a remix starts from. */
  basedOn?: BasedOn | null;
}

interface Props {
  texts: EditorTexts;
  /** Null: a new skin from our figure (or the newest draft, when there is one). */
  start: EditorStart | null;
  busy: boolean;
  /** A message from saving, shown at the top. */
  message?: { tone: 'info' | 'warning' | 'danger'; text: string } | null;
  /** Formats a draft's time for "Draft saved". */
  time: (at: number) => string;
  onBack?: () => void;
  onDownload: (png: string, name: string) => void;
  /** Reads a GIF or animated PNG into frames (the launcher's core, the browser's
   * decoder on the site); without it such a file opens at its first frame. */
  onImport?: AnimationImport;
  /** "To the wardrobe" or "Wear": absent where there is no wardrobe (the site before
   * sign-in shows only "Download"). `frameMs` is null for a still skin. */
  onSave?: (
    png: string,
    name: string,
    slim: boolean,
    wear: boolean,
    frameMs: number[] | null,
  ) => void;
  /** The catalog entry the picture being edited is a remix of, each time it changes:
   * it goes with the picture through drafts, and a new picture or a file has none. */
  onBasedOn?: (basedOn: BasedOn | null) => void;
}

function initial(start: EditorStart | null): EditorStart {
  return start ?? { picture: blankSkin(64, false), slim: false, name: '' };
}

/** A fresh document: these frames, no history. */
function docOf(pictures: readonly Picture[], ms: readonly number[] | null, version: number): Doc {
  const frames = new Frames(framesOf(pictures, ms));
  return { frames, history: new History(undefined, frames), version };
}

export function SkinEditor({
  texts: t,
  start,
  busy,
  message,
  time,
  onBack,
  onDownload,
  onImport,
  onSave,
  onBasedOn,
}: Props) {
  usePhoneBack(
    onBack !== undefined,
    () => {
      if (busy) return false;
      onBack?.();
    },
    'subscreen',
  );
  const first = useMemo(() => initial(start), [start]);
  // The picture is changed in place by the tools; `version` tells React it changed.
  const [doc, setDoc] = useState<Doc>(() =>
    docOf(
      (first.frames ?? [first.picture]).map((p) => p.clone()),
      first.frameMs ?? null,
      0,
    ),
  );
  const [slim, setSlim] = useState(first.slim);
  const [name, setName] = useState(first.name);
  const [notes, setNotes] = useState<readonly string[]>(() =>
    (first.notes ?? []).map((n) => t.opened[n]),
  );
  const [tool, setTool] = useState<Tool>('pencil');
  const [size, setSize] = useState(1);
  const [mirror, setMirror] = useState(false);
  const [scope, setScope] = useState<FillScope>('face');
  const [tolerance, setTolerance] = useState(0);
  const [layer, setLayer] = useState<LayerChoice>('both');
  const [paintWhat, setPaintWhat] = useState<Paint>('color');
  const [level, setLevel] = useState(GLOW_FULL);
  const [hidden, setHidden] = useState<readonly PartName[]>([]);
  const [color, setColor] = useState<Rgba>({ r: 242, g: 193, b: 46, a: 255 });
  const [recent, setRecent] = useState<readonly Rgba[]>([]);
  const [hover, setHover] = useState<[number, number] | null>(null);
  const [holesShown, setHolesShown] = useState(false);
  const [view, setView] = useState<EditorView>('front');
  /** How much larger the texture is drawn: 1 fits its panel; more
   * puts it above the figure across the whole width, scrolled inside. */
  const [zoom, setZoom] = useState<1 | 2 | 3 | 4>(1);
  const [pose, setPose] = useState<Pose>('stand');
  const [spread, setSpread] = useState(false);
  const [grid, setGrid] = useState(true);
  const [backdrop, setBackdrop] = useState<Backdrop>('light');
  const [figure, setFigure] = useState<'loading' | 'ready' | 'none'>('loading');
  const [menu, setMenu] = useState(false);
  const [drafts, setDrafts] = useState<EditorDraft[]>([]);
  const [draftId, setDraftId] = useState(newDraftId);
  const [basedOn, setBasedOn] = useState<BasedOn | null>(start?.basedOn ?? null);
  const tellBasedOn = useRef(onBasedOn);
  useEffect(() => {
    tellBasedOn.current = onBasedOn;
  });
  useEffect(() => {
    tellBasedOn.current?.(basedOn);
  }, [basedOn]);
  const [savedAt, setSavedAt] = useState<number | null>(null);
  const [draftsOff, setDraftsOff] = useState(false);
  const [asking, setAsking] = useState<'keep' | 'wear' | 'shrink' | null>(null);
  const [shrinkTo, setShrinkTo] = useState<EditorSize>(64);
  const [playing, setPlaying] = useState(false);
  const [playAt, setPlayAt] = useState(0);
  const [onion, setOnion] = useState(false);
  const [allFrames, setAllFrames] = useState(false);
  const [drag, setDrag] = useState<{ from: number; over: number } | null>(null);
  const suppressFrameClick = useRef(false);
  const stopFrameDrag = useRef<(() => void) | null>(null);
  useEffect(() => () => stopFrameDrag.current?.(), []);
  const [png, setPng] = useState<string | null>(null);
  /** The drawn glow is too much for a file: the skin would be saved without it. */
  const [glowLost, setGlowLost] = useState(false);
  const [altHeld, setAltHeld] = useState(false);
  const figureCanvas = useRef<HTMLCanvasElement>(null);
  const figureBox = useRef<HTMLDivElement>(null);
  const unwrapCanvas = useRef<HTMLCanvasElement>(null);
  const stage = useRef<EditorStage | null>(null);
  const stroke = useRef<{ step: Step; last: [number, number] | null } | null>(null);
  const lastPoint = useRef<[number, number] | null>(null);
  const turning = useRef<{ x: number; y: number } | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const frameList = useRef<HTMLOListElement>(null);
  const ids = useId();

  const frames = doc.frames;
  const list = frames.list;
  const pic = frames.picture;
  const shownAt = frames.current;
  const history = doc.history;
  const animated = list.length > 1;
  const layout = useMemo(() => new Layout(pic.size, slim), [pic.size, slim]);
  const editorSize = pic.size as EditorSize;
  const target: Target = useMemo(
    () => ({ layers: layer === 'both' ? ['base', 'outer'] : [layer], hidden }),
    [layer, hidden],
  );
  const checks = useMemo(() => check(doc.frames.picture, layout), [doc, layout]);
  const colors = useMemo(() => skinColors(doc.frames.picture, layout, 16), [doc, layout]);
  const glowing = useMemo(() => glowCount(doc.frames.picture, layout), [doc, layout]);
  const glowMode = paintWhat === 'glow';
  /** The backdrop to go back to when glow mode, which shows the night, ends. */
  const dayBackdrop = useRef<Backdrop>('light');
  const bytes = png === null ? 0 : dataUrlBytes(png);
  const tooBig = bytes > SKIN_MAX_BYTES;
  // One more frame of about the same size would not fit.
  const nextTooBig = list.length > 0 && (bytes / list.length) * (list.length + 1) > SKIN_MAX_BYTES;
  const activeTool: Tool = altHeld ? 'picker' : tool;
  /** The pictures a brush stroke or a fill paints on besides the shown one. */
  const others = allFrames && animated ? list.map((f) => f.picture) : [];

  const changed = useCallback(() => {
    setDoc((d) => ({ ...d, version: d.version + 1 }));
  }, []);

  /** Puts new frames in (a resize, other arms, a file, a draft), with no history. */
  const replace = useCallback(
    (next: Picture | readonly Picture[], ms: readonly number[] | null = null) => {
      const pictures = Array.isArray(next) ? next : [next as Picture];
      // A stroke under way, and the point a straight line starts from, were on the old.
      stroke.current = null;
      lastPoint.current = null;
      setPlaying(false);
      setDoc((d) => docOf(pictures, ms, d.version + 1));
    },
    [],
  );

  /** Changes the frames as one step of the history. */
  const reframe = (next: readonly Frame[] | null, current: number) => {
    if (next === null) return;
    history.reframe(next, current);
    changed();
  };

  // The file, made a moment after the last change: its size, the draft.
  useEffect(() => {
    const timer = setTimeout(() => {
      const file = framesFile(doc.frames.list);
      setPng(file.png);
      setGlowLost(file.glowLost);
    }, PNG_DELAY_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [doc]);

  // The current frame stays in sight in its row.
  useEffect(() => {
    // One frame has nothing to scroll to, and the page would move down to it.
    if (list.length < 2) return;
    frameList.current
      ?.querySelector('[aria-pressed="true"]')
      ?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [shownAt, list.length]);

  // The animation on the figure, frame by frame, while "Play" is on.
  useEffect(() => {
    if (!playing || list.length < 2) return;
    const shown = list[playAt % list.length];
    const timer = setTimeout(() => {
      setPlayAt((n) => (n + 1) % list.length);
    }, shown?.ms ?? 100);
    return () => {
      clearTimeout(timer);
    };
  }, [playing, playAt, list]);

  // The figure: three.js loads once; it shows the picture as it changes.
  useEffect(() => {
    const canvas = figureCanvas.current;
    const box = figureBox.current;
    if (canvas === null || box === null) return;
    let live = true;
    let made: EditorStage | null = null;
    EditorStage.create(canvas, Math.max(240, box.clientWidth), STAGE_HEIGHT)
      .then((s) => {
        if (!live) {
          s.dispose();
          return;
        }
        made = s;
        stage.current = s;
        setFigure('ready');
      })
      .catch(() => {
        if (live) setFigure('none');
      });
    const resize = new ResizeObserver(() => {
      stage.current?.setSize(Math.max(240, box.clientWidth), STAGE_HEIGHT);
    });
    resize.observe(box);
    return () => {
      live = false;
      resize.disconnect();
      made?.dispose();
      stage.current = null;
    };
  }, []);

  // The texture on the figure, with the pixel under the pointer (or the holes) lit.
  useEffect(() => {
    const s = stage.current;
    if (s === null || figure !== 'ready') return;
    const playedFrame = playing ? list[playAt % list.length]?.picture : undefined;
    const shown = (playedFrame ?? pic).clone();
    const light = pack({ r: 46, g: 204, b: 113, a: 255 });
    if (hover !== null) shown.setWord(hover[1] * shown.size + hover[0], light);
    if (glowMode) atNight(shown);
    if (holesShown)
      for (const i of checks.holes) shown.setWord(i, pack({ r: 230, g: 40, b: 60, a: 255 }));
    s.show(toCanvas(shown), slim);
    s.setHidden(hidden);
    s.setLayers(layer !== 'base');
  }, [
    figure,
    doc,
    pic,
    list,
    playing,
    playAt,
    hover,
    holesShown,
    checks,
    slim,
    hidden,
    layer,
    glowMode,
  ]);

  useEffect(() => {
    if (figure === 'ready') stage.current?.setView(view);
  }, [figure, view]);
  useEffect(() => {
    if (figure === 'ready') stage.current?.setPose(pose, true);
  }, [figure, pose]);
  useEffect(() => {
    if (figure === 'ready') stage.current?.setSpread(spread);
  }, [figure, spread]);

  // The texture's canvas.
  useEffect(() => {
    const canvas = unwrapCanvas.current;
    if (canvas === null) return;
    const before = onion ? list[shownAt - 1]?.picture : undefined;
    drawUnwrap(canvas, pic, layout, {
      px: UNWRAP_PX[editorSize],
      under: before ?? null,
      grid,
      night: glowMode,
      hidden,
      hover,
      holes: holesShown ? checks.holes : [],
      labels: (part, outer) => (outer ? t.outerNames[part] : t.partNames[part]),
    });
  }, [
    doc,
    pic,
    list,
    shownAt,
    onion,
    layout,
    grid,
    glowMode,
    hidden,
    hover,
    holesShown,
    checks,
    editorSize,
    t,
  ]);

  // A change the draft does not hold yet: leaving the editor keeps it at once, so the
  // last strokes before a quick exit are not lost to the timers below.
  const unsaved = useRef<(() => void) | null>(null);
  useEffect(() => {
    if (doc.version === 0) {
      unsaved.current = null;
      return;
    }
    unsaved.current = () => {
      const times = timesOf(doc.frames.list);
      saveDraft({
        id: draftId,
        name: firstChars(name, 64),
        slim,
        size: editorSize,
        png: framesPng(doc.frames.list),
        at: Date.now(),
        ...(times === null ? {} : { frameMs: times }),
        ...(basedOn === null ? {} : { basedOn }),
      });
    };
  }, [doc, name, slim, draftId, editorSize, basedOn]);
  useEffect(
    () => () => {
      unsaved.current?.();
    },
    [],
  );

  // The draft keeps itself a moment after each change.
  useEffect(() => {
    if (doc.version === 0 || png === null) return;
    const timer = setTimeout(() => {
      const at = Date.now();
      const times = timesOf(doc.frames.list);
      const ok = saveDraft({
        id: draftId,
        name: firstChars(name, 64),
        slim,
        size: editorSize,
        png,
        at,
        ...(times === null ? {} : { frameMs: times }),
        ...(basedOn === null ? {} : { basedOn }),
      });
      setDraftsOff(!ok);
      if (ok) {
        setSavedAt(at);
        // Kept: any change since restarted this timer.
        unsaved.current = null;
      }
    }, DRAFT_DELAY_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [doc, name, slim, png, draftId, editorSize, basedOn]);

  useEffect(() => {
    if (!holesShown) return;
    const timer = setTimeout(() => {
      setHolesShown(false);
    }, SHOW_HOLES_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [holesShown]);

  useEffect(() => {
    const up = (e: globalThis.KeyboardEvent) => {
      if (e.key === 'Alt') setAltHeld(false);
    };
    const blur = () => {
      setAltHeld(false);
    };
    window.addEventListener('keyup', up);
    window.addEventListener('blur', blur);
    return () => {
      window.removeEventListener('keyup', up);
      window.removeEventListener('blur', blur);
    };
  }, []);

  const choose = (c: Rgba) => {
    setColor(c);
  };
  /** Colours or glow: glow shows the night, and the backdrop comes back after. */
  const paintOn = (next: Paint) => {
    setPaintWhat(next);
    if (next === 'glow') {
      dayBackdrop.current = backdrop;
      setBackdrop('night');
    } else if (backdrop === 'night') {
      setBackdrop(dayBackdrop.current);
    }
  };
  const remember = (c: Rgba) => {
    setRecent((r) => withRecent(r, c));
  };

  /** One touch of the tool at a texture pixel; strokes join their points. */
  const apply = (x: number, y: number, mode: 'start' | 'move', straight: boolean) => {
    const p = pic;
    if (activeTool === 'picker') {
      if (glowMode) {
        const found = pickGlow(p, x, y);
        if (found !== null && found > 0) setLevel(found);
        return;
      }
      const c = pick(p, x, y);
      if (c !== null && c.a > 0) choose(c);
      return;
    }
    const ink: Ink = glowMode ? { glow: level } : color;
    if (activeTool === 'fill') {
      if (mode !== 'start') return;
      const step = new Step(p, others);
      fill(step, p, layout, target, x, y, ink, scope, tolerance, mirror);
      history.push(step.done());
      if (!glowMode) remember(color);
      changed();
      return;
    }
    const paintColor: Ink = activeTool !== 'eraser' ? ink : glowMode ? { glow: 0 } : null;
    if (mode === 'start') {
      setPlaying(false);
      stroke.current = { step: new Step(p, others), last: null };
      if (straight && lastPoint.current !== null) stroke.current.last = lastPoint.current;
    }
    const s = stroke.current;
    if (s === null) return;
    const points =
      s.last === null ? [[x, y] as [number, number]] : line(s.last[0], s.last[1], x, y);
    for (const [px, py] of points) brush(s.step, layout, target, px, py, size, paintColor, mirror);
    s.last = [x, y];
    lastPoint.current = [x, y];
    changed();
  };

  const finish = () => {
    const s = stroke.current;
    stroke.current = null;
    turning.current = null;
    if (s === null) return;
    history.push(s.step.done());
    if (activeTool === 'pencil' && !glowMode) remember(color);
    changed();
  };

  // The keys' (and a gamepad's) point on the texture: the arrows move it a pixel, Enter,
  // Space or the pad's A paint there. At the texture's edge an arrow passes on, so the
  // pad's focus can leave.
  const keyPoint = useRef<[number, number] | null>(null);
  const showKeyPoint = () => {
    const was = keyPoint.current;
    // First, or the texture got smaller: the middle of the head's front.
    if (was === null || !layout.inside(was[0], was[1])) {
      const front = layout.face('head', 'base', 'front');
      keyPoint.current = [front.x + Math.floor(front.w / 2), front.y + Math.floor(front.h / 2)];
    }
    setHover(keyPoint.current);
  };
  const paintAtKeyPoint = () => {
    const point = keyPoint.current;
    if (point === null || layout.at(point[0], point[1]) === null) return;
    apply(point[0], point[1], 'start', false);
    finish();
  };
  const unwrapKey = (e: KeyboardEvent<HTMLCanvasElement>) => {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      paintAtKeyPoint();
      return;
    }
    const steps: Record<string, [number, number]> = {
      ArrowLeft: [-1, 0],
      ArrowRight: [1, 0],
      ArrowUp: [0, -1],
      ArrowDown: [0, 1],
    };
    const step = steps[e.key];
    if (step === undefined) return;
    showKeyPoint();
    const [x, y] = keyPoint.current ?? [0, 0];
    const by = e.shiftKey ? 8 : 1;
    const next: [number, number] = [x + step[0] * by, y + step[1] * by];
    if (!layout.inside(next[0], next[1])) return;
    e.preventDefault();
    keyPoint.current = next;
    setHover(next);
  };

  const unwrapPoint = (e: PointerEvent<HTMLCanvasElement>): [number, number] | null => {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = Math.floor(((e.clientX - rect.left) / rect.width) * pic.size);
    const y = Math.floor(((e.clientY - rect.top) / rect.height) * pic.size);
    return layout.inside(x, y) ? [x, y] : null;
  };

  /** The pixel under a point of the figure, as the chosen layers see it. */
  const figurePoint = (e: PointerEvent<HTMLCanvasElement>): [number, number] | null => {
    const s = stage.current;
    if (s === null) return null;
    const rect = e.currentTarget.getBoundingClientRect();
    const found: Hit[] = s.under(
      (e.clientX - rect.left) / rect.width,
      (e.clientY - rect.top) / rect.height,
    );
    const p = pic;
    const usable = found.filter((h) => target.layers.includes(h.layer));
    // On both layers, an outer pixel with nothing in it lets the base be painted.
    const chosen =
      layer === 'both'
        ? (usable.find((h) => {
            if (h.layer === 'base') return true;
            const [x, y] = texel(h, p.size);
            return p.alpha(y * p.size + x) > 0;
          }) ?? null)
        : (usable[0] ?? null);
    if (activeTool === 'picker') {
      const seen = found.find((h) => {
        const [x, y] = texel(h, p.size);
        return p.alpha(y * p.size + x) > 0;
      });
      return seen === undefined ? null : texel(seen, p.size);
    }
    return chosen === null ? null : texel(chosen, p.size);
  };

  // A stroke under way is ended first, so the history keeps it as one step.
  const undo = () => {
    finish();
    lastPoint.current = null;
    if (history.undo()) changed();
  };
  const redo = () => {
    finish();
    lastPoint.current = null;
    if (history.redo()) changed();
  };

  const onKey = (e: globalThis.KeyboardEvent) => {
    if (e.defaultPrevented) return;
    const inField = typing(e.target);
    if (e.key === 'Alt') {
      setAltHeld(true);
      return;
    }
    if ((e.ctrlKey || e.metaKey) && !inField) {
      const k = e.key.toLowerCase();
      if (k === 'z' && !e.shiftKey) {
        e.preventDefault();
        undo();
      } else if ((k === 'z' && e.shiftKey) || k === 'y') {
        e.preventDefault();
        redo();
      }
      return;
    }
    if (inField || e.altKey || e.ctrlKey || e.metaKey) return;
    const found = TOOLS.find((one) => one.key === e.key.toLowerCase());
    if (found !== undefined) setTool(found.id);
  };

  // The keys work wherever the focus is on the screen (the texture takes only its arrows,
  // Enter and Space).
  const keys = useRef(onKey);
  useEffect(() => {
    keys.current = onKey;
  });
  useEffect(() => {
    const down = (e: globalThis.KeyboardEvent) => {
      keys.current(e);
    };
    window.addEventListener('keydown', down);
    return () => {
      window.removeEventListener('keydown', down);
    };
  }, []);

  /** Counts the pictures asked to open: one read after a newer ask is dropped. */
  const opening = useRef(0);
  const openFile = async (file: File) => {
    setMenu(false);
    const asked = (opening.current += 1);
    if (file.size > SKIN_MAX_BYTES * 4) {
      setNotes([t.opened.bad]);
      return;
    }
    try {
      const kind = animatedKind(new Uint8Array(await file.slice(0, 64 * 1024).arrayBuffer()));
      const imported = kind === null || onImport === undefined ? null : await onImport(file);
      if (imported !== null) {
        const frames = await openPng(imported.png);
        if (asked !== opening.current) return;
        if (frames === null) {
          setNotes([t.opened.bad]);
          return;
        }
        replace(frames.frames, imported.frameMs);
        setSlim(frames.slim);
        setName(firstChars(file.name.replace(/\.[a-z0-9]{1,5}$/i, ''), 32));
        setDraftId(newDraftId());
        setBasedOn(null);
        const n = frames.frames.length;
        setNotes(
          [
            t.opened.animated({ n }),
            imported.from > n ? t.opened.thinned({ from: imported.from, to: n }) : null,
            frames.shrunk ? t.opened.shrunk : null,
          ].filter((x): x is string => x !== null),
        );
        return;
      }
      // A data: URL, not a blob: one: the launcher's and the site's CSP allow only data:.
      const opened = await openPng(await readDataUrl(file));
      if (asked !== opening.current) return;
      if (opened === null) {
        setNotes([t.opened.bad]);
        return;
      }
      replace(opened.frames);
      setSlim(opened.slim);
      setName(firstChars(file.name.replace(/\.[a-z0-9]{1,5}$/i, ''), 32));
      setDraftId(newDraftId());
      setBasedOn(null);
      setNotes(
        [
          opened.legacy && t.opened.legacy,
          opened.shrunk && t.opened.shrunk,
          kind !== null && t.opened.firstOnly,
        ].filter((n): n is string => typeof n === 'string'),
      );
    } catch {
      setNotes([t.opened.bad]);
    }
  };

  const openDraft = async (draft: EditorDraft) => {
    setMenu(false);
    const asked = (opening.current += 1);
    try {
      const opened = await openPng(draft.png);
      if (asked !== opening.current || opened === null) return;
      replace(opened.frames, draft.frameMs ?? null);
      setSlim(draft.slim);
      setName(draft.name);
      setDraftId(draft.id);
      setBasedOn(draft.basedOn ?? null);
      setSavedAt(draft.at);
      setNotes([]);
    } catch {
      setNotes([t.opened.bad]);
    }
  };

  // A new editor goes on with the newest draft, if there is one ("New skin" starts over).
  const resumed = useRef(false);
  const docVersion = useRef(doc.version);
  useEffect(() => {
    docVersion.current = doc.version;
  }, [doc.version]);
  useEffect(() => {
    if (start !== null || resumed.current) return;
    resumed.current = true;
    const newest = readDrafts()[0];
    if (newest === undefined) return;
    const asked = (opening.current += 1);
    const version = doc.version;
    void openPng(newest.png)
      .then((opened) => {
        // Not over a file opened or anything painted meanwhile.
        if (opened === null || asked !== opening.current || docVersion.current !== version) return;
        replace(opened.frames, newest.frameMs ?? null);
        setSlim(newest.slim);
        setName(newest.name);
        setDraftId(newest.id);
        setBasedOn(newest.basedOn ?? null);
        setSavedAt(newest.at);
      })
      .catch(() => undefined);
  });

  /** Fills the holes on every frame, as one step. */
  const fixAll = () => {
    const made = list.map((f) => {
      const step = new Step(f.picture);
      fixHoles(step, f.picture, layout);
      return step.done();
    });
    history.push(joined(made));
    changed();
  };

  const save = (wear: boolean, fix: boolean) => {
    if (onSave === undefined) return;
    if (fix) fixAll();
    setAsking(null);
    // The size shown comes a moment after the last change: the file itself is measured.
    const file = framesPng(list);
    if (dataUrlBytes(file) > SKIN_MAX_BYTES) {
      setPng(file);
      return;
    }
    onSave(file, name.trim() === '' ? t.defaultName : name.trim(), slim, wear, timesOf(list));
  };

  const ask = (what: 'keep' | 'wear') => {
    if (busy || tooBig) return;
    if (!list.every((f) => clean(check(f.picture, layout)))) setAsking(what);
    else save(what === 'wear', false);
  };

  const togglePart = (part: PartName) => {
    setHidden((h) => (h.includes(part) ? h.filter((p) => p !== part) : [...h, part]));
  };

  const scopeOptions = (['face', 'part', 'all'] as const).map((value) => ({
    value,
    label: t.scopes[value],
  }));

  return (
    <div className={styles.editor}>
      {/* The top: name, draft, size, arms, history and what to do with it. */}
      <section className={styles.bar} aria-label={t.title}>
        {onBack !== undefined && (
          <Button variant="ghost" onClick={onBack}>
            <Icon name="back" size={18} className={styles.flip} />
            {t.back}
          </Button>
        )}
        <div className={styles.nameBlock}>
          <label className={styles.nameField}>
            <span className={styles.visuallyHidden}>{t.name}</span>
            <input
              className={forms.input}
              value={name}
              maxLength={32}
              placeholder={t.defaultName}
              dir="auto"
              autoComplete="off"
              onChange={(e) => {
                setName(e.target.value);
              }}
            />
          </label>
          <span className={[styles.muted, styles.draftLine].join(' ')} aria-live="polite">
            {draftsOff ? t.draftOff : savedAt === null ? '' : t.draftSaved({ time: time(savedAt) })}
          </span>
        </div>
        <Segmented
          label={t.size}
          compact
          options={EDITOR_SIZES.map((value) => ({ value: String(value), label: String(value) }))}
          value={String(pic.size)}
          onChange={(value) => {
            const next = Number(value);
            if (next === pic.size || !isSize(next)) return;
            if (next < pic.size) {
              setShrinkTo(next);
              setAsking('shrink');
            } else
              replace(
                list.map((f) => resized(f.picture, next)),
                timesOf(list),
              );
          }}
        />
        <Segmented
          label={t.arms}
          compact
          options={[
            { value: false, label: t.classic },
            { value: true, label: t.slim },
          ]}
          value={slim}
          onChange={(next) => {
            if (next === slim) return;
            replace(
              list.map((f) => withArms(f.picture, next, slim)),
              timesOf(list),
            );
            setSlim(next);
            setNotes([t.armsHint]);
          }}
        />
        <div className={styles.barEnd}>
          <button
            type="button"
            className={styles.round}
            aria-label={t.undo}
            title={t.undo}
            disabled={!history.canUndo}
            onClick={undo}
          >
            <Icon name="undo" size={18} />
          </button>
          <button
            type="button"
            className={styles.round}
            aria-label={t.redo}
            title={t.redo}
            disabled={!history.canRedo}
            onClick={redo}
          >
            <Icon name="redo" size={18} />
          </button>
          <MoreMenu
            label={t.more}
            ariaLabel={t.more}
            icon={<Icon name="more" size={18} />}
            iconOnly
            caret={false}
            current={false}
            buttonClassName={styles.round}
            entries={[
              {
                kind: 'item',
                key: 'open',
                label: t.openMenu,
                onSelect: () => {
                  setDrafts(readDrafts());
                  setMenu((m) => !m);
                },
              },
              {
                kind: 'item',
                key: 'download',
                label: t.download,
                onSelect: () => {
                  onDownload(framesPng(list), name.trim() === '' ? t.defaultName : name.trim());
                },
              },
            ]}
          />
          {onSave !== undefined && (
            <>
              <Button
                aria-disabled={busy || tooBig || undefined}
                onClick={() => {
                  ask('keep');
                }}
              >
                <Icon name="bookmark" size={18} />
                <span className={styles.barLabel}>{t.keep}</span>
              </Button>
              <Button
                variant="primary"
                aria-disabled={busy || tooBig || undefined}
                onClick={() => {
                  ask('wear');
                }}
              >
                <Icon name="skins" size={18} />
                {t.wear}
              </Button>
            </>
          )}
        </div>
      </section>

      {menu && (
        <section id={`${ids}-open`} className={styles.panel} aria-label={t.openMenu}>
          <div className={styles.row}>
            <Button
              onClick={() => {
                setMenu(false);
                replace(blankSkin(64, false));
                setSlim(false);
                setName('');
                setDraftId(newDraftId());
                setBasedOn(null);
                setSavedAt(null);
                setNotes([]);
              }}
            >
              <Icon name="plus" size={18} />
              {t.newSkin}
            </Button>
            <Button onClick={() => fileInput.current?.click()}>
              <Icon name="upload" size={18} />
              {t.fromFile}
            </Button>
            <input
              ref={fileInput}
              type="file"
              accept="image/png,image/gif,.png,.gif,.apng"
              hidden
              onChange={(e) => {
                const file = e.target.files?.[0];
                e.target.value = '';
                if (file !== undefined) void openFile(file);
              }}
            />
          </div>
          <p className={styles.label}>{t.drafts}</p>
          {drafts.length === 0 ? (
            <p className={styles.muted}>{t.noDrafts}</p>
          ) : (
            <ul className={styles.drafts}>
              {drafts.slice(0, DRAFTS_MAX).map((d) => {
                const label = d.name === '' ? t.defaultName : d.name;
                return (
                  <li key={d.id} className={styles.draft}>
                    <button
                      type="button"
                      className={styles.draftOpen}
                      aria-label={t.openDraft({ name: label })}
                      onClick={() => void openDraft(d)}
                    >
                      <img src={d.png} alt="" width={32} height={32} className={styles.pixelated} />
                      <span className={styles.draftText}>
                        <span dir="auto">{label}</span>
                        <span className={styles.muted}>{time(d.at)}</span>
                      </span>
                    </button>
                    <button
                      type="button"
                      className={styles.round}
                      aria-label={t.removeDraft({ name: label })}
                      title={t.removeDraft({ name: label })}
                      onClick={() => {
                        removeDraft(d.id);
                        setDrafts(readDrafts());
                      }}
                    >
                      <Icon name="trash" size={16} />
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </section>
      )}

      {message != null && <Notice tone={message.tone}>{message.text}</Notice>}
      {tooBig && <Notice tone="warning">{t.frames.tooBig}</Notice>}
      {glowLost && <Notice tone="warning">{t.glow.tooMuch}</Notice>}
      {notes.map((n) => (
        <Notice key={n} tone="info">
          {n}
        </Notice>
      ))}
      {asking === 'shrink' && (
        <Notice tone="warning">
          <span>{t.shrinkAsk({ size: shrinkTo, k: pic.size / shrinkTo })}</span>{' '}
          <span className={styles.row}>
            <Button
              size="small"
              onClick={() => {
                setAsking(null);
                replace(
                  list.map((f) => resized(f.picture, shrinkTo)),
                  timesOf(list),
                );
              }}
            >
              {t.shrink({ size: shrinkTo })}
            </Button>
            <Button
              size="small"
              variant="ghost"
              onClick={() => {
                setAsking(null);
              }}
            >
              {t.cancel}
            </Button>
          </span>
        </Notice>
      )}
      {(asking === 'keep' || asking === 'wear') && (
        <Notice tone="warning">
          <span>{t.saveAsk}</span>{' '}
          <span className={styles.row}>
            <Button
              size="small"
              variant="primary"
              onClick={() => {
                save(asking === 'wear', true);
              }}
            >
              {t.fixAndSave}
            </Button>
            <Button
              size="small"
              onClick={() => {
                save(asking === 'wear', false);
              }}
            >
              {t.saveAnyway}
            </Button>
            <Button
              size="small"
              variant="ghost"
              onClick={() => {
                setAsking(null);
              }}
            >
              {t.cancel}
            </Button>
          </span>
        </Notice>
      )}

      <div className={styles.work}>
        {/* Tools. */}
        <div
          className={styles.tools}
          role="toolbar"
          aria-label={t.tools}
          aria-orientation="vertical"
        >
          {TOOLS.map((one) => (
            <button
              key={one.id}
              type="button"
              className={styles.tool}
              aria-pressed={tool === one.id}
              aria-label={t[one.id]}
              title={t[one.id]}
              onClick={() => {
                setTool(one.id);
              }}
            >
              <Icon name={one.icon} size={20} />
            </button>
          ))}
        </div>

        <div className={styles.middle}>
          {/* The tool's settings. */}
          <section className={styles.panel} aria-label={t[tool]}>
            <div className={styles.row}>
              <strong>{t[tool].split(' · ')[0]}</strong>
              {(tool === 'pencil' || tool === 'eraser') && (
                <span className={styles.row} role="group" aria-label={t.brush}>
                  <span>{t.brush}</span>
                  {BRUSH_SIZES.map((n) => (
                    <button
                      key={n}
                      type="button"
                      className={styles.sizeButton}
                      aria-pressed={size === n}
                      aria-label={t.brushSize({ n })}
                      onClick={() => {
                        setSize(n);
                      }}
                    >
                      <span
                        style={{
                          inlineSize: `${String(2 + n * 2)}px`,
                          blockSize: `${String(2 + n * 2)}px`,
                        }}
                      />
                    </button>
                  ))}
                </span>
              )}
              {tool === 'fill' && (
                <>
                  <Segmented
                    label={t.scope}
                    compact
                    options={scopeOptions}
                    value={scope}
                    onChange={setScope}
                  />
                  <label className={styles.row}>
                    <span>{t.tolerance}</span>
                    <input
                      type="range"
                      min={0}
                      max={128}
                      value={tolerance}
                      onChange={(e) => {
                        setTolerance(Number(e.target.value));
                      }}
                    />
                    <span className={styles.num}>{tolerance}</span>
                  </label>
                </>
              )}
              {tool !== 'picker' && (
                <label className={styles.check}>
                  <input
                    type="checkbox"
                    checked={mirror}
                    onChange={(e) => {
                      setMirror(e.target.checked);
                    }}
                  />
                  <Icon name="mirror" size={16} />
                  {t.mirror}
                </label>
              )}
              {animated && (
                <label className={styles.check} title={t.frames.allFramesHint}>
                  <input
                    type="checkbox"
                    checked={allFrames}
                    onChange={(e) => {
                      setAllFrames(e.target.checked);
                    }}
                  />
                  {t.frames.allFrames}
                </label>
              )}
              <span className={styles.push}>
                <HelpTip label={t.keys}>{t.keysHint}</HelpTip>
              </span>
            </div>
            {tool === 'eraser' && layer !== 'outer' && !glowMode && (
              <p className={styles.muted}>{t.eraseBase}</p>
            )}
          </section>

          <div className={styles.views} data-zoomed={zoom > 1 || undefined}>
            {/* The figure. */}
            <section className={styles.panel} aria-label={t.figure}>
              <div className={styles.row}>
                <strong>{t.figure}</strong>
                {/* The four sides stay on one row: when they do not fit beside the
                    heading, the whole row goes under it. */}
                <div className={styles.sides}>
                  <Segmented
                    label={t.figure}
                    compact
                    fill
                    options={EDITOR_VIEWS.map((value) => ({ value, label: t.views[value] }))}
                    value={view}
                    onChange={setView}
                  />
                </div>
              </div>
              <div ref={figureBox} className={styles.figure} data-backdrop={backdrop}>
                {figure === 'ready' && <span className={styles.chip}>{t.onFigure}</span>}
                {figure === 'none' && <p className={styles.muted}>{t.noFigure}</p>}
                <canvas
                  ref={figureCanvas}
                  className={styles.figureCanvas}
                  aria-label={t.turnHint}
                  onPointerDown={(e) => {
                    if (e.button !== 0) return;
                    const point = figurePoint(e);
                    e.currentTarget.setPointerCapture(e.pointerId);
                    if (point === null) {
                      turning.current = { x: e.clientX, y: e.clientY };
                      return;
                    }
                    apply(point[0], point[1], 'start', false);
                  }}
                  onPointerMove={(e) => {
                    const turn = turning.current;
                    if (turn !== null) {
                      stage.current?.rotate((e.clientX - turn.x) / 90, (e.clientY - turn.y) / 120);
                      turning.current = { x: e.clientX, y: e.clientY };
                      return;
                    }
                    const point = figurePoint(e);
                    setHover(point);
                    if (point !== null && stroke.current !== null && (e.buttons & 1) === 1) {
                      apply(point[0], point[1], 'move', false);
                    }
                  }}
                  onPointerUp={finish}
                  onPointerCancel={finish}
                  onPointerLeave={() => {
                    setHover(null);
                  }}
                />
              </div>
              <div className={styles.row}>
                <Segmented
                  label={t.figure}
                  compact
                  options={POSES.map((value) => ({ value, label: t.poses[value] }))}
                  value={pose}
                  onChange={setPose}
                />
                <label className={styles.check}>
                  <input
                    type="checkbox"
                    checked={spread}
                    onChange={(e) => {
                      setSpread(e.target.checked);
                    }}
                  />
                  {t.spread}
                </label>
                <label className={styles.row}>
                  <span>{t.background}</span>
                  <select
                    className={forms.select}
                    value={backdrop}
                    onChange={(e) => {
                      const value = e.target.value;
                      if (
                        value === 'light' ||
                        value === 'dark' ||
                        value === 'grass' ||
                        value === 'night'
                      )
                        setBackdrop(value);
                    }}
                  >
                    {(['light', 'dark', 'grass', 'night'] as const).map((b) => (
                      <option key={b} value={b}>
                        {t.backgrounds[b]}
                      </option>
                    ))}
                  </select>
                </label>
              </div>
            </section>

            {/* The texture. */}
            <section className={[styles.panel, styles.unwrapPanel].join(' ')} aria-label={t.unwrap}>
              <div className={styles.row}>
                <strong>{t.unwrap}</strong>
                <HelpTip label={t.unwrap}>{t.unwrapHint}</HelpTip>
                <span className={styles.push}>
                  <Segmented
                    label={t.zoom}
                    compact
                    options={([1, 2, 3, 4] as const).map((value) => ({
                      value: String(value),
                      label: `${String(value)}×`,
                    }))}
                    value={String(zoom)}
                    onChange={(value) => {
                      const next = Number(value);
                      if (next === 1 || next === 2 || next === 3 || next === 4) setZoom(next);
                    }}
                  />
                </span>
              </div>
              <div className={styles.unwrapScroll}>
                <canvas
                  style={zoom > 1 ? { inlineSize: `${String(zoom * 32)}rem` } : undefined}
                  ref={unwrapCanvas}
                  className={styles.unwrap}
                  role="img"
                  aria-label={t.unwrapLabel({ size: pic.size })}
                  aria-describedby={`${ids}-unwrap-keys`}
                  tabIndex={0}
                  data-pad-arrows
                  onFocus={showKeyPoint}
                  onBlur={() => {
                    setHover(null);
                  }}
                  onKeyDown={unwrapKey}
                  onClick={(e) => {
                    // A click with no pointer behind it: the gamepad's A.
                    if (e.detail === 0) paintAtKeyPoint();
                  }}
                  onPointerDown={(e) => {
                    if (e.button !== 0) return;
                    const point = unwrapPoint(e);
                    if (point === null) return;
                    e.currentTarget.setPointerCapture(e.pointerId);
                    apply(point[0], point[1], 'start', e.shiftKey);
                  }}
                  onPointerMove={(e) => {
                    const point = unwrapPoint(e);
                    setHover(
                      point !== null && layout.at(point[0], point[1]) !== null ? point : null,
                    );
                    if (point !== null && stroke.current !== null && (e.buttons & 1) === 1) {
                      apply(point[0], point[1], 'move', false);
                    }
                  }}
                  onPointerUp={finish}
                  onPointerCancel={finish}
                  onPointerLeave={() => {
                    setHover(null);
                  }}
                />
              </div>
              <span id={`${ids}-unwrap-keys`} className={a11y.visuallyHidden}>
                {t.unwrapKeys}
              </span>
              <label className={styles.check}>
                <input
                  type="checkbox"
                  checked={grid}
                  onChange={(e) => {
                    setGrid(e.target.checked);
                  }}
                />
                {t.grid}
              </label>
            </section>
          </div>

          {/* The frames of an animation. */}
          <section className={styles.panel} aria-label={t.frames.title}>
            <div className={styles.row}>
              <strong>{t.frames.title}</strong>
              <span className={[styles.muted, styles.push].join(' ')}>{t.frames.hint}</span>
            </div>
            <ol ref={frameList} className={styles.frames} aria-label={t.frames.list}>
              {list.map((f, i) => {
                const frameDrag =
                  drag === null
                    ? undefined
                    : drag.from === i
                      ? 'moving'
                      : drag.over === i
                        ? i < drag.from
                          ? 'before'
                          : 'after'
                        : undefined;
                return (
                  <li key={i} className={styles.frameItem} data-drag={frameDrag}>
                    <button
                      type="button"
                      className={styles.frameButton}
                      aria-pressed={i === frames.current}
                      aria-label={t.frames.frame({ n: i + 1, ms: f.ms })}
                      onPointerDown={(e) => {
                        if (list.length < 2 || e.button !== 0) return;
                        stopFrameDrag.current?.();
                        const target = e.currentTarget;
                        const pointerId = e.pointerId;
                        const startX = e.clientX;
                        const startY = e.clientY;
                        let active = false;
                        const dropAt = (clientX: number): number | null => {
                          const kids = frameList.current?.children;
                          if (kids === undefined || kids.length === 0) return null;
                          let closest: number | null = null;
                          let best = Number.POSITIVE_INFINITY;
                          for (let k = 0; k < kids.length; k += 1) {
                            const box = kids[k]?.getBoundingClientRect();
                            if (box === undefined) continue;
                            if (clientX >= box.left && clientX <= box.right) return k;
                            const dist = Math.abs(clientX - (box.left + box.width / 2));
                            if (dist < best) {
                              best = dist;
                              closest = k;
                            }
                          }
                          return closest;
                        };
                        const onMove = (movedEvent: globalThis.PointerEvent) => {
                          if (movedEvent.pointerId !== pointerId) return;
                          if (!active) {
                            if (
                              Math.hypot(movedEvent.clientX - startX, movedEvent.clientY - startY) <
                              5
                            )
                              return;
                            active = true;
                            if (typeof target.setPointerCapture === 'function') {
                              try {
                                target.setPointerCapture(pointerId);
                              } catch {
                                // Synthetic pointer events in tests may lack an active pointer id.
                              }
                            }
                          }
                          const over = dropAt(movedEvent.clientX);
                          setDrag({ from: i, over: over ?? i });
                        };
                        const cleanup = () => {
                          window.removeEventListener('pointermove', onMove);
                          window.removeEventListener('pointerup', onEnd);
                          window.removeEventListener('pointercancel', onEnd);
                          if (
                            typeof target.hasPointerCapture === 'function' &&
                            typeof target.releasePointerCapture === 'function' &&
                            target.hasPointerCapture(pointerId)
                          ) {
                            target.releasePointerCapture(pointerId);
                          }
                          stopFrameDrag.current = null;
                          setDrag(null);
                        };
                        const onEnd = (ended: globalThis.PointerEvent) => {
                          if (ended.pointerId !== pointerId) return;
                          const wasActive = active;
                          cleanup();
                          if (!wasActive) return;
                          suppressFrameClick.current = true;
                          window.setTimeout(() => {
                            suppressFrameClick.current = false;
                          }, 0);
                          if (ended.type !== 'pointerup') return;
                          const over = dropAt(ended.clientX);
                          if (over !== null && over !== i) reframe(moved(list, i, over), over);
                        };
                        stopFrameDrag.current = cleanup;
                        window.addEventListener('pointermove', onMove);
                        window.addEventListener('pointerup', onEnd);
                        window.addEventListener('pointercancel', onEnd);
                      }}
                      onClick={() => {
                        if (suppressFrameClick.current) {
                          suppressFrameClick.current = false;
                          return;
                        }
                        finish();
                        lastPoint.current = null;
                        frames.current = i;
                        setPlaying(false);
                        changed();
                      }}
                    >
                      <FrameThumb picture={f.picture} version={doc.version} />
                      <span className={styles.frameText}>
                        <span>{i + 1}</span>
                        <span className={styles.muted}>{t.frames.msShort({ ms: f.ms })}</span>
                      </span>
                    </button>
                  </li>
                );
              })}
            </ol>
            <div className={styles.row}>
              <Button
                size="small"
                aria-disabled={list.length >= FRAMES_MAX || nextTooBig || undefined}
                title={
                  list.length >= FRAMES_MAX
                    ? t.frames.full
                    : nextTooBig
                      ? t.frames.nextTooBig
                      : undefined
                }
                onClick={() => {
                  if (list.length >= FRAMES_MAX || nextTooBig) return;
                  reframe(repeated(list, frames.current), frames.current + 1);
                }}
              >
                <Icon name="copy" size={16} />
                {t.frames.repeat}
              </Button>
              <Button
                size="small"
                disabled={!animated}
                onClick={() => {
                  reframe(removed(list, frames.current), frames.current - 1);
                }}
              >
                <Icon name="trash" size={16} />
                {t.frames.remove}
              </Button>
              <Button
                size="small"
                variant="ghost"
                disabled={frames.current === 0}
                onClick={() => {
                  reframe(moved(list, frames.current, frames.current - 1), frames.current - 1);
                }}
              >
                {t.frames.earlier}
              </Button>
              <Button
                size="small"
                variant="ghost"
                disabled={frames.current >= list.length - 1}
                onClick={() => {
                  reframe(moved(list, frames.current, frames.current + 1), frames.current + 1);
                }}
              >
                {t.frames.later}
              </Button>
            </div>
            {list.length >= FRAMES_MAX && <p className={styles.muted}>{t.frames.full}</p>}
            {list.length < FRAMES_MAX && nextTooBig && !tooBig && (
              <p className={styles.muted}>{t.frames.nextTooBig}</p>
            )}
            {animated && (
              <div className={styles.row}>
                <MsField
                  key={`${String(frames.current)}-${String(list[frames.current]?.ms ?? 0)}`}
                  label={t.frames.ms}
                  value={list[frames.current]?.ms ?? 100}
                  onChange={(ms) => {
                    reframe(timed(list, frames.current, ms), frames.current);
                  }}
                />
                <Button
                  size="small"
                  variant="ghost"
                  onClick={() => {
                    reframe(timed(list, null, list[frames.current]?.ms ?? 100), frames.current);
                  }}
                >
                  {t.frames.msAll}
                </Button>
                <Button
                  size="small"
                  aria-pressed={playing}
                  onClick={() => {
                    setPlayAt(frames.current);
                    setPlaying((p) => !p);
                  }}
                >
                  <Icon name={playing ? 'pause' : 'play'} size={16} />
                  {playing ? t.frames.pause : t.frames.play}
                </Button>
                <label className={styles.check} title={t.frames.onionHint}>
                  <input
                    type="checkbox"
                    checked={onion}
                    onChange={(e) => {
                      setOnion(e.target.checked);
                    }}
                  />
                  {t.frames.onion}
                </label>
              </div>
            )}
          </section>
        </div>

        <div className={styles.side}>
          {/* Parts and layers. */}
          <section className={styles.panel} aria-label={t.parts}>
            <div className={styles.row}>
              <strong>{t.parts}</strong>
              <span className={[styles.muted, styles.push].join(' ')}>{t.partsHint}</span>
            </div>
            <div className={styles.figureParts}>
              {PART_NAMES.map((part) => (
                <button
                  key={part}
                  type="button"
                  className={styles.partButton}
                  data-part={part}
                  aria-pressed={!hidden.includes(part)}
                  aria-label={
                    hidden.includes(part)
                      ? t.hidden({ part: t.partNames[part] })
                      : t.partNames[part]
                  }
                  onClick={() => {
                    togglePart(part);
                  }}
                  onDoubleClick={() => {
                    setHidden(PART_NAMES.filter((p) => p !== part));
                  }}
                >
                  {t.partNames[part]}
                </button>
              ))}
            </div>
            {hidden.length > 0 && (
              <Button
                size="small"
                variant="ghost"
                onClick={() => {
                  setHidden([]);
                }}
              >
                {t.showAll}
              </Button>
            )}
            <Segmented
              label={t.layer}
              fill
              options={(['base', 'outer', 'both'] as const).map((value) => ({
                value,
                label: t.layers[value],
              }))}
              value={layer}
              onChange={setLayer}
            />
            <p className={styles.muted}>{t.layerHint}</p>
          </section>

          {/* Colour, or how much pixels glow in the dark. */}
          <section className={styles.panel} aria-label={glowMode ? t.glow.title : t.color}>
            <Segmented
              label={t.paint}
              fill
              options={[
                { value: 'color' as const, label: t.color },
                { value: 'glow' as const, label: t.glow.title },
              ]}
              value={paintWhat}
              onChange={paintOn}
            />
            {glowMode ? (
              <>
                <label className={[styles.row, styles.levelRow].join(' ')}>
                  <span>{t.glow.level}</span>
                  <input
                    className={styles.level}
                    type="range"
                    min={1}
                    max={GLOW_FULL}
                    value={level}
                    onChange={(e) => {
                      setLevel(
                        Math.min(GLOW_FULL, Math.max(1, Math.round(Number(e.target.value)))),
                      );
                    }}
                  />
                  <span className={styles.num}>{level}</span>
                  <HelpTip label={t.glow.title}>{t.glow.hint}</HelpTip>
                </label>
                <div className={styles.levels} role="group" aria-label={t.glow.level}>
                  {GLOW_LEVELS.map((n) => (
                    <button
                      key={n}
                      type="button"
                      className={styles.levelButton}
                      // The scale's light, from the night's dark to the day's haze.
                      style={
                        {
                          '--level': `${String(Math.round((n / GLOW_FULL) * 100))}%`,
                        } as CSSProperties
                      }
                      aria-pressed={level === n}
                      aria-label={t.glow.levelN({ n })}
                      title={t.glow.levelN({ n })}
                      onClick={() => {
                        setLevel(n);
                      }}
                    />
                  ))}
                </div>
                <p className={styles.muted}>
                  {glowing > 0 ? t.glow.count({ n: glowing }) : t.glow.none}
                </p>
                {list.some((f) => f.picture.glows()) && (
                  <Button
                    size="small"
                    variant="ghost"
                    onClick={() => {
                      const made = list.map((f) => {
                        const step = new Step(f.picture);
                        clearGlow(step, f.picture);
                        return step.done();
                      });
                      history.push(joined(made));
                      changed();
                    }}
                  >
                    {t.glow.clear}
                  </Button>
                )}
              </>
            ) : (
              <>
                <ColorPicker texts={t} color={color} onChange={choose} />
                {layer === 'base' && color.a < 255 && (
                  <p className={styles.muted}>{t.opacityHint}</p>
                )}
                {recent.length > 0 && (
                  <>
                    <p className={styles.label}>{t.recent}</p>
                    <Swatches colors={recent} chosen={color} label={t.pickColor} onPick={choose} />
                  </>
                )}
                <p className={styles.label}>{t.skinColors}</p>
                <Swatches
                  colors={colors}
                  chosen={color}
                  label={t.pickColor}
                  onPick={choose}
                  onTwice={(from, to) => {
                    if (sameColor(from, to)) return;
                    // Every pixel of this colour, on every frame.
                    const made = list.map((f) => {
                      const step = new Step(f.picture);
                      replaceColor(step, f.picture, layout, from, to);
                      return step.done();
                    });
                    history.push(joined(made));
                    choose(to);
                    changed();
                  }}
                />
                <p className={styles.label}>{t.sets}</p>
                {COLOR_SETS.map((set) => (
                  <div key={set} className={styles.setRow}>
                    <span className={styles.setName}>{t.setNames[set]}</span>
                    <Swatches
                      colors={setColors(set)}
                      chosen={color}
                      label={t.pickColor}
                      onPick={choose}
                    />
                  </div>
                ))}
              </>
            )}
          </section>

          {/* Checks. */}
          <section className={styles.panel} aria-label={t.checks}>
            <strong>{t.checks}</strong>
            {checks.holes.length > 0 && (
              <>
                <Notice tone="warning">{t.holes({ n: checks.holes.length })}</Notice>
                <div className={styles.row}>
                  <Button
                    size="small"
                    onClick={() => {
                      setHolesShown(true);
                    }}
                  >
                    {t.show}
                  </Button>
                  <Button size="small" onClick={fixAll}>
                    {t.fixHoles}
                  </Button>
                </div>
              </>
            )}
            {checks.seeThrough.length > 0 && (
              <Notice tone="warning">{t.seeThrough({ n: checks.seeThrough.length })}</Notice>
            )}
            {clean(checks) && <p className={styles.muted}>{t.clean}</p>}
            {checks.emptyOuter && <p className={styles.muted}>{t.emptyOuter}</p>}
            <p className={styles.muted}>
              {t.fileSize({ kb: Math.max(1, Math.round(bytes / 1024)) })}
            </p>
          </section>
        </div>
      </div>
    </div>
  );
}

interface Doc {
  frames: Frames;
  history: History;
  version: number;
}

function sameColor(a: Rgba, b: Rgba): boolean {
  return a.r === b.r && a.g === b.g && a.b === b.b && a.a === b.a;
}

function Swatches({
  colors,
  chosen,
  label,
  onPick,
  onTwice,
}: {
  colors: readonly Rgba[];
  chosen: Rgba;
  label: (values: { hex: string }) => string;
  onPick: (c: Rgba) => void;
  onTwice?: (from: Rgba, to: Rgba) => void;
}) {
  // On a double-click, the first click switches `chosen` to the clicked swatch before
  // `dblclick` fires; remember the color active just before that click so `onTwice` can
  // still replace the clicked color with it.
  const beforePick = useRef<{ from: Rgba; to: Rgba; at: number } | null>(null);
  return (
    <div className={styles.swatches}>
      {colors.map((c) => {
        const hex = hexOf(c);
        return (
          <button
            key={hex}
            type="button"
            className={styles.swatch}
            style={{ background: hex }}
            aria-pressed={sameColor(c, chosen)}
            aria-label={label({ hex })}
            title={hex}
            onClick={(event) => {
              if (onTwice !== undefined && event.detail === 1 && !sameColor(c, chosen)) {
                beforePick.current = { from: c, to: chosen, at: Date.now() };
              }
              onPick(c);
            }}
            onDoubleClick={
              onTwice === undefined
                ? undefined
                : () => {
                    const saved = beforePick.current;
                    beforePick.current = null;
                    const target =
                      saved !== null && sameColor(saved.from, c) && Date.now() - saved.at <= 1000
                        ? saved.to
                        : chosen;
                    onTwice(c, target);
                  }
            }
          />
        );
      })}
    </div>
  );
}

/** A frame, small, as its texture: drawn again when the document changes. */
function FrameThumb({ picture, version }: { picture: Picture; version: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = canvas.current;
    if (c === null) return;
    if (c.width !== picture.size) {
      c.width = picture.size;
      c.height = picture.size;
    }
    c.getContext('2d')?.putImageData(
      new ImageData(picture.data.slice(), picture.size, picture.size),
      0,
      0,
    );
  }, [picture, version]);
  return <canvas ref={canvas} className={styles.frameThumb} aria-hidden="true" />;
}

/** A frame's time: typed freely, taken within the bounds when the field is left. */
function MsField({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number;
  onChange: (ms: number) => void;
}) {
  const [text, setText] = useState(String(value));
  const take = () => {
    const ms = frameMs(Number(text));
    setText(String(ms));
    if (ms !== value) onChange(ms);
  };
  return (
    <label className={styles.row}>
      <span>{label}</span>
      <input
        className={[forms.input, styles.msInput].join(' ')}
        type="number"
        inputMode="numeric"
        min={FRAME_MS_MIN}
        max={FRAME_MS_MAX}
        step={10}
        value={text}
        onChange={(e) => {
          setText(e.target.value.slice(0, 6));
        }}
        onBlur={take}
        onKeyDown={(e) => {
          if (e.key === 'Enter') take();
        }}
      />
    </label>
  );
}

let checker: { key: string; canvas: HTMLCanvasElement } | null = null;

/** The check under see-through pixels, one texel a pixel: made once for a layout and
 * its colours, then only scaled (a 256 texture has some 40 000 face pixels). */
function checkerOf(layout: Layout, a: string, b: string): HTMLCanvasElement {
  const key = `${String(layout.size)}|${String(layout.slim)}|${a}|${b}`;
  if (checker?.key === key) return checker.canvas;
  const size = layout.size;
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  const c = canvas.getContext('2d');
  if (c !== null) {
    for (const [i, color] of [a, b].entries()) {
      c.fillStyle = color;
      for (const f of layout.faces) {
        for (let y = f.y; y < f.y + f.h; y++) {
          for (let x = f.x; x < f.x + f.w; x++) {
            if ((Math.floor(x / 2) + Math.floor(y / 2)) % 2 === i) c.fillRect(x, y, 1, 1);
          }
        }
      }
    }
  }
  checker = { key, canvas };
  return canvas;
}

interface UnwrapOptions {
  px: number;
  /** The frame before, shown through where this one differs ("Onion skin"). */
  under: Picture | null;
  grid: boolean;
  /** Glow mode: each pixel as bright as it glows, the rest dark. */
  night: boolean;
  hidden: readonly PartName[];
  hover: [number, number] | null;
  holes: readonly number[];
  labels: (part: PartName, outer: boolean) => string;
}

/** The texture, large: transparent pixels as a check, the parts labelled, the outer
 * layer dashed, hidden parts dimmed, the pixel under the pointer lit. */
function drawUnwrap(canvas: HTMLCanvasElement, picture: Picture, layout: Layout, o: UnwrapOptions) {
  const size = picture.size;
  const px = o.px;
  const side = size * px;
  if (canvas.width !== side) {
    canvas.width = side;
    canvas.height = side;
  }
  const c = canvas.getContext('2d');
  if (c === null) return;
  const css = getComputedStyle(canvas);
  const v = (name: string, fallback: string) => css.getPropertyValue(name).trim() || fallback;
  const sunken = v('--color-surface-sunken', '#eef1ee');
  const checkA = v('--color-surface', '#ffffff');
  const checkB = v('--color-border-soft', '#e3e7e3');
  const lineColor = v('--color-border', '#c9d1c9');
  const text = v('--color-text-2', '#3b4a40');
  const accent = v('--color-accent', '#1f7a4d');
  const danger = v('--color-danger-text', '#b42318');
  c.clearRect(0, 0, side, side);
  c.fillStyle = sunken;
  c.fillRect(0, 0, side, side);
  // Faces: a check under see-through pixels, then the pixels.
  const image = c.createImageData(size, size);
  if (o.night) {
    const dark = picture.clone();
    atNight(dark);
    image.data.set(dark.data);
  } else {
    image.data.set(picture.data);
  }
  const pixels = document.createElement('canvas');
  pixels.width = size;
  pixels.height = size;
  pixels.getContext('2d')?.putImageData(image, 0, 0);
  c.imageSmoothingEnabled = false;
  c.drawImage(checkerOf(layout, checkA, checkB), 0, 0, side, side);
  c.drawImage(pixels, 0, 0, side, side);
  if (o.under !== null && o.under.size === size) {
    const ghost = c.createImageData(size, size);
    for (let i = 0; i < size * size; i++) {
      if (o.under.word(i) === picture.word(i) || o.under.alpha(i) === 0) continue;
      ghost.data.set(o.under.data.subarray(i * 4, i * 4 + 3), i * 4);
      ghost.data[i * 4 + 3] = 110;
    }
    const layer = document.createElement('canvas');
    layer.width = size;
    layer.height = size;
    layer.getContext('2d')?.putImageData(ghost, 0, 0);
    c.drawImage(layer, 0, 0, side, side);
  }
  if (o.grid) {
    c.strokeStyle = lineColor;
    c.globalAlpha = 0.35;
    c.lineWidth = 1;
    c.beginPath();
    for (let i = 0; i <= size; i++) {
      c.moveTo(i * px + 0.5, 0);
      c.lineTo(i * px + 0.5, side);
      c.moveTo(0, i * px + 0.5);
      c.lineTo(side, i * px + 0.5);
    }
    c.stroke();
    c.globalAlpha = 1;
  }
  // Each part's box: hidden ones dimmed, the outer layer dashed, a label on top.
  // Labels keep one size on the screen, however large the canvas is drawn.
  const shownWidth = canvas.getBoundingClientRect().width;
  const scale = shownWidth > 0 ? side / shownWidth : 1;
  const font = Math.round(11 * scale);
  const boxH = Math.round(16 * scale);
  for (const part of PART_NAMES) {
    for (const layer of ['base', 'outer'] as const) {
      const faces = layout.faces.filter((f) => f.part === part && f.layer === layer);
      const x0 = Math.min(...faces.map((f) => f.x));
      const y0 = Math.min(...faces.map((f) => f.y));
      const x1 = Math.max(...faces.map((f) => f.x + f.w));
      const y1 = Math.max(...faces.map((f) => f.y + f.h));
      if (o.hidden.includes(part)) {
        c.fillStyle = sunken;
        c.globalAlpha = 0.75;
        for (const f of faces) c.fillRect(f.x * px, f.y * px, f.w * px, f.h * px);
        c.globalAlpha = 1;
      }
      c.strokeStyle = lineColor;
      c.lineWidth = 1.5;
      c.setLineDash(layer === 'outer' ? [5, 4] : []);
      c.strokeRect(x0 * px + 0.75, y0 * px + 0.75, (x1 - x0) * px - 1.5, (y1 - y0) * px - 1.5);
      c.setLineDash([]);
      const label = o.labels(part, layer === 'outer');
      c.font = `600 ${String(font)}px system-ui, sans-serif`;
      const w = c.measureText(label).width;
      c.fillStyle = sunken;
      c.globalAlpha = 0.9;
      c.fillRect(x0 * px + 2, y0 * px + 2, w + 8 * scale, boxH);
      c.globalAlpha = 1;
      c.fillStyle = text;
      c.textBaseline = 'middle';
      // From the box's left corner in every language (the canvas does not flip).
      c.textAlign = 'left';
      c.fillText(label, x0 * px + 2 + 4 * scale, y0 * px + 2 + boxH / 2);
    }
  }
  c.strokeStyle = danger;
  c.lineWidth = 2;
  for (const i of o.holes)
    c.strokeRect((i % size) * px + 1, Math.floor(i / size) * px + 1, px - 2, px - 2);
  if (o.hover !== null) {
    c.strokeStyle = accent;
    c.lineWidth = 2;
    c.strokeRect(o.hover[0] * px + 1, o.hover[1] * px + 1, px - 2, px - 2);
  }
}
