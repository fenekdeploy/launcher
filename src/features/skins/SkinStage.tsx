import {
  type ReactNode,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { createPortal } from 'react-dom';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Segmented } from '../../components/Segmented';
import { Icon } from '../../components/Icon';
import { ipc, skinsProblem } from '../../lib/ipc';
import type { SkinsProblem } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { onPhone } from '../instances/onPhone';
import { SkinPreview } from './SkinPreview';
import { Toggle } from './Toggle';
import type { StageDecor } from './decor3d';
import styles from './Skins.module.css';
import {
  type BodyAnimation,
  type Frames,
  type Scene,
  Stage3D,
  VIEW_ANGLES,
  type ViewAngle,
  webglAvailable,
} from './stage3d';
import { factsOf } from './facts';
import {
  type Texture,
  cutFrames,
  frameDurations,
  loadImage,
  plainSkin,
  reducedMotion,
} from './textures';

const WIDTH = 440;
const HEIGHT = 520;
/** The small figure as it was, in a corner while something is tried on. */
const BEFORE_WIDTH = 120;
const BEFORE_HEIGHT = 152;
/** The saved picture, pixels square. */
const PICTURE = 1024;

type Background = 'theme' | 'day' | 'night' | 'cave';
const BACKGROUNDS: readonly Background[] = ['theme', 'day', 'night', 'cave'];
const MAIN_ANIMATIONS: readonly BodyAnimation[] = ['idle', 'walk', 'run'];
const MORE_ANIMATIONS: readonly BodyAnimation[] = ['wave', 'crouch', 'hit', 'fly'];

/** What the character wears. */
export interface Outfit {
  skin: Texture | null;
  cape: Texture | null;
}

let loads = 0;

/** A texture's frames, cut once per file; null while they are cut. */
function useFrames(texture: Texture | null): Frames | null {
  const [cut, setCut] = useState<{ src: string; key: string; frames: HTMLCanvasElement[] } | null>(
    null,
  );
  const src = texture?.src ?? null;
  const kind = texture?.kind;
  const width = texture?.width ?? 0;
  const height = texture?.height ?? 0;
  const count = texture?.frames ?? 1;
  useEffect(() => {
    if (src === null || kind === undefined) return;
    let live = true;
    loadImage(src)
      .then((image) => {
        if (!live) return;
        loads += 1;
        const frames = cutFrames(image, {
          src,
          kind,
          slim: false,
          width,
          height,
          frames: count,
          frameMs: [],
        });
        setCut({ src, key: String(loads), frames });
      })
      .catch(() => {
        if (live) setCut({ src, key: '', frames: [] });
      });
    return () => {
      live = false;
    };
  }, [src, kind, width, height, count]);
  const durations = texture === null ? '' : frameDurations(texture.frames, texture.frameMs).join();
  return useMemo(() => {
    if (cut === null || cut.src !== src || cut.frames.length === 0) return null;
    return { key: cut.key, frames: cut.frames, durations: durations.split(',').map(Number) };
  }, [cut, src, durations]);
}

/** The game's own skin, drawn by us (Mojang's may not be copied); drawn once a
 * character is there to wear it. */
function usePlainSkin(needed: boolean): Frames | null {
  return useMemo(
    () => (needed ? { key: 'plain', frames: [plainSkin()], durations: [100] } : null),
    [needed],
  );
}

interface PopoverPlace {
  top: number;
  end: number;
}

/**
 * Floating panel anchored to a button in the stage controls: rendered in a portal so the
 * sticky stage column's overflow never clips it, and flipped upward when the window has
 * no room below.
 */
