import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { Field } from '../../../components/Field';
import { Notice } from '../../../components/Notice';
import forms from '../../../components/forms.module.css';
import type { FavCard, FavPair, FavPairs, InstanceSummary } from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { appStore } from '../../../lib/store';
import { isolate, strings } from '../../../lib/strings';
import { NAME_MAX_LENGTH as MAX_NAME } from '../../instances/settings/useSettingsDraft';
import { ExportDialog } from '../ExportDialog';
import { PublishDialog } from '../PublishDialog';
import { FavInstallDialog } from './FavInstallDialog';
import { targetOfWait } from './target';
import styles from './Favs.module.css';

/** Missing projects named on a pair; the rest are counted. */
const NAMED = 3;
/** Kinds a new installation takes. */
const PUT_IN: ReadonlySet<string> = new Set(['mod', 'resourcepack', 'shader']);

type Step =
  | { step: 'pairs' }
  | { step: 'creating' }
  | { step: 'filling'; instance: InstanceSummary; fitting: FavCard[]; unfit: FavCard[] }
  | { step: 'export' | 'publish'; instance: InstanceSummary };

/**
 * "New installation from the folder" and "Make a pack from the folder" (stage 5):
 * the catalog counts how much of the folder each game version with a loader takes, the
 * best come first, and the one picked becomes an installation with the folder's fitting
 * versions in it. For a pack, it can then be published or saved as a file.
 */
