import { useEffect } from 'react';
import { Dialog } from '../../components/Dialog';
import type { CrashDiagnosis, InstanceSummary, RunSummary } from '../../lib/contracts';
import { crashText } from '../diagnostics/crashText';
import { emoteUrl } from '../friends/emotes';
import { onShowChat } from '../friends/showChat';
import { onOpenUpdateAsked } from '../updates/openUpdate';
import { CrashHelp } from './CrashHelp';
import styles from './CrashSheet.module.css';

interface CrashSheetProps {
  instance: InstanceSummary;
  run: RunSummary & { diagnosis: CrashDiagnosis };
  busy: boolean;
  /** Opens the mod the game needs at once (pressed in the console). */
  install?: boolean;
  onEditSettings: () => void;
  onOpenBackups: () => void;
  onPlay: (instanceId: string) => void;
  onClose: () => void;
}

/** Shown once when the launcher comes back after a crash: the installation's crash card,
 * with the cause and its fixes, right there, so nothing has to be looked for. */
export function CrashSheet({
  instance,
  run,
  busy,
  install = false,
  onEditSettings,
  onOpenBackups,
  onPlay,
  onClose,
}: CrashSheetProps) {
  // Asking Fenek opens the friends sheet on its chat: the window gives way to it.
  useEffect(() => onShowChat(onClose), [onClose]);
  // So it does to the update's dialog.
  useEffect(() => onOpenUpdateAsked(onClose), [onClose]);
  return (
    <Dialog
      title={crashText(run.diagnosis).title}
      wide
      sheet
      initialFocus="dialog"
      onClose={onClose}
    >
      <div className={styles.body}>
        <img className={styles.picture} src={emoteUrl('fenek_dizzy')} alt="" draggable={false} />
        <div className={styles.text}>
          <p className={styles.name} dir="auto">
            {instance.displayName} · Minecraft {instance.versionId}
          </p>
          <CrashHelp
            instance={instance}
            run={run}
            onEditSettings={onEditSettings}
            onOpenBackups={onOpenBackups}
            busy={busy}
            onPlay={onPlay}
            bare
            install={install}
          />
        </div>
      </div>
    </Dialog>
  );
}
