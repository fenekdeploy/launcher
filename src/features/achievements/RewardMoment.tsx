// The moment achievements bring cosmetics (variant A): a window over the launcher
// with the player's own figure wearing what was opened, pixel cubes thrown out once, the
// new badges and a row per reward to put it on. One achievement, several, several for one
// slot (the figure shows them in turn) and very many (the list folds, the window never
// grows past the screen) all take this window; a phone shows it as a sheet.
import { ErrorLine } from '../../components/ErrorLine';
import {
  type CSSProperties,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type {
  AchievementItem,
  DecorCatalog,
  DecorItem,
  DecorMine,
  Trophy,
} from '../../lib/contracts';
import { usePhoneBack } from '../../app/useBackCloses';
import { saidAs } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { useSideways } from '../../lib/phoneScreen';
import { strings } from '../../lib/strings';
import { handOverDecor, useStageDecor } from '../skins/decorData';
import { type StageFocus, Stage3D, type Frames, webglAvailable } from '../skins/stage3d';
import { loadImage, plainSkin, reducedMotion } from '../skins/textures';
import { Badge } from './parts';
import {
  NO_LOOKS,
  useStageTrophies,
  useTrophyView,
  wearTrophies,
  withWornTrophies,
} from './trophies';
import {
  type Rewards,
  TrophyLooksContext,
  onePerSlot,
  rewardName,
  slotName,
  useDecorMine,
  useDecorPreview,
  useOwnSkin,
  useTrophyPicture,
  wearRewards,
} from './rewards';
import { words } from './words';
import styles from './RewardMoment.module.css';

const t = strings.achievements;
const r = strings.achievements.rewards;

/** Badges shown in a row at most; the rest are counted. */
const MAX_BADGES = 4;
/** Reward rows shown before the list folds. */
const MAX_ROWS = 3;
/** Names in the "also earned" line at most; more become a link. */
const MAX_ALSO = 3;
/** Trophy pictures in the trophies row at most. */
const MAX_TROPHY_ICONS = 4;
/** How long the figure shows one of several items for the same slot. */
const TURN_MS = 3000;
const NO_TROPHIES: readonly Trophy[] = [];

/** The figure wearing `items`, turning slowly; the player's own skin when signed in. */
export function RewardStage({
  catalog,
  items,
  trophies = NO_TROPHIES,
  width,
  height,
  waving,
  focus = null,
  solo = false,
  onStage,
}: {
  catalog: DecorCatalog | null;
  items: readonly DecorItem[];
  /** Trophies worn too, their icons from the screen's. */
  trophies?: readonly Trophy[];
  width: number;
  height: number;
  waving: boolean;
  /** Optional body-zone camera focus (e.g. head, back, hip); null shows the whole character. */
  focus?: StageFocus | null;
  /** Hides the character body and frames the 3D cosmetic or trophy by itself. */
  solo?: boolean;
  /** Called when the underlying Stage3D instance mounts or disposes (for zoom controls). */
  onStage?: ((stage: Stage3D | null) => void) | undefined;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const liveStage = useRef<Stage3D | null>(null);
  const onStageRef = useRef(onStage);
  useLayoutEffect(() => {
    onStageRef.current = onStage;
  });
  const [stage, setStage] = useState<Stage3D | null>(null);
  const ownSkin = useOwnSkin();
  const own = ownSkin === undefined || ownSkin === null ? ownSkin : ownSkin.src;
  const slim = ownSkin?.slim ?? false;
  const [loaded, setLoaded] = useState<{ src: string; frames: Frames | null } | null>(null);
  useEffect(() => {
    if (own === undefined || own === null) return;
    let live = true;
    loadImage(own)
      .then((image) => {
        if (!live) return;
        const frame = document.createElement('canvas');
        frame.width = image.width;
        frame.height = Math.min(image.height, image.width);
        frame.getContext('2d')?.drawImage(image, 0, 0);
        setLoaded({ src: own, frames: { key: own.slice(-32), frames: [frame], durations: [100] } });
      })
      .catch(() => {
        if (live) setLoaded({ src: own, frames: null });
      });
    return () => {
      live = false;
    };
  }, [own]);
  const plain = useMemo<Frames>(
    () => ({ key: 'plain', frames: [plainSkin()], durations: [100] }),
    [],
  );
  // The own skin once it is drawn; the plain one without, or when it cannot be.
  const skin: Frames | null =
    own === undefined
      ? null
      : own === null
        ? plain
        : loaded?.src === own
          ? (loaded.frames ?? plain)
          : null;
  const ids = useMemo(() => items.map((i) => i.id), [items]);
  const cosmetics = useStageDecor(catalog, ids, own ?? null, slim);
  const shownTrophies = useStageTrophies(trophies, useContext(TrophyLooksContext));
  const decor = useMemo(() => [...cosmetics, ...shownTrophies], [cosmetics, shownTrophies]);
  const tall = items.some((i) => i.slot === 'back' || i.slot === 'head');
  // Made once; a new size only resizes it (a new stage each time would take a new
  // WebGL context while the old one is let go).
  const size = useRef({ width, height });
  useEffect(() => {
    size.current = { width, height };
  }, [width, height]);
  useEffect(() => {
    const c = canvas.current;
    if (c === null || !webglAvailable()) return;
    let live = true;
    let made: Stage3D | null = null;
    Stage3D.create(c, size.current.width, size.current.height)
      .then((s) => {
        if (!live) {
          s.dispose();
          return;
        }
        made = s;
        liveStage.current = s;
        setStage(s);
        onStageRef.current?.(s);
      })
      .catch(() => undefined);
    return () => {
      live = false;
      if (liveStage.current === made) {
        liveStage.current = null;
        onStageRef.current?.(null);
      }
      made?.dispose();
      setStage(null);
    };
  }, []);
  useEffect(() => {
    stage?.setSize(width, height);
  }, [stage, width, height]);
  useEffect(() => {
    if (stage === null || stage !== liveStage.current || skin === null) return;
    stage.setZoom(tall ? 0.58 : 0.66);
    stage.set({
      skin,
      slim,
      cape: null,
      back: 'cape',
      animation: waving ? 'wave' : 'idle',
      layer2: true,
      nameTag: null,
      frame: null,
      moving: !reducedMotion(),
      decor,
    });
    stage.setFocus(focus);
    stage.setSolo(solo);
    stage.setView('spin');
  }, [stage, skin, slim, decor, waving, tall, focus, solo]);
  return (
    <canvas
      ref={canvas}
      className={styles.canvas}
      onPointerEnter={() => liveStage.current?.hover(true)}
      onPointerLeave={() => liveStage.current?.hover(false)}
      onDoubleClick={() => liveStage.current?.reset()}
    />
  );
}

/** Pixel cubes thrown out once from the middle. */
function Burst({ count = 26 }: { count?: number }) {
  const cubes = useMemo(
    () =>
      Array.from({ length: count }, (_, i) => {
        const angle = (i / count) * Math.PI * 2 + (i % 3) * 0.3;
        const reach = 140 + ((i * 37) % 90);
        return {
          dx: Math.cos(angle) * reach,
          dy: Math.sin(angle) * reach * 0.7 - 30,
          size: 6 + ((i * 7) % 6),
          turn: ((i * 53) % 360) - 180,
          tone: i % 4,
          delay: (i % 5) * 30,
        };
      }),
    [count],
  );
  if (reducedMotion()) return null;
  return (
    <span className={styles.burst} aria-hidden="true">
      {cubes.map((c, i) => (
        <span
          key={i}
          className={[styles.cube, styles[`tone${String(c.tone)}`]].join(' ')}
          style={
            {
              '--dx': `${String(c.dx)}px`,
              '--dy': `${String(c.dy)}px`,
              '--turn': `${String(c.turn)}deg`,
              inlineSize: c.size,
              blockSize: c.size,
              animationDelay: `${String(c.delay)}ms`,
            } as unknown as CSSProperties
          }
        />
      ))}
    </span>
  );
}

interface Got {
  achievement: AchievementItem;
  item: DecorItem;
}

function RewardRow({
  got,
  label,
  worn,
  instead,
  shown,
  busy,
  canWear,
  onWear,
  onShow,
}: {
  got: Got;
  /** Under the name: the slot, and with several the achievement that gave it. */
  label: string;
  worn: boolean;
  /** Another item of its slot is on: putting this on swaps them. */
  instead: boolean;
  shown: boolean;
  busy: boolean;
  canWear: boolean;
  onWear: () => void;
  onShow: (() => void) | null;
}) {
  const src = useDecorPreview(got.item);
  return (
    <li
      className={[styles.rewardItem, shown && styles.rewardShown].filter(Boolean).join(' ')}
      onClick={onShow ?? undefined}
    >
      <span className={styles.rewardThumb}>
        {src !== null && <img src={src} alt="" width={40} height={40} />}
      </span>
      <span className={styles.rewardText}>
        <strong>{rewardName(got.item)}</strong>
        <span className={styles.rewardLabel}>{label}</span>
      </span>
      {canWear && (
        <Button
          size="small"
          variant={worn ? 'ghost' : 'secondary'}
          disabled={busy}
          onClick={(e) => {
            e.stopPropagation();
            if (!worn) onWear();
          }}
        >
          {worn ? (
            <>
              <Icon name="check" size={14} /> {r.worn}
            </>
          ) : instead ? (
            r.wearInstead
          ) : (
            r.wear
          )}
        </Button>
      )}
    </li>
  );
}

function TrophyIcon({ item, icons }: { item: string; icons: Readonly<Record<string, string>> }) {
  const picture = useTrophyPicture(item, icons);
  return picture === null ? null : (
    <img src={picture} alt="" width={24} height={24} className={styles.trophyIcon} />
  );
}

/** One row for every trophy just earned, so many never make the window grow. */
function TrophiesRow({
  earned,
  icons,
}: {
  earned: readonly AchievementItem[];
  icons: Readonly<Record<string, string>>;
}) {
  const names = earned.map((a) => words(a)?.name ?? '');
  return (
    <li className={[styles.rewardItem, styles.trophiesRow].join(' ')}>
      <span className={[styles.rewardThumb, styles.trophyThumbs].join(' ')}>
        {earned
          .slice(0, MAX_TROPHY_ICONS)
          .map((a) => a.trophy !== null && <TrophyIcon key={a.id} item={a.trophy} icons={icons} />)}
      </span>
      <span className={styles.rewardText}>
        <strong>{r.trophiesGot({ count: earned.length })}</strong>
        <span className={styles.rewardLabel}>
          {names.length > MAX_ALSO ? `${names.slice(0, MAX_ALSO).join(', ')}…` : names.join(', ')}
        </span>
      </span>
    </li>
  );
}

export function RewardMoment({
  earned,
  rewards,
  catalog,
  onClose,
  onAll,
  onCosmetics,
  onSignIn,
}: {
  /** The achievements just earned that the launcher has words for. */
  earned: readonly AchievementItem[];
  rewards: Rewards;
  catalog: DecorCatalog;
  onClose: () => void;
  /** Shows the achievements screen. */
  onAll: () => void;
  /** Shows Skins → Cosmetics with these handed over. */
  onCosmetics: () => void;
  /** Shows Accounts, where the Fenek account is signed in to. */
  onSignIn: () => void;
}) {
  const phone = onPhone();
  const sideways = useSideways();
  const box = useRef<HTMLElement>(null);
  usePhoneBack(true, onClose, 'popup');
  useEffect(() => {
    const before = document.activeElement;
    box.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);
  useEffect(() => {
    const close = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return;
      event.preventDefault();
      onClose();
    };
    window.addEventListener('keydown', close);
    return () => {
      window.removeEventListener('keydown', close);
    };
  }, [onClose]);
  const got: Got[] = earned.flatMap((a) =>
    (rewards.get(a.id) ?? []).map((item) => ({ achievement: a, item })),
  );
  const items = got.map((g) => g.item);
  // Simple achievements bring a trophy: one row for all of them, worn on the stage too.
  const trophied = earned.filter((a) => a.trophy !== null && !rewards.has(a.id));
  const without = earned.filter((a) => a.trophy === null && !rewards.has(a.id));
  const trophyView = useTrophyView(trophied.length > 0);
  const looks = trophyView?.view.collection ?? NO_LOOKS;
  const stageTrophies: Trophy[] = wearTrophies(
    trophied.map((a) => ({ of: a.id, item: a.trophy ?? '' })),
    catalog,
  );
  const many = got.length > MAX_ROWS;
  const [mine, setMine, asked] = useDecorMine();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const [open, setOpen] = useState(false);
  const [waving, setWaving] = useState(false);
  // Several for one slot: the figure wears them in turn until one is picked.
  const crowded = onePerSlot(items).length < items.length;
  const [turn, setTurn] = useState(0);
  const [pinned, setPinned] = useState<string | null>(null);
  useEffect(() => {
    if (!crowded || pinned !== null || reducedMotion()) return;
    const timer = setInterval(() => {
      setTurn((n) => n + 1);
    }, TURN_MS);
    return () => {
      clearInterval(timer);
    };
  }, [crowded, pinned]);
  const bySlot = new Map<string, DecorItem[]>();
  for (const item of items) bySlot.set(item.slot, [...(bySlot.get(item.slot) ?? []), item]);
  const onStage = [...bySlot.values()].map((list) => {
    // The row shown last comes first, then the one worn.
    const picked = list.find((i) => i.id === pinned) ?? list.find((i) => mine?.worn.includes(i.id));
    return picked ?? list[turn % list.length] ?? list[0];
  }) as DecorItem[];
  const first = earned[0];
  if (first === undefined || got.length === 0) return null;
  const single = earned.length === 1 && got.length === 1;
  const firstText = words(first);
  const title = single
    ? (firstText?.name ?? '')
    : crowded && bySlot.size === 1
      ? r.newMany({ count: got.length })
      : r.newAchievements({ count: earned.length });

  const wear = (list: readonly DecorItem[]) => {
    if (busy) return;
    setBusy(true);
    setFailed(false);
    // "Put them all on" is all the figure shows, the trophies too.
    wearRewards(
      list,
      catalog,
      list === items && stageTrophies.length > 0
        ? (worn) => withWornTrophies(stageTrophies, worn)
        : undefined,
    )
      .then((m: DecorMine) => {
        setMine(m);
        setWaving(true);
        if (list.length === 1) setPinned((list[0] as DecorItem).id);
      })
      .catch((e: unknown) => {
        saidAs(r.wearFailed, e);
        setFailed(true);
      })
      .finally(() => {
        setBusy(false);
      });
  };
  const canWear = mine !== null;
  const allWorn =
    canWear &&
    items.every((i) => mine.worn.includes(i.id)) &&
    stageTrophies.every((s) => mine.trophies.some((w) => w.of === s.of));
  const listed = many && !open ? got.slice(0, MAX_ROWS) : got;
  const badges = earned.filter((a) => rewards.has(a.id));
  const shownBadges = [...badges, ...trophied, ...without].slice(0, MAX_BADGES);
  const hiddenBadges = earned.length - shownBadges.length;
  const badgeSize = sideways ? 48 : single ? 88 : phone ? 56 : 64;
  const pick = () => {
    handOverDecor(onePerSlot(items).map((i) => i.id));
    onClose();
    onCosmetics();
  };

  return (
    <div className={styles.scrim}>
      <section
        ref={box}
        tabIndex={-1}
        className={[styles.moment, !single && styles.tallMoment].filter(Boolean).join(' ')}
        role="dialog"
        aria-modal="true"
        aria-label={title}
      >
        <button type="button" className={styles.close} aria-label={t.close} onClick={onClose}>
          <Icon name="x" size={18} />
        </button>
        <div className={[styles.stage, many && styles.manyStage].filter(Boolean).join(' ')}>
          <Burst />
          <TrophyLooksContext.Provider value={looks}>
            <RewardStage
              catalog={catalog}
              items={onStage}
              trophies={stageTrophies}
              width={sideways ? 240 : phone ? 328 : 456}
              height={
                sideways
                  ? 280
                  : many
                    ? phone
                      ? 220
                      : 240
                    : single
                      ? phone
                        ? 240
                        : 260
                      : phone
                        ? 240
                        : 280
              }
              waving={waving}
            />
          </TrophyLooksContext.Provider>
        </div>
        <div className={styles.momentHead}>
          <div className={styles.badgeRow}>
            {shownBadges.map((a, i) => (
              <span
                key={a.id}
                className={styles.badgeHolder}
                style={{ animationDelay: `${String(260 + i * 120)}ms` }}
              >
                <Badge item={{ ...a, earnedAt: a.earnedAt ?? 0 }} size={badgeSize} />
              </span>
            ))}
            {hiddenBadges > 0 && (
              <span className={styles.badgeHolder}>
                <span
                  className={styles.plus}
                  style={{ inlineSize: badgeSize, blockSize: badgeSize }}
                >
                  +{hiddenBadges}
                </span>
              </span>
            )}
          </div>
          <div className={styles.momentHeadText}>
            <h2 className={styles.momentTitle}>{title}</h2>
            {single && firstText !== null && <p className={styles.momentHow}>{firstText.how}</p>}
            {!single && (
              <p className={styles.momentHow}>
                {earned
                  .slice(0, MAX_ALSO)
                  .map((a) => words(a)?.name ?? '')
                  .join(', ')}
                {earned.length > MAX_ALSO ? '…' : ''}
              </p>
            )}
          </div>
        </div>
        <div className={styles.momentBody}>
          <ul className={styles.rewardList}>
            {listed.map((g) => {
              const sameSlot = bySlot.get(g.item.slot) ?? [];
              const worn = mine?.worn.includes(g.item.id) ?? false;
              const shown = crowded && sameSlot.length > 1 && onStage.includes(g.item);
              const label = single
                ? slotName(g.item)
                : `${words(g.achievement)?.name ?? ''} · ${slotName(g.item)}`;
              return (
                <RewardRow
                  key={`${g.achievement.id}/${g.item.id}`}
                  got={g}
                  label={label}
                  worn={worn}
                  instead={
                    sameSlot.length > 1 &&
                    sameSlot.some((i) => i.id !== g.item.id && mine?.worn.includes(i.id))
                  }
                  shown={shown}
                  busy={busy}
                  // Each row has its own button when no one button puts them all on.
                  canWear={canWear && (sameSlot.length > 1 || (crowded && !many))}
                  onWear={() => {
                    wear([g.item]);
                  }}
                  onShow={
                    sameSlot.length > 1
                      ? () => {
                          setPinned(g.item.id);
                        }
                      : null
                  }
                />
              );
            })}
            {trophied.length > 0 && <TrophiesRow earned={trophied} icons={looks.icons} />}
          </ul>
          {many && !open && (
            <button
              type="button"
              className={styles.moreRewards}
              onClick={() => {
                setOpen(true);
              }}
            >
              {r.moreRewards({ count: got.length - MAX_ROWS })}
            </button>
          )}
          {failed && <ErrorLine className={styles.note}>{r.wearFailed}</ErrorLine>}
        </div>
        <div className={styles.momentFoot}>
          {asked && !canWear && (
            <Button
              variant="primary"
              onClick={() => {
                onClose();
                onSignIn();
              }}
            >
              {r.signInWear}
            </Button>
          )}
          {canWear && many && (
            <Button variant="primary" onClick={pick}>
              {r.choose}
            </Button>
          )}
          {canWear && !many && !crowded && (
            <Button
              variant={allWorn ? 'secondary' : 'primary'}
              disabled={busy}
              onClick={() => {
                if (!allWorn) wear(items);
              }}
            >
              {allWorn ? (
                <>
                  <Icon name="check" size={16} /> {r.worn}
                </>
              ) : single ? (
                r.wear
              ) : (
                r.wearAll
              )}
            </Button>
          )}
          <Button variant="secondary" onClick={onAll}>
            {t.toastAll}
          </Button>
        </div>
      </section>
    </div>
  );
}
