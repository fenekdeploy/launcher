import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, OpenedAnswer, OpenedView } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc, skinsProblem } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { gameLabel } from '../instances/loaderLabel';
import { onPhone } from '../instances/onPhone';
import { giveOpenedSkin } from '../skins/openedSkin';
import { takeFixed } from '../skins/takeFixed';
import { SafetyFindingsList } from '../mods/ModSafetyDialog';
import { onAskOpened } from './askOpened';
import { installationsFor } from './installationsFor';

/**
 * The sheet for a file another app opened in the launcher on a phone («Open
 * with»), or one the import dialog was given that is no installation: its name and size,
 * what it is by its content, one step and Cancel. Nothing is put anywhere before the
 * press. The page asks for the file whenever it comes to the front.
 */
export function OpenedSheet({
  instances,
  onOpenPack,
  onOpenSkins,
}: {
  instances: readonly InstanceSummary[];
  onOpenPack: (projectId: string) => void;
  onOpenSkins: () => void;
}) {
  const [answer, setAnswer] = useState<OpenedAnswer | null>(null);
  useEffect(() => {
    const asked = () => {
      if (document.visibilityState !== 'visible') return;
      ipc
        .phoneOpenedFile()
        .then((found) => {
          if (found != null) setAnswer(found);
        })
        .catch(() => undefined);
    };
    asked();
    document.addEventListener('visibilitychange', asked);
    const off = onAskOpened(asked);
    return () => {
      off();
      document.removeEventListener('visibilitychange', asked);
    };
  }, []);
  if (answer === null) return null;
  const close = () => {
    setAnswer(null);
  };
  if (answer.problem !== 'file') {
    const t = strings.phoneFiles.opened;
    const text =
      answer.problem === 'noSpace'
        ? t.noSpace
        : answer.problem === 'tooLarge'
          ? t.tooLarge
          : answer.problem === 'unreadable'
            ? t.unreadable
            : answer.problem === 'bedrockWorld'
              ? t.bedrockWorld
              : t.notOpened;
    return (
      <Dialog title={t.title} onClose={close}>
        <p className={dialog.body}>{text}</p>
      </Dialog>
    );
  }
  return (
    <OpenedFile
      key={answer.sha1}
      file={answer}
      instances={instances}
      onClose={close}
      onOpenPack={onOpenPack}
      onOpenSkins={onOpenSkins}
    />
  );
}

