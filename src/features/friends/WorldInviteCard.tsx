import { type RefObject, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { worldsErrorText } from '../worlds/useWorlds';
import { focusLost } from './focus';
import { known, look, looking, mayLookByItself, type Looked } from './inviteLooks';
import styles from './Friends.module.css';
import { markStep } from '../../lib/onboarding';
import { gameVersionName } from '../../lib/format';

const t = strings.friends;
/** True once the element has come into view; at once where that cannot be told. */
function useSeen(element: RefObject<HTMLElement | null>): boolean {
  const [seen, setSeen] = useState(() => typeof IntersectionObserver === 'undefined');
  useEffect(() => {
    const node = element.current;
    if (seen || node === null) return;
    const observer = new IntersectionObserver((records) => {
      if (records.some((record) => record.isIntersecting)) setSeen(true);
    });
    observer.observe(node);
    return () => {
      observer.disconnect();
    };
  }, [element, seen]);
  return seen;
}

/**
 * An invite to a world in the chat. Once in view the card shows what the world is (its
 * name, version, mods and whether it is open now); the invited player joins the room
 * with a press and Worlds opens on it. The one who sent it can open the room. When the
 * card may not look by itself, or looking failed, a press on Look asks.
 */
export function WorldInviteCard({
  code,
  from,
  mine,
  onOpen,
}: {
  code: string;
  from: string;
  mine: boolean;
  /** Shows the room in Worlds. */
  onOpen: (room: string) => void;
}) {
  const card = useRef<HTMLDivElement>(null);
  const seen = useSeen(card);
  // What is known shows at once; nothing flickers on a chat opened again.
  const [result, setResult] = useState<Looked | null>(() => known(code));
  // No look to spare: the card waits for a press.
  const [waiting, setWaiting] = useState(false);
  const [asked, setAsked] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const live = useRef(true);
  // The focus is on one of the card's buttons, which may go when the answer comes.
  const hadFocus = useRef(false);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);

  // Once in view: what is known, else a look of its own while there are looks to spare.
  useEffect(() => {
    if (!seen) return;
    const spare = known(code) !== null || looking.has(code) || mayLookByItself();
    let on = true;
    void (spare ? look(code) : Promise.resolve(null)).then((next) => {
      if (!on) return;
      if (next === null) setWaiting(true);
      else setResult(next);
    });
    return () => {
      on = false;
    };
  }, [seen, code]);

  // Look went with the answer (the facts came, or the code was refused): the focus goes
  // to what the card offers now, or to the card itself. In the same commit, before it is
  // painted: the page never shows with the focus dropped on it.
  useLayoutEffect(() => {
    if (!hadFocus.current || !focusLost()) return;
    hadFocus.current = false;
    (card.current?.querySelector<HTMLElement>('button') ?? card.current)?.focus();
  }, [result]);

  const ask = () => {
    if (asked) return;
    setAsked(true);
    void look(code)
      .then((next) => {
        if (live.current) setResult(next);
      })
      .finally(() => {
        if (live.current) setAsked(false);
      });
  };

  const preview = result !== null && 'preview' in result ? result.preview : null;
  const refused = result !== null && 'refused' in result ? result.refused : null;
  const failed = result !== null && 'failed' in result ? result.failed : null;
  const join = () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    ipc
      .worldsRedeem(code)
      .then((room) => {
        markStep('world');
        onOpen(room.id);
      })
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
      })
      .finally(() => {
        setBusy(false);
      });
  };

  return (
    <div
      ref={card}
      className={styles.card}
      // Takes the focus when the button that had it went with the answer.
      tabIndex={-1}
      onFocus={() => {
        hadFocus.current = true;
      }}
      onBlur={(event) => {
        const next = event.relatedTarget;
        if (next instanceof Node && event.currentTarget.contains(next)) return;
        // Gone elsewhere, or to nothing while the button stays (a press on text).
        const target = event.target;
        queueMicrotask(() => {
          if (next !== null || target.isConnected) hadFocus.current = false;
        });
      }}
    >
      <p className={styles.cardTitle}>
        {mine ? t.youInvitedWorld : t.invitedToWorld({ nick: from })}
      </p>
      {preview !== null && (
        <p className={styles.cardFacts}>
          <span dir="auto">
            {preview.mods === null
              ? t.worldFacts({ name: preview.name, version: gameVersionName(preview.minecraft) })
              : t.worldFactsMods({
                  name: preview.name,
                  version: gameVersionName(preview.minecraft),
                  mods: preview.mods,
                })}
          </span>
          {preview.hosting && (
            <span className={styles.presence} data-online="true">
              <span className={styles.dot} aria-hidden="true" />
              <span className={styles.presenceText}>{t.worldOpen}</span>
            </span>
          )}
        </p>
      )}
      {(refused ?? failed) !== null && <p className={styles.muted}>{refused ?? failed}</p>}
      {/* A code the service refused (expired, used up) offers nothing to press. */}
      {refused === null && (
        <div className={styles.inline}>
          {mine && preview !== null && (
            <Button
              size="small"
              variant="ghost"
              onClick={() => {
                onOpen(preview.room);
              }}
            >
              {t.openRoom}
            </Button>
          )}
          {!mine && (
            <Button size="small" variant="primary" aria-disabled={busy || undefined} onClick={join}>
              {strings.worlds.code.accept}
            </Button>
          )}
          {preview === null && (waiting || failed !== null) && (
            <Button size="small" variant="ghost" aria-disabled={asked || undefined} onClick={ask}>
              {strings.worlds.code.look}
            </Button>
          )}
        </div>
      )}
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
