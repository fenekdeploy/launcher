// The covers of a Steam tile, drawn here where the installation's picture, the
// theme's colours and the launcher's fonts are, and checked again by the core
// (src-tauri/src/steam/mod.rs `cover_png`) before Steam gets them. Flat as the
// Workbench: a calm modular block grid in rail tones, a mint edge mark, a left-aligned
// logo with the brand mark, and a solid mint tile for the 18 px sidebar icon.
import markSvg from '../../../shared/brand/mark.svg?raw';
import appIcon from '../../../src-tauri/icons/icon.png';
import type { SteamCoversPayload } from '../../lib/contracts';
import { artLayers, artOf, type IconLook } from '../instances/icons/installIcon';

/** What a tile shows: the installation's picture, or the launcher's mark. */
export type CoverMark = { kind: 'look'; look: IconLook } | { kind: 'launcher' };

/** Solid tile behind the launcher mark where a platform needs one (matches app-icon.mjs). */
const TILE_MINT = '#e4f1d6';

/** Calm tonal steps of the rail green for the flat Workbench block grid on Steam's dark UI. */
const GRID_SHADES = ['#0e2d20', '#103425', '#123b2a', '#154230'] as const;

interface Colors {
  railActive: string;
  mint: string;
  text: string;
  muted: string;
}

function colors(): Colors {
  const style = getComputedStyle(document.documentElement);
  const token = (name: string, fallback: string) => style.getPropertyValue(name).trim() || fallback;
  return {
    railActive: token('--color-rail-active', '#1e5a40'),
    mint: token('--color-mint', '#3dd68c'),
    text: token('--color-rail-text', '#e3eee7'),
    muted: token('--color-rail-muted', '#9fbbaa'),
  };
}

function fontFamily(): string {
  return (
    getComputedStyle(document.documentElement).getPropertyValue('--font-sans').trim() ||
    'sans-serif'
  );
}

/** Removes the outer cream sticker stroke from mark.svg so the mark fills a solid tile cleanly. */
export function stripStickerHalo(svg: string): string {
  return svg.replace(/<path\s+fill="#faf4e4"\s+stroke="#faf4e4"[^/]*\/>/, '');
}

function svgDataUrl(svg: string): string {
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

/** An image ready to draw, or null when it cannot be (another site's picture). */
function loadImage(src: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const image = new Image();
    image.onload = () => {
      resolve(image);
    };
    image.onerror = () => {
      resolve(null);
    };
    image.src = src;
  });
}

/** Loads the launcher's vector mark (with or without its sticker outline), falling back to icon.png. */
async function loadLauncherMark(withoutHalo: boolean): Promise<HTMLImageElement | null> {
  const svg = withoutHalo ? stripStickerHalo(markSvg) : markSvg;
  return (await loadImage(svgDataUrl(svg))) ?? (await loadImage(appIcon));
}

/** Deterministic calm Workbench block grid in rail greens; flat rectangles, no gradients or blur. */
function drawGridBackground(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  cell: number,
) {
  ctx.fillStyle = GRID_SHADES[0];
  ctx.fillRect(0, 0, width, height);
  for (let row = 0; row * cell < height; row += 1) {
    for (let col = 0; col * cell < width; col += 1) {
      const h = Math.abs(Math.sin(col * 12.9898 + row * 78.233) * 43758.5453) % 1;
      const shade =
        h > 0.78
          ? GRID_SHADES[3]
          : h > 0.48
            ? GRID_SHADES[2]
            : h > 0.22
              ? GRID_SHADES[1]
              : GRID_SHADES[0];
      ctx.fillStyle = shade;
      ctx.fillRect(col * cell + 2, row * cell + 2, cell - 4, cell - 4);
    }
  }
}