function OpenedFile({
  file,
  instances,
  onClose,
  onOpenPack,
  onOpenSkins,
}: {
  file: OpenedView;
  instances: readonly InstanceSummary[];
  onClose: () => void;
  onOpenPack: (projectId: string) => void;
  onOpenSkins: () => void;
}) {
  const t = strings.phoneFiles.opened;
  const bodyId = useId();
  const rows = installationsFor(instances, file.loader);
  const [chosen, setChosen] = useState<string | null>(rows[0]?.id ?? null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const into =
    file.kind === 'world' ||
    file.kind === 'mod' ||
    file.kind === 'shaderPack' ||
    file.kind === 'resourcePack';

  const cancel = () => {
    if (busy) return;
    if (done === null) void ipc.phoneOpenedDrop().catch(() => undefined);
    onClose();
  };
  const step = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      if (file.kind === 'pack' && file.pack !== null) {
        void ipc.phoneOpenedDrop().catch(() => undefined);
        onOpenPack(file.pack.projectId);
        onClose();
      } else if (file.kind === 'skin') {
        const picked = await ipc.phoneOpenedSkin(file.sha1);
        try {
          giveOpenedSkin(await takeFixed('skin', picked.name, picked.data));
        } catch (e) {
          setError(strings.accounts.skins.problems[skinsProblem(e)]);
          return;
        }
        onOpenSkins();
        onClose();
      } else if (into && chosen !== null) {
        const name = await ipc.phoneOpenedAdd(file.sha1, chosen);
        setDone(t.added({ name }));
      }
    } catch (e) {
      setError(describeIpcError(e));
    } finally {
      setBusy(false);
    }
  };

  const what =
    file.kind === 'pack'
      ? t.kinds.pack
      : file.kind === 'world'
        ? t.kinds.world
        : file.kind === 'mod'
          ? t.kinds.mod
          : file.kind === 'shaderPack'
            ? t.kinds.shaderPack
            : file.kind === 'resourcePack'
              ? t.kinds.resourcePack
              : t.kinds.skin;
  const button =
    file.kind === 'pack'
      ? t.installPack
      : file.kind === 'skin'
        ? t.makeSkin
        : file.kind === 'world'
          ? t.addWorld
          : file.kind === 'mod'
            ? t.addMod
            : file.kind === 'shaderPack'
              ? t.addShaderPack
              : t.addResourcePack;
  const safety = file.safety;
  const safetyBlocked = safety?.level === 'blocked';
  const safetyStructural = safety?.level === 'structuralRisk';
  const safetyUnverified = safety?.level === 'unverified';
  const safetyStrings = strings.mods.safety;
  const blocked =
    safetyBlocked || (file.kind === 'pack' && file.pack === null) || (into && rows.length === 0);

  return (
    <Dialog title={t.title} describedBy={bodyId} closable={!busy} onClose={cancel}>
      <p id={bodyId} className={dialog.body}>
        {t.file({ name: file.name, size: formatBytes(file.bytes) })}
        <br />
        {what}
        {file.kind === 'pack' && file.pack?.title != null ? ` · ${file.pack.title}` : ''}
      </p>
      {safetyBlocked && <Notice tone="danger">{safetyStrings.blockedBody}</Notice>}
      {safety?.level === 'structuralRisk' && safety.findings.length > 0 && (
        <Notice tone="danger">
          <SafetyFindingsList findings={safety.findings} />
        </Notice>
      )}
      {safetyStructural && <p className={dialog.hint}>{safetyStrings.structuralHint}</p>}
      {safetyUnverified && (
        <Notice tone="warning">
          {onPhone() ? safetyStrings.unverifiedPhoneNotice : safetyStrings.unverifiedDesktopBody}
        </Notice>
      )}
      {file.kind === 'mod' && !file.inCatalog && safety === undefined && (
        <p className={dialog.hint}>{t.notFromCatalog}</p>
      )}
      {file.kind === 'pack' && file.pack === null && (
        <Notice tone="warning">{t.packNotInCatalog}</Notice>
      )}
      {into && rows.length === 0 && <p>{t.noInstallations}</p>}
      {into && rows.length > 0 && done === null && !safetyBlocked && (
        <fieldset className={forms.choices} disabled={busy}>
          <legend className={dialog.hint}>{t.where}</legend>
          {rows.map((instance) => (
            <Choice
              key={instance.id}
              type="radio"
              name={bodyId}
              title={
                <>
                  <bdi>{instance.displayName}</bdi> · <bdi>{gameLabel(instance)}</bdi>
                </>
              }
              checked={chosen === instance.id}
              onChange={() => {
                setChosen(instance.id);
              }}
            />
          ))}
        </fieldset>
      )}
      {done !== null && <Notice tone="info">{done}</Notice>}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={dialog.actions}>
        {done === null && (safetyStructural || safetyUnverified) ? (
          <>
            <Button variant="primary" size="small" disabled={busy} onClick={cancel}>
              {t.cancel}
            </Button>
            {!blocked && (
              <Button
                variant={safetyStructural ? 'danger' : 'secondary'}
                size="small"
                aria-disabled={busy || undefined}
                onClick={() => {
                  void step();
                }}
              >
                {safetyStrings.addAnyway}
              </Button>
            )}
          </>
        ) : (
          <>
            {done === null && !blocked && (
              <Button
                variant="primary"
                size="small"
                aria-disabled={busy || undefined}
                onClick={() => {
                  void step();
                }}
              >
                {button}
              </Button>
            )}
            {done === null && (
              <Button
                variant={safetyBlocked ? 'primary' : 'secondary'}
                size="small"
                disabled={busy}
                onClick={cancel}
              >
                {safetyBlocked ? safetyStrings.gotIt : t.cancel}
              </Button>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}
