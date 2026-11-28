import type { ChatMessage, VoiceProblem } from '../../lib/contracts';
import { strings } from '../../lib/strings';

const t = strings.voice;

/** "45 s", "12 min" or "1 h 5 min". */
export function durationText(seconds: number): string {
  if (seconds < 60) return t.seconds({ count: Math.max(1, seconds) });
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return t.minutes({ count: minutes });
  return t.hours({ hours: Math.floor(minutes / 60), minutes: minutes % 60 });
}

/**
 * What a call's line in a chat says: "Missed call", "No answer" to the one who
 * called, or "Call, 12 min"; null for a line this launcher cannot read. The friends
 * server writes it as by whoever called.
 */
export function callLineText(
  message: Pick<ChatMessage, 'body' | 'sender'>,
  me: string | undefined,
): string | null {
  if (message.body === 'missed') return message.sender === me ? t.noAnswer : t.missed;
  if (/^\d{1,9}$/.test(message.body)) {
    return t.talked({ duration: durationText(Number(message.body)) });
  }
  return null;
}

export function voiceProblemText(problem: VoiceProblem): string {
  return t.problems[problem];
}
