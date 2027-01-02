// The look of the launcher's windows on a phone: one place gives it, and a window
// that goes its own way is named here with its reason.
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import ts from 'typescript';
import { describe, expect, it } from 'vitest';

const SRC = resolve(__dirname, '..');

/** Windows drawn without `Dialog`. */
const OWN_WINDOWS: Readonly<Record<string, string>> = {
  'app/CommandPalette.tsx': 'a search over the page, from its top',
  'features/achievements/RewardMoment.tsx': 'a celebration over the whole screen',
  'features/feed/NotePanel.tsx': 'a panel from the page’s end',
  'features/gamepad/keyboard/PadKeyboard.tsx': 'a keyboard for a gamepad',
};

/** Windows that are no sheet on a phone: `full` for pictures, `screen` for long forms. */
const NOT_SHEETS: Readonly<Record<string, string>> = {
  'features/achievements/AchievementsScreen.tsx': 'the achievements are a screen',
  'features/feed/VideoLanguagesPicker.tsx': 'a list of every language with a search',
  'features/friends/InviteRewards.tsx': 'the cosmetics on a large figure, and a long list',
  'features/friends/ShotCard.tsx': 'a picture',
  'features/gallery/GalleryView.tsx': 'pictures',
  'features/mods/PackUpdatePrompt.tsx': 'what changes in the pack, read before Play',
  'features/mods/ProjectTrailer.tsx': 'a video',
  'features/worlds/ConnectionCheck.tsx': 'a map and a list of relays',
  'features/worlds/CreateWorld.tsx': 'a form of a whole screen',
  'features/worlds/RoomManage.tsx': 'the server’s settings and its console',
};

/** Rows of buttons in a window that do not take `ButtonRow.module.css`. */
const OWN_ROWS: Readonly<Record<string, string>> = {
  'app/CloseDialog.tsx': 'only on a computer',
  'features/diagnostics/RosettaDialog.tsx': 'only on a Mac',
  'features/files/FolderFallbackSheet.tsx': 'one button a line, each as wide as the sheet',
  'features/friends/ShotCard.tsx': 'icons under a picture',
  'features/mods/ImportDialog.tsx': 'a place to drop a file, its buttons even by a grid',
  'features/updates/PhoneUpdate.tsx': 'the main button shows the download',
};

function files(folder: string): string[] {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) return files(path);
    return path.endsWith('.tsx') && !path.includes('.test.') ? [path] : [];
  });
}

const SOURCES = files(SRC).map((path) => ({
  path,
  name: relative(SRC, path).replaceAll('\\', '/'),
  text: readFileSync(path, 'utf8'),
}));

type Element = ts.JsxElement | ts.JsxSelfClosingElement;

function opening(element: Element): ts.JsxOpeningLikeElement {
  return ts.isJsxElement(element) ? element.openingElement : element;
}

function tag(element: Element): string {
  return opening(element).tagName.getText();
}

function attribute(element: Element, name: string): string | null {
  for (const one of opening(element).attributes.properties)
    if (ts.isJsxAttribute(one) && one.name.getText() === name) return one.getText();
  return null;
}

/** The elements an element holds itself, through conditions and fragments. */
function held(element: ts.JsxElement): (Element | null)[] {
  const found: (Element | null)[] = [];
  const look = (node: ts.Node | undefined) => {
    if (node === undefined) return;
    if (ts.isJsxElement(node) || ts.isJsxSelfClosingElement(node)) found.push(node);
    else if (ts.isJsxFragment(node)) node.children.forEach(look);
    else if (ts.isJsxExpression(node)) look(node.expression);
    else if (ts.isParenthesizedExpression(node)) look(node.expression);
    else if (ts.isBinaryExpression(node)) look(node.right);
    else if (ts.isConditionalExpression(node)) {
      look(node.whenTrue);
      look(node.whenFalse);
    } else if (ts.isJsxText(node) && node.text.trim() !== '') found.push(null);
  };
  element.children.forEach(look);
  return found;
}

