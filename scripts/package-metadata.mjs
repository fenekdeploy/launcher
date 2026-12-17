#!/usr/bin/env node
// Writes release metadata next to built packages:
// SHA256SUMS and build-info.json with app version, commit, target, toolchain
// versions and signing status. Usage:
//   node scripts/package-metadata.mjs --target <name> --out <dir> --signing <status> <file>...
//   node scripts/package-metadata.mjs --update <dir> --signing <status>
// after the signing job replaced the packages in <dir>: their sizes and hashes
//     and the signing status anew, the rest of build-info.json as the build wrote it.
// Only hashes and describes files; it never uploads or publishes anything.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';

function parseArgs(argv) {
  const options = { files: [] };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--target' || arg === '--out' || arg === '--signing' || arg === '--update') {
      options[arg.slice(2)] = argv[(i += 1)];
    } else {
      options.files.push(arg);
    }
  }
  const update = options.update && options.signing && !options.target && !options.out;
  const build = options.target && options.out && options.signing && options.files.length > 0;
  if (!(update && options.files.length === 0) && !(build && !options.update)) {
    throw new Error(
      'usage: package-metadata.mjs --target <name> --out <dir> --signing <status> <file>... | --update <dir> --signing <status>',
    );
  }
  return options;
}

function run(command, args) {
  try {
    return execFileSync(command, args, { encoding: 'utf8' }).trim().split('\n')[0];
  } catch {
    return null;
  }
}

function sha256(path) {
  return createHash('sha256').update(readFileSync(path)).digest('hex');
}

function writeSums(dir, artifacts) {
  writeFileSync(join(dir, 'SHA256SUMS'), artifacts.map((a) => `${a.sha256}  ${a.file}\n`).join(''));
  for (const artifact of artifacts) {
    console.log(`${artifact.sha256}  ${artifact.file}  (${artifact.bytes} bytes)`);
  }
}

const options = parseArgs(process.argv.slice(2));
if (options.update) {
  const path = join(options.update, 'build-info.json');
  const info = JSON.parse(readFileSync(path, 'utf8'));
  if (!Array.isArray(info.artifacts) || info.artifacts.length === 0) {
    throw new Error(`${path} lists no packages`);
  }
  info.signing = options.signing;
  info.artifacts = info.artifacts.map(({ file }) => {
    // Only the plain file names the build wrote, never a path out of the folder.
    if (typeof file !== 'string' || !/^[\w.+-]{1,200}$/.test(file)) {
      throw new Error(`${path} names a package badly`);
    }
    const target = join(options.update, file);
    return { file, bytes: statSync(target).size, sha256: sha256(target) };
  });
  writeFileSync(path, `${JSON.stringify(info, null, 2)}\n`);
  writeSums(options.update, info.artifacts);
  process.exit(0);
}
/**
 * A bundle's file name as it is published. Bundles take the product name, "Fenek Launcher";
 * addresses get no space. Tauri names the .rpm "<product>-<version>-<release>.<arch>.rpm", and
 * software centres that open a downloaded file (KDE Discover) show its name up to the first
 * dot, which there was "Fenek-Launcher-1": a dot before the version leaves "Fenek-Launcher".
 */
function artifactName(file) {
  const name = file.replaceAll(' ', '-');
  return name.endsWith('.rpm') && name.startsWith('Fenek-Launcher-')
    ? `Fenek-Launcher.${name.slice('Fenek-Launcher-'.length)}`
    : name;
}

const root = new URL('..', import.meta.url);
const tauriConfig = JSON.parse(readFileSync(new URL('src-tauri/tauri.conf.json', root), 'utf8'));
const appVersion =
  tauriConfig.version ?? JSON.parse(readFileSync(new URL('package.json', root), 'utf8')).version;
const tauriCli = JSON.parse(
  readFileSync(new URL('node_modules/@tauri-apps/cli/package.json', root), 'utf8'),
).version;

mkdirSync(options.out, { recursive: true });
const artifacts = options.files.map((file) => {
  const name = artifactName(basename(file));
  const target = join(options.out, name);
  copyFileSync(file, target);
  return { file: name, bytes: statSync(target).size, sha256: sha256(target) };
});

const info = {
  product: tauriConfig.productName,
  identifier: tauriConfig.identifier,
  appVersion,
  commit: process.env.GITHUB_SHA ?? run('git', ['rev-parse', 'HEAD']),
  // Local builds from uncommitted changes are marked; CI builds a clean checkout.
  dirtyWorkingTree: process.env.GITHUB_SHA ? false : run('git', ['status', '--porcelain']) !== '',
  target: options.target,
  builtAt: new Date().toISOString(),
  signing: options.signing,
  microsoftClientIdConfigured: (process.env.LAUNCHER_MSA_CLIENT_ID ?? '').trim().length > 0,
  toolchain: {
    rustc: run('rustc', ['--version']),
    cargo: run('cargo', ['--version']),
    node: process.version,
    tauriCli,
    glibc: process.platform === 'linux' ? run('ldd', ['--version']) : null,
  },
  ci: process.env.GITHUB_RUN_ID
    ? { runId: process.env.GITHUB_RUN_ID, runner: process.env.RUNNER_OS ?? null }
    : null,
  artifacts,
};

writeFileSync(join(options.out, 'build-info.json'), `${JSON.stringify(info, null, 2)}\n`);
writeSums(options.out, artifacts);
