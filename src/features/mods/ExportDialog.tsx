import { useState } from 'react';
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import { Choice } from '../../components/Choice';
import type { InstanceSummary, ModsExportFormat, ModsExportResult } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { onPhone } from '../instances/onPhone';
import { installationPackGraphics, packGraphicsWords } from '../../lib/graphics';
import styles from './Mods.module.css';

/** Loaders the CurseForge app installs. */
const CURSEFORGE_LOADERS: ReadonlySet<string> = new Set(['forge', 'neoforge', 'fabric', 'quilt']);

/** Whether the CurseForge app can open this installation as a pack. */
function curseforgeFits(instance: InstanceSummary): boolean {
  return instance.loader !== null && CURSEFORGE_LOADERS.has(instance.loader.kind);
}

/**
 * Saving an installation as a modpack (stage 3): a Modrinth `.mrpack`
 * or a CurseForge app zip, worlds and game settings only when the
 * player asks, then a save dialog.
 */
export function ExportDialog({
  instance,
  onClose,
}: {
  instance: InstanceSummary;
  onClose: () => void;
}) {
  const t = strings.mods.content;
  const fits = curseforgeFits(instance);
  const [format, setFormat] = useState<ModsExportFormat>('mrpack');
  const [worlds, setWorlds] = useState(false);
  const [options, setOptions] = useState(false);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<ModsExportResult | null>(null);

  /** With `share`, a phone's share sheet takes the pack instead of a save. */
  const start = (share = false) => {
    setWorking(true);
    setError(null);
    setResult(null);
    ipc
      .modsExportPack(instance.id, { worlds, options }, t.exportTitle, share, format)
      .then((saved) => {
        // A share sheet says itself where the pack went.
        if (saved.saved && !share) setResult(saved);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setWorking(false);
      });
  };
  const close = () => {
    if (!working) onClose();
  };

  return (
    <Dialog title={t.exportTitle} onClose={close}>
      {fits && (
        <div role="radiogroup" aria-label={t.exportFormat}>
          {(['mrpack', 'curseforge'] as const).map((f) => (
            <Choice
              key={f}
              type="radio"
              name="export-format"
              checked={format === f}
              disabled={working}
              title={f === 'mrpack' ? t.exportModrinth : t.exportCurseforge}
              onChange={() => {
                setFormat(f);
                setResult(null);
              }}
            />
          ))}
        </div>
      )}
      <p className={styles.muted}>
        {format === 'curseforge' ? t.exportHintCurseforge : t.exportHint}
      </p>
      <label className={styles.check}>
        <input
          type="checkbox"
          checked={worlds}
          disabled={working}
          onChange={(event) => {
            setWorlds(event.target.checked);
          }}
        />
        {t.exportWorlds}
      </label>
      <label className={styles.check}>
        <input
          type="checkbox"
          checked={options}
          disabled={working}
          onChange={(event) => {
            setOptions(event.target.checked);
          }}
        />
        {t.exportOptions}
      </label>
      <PackGraphicsLine instance={instance} />
      {working && <p role="status">{t.exporting}</p>}
      {result?.report != null && (
        <Notice tone="info">
          {(result.format === 'curseforge' ? t.exportedCurseforge : t.exported)({
            name: result.fileName ?? '',
            linked: result.report.linked,
            bundled: result.report.bundled,
            size: formatBytes(result.report.bytes),
          })}
        </Notice>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={forms.actions}>
        <Button
          variant="primary"
          disabled={working}
          onClick={() => {
            start();
          }}
        >
          {t.exportStart}
        </Button>
        {onPhone() && (
          <Button
            disabled={working}
            onClick={() => {
              start(true);
            }}
          >
            <Icon name="share" size={18} />
            {strings.phoneFiles.share}
          </Button>
        )}
        {!working && <Button onClick={onClose}>{t.close}</Button>}
      </div>
    </Dialog>
  );
}

/** The graphics the pack carries, from the installation's own choice. */
export function PackGraphicsLine({ instance }: { instance: InstanceSummary }) {
  const t = strings.mods.content;
  const words = packGraphicsWords(
    installationPackGraphics(instance.graphics, onPhone()),
    strings.details.graphicsGame,
    { pc: t.packGraphics, phone: t.packGraphicsPhone },
  );
  return words === null ? null : <p className={styles.muted}>{words}</p>;
}