/** Draws the mark into a square at (x, y) of side `size`. */
async function drawMark(
  ctx: CanvasRenderingContext2D,
  mark: CoverMark,
  x: number,
  y: number,
  size: number,
  options: { rounded?: boolean; solidLauncherTile?: boolean } = {},
) {
  const rounded = options.rounded ?? true;
  const solidLauncherTile = options.solidLauncherTile ?? false;
  ctx.save();
  if (mark.kind === 'launcher') {
    if (solidLauncherTile) {
      ctx.fillStyle = TILE_MINT;
      ctx.fillRect(x, y, size, size);
      const image = await loadLauncherMark(true);
      const pad = Math.round(size * 0.04);
      if (image !== null) ctx.drawImage(image, x + pad, y + pad, size - pad * 2, size - pad * 2);
    } else {
      const image = await loadLauncherMark(false);
      if (image !== null) ctx.drawImage(image, x, y, size, size);
    }
    ctx.restore();
    return;
  }
  const look = mark.look;
  if (rounded) {
    // The picture sits on a square card of its ground, as in the launcher's lists.
    const radius = Math.round(size * 0.12);
    ctx.beginPath();
    ctx.roundRect(x, y, size, size, radius);
    ctx.clip();
  }
  if (look.kind === 'image') {
    const image = await loadImage(look.src);
    ctx.fillStyle = '#ffffff';
    ctx.fillRect(x, y, size, size);
    if (image !== null) {
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(image, x, y, size, size);
    }
  } else {
    ctx.fillStyle = look.ground ?? '#eef2ec';
    ctx.fillRect(x, y, size, size);
    const art = artOf(look.key);
    const width = art.rows[0]?.length ?? 32;
    const pad = size * 0.1;
    ctx.translate(x + pad, y + pad);
    ctx.scale((size - pad * 2) / width, (size - pad * 2) / art.rows.length);
    for (const layer of artLayers(art)) {
      ctx.fillStyle = layer.fill;
      ctx.fill(new Path2D(layer.d));
    }
  }
  ctx.restore();
}

/** Lines of `text` that fit `width`, at most `max`; the last one cut with "…". */
function lines(ctx: CanvasRenderingContext2D, text: string, width: number, max: number): string[] {
  const words = text.split(/\s+/).filter(Boolean);
  const out: string[] = [];
  let line = '';
  for (const word of words) {
    const next = line === '' ? word : `${line} ${word}`;
    if (ctx.measureText(next).width <= width || line === '') line = next;
    else {
      out.push(line);
      line = word;
    }
  }
  if (line !== '') out.push(line);
  if (out.length > max) {
    out.length = max;
    let last = out[max - 1] ?? '';
    while (last.length > 1 && ctx.measureText(`${last}…`).width > width) last = last.slice(0, -1);
    out[max - 1] = `${last}…`;
  }
  return out.map((l) => {
    let cut = l;
    while (cut.length > 1 && ctx.measureText(cut).width > width) cut = cut.slice(0, -1);
    return cut === l ? l : `${cut}…`;
  });
}

function canvas(width: number, height: number): [HTMLCanvasElement, CanvasRenderingContext2D] {
  const element = document.createElement('canvas');
  element.width = width;
  element.height = height;
  const ctx = element.getContext('2d');
  if (ctx === null) throw new Error('no canvas');
  return [element, ctx];
}

function png(element: HTMLCanvasElement): string {
  const url = element.toDataURL('image/png');
  return url.slice(url.indexOf(',') + 1);
}

/** The text's direction, so a right-to-left name reads from the right. */
function direction(text: string): CanvasDirection {
  return /[֐-ࣿ]/.test(text) ? 'rtl' : 'ltr';
}

/**
 * Draws a tile's five covers: the library's 600 × 900, the wide 920 × 430, the banner
 * 1920 × 620, the tightly trimmed mark + name logo (at most 1280 × 720) and a 256 × 256
 * sidebar icon. `label` is the line under the name (the version). A picture that cannot
 * be drawn leaves its cover out; Steam then shows its own.
 */
