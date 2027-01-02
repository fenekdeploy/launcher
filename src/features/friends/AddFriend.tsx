import { ErrorLine } from '../../components/ErrorLine';
import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import forms from '../../components/forms.module.css';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { focusLost } from './focus';
import styles from './Friends.module.css';
import { BringFriend } from './BringFriend';
import { useAction } from './useAction';

const t = strings.friends;
/** The longest nick the friends service takes. */
const NICK_MAX = 32;

/**
 * Add a friend by nick: the field, Send request, and what came of it. With `focusNow`
 * (Add a friend in the sheet's head was pressed) the field takes the focus once.
 */
export function AddFriend({
  focusNow = false,
  onFocused,
}: {
  focusNow?: boolean;
  onFocused?: () => void;
}) {
  const [nick, setNick] = useState('');
  const [notice, setNotice] = useState<string | null>(null);
  /** The nick no one has, until another is asked for. */
  const [asked, setAsked] = useState('');
  const action = useAction();
  const missing = action.problem === 'no_such_nick';
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!focusNow) return;
    input.current?.focus();
    onFocused?.();
  }, [focusNow, onFocused]);
  const busy = action.pending || undefined;
  return (
    <div className={styles.addFriend}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const wanted = nick.trim();
          if (wanted.length === 0 || action.pending) return;
          const by = document.activeElement;
          setNotice(null);
          setAsked(wanted);
          void action
            .run(() => ipc.friendsRequest(wanted))
            .then((result) => {
              if (result === null) return;
              setNotice(
                result === 'friends' ? t.nowFriends({ nick: wanted }) : t.sent({ nick: wanted }),
              );
              // The emptied field turns Add off: the focus, if still on it, goes to the
              // field for the next nick. Where the player went meanwhile, it stays.
              if (document.activeElement === by || focusLost()) input.current?.focus();
              setNick('');
            });
        }}
      >
        <Field label={t.addLabel} hint={t.addHint}>
          {(props) => (
            <div className={styles.inline}>
              <input
                {...props}
                ref={input}
                className={forms.input}
                value={nick}
                maxLength={NICK_MAX}
                autoComplete="off"
                spellCheck={false}
                dir="ltr"
                onChange={(event) => {
                  setNick(event.target.value);
                }}
              />
              <Button type="submit" disabled={nick.trim().length === 0} aria-disabled={busy}>
                {t.add}
              </Button>
            </div>
          )}
        </Field>
      </form>
      {notice !== null && (
        <p className={styles.success} role="status">
          {notice}
        </p>
      )}
      {action.error !== null && !missing && (
        <ErrorLine className={styles.error}>{action.error}</ErrorLine>
      )}
      <BringFriend missing={missing ? asked : null} />
    </div>
  );
}
