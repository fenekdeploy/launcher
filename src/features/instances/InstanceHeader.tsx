import { useRef, useState, type ReactNode } from 'react';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import { useAppInfo } from '../../app/useAppInfo';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import { Notice } from '../../components/Notice';
import { StatusBadge } from '../../components/StatusBadge';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, RunSummary } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { LogShareDialog } from '../logShare/LogShareDialog';
import { ServerPackDialog } from '../serverPack/ServerPackDialog';
import { SteamDialog } from '../steam/SteamDialog';
import { useSteamState } from '../steam/useSteamState';
import { DeleteInstance } from './DeleteInstance';
import { DuplicateInstance } from './DuplicateInstance';
import { onPhone } from './onPhone';
import { UpdateFromComputer, WorldToComputer } from './FromComputer';
import { ToPhone } from './ToPhone';
import { healthTone } from './healthTone';
import { useIconSource } from './icons/iconSources';
import { autoKey, lookOf } from './icons/installIcon';
import styles from './Instances.module.css';
import { lastRunLine } from './lastRunLine';
import { gameLabel } from './loaderLabel';
import { RtxTag } from './rtx/RtxCard';

/** The longest name an installation takes (the core checks it too). */
const NAME_MAX_LENGTH = 64;

interface InstanceHeaderProps {
  instance: InstanceSummary;
  /** The id of the name's heading, which names the whole panel. */
  headingId: string;
  /** The session's last finished game, for how long the last game ran. */
  lastRun: RunSummary | null;
  /** Something runs, so the installation cannot be deleted or duplicated now. */
  busy: boolean;
  /** What the list says after a delete or a duplicate. */
  onMessage: (message: string) => void;
  /** The modpack it was made from, on its page in the catalog. */
  onOpenPack?: ((projectId: string) => void) | undefined;
  /** On a phone, the computer it came from (stage 7): it updates from it and
   * gives worlds back. */
  fromComputer?: string | null;
  /** The installation's own tools first in the menu: Verify files, its folders, Backups
   * and a note. */
  tools?: readonly MenuItem[];
  /** Buttons before ⋯ in the head's row: a phone's Content and Settings icons. */
  actions?: ReactNode;
}

/** The shortcuts this computer makes: the desktop on every computer, a menu on
 * Windows (Start) and Linux (applications); none on a phone. */
function useShortcutPlaces(): { desktop: boolean; menu: string | null; steam: boolean } {
  const { state } = useAppInfo();
  // A test's core may answer without the info.
  const os = state.status === 'ready' ? ((state.info as { os?: string } | null)?.os ?? null) : null;
  if (os === null || os === 'android' || os === 'ios')
    return { desktop: false, menu: null, steam: false };
  const s = strings.instanceShortcut;
  return {
    desktop: true,
    menu: os === 'windows' ? s.menuWindows : os === 'linux' ? s.menuLinux : null,
    steam: true,
  };
}

/**
 * The chosen installation's head: tile, name, version, state and the last game, with
 * Rename, Duplicate, Export as a server, To the phone and Delete in a menu: Rename opens under the head,
 * Duplicate, To the phone and Delete open a dialog. Shortcuts that
 * start its game are made from the menu and said in the list's message.
 * One made from a catalog modpack has Open in catalog there too.
 */
