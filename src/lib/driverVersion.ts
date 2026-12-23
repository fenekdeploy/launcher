import type { DriverMaker } from './contracts';

/** The graphics card makers' names, as they write them. */
export const DRIVER_MAKER_NAMES: Record<DriverMaker, string> = {
  intel: 'Intel',
  amd: 'AMD',
  nvidia: 'NVIDIA',
};

/** A graphics driver version as its maker names it: NVIDIA's Windows version
 * `32.0.15.6094` is its 560.94, the last five digits; other makers' are Windows' own. */
export function shownDriverVersion(maker: string, version: string): string {
  if (maker !== 'nvidia') return version;
  const parts = version.split('.');
  if (parts.length !== 4) return version;
  const digits = `${parts[2] ?? ''}${parts[3] ?? ''}`.slice(-5);
  return /^\d{5}$/.test(digits) ? `${digits.slice(0, 3)}.${digits.slice(3)}` : version;
}
