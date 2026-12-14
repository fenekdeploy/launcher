import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Field } from '../../components/Field';
import forms from '../../components/forms.module.css';
import { Notice } from '../../components/Notice';
import type { LauncherAccountEmail, LauncherAccountProblem } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';

const a = strings.accounts;

/** The server's bound on an address (rules::EMAIL_MAX). */
const EMAIL_MAX = 254;

/**
 * "Fix your email": a launcher account registered with a wrong address puts the
 * right one in from its card. It goes without the password first (the service lets an
 * address never confirmed be put right once early on); when the service wants the
 * password, its field opens and the same press sends it too.
 */
export function EmailFixDialog({
  onDone,
  onClose,
}: {
  /** The address the letter went to. */
  onDone: (email: string) => void;
  onClose: () => void;
}) {
  const [current, setCurrent] = useState<string | null>(null);
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [asking, setAsking] = useState(false);
  const [problem, setProblem] = useState<LauncherAccountProblem | null>(null);
  const [pending, setPending] = useState(false);
  const emailInput = useRef<HTMLInputElement>(null);
  const passwordInput = useRef<HTMLInputElement>(null);

  // The address now, to see the typo: nothing is shown when it cannot be read.
  useEffect(() => {
    let live = true;
    ipc.launcherAccountEmail().then(
      (address: LauncherAccountEmail | null) => {
        if (live && address !== null) setCurrent(address.email);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    if (asking) passwordInput.current?.focus();
  }, [asking]);

  const typed = email.trim();
  const send = () => {
    if (pending || typed === '' || (asking && password === '')) return;
    setPending(true);
    setProblem(null);
    void ipc
      .launcherAccountSetEmail(typed, asking ? password : '')
      .then(
        (result) => result,
        () => 'server' as const,
      )
      .then((result) => {
        setPending(false);
        if (result === null) {
          onDone(typed);
          return;
        }
        if (result === 'password_needed') setAsking(true);
        if (result === 'wrong_password') setPassword('');
        setProblem(result);
      });
  };

  return (
    <Dialog
      title={a.launcherFixEmailTitle}
      help={a.launcherFixEmailHelp}
      sheet
      closable={!pending}
      onClose={() => {
        if (!pending) onClose();
      }}
      initialFocus={emailInput}
    >
      <form
        className={forms.form}
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          send();
        }}
      >
        {current !== null && (
          <p className={dialog.hint}>{a.launcherEmailCurrent({ email: `⁨${current}⁩` })}</p>
        )}
        <Field label={a.launcherEmailNew}>
          {(props) => (
            <input
              {...props}
              ref={emailInput}
              className={forms.input}
              type="email"
              dir="ltr"
              autoComplete="email"
              spellCheck={false}
              maxLength={EMAIL_MAX}
              aria-invalid={
                problem === 'email_invalid' ||
                problem === 'email_no_mail' ||
                problem === 'email_taken' ||
                undefined
              }
              readOnly={pending}
              value={email}
              onChange={(event) => {
                setEmail(event.target.value);
                if (problem !== 'password_needed') setProblem(null);
              }}
            />
          )}
        </Field>
        {asking && (
          <Field label={strings.accountSafety.password}>
            {(props) => (
              <input
                {...props}
                ref={passwordInput}
                className={forms.input}
                type="password"
                autoComplete="current-password"
                maxLength={1024}
                aria-invalid={problem === 'wrong_password' || undefined}
                readOnly={pending}
                value={password}
                onChange={(event) => {
                  setPassword(event.target.value);
                }}
              />
            )}
          </Field>
        )}
        {problem !== null && (
          <Notice tone={problem === 'password_needed' ? 'info' : 'warning'}>
            {a.launcherProblems[problem]}
          </Notice>
        )}
        <div className={dialog.actions}>
          <Button
            type="submit"
            variant="primary"
            aria-disabled={pending || typed === '' || (asking && password === '') || undefined}
          >
            {a.launcherEmailSave}
          </Button>
          <Button disabled={pending} onClick={onClose}>
            {a.launcherCancel}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
