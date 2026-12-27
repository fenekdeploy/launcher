// A video's price level: the multiplier its
// newest counted day was paid at, and what told it.
import type { EarnVideoLevel } from '../../lib/contracts';
import { isolate, numberLocale, strings } from '../../lib/strings';

/** What told a level, read strictly: anything odd gives nothing. */
export interface LevelFrom {
  language: string | null;
  clicks: number;
  installs: number;
  plays: number;
}

const COUNT = /^[0-9]{1,9}$/;
const LANGUAGE = /^[a-z]{2,3}$/;

export function levelFrom(text: string): LevelFrom | null {
  const from: LevelFrom = { language: null, clicks: 0, installs: 0, plays: 0 };
  if (text === '') return from;
  if (text.length > 80) return null;
  const seen = new Set<string>();
  for (const part of text.split(',')) {
    const colon = part.indexOf(':');
    if (colon < 0) return null;
    const key = part.slice(0, colon);
    const value = part.slice(colon + 1);
    if (seen.has(key)) return null;
    seen.add(key);
    if (key === 'language' && LANGUAGE.test(value)) from.language = value;
    else if ((key === 'clicks' || key === 'installs' || key === 'plays') && COUNT.test(value))
      from[key] = Number(value);
    else return null;
  }
  return from;
}

/** A language's name in the interface language, from its code. */
function languageName(code: string): string {
  try {
    return (
      new Intl.DisplayNames([numberLocale()], { type: 'language', fallback: 'code' }).of(code) ??
      code
    );
  } catch {
    return code;
  }
}

/** The level as one line: "Pay rate ×1.4 · language: … · 300 clicks · …". */
export function levelText(level: EarnVideoLevel): string | null {
  const from = levelFrom(level.from);
  if (
    from === null ||
    !Number.isInteger(level.permille) ||
    level.permille < 0 ||
    level.permille > 20_000
  )
    return null;
  const t = strings.earn.videos;
  const times = new Intl.NumberFormat(numberLocale(), { maximumFractionDigits: 2 }).format(
    level.permille / 1000,
  );
  const parts = [t.level({ times: isolate(times) })];
  if (from.language !== null)
    parts.push(t.levelLanguage({ language: languageName(from.language) }));
  if (from.clicks > 0) parts.push(t.levelClicks({ count: from.clicks }));
  if (from.installs > 0) parts.push(t.levelInstalls({ count: from.installs }));
  if (from.plays > 0) parts.push(t.levelPlays({ count: from.plays }));
  if (parts.length === 1) parts.push(t.levelBase);
  return parts.join(' · ');
}
