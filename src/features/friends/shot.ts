import type { ChatMessage, ShotProblem } from '../../lib/contracts';
import { strings } from '../../lib/strings';

/** What a screenshot's message says that the chat shows: its size and sides. */
export interface ShotFacts {
  size: number;
  width: number;
  height: number;
}

/** The core's limits (src-tauri/src/shots): 16 MiB and 2560 pixels a side. */
const MAX_BYTES = 16 * 1024 * 1024;
const MAX_SIDE = 2560;

const whole = (value: unknown, max: number): value is number =>
  typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= max;

/**
 * A screenshot's facts from its message, or null when the message is not one or its
 * body is not what the friends service writes: then the chat shows nothing of it as a
 * picture. Only numbers are taken; the hash and tunnel key stay with the core.
 */
export function shotFacts(message: ChatMessage): ShotFacts | null {
  if (message.kind !== 'shot' || message.body.length > 1000) return null;
  let body: unknown;
  try {
    body = JSON.parse(message.body);
  } catch {
    return null;
  }
  if (typeof body !== 'object' || body === null) return null;
  const { size, width, height } = body as Record<string, unknown>;
  if (!whole(size, MAX_BYTES) || !whole(width, MAX_SIDE) || !whole(height, MAX_SIDE)) {
    return null;
  }
  return { size, width, height };
}

/** What the player reads for a ShotProblem. */
export function shotProblemText(problem: ShotProblem): string {
  return strings.friends.shot.problems[problem];
}
