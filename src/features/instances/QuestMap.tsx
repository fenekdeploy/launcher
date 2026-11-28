import { type CSSProperties, useLayoutEffect, useRef } from 'react';
import { Icon } from '../../components/Icon';
import type {
  QuestChapter,
  QuestItem,
  QuestMapLook,
  QuestShape,
  WorldQuests,
} from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { PlayerHead } from '../friends/People';
import styles from './QuestMap.module.css';
import type { Who } from './WorldQuests';

const t = strings.quests;

/**
 * Sizes as FTB Quests draws a chapter: a quest of size 1 is `ZOOM * 3/2`
 * pixels with `ZOOM / 4` between quests; its icon is two thirds of it and lines
 * are `ZOOM * thickness * 3/4` wide. The game's zoom goes 4–28; 24 keeps item
 * icons sharp at 24 pixels.
 */
const ZOOM = 24;
const SIDE = (ZOOM * 3) / 2;
const PITCH = SIDE + ZOOM / 4;
const LINE = Math.max(1, (ZOOM * 0.17 * 3) / 4);
/** Space around the quests, in quest units. */
const MARGIN = 0.75;

/** FTB Quests' own tints of a shape's three textures. */
const SHAPE_FILL = 'rgb(64, 64, 64)';
const BACKGROUND_ALPHA = 150 / 255;
const LOCKED_SHADE = 'rgba(0, 0, 0, 0.392)';

/**
 * A chapter as a map, drawn the way FTB Quests draws it in the game: the
 * theme's background tiled under the chapter's pictures, lines between quests
 * coloured by the quest that waits, and each quest in its shape, outlined in
 * the colour of its state. The pictures and colours come from the
 * installation's own FTB Quests files (and a pack's theme), so a pack that
 * changed them looks the same here. Each quest is a button: choosing it shows
 * its card under the map.
 */
export function QuestMap({
  chapter,
  data,
  selected,
  onSelect,
  who,
}: {
  chapter: QuestChapter;
  data: Pick<WorldQuests, 'icons' | 'pictures' | 'look'>;
  selected: string | null;
  onSelect: (id: string) => void;
  /** Who else did a quest, by its ID: their heads on it (a room's team view). */
  who?: ((quest: string) => Who) | undefined;
}) {
  const frame = useRef<HTMLDivElement>(null);
  // The game opens a chapter at its middle.
  useLayoutEffect(() => {
    const el = frame.current;
    if (el === null) return;
    el.scrollLeft = (el.scrollWidth - el.clientWidth) / 2;
    el.scrollTop = (el.scrollHeight - el.clientHeight) / 2;
  }, [chapter.id]);
  const look = data.look;
  const quests = chapter.quests;
  const images = chapter.images.filter((image) => data.pictures[image.picture] !== undefined);

  // The box around every quest and picture, in quest units.
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  const grow = (x: number, y: number, w: number, h: number) => {
    minX = Math.min(minX, x - w / 2);
    maxX = Math.max(maxX, x + w / 2);
    minY = Math.min(minY, y - h / 2);
    maxY = Math.max(maxY, y + h / 2);
  };
  for (const quest of quests) grow(quest.x, quest.y, quest.size, quest.size);
  for (const image of images) grow(image.x, image.y, image.width, image.height);
  if (!Number.isFinite(minX)) return null;
  minX -= MARGIN;
  minY -= MARGIN;
  const width = Math.ceil((maxX + MARGIN - minX) * PITCH);
  const height = Math.ceil((maxY + MARGIN - minY) * PITCH);
  const left = (x: number) => (x - minX) * PITCH;
  const top = (y: number) => (y - minY) * PITCH;

  const byId = new Map(quests.map((quest) => [quest.id, quest]));
  const lines = quests.flatMap((quest) =>
    quest.dependencies.flatMap((id) => {
      const from = byId.get(id);
      return from === undefined || from.id === quest.id ? [] : [{ from, to: quest }];
    }),
  );

  const canvasStyle: CSSProperties = { inlineSize: width, blockSize: height };
  const backgroundStyle: CSSProperties | undefined =
    look?.background != null
      ? {
          backgroundImage: `url("${look.background}")`,
          backgroundSize: `${String(look.tile)}px ${String(look.tile)}px`,
          backgroundColor: opaque(look.tint),
          opacity: alphaOf(look.tint),
        }
      : undefined;

  return (
    <div
      ref={frame}
      className={[styles.frame, look === null && styles.plain].filter(Boolean).join(' ')}
      // The book's places are left to right in every language.
      dir="ltr"
    >
      <div className={styles.stage}>
        {backgroundStyle !== undefined && (
          <div className={styles.background} style={backgroundStyle} aria-hidden="true" />
        )}
        <div
          className={styles.canvas}
          style={canvasStyle}
          role="group"
          aria-label={t.map({ chapter: chapter.title })}
        >
          {images.map((image, index) => (
            <img
              key={index}
              className={styles.image}
              src={data.pictures[image.picture]}
              alt=""
              style={{
                left: left(image.x) - (image.width * SIDE) / 2,
                top: top(image.y) - (image.height * SIDE) / 2,
                inlineSize: image.width * SIDE,
                blockSize: image.height * SIDE,
                transform:
                  image.rotation === 0 ? undefined : `rotate(${String(image.rotation)}deg)`,
              }}
            />
          ))}
          <svg className={styles.lines} width={width} height={height} aria-hidden="true">
            {lines.map(({ from, to }) => (
              <line
                key={`${from.id}-${to.id}`}
                x1={left(from.x)}
                y1={top(from.y)}
                x2={left(to.x)}
                y2={top(to.y)}
                strokeWidth={LINE}
                strokeLinecap="round"
                className={look === null ? styles[`line_${to.state}`] : undefined}
                stroke={look === null ? undefined : lineColour(look, to)}
              />
            ))}
          </svg>
          {quests.map((quest) => (
            <Node
              key={quest.id}
              quest={quest}
              look={look}
              icon={quest.icon === null ? undefined : data.icons[quest.icon]}
              chosen={quest.id === selected}
              onSelect={onSelect}
              who={who?.(quest.id)}
              style={{
                left: left(quest.x) - (quest.size * SIDE) / 2,
                top: top(quest.y) - (quest.size * SIDE) / 2,
                inlineSize: quest.size * SIDE,
                blockSize: quest.size * SIDE,
              }}
            />
          ))}
        </div>
      </div>
    </div>
  );
}

