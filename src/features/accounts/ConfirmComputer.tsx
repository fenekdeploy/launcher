import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { ComputerAsking, LauncherAccountView } from '../../lib/contracts';
import { accountProblem, ipc } from '../../lib/ipc';
import { isolate, numberLocale, strings } from '../../lib/strings';
import styles from './PhoneSignIn.module.css';
import { useLauncherWindow } from './useLauncherWindow';

const a = strings.accounts;
const c = strings.phoneSignIn.confirm;

/** When the computer asked, as a clock time. */
function clock(at: string): string {
  return new Intl.DateTimeFormat(numberLocale(), { hour: 'numeric', minute: '2-digit' }).format(
    new Date(at),
  );
}

type Step =
  | { kind: 'looking' }
  | { kind: 'asking'; computer: ComputerAsking }
  | { kind: 'deciding'; computer: ComputerAsking; approve: boolean }
  | { kind: 'done'; approved: boolean }
  | { kind: 'failed'; text: string };

/**
 * On a phone: our /link page was opened with a computer's sign-in code (stage 6).
 * It names the computer and when it asked, and nothing happens without a press: "Sign in"
 * signs that computer in to the account signed in here, "Not me" refuses it. Signed
 * out here, it asks to sign in first.
 */
export function ConfirmComputer({
  code,
  account,
  onClose,
}: {
  code: string;
  account: LauncherAccountView;
  onClose: () => void;
}) {
  const leadId = useId();
  const signIn = useLauncherWindow();
  const signedIn = account.id !== null && !account.needsSignIn;
  const [step, setStep] = useState<Step>({ kind: 'looking' });

  useEffect(() => {
    if (!signedIn) return;
    let active = true;
    ipc.launcherAccountComputerLook(code).then(
      (computer) => {
        if (active) setStep({ kind: 'asking', computer });
      },
      (error: unknown) => {
        if (active) setStep({ kind: 'failed', text: a.launcherProblems[accountProblem(error)] });
      },
    );
    return () => {
      active = false;
    };
  }, [code, signedIn]);

  const decide = (computer: ComputerAsking, approve: boolean) => {
    setStep({ kind: 'deciding', computer, approve });
    ipc.launcherAccountComputerDecide(code, approve, approve && computer.otherCountry).then(
      () => {
        setStep({ kind: 'done', approved: approve });
      },
      (error: unknown) => {
        setStep({ kind: 'failed', text: a.launcherProblems[accountProblem(error)] });
      },
    );
  };

  let body;
  let actions;
  if (!signedIn) {
    body = <p id={leadId}>{c.signInFirst}</p>;
    actions = (
      <>
        <Button
          variant="primary"
          disabled={account.signingIn || signIn.pending}
          onClick={() => void signIn.run('login')}
        >
          {a.launcherSignIn}
        </Button>
        <Button onClick={onClose}>{strings.phoneSignIn.cancel}</Button>
      </>
    );
  } else if (step.kind === 'looking') {
    body = <Loading label={c.looking} />;
    actions = <Button onClick={onClose}>{strings.phoneSignIn.cancel}</Button>;
  } else if (step.kind === 'asking' || step.kind === 'deciding') {
    const busy = step.kind === 'deciding';
    const computer = step.computer;
    const country = (code: string) => (code === 'XX' ? c.unknownCountry : code);
    body = (
      <>
        <p id={leadId}>{c.question({ time: clock(computer.askedAt) })}</p>
        <p>{c.callsItself({ device: isolate(computer.device) })}</p>
        <p>{c.countries({ asked: country(computer.country), here: country(computer.here) })}</p>
        {computer.otherCountry ? (
          <Notice tone="danger">{c.otherCountry}</Notice>
        ) : (
          <p className={styles.warning}>
            <Icon name="shield" size={16} />
            {c.warning}
          </p>
        )}
      </>
    );
    const deny = (
      <Button
        variant={computer.otherCountry ? 'primary' : 'secondary'}
        disabled={busy}
        onClick={() => {
          decide(computer, false);
        }}
      >
        {c.deny}
      </Button>
    );
    const approve = (
      <Button
        variant={computer.otherCountry ? 'secondary' : 'primary'}
        disabled={busy}
        onClick={() => {
          decide(computer, true);
        }}
      >
        {computer.otherCountry ? c.anyway : c.approve}
      </Button>
    );
    actions = computer.otherCountry ? (
      <>
        {deny}
        {approve}
      </>
    ) : (
      <>
        {approve}
        {deny}
      </>
    );
  } else if (step.kind === 'done') {
    body = (
      <p id={leadId} role="status">
        {step.approved ? c.approved : c.denied}
      </p>
    );
    actions = (
      <Button variant="primary" onClick={onClose}>
        {c.close}
      </Button>
    );
  } else {
    body = <Notice tone="warning">{step.text}</Notice>;
    actions = <Button onClick={onClose}>{c.close}</Button>;
  }

  return (
    <Dialog title={c.title} describedBy={leadId} onClose={onClose}>
      {body}
      {signIn.error !== null && <Notice tone="danger">{signIn.error}</Notice>}
      <div className={forms.actions}>{actions}</div>
    </Dialog>
  );
}
