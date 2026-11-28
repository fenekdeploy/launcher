// Money of the creator program: US dollars, kept in whole micro-dollars.
import { numberLocale } from '../../lib/strings';

export const MICRO = 1_000_000;

/**
 * Dollars for people to read, in the interface's language: cents, cut down
 * rather than rounded up, so a balance never shows more than it holds. A price
 * keeps its finer digits ($0.125).
 */
export function usd(micro: number, { price = false }: { price?: boolean } = {}): string {
  const cents = Math.trunc(micro / 10_000);
  const value = price ? micro / MICRO : cents / 100;
  return new Intl.NumberFormat(numberLocale(), {
    style: 'currency',
    currency: 'USD',
    // "$", not "US$": the program counts in dollars only.
    currencyDisplay: 'narrowSymbol',
    minimumFractionDigits: 2,
    maximumFractionDigits: price ? 6 : 2,
  }).format(value);
}

/** What `views` views earn at `ratePer1000Micro`, in micro-dollars. */
export function earned(views: number, ratePer1000Micro: number): number {
  return Math.floor((views * ratePer1000Micro) / 1000);
}

/** A whole number in the interface's language ("20 000"). */
export function count(value: number): string {
  return new Intl.NumberFormat(numberLocale()).format(value);
}
