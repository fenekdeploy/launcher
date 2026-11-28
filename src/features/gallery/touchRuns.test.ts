import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { TOUCH_RUNS } from './touchRuns';

const KOTLIN = readFileSync(
  'src-tauri/gen/android/app/src/main/java/to/fenek/launcher/game/TouchIcons.kt',
  'utf8',
);

/** The strips of one icon in TouchIcons.kt, joined across its `+` continuation lines. */
function gameRuns(name: string): string | null {
  const start = KOTLIN.indexOf(`"${name}" to`);
  if (start < 0) return null;
  const rest = KOTLIN.slice(start + name.length + 5);
  const parts: string[] = [];
  for (const match of rest.matchAll(/\s*"([a-p]*)"\s*(\+)?/gy)) {
    parts.push(match[1] ?? '');
    if (match[2] === undefined) break;
  }
  return parts.join('');
}

describe('TouchGlyph', () => {
  it.each(Object.keys(TOUCH_RUNS))('draws %s as the game does', (name) => {
    expect(TOUCH_RUNS[name as keyof typeof TOUCH_RUNS]).toBe(gameRuns(name));
  });
});
