import { createContext } from 'react';

/** What one form of a section tells its bar. */
export interface PartState {
  dirty: boolean;
  pending: boolean;
  error: string | null;
}

/** What the bar does with a form: only read in answer to a press. */
export interface PartActions {
  /** Saves the form's changes; true once they are saved. */
  save: () => Promise<boolean>;
  discard: () => void;
}

export interface Registry {
  set: (id: string, state: PartState) => void;
  actions: (id: string, actions: PartActions) => void;
  remove: (id: string) => void;
  /** Enter in a field: the whole section saves, as the bar's Save does. */
  saveAll: () => Promise<boolean>;
}

/** The section's SaveGroup, which the forms in it tell what they hold. */
export const GroupContext = createContext<Registry | null>(null);
