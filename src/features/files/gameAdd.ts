import type { PhonePickFolder, SafetyPrompt } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';

/** "Add from phone" in the game's window for a folder:
 * the installation that runs and its folder. */
export interface GameAddRequest {
  instanceId: string;
  folder: PhonePickFolder;
}

/** What the picker left to show: a mod's safety question or why the file did not go in. */
export interface GameAddOutcome {
  request: GameAddRequest;
  prompt?: SafetyPrompt;
  error?: string;
}

/** Back to the game that runs, where its window says what was added. */
export function backToGame() {
  void ipc.phoneBackToGame().catch(() => false);
}

/**
 * The phone's file picker for the game that runs. Done (or cancelled), it goes back to
 * the game at once and answers null; a mod's safety question or a failure is left for
 * `GameAddFile` to show.
 */
export async function pickForGame(request: GameAddRequest): Promise<GameAddOutcome | null> {
  try {
    const picked = await ipc.phonePickGameFile(
      request.instanceId,
      request.folder,
      strings.phoneFiles.fromGame.pick[request.folder],
    );
    if (picked?.pending !== undefined) return { request, prompt: picked.pending };
    backToGame();
    return null;
  } catch (e: unknown) {
    return { request, error: describeIpcError(e) };
  }
}