/** One quest on the map, in the layers FTB Quests draws it in. */
function Node({
  quest,
  look,
  icon,
  chosen,
  onSelect,
  style,
  who,
}: {
  quest: QuestItem;
  look: QuestMapLook | null;
  icon: string | undefined;
  chosen: boolean;
  onSelect: (id: string) => void;
  style: CSSProperties;
  who?: Who | undefined;
}) {
  const shape = look === null ? undefined : shapeOf(look, quest.shape);
  const state =
    quest.state === 'done' ? t.stateDone : quest.state === 'locked' ? t.stateLocked : t.stateOpen;
  const others = who?.nicks ?? [];
  const label = [
    quest.title ?? t.untitled,
    state,
    ...(others.length > 0 ? [t.doneBy({ names: others.join(', ') })] : []),
  ].join(', ');
  return (
    <button
      type="button"
      className={[styles.node, look === null && styles[`plain_${quest.state}`]]
        .filter(Boolean)
        .join(' ')}
      style={style}
      aria-pressed={chosen}
      aria-label={label}
      title={quest.title ?? undefined}
      onClick={() => {
        onSelect(quest.id);
      }}
    >
      {shape !== undefined && look !== null && (
        <>
          <span className={styles.layer} style={masked(shape.shape, SHAPE_FILL)} />
          <img
            className={styles.layer}
            src={shape.background}
            alt=""
            style={{ opacity: BACKGROUND_ALPHA }}
          />
          <span
            className={styles.layer}
            style={masked(shape.outline, outlineColour(look, quest))}
          />
        </>
      )}
      <span className={styles.icon}>
        {icon === undefined ? <Icon name="star" /> : <img src={icon} alt="" />}
      </span>
      {chosen && shape !== undefined && (
        <span className={styles.layer} style={masked(shape.outline, 'rgba(255, 255, 255, 0.9)')} />
      )}
      {quest.state === 'locked' && shape !== undefined && (
        <span className={styles.layer} style={masked(shape.shape, LOCKED_SHADE)} />
      )}
      {who !== undefined && others.length > 0 && (
        // Who else did it, as the room's members list shows them: up to three heads.
        <span className={styles.who} aria-hidden="true">
          {others.slice(0, 3).map((nick) => (
            <PlayerHead key={nick} nick={nick} heads={who.heads} size={12} />
          ))}
        </span>
      )}
      {quest.state === 'done' && (
        <span
          className={styles.check}
          style={look === null ? undefined : { color: look.colours.done }}
          aria-hidden="true"
        >
          <Icon name="check" />
        </span>
      )}
    </button>
  );
}

/** A quest's shape: none for `none`, FTB Quests' circle for one it has no textures of. */
function shapeOf(look: QuestMapLook, name: string): QuestShape | undefined {
  if (name === 'none') return undefined;
  return look.shapes[name] ?? look.shapes.circle;
}

/** The outline as FTB Quests colours it: done, begun with what it follows done, locked, or not begun. */
function outlineColour(look: QuestMapLook, quest: QuestItem): string {
  if (quest.state === 'done') return look.colours.done;
  if (quest.state === 'locked') return look.colours.locked;
  return quest.started ? look.colours.started : look.colours.notStarted;
}

/** A line takes the colour of the quest that waits on it. */
function lineColour(look: QuestMapLook, to: QuestItem): string {
  if (to.state === 'done') return look.colours.lineDone;
  if (to.state === 'locked') return look.colours.lineLocked;
  return look.colours.lineOpen;
}

/** A texture as a mask filled with one colour: FTB Quests tints white textures this way. */
function masked(texture: string, colour: string): CSSProperties {
  const url = `url("${texture}")`;
  return { backgroundColor: colour, maskImage: url, WebkitMaskImage: url };
}

/** The alpha of an `rgba(r, g, b, a)` colour from the core. */
function alphaOf(colour: string): number {
  const match = /,\s*([\d.]+)\)$/.exec(colour);
  const alpha = match === null ? 1 : Number(match[1]);
  return Number.isFinite(alpha) ? Math.min(1, Math.max(0, alpha)) : 1;
}

/** The same colour without its alpha. */
function opaque(colour: string): string {
  const match = /^rgba\((\d+, \d+, \d+), [\d.]+\)$/.exec(colour);
  return match?.[1] === undefined ? 'rgb(255, 255, 255)' : `rgb(${match[1]})`;
}
