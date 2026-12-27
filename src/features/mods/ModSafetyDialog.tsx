import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import type {
  PrelaunchSafetyAction,
  SafetyConfirmChoice,
  SafetyFinding,
  SafetyPrompt,
} from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { onPhone } from '../instances/onPhone';

/** Formats one structural archive finding into human-readable localized text. */
function describeSafetyFinding(finding: SafetyFinding): string {
  const t = strings.mods.safety;
  switch (finding.kind) {
    case 'embeddedProgram':
      return t.findingEmbeddedProgram({ entry: finding.entry });
    case 'disguisedExecutable':
      return t.findingDisguisedExecutable({ entry: finding.entry });
    case 'nativeLibrary':
      return t.findingNativeLibrary({ entry: finding.entry });
    case 'unreadableNested':
      return t.findingUnreadableNested({ entry: finding.entry });
    case 'hiddenEntries':
      return t.findingHiddenEntries({ entry: finding.entry });
  }
}

/** Shared list of structural archive findings rendered inside a Notice. */
export function SafetyFindingsList({ findings }: { findings: readonly SafetyFinding[] }) {
  if (findings.length === 0) return null;
  const t = strings.mods.safety;
  return (
    <>
      <div>{t.structuralLead}</div>
      <ul className={dialog.list}>
        {findings.map((finding, index) => (
          <li key={`${finding.kind}:${finding.entry}:${String(index)}`}>
            {describeSafetyFinding(finding)}
          </li>
        ))}
      </ul>
    </>
  );
}

type ModSafetyDialogProps =
  | {
      mode: 'add';
      prompt: SafetyPrompt;
      onResolve: (choice: SafetyConfirmChoice) => Promise<void> | void;
      onClose: () => void;
    }
  | {
      mode: 'prelaunch';
      prompt: SafetyPrompt;
      onResolve: (action: PrelaunchSafetyAction | 'cancel') => Promise<void> | void;
      onClose: () => void;
    };

/**
 * Unified local-file safety dialog shared across all mod entry points:
 * desktop drag-and-drop, legacy jar mods, Android file picker, and pre-launch checks.
 */
