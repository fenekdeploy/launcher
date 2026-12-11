// What the player changed on the Share screen's card.

/** The words the player changed; `null` keeps Fenek's. */
export interface Edits {
  title: string | null;
  summary: string | null;
  body: string | null;
  picture: string | null;
  mine: string | null;
}

export const NO_EDITS: Edits = {
  title: null,
  summary: null,
  body: null,
  picture: null,
  mine: null,
};