export function NewFromFolderDialog({
  name,
  projects,
  cards,
  pack,
  onClose,
  onOpen,
}: {
  /** The folder's name, the installation's at first. */
  name: string;
  projects: string[];
  /** The folder's cards as shown, for the names of what a pair lacks. */
  cards: ReadonlyMap<string, FavCard> | null;
  pack: boolean;
  onClose: () => void;
  /** Opens a project of the catalog (a pack just published). */
  onOpen: (project: string) => void;
}) {
  const t = strings.mods.favs;
  const groupId = useId();
  const [answer, setAnswer] = useState<FavPairs | null>(null);
  const [tries, setTries] = useState(0);
  const [chosen, setChosen] = useState(0);
  const [displayName, setDisplayName] = useState(name.slice(0, MAX_NAME));
  const [step, setStep] = useState<Step>({ step: 'pairs' });
  const [error, setError] = useState<string | null>(null);
  const request = useRef(crypto.randomUUID());

  useEffect(() => {
    let live = true;
    ipc
      .modsFavPairs(projects)
      .then((found) => {
        if (live) setAnswer(found);
      })
      .catch((e: unknown) => {
        if (live) setError(describeIpcError(e));
      });
    return () => {
      live = false;
    };
  }, [projects, tries]);

  const pairs = answer?.pairs ?? [];
  const pair: FavPair | undefined = pairs[chosen];

  const make = async () => {
    if (pair === undefined || step.step !== 'pairs') return;
    setError(null);
    setStep({ step: 'creating' });
    let instance: InstanceSummary;
    try {
      instance = await ipc.modsCreateFavInstance(
        {
          displayName: displayName.trim() || name,
          game: pair.game,
          loader: pair.loader,
          count: pair.count,
          pack,
        },
        request.current,
      );
    } catch (e: unknown) {
      // A recorded failure would be replayed for the same request.
      request.current = crypto.randomUUID();
      setError(describeIpcError(e));
      setStep({ step: 'pairs' });
      return;
    }
    appStore.refresh();
    await ipc.setAppSettings({ selectedInstanceId: instance.id }).catch(() => undefined);
    try {
      const found = await ipc.modsFavCards(projects, instance.id);
      const fitting = found.cards.filter(
        (c) => PUT_IN.has(c.kind) && c.fit !== null && !c.installed,
      );
      const unfit = found.cards.filter((c) => PUT_IN.has(c.kind) && c.fit === null);
      setStep({ step: 'filling', instance, fitting, unfit });
    } catch (e: unknown) {
      // The installation stands: its mods can go in from the folder later.
      setError(describeIpcError(e));
      setStep({ step: 'filling', instance, fitting: [], unfit: [] });
    }
  };

  if (step.step === 'filling') {
    return (
      <FavInstallDialog
        instance={step.instance}
        cards={step.fitting}
        unfit={step.unfit}
        title={pack ? t.packTitle({ name: isolate(name) }) : t.newTitle({ name: isolate(name) })}
        autoStart
        onClose={onClose}
        onDone={() => {
          appStore.refresh();
        }}
        after={
          pack ? (
            <>
              <Button
                variant="primary"
                onClick={() => {
                  setStep({ step: 'publish', instance: step.instance });
                }}
              >
                {t.packPublish}
              </Button>
              <Button
                onClick={() => {
                  setStep({ step: 'export', instance: step.instance });
                }}
              >
                {t.packSave}
              </Button>
            </>
          ) : undefined
        }
      />
    );
  }
  if (step.step === 'export') return <ExportDialog instance={step.instance} onClose={onClose} />;
  if (step.step === 'publish') {
    return (
      <PublishDialog
        instance={step.instance}
        onClose={onClose}
        onOpen={(project) => {
          onClose();
          onOpen(project);
        }}
      />
    );
  }

  const busy = step.step === 'creating';
  const missingLine = (p: FavPair): string | null => {
    if (p.missing.length === 0) return null;
    const names = p.missing
      .slice(0, NAMED)
      .map((id) => {
        const card = cards?.get(id);
        return card === undefined ? null : isolate(card.title || card.slug);
      })
      .filter((n): n is string => n !== null);
    const rest = p.missing.length - names.length;
    if (names.length === 0) return t.pairLacksCount({ count: p.missing.length });
    return rest > 0
      ? t.pairLacksMore({ names: names.join(', '), count: rest })
      : t.pairLacks({ names: names.join(', ') });
  };

  return (
    <Dialog
      title={pack ? t.packTitle({ name: isolate(name) }) : t.newTitle({ name: isolate(name) })}
      onClose={() => {
        if (!busy) onClose();
      }}
    >
      <form
        className={forms.form}
        onSubmit={(event) => {
          event.preventDefault();
          void make();
        }}
      >
        <p className={styles.lead}>{pack ? t.packLead : t.newLead}</p>
        {answer === null && error === null && <p role="status">{t.pairsFinding}</p>}
        {answer !== null && pairs.length === 0 && (
          <Notice tone="info">{answer.total === 0 ? t.pairsNoneKind : t.pairsNone}</Notice>
        )}
        {pairs.length > 0 && answer !== null && (
          <fieldset className={styles.pairChoices} aria-describedby={groupId}>
            <legend className={styles.planTitle}>{t.pairsTitle}</legend>
            <p id={groupId} className={styles.hint}>
              {t.pairsHint({ count: answer.total })}
            </p>
            {pairs.map((p, i) => {
              const lacks = missingLine(p);
              return (
                <label key={`${p.game}|${p.loader}`} className={styles.pairChoice}>
                  <input
                    type="radio"
                    name="pair"
                    checked={chosen === i}
                    disabled={busy}
                    onChange={() => {
                      setChosen(i);
                    }}
                  />
                  <span className={styles.pairText}>
                    <span className={styles.pairName}>
                      {t.pairName({
                        target: isolate(targetOfWait(p)),
                        count: p.count,
                        total: answer.total,
                      })}
                      {i === 0 && <span className={styles.bestChip}>{t.pairBest}</span>}
                    </span>
                    {lacks !== null && <span className={styles.hint}>{lacks}</span>}
                  </span>
                </label>
              );
            })}
          </fieldset>
        )}
        {pair !== undefined && (
          <Field label={t.newName}>
            {(props) => (
              <input
                {...props}
                className={forms.input}
                dir="auto"
                maxLength={MAX_NAME}
                value={displayName}
                readOnly={busy}
                onChange={(event) => {
                  setDisplayName(event.target.value);
                }}
              />
            )}
          </Field>
        )}
        {busy && <p role="status">{t.newCreating}</p>}
        {error !== null && (
          <Notice tone="danger">
            <p>{error}</p>
            {answer === null && (
              <Button
                size="small"
                onClick={() => {
                  setError(null);
                  setTries((n) => n + 1);
                }}
              >
                {t.tryAgain}
              </Button>
            )}
          </Notice>
        )}
        <div className={forms.actions}>
          {pair !== undefined && (
            <Button
              type="submit"
              variant="primary"
              aria-disabled={busy}
              aria-busy={busy || undefined}
            >
              {t.newMake({ count: pair.count })}
            </Button>
          )}
          <Button
            aria-disabled={busy}
            onClick={() => {
              if (!busy) onClose();
            }}
          >
            {t.cancel}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
