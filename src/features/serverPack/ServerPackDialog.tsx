import { useEffect, useMemo, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Dialog } from '../../components/Dialog';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import forms from '../../components/forms.module.css';
import type {
  ServerPackPreview,
  ServerPackRequest,
  ServerPackResult,
  ServerPackSource,
  ServerPackStage,
} from '../../lib/contracts';
import { formatBytes, gameVersionName } from '../../lib/format';
import { describeIpcError, ipc, onServerPackStage } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { EulaCheck } from '../worlds/EulaCheck';
import styles from './ServerPack.module.css';

const t = strings.serverPack;

/** The memory a server pack may ask for, in GB (the core checks 2 to 16). */
const MEMORY_GB = [2, 3, 4, 6, 8, 10, 12, 16];

/** A loader's name as the window shows it. */
function loaderName(kind: string): string {
  switch (kind) {
    case 'fabric':
      return 'Fabric';
    case 'quilt':
      return 'Quilt';
    case 'neoforge':
      return 'NeoForge';
    default:
      return 'Forge';
  }
}

/** A Minecraft name, as the core checks it too. */
const NICK = /^[A-Za-z0-9_]{3,16}$/;

/** The file name of a pack path, for the list. */
function fileOf(path: string): string {
  return path.slice(path.lastIndexOf('/') + 1);
}

/**
 * Exporting an installation, or a world with friends, as a server of the player's
 * own: which mods go, the world, memory, who may join and the EULA, then a
 * zip or a folder. The launcher then starts the pack once on this computer, and a
 * mod that stops it can be taken off with one press.
 */
