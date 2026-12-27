import { useState } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Tag } from '../../components/Tag';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, ModsShare, ModsSharedFile } from '../../lib/contracts';
import { formatBytes, gameVersionName } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { useParentPin } from '../parental/useParentPin';
import { ProjectIcon } from './CatalogTile';
import { isolate, runsModsOf } from './helpers';
import styles from './Mods.module.css';

/** "Mod · Minecraft 1.21.1 · Fabric · 46.9 KiB". */
function facts(share: ModsShare, file: ModsSharedFile): string {
  const own = strings.mods.ownShare;
  const names = strings.loaders.names as Record<string, string | undefined>;
  return [
    file.kind === 'mod'
      ? own.kindMod
      : file.kind === 'resourcepack'
        ? own.kindResourcepack
        : own.kindShader,
    share.game == null ? null : strings.loaders.game({ version: gameVersionName(share.game) }),
    share.loader == null ? null : (names[share.loader] ?? null),
    formatBytes(file.size),
  ]
    .filter((part) => part !== null)
    .map(isolate)
    .join(' · ');
}

/**
 * A player's own file behind a code: what it is, and installing it into
 * one of the player's installations that can run it. A file the catalog still
 * checks installs on a computer only, said before, and plays walled off there;
 * a phone waits for the check.
 */
export function SharedFileOffer({
  share,
  file,
  from,
  instances,
  onInstalled,
}: {
  share: ModsShare;
  file: ModsSharedFile;
  /** The friend who shared it, when it came from a chat. */
  from: string | null;
  instances: readonly InstanceSummary[];
  onInstalled: (instanceId: string) => void;
}) {
  const t = strings.mods.code;
  const card = strings.friends.pack;
  const loader = share.loader ?? null;
  const fitting =
    file.kind === 'mod' && loader !== null
      ? instances.filter((i) => runsModsOf(i, loader))
      : [...instances];
  // The installation of the file's own game version first: a mod for another one stops the game.
  const first = fitting.find((i) => i.versionId === share.game) ?? fitting[0];
  const [picked, setPicked] = useState('');
  // The installations may change while this is open: one that is gone is not kept.
  const chosen = (fitting.find((i) => i.id === picked) ?? first)?.id ?? '';
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const pin = useParentPin();
  const names = strings.loaders.names as Record<string, string | undefined>;
  const install = () => {
    if (chosen === '' || busy) return;
    setBusy(true);
    setError(null);
    ipc
      .modsInstallShared({ instanceId: chosen, code: share.code, from: from ?? '' })
      .then(() => {
        onInstalled(chosen);
      })
      .catch((e: unknown) => {
        setBusy(false);
        // The parent asked for the PIN before another player's file.
        if (pin.asked(e, install)) return;
        setError(describeIpcError(e));
      });
  };
  return (
    <div className={styles.shareCard}>
      <div className={styles.sharedFileHead}>
        <ProjectIcon
          hit={{ icon: file.icon, title: share.title, slug: share.code }}
          className={styles.sharedFileIcon}
        />
        <span className={styles.sharedFileText}>
          <strong>
            <bdi>{share.title}</bdi>
          </strong>
          <span className={styles.muted}>{facts(share, file)}</span>
        </span>
      </div>
      {file.summary !== '' && (
        <p>
          <bdi>{file.summary}</bdi>
        </p>
      )}
      <p className={styles.sharedFileTags}>
        <Tag>{file.checking ? card.checking : card.madeByPlayer}</Tag>
        <HelpTip label={file.checking ? card.checking : card.madeByPlayer}>
          {file.checking ? card.checkingTip : card.madeByPlayerTip}
        </HelpTip>
      </p>
      {file.checking && onPhone() ? (
        <Notice tone="info">{t.fileWaits}</Notice>
      ) : fitting.length === 0 ? (
        <Notice tone="warning">
          {instances.length === 0 || loader === null
            ? t.fileNoInstallations
            : t.fileNoFit({ loader: names[loader] ?? loader })}
        </Notice>
      ) : (
        <>
          <Field label={t.fileInto}>
            {(props) => (
              <select
                {...props}
                className={forms.select}
                value={chosen}
                onChange={(event) => {
                  setPicked(event.target.value);
                }}
              >
                {fitting.map((i) => (
                  <option key={i.id} value={i.id}>
                    {i.displayName}
                  </option>
                ))}
              </select>
            )}
          </Field>
          {file.checking && <Notice tone="warning">{t.fileWalled}</Notice>}
          {error !== null && <Notice tone="danger">{error}</Notice>}
          <div className={forms.actions}>
            <Button variant="primary" size="small" disabled={busy} onClick={install}>
              <Icon name="downloads" size={16} />
              {strings.friends.pack.install}
            </Button>
          </div>
        </>
      )}
      {pin.dialog}
    </div>
  );
}
