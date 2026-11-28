// "Create" wherever it runs: the launcher draws through its core, the site
// (stage 4e) through the same recipes built to WebAssembly. Create.tsx reads both
// through this kit, so it never imports the launcher's core or its catalogs itself.
import { createContext, useContext } from 'react';
import type {
  DrawnSkin,
  SkinCreateAsked,
  SkinCreateOutcome,
  SkinCreateState,
  SkinFinish,
  SkinPartChoice,
  SkinRecipe,
  SkinWords,
  SkinsProblem,
} from '../../lib/contracts';
import type { strings } from '../../lib/strings';
import type { Texture } from './textures';

type SkinsTexts = (typeof strings)['accounts']['skins'];

/** The words "Create" shows: its own, the styles' names, and the problems. */
export interface CreateTexts {
  create: SkinsTexts['create'];
  categories: SkinsTexts['catalog']['categories'];
  tryingTag: string;
  problems: SkinsTexts['problems'];
}

/** Words through the model (the skins service): the launcher's, with an account. */
export interface CreateWords {
  state: () => Promise<SkinCreateState>;
  ask: (words: SkinWords) => Promise<SkinCreateAsked>;
  result: (id: string) => Promise<SkinCreateOutcome>;
}

export interface CreateKit {
  texts: CreateTexts;
  random: () => Promise<SkinRecipe[]>;
  similar: (recipe: SkinRecipe) => Promise<SkinRecipe[]>;
  draw: (recipe: SkinRecipe) => Promise<DrawnSkin>;
  choices: (recipe: SkinRecipe, field: string) => Promise<SkinPartChoice[]>;
  problemOf: (error: unknown) => SkinsProblem;
  /** A recipe drawn larger or moving (stage 5); none where only 64 is drawn (the
   * site): the size and the animation are not offered. */
  finish: ((recipe: SkinRecipe, finish: SkinFinish) => Promise<Texture>) | null;
  /** None where no model is asked (the site): the words' box is not shown. */
  words: CreateWords | null;
}

export const CreateKitContext = createContext<CreateKit | null>(null);

export function useCreateKit(): CreateKit {
  const kit = useContext(CreateKitContext);
  if (kit === null) throw new Error('"Create" outside its kit');
  return kit;
}
