import type { WorldsPlace } from '../../lib/contracts';
import { numberLocale, strings } from '../../lib/strings';

const t = strings.worlds;

/** Our relays' cities the interface has in its own words, by the place's code. */
const CITIES = {
  fra: () => t.check.fra,
  ams: () => t.check.ams,
  ist: () => t.check.ist,
  gru: () => t.check.gru,
  hkg: () => t.check.hkg,
  del: () => t.check.del,
  dme: () => t.check.dme,
} as const;

/** The relay's city in the interface language, else as the service named it. */
export function cityOf(place: WorldsPlace): string {
  return Object.hasOwn(CITIES, place.code)
    ? CITIES[place.code as keyof typeof CITIES]()
    : place.name;
}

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
