import { useEffect, useRef, useState } from 'react';
import { MoreMenu } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { ErrorLine } from '../../components/ErrorLine';
import { Icon } from '../../components/Icon';
import type { FriendInvite, InvitePlace } from '../../lib/contracts';
import { friendsProblem, ipc, onInviteChanged } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { serverQrSvg, svgUrl } from '../servers/monitor/qrPicture';
import { inOrder } from './inOrder';
import { InviteReward } from './InviteRewards';
import styles from './BringFriend.module.css';
import { problemText } from './useFriends';

const t = strings.friends.bring;

/** What the last press came to, said under the buttons. */
type Done = 'copied' | 'renewed' | { paste: keyof typeof t.places };

/** Invites someone who has no Fenek account yet: the player's own link, sent
 * anywhere. `missing` is the nick no one has, when one was just asked for. */
export function BringFriend({ missing }: { missing: string | null }) {
  const [invite, setInvite] = useState<FriendInvite | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tries, setTries] = useState(0);
  const [done, setDone] = useState<Done | null>(null);
  const [qr, setQr] = useState(false);
  /** One change at a time: the answers of two could come the other way round. */
  const renewing = useRef(false);
  const [turns] = useState(inOrder);
  useEffect(() => {
    let gone = false;
    turns
      .read(() => ipc.friendsInvite())
      .then((mine) => {
        if (gone) return;
        if (mine !== null) setInvite(mine);
        ipc.statsInvite('shown');
      })
      .catch(() => {
        if (!gone) setError(t.failed);
      });
    return () => {
      gone = true;
    };
  }, [tries, turns]);

  useEffect(
    () =>
      onInviteChanged(() => {
        turns
          .read(() => ipc.friendsInvite())
          .then((mine) => {
            if (mine !== null) setInvite(mine);
          })
          .catch(() => undefined);
      }),
    [turns],
  );

  const waits = invite === null;
  const message = invite === null ? '' : t.message({ url: invite.link });
  const fail = (e: unknown) => {
    const text = problemText(friendsProblem(e));
    setDone(null);
    setError(text);
    return text;
  };
  /** Both ways of sending come to what went wrong, or null. */
  const copy = (then: 'copied' | { paste: keyof typeof t.places }) => {
    setError(null);
    return navigator.clipboard
      .writeText(message)
      .then(() => {
        setDone(then);
        ipc.statsInvite(typeof then === 'string' ? 'copied' : then.paste);
        return null;
      })
      .catch(() => {
        setDone(null);
        setError(t.copyFailed);
        return t.copyFailed;
      });
  };
  const send = (place: InvitePlace | null): Promise<string | null> => {
    if (invite === null) return Promise.resolve(null);
    setError(null);
    setDone(null);
    return ipc
      .friendsInviteSend(invite.code, message, place)
      .then(() => {
        ipc.statsInvite(place ?? 'sheet');
        return null;
      })
      .catch(fail);
  };
  const renew = () => {
    if (renewing.current) return;
    renewing.current = true;
    setError(null);
    turns
      .change(() => ipc.friendsInvite(true))
      .then((mine) => {
        setInvite(mine);
        setDone('renewed');
      })
      .catch(fail)
      .finally(() => {
        renewing.current = false;
      });
  };
  const toggleQr = () => {
    if (!qr) ipc.statsInvite('qr');
    setQr(!qr);
  };
  return (
    <section className={styles.card} data-missing={missing !== null || undefined}>
      <div className={styles.head}>
        <span className={styles.mark} aria-hidden="true">
          <Icon name={missing === null ? 'users' : 'search'} size={18} />
        </span>
        <span className={styles.words} role="status">
          <span className={styles.title}>
            {missing === null ? t.title : t.noneTitle({ nick: missing })}
          </span>
          <span className={styles.text}>{missing === null ? t.text : t.noneText}</span>
        </span>
      </div>
      {invite === null && error !== null ? (
        <div className={styles.failed}>
          <ErrorLine>{error}</ErrorLine>
          <Button
            size="small"
            onClick={() => {
              setError(null);
              setTries(tries + 1);
            }}
          >
            {t.retry}
          </Button>
        </div>
      ) : onPhone() ? (
        <div className={styles.phone}>
          <Button
            variant="primary"
            disabled={waits}
            onClick={() => {
              void send(null);
            }}
          >
            <Icon name="share" size={18} />
            {t.send}
          </Button>
          <Button
            aria-label={t.copy}
            disabled={waits}
            onClick={() => {
              void copy('copied');
            }}
          >
            <Icon name={done === 'copied' ? 'check' : 'copy'} size={18} />
          </Button>
          <Button aria-label={t.qr} aria-expanded={qr} disabled={waits} onClick={toggleQr}>
            <Icon name="qr" size={18} />
          </Button>
        </div>
      ) : (
        <>
          <div className={styles.link}>
            <code dir="ltr">{invite?.link.replace('https://', '') ?? 'fenek.to/i/…'}</code>
            <Button
              variant="primary"
              size="small"
              disabled={waits}
              onClick={() => {
                void copy('copied');
              }}
            >
              <Icon name={done === 'copied' ? 'check' : 'copy'} size={16} />
              {done === 'copied' ? t.copied : t.copy}
            </Button>
          </div>
          <div className={styles.places}>
            {invite?.places.map(({ place, opens }) => (
              <button
                key={place}
                type="button"
                className={styles.place}
                onClick={() => {
                  if (opens) void send(place);
                  else void copy({ paste: place });
                }}
              >
                <Icon name={place} size={22} />
                <span>{t.places[place]}</span>
              </button>
            ))}
            <button
              type="button"
              className={styles.place}
              disabled={waits}
              onClick={() => {
                void copy({ paste: 'discord' });
              }}
            >
              <Icon name="discord" size={22} />
              <span>{t.places.discord}</span>
            </button>
            <button
              type="button"
              className={styles.place}
              disabled={waits}
              aria-expanded={qr}
              onClick={toggleQr}
            >
              <Icon name="qr" size={22} />
              <span>{t.qr}</span>
            </button>
          </div>
        </>
      )}
      {invite !== null && error !== null && <ErrorLine>{error}</ErrorLine>}
      {done !== null && (
        <p className={styles.done} role="status">
          <Icon name="check" size={16} />
          {done === 'copied'
            ? t.copiedHint
            : done === 'renewed'
              ? t.renewed
              : t.pasteHint({ app: t.places[done.paste] })}
        </p>
      )}
      {qr && invite !== null && (
        <div className={styles.qr}>
          <img src={svgUrl(serverQrSvg(invite.link, 148, t.qr) ?? '')} alt={t.qr} />
          <span className={styles.text}>{t.qrHint}</span>
        </div>
      )}
      {invite !== null && invite.opened > 0 && (
        <div className={styles.came}>
          <span>{t.came({ opened: invite.opened, friends: invite.joined })}</span>
          <MoreMenu
            label={t.more}
            ariaLabel={t.more}
            icon={<Icon name="more" size={18} />}
            iconOnly
            caret={false}
            current={false}
            buttonClassName={styles.more}
            entries={[{ kind: 'item', key: 'fresh', label: t.fresh, onSelect: renew }]}
          />
        </div>
      )}
      {invite !== null && (
        <div className={styles.came}>
          <InviteReward invite={invite} onSend={() => (onPhone() ? send(null) : copy('copied'))} />
          {invite.opened === 0 && (
            <MoreMenu
              label={t.more}
              ariaLabel={t.more}
              icon={<Icon name="more" size={18} />}
              iconOnly
              caret={false}
              current={false}
              buttonClassName={styles.more}
              entries={[{ kind: 'item', key: 'fresh', label: t.fresh, onSelect: renew }]}
            />
          )}
        </div>
      )}
    </section>
  );
}
