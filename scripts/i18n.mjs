// Interface translations: checks every catalog and generates what the app
// derives from them.
//
//   node scripts/i18n.mjs          update the generated files
//   node scripts/i18n.mjs --check  fail if anything is invalid or out of date
//
// Catalogs live in src/locales/messages/<tag>.json; en.json is the source. Each
// has `_meta` (its own name and writing direction), `ui` (nested ICU messages) and
// `errors` (core messages keyed by their source template). This script
//   - copies every user-facing message template from the Rust sources into the
//     source `errors` section, so translators see them like any other text;
//   - checks that every message parses as ICU MessageFormat, that no catalog has
//     keys the source lacks, and that a translation uses only its source's values;
//   - writes src/lib/i18n/messages.ts (the typed shape of `ui`) and
//     src/locales/languages.json (available languages and how complete they are).
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parse, TYPE } from '@formatjs/icu-messageformat-parser';
import prettier from 'prettier';

const root = fileURLToPath(new URL('..', import.meta.url));
const messagesDir = join(root, 'src/locales/messages');
const manifestPath = join(root, 'src/locales/languages.json');
const typesPath = join(root, 'src/lib/i18n/messages.ts');
const rustDir = join(root, 'src-tauri/src');
const check = process.argv.includes('--check');
const problems = [];

// ---------------------------------------------------------------- Rust sources

function rustFiles(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return entry.name === 'tests' ? [] : rustFiles(path);
    return entry.name.endsWith('.rs') &&
      entry.name !== 'tests.rs' &&
      !entry.name.endsWith('_tests.rs')
      ? [path]
      : [];
  });
}

