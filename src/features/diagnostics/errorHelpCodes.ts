// The error codes the site has a help page for (stage 2): the launcher's list
// (shared/help-errors.json) and the codes the update server added since.
import helpErrors from '../../../shared/help-errors.json';
import type { ErrorCode } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

const WITH_PAGE = new Set<string>(helpErrors.codes);
let added: Promise<void> | null = null;

/** Whether the code has a page, as far as is known now. */
export function withPage(code: string): boolean {
  return WITH_PAGE.has(code);
}

/** Whether the site has a help page for this code. */
export function hasErrorHelp(code: ErrorCode | undefined): code is ErrorCode {
  return code !== undefined && WITH_PAGE.has(code);
}

/** Asks the core once for the codes beyond the built-in list. */
export function loadAddedHelp(): Promise<void> {
  added ??= ipc
    .helpErrorCodes()
    .then((codes) => {
      for (const code of codes) WITH_PAGE.add(code);
    })
    .catch(() => undefined);
  return added;
}

/** Forgets the codes asked for, for tests. */
export function resetErrorHelpForTests() {
  added = null;
  WITH_PAGE.clear();
  for (const code of helpErrors.codes) WITH_PAGE.add(code);
}
