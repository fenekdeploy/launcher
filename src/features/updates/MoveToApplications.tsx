import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import type { AppPlace, MovedToApplications } from '../../lib/contracts';
import { ipc, saidAs } from '../../lib/ipc';
import { strings } from '../../lib/strings';

const t = strings.moveToApplications;

type Failure = Exclude<MovedToApplications, 'opening' | 'notMisplaced'>;

/**
 * macOS: a launcher opened straight from its disk image, or from the
 * temporary folder macOS runs a downloaded app from, offers to move itself into
 * «Applications», where it can update itself. It opens by itself once per start;
 * "Not now" or Escape closes it until the next one.
 */
export function MoveToApplications() {
  const [place, setPlace] = useState<AppPlace | null>(null);
  useEffect(() => {
    let live = true;
    ipc
      .appPlace()
      .then((where) => {
        if (live) setPlace(where);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  if (place === null) return null;
  return (
    <Question
      place={place}
      onClose={() => {
        setPlace(null);
      }}
    />
  );
}

export function Question({ place, onClose }: { place: AppPlace; onClose: () => void }) {
  const bodyId = useId();
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<Failure | null>(null);
  const move = () => {
    if (pending) return;
    setPending(true);
    setFailure(null);
    ipc
      .moveToApplications()
      .then((moved) => {
        // 'opening': this launcher quits and the one in «Applications» opens.
        if (moved === 'opening') return;
        setPending(false);
        if (moved === 'notMisplaced') onClose();
        else setFailure(moved);
      })
      .catch((e: unknown) => {
        saidAs(t.copyFailed, e);
        setPending(false);
        setFailure('copyFailed');
      });
  };
  const image = place === 'diskImage';
  return (
    // It opens by itself: the dialog takes the focus, so a stray Enter moves nothing.
    <Dialog
      title={t.title}
      describedBy={bodyId}
      initialFocus="dialog"
      closable={!pending}
      onClose={onClose}
    >
      <div id={bodyId} className={dialog.body}>
        <p>{image ? t.fromImage : t.fromTranslocation}</p>
        <p>{image ? t.planImage : t.planTranslocation}</p>
      </div>
      {failure !== null && <Notice tone="danger">{t[failure]}</Notice>}
      <div className={dialog.actions}>
        <Button variant="primary" size="small" aria-disabled={pending || undefined} onClick={move}>
          {t.move}
        </Button>
        <Button
          size="small"
          aria-disabled={pending || undefined}
          onClick={() => {
            if (!pending) onClose();
          }}
        >
          {t.notNow}
        </Button>
      </div>
    </Dialog>
  );
}
