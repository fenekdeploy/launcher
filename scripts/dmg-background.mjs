#!/usr/bin/env node
// The DMG window's background (stage 5): src-tauri/macos/dmg-background.png.
//
// Made from the design tokens and the DMG layout in tauri.conf.json, never drawn by
// hand: run `node scripts/dmg-background.mjs` again after either changes, and commit
// the picture. It uses the Playwright and Chromium already on the machine (not a
// dependency of the project) and the launcher's own Public Sans.
//
// One picture for both macOS themes, with no words to translate: the app's mark
// and name, an arrow from the app to "Applications", and a pale mint band under both
// icons for Finder's labels. Over a background picture Finder writes them black in
// both themes (checked on macOS in light and dark, 2026-11-02), so the band is light.
// Twice the window's size, marked 144 DPI, so Finder shows it sharp on Retina.
import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deflateSync, inflateSync } from 'node:zlib';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(root, 'src-tauri/macos/dmg-background.png');
const SCALE = 2;
/** Finder's icon size and label size: tauri's bundle_dmg.sh defaults. */
const ICON = 128;
const TEXT = 16;

/** The light theme's values from tokens.css (the first `:root` block). */
export function tokens(css) {
  const block = css.slice(css.indexOf(':root {'), css.indexOf('\n}', css.indexOf(':root {')));
  const read = (name) => {
    const m = block.match(new RegExp(`--${name}:\\s*(#[0-9a-fA-F]{6})\\s*;`));
    if (!m) throw new Error(`tokens.css has no --${name}`);
    return m[1].toLowerCase();
  };
  return {
    bg: read('color-bg'),
    accent: read('color-accent'),
    text: read('color-text'),
    muted: read('color-text-muted'),
  };
}

const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const hex = (c) => `#${c.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('')}`;
const lin = (v) => {
  const s = v / 255;
  return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
};
export const luminance = (h) => {
  const [r, g, b] = rgb(h).map(lin);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
export const contrast = (a, b) => {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};

/** HSL (degrees, 0–1, 0–1) to a hex color. */
function fromHsl(h, sat, l) {
  const c = (1 - Math.abs(2 * l - 1)) * sat;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = l - c / 2;
  const [r, g, b] =
    h < 60
      ? [c, x, 0]
      : h < 120
        ? [x, c, 0]
        : h < 180
          ? [0, c, x]
          : h < 240
            ? [0, x, c]
            : h < 300
              ? [x, 0, c]
              : [c, 0, x];
  return hex([r, g, b].map((v) => (v + m) * 255));
}

/** A hex color as HSL (degrees, 0–1, 0–1). */
function toHsl(color) {
  const [r, g, b] = rgb(color).map((v) => v / 255);
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  const d = max - min;
  if (d === 0) return [0, 0, l];
  const sat = d / (1 - Math.abs(2 * l - 1));
  const h =
    max === r
      ? 60 * (((g - b) / d) % 6)
      : max === g
        ? 60 * ((b - r) / d + 2)
        : 60 * ((r - g) / d + 4);
  return [(h + 360) % 360, sat, l];
}

/** How well Finder's black labels read on the band: well past AAA, and still mint. */
export const LABEL_CONTRAST = 15;

/**
 * The band's color: the accent's hue at half its saturation, at the darkest lightness
 * where Finder's labels (black in both macOS themes over a background picture) read
 * at [`LABEL_CONTRAST`] or better, so it stays a pale mint under them.
 */
export function shelf(accent, target = LABEL_CONTRAST) {
  const [h, sat] = toHsl(accent);
  for (let i = 0; i <= 1000; i += 1) {
    const color = fromHsl(h, sat / 2, i / 1000);
    const black = contrast(color, '#000000');
    if (black >= target) return { color, black };
  }
  return { color: '#ffffff', black: 21 };
}

function page({ width, height, app, folder }, colors, band) {
  // Inline: a page set from a string may not load files.
  // The app's mark (scripts/app-icon.mjs).
  const mark = `data:image/png;base64,${readFileSync(join(root, 'shared/brand/mark.png')).toString('base64')}`;
  const font = `data:font/woff2;base64,${readFileSync(
    join(
      root,
      'node_modules/@fontsource-variable/public-sans/files/public-sans-latin-wght-normal.woff2',
    ),
  ).toString('base64')}`;
  const { name, suffix } =
    JSON.parse(readFileSync(join(root, 'src/locales/messages/en.json'), 'utf8')).ui?.brand ?? {};
  // Only the brand's own letters reach the page.
  const plain = /^[A-Za-z][A-Za-z ]{0,23}$/;
  if (!plain.test(name ?? '') || !plain.test(suffix ?? ''))
    throw new Error('en.json has no plain brand name');
  // Finder's label sits just under the icon: the band holds it with room either side.
  const bandTop = app.y + ICON / 2 + 2;
  const bandHeight = TEXT + 18;
  // The arrow between the two icons, clear of both.
  const from = app.x + ICON / 2 + 40;
  const to = folder.x - ICON / 2 - 36;
  const y = app.y;
  return `<!doctype html><meta charset="utf-8"><style>
@font-face { font-family: Brand; src: url(${font}) format('woff2'); font-weight: 100 900; }
* { margin: 0; box-sizing: border-box; }
html, body { width: ${width}px; height: ${height}px; background: ${colors.bg}; overflow: hidden; }
.brand { position: absolute; top: 28px; left: 0; right: 0; display: flex; justify-content: center;
  align-items: center; gap: 8px; font-family: Brand; line-height: 1.15; }
.brand img { width: 32px; height: 32px; }
.text { display: grid; }
.name { color: ${colors.text}; font-size: 15px; font-weight: 700; }
.suffix { color: ${colors.muted}; font-size: 12px; font-weight: 500; }
.band { position: absolute; left: 0; right: 0; top: ${bandTop}px; height: ${bandHeight}px; background: ${band}; }
.arrow { position: absolute; left: 0; top: 0; }
</style>
<div class="brand">
  <img src="${mark}" alt="">
  <span class="text"><span class="name">${name}</span><span class="suffix">${suffix}</span></span>
</div>
<div class="band"></div>
<svg class="arrow" width="${width}" height="${height}" aria-hidden="true">
  <g fill="none" stroke="${colors.accent}" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">
    <path d="M${from} ${y}H${to}"/>
    <path d="M${to - 16} ${y - 15}L${to} ${y}L${to - 16} ${y + 15}"/>
  </g>
</svg>`;
}

const CRC = new Int32Array(256).map((_, n) => {
  let c = n;
  for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c;
});
function crc32(buf) {
  let c = -1;
  for (const b of buf) c = CRC[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ -1) >>> 0;
}
function chunk(type, data) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, 'latin1');
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, crc]);
}

