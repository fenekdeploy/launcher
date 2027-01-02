import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import row from '../../components/ButtonRow.module.css';
import { Dialog } from '../../components/Dialog';
import { ErrorLine } from '../../components/ErrorLine';
import type { FriendsProblem, FriendsView, InviteHost } from '../../lib/contracts';
import { friendsProblem, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { usePlayerHeads } from '../skins/usePlayerHeads';
import styles from './BringFriend.module.css';
import { inviteAnswered, useCameBy, type CameBy } from './cameBy';
import { PlayerHead } from './People';
import { useAction } from './useAction';
import { problemText } from './useFriends';

const t = strings.friends.bring;

/** What someone who came by a friend's invite sees once they are signed in. Signed
 * out or with an email not confirmed yet, the friends sheet opens, where they do it. */
export function InvitedBy({ view, onSignIn }: { view: FriendsView; onSignIn: () => void }) {
  const came = useCameBy();
  const ready = view.signedIn && view.problem === null && view.me !== null;
  const signIn = useRef(onSignIn);
  useEffect(() => {
    signIn.current = onSignIn;
  });
  const at = came?.at ?? null;
  const held = !view.signedIn || view.problem === 'email_not_confirmed';
  useEffect(() => {
    // Only for a link just pressed: a later start does not open the sheet by itself.
    if (at !== null && held && Date.now() - at < 60_000) signIn.current();
  }, [at, held]);
  if (came === null || !ready) return null;
  return <Question key={came.at} came={came} />;
}

/** Problems that pass (`limit` is the day's joins, a confirmed email comes later): the
 * invite stays for the next start. */
const PASSING: readonly FriendsProblem[] = [
  'network',
  'server',
  'signed_out',
  'too_many',
  'limit',
  'email_not_confirmed',
];

function Question({ came }: { came: CameBy }) {
  const [host, setHost] = useState<InviteHost | null>(null);
  const [problem, setProblem] = useState<FriendsProblem | null>(null);
  const [hidden, setHidden] = useState(false);
  const action = useAction();
  useEffect(() => {
    let gone = false;
    ipc
      .friendsInviteLook(came.code)
      .then((found) => {
        if (gone) return;
        setHost(found);
        if (!found.friends) ipc.statsInvite('asked');
      })
      .catch((e: unknown) => {
        if (!gone) setProblem(friendsProblem(e));
      });
    return () => {
      gone = true;
    };
  }, [came.code]);
  const heads = usePlayerHeads(host === null ? [] : [host.nick]);
  if (hidden) return null;
  if (problem !== null || host?.friends === true) {
    const close = () => {
      if (problem !== null && PASSING.includes(problem)) setHidden(true);
      else inviteAnswered();
    };
    return (
      <Dialog
        title={problem === null ? t.friendsAlready({ nick: host?.nick ?? '' }) : t.badTitle}
        onClose={close}
      >
        {problem !== null && <p className={styles.askText}>{problemText(problem)}</p>}
        <div className={row.row}>
          <Button variant="primary" onClick={close}>
            {t.ok}
          </Button>
        </div>
      </Dialog>
    );
  }
  if (host === null) return null;
  const decline = () => {
    ipc.statsInvite('declined');
    inviteAnswered();
  };
  // Closed after "Add friend" did not work: no "no". What may work later is asked again at
  // the next start.
  const close = () => {
    if (action.problem === null) decline();
    else if (PASSING.includes(action.problem)) setHidden(true);
    else inviteAnswered();
  };
  return (
    <Dialog
      title={t.askTitle({ nick: host.nick })}
      onClose={close}
      initialFocus="dialog"
      closable={!action.pending}
    >
      <div className={styles.ask}>
        <PlayerHead nick={host.nick} heads={heads} size={72} />
        <p className={styles.askText}>{t.askText}</p>
      </div>
      {action.error !== null && <ErrorLine>{action.error}</ErrorLine>}
      <div className={row.row}>
        <Button
          variant="primary"
          disabled={action.pending}
          onClick={() => {
            void action
              .run(() => ipc.friendsInviteJoin(came.code).then(() => true))
              .then((joined) => {
                if (joined !== true) return;
                ipc.statsInvite('added');
                inviteAnswered();
              });
          }}
        >
          {t.askYes}
        </Button>
        <Button disabled={action.pending} onClick={close}>
          {t.askNo}
        </Button>
      </div>
    </Dialog>
  );
}
