#!/usr/bin/env node
// The app's icon and mark, everywhere, from one picture.
//
// Every icon the owner chose is kept as a version, a folder of `assets/app-icon/`
// (`04`, `43`, …); `assets/app-icon/current` names the one in use. Each folder holds
// `picture.png` (a square PNG with a transparent background, 1024 px or more),
// `monochrome.svg` (the same drawing in one color, for Android's themed icons) and,
// when the picture comes with them, `picture.svg` (its vector, for the logos at any
// size), `windows.ico` (a hand-made ICO for every taskbar scale) and `menu-bar.svg` (a
// filled one-color silhouette for macOS's menu bar, which colors it to suit the bar).
//
// A new icon: a new folder, then `node scripts/app-icon.mjs <folder>`. Back to an older
// one: `node scripts/app-icon.mjs 04`. With no folder it writes `current` again. Commit
// what it wrote. BACKGROUND below is the tile color.
// Nothing else is drawn by hand; everything that shows the mark reads these files:
//
// - src-tauri/icons: Windows (icon.ico, also the installer's own icon and logo),
//   macOS (icon.icns, on Apple's grid; menu-bar.png, the tray icon there) and Linux (the
//   PNGs tauri.conf.json lists);
// - src-tauri/gen/android/.../res: the adaptive icon (picture on the tile color, the
//   one-color drawing for themed icons) and the icon for older launchers;
// - shared/brand/mark.svg: the logo of the launcher, the site and the panel, sharp at
//   any size (the vector, or the picture inside an SVG when there is none);
// - shared/brand/mark.png: the small mark of the account pages and letters, the
//   launcher's live screens on the site and the DMG window;
// - site/static: the home screen icons of the site;
// - src-tauri/macos/dmg-background.png, through scripts/dmg-background.mjs.
//
// The project's own `tauri icon` (resvg) cuts every size: no other tool is needed.
// Each layout is an SVG that places the picture on its canvas, so a new picture keeps
// the same margins.
import { execFileSync } from 'node:child_process';
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const versions = join(root, 'assets/app-icon');
const icons = join(root, 'src-tauri/icons');
const res = join(root, 'src-tauri/gen/android/app/src/main/res');
const site = join(root, 'site/static');
const brand = join(root, 'shared/brand');

/** The tile behind the picture where a platform needs a solid one (Android, home screens). */
const BACKGROUND = '#e4f1d6';
/**
 * macOS's tile: the launcher's rail color. macOS 26 puts an icon without a tile of its
 * own on a grey square and shrinks it, so the Mac icon brings its own, as Apple's grid.
 */
const MAC_TILE = '#123b2a';
/** The small mark: 36 CSS px on the site's live screens at up to 4× (phones), the most
 * it shows at anywhere; a larger use takes `mark.svg` or the 512 px icon instead. */
const MARK = 144;
const CANVAS = 1024;
/** macOS draws a menu bar item 18 pt high: 36 px on a Retina screen. */
const MENU_BAR = 36;

/** Android's densities: the 108 dp adaptive layers and the 48 dp legacy icon. */
const DENSITIES = { mdpi: 1, hdpi: 1.5, xhdpi: 2, xxhdpi: 3, xxxhdpi: 4 };

/**
 * A layout as SVG: `picture` (an href) `share` of the canvas wide in the middle, on
 * `tile` (none, a full square, a rounded square, a circle or macOS's tile).
 */
function layout(picture, share, tile = 'none') {
  const side = CANVAS * share;
  const at = (CANVAS - side) / 2;
  const shapes = {
    none: '',
    square: `<rect width="${CANVAS}" height="${CANVAS}" fill="${BACKGROUND}"/>`,
    rounded: `<rect x="32" y="32" width="${CANVAS - 64}" height="${CANVAS - 64}" rx="${CANVAS * 0.18}" fill="${BACKGROUND}"/>`,
    // Apple's grid: an 824 px rounded square in the 1024 canvas, the picture clipped to it.
    mac: `<clipPath id="tile"><rect x="100" y="100" width="824" height="824" rx="185"/></clipPath><rect x="100" y="100" width="824" height="824" rx="185" fill="${MAC_TILE}"/>`,
    circle: `<circle cx="${CANVAS / 2}" cy="${CANVAS / 2}" r="${CANVAS / 2 - 16}" fill="${BACKGROUND}"/>`,
  };
  const clip = tile === 'mac' ? ' clip-path="url(#tile)"' : '';
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${CANVAS}" height="${CANVAS}" viewBox="0 0 ${CANVAS} ${CANVAS}">${shapes[tile]}<image x="${at}" y="${at}" width="${side}" height="${side}" href="${picture}"${clip}/></svg>`;
}