export function InstanceHeader({
  instance,
  headingId,
  lastRun,
  busy,
  onMessage,
  onOpenPack,
  fromComputer = null,
  tools = [],
  actions,
}: InstanceHeaderProps) {
  const iconSource = useIconSource(instance.id);
  const packProject = iconSource?.packProject ?? null;
  const [open, setOpen] = useState<
    | 'rename'
    | 'duplicate'
    | 'phone'
    | 'delete'
    | 'steam'
    | 'server'
    | 'update'
    | 'back'
    | 'log'
    | null
  >(null);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const line = lastRunLine(instance, lastRun);
  const health = instance.health;
  const places = useShortcutPlaces();
  // A tile in Steam: offered where Steam is found.
  const { steam, refresh: refreshSteam } = useSteamState(places.steam);
  const inSteam = steam?.instances.includes(instance.id) === true;
  const shortcut = (place: 'desktop' | 'menu') => {
    ipc
      .instanceShortcut(instance.id, place)
      .then((name) => {
        onMessage(strings.instanceShortcut.made({ name }));
      })
      .catch(() => {
        onMessage(strings.instanceShortcut.failed);
      });
  };

  // The control that had focus goes away with the block: the name takes it.
  const close = () => {
    setOpen(null);
    headingRef.current?.focus();
  };

  return (
    <>
      <header className={styles.head}>
        {/* A phone: the list above already shows the picture. */}
        {!onPhone() && <InstanceTile id={instance.id} size={56} />}
        <div className={styles.headText}>
          <div className={styles.headTitle}>
            <h3 id={headingId} ref={headingRef} tabIndex={-1} className={styles.name}>
              {instance.displayName}
            </h3>
            {instance.rtx !== null && <RtxTag />}
            {/* Ready is the usual state: the list says it; the head says only the rest. */}
            {(health !== 'ready' || instance.busy) && (
              <StatusBadge
                className={styles.headState}
                tone={healthTone[health]}
                label={instance.busy ? strings.instances.busy : strings.instances.health[health]}
              />
            )}
          </div>
          {/* The version as plain words under the name, then the last game
              (no pill). */}
          <p className={styles.lastRun}>
            <bdi>{gameLabel(instance)}</bdi>
            {line !== null && ` · ${line}`}
          </p>
        </div>
        {actions}
        <MoreMenu
          label={strings.instances.actions}
          ariaLabel={strings.instances.actions}
          icon={<Icon name="more" />}
          caret={false}
          current={false}
          buttonClassName={styles.moreButton}
          entries={[
            ...tools,
            ...(tools.length > 0 ? [{ kind: 'separator' as const, key: 'tools' }] : []),
            ...(packProject !== null && onOpenPack !== undefined
              ? [
                  {
                    kind: 'item' as const,
                    key: 'catalog',
                    label: strings.details.openInCatalog,
                    onSelect: () => {
                      onOpenPack(packProject);
                    },
                  },
                ]
              : []),
            {
              kind: 'item',
              key: 'rename',
              label: strings.details.rename,
              onSelect: () => {
                setOpen('rename');
              },
            },
            {
              kind: 'item',
              key: 'duplicate',
              label: strings.duplicateInstance.action,
              onSelect: () => {
                setOpen('duplicate');
              },
            },
            ...(places.desktop
              ? [
                  {
                    kind: 'item' as const,
                    key: 'shortcut-desktop',
                    label: strings.instanceShortcut.desktop,
                    onSelect: () => {
                      shortcut('desktop');
                    },
                  },
                ]
              : []),
            ...(places.menu !== null
              ? [
                  {
                    kind: 'item' as const,
                    key: 'shortcut-menu',
                    label: places.menu,
                    onSelect: () => {
                      shortcut('menu');
                    },
                  },
                ]
              : []),
            ...(steam?.found === true
              ? [
                  {
                    kind: 'item' as const,
                    key: 'steam',
                    label: inSteam ? strings.steam.remove : strings.steam.add,
                    onSelect: () => {
                      refreshSteam();
                      setOpen('steam');
                    },
                  },
                ]
              : []),
            // A phone takes installations; it does not give them.
            ...(onPhone()
              ? fromComputer === null
                ? []
                : [
                    {
                      kind: 'item' as const,
                      key: 'update',
                      label: strings.fromComputer.update,
                      onSelect: () => {
                        setOpen('update');
                      },
                    },
                    {
                      kind: 'item' as const,
                      key: 'back',
                      label: strings.fromComputer.back,
                      onSelect: () => {
                        setOpen('back');
                      },
                    },
                  ]
              : [
                  {
                    kind: 'item' as const,
                    key: 'server',
                    label: strings.serverPack.action,
                    onSelect: () => {
                      setOpen('server');
                    },
                  },
                  {
                    kind: 'item' as const,
                    key: 'phone',
                    label: strings.toPhone.action,
                    onSelect: () => {
                      setOpen('phone');
                    },
                  },
                ]),
            // The last game's log as a link, when this installation played it.
            ...(lastRun !== null && lastRun.instanceId === instance.id && lastRun.endedAt !== null
              ? [
                  {
                    kind: 'item' as const,
                    key: 'log',
                    label: strings.logShare.action,
                    onSelect: () => {
                      setOpen('log');
                    },
                  },
                ]
              : []),
            { kind: 'separator', key: 'end' },
            {
              kind: 'item',
              key: 'delete',
              danger: true,
              label: strings.deleteInstance.delete,
              onSelect: () => {
                setOpen('delete');
              },
            },
          ]}
        />
      </header>
      {open === 'rename' && (
        <div className={styles.inlineBlock}>
          <RenameForm key={instance.id} instance={instance} onClose={close} />
        </div>
      )}
      {open === 'duplicate' && (
        <DuplicateInstance
          key={instance.id}
          instance={instance}
          busy={busy}
          onDone={(message) => {
            setOpen(null);
            onMessage(message);
          }}
          onClose={close}
        />
      )}
      {open === 'steam' && steam !== null && (
        <SteamDialog
          target={{
            instanceId: instance.id,
            name: instance.displayName,
            label: gameLabel(instance),
            mark: {
              kind: 'look',
              look:
                iconSource !== null
                  ? lookOf(iconSource)
                  : {
                      kind: 'art',
                      key: autoKey({ id: instance.id, versionId: '', loader: null }),
                      ground: null,
                    },
            },
          }}
          mode={inSteam ? 'remove' : 'add'}
          steam={steam}
          onDone={(message) => {
            setOpen(null);
            refreshSteam();
            onMessage(message);
          }}
          onClose={close}
        />
      )}
      {open === 'server' && (
        <ServerPackDialog
          key={instance.id}
          source={{ kind: 'instance', id: instance.id }}
          onClose={close}
        />
      )}
      {open === 'log' && lastRun !== null && (
        <LogShareDialog
          subject={{ type: 'run', instanceId: instance.id, runId: lastRun.runId }}
          onClose={close}
        />
      )}
      {open === 'phone' && <ToPhone key={instance.id} instance={instance} onClose={close} />}
      {open === 'update' && fromComputer !== null && (
        <UpdateFromComputer
          key={instance.id}
          instance={instance}
          computer={fromComputer}
          onClose={close}
        />
      )}
      {open === 'back' && fromComputer !== null && (
        <WorldToComputer
          key={instance.id}
          instance={instance}
          computer={fromComputer}
          onClose={close}
        />
      )}
      {open === 'delete' && (
        <DeleteInstance
          key={instance.id}
          instance={instance}
          busy={busy}
          onDeleted={onMessage}
          onClose={close}
        />
      )}
    </>
  );
}

