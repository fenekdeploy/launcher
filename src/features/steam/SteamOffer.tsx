import { useEffect, useId, useState } from 'react';
import { useAppInfo } from '../../app/useAppInfo';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import type { SteamState } from '../../lib/contracts';
import { ipc, saidAs } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { SteamDialog } from './SteamDialog';
import { steamStateOf } from './useSteamState';

const t = strings.steam;

/**
 * At a start on a computer: on SteamOS, once, the launcher offers its own tile
 * in Steam ("Don't ask" stops it); and when the launcher's AppImage moved, it offers to
 * point its tiles at the new place.
 */
export function SteamOffer() {
  const { state: info } = useAppInfo();
  const os = info.status === 'ready' ? ((info.info as { os?: string } | null)?.os ?? null) : null;
  const computer = os !== null && os !== 'android' && os !== 'ios';
  const [ask, setAsk] = useState<'launcher' | 'fix' | null>(null);
  const [steam, setSteam] = useState<SteamState | null>(null);
  useEffect(() => {
    if (!computer) return;
    // Cleared when the start screen goes before the core answered.
    const run = { live: true };
    const alive = () => run.live;
    void (async () => {
      const state = steamStateOf(await ipc.steamState().catch(() => null));
      if (!alive() || state === null) return;
      setSteam(state);
      if (!state.found || state.unreadable) return;
      if (state.stale > 0) {
        setAsk('fix');
        return;
      }
      const offer = await ipc.steamOffer(false).catch(() => false);
      if (alive() && offer) setAsk('launcher');
    })();
    return () => {
      run.live = false;
    };
  }, [computer]);
  if (ask === null || steam === null) return null;
  const close = () => {
    setAsk(null);
  };
  if (ask === 'fix') return <FixTiles steam={steam} onClose={close} />;
  return <LauncherOffer steam={steam} onClose={close} />;
}

function LauncherOffer({ steam, onClose }: { steam: SteamState; onClose: () => void }) {
  const [adding, setAdding] = useState(false);
  const bodyId = useId();
  if (adding)
    return (
      <SteamDialog
        target={{
          instanceId: null,
          name: `${strings.brand.name} ${strings.brand.suffix}`,
          label: 'Minecraft: Java Edition',
          mark: { kind: 'launcher' },
        }}
        mode="add"
        steam={steam}
        onDone={onClose}
        onClose={onClose}
      />
    );
  return (
    // It opens by itself: the dialog takes the focus, so a stray Enter adds nothing.
    <Dialog title={t.offerTitle} describedBy={bodyId} initialFocus="dialog" onClose={onClose}>
      <div id={bodyId} className={dialog.body}>
        <p>{t.offerBody}</p>
      </div>
      <div className={dialog.actions}>
        <Button
          variant="primary"
          size="small"
          onClick={() => {
            setAdding(true);
          }}
        >
          {t.settingsAdd}
        </Button>
        <Button
          size="small"
          onClick={() => {
            void ipc.steamOffer(true).catch(() => undefined);
            onClose();
          }}
        >
          {t.never}
        </Button>
        <Button size="small" onClick={onClose}>
          {t.notNow}
        </Button>
      </div>
    </Dialog>
  );
}

function FixTiles({ steam, onClose }: { steam: SteamState; onClose: () => void }) {
  const bodyId = useId();
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const fix = () => {
    if (pending) return;
    setPending(true);
    setProblem(null);
    ipc
      .steamFix(true)
      .then((outcome) => {
        setPending(false);
        if (outcome === 'done') onClose();
        else
          setProblem(
            outcome === 'steamOpen'
              ? t.stillOpen
              : outcome === 'unreadable'
                ? t.unreadable
                : t.failed,
          );
      })
      .catch((e: unknown) => {
        setPending(false);
        setProblem(saidAs(t.failed, e));
      });
  };
  return (
    <Dialog
      title={t.fixTitle}
      describedBy={bodyId}
      initialFocus="dialog"
      closable={!pending}
      onClose={onClose}
    >
      <div id={bodyId} className={dialog.body}>
        <p>{t.fixBody({ count: steam.stale })}</p>
        {steam.running && <p>{steam.canClose ? t.steamOpen : t.steamOpenMac}</p>}
      </div>
      {problem !== null && <Notice tone="danger">{problem}</Notice>}
      <div className={dialog.actions}>
        <Button variant="primary" size="small" aria-disabled={pending || undefined} onClick={fix}>
          {t.fix}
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
