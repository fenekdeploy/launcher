// The skin and cape in Minecraft itself: what the Skins section shares about
// them. The core does the work (src-tauri/src/mc_skin); the page only names what to
// put on and says how it went.
import type {
  McPerson,
  McSkinProblem,
  McSkinSource,
  McSkinView,
  MicrosoftAccount,
  ProfileRef,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';

const PROBLEMS: readonly McSkinProblem[] = [
  'no_account',
  'sign_in',
  'network',
  'no_minecraft',
  'rate_limited',
  'refused',
  'not_a_skin',
  'gone',
  'server',
];

/** What a rejection of an `mc_skin_*` command says. */
export function mcSkinProblem(error: unknown): McSkinProblem {
  return typeof error === 'string' && (PROBLEMS as readonly string[]).includes(error)
    ? (error as McSkinProblem)
    : 'server';
}

export function mcProblemText(problem: McSkinProblem): string {
  return strings.accounts.skins.minecraft.problems[problem];
}

/** The saved Microsoft accounts, as the core names them. */
export function mcAccountsOf(accounts: readonly MicrosoftAccount[]): McPerson[] {
  return accounts.map((a) => ({ id: a.profileId, name: a.profileName }));
}

/** The account changes go to first: the one played as, else the first saved. */
export function firstMcAccount(
  accounts: readonly McPerson[],
  played: ProfileRef | null,
): string | null {
  const playedId = played?.kind === 'microsoft' ? played.id : null;
  return (accounts.find((a) => a.id === playedId) ?? accounts[0])?.id ?? null;
}

/** A skin bigger than 64 wide or with frames goes to Minecraft as a 64×64 first frame. */
export function shrinksForMinecraft(texture: { width: number; frames: number }): boolean {
  return texture.width > 64 || texture.frames > 1;
}

/** Puts a skin on in Minecraft: the line to show, or the problem. */
export async function wearInMinecraft(
  account: McPerson,
  several: boolean,
  source: McSkinSource,
): Promise<{ view: McSkinView; line: string }> {
  const m = strings.accounts.skins.minecraft;
  const view = await ipc.mcSkinWear(account.id, source);
  return { view, line: several ? m.wornOn({ name: account.name }) : m.worn };
}

/** The size a PNG's header gives, read from a `data:` URL; null for anything else. */
export function pngSize(src: string): { width: number; height: number } | null {
  const at = src.indexOf(',');
  if (!src.startsWith('data:image/png;base64,') || at < 0) return null;
  let head: string;
  try {
    head = atob(src.slice(at + 1, at + 1 + 44));
  } catch {
    return null;
  }
  if (head.length < 24 || head.slice(12, 16) !== 'IHDR') return null;
  const word = (i: number) =>
    ((head.charCodeAt(i) << 24) |
      (head.charCodeAt(i + 1) << 16) |
      (head.charCodeAt(i + 2) << 8) |
      head.charCodeAt(i + 3)) >>>
    0;
  const width = word(16);
  const height = word(20);
  return width > 0 && height > 0 && width <= 512 && height <= 512 ? { width, height } : null;
}
