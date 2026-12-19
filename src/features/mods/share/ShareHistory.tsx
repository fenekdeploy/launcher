// A shared pack's history: the last versions its code led to, who published each
// and what it changed, and "Bring back" for any earlier one. Bringing a version back
// publishes its files as a new version, so friends get an ordinary update and every
// version stays in the history.
import { useEffect, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import dialog from '../../../components/Dialog.module.css';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { Panel } from '../../../components/Panel';
import { Screen } from '../../../components/Screen';
import { Tag } from '../../../components/Tag';
import type { ModsChanges, ModsShareHistory, ModsShareStep } from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { agoText } from '../../../lib/time';
import { onPhone } from '../../instances/onPhone';
import catalog from '../Catalog.module.css';
import { PackChanges } from '../PackChanges';
import s from './ShareHistory.module.css';
import type { ShareHistoryState } from './useShareHistory';

/** Versions shown on the share screen; the rest on the history page. */
const SHORT = 3;

type Read = ModsShareHistory | 'failed' | null;

/** "+1 · 2 updated · 1 removed", with only what there is. */
function counts(changes: ModsChanges): string {
  const t = strings.mods.packHistory;
  const parts = [
    changes.addedCount > 0 ? t.added({ count: changes.addedCount }) : null,
    changes.updatedCount > 0 ? t.updated({ count: changes.updatedCount }) : null,
    changes.removedCount > 0 ? t.removed({ count: changes.removedCount }) : null,
    changes.game !== null ? `Minecraft ${changes.game.to}` : null,
  ].filter((part) => part !== null);
  return parts.length > 0 ? parts.join(' · ') : t.same;
}

function who(step: ModsShareStep): string {
  const t = strings.mods.packHistory;
  return step.mine ? t.you : (step.nick ?? t.someone);
}

/** What each version changed against the one before it, read once per pair. */
function useStepChanges(history: Read): Map<string, ModsChanges | 'failed'> {
  const [found, setFound] = useState(new Map<string, ModsChanges | 'failed'>());
  useEffect(() => {
    if (history === null || history === 'failed') return;
    let live = true;
    const pairs = history.steps.slice(0, -1).map((step, i) => [history.steps[i + 1], step]);
    for (const [before, after] of pairs) {
      if (before === undefined || after === undefined) continue;
      const keep = (changes: ModsChanges | 'failed') => {
        if (live) setFound((now) => new Map(now).set(after.version, changes));
      };
      ipc.modsVersionsChanges(before.version, after.version).then(keep, () => {
        keep('failed');
      });
    }
    return () => {
      live = false;
    };
  }, [history]);
  return found;
}

function Rows({
  history,
  count,
  open,
  onBack,
}: {
  history: ModsShareHistory;
  count: number;
  /** The current version's changes open at first (the history page). */
  open: boolean;
  onBack: (step: ModsShareStep) => void;
}) {
  const t = strings.mods.packHistory;
  const changes = useStepChanges(history);
  const phone = onPhone();
  // One row's changes open at a time, by a press on the row.
  const [shown, setShown] = useState<string | null>(open ? history.version : null);
  return (
    <ul className={s.history}>
      {history.steps.slice(0, count).map((step) => {
        const found = changes.get(step.version);
        const read = found !== undefined && found !== 'failed' ? found : null;
        const fact =
          step.restoredFrom !== null
            ? t.restored({ version: step.restoredFrom })
            : read !== null
              ? counts(read)
              : null;
        const isOpen = shown === step.version && read !== null;
        return (
          <li key={step.version} className={s.version}>
            <div className={s.versionHead}>
              <span className={s.number}>
                <bdi dir="ltr">{step.number}</bdi>
              </span>
              <button
                type="button"
                className={s.text}
                aria-expanded={read !== null ? isOpen : undefined}
                disabled={read === null}
                onClick={() => {
                  setShown(isOpen ? null : step.version);
                }}
              >
                <span className={s.line}>
                  <bdi className={s.who}>{who(step)}</bdi>
                  <span className={s.muted}>· {agoText(step.at)}</span>
                  {step.current && <Tag tone="success">{t.now}</Tag>}
                </span>
                {fact !== null && (
                  <span className={s.fact}>
                    {read !== null && (
                      <Icon
                        name="chevr"
                        size={14}
                        className={isOpen ? s.chevronOpen : catalog.mirror}
                      />
                    )}
                    {fact}
                  </span>
                )}
              </button>
              {!step.current && (
                <Button
                  size="small"
                  aria-label={phone ? t.back : undefined}
                  onClick={() => {
                    onBack(step);
                  }}
                >
                  <Icon name="undo" size={16} />
                  {!phone && t.back}
                </Button>
              )}
            </div>
            {isOpen && (
              <div className={s.body}>
                <PackChanges changes={read} listed />
              </div>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** "Bring 1.4 back for everyone?": what it changes against now, and one button. */
function RestoreDialog({
  code,
  history,
  step,
  onClose,
  onDone,
}: {
  code: string;
  history: ModsShareHistory;
  step: ModsShareStep;
  onClose: () => void;
  onDone: (said: string) => void;
}) {
  const t = strings.mods.packHistory;
  const [changes, setChanges] = useState<ModsChanges | null>(null);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    ipc
      .modsVersionsChanges(history.version, step.version)
      .then((found) => {
        if (live) setChanges(found);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [history.version, step.version]);

  const go = () => {
    setWorking(true);
    setError(null);
    ipc
      .modsShareRestore(code, step.version, history.version)
      .then((restored) => {
        if (restored.outcome === 'done') {
          onDone(t.done({ version: step.number, number: restored.number }));
        } else {
          onDone(t.behind);
        }
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setWorking(false);
      });
  };

  return (
    <Dialog
      title={t.restoreTitle({ version: step.number })}
      onClose={working ? () => undefined : onClose}
      closable={!working}
      sheet={onPhone()}
      initialFocus="dialog"
    >
      <p>{t.restoreText({ version: step.number, number: history.next })}</p>
      {changes !== null && <PackChanges changes={changes} />}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={dialog.actions}>
        <Button variant="primary" size="small" disabled={working} onClick={go}>
          <Icon name="undo" size={16} />
          {working ? t.restoring : t.restoreGo}
        </Button>
        <Button size="small" disabled={working} onClick={onClose}>
          {t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}

/** The restore window for the step the player chose, when there is one. */
function Restoring({ state }: { state: ShareHistoryState }) {
  const { code, history, restoring } = state;
  if (code === null || restoring === null || history === null || history === 'failed') {
    return null;
  }
  return (
    <RestoreDialog
      code={code}
      history={history}
      step={restoring}
      onClose={() => {
        state.onBack(null);
      }}
      onDone={state.onDone}
    />
  );
}

/** The share screen's panel: the last three versions and "All versions". */
export function HistoryPanel({ state, onAll }: { state: ShareHistoryState; onAll: () => void }) {
  const t = strings.mods.packHistory;
  const { history, said } = state;
  if (history === null || history === 'failed' || history.steps.length === 0) return null;
  return (
    <Panel title={t.title} level={3} help={t.help}>
      {said !== null && (
        <Notice tone="info">
          <p role="status">{said}</p>
        </Notice>
      )}
      <Rows history={history} count={SHORT} open={false} onBack={state.onBack} />
      {history.steps.length > SHORT && (
        <div>
          <Button size="small" variant="ghost" onClick={onAll}>
            {t.all}
            <Icon name="chevr" size={16} className={catalog.mirror} />
          </Button>
        </div>
      )}
      <Restoring state={state} />
    </Panel>
  );
}

/** "Version history": every version kept, the current one's changes open. */
export function HistoryPage({
  state,
  backLabel,
  onBack,
}: {
  state: ShareHistoryState;
  backLabel: string;
  onBack: () => void;
}) {
  const t = strings.mods.packHistory;
  const { history, said } = state;
  const back = (
    <button type="button" className={s.back} onClick={onBack}>
      <Icon name="back" size={18} className={catalog.mirror} />
      {backLabel}
    </button>
  );
  return (
    <Screen title={t.pageTitle} top={back} onBack={onBack}>
      <div className={s.page}>
        {said !== null && (
          <Notice tone="info">
            <p role="status">{said}</p>
          </Notice>
        )}
        {history === null && <p role="status">{t.reading}</p>}
        {history === 'failed' && <Notice tone="danger">{t.failed}</Notice>}
        {history !== null && history !== 'failed' && (
          <Panel>
            <Rows history={history} count={history.steps.length} open onBack={state.onBack} />
          </Panel>
        )}
      </div>
      <Restoring state={state} />
    </Screen>
  );
}
