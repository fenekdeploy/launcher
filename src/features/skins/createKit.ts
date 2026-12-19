// "Create" wherever it runs: the launcher draws through its core, the site
// (stage 4e) through the same recipes built to WebAssembly. Create.tsx reads both
// through this kit, so it never imports the launcher's core or its catalogs itself.
import { createContext, useContext } from 'react';
import type {
  CapeFinish,
  CapeRecipe,
  CreateKind,
  DrawnCape,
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

/** Local cape generation and drawing methods. */
export interface CapeKit {
  random: () => Promise<CapeRecipe[]>;
  similar: (recipe: CapeRecipe) => Promise<CapeRecipe[]>;
  forSkin: (recipe: SkinRecipe) => Promise<CapeRecipe>;
  draw: (recipe: CapeRecipe, finish?: CapeFinish | null) => Promise<DrawnCape>;
  choices: (recipe: CapeRecipe, field: string) => Promise<SkinPartChoice[]>;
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
  /** Local cape generator and drawing methods; null/undefined when skins-only. */
  cape?: CapeKit | null;
}

/** What is tried on from "Create": a skin, cape, or matching set drawn here,
 * the number of the variant it came from, and whether the player changed it by parts. */
export interface CreateTrial {
  kind: CreateKind;
  recipe?: SkinRecipe;
  texture?: Texture;
  cape?: CapeRecipe;
  capeTexture?: Texture;
  /** From 1. */
  n: number;
  changed: boolean;
  /** The model's name for it, the wardrobe's name when kept; empty for none. */
  title?: string;
  /** Drawn larger or moving (stage 5); none for a still 64 skin. */
  finish?: SkinFinish;
  /** Drawn larger or moving for a cape; none for a still 64 cape. */
  capeFinish?: CapeFinish;
  /** The still 64 pictures under a finish, for going back to none. */
  stillTexture?: Texture;
  stillCapeTexture?: Texture;
}

export interface CreateVariant {
  kind: CreateKind;
  recipe?: SkinRecipe;
  preview?: string;
  slim?: boolean;
  cape?: CapeRecipe;
  capePreview?: string;
  capeSize?: number;
  capeFrames?: number;
  capeFrameMs?: number[];
  by: 'text' | 'random' | 'similar';
  /** The model's name for it (the player's words' language); empty otherwise. */
  title: string;
}

/** In-memory working state of "Create" kept across screen switches and editor round-trips. */
export interface CreateSession {
  accountId: string;
  text: string;
  what: CreateKind;
  style: string;
  arms: 'classic' | 'slim';
  colors: readonly string[];
  freedom: 'close' | 'bold';
  finish: SkinFinish;
  capeFinish: CapeFinish;
  variants: readonly CreateVariant[];
  earlier: readonly (readonly CreateVariant[])[];
  tuning: number | null;
  asking: string | null;
  refusal: string | null;
  tried: CreateTrial | null;
  /** Reopen the Create tab when returning to Skins with generated or in-flight work. */
  returnToCreate: boolean;
}

/** Account-scoped in-memory holder for "Create" so leaving the screen never drops generated skins. */
export class CreateSessionStore {
  private current: CreateSession | null = null;

  get(accountId: string | null): CreateSession | null {
    if (accountId === null || this.current === null) return null;
    if (this.current.accountId !== accountId) {
      this.current = null;
      return null;
    }
    return this.current;
  }

  set(next: CreateSession | null): void {
    this.current = next;
  }

  patch(accountId: string, part: Partial<Omit<CreateSession, 'accountId'>>): void {
    const existing = this.get(accountId);
    if (existing === null) return;
    this.current = { ...existing, ...part };
  }

  /** The session of one id (the screen before signing in) taken over by another, to
   * reopen "Create" on; null when there is none. */
  carry(from: string, to: string): CreateSession | null {
    const existing = this.get(from);
    if (existing === null) return null;
    this.current = { ...existing, accountId: to, returnToCreate: true };
    return this.current;
  }

  clear(): void {
    this.current = null;
  }
}

export const CreateKitContext = createContext<CreateKit | null>(null);

export function useCreateKit(): CreateKit {
  const kit = useContext(CreateKitContext);
  if (kit === null) throw new Error('"Create" outside its kit');
  return kit;
}