/** The installation's name; saved on request, also while it is busy. */
function RenameForm({ instance, onClose }: { instance: InstanceSummary; onClose: () => void }) {
  const [draft, setDraft] = useState(instance.displayName);
  const rename = useCommand((requestId: string, displayName: string) =>
    ipc.renameInstance({ instanceId: instance.id, displayName }, requestId),
  );
  const changed = draft.trim() !== instance.displayName;
  return (
    <form
      className={forms.form}
      onSubmit={(event) => {
        event.preventDefault();
        void rename.run(draft).then((result) => {
          // The new name shows in the head: the form has done its job.
          if (result) onClose();
        });
      }}
    >
      <Field label={strings.details.name}>
        {(props) => (
          <input
            {...props}
            className={forms.input}
            value={draft}
            maxLength={NAME_MAX_LENGTH}
            autoComplete="off"
            spellCheck={false}
            // Opened on purpose from the menu: typing starts here.
            autoFocus
            onChange={(event) => {
              setDraft(event.target.value.slice(0, NAME_MAX_LENGTH));
            }}
            onKeyDown={(event) => {
              if (event.key === 'Escape') {
                event.preventDefault();
                onClose();
              }
            }}
          />
        )}
      </Field>
      <div className={forms.actions}>
        <Button
          type="submit"
          variant="primary"
          disabled={rename.pending || !changed || draft.trim() === ''}
        >
          {strings.details.rename}
        </Button>
        <Button disabled={rename.pending} onClick={onClose}>
          {strings.details.cancel}
        </Button>
      </div>
      {rename.error !== null && <Notice tone="danger">{rename.error}</Notice>}
    </form>
  );
}
