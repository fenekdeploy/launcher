/// <reference types="vitest/config" />
import { copyFileSync, mkdirSync, rmSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';

// Where the Package workflow keeps a build's symbols and source maps (stage 3);
// unset elsewhere.
const symbols = process.env.LAUNCHER_SYMBOLS;
const debug = process.env.TAURI_ENV_DEBUG === 'true';
// The code of the Android page reaches back to the WebView of Android 8 phones that never
// updated it (Firebase Test Lab's Pixel 3 on Android 9 left the page white on `??`, its
// WebView older than Chrome 80); syntax is lowered only, the styles keep their own target.
const ANDROID_CODE = 'chrome64';

/** Moves the hidden source maps out of `dist` before Tauri builds it into the
 *  launcher: players get no maps, the crash service reads them from the kept ones. */
function keepMapsApart(to: string): Plugin {
  return {
    name: 'keep-maps-apart',
    apply: 'build',
    writeBundle(options, bundle) {
      const out = options.dir ?? 'dist';
      const web = join(to, 'web');
      rmSync(web, { recursive: true, force: true });
      for (const name of Object.keys(bundle)) {
        if (!name.endsWith('.map')) continue;
        mkdirSync(dirname(join(web, name)), { recursive: true });
        copyFileSync(join(out, name), join(web, name));
        rmSync(join(out, name));
      }
    },
  };
}

// Tauri expects a fixed dev-server port and must fail instead of picking another one.
const devPort = 1420;
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react(), ...(symbols && !debug ? [keepMapsApart(symbols)] : [])],
  clearScreen: false,
  server: {
    port: devPort,
    strictPort: true,
    host: host ?? 'localhost',
    ws: host ? { protocol: 'ws', host, port: devPort + 1 } : undefined,
    watch: {
      // The Rust side has its own watcher in `tauri dev`.
      ignored: ['**/src-tauri/**'],
    },
  },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    // Matches the oldest webviews Tauri 2 supports on each platform. Android's is
    // Chromium: for Safari 13 the CSS lowers logical sides (`inset-inline-start`) into
    // `:lang(…)` lists of right-to-left tags, which an older Android WebView drops whole, so marks and
    // menus lost their side there.
    target:
      process.env.TAURI_ENV_PLATFORM === 'windows'
        ? 'chrome105'
        : process.env.TAURI_ENV_PLATFORM === 'android'
          ? ANDROID_CODE
          : 'safari13',
    // Android's styles stay at chrome87 whatever the code's target, so a newer phone gets
    // the same styles byte for byte.
    cssTarget:
      process.env.TAURI_ENV_PLATFORM === 'windows'
        ? 'chrome105'
        : process.env.TAURI_ENV_PLATFORM === 'android'
          ? 'chrome87'
          : 'safari13',
    // A debug build points at its maps; a Package build keeps hidden ones apart.
    sourcemap: debug ? true : symbols ? 'hidden' : false,
    minify: !debug,
  },
  test: {
    environment: 'jsdom',
    globals: true,
    setupFiles: ['./src/test/setup.ts'],
    include: [
      'src/**/*.test.{ts,tsx}',
      'admin/src/**/*.test.{ts,tsx}',
      'site/src/**/*.test.{ts,tsx}',
      'site/demo/**/*.test.{ts,tsx}',
    ],
    css: { modules: { classNameStrategy: 'non-scoped' } },
    restoreMocks: true,
    // CI shares its machines with other jobs: a test that takes 1 s
    // here took over 5 s there. Give each test and each findBy/waitFor more room on CI.
    testTimeout: process.env.CI ? 30_000 : 5_000,
    // The on-disk module cache keeps old `import.meta.glob` results, so a newly
    // added language catalog would stay invisible to tests.
    fsModuleCache: false,
  },
});