function StagePopover({
  open,
  anchor,
  panelId,
  label,
  onClose,
  children,
}: {
  open: boolean;
  anchor: HTMLButtonElement | null;
  panelId: string;
  label: string;
  onClose: (refocus: boolean) => void;
  children: ReactNode;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<PopoverPlace | null>(null);

  useLayoutEffect(() => {
    if (!open || anchor === null) return;
    const rect = anchor.getBoundingClientRect();
    const height = panel.current?.offsetHeight ?? 200;
    const width = panel.current?.offsetWidth ?? 220;
    const below = window.innerHeight - rect.bottom;
    const top = below >= height + 8 || below >= rect.top ? rect.bottom + 6 : rect.top - height - 6;
    const rtl = getComputedStyle(anchor).direction === 'rtl';
    const rawEnd = rtl ? rect.left : window.innerWidth - rect.right;
    const maxEnd = Math.max(8, window.innerWidth - width - 8);
    setPlace({
      top: Math.max(8, Math.min(top, window.innerHeight - height - 8)),
      end: Math.max(8, Math.min(rawEnd, maxEnd)),
    });
  }, [open, anchor]);

  useEffect(() => {
    if (!open) return;
    const onPointer = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (anchor?.contains(target) || panel.current?.contains(target)) return;
      onClose(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      onClose(true);
    };
    const onScroll = (event: Event) => {
      if (event.target instanceof Node && panel.current?.contains(event.target)) return;
      onClose(false);
    };
    const onResize = () => {
      onClose(false);
    };
    document.addEventListener('pointerdown', onPointer);
    document.addEventListener('keydown', onKey);
    window.addEventListener('scroll', onScroll, true);
    window.addEventListener('resize', onResize);
    return () => {
      document.removeEventListener('pointerdown', onPointer);
      document.removeEventListener('keydown', onKey);
      window.removeEventListener('scroll', onScroll, true);
      window.removeEventListener('resize', onResize);
    };
  }, [open, anchor, onClose]);

  if (!open) return null;
  return createPortal(
    <div
      ref={panel}
      id={panelId}
      role="group"
      aria-label={label}
      className={styles.stagePopover}
      style={
        place === null
          ? { visibility: 'hidden' }
          : { top: `${String(place.top)}px`, insetInlineEnd: `${String(place.end)}px` }
      }
    >
      {children}
    </div>,
    document.body,
  );
}

/** A character on a canvas, made when the canvas is there; null while it is made,
 * and `failed` when WebGL does not start. */
function useStage(
  canvas: HTMLCanvasElement | null,
  width: number,
  height: number,
): { stage: Stage3D | null; failed: boolean } {
  const [stage, setStage] = useState<Stage3D | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (canvas === null) return;
    let live = true;
    let made: Stage3D | null = null;
    Stage3D.create(canvas, width, height)
      .then((s) => {
        if (live) {
          made = s;
          setStage(s);
        } else {
          s.dispose();
        }
      })
      .catch(() => {
        if (live) setFailed(true);
      });
    return () => {
      live = false;
      made?.dispose();
      setStage(null);
    };
  }, [canvas, width, height]);
  return { stage, failed };
}

export interface SkinStageProps {
  /** What is worn on the account now. */
  worn: Outfit;
  /** What is being tried on (a picked file), or null. */
  trial: Outfit | null;
  /** The nick over the head and in the picture's name. */
  nick: string | null;
  /** A frame held still by the frame editor, or null. */
  frame: number | null;
  /** Right under the character (the strip of frames). */
  below?: ReactNode;
  /** At the end of the line over the character, across from what it shows. */
  headEnd?: ReactNode;
  /** Increment to turn the 3D camera toward the back (e.g. when trying on a cape). */
  focusBack?: number;
  /** The 3D cosmetics shown on the character, and those worn now (the
   * "before" figure's). */
  decor?: readonly StageDecor[];
  wornDecor?: readonly StageDecor[];
}

export type Back = 'cape' | 'elytra';

const NO_DECOR: readonly StageDecor[] = [];

/** The character and how it is shown: pose, angle, background, layers,
 * before and after, how players without the mod see it, a picture of it. */