export function ServerPackDialog({
  source,
  members = [],
  onClose,
}: {
  source: ServerPackSource;
  /** A world with friends' members, by nick, for the whitelist. */
  members?: readonly string[];
  onClose: () => void;
}) {
  const [preview, setPreview] = useState<ServerPackPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [removed, setRemoved] = useState<string[]>([]);
  const [save, setSave] = useState<string | null>(null);
  const [memory, setMemory] = useState(4);
  const [access, setAccess] = useState<ServerPackRequest['access']>('listed');
  const [listed, setListed] = useState<Set<string>>(new Set());
  const [eula, setEula] = useState(false);
  const [added, setAdded] = useState<string[]>([]);
  const [draft, setDraft] = useState('');
  const [working, setWorking] = useState(false);
  const [stage, setStage] = useState<ServerPackStage | null>(null);
  const [result, setResult] = useState<ServerPackResult | null>(null);

  useEffect(() => {
    let live = true;
    ipc
      .serverPackPreview(source)
      .then((found) => {
        if (!live) return;
        setPreview(found);
        setMemory(Math.max(2, Math.round(found.heapMib / 1024)));
        setListed(new Set([...found.accounts, ...members]));
      })
      .catch((e: unknown) => {
        if (live) setError(describeIpcError(e));
      });
    return () => {
      live = false;
    };
    // The window is for one source; members come with it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source.kind, source.id]);

  useEffect(() => (working ? onServerPackStage(setStage) : undefined), [working]);

  const people = useMemo(() => {
    if (preview === null) return [];
    const own = preview.accounts.map((name) => ({ name, own: true }));
    const friends = members
      .filter((nick) => !preview.accounts.includes(nick))
      .map((name) => ({ name, own: false }));
    const known = new Set([...own, ...friends].map((p) => p.name.toLowerCase()));
    const typed = added
      .filter((name) => !known.has(name.toLowerCase()))
      .map((name) => ({ name, own: false }));
    return [...own, ...friends, ...typed];
  }, [preview, members, added]);

  const addPlayer = () => {
    const name = draft;
    setAdded((now) =>
      now.some((n) => n.toLowerCase() === name.toLowerCase()) ? now : [...now, name],
    );
    setListed((now) => new Set(now).add(name));
    setDraft('');
  };

  if (preview === null) {
    return (
      <Dialog title={t.action} onClose={onClose}>
        {error === null ? (
          <Loading label={t.loading} />
        ) : (
          <>
            <Notice tone="danger">{t.unavailable({ reason: error })}</Notice>
            <div className={forms.actions}>
              <Button onClick={onClose}>{t.close}</Button>
            </div>
          </>
        )}
      </Dialog>
    );
  }

  const mods = preview.items.filter((item) => item.isMod);
  const onServer = mods.filter((item) => item.side !== 'client' && !removed.includes(item.path));
  const clientOnly = mods.filter((item) => item.side === 'client');
  const sideText = (item: ServerPackPreview['items'][number]) => {
    if (item.side === 'client') return t.clientOnly;
    if (item.sideFrom === 'jar') return t.sideJar;
    if (item.sideFrom === 'catalog') return t.sideCatalog;
    return t.sideDefault;
  };

  const request = (gone: string[]): ServerPackRequest => ({
    source,
    removed: gone,
    save: source.kind === 'instance' ? save : null,
    heapMib: memory * 1024,
    eula,
    access,
    players:
      access !== 'everyone'
        ? people.filter((p) => listed.has(p.name)).map((p) => ({ name: p.name, own: p.own }))
        : [],
    readme: t.readme({
      name: preview.name,
      minecraft: preview.minecraft,
      loader:
        preview.loader === null
          ? ''
          : ` · ${loaderName(preview.loader.kind)} ${preview.loader.version}`,
      java: '{java}',
      start: preview.panelStart,
      memory,
    }),
  });

  const run = (gone: string[], folder: boolean, again: string | null) => {
    setWorking(true);
    setError(null);
    setStage(null);
    setRemoved(gone);
    ipc
      .serverPackExport(request(gone), folder, again, t.action)
      .then((done) => {
        if (done.saved) setResult(done);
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
  const game =
    preview.loader === null
      ? t.game({ minecraft: gameVersionName(preview.minecraft) })
      : t.gameLoader({
          minecraft: gameVersionName(preview.minecraft),
          loader: loaderName(preview.loader.kind),
          version: preview.loader.version,
        });

  if (result?.made != null) {
    const made = result.made;
    const check = made.check;
    return (
      <Dialog title={t.title({ name: preview.name })} onClose={close} wide>
        <div className={styles.body}>
          <Notice tone={check?.kind === 'failed' ? 'warning' : 'info'}>
            {t.saved({ name: result.fileName ?? '', size: formatBytes(made.bytes) })}{' '}
            {check === null ? t.unchecked : check.kind === 'started' ? t.started : t.failed}
          </Notice>
          {check?.kind === 'failed' && (
            <>
              <p className={styles.muted}>{describeIpcError(check.error)}</p>
              {check.file !== null && (
                <div className={styles.actions}>
                  <Button
                    variant="primary"
                    disabled={working}
                    onClick={() => {
                      const file = check.file;
                      if (file === null) return;
                      setResult(null);
                      run([...removed, file], false, result.again);
                    }}
                  >
                    {t.remove({ mod: check.modName ?? fileOf(check.file) })}
                  </Button>
                </div>
              )}
            </>
          )}
          <section className={styles.group} aria-label={t.next}>
            <h3 className={styles.legend}>{t.next}</h3>
            <ol className={styles.steps}>
              <li>{t.step1}</li>
              <li>{t.step2({ java: made.javaMajor, start: made.panelStart })}</li>
              <li>{t.step3}</li>
            </ol>
          </section>
          <div className={forms.actions}>
            <Button onClick={close}>{t.close}</Button>
          </div>
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog title={t.title({ name: preview.name })} onClose={close} closable={!working} cross wide>
      <div className={styles.body}>
        <p className={styles.muted}>{t.intro}</p>
        <p>
          <bdi>{game}</bdi>
        </p>

        {mods.length > 0 && (
          <details className={styles.group}>
            <summary>
              {t.mods({ on: onServer.length, all: mods.length, client: clientOnly.length })}
            </summary>
            <ul className={styles.mods} aria-label={t.modsList}>
              {preview.items.map((item) => (
                <li key={item.path} className={styles.mod}>
                  <label className={styles.check}>
                    <input
                      type="checkbox"
                      checked={item.side !== 'client' && !removed.includes(item.path)}
                      disabled={working || item.side === 'client'}
                      onChange={(event) => {
                        setRemoved((now) =>
                          event.target.checked
                            ? now.filter((p) => p !== item.path)
                            : [...now, item.path],
                        );
                      }}
                    />
                    <bdi className={styles.modName}>{item.title ?? fileOf(item.path)}</bdi>
                  </label>
                  <span className={styles.side}>{sideText(item)}</span>
                </li>
              ))}
            </ul>
          </details>
        )}

        <fieldset className={styles.group} disabled={working}>
          <legend className={styles.legend}>{t.world}</legend>
          {source.kind === 'instance' ? (
            <select
              className={forms.select}
              aria-label={t.world}
              value={save ?? ''}
              onChange={(event) => {
                setSave(event.target.value === '' ? null : event.target.value);
              }}
            >
              <option value="">{t.newWorld}</option>
              {preview.saves.map((s) => (
                <option key={s.folder} value={s.folder}>
                  {s.folder}
                </option>
              ))}
            </select>
          ) : (
            <p className={styles.muted}>{preview.played ? t.friendsWorld : t.notPlayed}</p>
          )}
        </fieldset>

        <fieldset className={styles.group} disabled={working}>
          <legend className={styles.legend}>{t.memory}</legend>
          <select
            className={forms.select}
            aria-label={t.memory}
            value={memory}
            onChange={(event) => {
              setMemory(Number(event.target.value));
            }}
          >
            {MEMORY_GB.map((gb) => (
              <option key={gb} value={gb}>
                {t.memoryValue({ gb })}
              </option>
            ))}
          </select>
        </fieldset>

        <fieldset className={styles.group} disabled={working}>
          <legend className={styles.legend}>{t.access}</legend>
          {(['listed', 'everyone', 'offline'] as const).map((choice) => (
            <Choice
              key={choice}
              type="radio"
              name="serverPackAccess"
              value={choice}
              checked={access === choice}
              title={t[choice]}
              hint={
                choice === 'everyone'
                  ? t.everyoneHint
                  : choice === 'offline'
                    ? t.offlineHint
                    : preview.accounts.length === 0
                      ? t.noAccount
                      : t.listHint
              }
              onChange={() => {
                setAccess(choice);
              }}
            />
          ))}
          {access !== 'everyone' && people.length > 0 && (
            <div className={styles.players}>
              {people.map((person) => (
                <Choice
                  key={person.name}
                  type="checkbox"
                  title={<bdi>{person.name}</bdi>}
                  checked={listed.has(person.name)}
                  onChange={(event) => {
                    const on = event.target.checked;
                    setListed((now) => {
                      const next = new Set(now);
                      if (on) next.add(person.name);
                      else next.delete(person.name);
                      return next;
                    });
                  }}
                />
              ))}
            </div>
          )}
          {access !== 'everyone' && (
            <div className={styles.addPlayer}>
              <input
                className={forms.input}
                aria-label={t.addPlayerLabel}
                placeholder={t.addPlayerLabel}
                value={draft}
                maxLength={16}
                autoComplete="off"
                spellCheck={false}
                onChange={(event) => {
                  setDraft(event.target.value.trim());
                }}
                onKeyDown={(event) => {
                  if (event.key === 'Enter') {
                    event.preventDefault();
                    if (NICK.test(draft)) addPlayer();
                  }
                }}
              />
              <Button disabled={!NICK.test(draft)} onClick={addPlayer}>
                {t.addPlayer}
              </Button>
            </div>
          )}
        </fieldset>

        <div className={styles.group}>
          <EulaCheck checked={eula} onChange={setEula} />
          {!eula && <p className={styles.muted}>{t.eulaNote}</p>}
        </div>

        {working && (
          <div className={styles.group} role="status">
            <p className={styles.muted}>
              {stage?.stage === 'downloading'
                ? t.downloading({
                    done: formatBytes(stage.downloadedBytes),
                    total: formatBytes(stage.totalBytes),
                  })
                : stage?.stage === 'writing'
                  ? t.writing
                  : stage?.stage === 'checking'
                    ? t.checking
                    : t.preparing}
            </p>
            <ProgressBar
              label={t.preparing}
              value={stage?.stage === 'downloading' ? stage.downloadedBytes : null}
              max={stage?.stage === 'downloading' ? stage.totalBytes : undefined}
            />
          </div>
        )}
        {error !== null && <Notice tone="danger">{error}</Notice>}

        <p className={styles.muted}>{t.ownUse}</p>
        <div className={forms.actions}>
          {working ? (
            <Button
              onClick={() => {
                void ipc.serverPackCancel().catch(() => undefined);
              }}
            >
              {t.cancel}
            </Button>
          ) : (
            <>
              <Button
                variant="primary"
                onClick={() => {
                  run(removed, false, null);
                }}
              >
                {t.saveZip}
              </Button>
              <Button
                onClick={() => {
                  run(removed, true, null);
                }}
              >
                {t.saveFolder}
              </Button>
            </>
          )}
        </div>
      </div>
    </Dialog>
  );
}
