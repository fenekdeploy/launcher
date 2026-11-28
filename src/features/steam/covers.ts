// The covers of a Steam tile, drawn here where the installation's picture, the
// theme's colours and the launcher's fonts are, and checked again by the core
// (src-tauri/src/steam/mod.rs `cover_png`) before Steam gets them. Flat as the
// Workbench: the rail's colour, the installation's picture on its ground, its name.
import appIcon from '../../../src-tauri/icons/icon.png';
import type { SteamCoversPayload } from '../../lib/contracts';
import { artLayers, artOf, type IconLook } from '../instances/icons/installIcon';

/** What a tile shows: the installation's picture, or the launcher's mark. */
export type CoverMark = { kind: 'look'; look: IconLook } | { kind: 'launcher' };

interface Colors {
  ground: string;
  text: string;
  muted: string;
}

function colors(): Colors {
  const style = getComputedStyle(document.documentElement);
  const token = (name: string, fallback: string) => style.getPropertyValue(name).trim() || fallback;
  return {
    ground: token('--color-rail', '#123b2a'),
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

/** Draws the mark into a square at (x, y) of side `size`. */
async function drawMark(
  ctx: CanvasRenderingContext2D,
  mark: CoverMark,
  x: number,
  y: number,
  size: number,
) {
  ctx.save();
  if (mark.kind === 'launcher') {
    // The app's icon (scripts/app-icon.mjs), 512 px for the largest tile.
    const image = await loadImage(appIcon);
    if (image !== null) ctx.drawImage(image, x, y, size, size);
    ctx.restore();
    return;
  }
  const look = mark.look;
  // The picture sits on a square card of its ground, as in the launcher's lists.
  const radius = Math.round(size * 0.12);
  ctx.beginPath();
  ctx.roundRect(x, y, size, size, radius);
  ctx.clip();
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
 * 1920 × 620, the name as a logo and a 256 icon. `label` is the line under the name
 * (the version). A picture that cannot be drawn leaves its cover out; Steam then shows
 * its own.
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
    ctx.fillStyle = c.ground;
    ctx.fillRect(0, 0, 600, 900);
    await drawMark(ctx, mark, 140, 150, 320);
    ctx.direction = dir;
    ctx.textAlign = 'center';
    ctx.fillStyle = c.text;
    ctx.font = `600 64px ${family}`;
    const shown = lines(ctx, name, 520, 3);
    shown.forEach((l, i) => {
      ctx.fillText(l, 300, 600 + i * 76);
    });
    ctx.fillStyle = c.muted;
    ctx.font = `500 30px ${family}`;
    ctx.direction = 'ltr';
    ctx.fillText(lines(ctx, label, 520, 1)[0] ?? '', 300, 600 + shown.length * 76 + 16);
    return el;
  });
  await one('wide', async () => {
    const [el, ctx] = canvas(920, 430);
    ctx.fillStyle = c.ground;
    ctx.fillRect(0, 0, 920, 430);
    await drawMark(ctx, mark, 60, 85, 260);
    ctx.direction = dir;
    ctx.textAlign = dir === 'rtl' ? 'right' : 'left';
    const x = dir === 'rtl' ? 860 : 370;
    ctx.fillStyle = c.text;
    ctx.font = `600 56px ${family}`;
    const shown = lines(ctx, name, 490, 2);
    shown.forEach((l, i) => {
      ctx.fillText(l, x, 200 + i * 66);
    });
    ctx.fillStyle = c.muted;
    ctx.font = `500 28px ${family}`;
    ctx.direction = 'ltr';
    ctx.fillText(lines(ctx, label, 490, 1)[0] ?? '', x, 200 + shown.length * 66 + 6);
    return el;
  });
  await one('hero', async () => {
    const [el, ctx] = canvas(1920, 620);
    ctx.fillStyle = c.ground;
    ctx.fillRect(0, 0, 1920, 620);
    await drawMark(ctx, mark, 1340, 110, 400);
    return el;
  });
  await one('logo', () => {
    const [el, ctx] = canvas(1200, 300);
    ctx.direction = dir;
    ctx.textAlign = 'center';
    ctx.fillStyle = c.text;
    ctx.font = `700 96px ${family}`;
    const shown = lines(ctx, name, 1160, 2);
    const top = shown.length === 1 ? 190 : 130;
    shown.forEach((l, i) => {
      ctx.fillText(l, 600, top + i * 110);
    });
    return el;
  });
  await one('icon', async () => {
    const [el, ctx] = canvas(256, 256);
    await drawMark(ctx, mark, 0, 0, 256);
    return el;
  });
  return out;
}
