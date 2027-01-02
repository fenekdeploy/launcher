/**
 * Errors from the core the window has shown, by their text, so a danger notice
 * that shows one can offer "Report the error" with its diagnostic ID:
 * the launcher log holds that ID with the error's text and details.
 */

/** What a report about a shown error starts with. */
export interface ShownError {
  diagnosticId: string;
  /** The review category the failed command belongs to. */
  category: string;
  /** Its subcategory, or '' when the command does not tell. */
  subcategory: string;
  code?: string;
}

/** Shown errors remembered, newest last. */
const MAX_REMEMBERED = 50;
/** An error shown longer ago is not offered any more. */
const KEEP_MS = 60 * 60 * 1000;

const byText = new Map<string, ShownError & { at: number }>();
const commandOf = new Map<string, string>();

/** The review category of a command (shared/reviews-categories.json). */
export function categoryOf(command: string | undefined): string {
  if (command === undefined) return 'launcher';
  const rules: [RegExp, string][] = [
    // By the command's own area first: `mods_install` is about mods.
    [/^(launch|stop_run|quick_play|play_)/, 'launch'],
    [/^(mods_|pack_|catalog_|share_code)/, 'mods'],
    [/^(skins|cape)/, 'skins'],
    [/^(friends|world|room|voice|tunnel|invite)/, 'friends'],
    [/^(feed|servers|monitor)/, 'feed'],
    [/(sign|account|login|microsoft|notoken|profile)/, 'accounts'],
    [/(install|repair|verify|create_instance|java|loader|backup)/, 'install'],
  ];
  return rules.find(([rule]) => rule.test(command))?.[1] ?? 'launcher';
}

/**
 * The review subcategory of a command, or '' when it does not tell. Without one the form
 * takes the category's first, and a failed world import (`worlds_import`) went in as a
 * chat problem.
 */
export function subcategoryOf(command: string | undefined): string {
  if (command === undefined || categoryOf(command) !== 'friends') return '';
  if (/^(room|tunnel|invite)/.test(command)) return 'worlds_connect';
  if (/^world/.test(command)) return 'worlds_play';
  return 'chat';
}

/** The command a failure came from, as the IPC wrapper saw it. */
export function noteCommand(diagnosticId: string, command: string): void {
  commandOf.set(diagnosticId, command);
  while (commandOf.size > MAX_REMEMBERED) {
    const oldest = commandOf.keys().next().value;
    if (oldest === undefined) break;
    commandOf.delete(oldest);
  }
}

/** Whether the launcher knows that there is no internet. */
let offline = false;

export function noteOffline(now: boolean): void {
  offline = now;
}

export function isOffline(): boolean {
  return offline;
}

/** A request that failed because there is no internet: nothing of ours to report. */
export function failedOffline(code: string | undefined): boolean {
  return offline && code === 'NETWORK_ERROR';
}

/** A core error shown with `text`. */
export function rememberShown(text: string, diagnosticId: string, code?: string): void {
  if (text === '' || diagnosticId === '') return;
  byText.delete(text);
  byText.set(text, {
    diagnosticId,
    category: categoryOf(commandOf.get(diagnosticId)),
    subcategory: subcategoryOf(commandOf.get(diagnosticId)),
    ...(code === undefined ? {} : { code }),
    at: Date.now(),
  });
  while (byText.size > MAX_REMEMBERED) {
    const oldest = byText.keys().next().value;
    if (oldest === undefined) break;
    byText.delete(oldest);
  }
}

/**
 * `text` is shown again for a failure there is nothing to report about: what was behind
 * the same text before is not offered under it.
 */
export function forgetText(text: string): void {
  byText.delete(text);
}

/** The shown error behind `text`, while it is recent. */
export function shownError(text: string, now = Date.now()): ShownError | null {
  const found = byText.get(text);
  if (found === undefined || now - found.at > KEEP_MS) return null;
  return {
    diagnosticId: found.diagnosticId,
    category: found.category,
    subcategory: found.subcategory,
    ...(found.code === undefined ? {} : { code: found.code }),
  };
}

/** Forgets everything (tests). */
export function forgetShown(): void {
  byText.clear();
  commandOf.clear();
  offline = false;
}
