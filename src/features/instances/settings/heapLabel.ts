import { formatBytes } from '../../../lib/format';
import { numberLocale, strings } from '../../../lib/strings';

const MIB = 1024 * 1024;

/** "6 GiB" for whole gibibytes, "4.5 GiB" otherwise. */
export function heapLabel(mib: number): string {
  if (mib % 1024 !== 0) return formatBytes(mib * MIB);
  return strings.units.GiB({ value: (mib / 1024).toLocaleString(numberLocale()) });
}
