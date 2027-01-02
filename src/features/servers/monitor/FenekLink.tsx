import { ErrorLine } from '../../../components/ErrorLine';
import { useEffect, useRef, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import dialog from '../../../components/Dialog.module.css';
import { HelpTip } from '../../../components/HelpTip';
import { Icon } from '../../../components/Icon';
import { Tag } from '../../../components/Tag';
import type { MonitorProblem, MyServer } from '../../../lib/contracts';
import { describeIpcError, ipc, monitorProblem } from '../../../lib/ipc';
import { onPhone } from '../../../lib/phone';
import { strings } from '../../../lib/strings';
import { agoText } from '../../../lib/time';
import { CopyLine } from './CopyLine';
import styles from './Monitor.module.css';
import own from './BuildsTab.module.css';

const m = strings.monitor;
const t = strings.monitor.mine.builds.link;

const LOADER_NAMES = { fabric: 'Fabric', neoforge: 'NeoForge' } as const;
/** How often the connect dialog asks whether the server's list came. */
const WAIT_MS = 10_000;
/** Mods named by name in "Not in the catalog"; the rest is a count. */
const NAMED = 5;

/**
 * "From the server" in a build's dialog: Fenek Link connected or not, what the
 * server's list made, and what its pack left out. The build names the pack's code.
 */
export function ServerSource({
  server,
  uploaded,
  onUploaded,
  onChanged,
}: {
  server: MyServer;
  /** What an uploaded pack file made; null till one is. */
  uploaded: Uploaded | null;
  onUploaded: (made: Uploaded | null) => void;
  onChanged: () => void;
}) {
  const [connecting, setConnecting] = useState(false);
  const dialogNow = connecting && (
    <ConnectDialog
      server={server}
      onChanged={onChanged}
      onClose={() => {
        setConnecting(false);
      }}
    />
  );
  // The dialog stays where it is when the key arrives and the rest changes.
  return (
    <>
      {uploaded === null && (
        <ServerState
          server={server}
          onConnect={() => {
            setConnecting(true);
          }}
        />
      )}
      <PackUpload uploaded={uploaded} onUploaded={onUploaded} />
      {dialogNow}
    </>
  );
}

/** A pack file the owner uploaded instead: its name and what the share took. */
export interface Uploaded {
  file: string;
  game: string | null;
  loader: string | null;
  code: string;
  linked: number;
  own: number;
  bundled: number;
}

type UploadStep = 'reading' | 'copying' | 'checking' | 'sending';
/** How often the copy of an uploaded pack is looked at. */
const COPY_MS = 3_000;
/** The copy is given up on after this long. */
const COPY_MOST_MS = 30 * 60_000;

/**
 * "Upload file": a.mrpack, a CurseForge zip or a zip of the server's folder becomes an
 * installation as any import does, then goes out by link as the owner's own pack, as the
 * Share screen sends one: the catalog's mods by their sums, the owner's own mods
 * to the check, the settings along. The build names that pack's code; it does not follow
 * the server.
 */
function PackUpload({
  uploaded,
  onUploaded,
}: {
  uploaded: Uploaded | null;
  onUploaded: (made: Uploaded | null) => void;
}) {
  const [step, setStep] = useState<UploadStep | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  // Closed with the screen: the wait for the copy stops and nothing is sent after it.
  const shown = useRef(true);
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
    };
  }, []);

  const gone = () => !shown.current;

  const run = async () => {
    setProblem(null);
    setStep('reading');
    try {
      const batch = await ipc.modsImportPick(false, t.pickFile);
      if (batch === null || gone()) return;
      const found = batch.found[0];
      if (found === undefined || found.game === null) {
        setProblem(t.uploadNone);
        return;
      }
      setStep('copying');
      const queued = await ipc.modsEnqueueImport([
        {
          key: found.key,
          displayName: found.name || t.uploadName,
          gameVersion: found.game,
          loader: found.loader,
        },
      ]);
      if (gone()) return;
      const made = queued.instances[0];
      if (made === undefined) {
        setProblem(t.uploadNone);
        return;
      }
      if (!(await copied(made.id, () => !gone()))) return;
      setStep('checking');
      const choice = { worlds: false, options: true };
      const check = await ipc.modsPublishCheck(made.id, choice);
      if (gone()) return;
      if (check.check.missing.length > 0) {
        setProblem(t.uploadMissing({ mods: check.check.missing.slice(0, NAMED).join(', ') }));
        return;
      }
      setStep('sending');
      const answer = await ipc.modsPublish({
        instanceId: made.id,
        form: {
          title: check.name,
          summary: '',
          body: '',
          version: check.nextForCode,
          changes: '',
          choice,
        },
        who: 'link',
        picture: null,
        asNew: false,
      });
      if (gone()) return;
      if (answer.outcome !== 'published' || answer.code === null) {
        setProblem(t.uploadRefused);
        return;
      }
      onUploaded({
        file: found.name,
        game: found.game,
        loader: found.loader,
        code: answer.code,
        linked: check.check.linked,
        own: check.check.own.length,
        bundled: check.check.bundled,
      });
    } catch (error) {
      if (gone()) return;
      setProblem(describeIpcError(error));
    } finally {
      if (!gone()) setStep(null);
    }
  };

  return (
    <div className={own.found}>
      {uploaded !== null && (
        <>
          <span className={own.name}>
            <Icon name="check" size={16} />
            <bdi>{uploaded.file}</bdi>
            {uploaded.game !== null && (
              <span className={own.note}>
                {' · '}
                {t.uploadGame({ game: uploaded.game, loader: uploaded.loader ?? '' })}
              </span>
            )}
          </span>
          <span className={own.note}>{t.uploadLinked({ count: uploaded.linked })}</span>
          {uploaded.own > 0 && (
            <span className={own.note}>{t.uploadOwn({ count: uploaded.own })}</span>
          )}
          {uploaded.bundled > 0 && (
            <span className={own.note}>{t.uploadBundled({ count: uploaded.bundled })}</span>
          )}
        </>
      )}
      {step !== null && <span className={own.note}>{t.uploadSteps[step]}</span>}
      {problem !== null && <span className={own.bad}>{problem}</span>}
      <span className={own.linkActions}>
        <Button
          variant="secondary"
          size="small"
          disabled={step !== null}
          onClick={() => void run()}
        >
          <Icon name="upload" size={16} />
          {uploaded === null ? t.upload : t.uploadAnother}
        </Button>
        {uploaded !== null && (
          <Button
            variant="ghost"
            size="small"
            disabled={step !== null}
            onClick={() => {
              onUploaded(null);
            }}
          >
            {t.uploadDrop}
          </Button>
        )}
        <HelpTip label={t.upload}>{t.uploadHelp}</HelpTip>
      </span>
    </div>
  );
}

