import { createContext, useContext } from 'react';
import type { IconSource } from './installIcon';

/** Every installation's picture source by id, from `InstanceIconsProvider`. */
export const IconSources = createContext<ReadonlyMap<string, IconSource> | null>(null);

/** The installation's picture source, or null outside the provider or for an unknown id. */
export function useIconSource(id: string): IconSource | null {
  return useContext(IconSources)?.get(id) ?? null;
}
