// The screens of the main window and where each one is reached from.
//
// A new top-level screen is a new `View`, a place in `rowViews` or in
// `menuEntries`, and a text in `strings.nav`. A start view the interface does
// not have yet opens Installations.
import type { IconName } from '../components/Icon';
import { lookup } from '../features/accounts/players';
import type { AppSnapshot, RememberedView, SettingsView } from '../lib/contracts';
import { crashToShow } from './crashLanding';

/** Screens of the main window. */
export type View =
  | 'feed'
  | 'home'
  | 'mods'
  | 'worlds'
  | 'servers'
  | 'skins'
  | 'account'
  | 'settings'
  | 'backups'
  | 'screenshots'
  | 'themes'
  | 'diagnostics'
  | 'reviews'
  | 'about'
  // The creator program: its own card above Friends, not in the row.
  | 'earn';

/**
 * Tabs in the row, in order: the servers first and the feed under
 * them, the mods catalog after Installations, then worlds with
 * friends and the launcher account's skin and cape.
 */
export const rowViews: readonly View[] = [
  'servers',
  'feed',
  'home',
  'mods',
  'worlds',
  'skins',
  'settings',
];

/** Screens in the rail's lower group, under Friends: Accounts. */
export const toolViews: readonly View[] = ['account'];

/** Whether a screen can be opened with these settings: the feed only while it is on. */
export function viewShown(view: View, settings: SettingsView | undefined): boolean {
  return view !== 'feed' || settings?.feed.enabled !== false;
}

/** An entry of the More menu: a screen, a separator, or the console window. */
export type MenuEntry = View | 'separator' | 'console';

/** The More menu, in order. */
export const menuEntries: readonly MenuEntry[] = [
  'backups',
  'screenshots',
  // The launcher's colours.
  'themes',
  'separator',
  'diagnostics',
  'console',
  'separator',
  // Leave a review.
  'reviews',
  'about',
];

function isMenuView(entry: MenuEntry): entry is View {
  return entry !== 'separator' && entry !== 'console';
}

/** Screens reached from the More menu. */
export const menuViews: readonly View[] = menuEntries.filter(isMenuView);

/** The icon of each screen and of the console window: the rail and the command palette. */
export const VIEW_ICONS: Readonly<Record<View | 'console', IconName>> = {
  feed: 'feed',
  home: 'home',
  mods: 'mods',
  worlds: 'worlds',
  servers: 'server',
  skins: 'skins',
  account: 'account',
  settings: 'settings',
  backups: 'db',
  screenshots: 'image',
  themes: 'palette',
  diagnostics: 'stethoscope',
  reviews: 'comment',
  about: 'info',
  earn: 'coins',
  console: 'console',
};

const views: readonly View[] = [...rowViews, ...toolViews, ...menuViews];

/** Start screens that can be remembered for "Last opened"; never menu screens or Settings. */
const remembered: readonly RememberedView[] = ['feed', 'home', 'mods', 'skins', 'account'];

/** `view` as a remembered start screen, or null when it is not one. */
export function rememberedView(view: View): RememberedView | null {
  return remembered.find((item) => item === view) ?? null;
}

/**
 * The screen opened at start: Installations while a game or an install runs,
 * Accounts while nobody is set to play (the player sets their own name first),
 *otherwise the chosen start screen (or the last one opened). A screen this
 * version does not have yet, the feed while it is off, or a value the core did
 * not send, opens Installations.
 */
export function startViewOf(snapshot: AppSnapshot): View {
  if (snapshot.activeOperation !== null || snapshot.currentRun !== null) return 'home';
  // A crash not seen yet opens its installation, where the crash card is.
  if (crashToShow(snapshot) !== null) return 'home';
  const { account } = snapshot;
  if (lookup(account, account.defaultProfile) === null) return 'account';
  const { startView, lastView } = snapshot.settings;
  const wanted: string | undefined = startView === 'last' ? lastView : startView;
  const view = views.find((item) => item === wanted);
  return view !== undefined && rememberedView(view) !== null && viewShown(view, snapshot.settings)
    ? view
    : 'home';
}
