import type {
  FeedVideo,
  InstanceSummary,
  NoteCard,
  OurAction,
  OurCard,
  OurSystem,
} from '../../lib/contracts';
import { idStore } from './hiddenEvents';

/** The launcher's own name as the source of our cards: a brand, the same in every language. */
export const OUR_SOURCE = 'Fenek';

const DAY_MS = 24 * 3600 * 1000;
/** A player is no longer new this long after the launcher first started. */
export const NEW_FOR_MS = 7 * DAY_MS;

/** Our ids as the feed writes them (`l-` and the panel's id). */
const OUR_ID = /^l-[A-Za-z0-9._-]{1,64}$/;
/** Our cards the player hid with ⋯ → Hide. */
const hidden = idStore('feed.hiddenNews', OUR_ID);
/** Our articles that opened by themselves once (`openOnce`). */
const opened = idStore('feed.openedNews', OUR_ID);
/** When this computer first showed the feed (milliseconds), kept in browser storage. */
const FIRST_SEEN = 'feed.firstSeen';

export const isNewsHidden = (id: string) => hidden.has(id);
export const hideNews = (id: string) => {
  hidden.add(id);
};
export const wasOpened = (id: string) => opened.has(id);
export const markOpened = (id: string) => {
  opened.add(id);
};

/** For tests: nothing hidden, opened or seen. */
export function forgetOurs() {
  hidden.forget();
  opened.forget();
  try {
    localStorage.removeItem(FIRST_SEEN);
  } catch {
    // Nothing kept.
  }
}

/** When the feed was first shown on this computer; remembered now when it never was. */
export function firstSeen(now: number): number {
  try {
    const kept = Number(localStorage.getItem(FIRST_SEEN));
    if (Number.isFinite(kept) && kept > 0 && kept <= now) return kept;
    localStorage.setItem(FIRST_SEEN, String(now));
  } catch {
    // Not kept: counted from now.
  }
  return now;
}

/**
 * The launcher's first start, as near as it is known: it keeps no such date, so the older of
 * the oldest installation's and the first time this computer showed the feed.
 */
export function firstStart(instances: readonly InstanceSummary[], now: number): number {
  return instances.reduce((first, instance) => {
    const made = Date.parse(instance.createdAt);
    return Number.isFinite(made) && made < first ? made : first;
  }, firstSeen(now));
}

/** What our cards' conditions are checked against, on this computer. */
export interface OurPlace {
  /** This system; null while it is not known (a card for some systems waits). */
  system: OurSystem | null;
  /** An installation with ray tracing is there. */
  rtx: boolean;
  /** The launcher first started more than a week ago. */
  oldPlayer: boolean;
  /** No launcher account is signed in. */
  signedOut: boolean;
}

export function ourPlace(
  instances: readonly InstanceSummary[],
  system: OurSystem | null,
  signedIn: boolean,
  now: number,
): OurPlace {
  return {
    system,
    rtx: instances.some((instance) => instance.rtx != null),
    oldPlayer: now - firstStart(instances, now) > NEW_FOR_MS,
    signedOut: !signedIn,
  };
}

/** Whether one of our cards shows here: its systems, its condition, not hidden. */
export function ourShown(card: OurCard, place: OurPlace): boolean {
  if (card.systems.length > 0 && (place.system === null || !card.systems.includes(place.system)))
    return false;
  if (card.unless !== null && place[card.unless]) return false;
  return !isNewsHidden(card.id);
}

/** Our article as a note card, for its tile and the note panel. */
export function ourNote(card: OurCard): NoteCard {
  return {
    id: card.id,
    title: card.title,
    date: card.date,
    summary: card.text,
    translated: false,
    translation: null,
    version: null,
    kind: null,
    image: card.picture,
    imageWidth: card.pictureWidth,
    imageHeight: card.pictureHeight,
    url: null,
  };
}

/** Our video as a video card, its preview the feed's own. */
export function ourVideo(card: OurCard): FeedVideo | null {
  if (card.video === null) return null;
  return {
    id: card.video,
    channelId: '',
    channel: OUR_SOURCE,
    title: card.title,
    date: card.date,
    short: false,
    image: card.image,
    imageTall: null,
    avatar: null,
    duration: null,
  };
}

/** Whether a note or card is one of ours. */
export const isOurs = (id: string) => id.startsWith('l-');

/**
 * The site a link of ours goes to, as its address names it: the ASCII host (an
 * international one stays `xn--…`, never shown decoded). Null for anything but https.
 */
export function domainOf(url: string): string | null {
  try {
    const parsed = new URL(url);
    return parsed.protocol === 'https:' && parsed.hostname !== '' ? parsed.hostname : null;
  } catch {
    return null;
  }
}

/** This system as our cards name them, from the core's `os`; null for any other. */
export function systemOf(os: string): OurSystem | null {
  return os === 'windows' || os === 'macos' || os === 'linux' || os === 'android' ? os : null;
}

/** A video of our article, to play and remember as watched like the feed's. */
export function ourVideoOf(id: string): FeedVideo {
  return {
    id,
    channelId: '',
    channel: OUR_SOURCE,
    title: '',
    date: '',
    short: false,
    image: `yt/${id}.jpg`,
    imageTall: null,
    avatar: null,
    duration: null,
  };
}

/** The site a link action goes to, else null. */
export function siteOf(action: OurAction | null): string | null {
  return action?.kind === 'link' ? domainOf(action.url) : null;
}
