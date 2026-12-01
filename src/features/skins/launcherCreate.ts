// "Create" in the launcher: the core draws, the skins service takes words.
import { ipc, skinsProblem } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import type { CreateKit } from './createKit';

const s = strings.accounts.skins;

export const launcherCreate: CreateKit = {
  texts: {
    get create() {
      return s.create;
    },
    get categories() {
      return s.catalog.categories;
    },
    get tryingTag() {
      return s.wardrobe.tryingTag;
    },
    get problems() {
      return s.problems;
    },
  },
  random: () => ipc.skinsCreateRandom(),
  similar: (recipe) => ipc.skinsCreateSimilar(recipe),
  draw: (recipe) => ipc.skinsCreateDraw(recipe),
  choices: (recipe, field) => ipc.skinsCreateChoices(recipe, field),
  finish: async (recipe, finish) => {
    const out = await ipc.skinsCreateFinish(recipe, finish);
    return {
      src: out.preview,
      kind: 'skin',
      slim: out.slim,
      width: out.size,
      height: out.size * out.frames,
      frames: out.frames,
      frameMs: out.frameMs,
    };
  },
  problemOf: skinsProblem,
  words: {
    state: () => ipc.skinsCreateState(),
    ask: (words) => ipc.skinsCreateAsk(words),
    result: (id) => ipc.skinsCreateResult(id),
  },
  cape: {
    random: () => ipc.skinsCreateCapeRandom(),
    similar: (recipe) => ipc.skinsCreateCapeSimilar(recipe),
    forSkin: (recipe) => ipc.skinsCreateCapeForSkin(recipe),
    draw: (recipe, finish) => ipc.skinsCreateCapeDraw(recipe, finish ?? null),
    choices: (recipe, field) => ipc.skinsCreateCapeChoices(recipe, field),
  },
};