export function SkinStage({
  worn,
  trial,
  nick,
  frame,
  below,
  headEnd,
  focusBack = 0,
  decor = NO_DECOR,
  wornDecor = NO_DECOR,
}: SkinStageProps) {
  const s = strings.accounts.skins;
  const [animation, setAnimation] = useState<BodyAnimation>('idle');
  const [view, setView] = useState<ViewAngle | null>('spin');
  const [background, setBackground] = useState<Background>('theme');
  const [layer2, setLayer2] = useState(true);
  const [nameTag, setNameTag] = useState(false);
  const [compare, setCompare] = useState(true);
  const [noMod, setNoMod] = useState(false);
  const [back, setBack] = useState<Back>('cape');
  const [canvas, setCanvas] = useState<HTMLCanvasElement | null>(null);
  const [beforeCanvas, setBeforeCanvas] = useState<HTMLCanvasElement | null>(null);
  const [lost, setLost] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  const [problem, setProblem] = useState<SkinsProblem | null>(null);
  const can3d = useMemo(() => webglAvailable(), []);
  // With "reduce motion" the character stands still until Play is pressed.
  const [paused, setPaused] = useState(reducedMotion);
  const [viewOpen, setViewOpen] = useState(false);
  const [openPanel, setOpenPanel] = useState<'poses' | 'options' | null>(null);
  const [posesAnchor, setPosesAnchor] = useState<HTMLButtonElement | null>(null);
  const [optionsAnchor, setOptionsAnchor] = useState<HTMLButtonElement | null>(null);
  const posesPanelId = useId();
  const optionsPanelId = useId();
  const closePoses = useCallback(
    (refocus: boolean) => {
      setOpenPanel(null);
      if (refocus) posesAnchor?.focus();
    },
    [posesAnchor],
  );
  const closeOptions = useCallback(
    (refocus: boolean) => {
      setOpenPanel(null);
      if (refocus) optionsAnchor?.focus();
    },
    [optionsAnchor],
  );
  const extraPose = MORE_ANIMATIONS.includes(animation);
  const optionsChanged = !layer2 || nameTag || !compare || noMod;

  const shown: Outfit = noMod ? { skin: null, cape: null } : (trial ?? worn);
  const skinFrames = useFrames(shown.skin);
  const capeFrames = useFrames(shown.cape);
  const wornSkin = useFrames(worn.skin);
  const wornCape = useFrames(worn.cape);
  const showBefore = compare && trial !== null && !noMod;

  const main = useStage(can3d && !lost ? canvas : null, WIDTH, HEIGHT);
  const before = useStage(
    can3d && !lost && showBefore ? beforeCanvas : null,
    BEFORE_WIDTH,
    BEFORE_HEIGHT,
  );
  const flat = !can3d || lost || main.failed;
  const plain = usePlainSkin(main.stage !== null);

  const scene: Scene = {
    skin: shown.skin === null ? plain : skinFrames,
    slim: shown.skin?.slim ?? false,
    cape: capeFrames,
    back,
    animation,
    layer2,
    nameTag: nameTag && nick !== null ? nick : null,
    frame,
    moving: !paused,
    decor: noMod ? NO_DECOR : decor,
  };
  useEffect(() => {
    main.stage?.set(scene);
  });
  useEffect(() => {
    before.stage?.set({
      ...scene,
      skin: worn.skin === null ? plain : wornSkin,
      slim: worn.skin?.slim ?? false,
      cape: wornCape,
      nameTag: null,
      frame: null,
      decor: wornDecor,
    });
  });

  // A lost WebGL context (a driver reset, sleep) gives way to the flat view.
  useEffect(() => {
    if (canvas === null) return;
    const onLost = () => {
      setLost(true);
    };
    canvas.addEventListener('webglcontextlost', onLost);
    return () => {
      canvas.removeEventListener('webglcontextlost', onLost);
    };
  }, [canvas]);

  const pickView = (next: ViewAngle) => {
    setView(next);
    main.stage?.setView(next);
  };

  const lastFocusBack = useRef(focusBack);
  useEffect(() => {
    // Kept until the stage is made, which then turns to the back.
    if (focusBack === 0 || focusBack === lastFocusBack.current || main.stage === null) return;
    lastFocusBack.current = focusBack;
    setView('back');
    main.stage.setView('back');
  }, [focusBack, main.stage]);

  const savePicture = async () => {
    if (main.stage === null) return;
    setSaving(true);
    setSaved(null);
    setProblem(null);
    try {
      const url = main.stage.snapshot(PICTURE);
      const data = url.slice(url.indexOf(',') + 1);
      const name = await ipc.skinsSavePicture(
        data,
        nick ?? 'skin',
        strings.windowTitles.saveSkinPicture,
      );
      if (name !== null) setSaved(s.pictureSaved({ name }));
    } catch (e) {
      setProblem(skinsProblem(e));
    } finally {
      setSaving(false);
    }
  };

  /** The skin or cape file as it is, without drawing it; with `share`, a phone's share
   * sheet takes it instead of a save. */
  const saveFile = async (texture: Texture, share = false) => {
    setSaving(true);
    setSaved(null);
    setProblem(null);
    try {
      const data = texture.src.slice(texture.src.indexOf(',') + 1);
      const name = await ipc.skinsSaveTexture(
        texture.kind,
        data,
        `${nick ?? 'skin'}-${texture.kind}`,
        texture.kind === 'skin'
          ? strings.windowTitles.saveSkinFile
          : strings.windowTitles.saveCapeFile,
        share,
      );
      if (name !== null && !share) setSaved(s.pictureSaved({ name }));
    } catch (e) {
      setProblem(skinsProblem(e));
    } finally {
      setSaving(false);
    }
  };

  const downloads: MenuItem[] = [
    {
      kind: 'item',
      key: 'model',
      label: s.downloadModel,
      hint: s.downloadModelHint,
      onSelect: () => {
        if (!saving) void savePicture();
      },
    },
  ];
  for (const texture of [shown.skin, shown.cape]) {
    if (texture === null) continue;
    const skin = texture.kind === 'skin';
    downloads.push({
      kind: 'item',
      key: texture.kind,
      label: skin ? s.downloadSkin : s.downloadCape,
      hint: skin ? s.downloadSkinHint : s.downloadCapeHint,
      onSelect: () => {
        if (!saving) void saveFile(texture);
      },
    });
  }
  if (onPhone() && shown.skin !== null) {
    const skin = shown.skin;
    downloads.push({
      kind: 'item',
      key: 'shareSkin',
      label: strings.phoneFiles.shareSkin,
      hint: strings.phoneFiles.shareSkinHint,
      onSelect: () => {
        if (!saving) void saveFile(skin, true);
      },
    });
  }

  const showsCape = shown.cape !== null;

  return (
    <div className={styles.stage} data-view-open={viewOpen || undefined}>
      {/* No line kept over the picture when nothing stands in it. */}
      {(noMod || headEnd != null) && (
        <div className={styles.stageHead}>
          {/* Trying on or worn shows in the picture and the grid; only a warning is said. */}
          {noMod && <span className={styles.stageTag}>{s.tag.noMod}</span>}
          {headEnd}
        </div>
      )}
      <div className={styles.view} data-background={background} data-flat={flat || undefined}>
        {flat ? (
          <div className={styles.flat}>
            {shown.skin !== null ? (
              <>
                <SkinPreview {...shown.skin} label={s.flatSkinFront} frame={frame ?? undefined} />
                <SkinPreview
                  {...shown.skin}
                  label={s.flatSkinBack}
                  side="back"
                  frame={frame ?? undefined}
                />
              </>
            ) : (
              <p className={styles.hint}>{noMod ? s.plainFacts : s.noSkin}</p>
            )}
            {shown.cape !== null && (
              <SkinPreview {...shown.cape} label={s.flatCape} frame={frame ?? undefined} />
            )}
            <p className={styles.hint}>{s.flat}</p>
          </div>
        ) : (
          <canvas
            ref={setCanvas}
            className={styles.canvas}
            width={WIDTH}
            height={HEIGHT}
            tabIndex={0}
            role="img"
            aria-label={s.stageLabel}
            // Left and right turn the character for a gamepad too; up and down pass on.
            data-pad-arrows
            onPointerEnter={() => main.stage?.hover(true)}
            onPointerLeave={() => main.stage?.hover(false)}
            onDoubleClick={() => main.stage?.reset()}
            onKeyDown={(event) => {
              if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
              event.preventDefault();
              setView(null);
              main.stage?.turn((event.key === 'ArrowLeft' ? -1 : 1) * (Math.PI / 12));
            }}
          />
        )}
        {!flat && main.stage !== null && (
          <>
            <button
              type="button"
              className={[styles.stageButton, styles.pauseButton].join(' ')}
              aria-label={paused ? s.play : s.pause}
              title={paused ? s.play : s.pause}
              onClick={() => {
                setPaused((now) => !now);
              }}
            >
              <Icon name={paused ? 'play' : 'pause'} size={18} />
            </button>
            <span className={styles.downloadMenu} aria-busy={saving || undefined}>
              <MoreMenu
                label={s.download}
                ariaLabel={s.download}
                icon={<Icon name="downloads" size={18} />}
                caret={false}
                current={false}
                buttonClassName={styles.stageButton}
                entries={downloads}
              />
            </span>
          </>
        )}
        {showsCape && !flat && (
          // Cape or elytra, in the picture's corner.
          <div className={styles.backSwitch}>
            <Segmented
              compact
              label={s.backLabel}
              options={[
                { value: 'cape', label: s.backCape },
                { value: 'elytra', label: s.backElytra },
              ]}
              value={back}
              onChange={setBack}
            />
          </div>
        )}
        {showBefore && !flat && (
          <figure className={styles.before}>
            <canvas
              ref={setBeforeCanvas}
              width={BEFORE_WIDTH}
              height={BEFORE_HEIGHT}
              aria-hidden="true"
            />
            <figcaption>{s.before}</figcaption>
          </figure>
        )}
      </div>
      {below}

      {/* Pose, view and background fold under one button: the column
          then fits the window beside a long wardrobe, with no scroll of its own. */}
      <Button
        variant="ghost"
        size="small"
        aria-expanded={viewOpen}
        onClick={() => {
          setViewOpen(!viewOpen);
        }}
      >
        <Icon name="sliders" size={16} />
        {s.viewOptions}
        <Icon name="chev" size={16} />
      </Button>
      {viewOpen && (
        <>
          <div className={styles.stageControls}>
            <div className={styles.poseSegmented} role="group" aria-label={s.animations.label}>
              {MAIN_ANIMATIONS.map((item) => (
                <button
                  key={item}
                  type="button"
                  aria-pressed={animation === item}
                  onClick={() => {
                    setAnimation(item);
                    setOpenPanel(null);
                  }}
                >
                  {s.animations[item]}
                </button>
              ))}
              <button
                ref={setPosesAnchor}
                type="button"
                className={styles.poseMore}
                aria-pressed={extraPose}
                aria-haspopup="true"
                aria-expanded={openPanel === 'poses'}
                aria-controls={openPanel === 'poses' ? posesPanelId : undefined}
                title={extraPose ? s.animations[animation] : strings.nav.more}
                onClick={() => {
                  setOpenPanel((now) => (now === 'poses' ? null : 'poses'));
                }}
              >
                <span className={styles.poseMoreLabel}>
                  {extraPose ? s.animations[animation] : strings.nav.more}
                </span>
                <Icon name="chev" size={14} />
              </button>
            </div>
            <Segmented
              compact
              fill
              label={s.views.label}
              value={view}
              options={VIEW_ANGLES.map((angle) => ({ value: angle, label: s.views[angle] }))}
              onChange={pickView}
            />
            <div className={styles.stageBarRow}>
              <Segmented
                compact
                fill
                label={s.backgrounds.label}
                value={background}
                options={BACKGROUNDS.map((bg) => ({ value: bg, label: s.backgrounds[bg] }))}
                onChange={setBackground}
              />
              <button
                ref={setOptionsAnchor}
                type="button"
                className={styles.stageOptionsButton}
                aria-label={s.viewOptions}
                title={s.viewOptions}
                aria-haspopup="true"
                aria-expanded={openPanel === 'options'}
                aria-controls={openPanel === 'options' ? optionsPanelId : undefined}
                onClick={() => {
                  setOpenPanel((now) => (now === 'options' ? null : 'options'));
                }}
              >
                <Icon name="sliders" size={16} />
                {optionsChanged && <span className={styles.stageOptionsDot} aria-hidden="true" />}
              </button>
            </div>
            <StagePopover
              open={openPanel === 'poses'}
              anchor={posesAnchor}
              panelId={posesPanelId}
              label={s.animations.label}
              onClose={closePoses}
            >
              {MORE_ANIMATIONS.map((item) => (
                <button
                  key={item}
                  type="button"
                  className={styles.stageMenuItem}
                  aria-pressed={animation === item}
                  onClick={() => {
                    setAnimation(item);
                    closePoses(true);
                  }}
                >
                  <span>{s.animations[item]}</span>
                  {animation === item && <Icon name="check" size={14} />}
                </button>
              ))}
            </StagePopover>
            <StagePopover
              open={openPanel === 'options'}
              anchor={optionsAnchor}
              panelId={optionsPanelId}
              label={s.viewOptions}
              onClose={closeOptions}
            >
              <Toggle label={s.layer2} on={layer2} onChange={setLayer2} />
              <Toggle
                label={s.nameTag}
                on={nameTag}
                disabled={nick === null}
                onChange={setNameTag}
              />
              <Toggle label={s.compare} on={compare} onChange={setCompare} />
              <Toggle label={s.noMod} on={noMod} onChange={setNoMod} />
            </StagePopover>
          </div>
          <div className={styles.facts}>
            {noMod ? (
              <p>{s.noModHint}</p>
            ) : (
              <>
                <p>
                  <span className={styles.factsKind}>{s.skin}</span>{' '}
                  {shown.skin !== null ? factsOf(shown.skin) : s.plainFacts}
                </p>
                {shown.cape !== null && (
                  <p>
                    <span className={styles.factsKind}>{s.cape}</span> {factsOf(shown.cape)}
                  </p>
                )}
              </>
            )}
          </div>
        </>
      )}
      {!flat && (saved !== null || problem !== null) && (
        <div className={styles.pictureRow}>
          {saved !== null && (
            <p role="status" dir="auto">
              {saved}
            </p>
          )}
          {problem !== null && <p role="alert">{s.problems[problem]}</p>}
        </div>
      )}
    </div>
  );
}
