// "More on the site" under an error message (stage 2): opens the site's help page
// for the message's code, in the launcher's language. Only the codes the site has a page
// for (shared/help-errors.json, and those the update server added since) get the
// link; the others say all there is to say.
import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import rows from '../../components/ButtonRow.module.css';
import { ReportShown } from '../../components/Notice';
import type { ErrorCode } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { onPhone } from '../instances/onPhone';
import { SpaceButton } from '../space/SpaceNotice';
import { hasErrorHelp, loadAddedHelp, withPage } from './errorHelpCodes';

/**
 * "More on the site" for codes the site explains and, for an error from the core
 * (one with a diagnostic ID), "Report the error". A full disk is not the
 * launcher's fault: it gets "Free up space" instead of the report.
 */
export function ErrorHelp({
  code,
  diagnosticId,
  category = 'launcher',
  quiet = false,
}: {
  code: ErrorCode | undefined;
  diagnosticId?: string | undefined;
  category?: string;
  /** As plain words under the text, beside the notice's own buttons. */
  quiet?: boolean;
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
  const full = code === 'DISK_FULL';
  if (!help && !full && diagnosticId === undefined) return null;
  return (
    <>
      <p className={[rows.phoneRow, quiet && rows.words].filter(Boolean).join(' ')}>
        {help && (
          <Button
            variant="ghost"
            size="small"
            aria-label={strings.crash.moreOnSite}
            onClick={() => {
              setLinkError(null);
              ipc.openErrorHelp(code, language()).catch((e: unknown) => {
                setLinkError(describeIpcError(e));
              });
            }}
          >
            {onPhone() ? strings.crash.moreShort : strings.crash.moreOnSite}
          </Button>
        )}
        {full && <SpaceButton error={null} />}
        {!full && diagnosticId !== undefined && (
          <ReportShown diagnosticId={diagnosticId} category={category} quiet={quiet || onPhone()} />
        )}
      </p>
      {linkError !== null && <p role="alert">{linkError}</p>}
    </>
  );
}
