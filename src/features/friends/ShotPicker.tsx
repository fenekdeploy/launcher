import { ErrorLine } from '../../components/ErrorLine';
import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { ChatMessage, Screenshot } from '../../lib/contracts';
import { ipc, shotProblem } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { galleryUrl } from '../gallery/galleryUrl';
import { onPhone } from '../instances/onPhone';
import styles from './Friends.module.css';
import { shotProblemText } from './shot';

const t = strings.friends.shot;
/** Screenshots the window offers: the newest of every installation together. */
const OFFERED = 9;

interface Offered {
  instanceId: string;
  shot: Screenshot;
}

type Shots = { state: 'loading' } | { state: 'failed' } | { state: 'ready'; shots: Offered[] };

/**
 * The composer's camera ("Screenshot to a friend"): the newest screenshots of every
 * installation, and one press sends one into this chat. Older ones are sent from the
 * gallery.
 */
export function ShotPicker({
  room,
  onSent,
}: {
  room: string;
  onSent: (message: ChatMessage) => void;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const panelId = useId();
  const close = useCallback((focusBack: boolean) => {
    setOpen(false);
    if (focusBack) button.current?.focus();
  }, []);
  return (
    <div className={styles.shotAttach}>
      <Button
        ref={button}
        variant="ghost"
        className={styles.shotAttachButton}
        aria-label={t.attach}
        title={t.attach}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        onClick={() => {
          setOpen((now) => !now);
        }}
      >
        <Icon name="camera" size={18} />
      </Button>
      {open && (
        <Panel
          id={panelId}
          room={room}
          anchor={button}
          onClose={close}
          onSent={(message) => {
            onSent(message);
            close(false);
          }}
        />
      )}
    </div>
  );
}

function Panel({
  id,
  room,
  anchor,
  onClose,
  onSent,
}: {
  id: string;
  room: string;
  anchor: React.RefObject<HTMLButtonElement | null>;
  onClose: (focusBack: boolean) => void;
  onSent: (message: ChatMessage) => void;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const [shots, setShots] = useState<Shots>({ state: 'loading' });
  const [sending, setSending] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    ipc
      .listScreenshots()
      .then((gallery) => {
        if (!live) return;
        const all = gallery.installations.flatMap((installation) =>
          installation.screenshots.map((shot) => ({ instanceId: installation.instanceId, shot })),
        );
        all.sort((a, b) => b.shot.takenAt.localeCompare(a.shot.takenAt));
        setShots({ state: 'ready', shots: all.slice(0, OFFERED) });
      })
      .catch(() => {
        if (live) setShots({ state: 'failed' });
      });
    return () => {
      live = false;
    };
  }, []);

  // A press elsewhere closes it; Escape too, and the focus goes back to the camera.
  useEffect(() => {
    const outside = (event: PointerEvent) => {
      const at = event.target as Node | null;
      if (anchor.current?.contains(at) || panel.current?.contains(at)) return;
      onClose(false);
    };
    document.addEventListener('pointerdown', outside);
    return () => {
      document.removeEventListener('pointerdown', outside);
    };
  }, [anchor, onClose]);

  // The focus goes to the newest screenshot once they are listed.
  const ready = shots.state;
  useEffect(() => {
    panel.current?.querySelector<HTMLElement>('button')?.focus();
  }, [ready]);

  const send = (offered: Offered) => {
    if (sending !== null) return;
    const key = `${offered.instanceId}/${offered.shot.file}`;
    setSending(key);
    setProblem(null);
    ipc
      .shotSend(room, offered.instanceId, offered.shot.file)
      .then(onSent)
      .catch((e: unknown) => {
        setProblem(shotProblemText(shotProblem(e)));
      })
      .finally(() => {
        setSending(null);
      });
  };

  return (
    <div
      ref={panel}
      id={id}
      className={styles.shotPicker}
      role="dialog"
      aria-labelledby={titleId}
      aria-busy={sending !== null || undefined}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.stopPropagation();
          onClose(true);
        }
      }}
    >
      <p id={titleId} className={styles.shotPickerTitle}>
        {t.recent}
      </p>
      {shots.state === 'loading' && <p className={styles.muted}>{t.loadingShots}</p>}
      {shots.state === 'failed' && <p className={styles.error}>{t.problems.server}</p>}
      {shots.state === 'ready' && shots.shots.length === 0 && (
        <p className={styles.muted}>{onPhone() ? t.noShotsPhone : t.noShots}</p>
      )}
      {shots.state === 'ready' && shots.shots.length > 0 && (
        <ul className={styles.shotGrid}>
          {shots.shots.map((offered) => {
            const key = `${offered.instanceId}/${offered.shot.file}`;
            const date = new Date(offered.shot.takenAt).toLocaleString(numberLocale());
            return (
              <li key={key}>
                <button
                  type="button"
                  aria-label={t.shotFrom({ date })}
                  aria-disabled={sending !== null || undefined}
                  onClick={() => {
                    send(offered);
                  }}
                >
                  <img src={galleryUrl('thumb', offered.instanceId, offered.shot)} alt="" />
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {sending !== null && (
        <p className={styles.muted} role="status">
          {t.sending}
        </p>
      )}
      {problem !== null && <ErrorLine className={styles.error}>{problem}</ErrorLine>}
    </div>
  );
}
