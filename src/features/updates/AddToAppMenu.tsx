import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import type { AddedToAppMenu } from '../../lib/contracts';
import { ipc, saidAs } from '../../lib/ipc';
import { strings } from '../../lib/strings';

const t = strings.appMenu;

type Failure = Exclude<AddedToAppMenu, 'added'>;

/**
 * Linux AppImage: a launcher run from its AppImage, with no entry in the
 * application menu yet, offers once per start to add one. "Don't ask" stops it
 * for this AppImage; "Not now" or Escape until the next start.
 */
export function AddToAppMenu() {
  const [asking, setAsking] = useState(false);
  useEffect(() => {
    let live = true;
    ipc
      .appMenu()
      .then((offer) => {
        if (live && offer === 'ask') setAsking(true);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  if (!asking) return null;
  return (
    <MenuQuestion
      onClose={() => {
        setAsking(false);
      }}
    />
  );
}

export function MenuQuestion({ onClose }: { onClose: () => void }) {
  const bodyId = useId();
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<Failure | null>(null);
  const add = () => {
    if (pending) return;
    setPending(true);
    setFailure(null);
    ipc
      .addToAppMenu()
      .then((added) => {
        setPending(false);
        if (added === 'added') onClose();
        else setFailure(added);
      })
      .catch((e: unknown) => {
        saidAs(t.failed, e);
        setPending(false);
        setFailure('failed');
      });
  };
  const never = () => {
    if (pending) return;
    void ipc.declineAppMenu().catch(() => undefined);
    onClose();
  };
  return (
    // It opens by itself: the dialog takes the focus, so a stray Enter adds nothing.
    <Dialog
      title={t.title}
      describedBy={bodyId}
      initialFocus="dialog"
      closable={!pending}
      onClose={onClose}
    >
      <div id={bodyId} className={dialog.body}>
        <p>{t.body}</p>
        <p>{t.plan}</p>
      </div>
      {failure !== null && <Notice tone="danger">{t[failure]}</Notice>}
      <div className={dialog.actions}>
        <Button variant="primary" size="small" aria-disabled={pending || undefined} onClick={add}>
          {t.add}
        </Button>
        <Button size="small" aria-disabled={pending || undefined} onClick={never}>
          {t.never}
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
