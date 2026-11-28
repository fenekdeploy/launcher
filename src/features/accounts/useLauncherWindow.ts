import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { pageLook } from './pageLook';

/** Opens the launcher account's own window on a page of oauth.lapi.sh, in the
 * launcher's look. */
export function useLauncherWindow() {
  return useCommand((_: string, screen: 'login' | 'register' | 'delete') =>
    ipc.launcherAccountOpen(
      screen,
      screen === 'register'
        ? strings.windowTitles.accountRegister
        : screen === 'delete'
          ? strings.windowTitles.accountDelete
          : strings.windowTitles.accountLogin,
      pageLook(),
    ),
  );
}
