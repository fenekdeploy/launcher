/**
 * Whether a failure's text is about something of ours, so a report helps: an
 * error from the core, by its text, or an answer that one of our own services broke
 * down. What the player can put right alone (a wrong nick, no internet) is not.
 */
import { shownError } from './shownErrors';
import { strings } from './strings';

export interface ReportTopic {
  /** shared/reviews-categories.json. */
  category: string;
  /** '' or none leaves the form's first subcategory of `category`. */
  subcategory?: string;
  /** Set on an error from the core: the launcher log names it. */
  diagnosticId?: string;
}

/** What our screens say when an update or our own service failed, not Minecraft's. */
function ourFailures(): [string, ReportTopic][] {
  return [
    [strings.updates.errors.signature, { category: 'launcher', subcategory: 'updates' }],
    [strings.updates.errors.install, { category: 'launcher', subcategory: 'updates' }],
    [
      strings.accounts.launcherProblems.server,
      { category: 'accounts', subcategory: 'launcher_account' },
    ],
    [strings.accounts.skins.problems.server, { category: 'skins', subcategory: 'upload' }],
    [strings.worlds.problems.server, { category: 'friends', subcategory: 'worlds_connect' }],
    [strings.friends.problems.server, { category: 'friends', subcategory: 'chat' }],
    [strings.voice.problems.server, { category: 'friends', subcategory: 'chat' }],
    [strings.feed.problems.server, { category: 'feed', subcategory: 'news' }],
    [strings.monitor.problems.server, { category: 'feed', subcategory: 'servers_catalog' }],
  ];
}

/** What to report about a failure of ours that says `text`, whatever its notice's tone. */
export function ourFailure(text: string): ReportTopic | null {
  return ourFailures().find(([said]) => said === text)?.[1] ?? null;
}

/** What to report under `text`, or null when there is nothing of ours in it. */
export function reportOf(text: string): ReportTopic | null {
  return shownError(text) ?? ourFailure(text);
}