/** Waits till the import has copied the installation (it is no longer busy). An
 * installation that left both the list and the queue was not made (the import failed or
 * it was deleted): nothing is left to wait for. */
async function copied(id: string, shown: () => boolean): Promise<boolean> {
  const until = Date.now() + COPY_MOST_MS;
  for (;;) {
    if (!shown()) return false;
    const snapshot = await ipc.getAppSnapshot();
    const instance = snapshot.instances.find((i) => i.id === id);
    if (!shown()) return false;
    const queued = snapshot.queue.some((q) => q.instanceId === id);
    if (instance === undefined && !queued) throw new Error(t.uploadNone);
    const waiting = queued || (instance?.busy ?? false);
    if (!waiting) return true;
    if (Date.now() > until) throw new Error(t.uploadSlow);
    await new Promise((done) => window.setTimeout(done, COPY_MS));
  }
}

/** Fenek Link connected or not, and what the server's list made. */
function ServerState({ server, onConnect }: { server: MyServer; onConnect: () => void }) {
  const link = server.link;
  const pack = link.pack;
  if (link.keyAt === null) {
    return (
      <div className={own.found}>
        <span className={own.linkActions}>
          <Button variant="primary" size="small" onClick={onConnect}>
            <Icon name="link" size={16} />
            {t.connect}
          </Button>
          <HelpTip label={t.connect}>{t.help}</HelpTip>
        </span>
      </div>
    );
  }
  const named = pack?.missing.slice(0, NAMED).map((mod) => `${mod.id} ${mod.version}`) ?? [];
  const more = (pack?.missing.length ?? 0) - named.length;
  return (
    <div className={own.found}>
      <span className={own.name}>
        <Icon name="link" size={16} />
        Fenek Link
        <Tag tone="success">{t.connected}</Tag>
      </span>
      {link.listAt === null || link.game === null || link.loader === null ? (
        <span className={own.note}>{t.waitingList}</span>
      ) : (
        <span className={own.note}>
          {t.facts({
            game: link.game,
            loader: LOADER_NAMES[link.loader],
            version: link.loaderVersion ?? '',
            count: link.mods,
            when: agoText(link.listAt),
          })}
        </span>
      )}
      {pack !== null && named.length > 0 && (
        <span className={own.bad}>
          <bdi>
            {t.notInCatalog({
              mods: more > 0 ? `${named.join(', ')} +${String(more)}` : named.join(', '),
            })}
          </bdi>
        </span>
      )}
      {pack !== null && pack.missing.length > 0 && link.game !== null && link.loader !== null && (
        <ModsUpload count={pack.missing.length} game={link.game} loader={link.loader} />
      )}
      {pack !== null && pack.serverOnly.length > 0 && (
        <span className={own.note}>{t.serverOnly({ count: pack.serverOnly.length })}</span>
      )}
      {pack !== null && pack.code === null && pack.problem === null && (
        <span className={own.bad}>{t.noPack}</span>
      )}
      {pack?.problem != null && (
        <span className={own.bad}>
          {pack.problem === 'limit' ? t.problemLimit : t.problemOther}
        </span>
      )}
      <span className={own.linkActions}>
        <Button variant="ghost" size="small" onClick={onConnect}>
          {t.again}
        </Button>
        <HelpTip label={t.connect}>{t.help}</HelpTip>
      </span>
    </div>
  );
}

