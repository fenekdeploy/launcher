// The shape of a trophy by its game's item, from the skins catalog's table: one
// of the trophy items (worn where its place says), a tool on the back, or a hip charm.
// Plain data, shared with the site's demo.
import type { DecorCatalog, DecorItem, TrophyForms, TrophyPlace } from '../../lib/contracts';

/** A trophy's shape for its game's item: by its ID, then by the first rule whose ending
 * ends the item's path (or is all of it, without the `_`), then the default; `back`,
 * `charm` or a trophy item's ID. */
export function formOf(item: string, forms: TrophyForms): string {
  const path = item.includes(':') ? item.slice(item.indexOf(':') + 1) : item;
  const own = Object.hasOwn(forms.items, item) ? forms.items[item] : undefined;
  return (
    own ??
    forms.rules.find(([end]) => path.endsWith(end) || path === end.replace(/^_/, ''))?.[1] ??
    forms.default
  );
}

/** Where a trophy of a shape sits, and its own item when it has one. */
export interface TrophyShape {
  at: 'head' | 'chest' | 'back' | 'hip';
  own: DecorItem | null;
}

/** The shape of a trophy for its game's item; a charm until the catalog is known, and
 * for a shape this launcher's catalog does not have. */
export function trophyShape(item: string, catalog: DecorCatalog | null): TrophyShape {
  if (catalog === null) return { at: 'hip', own: null };
  const form = formOf(item, catalog.trophyForms);
  if (form === 'back') return { at: 'back', own: null };
  const own = catalog.trophyItems.find((i) => i.id === form);
  if (own === undefined || own.place === null) return { at: 'hip', own: null };
  return { at: own.place, own };
}

/** A trophy item's model for its place: on the other hip than the one it is drawn for,
 * its moved copy. */
export function ownModelAt(item: DecorItem, place: TrophyPlace): string {
  const other = item.otherHip;
  if (other === null || place === (other.left ? 'hip_left' : 'hip_right')) return item.model;
  return other.model;
}
