import { useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { ModSafetyDialog } from '../mods/ModSafetyDialog';
import { backToGame, type GameAddOutcome, pickForGame } from './gameAdd';

/**
 * What `pickForGame` left: a mod's safety question, or why the file did not go in with a
 * way to pick another. Either ends back in the game.
 */
export function GameAddFile({
  outcome,
  onChange,
}: {
  outcome: GameAddOutcome | null;
  onChange: (next: GameAddOutcome | null) => void;
}) {
  const [busy, setBusy] = useState(false);
  const t = strings.phoneFiles.fromGame;
  if (outcome === null) return null;
  const done = () => {
    onChange(null);
    backToGame();
  };
  const { prompt, error, request } = outcome;
  return (
    <>
      {error !== undefined && (
        <Dialog title={t.title} onClose={done} closable={!busy} sheet>
          <Notice tone="danger">{error}</Notice>
          <div className={dialog.actions}>
            <Button
              variant="primary"
              disabled={busy}
              onClick={() => {
                setBusy(true);
                void pickForGame(request).then((next) => {
                  setBusy(false);
                  onChange(next);
                });
              }}
            >
              {t.another}
            </Button>
            <Button disabled={busy} onClick={done}>
              {t.back}
            </Button>
          </div>
        </Dialog>
      )}
      {prompt !== undefined && (
        <ModSafetyDialog
          mode="add"
          prompt={prompt}
          onClose={() => {
            if (prompt.token !== '') {
              void ipc.modsSafetyConfirm(prompt.token, 'cancel').catch(() => undefined);
            }
            done();
          }}
          onResolve={async (choice) => {
            if (prompt.token !== '') await ipc.modsSafetyConfirm(prompt.token, choice);
            done();
          }}
        />
      )}
    </>
  );
}
