import type { ReviewKind } from '../../lib/contracts';
import type { ReportTopic } from '../../lib/reportable';

/** What a screen knows when it asks for a review. */
export interface ReviewPrefill {
  kind?: ReviewKind;
  category?: string;
  subcategory?: string;
  instanceId?: string | null;
  /** A game run whose files are the logs to attach. */
  runId?: string | null;
  /** The launcher failure the review is about. */
  diagnosticId?: string | null;
  /** The server ad complained about. */
  ad?: number | null;
  /** The monitoring's server complained about. */
  listing?: number | null;
  /** Words to start the review with, so a complaint needs no typing to send. */
  subject?: string;
  message?: string;
  /** Whether the game's logs go along; by default only with a problem. */
  logs?: boolean;
  /**
   * The server's name on a complaint about an ad or a catalog server: the form then asks
   * only what is wrong with it, and `message` goes first, before the player's words.
   */
  complaint?: string;
}

const EVENT = 'launcher:open-review';

/** Opens the review screen from anywhere, with what the caller knows. */
export function openReview(prefill: ReviewPrefill = {}): void {
  window.dispatchEvent(new CustomEvent<ReviewPrefill>(EVENT, { detail: prefill }));
}

/** Opens the review form about a failure, with its diagnostic ID and the logs. */
export function reportShown({ category, subcategory = '', diagnosticId }: ReportTopic): void {
  openReview({
    kind: 'bug',
    category,
    ...(subcategory === '' ? {} : { subcategory }),
    ...(diagnosticId === undefined ? {} : { diagnosticId }),
    logs: true,
  });
}

/** Calls `handler` whenever a screen asks for a review; returns the unsubscribe. */
export function onOpenReview(handler: (prefill: ReviewPrefill) => void): () => void {
  const listener = (event: Event) => {
    handler((event as CustomEvent<ReviewPrefill>).detail);
  };
  window.addEventListener(EVENT, listener);
  return () => {
    window.removeEventListener(EVENT, listener);
  };
}