function dataUrl(file, type) {
  return `data:${type};base64,${readFileSync(file).toString('base64')}`;
}

/** `tauri icon` into a folder of its own, with `sizes` (PNGs only) or every default. */
function cut(input, out, sizes) {
  const args = ['tauri', 'icon', input, '--output', out];
  if (sizes) args.push('--png', sizes.join(','));
  execFileSync('npx', args, { cwd: root, stdio: ['ignore', 'ignore', 'inherit'] });
  return out;
}

/** Writes `layout` and cuts it into `sizes`; the folder holding `<n>x<n>.png`. */
function sized(work, name, svg, sizes) {
  const file = join(work, `${name}.svg`);
  writeFileSync(file, svg);
  return cut(file, join(work, name), sizes);
}

/** Windows' icon sizes at 100 to 200 % (title bar, tray, taskbar, Explorer) and the 256 frame. */
const ICO_SIZES = [16, 20, 24, 32, 40, 48, 64, 256];

/** A PNG's side, from its header; throws unless it is square. */
function pngSide(file) {
  const b = readFileSync(file);
  if (b.length < 24 || b.toString('latin1', 1, 4) !== 'PNG')
    throw new Error(`${file} is not a PNG`);
  const [w, h] = [b.readUInt32BE(16), b.readUInt32BE(20)];
  if (w !== h) throw new Error(`${file} is ${w}x${h}, not square`);
  return w;
}

/** The frame sizes of an ICO file (0 in the directory means 256). */
function icoSizes(file) {
  const b = readFileSync(file);
  if (b.length < 6 || b.readUInt16LE(0) !== 0 || b.readUInt16LE(2) !== 1) {
    throw new Error(`${file} is not an icon file`);
  }
  const count = b.readUInt16LE(4);
  if (b.length < 6 + count * 16) throw new Error(`${file} is cut short`);
  return Array.from({ length: count }, (_, i) => b[6 + i * 16] || 256);
}

/**
 * The version must be big enough to stay sharp everywhere, so nothing is ever
 * stretched up (the owner saw a pixelated installer logo once): a picture of 1024 px or
 * more and, when it brings its own ICO, a frame for each of Windows' sizes.
 */
function checkSharp(source) {
  const side = pngSide(join(source, 'picture.png'));
  if (side < CANVAS) throw new Error(`picture.png is ${side} px; ${CANVAS} or more is needed`);
  // macOS draws the launcher in WebKit, which paints an SVG filter at low resolution:
  // the vector logo keeps to plain shapes (an edge is a stroke, not a filter).
  if (existsSync(join(source, 'picture.svg'))) {
    const svg = readFileSync(join(source, 'picture.svg'), 'utf8');
    if (/<(filter|image|script|foreignObject)\b/i.test(svg)) {
      throw new Error('picture.svg has a filter, picture or script; plain shapes only');
    }
  }
  if (existsSync(join(source, 'windows.ico'))) {
    const have = icoSizes(join(source, 'windows.ico'));
    const missing = ICO_SIZES.filter((s) => !have.includes(s));
    if (missing.length > 0) {
      throw new Error(`windows.ico has no frame for ${missing.join(', ')} px`);
    }
  }
}

/** The version to write: the argument (then kept as `current`) or `current`. */
function chosen() {
  const asked = process.argv[2];
  const name = asked ?? readFileSync(join(versions, 'current'), 'utf8').trim();
  if (!/^[0-9A-Za-z_-]{1,40}$/.test(name) || !existsSync(join(versions, name, 'picture.png'))) {
    throw new Error(`no icon version "${name}" in ${versions}`);
  }
  if (asked !== undefined) writeFileSync(join(versions, 'current'), `${name}\n`);
  return join(versions, name);
}

