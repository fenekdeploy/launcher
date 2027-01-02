import { useContext, useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon, type IconName } from '../../components/Icon';
import { FailedCard } from '../../components/LoadFailed';
import type { LauncherAccountEmail } from '../../lib/contracts';
import { accountProblem, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { LauncherAccountId } from './accountId';
import styles from './ConfirmEmail.module.css';
import { EmailFixDialog } from './EmailFixDialog';

const a = strings.accounts;
const c = strings.confirmEmail;

/** How long "Sent" stays in place of "Send again", so nobody presses it over and over. */
const SENT_MS = 60_000;

interface Props {
  /** What waits for the confirmation; a general line by default. */
  text?: string;
  /** Runs once a check finds the email confirmed: the place tries again. */
  onConfirmed?: () => void;
  /** Nothing else is on the page: a card with Fenek in place of the small block. */
  whole?: boolean;
}

/**
 * "Confirm your email": the one block shown wherever a service refused
 * the account with `email_not_confirmed` (or would, by `emailVerified`). It shows the
 * address, so a typo is seen and put right here. "Check again" gets a fresh token, which
 * says whether the email is confirmed now; "Send again" asks the account service for the
 * letter again. What a press gave takes the place of the line that says what to do.
 */
export function ConfirmEmail(props: Props) {
  // Another account starts afresh: nothing of the last one's address stays.
  return <Block key={useContext(LauncherAccountId)} {...props} />;
}

function Block({ text = c.text, onConfirmed, whole = false }: Props) {
  const [address, setAddress] = useState<LauncherAccountEmail | null>(null);
  // A letter asked for here was refused, since the last one came back.
  const [cameBack, setCameBack] = useState(false);
  const [checking, setChecking] = useState(false);
  const [sending, setSending] = useState(false);
  const [sent, setSent] = useState(false);
  const [fixing, setFixing] = useState(false);
  const [note, setNote] = useState<{ icon: IconName; text: string } | null>(null);

  // Read for the screen only, never kept; nothing is shown when it cannot be read.
  useEffect(() => {
    let live = true;
    ipc.launcherAccountEmail().then(
      (read: LauncherAccountEmail | null) => {
        if (live && read !== null && read.email !== '') setAddress(read);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);
  useEffect(() => {
    if (!sent) return undefined;
    const timer = setTimeout(() => {
      setSent(false);
    }, SENT_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [sent]);

  const bounced = cameBack || address?.bounced === true;
  const full = !bounced && address?.full === true;
  const late = !bounced && !full && address?.late === true;
  const failed = (words: string) => {
    setNote({ icon: 'warn', text: words });
  };

  const check = async () => {
    if (checking) return;
    setChecking(true);
    setNote(null);
    try {
      if (await ipc.launcherAccountRecheck()) onConfirmed?.();
      else setNote({ icon: 'info', text: late ? c.notYetLate : c.notYet });
    } catch (e) {
      failed(a.launcherProblems[accountProblem(e)]);
    } finally {
      setChecking(false);
    }
  };
  const resend = async () => {
    if (sending || sent) return;
    setSending(true);
    setNote(null);
    try {
      const problem = await ipc.launcherAccountResendConfirmation();
      if (problem === null) {
        setSent(true);
        setNote({ icon: 'check', text: c.resent });
      } else if (problem === 'email_no_mail') {
        // The last letter came back meanwhile: the address is put right instead.
        setCameBack(true);
      } else failed(a.launcherProblems[problem]);
    } catch {
      failed(a.launcherProblems.server);
    } finally {
      setSending(false);
    }
  };
  const fix = () => {
    setFixing(true);
  };

  const size = whole ? 'normal' : 'small';
  const main = whole ? 'primary' : 'secondary';
  const how = bounced ? c.bounced : full ? c.full : late ? c.late : c.how;
  const said = (
    <p className={styles.said} role="status">
      {note !== null && <Icon name={note.icon} size={16} />}
      <span>{note === null ? how : note.text}</span>
    </p>
  );
  const where = address !== null && (
    <p className={styles.where}>
      <bdi dir="ltr">{address.email}</bdi>
      {!bounced && (
        <button type="button" className={styles.link} onClick={fix}>
          {c.change}
        </button>
      )}
    </p>
  );
  const buttons = bounced ? (
    // A letter to it came back: another one would too.
    <Button variant={main} size={size} onClick={fix}>
      {a.launcherFixEmail}
    </Button>
  ) : (
    <>
      <Button
        variant={main}
        size={size}
        aria-disabled={checking || undefined}
        onClick={() => void check()}
      >
        {checking ? a.launcherChecking : a.launcherCheck}
      </Button>
      {!late && (
        <Button
          size={size}
          aria-disabled={sending || sent || undefined}
          onClick={() => void resend()}
        >
          {sent && <Icon name="check" size={16} />}
          {sending ? c.sending : sent ? c.sent : c.again}
        </Button>
      )}
    </>
  );
  const dialog = fixing && (
    <EmailFixDialog
      onDone={(email) => {
        setFixing(false);
        setCameBack(false);
        setAddress({ email, bounced: false, full: false, late });
        setSent(true);
        setNote(late ? null : { icon: 'check', text: c.changed });
      }}
      onClose={() => {
        setFixing(false);
      }}
    />
  );

  if (whole)
    return (
      <div className={styles.whole}>
        <FailedCard
          calm={!bounced && note?.icon !== 'warn'}
          alert={false}
          title={c.title}
          text={text}
          actions={
            <>
              {said}
              {where}
              {buttons}
            </>
          }
        />
        {dialog}
      </div>
    );
  return (
    <div className={styles.box}>
      <Icon name="mail" size={20} />
      <p className={styles.what}>{text}</p>
      {said}
      {where}
      <div className={styles.actions}>{buttons}</div>
      {dialog}
    </div>
  );
}
