// "More on the site" under an error message (stage 2): opens the site's help page
// for the message's code, in the launcher's language. Only the codes the site has a page
// for (shared/help-errors.json, and those the update server added since) get the
// link; the others say all there is to say.
import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { ReportShown } from '../../components/Notice';
import type { ErrorCode } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { hasErrorHelp, loadAddedHelp, withPage } from './errorHelpCodes';

/**
 * "More on the site" for codes the site explains and, for an error from the core
 * (one with a diagnostic ID), "Report the error".
 */
export function ErrorHelp({
  code,
  diagnosticId,
  category = 'launcher',
}: {
  code: ErrorCode | undefined;
  diagnosticId?: string | undefined;
  category?: string;
}) {
  const [linkError, setLinkError] = useState<string | null>(null);
  const [, setLoaded] = useState(0);
  const help = hasErrorHelp(code);
  useEffect(() => {
    if (code === undefined || withPage(code)) return;
    let live = true;
    void loadAddedHelp().then(() => {
      if (live && withPage(code)) setLoaded((n) => n + 1);
    });
    return () => {
      live = false;
    };
  }, [code]);
  if (!help && diagnosticId === undefined) return null;
  return (
    <>
      <p>
        {help && (
          <Button
            variant="ghost"
            size="small"
            onClick={() => {
              setLinkError(null);
              ipc.openErrorHelp(code, language()).catch((e: unknown) => {
                setLinkError(describeIpcError(e));
              });
            }}
          >
            {strings.crash.moreOnSite}
          </Button>
        )}
        {diagnosticId !== undefined && (
          <ReportShown diagnosticId={diagnosticId} category={category} />
        )}
      </p>
      {linkError !== null && <p role="alert">{linkError}</p>}
    </>
  );
}
