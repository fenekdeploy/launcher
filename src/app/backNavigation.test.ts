import { readdirSync, readFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const ROOT = resolve(import.meta.dirname, '../..');
const SRC = join(ROOT, 'src');

/** Files that use the back icon for a non-navigation action or delegate Back to their host. */
const ALLOWED_BACK_ICON_FILES = new Set([
  // Undo toast action, not a subscreen navigation arrow.
  'src/features/undo/UndoChange.tsx',
  // Backspace key on the virtual gamepad keyboard.
  'src/features/gamepad/keyboard/PadKeyboard.tsx',
  // Phone console sheet lifecycle and Back handler live in App.tsx.
  'src/features/console/ConsoleApp.tsx',
]);

function walkTsx(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...walkTsx(full));
    } else if (entry.name.endsWith('.tsx') && !entry.name.endsWith('.test.tsx')) {
      out.push(full);
    }
  }
  return out;
}

function wiresSystemBack(source: string): boolean {
  if (/\busePhoneBack\s*\(/.test(source) || /\buseBackCloses\s*\(/.test(source)) return true;
  return /<Screen\b[\s\S]*?\bonBack\s*=/.test(source);
}

describe('Android system Back coverage', () => {
  it('wires every subscreen with a back icon to system Back navigation', () => {
    const files = [...walkTsx(join(SRC, 'app')), ...walkTsx(join(SRC, 'features'))];
    const missing: string[] = [];
    for (const file of files) {
      const rel = relative(ROOT, file).replace(/\\/g, '/');
      if (ALLOWED_BACK_ICON_FILES.has(rel)) continue;
      const source = readFileSync(file, 'utf8');
      if (!source.includes('name="back"')) continue;
      if (!wiresSystemBack(source)) missing.push(rel);
    }
    expect(missing).toEqual([]);
  });

  it('registers predictive back in AccountActivity for Android 13+', () => {
    const activity = readFileSync(
      join(
        ROOT,
        'src-tauri/gen/android/app/src/main/java/to/fenek/launcher/account/AccountActivity.kt',
      ),
      'utf8',
    );
    expect(activity).toContain('registerOnBackInvokedCallback');
    expect(activity).toContain('web.canGoBack()');
  });
});
