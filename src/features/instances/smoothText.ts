import type { FrameSample } from '../../lib/contracts';
import { numberLocale, strings } from '../../lib/strings';

const t = strings.smooth;

/** An options.txt value without its quotes. */
export function bare(value: string): string {
  return value.length >= 2 && value.startsWith('"') && value.endsWith('"')
    ? value.slice(1, -1)
    : value;
}

/** Stutters a minute, to one decimal below ten. */
export function perMinute(sample: FrameSample): number {
  const minutes = Math.max(sample.seconds / 60, 1);
  const rate = sample.stutters / minutes;
  return rate >= 10 ? Math.round(rate) : Math.round(rate * 10) / 10;
}

/** "Smoother almost 4 times", "1.5 times", or none when it is not clearly faster. */
export function smootherLine(before: FrameSample, after: FrameSample): string | null {
  if (before.fps <= 0) return null;
  const times = after.fps / before.fps;
  if (times < 1.1) return null;
  if (times < 2) {
    const shown = new Intl.NumberFormat(numberLocale(), {
      maximumFractionDigits: 1,
    }).format(Math.round(times * 10) / 10);
    return t.smootherBy({ times: shown });
  }
  const whole = Math.round(times);
  return whole > times ? t.smootherAlmost({ times: whole }) : t.smootherTimes({ times: whole });
}