/** Whether a class is `ButtonRow`'s row, or is made from it by `composes`. */
function isRow(sheet: string, name: string, seen = new Set<string>()): boolean {
  const key = `${sheet} ${name}`;
  if (seen.has(key)) return false;
  seen.add(key);
  if (sheet.endsWith('ButtonRow.module.css')) return name === 'row' || name === 'phoneRow';
  const css = readFileSync(sheet, 'utf8');
  for (const rule of css.matchAll(new RegExp(`\\.${name}\\s*\\{([^}]*)\\}`, 'g')))
    for (const made of (rule[1] ?? '').matchAll(
      /composes:\s*([\w\s-]+?)(?:\s+from\s+'([^']+)')?;/g,
    )) {
      const from = made[2] === undefined ? sheet : resolve(dirname(sheet), made[2]);
      if ((made[1] ?? '').split(/\s+/).some((one) => isRow(from, one, seen))) return true;
    }
  return false;
}

/** What a source has of its own: `full` or `screen` windows, and rows of buttons. */
function own(path: string, text: string): { notSheet: boolean; rows: number[] } {
  const source = ts.createSourceFile(path, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const sheets = new Map<string, string>();
  for (const line of source.statements)
    if (
      ts.isImportDeclaration(line) &&
      ts.isStringLiteral(line.moduleSpecifier) &&
      line.moduleSpecifier.text.endsWith('.module.css') &&
      line.importClause?.name !== undefined
    )
      sheets.set(line.importClause.name.text, resolve(dirname(path), line.moduleSpecifier.text));
  const result = { notSheet: false, rows: [] as number[] };
  const look = (node: ts.Node, inside: boolean) => {
    let within = inside;
    if (ts.isJsxElement(node) || ts.isJsxSelfClosingElement(node)) {
      if (tag(node) === 'Dialog') {
        within = true;
        if (attribute(node, 'full') !== null || attribute(node, 'screen') !== null)
          result.notSheet = true;
      } else if (inside && ts.isJsxElement(node) && /^(div|span|footer|p)$/.test(tag(node))) {
        const all = held(node);
        const buttons = all.filter((one) => one !== null && tag(one) === 'Button').length;
        const classes = attribute(node, 'className') ?? '';
        const row = [...classes.matchAll(/(\w+)\.(\w+)/g)].some(([, from = '', name = '']) => {
          const sheet = sheets.get(from);
          return sheet !== undefined && isRow(sheet, name);
        });
        if (buttons >= 2 && buttons >= all.length - 1 && !row)
          result.rows.push(source.getLineAndCharacterOfPosition(node.getStart()).line + 1);
      }
    }
    ts.forEachChild(node, (child) => {
      look(child, within);
    });
  };
  look(source, false);
  return result;
}

const FOUND = SOURCES.filter(({ text }) => /<Dialog[\s>]/.test(text)).map((source) => ({
  name: source.name,
  ...own(source.path, source.text),
}));

describe('windows on a phone', () => {
  it('are made with Dialog, which gives them the phone’s look', () => {
    const windows = SOURCES.filter(
      ({ name, text }) => name !== 'components/Dialog.tsx' && /(?<!\[)aria-modal="true"/.test(text),
    ).map(({ name }) => name);
    expect(windows.sort()).toEqual(Object.keys(OWN_WINDOWS).sort());
  });

  it('rise from the bottom edge, but for those named here', () => {
    const other = FOUND.filter(({ notSheet }) => notSheet).map(({ name }) => name);
    expect(other.sort()).toEqual(Object.keys(NOT_SHEETS).sort());
  });

  it('have even buttons, from ButtonRow', () => {
    const rows = FOUND.filter(({ rows }) => rows.length > 0);
    expect(
      rows
        .filter(({ name }) => !(name in OWN_ROWS))
        .map(({ name, rows }) => `${name}:${rows.join(',')}`),
    ).toEqual([]);
    // A row put right leaves the list.
    expect(rows.map(({ name }) => name).sort()).toEqual(Object.keys(OWN_ROWS).sort());
  });
});
