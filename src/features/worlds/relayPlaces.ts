import type { WorldsPlace } from '../../lib/contracts';
import { numberLocale } from '../../lib/strings';

/** The country in the interface language, from its two-letter code. */
export function countryOf(place: WorldsPlace): string {
  try {
    return (
      new Intl.DisplayNames([numberLocale()], { type: 'region', fallback: 'code' }).of(
        place.country,
      ) ?? place.country
    );
  } catch {
    return place.country;
  }
}
