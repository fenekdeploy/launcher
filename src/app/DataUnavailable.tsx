import { useState } from 'react';
import { Button } from '../components/Button';
import { FailedCard, RetryButton } from '../components/LoadFailed';
import { hasErrorHelp } from '../features/diagnostics/errorHelpCodes';
import type { LauncherError } from '../lib/contracts';
import { describeIpcError, ipc } from '../lib/ipc';
import { onPhone } from '../lib/phone';
import { language, localizeError, strings } from '../lib/strings';

/**
 * "Report this error" where the review form cannot send: without the core or its folder
 * nothing leaves the launcher, so the site's page for writing to us opens instead.
 */
export function WriteToUs({ onFailed }: { onFailed?: (text: string) => void }) {
  return (
    <Button
      variant="ghost"
      onClick={() => {
        ipc.openExternal('contact').catch((e: unknown) => {
          onFailed?.(describeIpcError(e));
        });
      }}
    >
      {strings.reports.reportShown}
    </Button>
  );
}

/**
 * The launcher could not open its folder at start: another launcher holds it, or
 * the disk is away. The core opens it only at start, so the way on is a restart.
 */
export function DataUnavailable({ error }: { error: LauncherError | null }) {
  const t = strings.bootstrap;
  const [failed, setFailed] = useState<string | null>(null);
  const locked = error?.code === 'DATA_ROOT_LOCKED';
  const code = error?.code;
  // A full disk or refused access says itself what to do; a folder that is just away does not.
  const away = code === undefined || code === 'STORAGE_ERROR' || code === 'STORAGE_UNAVAILABLE';
  const said = error === null ? undefined : localizeError(error);
  const run = (act: Promise<unknown>) => {
    setFailed(null);
    act.catch((e: unknown) => {
      setFailed(describeIpcError(e));
    });
  };
  return (
    <FailedCard
      whole
      reportButton={<WriteToUs onFailed={setFailed} />}
      title={locked ? t.lockedTitle : t.unavailableTitle}
      text={locked ? t.lockedText : away ? t.unavailableText : (said ?? t.unavailableText)}
      detail={failed ?? (code === 'STORAGE_ERROR' ? said : undefined)}
      actions={
        <>
          {/* A phone's app closes without opening again: the text says to open it anew. */}
          {!onPhone() && (
            <RetryButton
              onRetry={() => {
                run(ipc.restartLauncher());
              }}
            >
              {t.restart}
            </RetryButton>
          )}
          {code !== undefined && hasErrorHelp(code) && (
            <Button
              onClick={() => {
                run(ipc.openErrorHelp(code, language()));
              }}
            >
              {strings.crash.moreOnSite}
            </Button>
          )}
        </>
      }
    />
  );
}