/**
 * "Upload N mods": the server's mods the catalog lacks, one jar at a time from the
 * owner's disk, shared by link as the owner's own mods. The pack takes each once the
 * check passes and the monitor asks the catalog again.
 */
function ModsUpload({ count, game, loader }: { count: number; game: string; loader: string }) {
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<{ bad: boolean; text: string } | null>(null);

  const upload = async () => {
    setBusy(true);
    setSaid(null);
    try {
      const answer = await ipc.monitorLinkModUpload(t.uploadModTitle, game, loader);
      if (answer === null) return;
      if (answer.outcome === 'shared') {
        setSaid({ bad: false, text: answer.checking ? t.modChecking : t.modTaken });
      } else if (answer.outcome === 'inCatalog') {
        setSaid({ bad: false, text: t.modInCatalog({ title: answer.title }) });
      } else {
        setSaid({ bad: true, text: t.modRefused });
      }
    } catch (error) {
      setSaid({ bad: true, text: describeIpcError(error) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <span className={own.linkActions}>
        <Button variant="secondary" size="small" disabled={busy} onClick={() => void upload()}>
          <Icon name="upload" size={16} />
          {t.uploadMods({ count })}
        </Button>
        <HelpTip label={t.uploadMods({ count })}>{t.uploadModsHelp}</HelpTip>
      </span>
      {said !== null && <span className={said.bad ? own.bad : own.note}>{said.text}</span>}
    </>
  );
}

/**
 * Connect Fenek Link: download the mod, the config lines with a key (made at once when
 * the server has none; a new one only on the owner's press, since it stops the old one),
 * then a restart while the dialog waits for the server's list.
 */
function ConnectDialog({
  server,
  onChanged,
  onClose,
}: {
  server: MyServer;
  onChanged: () => void;
  onClose: () => void;
}) {
  const [key, setKey] = useState<string | null>(null);
  const [making, setMaking] = useState(false);
  const [problem, setProblem] = useState<MonitorProblem | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [saveFailed, setSaveFailed] = useState(false);
  const [listBefore] = useState(server.link.listAt);
  const came = key !== null && server.link.listAt !== null && server.link.listAt !== listBefore;

  const make = async () => {
    setMaking(true);
    setProblem(null);
    try {
      setKey(await ipc.monitorLinkKey(server.id));
      onChanged();
    } catch (error) {
      setProblem(monitorProblem(error));
    } finally {
      setMaking(false);
    }
  };

  // A server without a key gets one at once: nothing runs with it yet. Asked once per
  // dialog, outside rendering: each ask makes a new key and stops the one before.
  const asked = useRef(false);
  const hasKey = server.link.keyAt !== null;
  useEffect(() => {
    if (asked.current || hasKey) return;
    asked.current = true;
    void make();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- one ask per dialog
  }, [hasKey]);

  // While the owner restarts the server, its list is asked for now and then.
  useEffect(() => {
    if (key === null || came) return;
    const timer = window.setInterval(onChanged, WAIT_MS);
    return () => {
      window.clearInterval(timer);
    };
  }, [key, came, onChanged]);

  const download = async () => {
    setSaveFailed(false);
    try {
      const name = await ipc.monitorLinkModSave(t.saveTitle, onPhone());
      if (name !== null) setSaved(name);
    } catch {
      setSaveFailed(true);
    }
  };

  return (
    <Dialog title={t.title} onClose={onClose}>
      <ol className={own.linkSteps}>
        <li>
          <span className={own.name}>{t.stepMod}</span>
          <span className={own.linkActions}>
            <Button variant="secondary" size="small" onClick={() => void download()}>
              <Icon name="downloads" size={16} />
              {t.download}
            </Button>
          </span>
          {saved !== null && <span className={own.note}>{t.downloaded({ name: saved })}</span>}
          {saveFailed && <span className={own.bad}>{t.downloadFailed}</span>}
        </li>
        <li>
          <span className={own.name}>
            {t.stepKey} <HelpTip label={t.stepKey}>{t.keyHint}</HelpTip>
          </span>
          {key !== null ? (
            <ul className={own.copyLines}>
              <CopyLine label="listing" value={`listing=${server.id}`} />
              <CopyLine label="key" value={`key=${key}`} />
            </ul>
          ) : making ? (
            <span className={own.note}>{t.makingKey}</span>
          ) : (
            server.link.keyAt !== null && (
              <>
                <span className={own.note}>{t.keyMade({ when: agoText(server.link.keyAt) })}</span>
                <span className={own.linkActions}>
                  <Button variant="secondary" size="small" onClick={() => void make()}>
                    {t.newKey}
                  </Button>
                </span>
              </>
            )
          )}
          {problem !== null && (
            <ErrorLine className={styles.error}>{m.problems[problem]}</ErrorLine>
          )}
        </li>
        <li>
          <span className={own.name}>{t.stepRestart}</span>
          {key !== null && (
            <span className={came ? own.ok : own.note} role="status">
              {came ? (
                <>
                  <Icon name="check" size={16} />
                  {t.listCame({ count: server.link.mods })}
                </>
              ) : (
                <>
                  <Icon name="clock" size={14} />
                  {t.waitingList}
                </>
              )}
            </span>
          )}
        </li>
      </ol>
      <div className={dialog.actions}>
        <Button variant={came ? 'primary' : 'secondary'} onClick={onClose}>
          {t.done}
        </Button>
      </div>
    </Dialog>
  );
}