export async function drawCovers(
  name: string,
  label: string,
  mark: CoverMark,
): Promise<SteamCoversPayload> {
  await document.fonts.ready.catch(() => undefined);
  const c = colors();
  const family = fontFamily();
  const dir = direction(name);
  const rtl = dir === 'rtl';
  const out: SteamCoversPayload = {};
  const one = async (
    key: keyof SteamCoversPayload,
    draw: () => HTMLCanvasElement | Promise<HTMLCanvasElement>,
  ) => {
    try {
      out[key] = png(await draw());
    } catch {
      // Another site's picture taints the canvas: Steam's own cover then.
    }
  };

  await one('portrait', async () => {
    const [el, ctx] = canvas(600, 900);
    drawGridBackground(ctx, 600, 900, 60);
    ctx.fillStyle = c.mint;
    ctx.fillRect(0, 0, 600, 10);
    await drawMark(ctx, mark, 140, 150, 320);
    ctx.direction = dir;
    ctx.textAlign = 'center';
    ctx.fillStyle = c.text;
    ctx.font = `700 56px ${family}`;
    const shown = lines(ctx, name, 520, 3);
    shown.forEach((l, i) => {
      ctx.fillText(l, 300, 615 + i * 68);
    });
    if (label.trim() !== '') {
      ctx.fillStyle = c.muted;
      ctx.font = `500 28px ${family}`;
      ctx.direction = 'ltr';
      ctx.fillText(lines(ctx, label, 520, 1)[0] ?? '', 300, 615 + shown.length * 68 + 8);
    }
    return el;
  });

  await one('wide', async () => {
    const [el, ctx] = canvas(920, 430);
    drawGridBackground(ctx, 920, 430, 54);
    ctx.fillStyle = c.mint;
    ctx.fillRect(rtl ? 910 : 0, 0, 10, 430);
    await drawMark(ctx, mark, rtl ? 920 - 54 - 240 : 54, 95, 240);
    ctx.direction = dir;
    ctx.textAlign = rtl ? 'right' : 'left';
    const x = rtl ? 920 - 356 : 356;
    ctx.fillStyle = c.text;
    ctx.font = `700 54px ${family}`;
    const shown = lines(ctx, name, 510, 2);
    const hasLabel = label.trim() !== '';
    const startY = shown.length > 1 ? 180 : hasLabel ? 210 : 232;
    shown.forEach((l, i) => {
      ctx.fillText(l, x, startY + i * 64);
    });
    if (hasLabel) {
      ctx.fillStyle = c.muted;
      ctx.font = `500 28px ${family}`;
      ctx.direction = 'ltr';
      ctx.fillText(lines(ctx, label, 510, 1)[0] ?? '', x, startY + shown.length * 64 + 6);
    }
    return el;
  });

  await one('hero', () => {
    const [el, ctx] = canvas(1920, 620);
    drawGridBackground(ctx, 1920, 620, 64);
    ctx.fillStyle = c.railActive;
    ctx.fillRect(0, 0, 1920, 8);
    ctx.fillStyle = c.mint;
    ctx.fillRect(rtl ? 1920 - 360 : 0, 0, 360, 8);
    return el;
  });

  await one('logo', async () => {
    // Tightly trimmed [mark + title + optional subtitle] aligned to the inline start so
    // Steam's bottom-left logo slot sits flush above the Play button.
    const markSize = 124;
    const gap = 26;
    const padEnd = 12;
    const maxTextWidth = 1280 - markSize - gap - padEnd;
    const [, measure] = canvas(1, 1);
    measure.font = `700 84px ${family}`;
    const shown = lines(measure, name, maxTextWidth, 2);
    let textWidth = 0;
    for (const l of shown) {
      textWidth = Math.max(textWidth, Math.ceil(measure.measureText(l).width));
    }
    measure.font = `500 32px ${family}`;
    const sub = label.trim() !== '' ? (lines(measure, label, maxTextWidth, 1)[0] ?? '') : '';
    if (sub !== '') {
      textWidth = Math.max(textWidth, Math.ceil(measure.measureText(sub).width));
    }
    const totalW = Math.min(
      1280,
      Math.max(markSize + gap + 1, markSize + gap + textWidth + padEnd),
    );
    const twoLines = shown.length > 1;
    const totalH = twoLines ? (sub !== '' ? 236 : 196) : 144;

    const [el, ctx] = canvas(totalW, totalH);
    const markX = rtl ? totalW - markSize : 0;
    const markY = Math.round((totalH - markSize) / 2);
    await drawMark(ctx, mark, markX, markY, markSize);

    const textX = rtl ? totalW - markSize - gap : markSize + gap;
    ctx.direction = dir;
    ctx.textAlign = rtl ? 'right' : 'left';
    ctx.fillStyle = '#ffffff';
    ctx.font = `700 84px ${family}`;
    const firstY = twoLines ? 82 : sub !== '' ? 82 : 98;
    shown.forEach((l, i) => {
      ctx.fillText(l, textX, firstY + i * 94);
    });
    if (sub !== '') {
      ctx.fillStyle = c.muted;
      ctx.font = `500 32px ${family}`;
      ctx.direction = 'ltr';
      const subOffset = rtl ? -2 : 2;
      ctx.fillText(sub, textX + subOffset, firstY + (shown.length - 1) * 94 + 46);
    }
    return el;
  });

  await one('icon', async () => {
    const [el, ctx] = canvas(256, 256);
    await drawMark(ctx, mark, 0, 0, 256, { rounded: false, solidLauncherTile: true });
    return el;
  });

  return out;
}
