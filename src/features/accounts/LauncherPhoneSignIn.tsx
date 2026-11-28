import { useEffect, useRef, useState } from 'react';
import type { LauncherAccountView, LauncherPhoneCode } from '../../lib/contracts';
import { accountProblem, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { CodeWindow } from './PhoneSignIn';

const a = strings.accounts;
const p = strings.phoneSignIn;

/**
 * The launcher account from a phone: a QR code of oauth.lapi.sh/link with the
 * code, where the player signs in with the account's password and confirms. Closing
 * the window stops the sign-in.
 */
export function LauncherPhoneSignIn({
  account,
  onClose,
}: {
  account: LauncherAccountView;
  onClose: () => void;
}) {
  const [code, setCode] = useState<LauncherPhoneCode | null>(null);
  const [startError, setStartError] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const asked = useRef(false);

  const ask = () => {
    if (asking) return;
    setAsking(true);
    setStartError(null);
    ipc.launcherAccountPhoneBegin().then(
      (shown) => {
        setCode(shown);
        setAsking(false);
      },
      (error: unknown) => {
        setStartError(a.launcherProblems[accountProblem(error)]);
        setAsking(false);
      },
    );
  };
  useEffect(() => {
    // Once per opening: a second call would replace the code (StrictMode runs twice).
    if (asked.current) return;
    asked.current = true;
    ask();
  });

  const running = code !== null && account.phoneOperationId === code.operationId;
  // The status may reach this window after the code does: an attempt counts as ended
  // only once it was seen running.
  const [seen, setSeen] = useState<string | null>(null);
  if (running && seen !== code.operationId) setSeen(code.operationId);
  const ended = code !== null && seen === code.operationId && !running;
  const signedIn = account.id !== null && !account.needsSignIn;
  // Signed in (from this phone or in the account's window): nothing left to do here.
  const [signedInAtOpen] = useState(signedIn);
  useEffect(() => {
    if ((ended && account.problem === null) || (signedIn && !signedInAtOpen)) onClose();
  }, [ended, account.problem, signedIn, signedInAtOpen, onClose]);

  const failed = ended && account.problem !== null ? a.launcherProblems[account.problem] : null;
  const close = () => {
    if (running) void ipc.launcherAccountPhoneCancel(code.operationId).catch(() => undefined);
    onClose();
  };
  return (
    <CodeWindow
      title={p.launcherTitle}
      qrLabel={p.launcherQrLabel}
      steps={[p.step1, p.launcherStep2, p.launcherStep3]}
      getting={p.launcherGetting}
      code={code}
      startError={startError}
      failed={failed}
      asking={asking}
      onNewCode={() => {
        setCode(null);
        ask();
      }}
      onClose={close}
    />
  );
}