export function ModSafetyDialog(props: ModSafetyDialogProps) {
  const { mode, prompt, onClose } = props;
  const t = strings.mods.safety;
  const bodyId = useId();
  const phone = onPhone();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const count = prompt.files.length;
  const shownFiles = prompt.files.slice(0, 4);
  const extraCount = Math.max(0, count - shownFiles.length);
  const allFindings = prompt.files.flatMap((file) => file.findings).slice(0, 6);
  const blocked = prompt.level === 'blocked';
  const structural = prompt.level === 'structuralRisk';
  const canSandbox = !phone && prompt.sandboxOffered;
  const canOfflineSandbox = !phone && prompt.offlineSandboxOffered;

  const title =
    mode === 'prelaunch'
      ? blocked
        ? t.prelaunchBlockedTitle({ count })
        : t.prelaunchRiskTitle({ count })
      : blocked
        ? t.blockedTitle({ count })
        : structural
          ? t.structuralTitle({ count })
          : t.unverifiedTitle({ count });

  const runAdd = async (choice: SafetyConfirmChoice) => {
    if (busy || props.mode !== 'add') return;
    setBusy(true);
    setError(null);
    try {
      await props.onResolve(choice);
    } catch (e: unknown) {
      setError(describeIpcError(e));
    } finally {
      setBusy(false);
    }
  };

  const runPrelaunch = async (action: PrelaunchSafetyAction | 'cancel') => {
    if (busy || props.mode !== 'prelaunch') return;
    setBusy(true);
    setError(null);
    try {
      await props.onResolve(action);
    } catch (e: unknown) {
      setError(describeIpcError(e));
    } finally {
      setBusy(false);
    }
  };

  const handleClose = () => {
    if (busy) return;
    onClose();
  };

  return (
    <Dialog title={title} describedBy={bodyId} sheet={phone} closable={!busy} onClose={handleClose}>
      <div id={bodyId} className={dialog.body}>
        {shownFiles.map((file) => (
          <strong key={`${file.sha1}:${file.name}`}>
            <bdi>{t.fileLine({ name: file.name, size: formatBytes(file.bytes) })}</bdi>
          </strong>
        ))}
        {extraCount > 0 && (
          <span className={dialog.hint}>{t.moreFiles({ count: extraCount })}</span>
        )}
        {mode === 'prelaunch' && <span>{t.prelaunchBody}</span>}
        {mode === 'add' && prompt.level === 'unverified' && (
          <span>{canSandbox ? t.unverifiedDesktopBody : t.unverifiedPhoneBody}</span>
        )}
      </div>

      {blocked && <Notice tone="danger">{t.blockedBody}</Notice>}

      {!blocked && structural && allFindings.length > 0 && (
        <Notice tone={mode === 'prelaunch' ? 'warning' : 'danger'}>
          <SafetyFindingsList findings={allFindings} />
        </Notice>
      )}

      {mode === 'add' && prompt.level === 'unverified' && (
        <Notice tone={canSandbox ? 'info' : 'warning'}>
          {canSandbox ? t.unverifiedSandboxHint : t.unverifiedPhoneNotice}
        </Notice>
      )}

      {blocked && (
        <p className={dialog.hint}>
          {mode === 'prelaunch' ? t.prelaunchBlockedHint : t.blockedHint}
        </p>
      )}
      {/* The launch hint offers the sandbox, so it is said only where there is one. */}
      {!blocked && structural && (mode === 'add' || canOfflineSandbox) && (
        <p className={dialog.hint}>
          {mode === 'prelaunch' ? t.prelaunchRiskHint : t.structuralHint}
        </p>
      )}

      {error !== null && <Notice tone="danger">{error}</Notice>}

      <div className={dialog.actions}>
        {mode === 'add' && blocked && (
          <Button variant="primary" size="small" disabled={busy} onClick={handleClose}>
            {t.gotIt}
          </Button>
        )}

        {mode === 'add' && prompt.level === 'unverified' && canSandbox && (
          <>
            <Button
              variant="primary"
              size="small"
              disabled={busy}
              onClick={() => {
                void runAdd('enableSandbox');
              }}
            >
              <Icon name="shield" size={16} />
              {t.enableSandboxAndAdd}
            </Button>
            <Button
              size="small"
              disabled={busy}
              onClick={() => {
                void runAdd('allowAsIs');
              }}
            >
              {t.addWithoutSandbox}
            </Button>
            <Button
              data-closes
              variant="ghost"
              size="small"
              disabled={busy}
              onClick={() => {
                void runAdd('cancel');
              }}
            >
              {t.cancel}
            </Button>
          </>
        )}

        {mode === 'add' && prompt.level === 'unverified' && !canSandbox && (
          <>
            <Button
              variant="primary"
              size="small"
              disabled={busy}
              onClick={() => {
                void runAdd('cancel');
              }}
            >
              {t.cancel}
            </Button>
            <Button
              size="small"
              disabled={busy}
              onClick={() => {
                void runAdd('allowAsIs');
              }}
            >
              {t.addAnyway}
            </Button>
          </>
        )}

        {mode === 'add' && structural && (
          <>
            <Button
              variant="primary"
              size="small"
              disabled={busy}
              onClick={() => {
                void runAdd('cancel');
              }}
            >
              {t.cancel}
            </Button>
            {canOfflineSandbox && (
              <Button
                size="small"
                disabled={busy}
                onClick={() => {
                  void runAdd('enableOfflineSandbox');
                }}
              >
                <Icon name="shield" size={16} />
                {t.addInOfflineSandbox}
              </Button>
            )}
            <Button
              variant="danger"
              size="small"
              disabled={busy}
              onClick={() => {
                void runAdd('allowAsIs');
              }}
            >
              {t.addAnyway}
            </Button>
          </>
        )}

        {mode === 'prelaunch' && (
          <>
            <Button
              variant="primary"
              size="small"
              disabled={busy}
              onClick={() => {
                void runPrelaunch('removeAndPlay');
              }}
            >
              <Icon name="trash" size={16} />
              {t.removeAndPlay}
            </Button>
            {!blocked && canOfflineSandbox && (
              <Button
                size="small"
                disabled={busy}
                onClick={() => {
                  void runPrelaunch('enableOfflineSandbox');
                }}
              >
                <Icon name="shield" size={16} />
                {t.playInOfflineSandbox}
              </Button>
            )}
            {!blocked && (
              <Button
                variant="danger"
                size="small"
                disabled={busy}
                onClick={() => {
                  void runPrelaunch('allowAsIs');
                }}
              >
                {t.playAnyway}
              </Button>
            )}
            {/* With the sandbox beside them there are three already: the cross says no. */}
            {(blocked || !canOfflineSandbox) && (
              <Button
                data-closes
                variant="ghost"
                size="small"
                disabled={busy}
                onClick={() => {
                  void runPrelaunch('cancel');
                }}
              >
                {t.dontStart}
              </Button>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}
