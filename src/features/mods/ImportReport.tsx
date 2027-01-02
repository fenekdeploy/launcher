// What came over when bringing in an installation: "In the catalog 6 of 10" with the
// files the catalog does not know and what it found for each, and what stayed in the other
// launcher. The same list on the review step (no buttons: there is no installation yet), on
// the done step and in the installation's Installed tab (ImportBand).
import { ErrorLine } from '../../components/ErrorLine';
import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { ProgressBar } from '../../components/ProgressBar';
import type {
  InstanceSummary,
  ModsImportCheck,
  ModsImportLeft,
  ModsImportMissing,
} from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { AddDialog } from './AddDialog';
import { AddToCatalog } from './AddToCatalog';
import { updateEach } from './updateAll';
import { onPhone } from '../instances/onPhone';
import own from './ImportReport.module.css';
import { LAUNCHER_NAMES, useImportReport } from './bringInReport';
import { withCopy } from '../undo/copyGuard';

const phone = onPhone();

/** Files only: `client` says that the client's built-in mods stay, not how many. */
const leftCount = (left: ModsImportLeft) =>
  left.skins + left.launcher + left.programs + left.logs + left.other;

/** What stayed in the other launcher: one line that opens into the kinds. */
function LeftLine({ left, launcher }: { left: ModsImportLeft; launcher: string | null }) {
  const t = strings.mods.bringIn.report;
  const count = leftCount(left);
  if (count === 0) return left.client > 0 ? <p className={own.left}>{t.kinds.client}</p> : null;
  const kinds = (
    [
      ['skins', left.skins],
      ['launcher', left.launcher],
      ['programs', left.programs],
      ['logs', left.logs],
      ['other', left.other],
      ['client', left.client],
    ] as const
  ).filter(([, n]) => n > 0);
  return (
    <details className={own.left}>
      <summary>{launcher === null ? t.leftFolder({ count }) : t.left({ launcher, count })}</summary>
      <ul>
        {kinds.map(([kind, n]) => (
          <li key={kind}>
            {kind === 'skins' || kind === 'client' ? t.kinds[kind] : t.kinds[kind]({ count: n })}
          </li>
        ))}
      </ul>
    </details>
  );
}

/** One file the catalog does not know: its name, what was found, and one action. */
function MissingRow({
  file,
  actions,
  busy,
  onReplace,
  onAdd,
  onRemove,
}: {
  file: ModsImportMissing;
  /** The installation exists: the row has its button. */
  actions: boolean;
  busy: boolean;
  onReplace: () => void;
  onAdd: () => void;
  onRemove: () => void;
}) {
  const t = strings.mods.bringIn.report;
  const first = file.title.trim().codePointAt(0);
  const letter = first === undefined ? '?' : String.fromCodePoint(first).toLocaleUpperCase();
  let action = null;
  if (actions && file.state === 'other' && file.offer !== null) {
    action = (
      <Button size="small" disabled={busy} onClick={onReplace}>
        {t.replace}
      </Button>
    );
  } else if (actions && file.state === 'own') {
    action = (
      <Button size="small" variant="ghost" disabled={busy} onClick={onAdd}>
        {t.addToCatalog}
      </Button>
    );
  } else if (actions && file.state === 'harmful') {
    action = (
      <Button size="small" disabled={busy} onClick={onRemove}>
        {t.remove}
      </Button>
    );
  }
  return (
    <li className={own.row} data-state={file.state}>
      <span className={own.letter} aria-hidden="true">
        {letter}
      </span>
      <span className={own.name}>
        <strong>
          <bdi>{file.title}</bdi>
        </strong>
        <span className={own.state}>{t.states[file.state]}</span>
      </span>
      {action}
    </li>
  );
}

/**
 * The report's list: a summary line that opens it, the files the catalog lacks with their
 * actions when the installation exists, and what stayed behind.
 */
