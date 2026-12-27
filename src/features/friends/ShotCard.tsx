import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import a11y from '../../components/a11y.module.css';
import type { ChatMessage, ShotProblem } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc, onShotReady, shotProblem } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import styles from './Friends.module.css';
import { type ShotFacts, shotProblemText } from './shot';
import { onPhone } from '../instances/onPhone';

const t = strings.friends.shot;

/** Pictures already shown, by message, so a chat opened again shows them at once. */
const shown = new Map<number, string>();
const SHOWN_MAX = 40;
/** And at most this many characters of them: a phone closes a launcher that holds too much. */
const SHOWN_CHARS = 48 * 1024 * 1024;

function remember(message: number, picture: string): void {
  shown.delete(message);
  shown.set(message, picture);
  let chars = 0;
  for (const url of shown.values()) chars += url.length;
  for (const [oldest, url] of shown) {
    // The newest stays, whatever its size.
    if (oldest === message || (shown.size <= SHOWN_MAX && chars <= SHOWN_CHARS)) break;
    shown.delete(oldest);
    chars -= url.length;
  }
}

/** Where a shot is: its picture is shown, it waits for its sender, or why it is not here. */
type State =
  | { state: 'loading' }
  | { state: 'ready'; picture: string }
  | { state: 'waiting' }
  /** Mine, and the core has no copy to show: its card has no picture. */
  | { state: 'none' }
  | { state: 'problem'; problem: ShotProblem };

/** How long «Copied» stays on the button. */
const COPIED_MS = 2000;

/** Problems another try can mend. */
const RETRY: ReadonlySet<ShotProblem> = new Set(['network', 'server', 'tooMany']);

function useShot(message: number, mine: boolean): { read: State; retry: () => void } {
  const [tries, setTries] = useState(0);
  const [read, setRead] = useState<{ for: string; read: State } | null>(null);
  const asked = `${String(message)} ${String(tries)}`;
  useEffect(() => {
    let live = true;
    const set = (next: State) => {
      if (live) setRead({ for: asked, read: next });
    };
    const picture = () =>
      ipc.shotPicture(message).then((url) => {
        remember(message, url);
        set({ state: 'ready', picture: url });
      });
    const had = shown.get(message);
    if (had !== undefined) {
      set({ state: 'ready', picture: had });
      return () => {
        live = false;
      };
    }
    // A friend's shot that waited for its sender came.
    const stop = onShotReady((ready) => {
      if (ready.message === message) {
        picture().catch((e: unknown) => {
          set({ state: 'problem', problem: shotProblem(e) });
        });
      }
    });
    if (mine) {
      // My own: the core shows the copy it keeps while it is kept.
      picture().catch(() => {
        set({ state: 'none' });
      });
    } else {
      ipc
        .shotFetch(message)
        .then(async (fetched) => {
          if (fetched === 'ready') await picture();
          else set({ state: 'waiting' });
        })
        .catch((e: unknown) => {
          set({ state: 'problem', problem: shotProblem(e) });
        });
    }
    return () => {
      live = false;
      stop();
    };
  }, [asked, message, mine]);
  return {
    read: read?.for === asked ? read.read : { state: 'loading' },
    retry: () => {
      setTries((n) => n + 1);
    },
  };
}

/**
 * A screenshot in a chat ("Screenshot to a friend", variant A), in place of a bubble. A
 * friend's is fetched from its sender's launcher when the card is shown; until then the
 * card says who it waits for. Mine says whether it reached them. Pressed, the picture
 * opens at full size, where a friend's can be copied or saved: nothing received is saved
 * anywhere else.
 */
