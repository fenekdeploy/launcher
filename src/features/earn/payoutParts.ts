// Payouts of the creator program (stage 3): what the window and the cabinet
// work out from the rules and the cabinet.
import type { EarnCabinet, EarnPayout, EarnRules, EarnWithdrawal } from '../../lib/contracts';
import { MICRO } from './money';

/** The least taken out in this coin: its minimum, and the threshold. */
export function leastFor(payout: EarnPayout, rules: EarnRules): number {
  return Math.max(payout.minMicro, rules.thresholdMicro);
}

/** A payout of this cabinet that waits or is being sent. */
export function openPayout(cabinet: EarnCabinet): EarnWithdrawal | undefined {
  return cabinet.payouts.find((p) => p.state === 'waiting' || p.state === 'sending');
}

/**
 * Dollars as the player types them (`25`, `25.5`, `25,50`): whole cents, no signs or
 * spaces inside. null for anything else.
 */
export function parseDollars(text: string): number | null {
  const match = /^(\d{1,8})(?:[.,](\d{1,2}))?$/.exec(text.trim());
  if (match === null) return null;
  const whole = Number(match[1]);
  const cents = Number((match[2] ?? '').padEnd(2, '0'));
  return whole * MICRO + cents * 10_000;
}