export function CatalogReport({
  check,
  launcher,
  instance = null,
  startOpen = false,
  summary = true,
  onChanged,
  onOpenProject,
}: {
  /** Null while it is read. */
  check: ModsImportCheck | null;
  /** The other launcher's name; null for a folder. */
  launcher: string | null;
  /** The installation brought in: the rows get their buttons. */
  instance?: InstanceSummary | null;
  startOpen?: boolean;
  /** The line that opens the list; without it the list is always open (the band). */
  summary?: boolean;
  /** Something was replaced, removed or asked for: the report is read again. */
  onChanged?: (() => void) | undefined;
  onOpenProject?: ((projectId: string) => void) | undefined;
}) {
  const t = strings.mods.bringIn.report;
  const [opened, setOpen] = useState(startOpen);
  const open = opened || !summary;
  const [replacing, setReplacing] = useState<ModsImportMissing | null>(null);
  const [adding, setAdding] = useState<string | null>(null);
  const [batch, setBatch] = useState<{ done: number; total: number; failed: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const listId = useId();
  if (check === null) {
    return (
      <div className={own.box}>
        <p className={own.head} role="status">
          <span className={own.checking}>{t.checking}</span>
        </p>
      </div>
    );
  }
  const missing = check.missing.length + check.more;
  const offers = check.missing.filter((m) => m.state === 'other' && m.offer !== null);
  const busy = batch !== null && batch.done < batch.total;
  const changed = () => onChanged?.();
  const replaceAll = async () => {
    if (instance === null) return;
    setError(null);
    setBatch({ done: 0, total: offers.length, failed: 0 });
    const steps = offers.flatMap((m) =>
      m.offer === null ? [] : [{ path: m.path, toVersionId: m.offer.versionId }],
    );
    try {
      await updateEach(instance.id, steps, (done, failed) => {
        setBatch({ done, total: steps.length, failed });
      });
    } catch (e: unknown) {
      setBatch(null);
      setError(describeIpcError(e));
      return;
    }
    changed();
  };
  const remove = (file: ModsImportMissing) => {
    if (instance === null) return;
    setError(null);
    const id = instance.id;
    void withCopy(id, (withoutCopy) => ipc.modsRemove(id, file.path, withoutCopy))
      .then(changed)
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      });
  };
  return (
    <>
      {check.total > 0 && (
        <div
          className={own.box}
          data-open={(open && missing > 0) || undefined}
          data-bare={!summary || undefined}
        >
          {summary && (
            <button
              type="button"
              className={own.head}
              aria-expanded={missing > 0 ? open : undefined}
              aria-controls={missing > 0 ? listId : undefined}
              disabled={missing === 0}
              onClick={() => {
                setOpen((o) => !o);
              }}
            >
              <span className={own.known}>
                <Icon name="check" size={16} />
                {t.inCatalog({ known: check.known, total: check.total })}
              </span>
              {missing > 0 && (
                <span className={own.missing}>
                  <Icon name="warn" size={16} />
                  {t.missing({ count: missing })}
                </span>
              )}
              <ProgressBar
                className={own.bar}
                value={check.known}
                max={check.total}
                label={t.inCatalog({ known: check.known, total: check.total })}
              />
              {missing > 0 && <Icon name="chev" size={16} className={own.chev} />}
            </button>
          )}
          {open && missing > 0 && (
            <div id={listId} className={own.body}>
              <ul className={own.list} aria-label={t.list}>
                {check.missing.map((file) => (
                  <MissingRow
                    key={file.path}
                    file={file}
                    actions={instance !== null}
                    busy={busy}
                    onReplace={() => {
                      setReplacing(file);
                    }}
                    onAdd={() => {
                      setAdding(file.title);
                    }}
                    onRemove={() => {
                      remove(file);
                    }}
                  />
                ))}
                {check.more > 0 && <li className={own.more}>{t.more({ count: check.more })}</li>}
              </ul>
              {instance !== null && offers.length > 1 && (
                <p className={own.all}>
                  <Button
                    size="small"
                    disabled={busy}
                    onClick={() => {
                      void replaceAll();
                    }}
                  >
                    {t.replaceAll({ count: offers.length })}
                  </Button>
                  <span role="status" className={own.allState}>
                    {batch === null
                      ? null
                      : busy
                        ? t.replacing({ done: batch.done, total: batch.total })
                        : batch.failed > 0
                          ? t.replaceFailed({ count: batch.failed })
                          : null}
                  </span>
                </p>
              )}
            </div>
          )}
        </div>
      )}
      {error !== null && <ErrorLine className={own.error}>{error}</ErrorLine>}
      <LeftLine left={check.left} launcher={launcher} />
      {replacing !== null && replacing.offer !== null && instance !== null && (
        <AddDialog
          target={{
            instance,
            versionId: replacing.offer.versionId,
            title: replacing.offer.title,
            kind: 'mod',
            replaces: replacing.path,
            world: null,
          }}
          onClose={() => {
            setReplacing(null);
          }}
          onDone={changed}
        />
      )}
      {adding !== null && (
        <AddToCatalog
          initial={adding}
          onClose={() => {
            setAdding(null);
            changed();
          }}
          onOpen={(projectId) => {
            setAdding(null);
            onOpenProject?.(projectId);
          }}
        />
      )}
    </>
  );
}

/** The band over an installation's list: where it came from and what the catalog lacks. */
export function ImportBand({
  instance,
  revision,
  onOpenProject,
  onChanged,
}: {
  instance: InstanceSummary;
  revision: number;
  onOpenProject: (projectId: string) => void;
  /** The installation's files changed from here. */
  onChanged: () => void;
}) {
  const t = strings.mods.bringIn.report;
  const { check, reload } = useImportReport(instance.id, revision);
  const [shown, setShown] = useState(true);
  const [closed, setClosed] = useState<string | null>(null);
  if (check === null || closed === instance.id) return null;
  const missing = check.missing.length + check.more;
  // Nothing left to find: the band goes by itself.
  if (missing === 0) return null;
  const launcher = check.from === null ? null : LAUNCHER_NAMES[check.from];
  return (
    <section
      className={own.band}
      aria-label={launcher === null ? t.bandFolder : t.bandTitle({ launcher })}
    >
      <div className={own.bandHead}>
        <Icon name="import" size={20} className={own.bandIcon} />
        <span className={own.name}>
          <strong>{launcher === null ? t.bandFolder : t.bandTitle({ launcher })}</strong>
          <span className={own.state}>
            {t.bandLine({ known: check.known, total: check.total, count: missing })}
          </span>
        </span>
        <Button
          size="small"
          variant="ghost"
          className={phone ? own.bandIconButton : undefined}
          aria-label={phone ? (shown ? t.hide : t.show) : undefined}
          title={phone ? (shown ? t.hide : t.show) : undefined}
          aria-expanded={shown}
          onClick={() => {
            setShown((s) => !s);
          }}
        >
          {phone ? <Icon name="down" size={18} /> : shown ? t.hide : t.show}
        </Button>
        <Button
          size="small"
          variant="ghost"
          className={phone ? own.bandIconButton : undefined}
          aria-label={t.close}
          title={t.close}
          onClick={() => {
            setClosed(instance.id);
            void ipc.modsImportClose(instance.id).catch(() => undefined);
          }}
        >
          <Icon name="x" size={16} />
        </Button>
      </div>
      {shown && (
        <CatalogReport
          check={check}
          launcher={launcher}
          instance={instance}
          summary={false}
          onOpenProject={onOpenProject}
          onChanged={() => {
            reload();
            onChanged();
          }}
        />
      )}
    </section>
  );
}