export function ShotCard({
  message,
  facts,
  mine,
  from,
  peer,
  others,
}: {
  message: ChatMessage;
  facts: ShotFacts;
  mine: boolean;
  /** Its sender's nick. */
  from: string;
  /** In a chat of two, the friend: who mine waits for. */
  peer: { nick: string; online: boolean } | null;
  /** How many others are in the room. */
  others: number;
}) {
  const { read, retry } = useShot(message.id, mine);
  const [open, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const title = mine ? t.mine : t.from({ nick: from });
  const got = message.fetchedBy?.length ?? 0;
  const ratio = `${String(facts.width)} / ${String(facts.height)}`;

  const line = mine
    ? got > 0 && (peer !== null || got >= others)
      ? { icon: 'check' as const, text: t.delivered }
      : got > 0
        ? { icon: 'check' as const, text: t.deliveredSome({ got, count: others }) }
        : peer !== null && !peer.online
          ? { icon: 'clock' as const, text: t.waitFor({ nick: peer.nick }) }
          : { icon: 'clock' as const, text: t.notYet }
    : read.state === 'waiting'
      ? { icon: 'clock' as const, text: t.comingFrom({ nick: from }) }
      : read.state === 'problem'
        ? { icon: 'warn' as const, text: shotProblemText(read.problem) }
        : read.state === 'loading'
          ? { icon: null, text: t.loading }
          : null;

  return (
    <div className={[styles.card, styles.shotCard].join(' ')}>
      <p className={styles.cardTitle}>{title}</p>
      {read.state === 'ready' ? (
        <button
          ref={opener}
          type="button"
          className={styles.shotPicture}
          style={{ aspectRatio: ratio }}
          aria-label={t.open}
          onClick={() => {
            setOpen(true);
          }}
        >
          <img src={read.picture} alt="" />
        </button>
      ) : (
        <div
          className={[styles.shotPicture, styles.shotEmpty].join(' ')}
          style={{ aspectRatio: ratio }}
        >
          <Icon name="image" size={28} />
        </div>
      )}
      <p className={styles.shotLine}>
        {line === null ? (
          <span dir="ltr">
            {t.facts({ size: formatBytes(facts.size), width: facts.width, height: facts.height })}
          </span>
        ) : (
          <>
            {line.icon !== null && <Icon name={line.icon} size={14} />}
            <span>{line.text}</span>
          </>
        )}
      </p>
      {read.state === 'problem' && RETRY.has(read.problem) && (
        <Button size="small" variant="ghost" className={styles.shotRetry} onClick={retry}>
          {t.retry}
        </Button>
      )}
      {open && read.state === 'ready' && (
        <ShotViewer
          message={message.id}
          title={title}
          picture={read.picture}
          canSave={!mine}
          returnFocus={opener}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </div>
  );
}

function ShotViewer({
  message,
  title,
  picture,
  canSave,
  returnFocus,
  onClose,
}: {
  message: number;
  title: string;
  picture: string;
  canSave: boolean;
  returnFocus: React.RefObject<HTMLButtonElement | null>;
  onClose: () => void;
}) {
  const [saving, setSaving] = useState(false);
  const [copying, setCopying] = useState(false);
  const [copied, setCopied] = useState(false);
  // What the last action did; «Copied» is shown on its button, so only read out.
  const [note, setNote] = useState<{ text: string; failed: boolean; quiet?: boolean } | null>(null);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => {
      setCopied(false);
      setNote((now) => (now?.text === t.copied ? null : now));
    }, COPIED_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [copied]);
  const copy = () => {
    if (copying) return;
    setCopying(true);
    setNote(null);
    ipc
      .shotCopy(message)
      .then(() => {
        setCopied(true);
        setNote({ text: t.copied, failed: false, quiet: true });
      })
      .catch((e: unknown) => {
        setNote({ text: shotProblemText(shotProblem(e)), failed: true });
      })
      .finally(() => {
        setCopying(false);
      });
  };
  /** With `share`, a phone's share sheet takes the picture instead of a save. */
  const save = (share = false) => {
    if (saving) return;
    setSaving(true);
    setNote(null);
    ipc
      .shotSave(message, t.saveTitle, share)
      .then((name) => {
        if (name !== null && !share) setNote({ text: t.saved({ name }), failed: false });
      })
      .catch((e: unknown) => {
        setNote({ text: shotProblemText(shotProblem(e)), failed: true });
      })
      .finally(() => {
        setSaving(false);
      });
  };
  return (
    <Dialog title={title} onClose={onClose} full returnFocus={returnFocus}>
      <figure className={styles.shotFigure}>
        <img className={styles.shotFull} src={picture} alt={title} />
      </figure>
      <footer className={styles.shotActions}>
        <div className={styles.shotActionGroup}>
          {canSave && (
            <Button
              size="small"
              variant="primary"
              aria-disabled={saving || undefined}
              onClick={() => {
                save();
              }}
            >
              <Icon name="downloads" size={18} />
              {saving ? t.saving : t.save}
            </Button>
          )}
          {canSave && onPhone() && (
            <Button
              size="small"
              aria-disabled={saving || undefined}
              onClick={() => {
                save(true);
              }}
            >
              <Icon name="share" size={18} />
              {strings.phoneFiles.share}
            </Button>
          )}
          {canSave && (
            <Button size="small" aria-disabled={copying || undefined} onClick={copy}>
              <Icon name={copied ? 'check' : 'copy'} size={18} />
              {copied ? t.copied : t.copy}
            </Button>
          )}
          <span
            className={
              note?.quiet === true
                ? a11y.visuallyHidden
                : note?.failed === true
                  ? styles.error
                  : styles.muted
            }
            role="status"
          >
            {note?.text}
          </span>
        </div>
      </footer>
    </Dialog>
  );
}
