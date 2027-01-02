import { useCallback, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { PickList } from '../../components/PickList';
import type {
  InstanceSummary,
  TouchChanged,
  TouchFound,
  TouchLayoutFile,
  TouchLoaded,
} from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { useAppStore } from '../../lib/store';
import { strings } from '../../lib/strings';
import { touchShareBody } from '../../lib/touchShare';
import { useCommand } from '../../lib/useCommand';
import { FriendsPart } from '../friends/ShareWithFriends';
import { TouchPicture } from './TouchPicture';
import { useTouchPictures } from './useTouchPictures';
import type { useTouchUndo } from './useTouchUndo';
import rows from '../../components/ButtonRow.module.css';
import styles from './TouchCard.module.css';

/** The value of "All installations" in the list: no installation has such an ID. */
const ALL = 'all';

/** "Layout is on · Undo", after a layout was put in. */
export function TouchSaid({
  undo,
  back,
  held,
  onUndone,
}: {
  undo: number;
  back: ReturnType<typeof useTouchUndo>;
  held: boolean;
  onUndone: () => void;
}) {
  const t = strings.touch;
  return (
    <>
      <p className={styles.said} role="status">
        <Icon name="check" size={16} />
        <span>{t.done}</span>
        <Button
          size="small"
          variant="ghost"
          disabled={held || back.pending}
          onClick={() => {
            void back.run(undo).then((done) => {
              if (done === true) onUndone();
            });
          }}
        >
          {t.undo}
        </Button>
      </p>
      {back.error !== null && <Notice tone="danger">{back.error}</Notice>}
    </>
  );
}

/** "Share the layout" of an installation: into a friend's chat, as a file, as a code. */
export function TouchShareWindow({
  instanceId,
  layout,
  onClose,
}: {
  instanceId: string;
  layout: TouchLayoutFile;
  onClose: () => void;
}) {
  const t = strings.touch.shareWindow;
  const { width, height, pictures } = useTouchPictures(instanceId, [layout]);
  const [done, setDone] = useState<'file' | 'code' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const out = (what: 'file' | 'code', send: () => Promise<boolean>) => {
    setPending(true);
    setError(null);
    setDone(null);
    send()
      .then((sent) => {
        if (sent) setDone(what);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setPending(false);
      });
  };
  return (
    <Dialog title={t.title} onClose={onClose}>
      <div className={[styles.body, styles.beside].join(' ')}>
        <TouchPicture items={pictures[0] ?? null} width={width} height={height} />
        <div className={styles.body}>
          <FriendsPart
            onLeave={onClose}
            share={{
              body: async () => {
                const body = touchShareBody(t.message, await ipc.touchCode(instanceId));
                if (body === null) throw new TooLong();
                return body;
              },
              failedWhy: (e) => (e instanceof TooLong ? t.tooLong : null),
              url: null,
              name: '',
              detail: '',
              detailLtr: false,
              icon: null,
              words: {
                ...strings.servers.share,
                lead: t.lead,
                invite: t.send,
                inviteName: t.sendTo,
                signedOut: t.signedOut,
                noFriends: t.noFriends,
              },
            }}
          />
          <div className={rows.row}>
            <Button
              disabled={pending}
              onClick={() => {
                out('file', () => ipc.saveTouchLayout(instanceId, t.title).then((n) => n !== null));
              }}
            >
              <Icon name={done === 'file' ? 'check' : 'share'} size={16} />
              {done === 'file' ? t.saved : t.file}
            </Button>
            <Button
              disabled={pending}
              onClick={() => {
                out('code', async () => {
                  await navigator.clipboard.writeText(await ipc.touchCode(instanceId));
                  return true;
                });
              }}
            >
              <Icon name={done === 'code' ? 'check' : 'copy'} size={16} />
              {done === 'code' ? t.copied : t.code}
            </Button>
          </div>
          {error !== null && <Notice tone="danger">{error}</Notice>}
        </div>
      </div>
    </Dialog>
  );
}

/** The layout's code is longer than a chat message. */
class TooLong extends Error {}

/** "Load a layout": a file or a code, then the layout itself ({@link TouchGotWindow}). */
export function TouchLoadWindow({
  instance,
  onClose,
  onPut,
}: {
  instance: InstanceSummary;
  onClose: () => void;
  onPut: (changed: TouchChanged) => void;
}) {
  const t = strings.touch.loadWindow;
  const got = strings.touch.got;
  const [found, setFound] = useState<Extract<TouchLoaded, { kind: 'found' }> | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const load = (from: 'file' | 'clipboard') => {
    setPending(true);
    setProblem(null);
    ipc
      .loadTouchLayout(from, t.title)
      .then((read) => {
        if (read.kind === 'found') setFound(read);
        else if (read.kind === 'newer') setProblem(t.newer({ launcher: read.launcher }));
        else if (read.kind === 'not_a_layout') {
          setProblem(from === 'file' ? t.wrongFile : t.wrongCode);
        }
      })
      .catch((e: unknown) => {
        setProblem(describeIpcError(e));
      })
      .finally(() => {
        setPending(false);
      });
  };
  if (found !== null) {
    return (
      <TouchGotWindow
        title={got.fromLauncher({ launcher: found.launcher })}
        found={found}
        lost={found.lost}
        instances={[instance]}
        onClose={onClose}
        onPut={onPut}
      />
    );
  }
  return (
    <Dialog title={t.title} onClose={onClose}>
      <div className={styles.body}>
        {problem === null ? (
          <p className={styles.text}>{t.text}</p>
        ) : (
          <Notice tone="warning">{problem}</Notice>
        )}
        <div className={rows.row}>
          <Button
            variant="primary"
            disabled={pending}
            onClick={() => {
              load('file');
            }}
          >
            <Icon name="folder" size={16} />
            {t.pick}
          </Button>
          <Button
            disabled={pending}
            onClick={() => {
              load('clipboard');
            }}
          >
            <Icon name="copy" size={16} />
            {t.paste}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

/** A layout from someone else: its picture on this phone, what did not come over, and
 * where to put it. */
export function TouchGotWindow({
  title,
  found,
  lost = [],
  instances,
  onClose,
  onPut,
}: {
  title: string;
  found: TouchFound;
  lost?: readonly string[];
  /** Where it can go besides every installation, the likeliest first. */
  instances: readonly InstanceSummary[];
  onClose: () => void;
  onPut: (changed: TouchChanged) => void;
}) {
  const t = strings.touch.got;
  const facts = strings.touch.facts({
    scheme: strings.touch.schemes[found.scheme],
    keys: strings.touch.ownKeys({ count: found.keys }),
  });
  const id = useId();
  const store = useAppStore();
  const [chosen, setChosen] = useState<string | null>(null);
  const there = chosen === ALL || instances.some((one) => one.id === chosen);
  const target = (there ? chosen : instances[0]?.id) ?? ALL;
  const every = store.status === 'ready' ? store.snapshot.instances : instances;
  const running = every.some((one) => one.busy && (target === ALL || one.id === target));
  // The mods it does not name go where the controls put them, as they will once it is on.
  const { width, height, pictures } = useTouchPictures(target === ALL ? null : target, [
    { ...found.layout, autoMods: true },
  ]);
  const put = useCommand(
    useCallback(
      (requestId: string, instanceId: string | null, layout: TouchLayoutFile) =>
        ipc.putTouchLayout({ instanceId, layout }, requestId),
      [],
    ),
  );
  return (
    <Dialog title={title} onClose={onClose} closable={!put.pending}>
      <div className={[styles.body, styles.beside].join(' ')}>
        <TouchPicture items={pictures[0] ?? null} width={width} height={height} />
        <div className={styles.body}>
          <p className={styles.text}>{facts}</p>
          {lost.length > 0 && (
            <details className={styles.lost}>
              <summary>{t.lost({ count: lost.length })}</summary>
              <p className={styles.text}>{t.lostNames({ names: lost.join(', ') })}</p>
            </details>
          )}
          <div className={styles.where}>
            <span id={id} className={styles.label}>
              {t.where}
            </span>
            <PickList
              labelledBy={id}
              value={target}
              disabled={put.pending}
              onChange={(next) => {
                // What failed for another installation says nothing of this one.
                put.reset();
                setChosen(next);
              }}
              options={[
                ...instances.map((one) => ({
                  value: one.id,
                  label: <bdi>{one.displayName}</bdi>,
                  text: one.displayName,
                })),
                { value: ALL, label: t.all, text: t.all },
              ]}
            />
          </div>
          {running && <Notice tone="info">{t.running}</Notice>}
          {put.error !== null && !running && <Notice tone="danger">{t.failed}</Notice>}
          <Button
            variant="primary"
            disabled={running || put.pending}
            onClick={() => {
              void put.run(target === ALL ? null : target, found.layout).then((changed) => {
                if (changed !== undefined) onPut(changed);
              });
            }}
          >
            {put.error !== null && !running ? t.again : t.put}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
