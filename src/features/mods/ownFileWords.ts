// Words for sharing a player's own file: what Fenek says about a
// refusal, and the line the player gives their AI to fix the file.
import type { InstanceSummary, ModsOwnFileDraft } from '../../lib/contracts';
import { gameVersionName } from '../../lib/format';
import { strings } from '../../lib/strings';

/** A mod ID made from a title, for the line the player gives their AI. */
export function suggestedId(title: string): string {
  const id = title
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 40);
  return /^[a-z][a-z0-9_]{2,}$/.test(id) ? id : 'my_own_mod';
}

/** What Fenek says about a refusal, and the line for the player's AI (none: nothing to fix). */
export function refusalWords(
  code: string,
  paths: string[],
  draft: ModsOwnFileDraft,
  instance: InstanceSummary,
): { says: string; prompt: string | null } {
  const t = strings.mods.ownShare;
  const game = gameVersionName(instance.versionId);
  const loader =
    instance.loader === null
      ? ''
      : ((strings.loaders.names as Record<string, string>)[instance.loader.kind] ?? '');
  const id = paths[0] ?? '';
  const rename = t.renamePrompt({ id, suggested: suggestedId(draft.title), game, loader });
  const listed = paths.slice(0, 5).join(', ');
  switch (code) {
    case 'template_id':
      return { says: t.templateId({ id }), prompt: rename };
    case 'taken_id':
      return { says: t.takenId({ id, slug: paths[1] ?? '' }), prompt: rename };
    case 'wrong_loader':
      return { says: t.wrongLoader({ loader }), prompt: t.wrongLoaderPrompt({ game, loader }) };
    case 'not_a_mod':
      return { says: t.notAMod, prompt: t.notAModPrompt({ game, loader }) };
    case 'not_a_pack':
      return { says: t.notAPack, prompt: t.notAPackPrompt };
    case 'not_allowed':
      return draft.kind === 'world'
        ? { says: t.mapNotAllowed({ paths: listed }), prompt: null }
        : {
            says: t.notAllowed({ paths: listed }),
            prompt: t.notAllowedPrompt({ paths: listed }),
          };
    case 'not_a_world':
      return { says: t.notAWorld, prompt: null };
    case 'players_data':
      return { says: t.playersData({ paths: listed }), prompt: null };
    case 'bad_shot':
      return { says: t.badShot, prompt: null };
    case 'too_big':
      return { says: t.tooBig, prompt: null };
    case 'words':
      return { says: t.words, prompt: null };
    default:
      return {
        says: t.dangerous,
        prompt: draft.kind === 'mod' ? t.dangerousPrompt : null,
      };
  }
}
