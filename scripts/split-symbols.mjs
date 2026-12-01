#!/usr/bin/env node
// Keeps the launcher's debug information apart from what players get (stage 3).
// Tauri runs it after the Rust build and
// before it makes the packages (beforeBundleCommand). It does nothing unless the
// Package workflow set LAUNCHER_SYMBOLS (the folder that receives the symbols) and
// LAUNCHER_SYMBOLS_FROM (the Rust build's release folder), with the release profile's
// debug set to line-tables-only and strip to none.
//
// - Linux: objcopy copies the debug information of the program (fenek-launcher) into
//   rust/launcher.debug, then strips it as `strip = true` would.
// - macOS: dsymutil gathers the debug information from the objects the launcher's debug
//   map names (split-debuginfo = unpacked, which keeps them in the build folder) into a
//   dSYM, whose DWARF goes to rust/launcher.dwarf; then strip takes the debug and local
//   symbols out of the launcher. (With packed, rustc on the Mac runners left no dSYM.)
// - Windows: the launcher and its PDB go to rust/; the launcher has no debug
//   information of its own to strip.
//
// rust/symbols.json names the file and its format for the crash service. A missing
// piece stops the build: a package must not go out without its symbols kept.
import { execFileSync, spawnSync } from 'node:child_process';
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { join } from 'node:path';

const to = process.env.LAUNCHER_SYMBOLS;
const from = process.env.LAUNCHER_SYMBOLS_FROM;
if (!to || !from) process.exit(0);

function fail(message) {
  console.error(`split-symbols: ${message}`);
  process.exit(1);
}

function need(path, what) {
  if (!existsSync(path) || statSync(path).size === 0) fail(`no ${what} (${path})`);
}

function run(command, args) {
  execFileSync(command, args, { stdio: ['ignore', 'pipe', 'inherit'] });
}

const rust = join(to, 'rust');
rmSync(rust, { recursive: true, force: true });
mkdirSync(rust, { recursive: true });

let symbols;
if (process.platform === 'win32') {
  const exe = join(from, 'launcher.exe');
  const pdb = join(from, 'launcher.pdb');
  need(exe, 'launcher');
  need(pdb, 'PDB: is debug on in the release profile?');
  copyFileSync(exe, join(rust, 'launcher.exe'));
  copyFileSync(pdb, join(rust, 'launcher.pdb'));
  symbols = { format: 'pe', object: 'launcher.exe' };
} else if (process.platform === 'darwin') {
  const exe = join(from, 'launcher');
  const dsym = join(from, 'launcher.dSYM');
  const dwarf = join(dsym, 'Contents', 'Resources', 'DWARF', 'launcher');
  need(exe, 'launcher');
  // Made afresh: one left in the shared build folder may be an older launcher's.
  rmSync(dsym, { recursive: true, force: true });
  const made = spawnSync('dsymutil', [exe, '-o', dsym], { encoding: 'utf8' });
  const said = `${made.stdout ?? ''}${made.stderr ?? ''}`.split('\n');
  // The C objects rustc took out of libraries (blake3, aws-lc, …) for the link sat in
  // a folder of its own that is gone by now: only their line tables are lost.
  const gone = (line) => /unable to open object file/i.test(line) && /\/rustc[^/]*\//.test(line);
  const missing = said.filter((l) => /unable to open object file|no debug symbols/i.test(l));
  const ours = missing.filter((l) => !gone(l));
  if (made.status !== 0 || ours.length > 0) {
    console.error((ours.length > 0 ? ours : said).slice(0, 20).join('\n'));
    fail('dsymutil made no whole dSYM: is debug on and split-debuginfo unpacked?');
  }
  if (missing.length > 0) {
    console.log(`split-symbols: ${missing.length} library C objects without line tables`);
  }
  need(dwarf, 'dSYM from dsymutil');
  // The launcher's own line tables run to many megabytes; a few kilobytes are a dSYM
  // of nothing.
  if (statSync(dwarf).size < 1 << 20) fail('the dSYM holds almost nothing');
  copyFileSync(dwarf, join(rust, 'launcher.dwarf'));
  run('strip', ['-S', '-x', exe]);
  symbols = { format: 'macho', object: 'launcher.dwarf' };
} else if (process.platform === 'linux') {
  // Tauri renames the build to the Linux program's name before this runs.
  const linux = JSON.parse(
    readFileSync(new URL('../src-tauri/tauri.linux.conf.json', import.meta.url), 'utf8'),
  );
  const exe = join(from, linux.mainBinaryName);
  const debug = join(rust, 'launcher.debug');
  need(exe, 'launcher');
  const sections = execFileSync('readelf', ['-S', '--wide', exe], { encoding: 'utf8' });
  if (!sections.includes('.debug_line')) {
    fail('the launcher has no line tables: is debug on in the release profile?');
  }
  run('objcopy', ['--only-keep-debug', exe, debug]);
  run('objcopy', ['--strip-all', exe]);
  symbols = { format: 'elf', object: 'launcher.debug' };
} else {
  fail(`no way to keep symbols on ${process.platform}`);
}

writeFileSync(join(rust, 'symbols.json'), `${JSON.stringify(symbols)}\n`);
const bytes = statSync(join(rust, symbols.object)).size;
console.log(`split-symbols: kept ${symbols.format} symbols, ${Math.round(bytes / 1048576)} MB`);
