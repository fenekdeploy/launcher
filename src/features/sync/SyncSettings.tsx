import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Switch } from '../../components/Switch';
import type { LauncherAccountView, SyncParts, SyncProblem, SyncView } from '../../lib/contracts';
import { ipc, onSyncState } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { agoText } from '../../lib/time';
import own from '../parental/Parental.module.css';
import styles from './SyncSettings.module.css';
import { WorldsCloud } from './WorldsCloud';

const t = strings.sync;

/** What the player picks to go between devices; play time always goes. */
function partsList(): readonly { key: keyof SyncParts; label: string; hint: string }[] {
  return [
    { key: 'settings', label: t.partSettings, hint: t.partSettingsHint },
    { key: 'installs', label: t.partInstalls, hint: t.partInstallsHint },
    { key: 'worlds', label: t.partWorlds, hint: t.partWorldsHint },
  ];
}

const PROBLEMS: readonly SyncProblem[] = ['signed_out', 'forgotten', 'full', 'later', 'refused'];

/** A refusal as the screen says it; anything unknown is "try later". */
function problemOf(error: unknown): SyncProblem {
  return PROBLEMS.find((p) => p === error) ?? 'later';
}

/** Settings → Sync: one switch for this device and the account's devices. */
export function SyncSettings({ account }: { account: LauncherAccountView }) {
  const [view, setView] = useState<SyncView | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<SyncProblem | null>(null);
  const [forgetting, setForgetting] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    void ipc
      .syncState()
      .then((v) => {
        if (live) setView(v);
      })
      .catch(() => undefined);
    const stop = onSyncState((v) => {
      setView(v);
    });
    return () => {
      live = false;
      stop();
    };
  }, []);

  const run = (call: () => Promise<SyncView>) => {
    setBusy(true);
    setProblem(null);
    call()
      .then(setView)
      .catch((error: unknown) => {
        setProblem(problemOf(error));
      })
      .finally(() => {
        setBusy(false);
      });
  };

  if (account.id === null) {
    return (
      <Panel>
        <div className={own.intro}>
          <span className={own.badge} aria-hidden="true">
            <Icon name="cloud" size={20} />
          </span>
          <span className={own.introText}>
            <strong>{t.title}</strong>
            <span className={own.muted}>{t.outText}</span>
          </span>
          <Button
            variant="primary"
            size="small"
            onClick={() => {
              void ipc
                .launcherAccountOpen('login', strings.windowTitles.accountLogin)
                .catch(() => undefined);
            }}
          >
            <Icon name="account" size={16} />
            {t.signIn}
          </Button>
        </div>
      </Panel>
    );
  }

  const on = view?.on ?? false;
  const nick = account.nick ?? '';
  const hint = !on
    ? t.offHint
    : view?.last != null
      ? t.updated({ nick, when: agoText(view.last) })
      : t.waiting({ nick });
  const shown = problem ?? view?.problem ?? null;
  const parts: SyncParts = view?.parts ?? { settings: true, installs: true, worlds: false };
  const others = (view?.devices ?? []).filter((d) => d.id !== view?.device);
  const here = (view?.devices ?? []).find((d) => d.id === view?.device);

  return (
    <>
      <Panel>
        <Switch
          label={t.switch}
          hint={hint}
          checked={on}
          pending={busy || view === null}
          onChange={(next) => {
            run(next ? ipc.syncTurnOn : ipc.syncTurnOff);
          }}
        />
        {on && (
          <div className={styles.parts}>
            {partsList().map((part) => (
              <div key={part.key} className={styles.partRow}>
                <label className={styles.part}>
                  <input
                    type="checkbox"
                    checked={parts[part.key]}
                    disabled={busy || view === null || (part.key === 'worlds' && !parts.installs)}
                    aria-labelledby={`sync-part-${part.key}-name`}
                    aria-describedby={`sync-part-${part.key}`}
                    onChange={(event) => {
                      const next = { ...parts, [part.key]: event.target.checked };
                      // Worlds go with their installations only.
                      if (!next.installs) next.worlds = false;
                      run(() => ipc.syncSetParts(next));
                    }}
                  />
                  <span className={styles.partText}>
                    <span id={`sync-part-${part.key}-name`}>{part.label}</span>
                    <span id={`sync-part-${part.key}`} className={own.muted}>
                      {part.hint}
                    </span>
                  </span>
                </label>
                {part.key === 'worlds' && <HelpTip label={part.label}>{t.worldsTip}</HelpTip>}
              </div>
            ))}
          </div>
        )}
        <p className={own.muted}>{on ? `${t.stays} ${t.playtime}` : t.stays}</p>
        {shown !== null && (
          <Notice tone={shown === 'later' ? 'info' : 'warning'}>{t.problem[shown]}</Notice>
        )}
      </Panel>
      {on && view !== null && parts.worlds && parts.installs && (
        <WorldsCloud view={view} onView={setView} />
      )}
      {on && (here !== undefined || others.length > 0) && (
        <Panel
          title={t.devices}
          level={3}
          count={(here ? 1 : 0) + others.length}
          help={t.devicesTip}
        >
          <ul className={styles.devices}>
            {here && (
              <li className={styles.item}>
                <span className={styles.device}>
                  <span className={styles.deviceText}>
                    <strong>
                      <bdi>{here.name}</bdi>
                    </strong>
                    <span className={own.muted}>{t.thisOne}</span>
                  </span>
                </span>
              </li>
            )}
            {others.map((d) => (
              <li key={d.id} className={styles.item}>
                <span className={styles.device}>
                  <span className={styles.deviceText}>
                    <strong>
                      <bdi>{d.name}</bdi>
                    </strong>
                    <span className={own.muted}>{t.seen({ when: agoText(d.seen) })}</span>
                  </span>
                  <Button
                    size="small"
                    disabled={busy}
                    onClick={() => {
                      setForgetting(d.id);
                    }}
                  >
                    {t.forget}
                  </Button>
                </span>
                {forgetting === d.id && (
                  <Confirm
                    label={d.name}
                    text={`${t.forgetTitle({ name: d.name })} ${t.forgetText}`}
                    action={t.forget}
                    cancel={t.cancel}
                    pending={busy}
                    onYes={() => {
                      setForgetting(null);
                      run(() => ipc.syncForgetDevice(d.id));
                    }}
                    onNo={() => {
                      setForgetting(null);
                    }}
                  />
                )}
              </li>
            ))}
          </ul>
        </Panel>
      )}
    </>
  );
}
