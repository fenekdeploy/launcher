import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type { TouchLayoutFile } from '../../lib/contracts';
import { placeLayout, SCREEN, SIZES } from './touchPlace';

const GAME = 'src-tauri/gen/android/app/src/main/java/to/fenek/launcher/game';
const CONTROLS = readFileSync(`${GAME}/TouchControls.kt`, 'utf8');
const LAYOUT = readFileSync(`${GAME}/TouchLayout.kt`, 'utf8');

/** A control's middle and size, in dp. */
function at(file: TouchLayoutFile, icon: string) {
  const item = placeLayout(file).find((one) => one.icon === icon);
  if (item === undefined) return null;
  return {
    x: Math.round((item.x + item.w / 2) * SCREEN.width),
    y: Math.round((item.y + item.h / 2) * SCREEN.height),
    size: Math.round(item.w * SCREEN.width),
  };
}
const ready = (preset: number): TouchLayoutFile => ({ version: 2, preset });

describe('placeLayout', () => {
  it.each(Object.entries(SIZES))('%s is as large as on the game screen', (name, size) => {
    expect(CONTROLS).toContain(`const val ${name} = ${String(size)}f`);
  });

  it('puts the controls where the game screen does', () => {
    // The lines of place(): a change there has to come here too.
    for (const line of [
      'at(pad, left + 102 * dp, bottom - 130 * dp, (if (cross()) PAD else STICK) * dp)',
      'at(jump.rect, right - 64 * dp, bottom - 148 * dp, main)',
      'at(sprint.rect, right - 124 * dp, bottom - 118 * dp, main)',
      'at(sneakButton.rect, right - 64 * dp, bottom - 89 * dp, main)',
      'at(attack.rect, right - 64 * dp, bottom - 224 * dp, ATTACK * dp)',
      'at(use.rect, right - 136 * dp, bottom - 195 * dp, main)',
      'val row = safe.top + finger / 2 + if (now.leftHanded) 66 * dp else 0f',
      'at(inventory.rect, hotbar.right + gap + finger / 2, bottom - 36 * dp, small)',
    ]) {
      expect(CONTROLS).toContain(line);
    }
    expect(at(ready(0), 'jump')).toEqual({ x: 824, y: 252, size: 50 });
    expect(at(ready(0), 'pause')).toEqual({ x: 36, y: 36, size: 34 });
    expect(at(ready(0), 'attack')).toBeNull();
  });

  it('builds the ready layouts as the game screen does', () => {
    for (const line of [
      'sized("jump", 1.2f)',
      'sized("attack", 1.25f)',
      'sized("use", 1.1f)',
      'layout.places["pick"] = Place(0.94f, 0.38f, 1f, false)',
      'layout.places["swap"] = Place(0.86f, 0.38f, 1f, false)',
      'for (id in IDS) sized(id, 1.3f)',
      'for (id in listOf("chat", "view", "more", "sprint")) hidden(id)',
      'layout.opacity = 0.7f',
    ]) {
      expect(LAYOUT).toContain(line);
    }
    expect(at(ready(1), 'sprint')).toBeNull();
    expect(at(ready(1), 'jump')?.size).toBe(60);
    expect(at(ready(2), 'attack')?.size).toBe(70);
    expect(placeLayout(ready(2)).some((one) => one.kind === 'cross')).toBe(true);
    expect(at(ready(3), 'pick')).not.toBeNull();
    expect(at(ready(4), 'attack')?.size).toBe(73);
    expect(at(ready(5), 'chat')).toBeNull();
    expect(at(ready(5), 'pause')).not.toBeNull();
    expect(at(ready(6), 'jump')?.x).toBe(64);
  });

  it('keeps every control on the screen and names the player’s own', () => {
    const file: TouchLayoutFile = {
      version: 2,
      scheme: 'pad',
      controls: { jump: { x: 1, y: 1, size: 1.8 }, pause: { hidden: true } },
      keys: [
        { key: 45, x: 0, y: 0 },
        { key: 131, with: [59], x: 0.5, y: 0.5 },
        { key: 29, label: 'Zoom', x: 0.2, y: 0.5 },
        { key: 10001, x: 0.3, y: 0.5 },
        { key: 59, with: [10000], x: 0.4, y: 0.5 },
        { key: 10003, x: 0.6, y: 0.5 },
      ],
    };
    const items = placeLayout(file);
    for (const one of items) {
      expect(one.x).toBeGreaterThanOrEqual(0);
      expect(one.x + one.w).toBeLessThanOrEqual(1);
      expect(one.y).toBeGreaterThanOrEqual(0);
      expect(one.y + one.h).toBeLessThanOrEqual(1);
    }
    expect(items.map((one) => one.word).filter(Boolean)).toEqual([
      'Q',
      'F1 + Shift',
      'Zoom',
      'Shift + Left click',
      'Wheel up',
    ]);
    expect(at(file, 'dpad-up')).not.toBeNull();
    // Pause is the way to the menu: never hidden.
    expect(at(file, 'pause')).not.toBeNull();
  });
});
