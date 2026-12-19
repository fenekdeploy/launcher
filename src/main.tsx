// First of all: what an old Android WebView lacks (before any other module runs).
import './lib/oldWebView';
import { StrictMode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
// Concept A's fonts ship with the launcher: the CSP allows fonts only from the app (font-src 'self').
import './styles/fonts.css';
import './styles/tokens.css';
import './styles/global.css';
import { loadLanguage, setLanguage, storedLanguage, strings } from './lib/strings';
import { reportFrontendError } from './lib/ipc';
import { applyTheme, storedTheme } from './lib/theme';
import { onPhone } from './features/instances/onPhone';
import { showAppearance, storedAppearance } from './features/themes/apply';

// Errors in the window's code are kept in the launcher's records.
window.addEventListener('error', (event) => {
  const error: unknown = event.error;
  void reportFrontendError(
    event.message || String(error),
    error instanceof Error ? error.stack : undefined,
  );
});
window.addEventListener('unhandledrejection', (event) => {
  const reason: unknown = event.reason;
  void reportFrontendError(
    reason instanceof Error ? reason.message : `Unhandled rejection: ${String(reason)}`,
    reason instanceof Error ? reason.stack : undefined,
  );
});

// The core takes what is dropped on the window. Should the page still get a
// drop, the file must not open in the window.
for (const type of ['dragover', 'drop'] as const) {
  window.addEventListener(type, (event) => {
    if (!event.defaultPrevented && event.dataTransfer?.types.includes('Files')) {
      event.preventDefault();
      event.dataTransfer.dropEffect = 'none';
    }
  });
}

const container = document.getElementById('root');
if (!container) {
  throw new Error('Root element #root is missing from index.html');
}

/** The window's React root, once drawn. */
let root: Root | null = null;

/** Both windows load this bundle; the console window has its own label. */
function windowLabel(): string {
  try {
    return getCurrentWebviewWindow().label;
  } catch {
    return 'main';
  }
}

// Each window loads only its own code: the main window never needs the
// console's, the console window never the rest of the launcher's.
async function windowContent(anyway = false) {
  if (windowLabel() === 'console') {
    const { ConsoleApp } = await import('./features/console/ConsoleApp');
    return <ConsoleApp />;
  }
  // A Mac whose Safari is too old for the screens gets one window that asks to update
  // it; "Open anyway" draws the launcher as it can.
  const { safariTooOld, openedAnyway } = await import('./features/oldSafari/check');
  if (!anyway && safariTooOld() && !openedAnyway()) {
    const { OldSafari } = await import('./features/oldSafari/OldSafari');
    return (
      <OldSafari
        onAnyway={() => {
          // Drawn in place, not by a reload: without storage a reload would ask again.
          void windowContent(true).then((content) => {
            root?.render(<StrictMode>{content}</StrictMode>);
          });
        }}
      />
    );
  }
  const [{ App }, { ErrorBoundary }, { startAliveSignal }] = await Promise.all([
    import('./app/App'),
    import('./features/reports/ErrorBoundary'),
    import('./lib/alive'),
  ]);
  // A main window that freezes is noticed and reloaded by the core.
  startAliveSignal();
  // Debug builds on Firebase Test Lab's phones play the real game once.
  if (onPhone()) void import('./app/labPlay').then(({ labPlay }) => labPlay());
  // An error in drawing the window shows a notice, never an empty window.
  return (
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  );
}

// A phone: the styles under `:root[data-android]` make the screens compact.
if (onPhone()) document.documentElement.dataset.android = '';

// The last chosen theme and language until the core's settings arrive; the
// console window, which never gets settings, keeps following them (ConsoleApp).
applyTheme(storedTheme());
showAppearance(storedAppearance());
/** Asks for the fonts of the language's own letters (another alphabet's part of the
 *  interface's fonts) now, while the window's code loads, so the first screen is drawn in
 *  them instead of being drawn again when they come. The Latin ones are asked for by the
 *  page itself (vite.config.ts). */
function loadLetters(): void {
  // An old Android WebView may lack the font loading API.
  if (!('fonts' in document)) return;
  const family = getComputedStyle(document.documentElement).getPropertyValue('--font-sans');
  const sample = Object.values(strings.nav)
    .filter((text): text is string => typeof text === 'string')
    .join(' ');
  if (family.trim() === '' || sample === '') return;
  for (const weight of ['400', '500', '600', '700']) {
    document.fonts.load(`${weight} 16px ${family}`, sample).catch(() => undefined);
  }
}

void loadLanguage(storedLanguage())
  .then(setLanguage, () => {
    setLanguage('en');
  })
  .then(() => {
    loadLetters();
    return windowContent();
  })
  .then((content) => {
    root = createRoot(container);
    root.render(<StrictMode>{content}</StrictMode>);
  });