/** A Rust string literal's value; `\` + newline skips the next line's indent. */
function rustString(raw) {
  return raw
    .replace(/\\\n\s*/g, '')
    .replace(/\\"/g, '"')
    .replace(/\\'/g, "'")
    .replace(/\\n/g, '\n')
    .replace(/\\\\/g, '\\');
}

const LITERAL = String.raw`"((?:[^"\\]|\\.|\\\n)*)"`;
const QUAL = String.raw`(?:[\w:]+::)?`;
/** Calls whose first string literal is a user-facing text. */
const SOURCES = [
  String.raw`${QUAL}LauncherError::(?:new|invalid_input|internal)\(\s*(?:${QUAL}ErrorCode::\w+,\s*)?`,
  String.raw`${QUAL}LauncherError::templated\(\s*(?:${QUAL}ErrorCode::\w+|\w+),\s*`,
  String.raw`${QUAL}StorageIssue::templated\(\s*${QUAL}ErrorCode::\w+,\s*`,
  // `(ErrorCode::X, "text")` pairs, such as the file-error templates.
  String.raw`\(\s*${QUAL}ErrorCode::\w+,\s*`,
  String.raw`\bmessage:\s*`,
  // Texts passed as values into other messages: file-operation contexts and
  // the names of things that failed to download.
  String.raw`from_io\(\s*[^,]+,\s*`,
  String.raw`status_error\(\s*[^,]+,\s*`,
  String.raw`\.fetch\(\s*[^,()]+,\s*[^,()]+,\s*`,
  String.raw`hash_mismatch\(\s*`,
].map((prefix) => new RegExp(prefix + LITERAL, 'g'));
const FORMATTED = new RegExp(
  String.raw`${QUAL}LauncherError::(?:new|invalid_input|internal)\(\s*(?:${QUAL}ErrorCode::\w+,\s*)?format!`,
  'g',
);

const TEST_MOD =
  /#\[cfg\(test\)\]\s*(?:#\[cfg\([^)]*\)\]\s*)*(?:pub(?:\([a-z]+\))? )?mod \w+\s*([;{])/g;

/**
 * A Rust source without its test modules: a `#[cfg(test)] mod name;` line (its tests in a
 * file of their own) and a `#[cfg(test)] mod name { … }` block, wherever they stand. What
 * follows a declared one is the module's own code, so its texts are still read.
 */
export function nonTestRust(source) {
  let out = '';
  let from = 0;
  TEST_MOD.lastIndex = 0;
  for (let m = TEST_MOD.exec(source); m !== null; m = TEST_MOD.exec(source)) {
    out += source.slice(from, m.index);
    from = m[1] === ';' ? TEST_MOD.lastIndex : blockEnd(source, TEST_MOD.lastIndex);
    TEST_MOD.lastIndex = from;
  }
  return out + source.slice(from);
}

/** Where the block whose `{` ends just before `at` closes, past strings and comments. */
function blockEnd(source, at) {
  let depth = 1;
  let i = at;
  while (i < source.length && depth > 0) {
    const c = source[i];
    if (c === '/' && source[i + 1] === '/') {
      const end = source.indexOf('\n', i);
      i = end === -1 ? source.length : end;
    } else if (c === '/' && source[i + 1] === '*') {
      const end = source.indexOf('*/', i + 2);
      i = end === -1 ? source.length : end + 2;
    } else if (
      c === 'r' &&
      /^r#*"/.test(source.slice(i, i + 40)) &&
      !/\w/.test(source[i - 1] ?? '')
    ) {
      const hashes = /^r(#*)"/.exec(source.slice(i, i + 40))[1];
      const end = source.indexOf(`"${hashes}`, i + hashes.length + 2);
      i = end === -1 ? source.length : end + hashes.length + 1;
    } else if (c === '"') {
      i += 1;
      while (i < source.length && source[i] !== '"') i += source[i] === '\\' ? 2 : 1;
      i += 1;
    } else if (c === "'" && /^'(?:\\.|[^\\'])'/.test(source.slice(i, i + 12))) {
      i = source.indexOf("'", i + 2) + 1;
    } else {
      if (c === '{') depth += 1;
      else if (c === '}') depth -= 1;
      i += 1;
    }
  }
  return i;
}

/** Extracts user-facing error templates and context strings from one Rust source. */
export function extractRustTemplates(source) {
  const code = nonTestRust(source);
  const found = new Set();
  for (const pattern of SOURCES) {
    for (const match of code.matchAll(pattern)) found.add(rustString(match[1]));
  }
  return [...found];
}

/** Whether a Rust source builds a user-facing error with `format!` instead of `templated`. */
export function hasFormattedError(source) {
  FORMATTED.lastIndex = 0;
  const hit = FORMATTED.test(nonTestRust(source));
  FORMATTED.lastIndex = 0;
  return hit;
}

/** Splits top-level call arguments starting at the opening `(` index. */
function callArguments(code, openParen) {
  const args = [];
  let depth = 0;
  let start = openParen + 1;
  for (let i = openParen; i < code.length; i += 1) {
    const ch = code[i];
    if (ch === '/' && code[i + 1] === '/') {
      while (i < code.length && code[i] !== '\n') i += 1;
      continue;
    }
    if (ch === '"') {
      i += 1;
      while (i < code.length && code[i] !== '"') {
        if (code[i] === '\\') i += 1;
        i += 1;
      }
      continue;
    }
    if (ch === "'" && (code[i + 2] === "'" || (code[i + 1] === '\\' && code[i + 3] === "'"))) {
      i += code[i + 1] === '\\' ? 3 : 2;
      continue;
    }
    if (ch === '(' || ch === '[' || ch === '{') {
      depth += 1;
    } else if (ch === ')' || ch === ']' || ch === '}') {
      depth -= 1;
      if (depth === 0) {
        const slice = code.slice(start, i).trim();
        if (slice.length > 0) args.push(slice);
        return args;
      }
    } else if (ch === ',' && depth === 1) {
      args.push(code.slice(start, i).trim());
      start = i + 1;
    }
  }
  return args;
}

/** Finds `from_io` / `status_error` calls whose context argument is not a string literal. */
export function findDynamicErrorContexts(source) {
  const code = nonTestRust(source);
  const bad = [];
  for (const match of code.matchAll(/\b(from_io|status_error)\s*\(/g)) {
    const before = code.slice(Math.max(0, match.index - 12), match.index);
    if (/\bfn\s+$/.test(before)) continue;
    const args = callArguments(code, match.index + match[0].length - 1);
    if (args.length >= 2 && !args[1].startsWith('"')) {
      bad.push(`${match[1]}(..., ${args[1]})`);
    }
  }
  return bad;
}

/** Whether a Rust source builds an error message with `concat!`, which cannot be extracted. */
export function hasConcatError(source) {
  const code = nonTestRust(source);
  for (const match of code.matchAll(
    /(?:LauncherError::(?:new|invalid_input|internal|templated)|StorageIssue::templated)\s*\(/g,
  )) {
    const args = callArguments(code, match.index + match[0].length - 1);
    if (args.some((arg) => /\bconcat!\s*\(/.test(arg))) return true;
  }
  return false;
}

// `mojang.rs::fetch` forwards its `what` parameter from literal `.fetch(..., "...")` call sites.
const DYNAMIC_CONTEXT_ALLOW = new Set(['src-tauri/src/runtime/mojang.rs']);

function rustTemplates() {
  const found = new Set();
  for (const file of rustFiles(rustDir)) {
    const rel = relative(root, file).replace(/\\/g, '/');
    const source = readFileSync(file, 'utf8');
    for (const template of extractRustTemplates(source)) found.add(template);
    if (hasFormattedError(source)) {
      problems.push(
        `${rel}: a formatted error message; use LauncherError::templated so it can be translated`,
      );
    }
    if (hasConcatError(source)) {
      problems.push(
        `${rel}: concat! in an error message; use a single string literal so it can be extracted and translated`,
      );
    }
    if (!DYNAMIC_CONTEXT_ALLOW.has(rel)) {
      for (const call of findDynamicErrorContexts(source)) {
        problems.push(
          `${rel}: non-literal error context (${call}); pass a string literal so it can be extracted and translated`,
        );
      }
    }
  }
  return [...found].sort();
}

// ---------------------------------------------------------------- catalogs

function readJson(path) {
  return JSON.parse(readFileSync(path, 'utf8'));
}

/** `[path, message]` for every text in a tree. */
function leaves(tree, prefix = []) {
  return Object.entries(tree).flatMap(([key, value]) =>
    typeof value === 'string' ? [[[...prefix, key], value]] : leaves(value, [...prefix, key]),
  );
}

/** Names and kinds of the values a message uses. */
function argumentsOf(elements, out = new Map()) {
  for (const element of elements) {
    switch (element.type) {
      case TYPE.argument:
        if (!out.has(element.value)) out.set(element.value, 'string | number');
        break;
      case TYPE.number:
        out.set(element.value, 'number');
        break;
      case TYPE.date:
      case TYPE.time:
        out.set(element.value, 'Date | number');
        break;
      case TYPE.plural:
        out.set(element.value, 'number');
        for (const option of Object.values(element.options)) argumentsOf(option.value, out);
        break;
      case TYPE.select:
        out.set(element.value, 'string');
        for (const option of Object.values(element.options)) argumentsOf(option.value, out);
        break;
      case TYPE.tag:
        argumentsOf(element.children, out);
        break;
      default:
        break;
    }
  }
  return out;
}

function parsed(tag, path, message) {
  try {
    return argumentsOf(parse(message));
  } catch (error) {
    problems.push(`${tag}: ${path}: not valid ICU MessageFormat (${error.message})`);
    return new Map();
  }
}

async function main() {
  const tags = readdirSync(messagesDir)
    .filter((name) => name.endsWith('.json'))
    .map((name) => name.slice(0, -'.json'.length))
    .sort((a, b) => (a === 'en' ? -1 : b === 'en' ? 1 : a.localeCompare(b)));
  const catalogs = Object.fromEntries(
    tags.map((tag) => [tag, readJson(join(messagesDir, `${tag}.json`))]),
  );
  const en = catalogs.en;
  if (en === undefined) throw new Error('src/locales/messages/en.json is missing');

  // The source errors are exactly the Rust templates, each its own source text.
  const templates = rustTemplates();
  const englishErrors = Object.fromEntries(templates.map((t) => [t, t]));
  const enPath = join(messagesDir, 'en.json');
  const enUpdated = `${JSON.stringify({ ...en, errors: englishErrors }, null, 2)}\n`;

  const sourceUi = new Map(leaves(en.ui).map(([path, message]) => [path.join('.'), message]));
  const sourceArgs = new Map(
    [...sourceUi].map(([path, message]) => [path, parsed('en', path, message)]),
  );
  const sourceErrors = new Map(
    Object.keys(englishErrors).map((key) => [key, parsed('en', `errors: ${key}`, key)]),
  );

  const manifest = [];
  for (const tag of tags) {
    const catalog = catalogs[tag];
    const meta = catalog._meta;
    if (typeof meta?.name !== 'string' || !['ltr', 'rtl'].includes(meta?.dir)) {
      problems.push(
        `${tag}: _meta needs "name" (in the language itself) and "dir" ("ltr" or "rtl")`,
      );
    }
    let translated = 0;
    for (const [path, message] of leaves(catalog.ui ?? {})) {
      const key = path.join('.');
      const source = sourceArgs.get(key);
      if (source === undefined) {
        problems.push(`${tag}: ui.${key} does not exist in English`);
        continue;
      }
      for (const name of parsed(tag, `ui.${key}`, message).keys()) {
        if (!source.has(name))
          problems.push(`${tag}: ui.${key} uses {${name}}, which English does not have`);
      }
      translated += 1;
    }
    for (const [key, message] of Object.entries(
      tag === 'en' ? englishErrors : (catalog.errors ?? {}),
    )) {
      const source = sourceErrors.get(key);
      if (source === undefined) {
        problems.push(`${tag}: errors["${key}"] is no longer a core message`);
        continue;
      }
      for (const name of parsed(tag, `errors: ${key}`, message).keys()) {
        if (!source.has(name))
          problems.push(`${tag}: errors["${key}"] uses {${name}}, which English does not have`);
      }
      translated += 1;
    }
    const total = sourceUi.size + sourceErrors.size;
    manifest.push({
      tag,
      name: meta?.name ?? tag,
      dir: meta?.dir ?? 'ltr',
      translated: Math.floor((translated / total) * 100),
    });
  }

  // ---------------------------------------------------------------- generated files

  function typeOf(tree, indent) {
    const pad = '  '.repeat(indent);
    const lines = Object.entries(tree).map(([key, value]) => {
      const name = /^[A-Za-z_$][\w$]*$/.test(key) ? key : JSON.stringify(key);
      if (typeof value !== 'string')
        return `${pad}  readonly ${name}: ${typeOf(value, indent + 1)};`;
      const args = argumentsOf(parse(value));
      if (args.size === 0) return `${pad}  readonly ${name}: string;`;
      const fields = [...args].map(([arg, type]) => `${arg}: ${type}`).join('; ');
      return `${pad}  readonly ${name}: (values: { ${fields} }) => string;`;
    });
    return `{\n${lines.join('\n')}\n${pad}}`;
  }

  const typesText = `// Generated by scripts/i18n.mjs from src/locales/messages/en.json. Do not edit;
// run \`npm run i18n\` after changing the source catalog.

/** The interface texts: a string, or a function of the values the text shows. */
export type Messages = ${typeOf(en.ui, 0)};
`;
  const manifestText = `${JSON.stringify(manifest, null, 2)}\n`;

  // ---------------------------------------------------------------- OS packaging

  const rawOutputs = [];
  const macosDir = join(root, 'src-tauri/macos');
  const enPkg = en.ui?.native?.packaging ?? {};
  const macosLangs = [];
  if (typeof enPkg.macosMicrophone === 'string' && typeof enPkg.macosLocalNetwork === 'string') {
    for (const tag of tags) {
      const pkg = catalogs[tag]?.ui?.native?.packaging ?? {};
      const mic =
        typeof pkg.macosMicrophone === 'string' ? pkg.macosMicrophone : enPkg.macosMicrophone;
      const net =
        typeof pkg.macosLocalNetwork === 'string' ? pkg.macosLocalNetwork : enPkg.macosLocalNetwork;
      macosLangs.push(tag);
      const content =
        '/* The words macOS shows when it asks the player (Info.plist). */\n' +
        `"NSMicrophoneUsageDescription" = "${escapeAppleString(mic)}";\n` +
        `"NSLocalNetworkUsageDescription" = "${escapeAppleString(net)}";\n`;
      rawOutputs.push([join(macosDir, `${tag}.lproj`, 'InfoPlist.strings'), content]);
    }
  }

  const infoPlistPath = join(root, 'src-tauri/Info.plist');
  const infoPlistCurrent = readFileSync(infoPlistPath, 'utf8');
  const locItems = macosLangs.map((tag) => `    <string>${tag}</string>`).join('\n');
  const infoPlistNext = infoPlistCurrent.replace(
    /(<key>CFBundleLocalizations<\/key>\n\s*<array>\n)[\s\S]*?(\n\s*<\/array>)/,
    `$1${locItems}$2`,
  );
  rawOutputs.push([infoPlistPath, infoPlistNext]);

  const tauriConfPath = join(root, 'src-tauri/tauri.conf.json');
  const tauriConf = readJson(tauriConfPath);
  const existingMacFiles = tauriConf.bundle?.macOS?.files ?? {};
  const nextMacFiles = {};
  for (const [k, v] of Object.entries(existingMacFiles)) {
    if (!/^Resources\/[^/]+\.lproj\/InfoPlist\.strings$/.test(k)) nextMacFiles[k] = v;
  }
  for (const tag of macosLangs) {
    nextMacFiles[`Resources/${tag}.lproj/InfoPlist.strings`] =
      `macos/${tag}.lproj/InfoPlist.strings`;
  }
  tauriConf.bundle.macOS.files = nextMacFiles;
  const tauriConfUpdated = `${JSON.stringify(tauriConf, null, 2)}\n`;

  const desktopPath = join(root, 'src-tauri/linux/launcher.desktop');
  const desktopCurrent = readFileSync(desktopPath, 'utf8');
  const desktopComments = [];
  for (const tag of tags) {
    if (tag === 'en') continue;
    const comment = catalogs[tag]?.ui?.native?.packaging?.desktopComment;
    if (typeof comment === 'string' && comment.trim() !== '') {
      desktopComments.push([xdgLocale(tag), comment.replace(/[\r\n]+/g, ' ').trim()]);
    }
  }
  desktopComments.sort((a, b) => a[0].localeCompare(b[0]));
  const desktopBlock = [
    'Comment={{comment}}',
    ...desktopComments.map(([loc, value]) => `Comment[${loc}]=${value}`),
  ].join('\n');
  const desktopNext = desktopCurrent.replace(
    /(\{\{#if comment\}\}\n)[\s\S]*?(\n\{\{\/if\}\})/,
    `$1${desktopBlock}$2`,
  );
  rawOutputs.push([desktopPath, desktopNext]);

  // The AppStream metainfo that software centres show (.deb, .rpm, AppImage, Flatpak):
  // the summary and the description in every language the catalogs have.
  const metainfoPath = join(root, 'src-tauri/linux/to.fenek.launcher.metainfo.xml');
  const metainfoCurrent = readFileSync(metainfoPath, 'utf8');
  const storeParts = ['storePlay', 'storeCatalog', 'storeFriends', 'storeNotOfficial'];
  const packagingOf = (tag) => catalogs[tag]?.ui?.native?.packaging ?? {};
  const oneLine = (text) => xmlText(text.replace(/[\r\n]+/g, ' ').trim());
  const langsWith = (key) =>
    tags
      .filter((tag) => tag !== 'en')
      .filter((tag) => {
        const value = packagingOf(tag)[key];
        return typeof value === 'string' && value.trim() !== '';
      })
      .map((tag) => [xdgLocale(tag), packagingOf(tag)[key]])
      .sort((a, b) => a[0].localeCompare(b[0]));
  const metainfoLines = [`  <summary>${oneLine(packagingOf('en').desktopComment)}</summary>`];
  for (const [loc, value] of langsWith('desktopComment')) {
    metainfoLines.push(`  <summary xml:lang="${loc}">${oneLine(value)}</summary>`);
  }
  metainfoLines.push('', '  <description>');
  for (const key of storeParts) {
    metainfoLines.push(`    <p>${oneLine(packagingOf('en')[key])}</p>`);
    for (const [loc, value] of langsWith(key)) {
      metainfoLines.push(`    <p xml:lang="${loc}">${oneLine(value)}</p>`);
    }
  }
  metainfoLines.push('  </description>');
  const metainfoNext = metainfoCurrent.replace(
    /( *<!-- npm run i18n writes the summary and description below\. -->\n)[\s\S]*?<\/description>\n/,
    `$1${metainfoLines.join('\n')}\n`,
  );
  rawOutputs.push([metainfoPath, metainfoNext]);

  const outputs = [
    [enPath, enUpdated],
    [typesPath, typesText],
    [manifestPath, manifestText],
    [tauriConfPath, tauriConfUpdated],
  ];
  for (const [path, raw] of outputs) {
    // Written exactly as the repository's formatter would leave them.
    const text = await prettier.format(raw, {
      ...(await prettier.resolveConfig(path)),
      filepath: path,
    });
    let current = null;
    try {
      current = readFileSync(path, 'utf8');
    } catch {
      current = null;
    }
    if (current === text) continue;
    if (check) problems.push(`${relative(root, path)} is out of date; run npm run i18n`);
    else writeFileSync(path, text);
  }
  for (const [path, text] of rawOutputs) {
    let current = null;
    try {
      current = readFileSync(path, 'utf8');
    } catch {
      current = null;
    }
    if (current === text) continue;
    if (check) problems.push(`${relative(root, path)} is out of date; run npm run i18n`);
    else {
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, text);
    }
  }

  if (problems.length > 0) {
    console.error(problems.map((p) => `i18n: ${p}`).join('\n'));
    process.exit(1);
  }
  console.log(
    manifest.map((l) => `${l.tag} ${l.name}: ${String(l.translated)}% (${l.dir})`).join('\n'),
  );
}

/** Escapes a string value for an Apple `.strings` file. */
export function escapeAppleString(text) {
  return text
    .replace(/\\/g, '\\\\')
    .replace(/"/g, '\\"')
    .replace(/[\r\n]/g, ' ');
}

/** Escapes text for an XML element's content. */
export function xmlText(text) {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/** Maps a BCP 47 catalog tag to an XDG `.desktop` locale key. */
export function xdgLocale(tag) {
  if (tag === 'zh-Hans') return 'zh_CN';
  if (tag === 'zh-Hant') return 'zh_TW';
  if (tag === 'sr-Latn') return 'sr@latin';
  return tag.replace(/-/g, '_');
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  await main();
}