/** The PNG's chunks as [type, data]. */
export function chunks(png) {
  const list = [];
  for (let at = 8; at < png.length;) {
    const len = png.readUInt32BE(at);
    list.push([png.toString('latin1', at + 4, at + 8), png.subarray(at + 8, at + 8 + len)]);
    at += 12 + len;
  }
  return list;
}

/**
 * The same picture as an 8-bit RGB PNG without any alpha, marked
 * 144 DPI, with nothing else in it (no time or text chunks), so a run gives the same
 * bytes for the same pixels.
 */
function finish(png) {
  const list = chunks(png);
  const ihdr = list.find(([t]) => t === 'IHDR')[1];
  const width = ihdr.readUInt32BE(0);
  const height = ihdr.readUInt32BE(4);
  if (ihdr[8] !== 8 || (ihdr[9] !== 2 && ihdr[9] !== 6) || ihdr[12] !== 0) {
    throw new Error('not an 8-bit RGB or RGBA picture');
  }
  const bpp = ihdr[9] === 6 ? 4 : 3;
  const raw = inflateSync(Buffer.concat(list.filter(([t]) => t === 'IDAT').map(([, d]) => d)));
  const stride = width * bpp;
  const rows = [];
  let prev = Buffer.alloc(stride);
  for (let y = 0; y < height; y += 1) {
    const at = y * (stride + 1);
    const filter = raw[at];
    const line = Buffer.from(raw.subarray(at + 1, at + 1 + stride));
    for (let x = 0; x < stride; x += 1) {
      const a = x >= bpp ? line[x - bpp] : 0;
      const b = prev[x];
      const c = x >= bpp ? prev[x - bpp] : 0;
      let add = 0;
      if (filter === 1) add = a;
      else if (filter === 2) add = b;
      else if (filter === 3) add = (a + b) >> 1;
      else if (filter === 4) {
        const p = a + b - c;
        const [pa, pb, pc] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)];
        add = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      }
      line[x] = (line[x] + add) & 0xff;
    }
    prev = line;
    const rgbLine = Buffer.alloc(width * 3 + 1);
    for (let x = 0; x < width; x += 1) line.copy(rgbLine, 1 + x * 3, x * bpp, x * bpp + 3);
    rows.push(rgbLine);
  }
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(height, 4);
  head[8] = 8;
  head[9] = 2;
  const phys = Buffer.alloc(9);
  const perMeter = Math.round((72 * SCALE) / 0.0254);
  phys.writeUInt32BE(perMeter, 0);
  phys.writeUInt32BE(perMeter, 4);
  phys[8] = 1;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', head),
    chunk('pHYs', phys),
    chunk('IDAT', deflateSync(Buffer.concat(rows), { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

async function main() {
  const conf = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'));
  const dmg = conf.bundle.macOS.dmg;
  const layout = {
    width: dmg.windowSize.width,
    height: dmg.windowSize.height,
    app: dmg.appPosition,
    folder: dmg.applicationFolderPosition,
  };
  const colors = tokens(readFileSync(join(root, 'src/styles/tokens.css'), 'utf8'));
  const band = shelf(colors.accent);
  if (band.black < LABEL_CONTRAST) {
    throw new Error(`the band reads at ${band.black.toFixed(2)} : 1 only`);
  }
  // Playwright from the machine (pre-installed with its Chromium), not from the project.
  const require = createRequire(join(process.cwd(), 'noop.js'));
  const { chromium } = require('playwright');
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({
      viewport: { width: layout.width, height: layout.height },
      deviceScaleFactor: SCALE,
    });
    const tab = await context.newPage();
    await tab.setContent(page(layout, colors, band.color));
    await tab.evaluate(() => document.fonts.ready);
    const loaded = await tab.evaluate(() => document.fonts.check('700 15px Brand'));
    if (!loaded) throw new Error('Public Sans did not load');
    const shot = await tab.screenshot({ type: 'png', omitBackground: false });
    writeFileSync(out, finish(shot));
  } finally {
    await browser.close();
  }
  console.log(
    `${out}: ${layout.width * SCALE}×${layout.height * SCALE} at 144 DPI; band ${band.color}, ` +
      `black labels at ${band.black.toFixed(2)} : 1`,
  );
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  await main();
}
