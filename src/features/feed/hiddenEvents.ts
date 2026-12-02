import { idStore } from '../../lib/idStore';

export { idStore };

/** An id as the feed's editorial writes them. The side panel still lists hidden events. */
const events = idStore('feed.hiddenEvents', /^[A-Za-z0-9._-]{1,64}$/);

export function isEventHidden(id: string): boolean {
  return events.has(id);
}

export function hideEvent(id: string) {
  events.add(id);
}

/** For tests: none hidden. */
export function forgetHiddenEvents() {
  events.forget();
}