function main() {
  const source = chosen();
  checkSharp(source);
  const picture = dataUrl(join(source, 'picture.png'), 'image/png');
  const monochrome = dataUrl(join(source, 'monochrome.svg'), 'image/svg+xml');
  const work = mkdtempSync(join(tmpdir(), 'app-icon-'));
  try {
    // Windows and Linux: the picture fills the canvas (it has its own thin margin).
    const desktop = cut(join(source, 'picture.png'), join(work, 'desktop'));
    for (const file of [
      '32x32.png',
      '64x64.png',
      '128x128.png',
      '128x128@2x.png',
      'icon.ico',
      'icon.png',
    ]) {
      copyFileSync(join(desktop, file), join(icons, file));
    }
    // A hand-made ICO, when the picture comes with one: frames for every taskbar scale
    // (20, 30, 36, 40 … px), drawn for small sizes.
    if (existsSync(join(source, 'windows.ico'))) {
      copyFileSync(join(source, 'windows.ico'), join(icons, 'icon.ico'));
    }
    // macOS: Apple's grid, the drawing nearly filling its tile (98 % of 824 px).
    const mac = join(work, 'mac.svg');
    writeFileSync(mac, layout(picture, (824 * 0.98) / CANVAS, 'mac'));
    copyFileSync(join(cut(mac, join(work, 'apple')), 'icon.icns'), join(icons, 'icon.icns'));
    // The menu bar: one color, which macOS turns black or white to suit the bar. A
    // version without its own silhouette keeps the one in place.
    if (existsSync(join(source, 'menu-bar.svg'))) {
      copyFileSync(
        join(
          cut(join(source, 'menu-bar.svg'), join(work, 'bar'), [MENU_BAR]),
          `${MENU_BAR}x${MENU_BAR}.png`,
        ),
        join(icons, 'menu-bar.png'),
      );
    }

    // Android: adaptive layers of 108 dp, the drawing within the 66 dp safe circle.
    const layers = Object.values(DENSITIES).map((k) => 108 * k);
    const front = sized(work, 'front', layout(picture, 0.5), layers);
    const mono = sized(work, 'mono', layout(monochrome, 0.5), layers);
    const legacy = sized(
      work,
      'legacy',
      layout(picture, 0.74, 'rounded'),
      Object.values(DENSITIES).map((k) => 48 * k),
    );
    for (const [density, k] of Object.entries(DENSITIES)) {
      const dir = join(res, `mipmap-${density}`);
      for (const old of readdirSync(dir)) rmSync(join(dir, old));
      copyFileSync(
        join(front, `${108 * k}x${108 * k}.png`),
        join(dir, 'ic_launcher_foreground.png'),
      );
      copyFileSync(
        join(mono, `${108 * k}x${108 * k}.png`),
        join(dir, 'ic_launcher_monochrome.png'),
      );
      copyFileSync(join(legacy, `${48 * k}x${48 * k}.png`), join(dir, 'ic_launcher.png'));
    }
    writeFileSync(
      join(res, 'mipmap-anydpi-v26/ic_launcher.xml'),
      `<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
  <background android:drawable="@color/ic_launcher_background"/>
  <foreground android:drawable="@mipmap/ic_launcher_foreground"/>
  <monochrome android:drawable="@mipmap/ic_launcher_monochrome"/>
</adaptive-icon>
`,
    );
    writeFileSync(
      join(res, 'values/ic_launcher_background.xml'),
      `<?xml version="1.0" encoding="utf-8"?>
<resources>
  <color name="ic_launcher_background">${BACKGROUND.toUpperCase()}</color>
</resources>
`,
    );

    // The logo, the small mark, and the site's home screen icons.
    mkdirSync(brand, { recursive: true });
    if (existsSync(join(source, 'picture.svg'))) {
      copyFileSync(join(source, 'picture.svg'), join(brand, 'mark.svg'));
    } else {
      const big = join(sized(work, 'logo', layout(picture, 1), [256]), '256x256.png');
      writeFileSync(join(brand, 'mark.svg'), `${layout(dataUrl(big, 'image/png'), 1)}\n`);
    }
    copyFileSync(
      join(sized(work, 'mark', layout(picture, 1), [MARK]), `${MARK}x${MARK}.png`),
      join(brand, 'mark.png'),
    );
    copyFileSync(
      join(sized(work, 'touch', layout(picture, 0.8, 'square'), [180]), '180x180.png'),
      join(site, 'apple-touch-icon.png'),
    );
    copyFileSync(
      join(sized(work, 'any', layout(picture, 1), [512]), '512x512.png'),
      join(site, 'icon-512.png'),
    );
    // Maskable: everything within the 80 % safe circle.
    copyFileSync(
      join(sized(work, 'maskable', layout(picture, 0.62, 'square'), [512]), '512x512.png'),
      join(site, 'icon-maskable-512.png'),
    );
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
  console.log(`icons written from ${source}, tile ${BACKGROUND}`);
  // The DMG window shows the mark too (Playwright with Chromium, as that script says).
  execFileSync('node', [join(root, 'scripts/dmg-background.mjs')], { cwd: root, stdio: 'inherit' });
}

main();
