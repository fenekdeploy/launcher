import { useState } from 'react';
import { Button } from '../../components/Button';
import { Fact, Facts } from '../../components/Facts';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Switch } from '../../components/Switch';
import type { SettingsPatch, SettingsView, StatsSent } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { LogShareHistory } from '../logShare/LogShareHistory';
import own from './PrivacySettings.module.css';
import styles from './SettingsView.module.css';

const t = strings.privacy;

const COUNTED = ['versions', 'runs', 'installs', 'sections', 'ads', 'creator', 'phone'] as const;
const NEVER = ['nick', 'ip', 'files', 'chat', 'order'] as const;

/** One column: its title, then short lines, each after its mark. */
function Column({
  title,
  lines,
  icon,
  tone,
}: {
  title: string;
  lines: readonly string[];
  icon: 'check' | 'x';
  tone: string | undefined;
}) {
  return (
    <div className={own.column}>
      <h3 className={own.columnTitle}>{title}</h3>
      <ul className={own.lines}>
        {lines.map((line) => (
          <li key={line} className={own.line}>
            <span className={[own.mark, tone].filter(Boolean).join(' ')} aria-hidden="true">
              <Icon name={icon} size={16} />
            </span>
            {line}
          </li>
        ))}
      </ul>
    </div>
  );
}

/** One request as it goes, word for word. */
function Packet({ title, value }: { title: string; value: unknown }) {
  return (
    <div className={styles.block}>
      <span className={styles.label}>{title}</span>
      <pre className={styles.packet} dir="ltr">
        {JSON.stringify(value, null, 2)}
      </pre>
    </div>
  );
}

/** Settings → Privacy → What is sent: the last ping and counts as
 * they went, and today's ping and counts before they go. */
function WhatIsSent({ sent, on }: { sent: StatsSent; on: boolean }) {
  const nothing =
    sent.next === null &&
    sent.ping === null &&
    sent.counts === null &&
    sent.usage === null &&
    sent.newcomer === null &&
    sent.today === null;
  return (
    <>
      <p className={styles.hint}>{t.sentIntro}</p>
      {sent.next !== null && <Packet title={t.sentNext} value={sent.next} />}
      {sent.today !== null && <Packet title={t.sentToday} value={sent.today} />}
      {sent.ping !== null && <Packet title={t.sentPing} value={sent.ping} />}
      {sent.usage !== null && <Packet title={t.sentUsage} value={sent.usage} />}
      {sent.newcomer !== null && <Packet title={t.sentNewcomer} value={sent.newcomer} />}
      {sent.counts !== null && <Packet title={t.sentCounts} value={sent.counts} />}
      {nothing && <p>{on ? t.sentNothing : t.sentOff}</p>}
      {sent.waiting > 0 && <p className={styles.hint}>{t.sentWaiting({ count: sent.waiting })}</p>}
    </>
  );
}

/** The running game in the player's Discord status: on, and the
 * installation's name and the server only when chosen. */
function DiscordStatus({ settings }: { settings: SettingsView }) {
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const off = !settings.writable || !settings.discordPresence;
  return (
    <Panel title={t.discordTitle} level={3}>
      <Switch
        label={t.discord}
        hint={t.discordHint}
        checked={settings.discordPresence}
        disabled={!settings.writable}
        pending={update.pending}
        onChange={(on) => void update.run({ discordPresence: on })}
      />
      <div className={own.more}>
        <Switch
          label={t.discordBuildName}
          checked={settings.discordBuildName}
          disabled={off}
          pending={update.pending}
          onChange={(on) => void update.run({ discordBuildName: on })}
        />
        <Switch
          label={t.discordServer}
          hint={t.discordServerHint}
          checked={settings.discordServer}
          disabled={off}
          pending={update.pending}
          onChange={(on) => void update.run({ discordServer: on })}
        />
        <Switch
          label={t.discordAdvancement}
          hint={t.discordAdvancementHint}
          checked={settings.discordAdvancement}
          disabled={off}
          pending={update.pending}
          onChange={(on) => void update.run({ discordAdvancement: on })}
        />
      </div>
      {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
    </Panel>
  );
}

/** Worlds with friends through the relay only (W10): other players never learn this
 * computer's address. Off by default; it moved here from Worlds. */
function WorldsRelayOnly({ settings }: { settings: SettingsView }) {
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  return (
    <Panel title={t.worldsTitle} level={3}>
      <Switch
        label={t.worldsRelayOnly}
        hint={t.worldsRelayOnlyHint}
        checked={settings.worldsRelayOnly}
        disabled={!settings.writable}
        pending={update.pending}
        onChange={(on) => void update.run({ worldsRelayOnly: on })}
      />
      {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
    </Panel>
  );
}

/** What goes to the developers and with which consent. */
export function PrivacySettings({ settings }: { settings: SettingsView }) {
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const renew = useCommand((requestId: string) =>
    ipc.setAppSettings({ newInstallId: true }, requestId),
  );
  const [open, setOpen] = useState(false);
  // A phone folds the two long lists under a button, so "What is sent" stays near the switch.
  const [listsOpen, setListsOpen] = useState(() => !onPhone());
  const [sent, setSent] = useState<StatsSent | null>(null);
  const [sentError, setSentError] = useState<string | null>(null);

  const load = () => {
    setSentError(null);
    void ipc
      .statsSent()
      .then(setSent)
      .catch((failure: unknown) => {
        setSentError(describeIpcError(failure));
      });
  };

  return (
    <>
      <Panel>
        <Switch
          label={t.stats}
          hint={t.statsHint}
          checked={settings.stats}
          disabled={!settings.writable}
          pending={update.pending}
          onChange={(on) => {
            void update.run({ stats: on, statsNoticeSeen: true }).then(() => {
              if (open) load();
            });
          }}
        />
        {listsOpen && (
          <div className={own.columns}>
            <Column
              title={t.counted}
              lines={COUNTED.map((key) => t.countedItems[key])}
              icon="check"
              tone={own.yes}
            />
            <Column
              title={t.never}
              lines={NEVER.map((key) => t.neverItems[key])}
              icon="x"
              tone={own.no}
            />
          </div>
        )}
        <div className={own.foot}>
          <p className={styles.hint}>{t.totals}</p>
          <div className={own.footButtons}>
            {onPhone() && (
              <Button
                size="small"
                variant="ghost"
                aria-expanded={listsOpen}
                onClick={() => {
                  setListsOpen(!listsOpen);
                }}
              >
                {t.whatIsCounted}
              </Button>
            )}
            <Button
              size="small"
              variant="ghost"
              aria-expanded={open}
              onClick={() => {
                if (!open) load();
                setOpen(!open);
              }}
            >
              {t.whatIsSent}
            </Button>
          </div>
        </div>
        {open && sentError !== null && <Notice tone="danger">{sentError}</Notice>}
        {open && sentError === null && sent === null && (
          <p className={styles.hint} role="status">
            {t.sentLoading}
          </p>
        )}
        {open && sent !== null && <WhatIsSent sent={sent} on={settings.stats} />}
        {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
      </Panel>
      {settings.discordAvailable && <DiscordStatus settings={settings} />}
      <WorldsRelayOnly settings={settings} />
      <Panel title={t.reportsTitle} level={3}>
        <p>{t.reports}</p>
        <Facts>
          <Fact
            term={
              <span className={styles.withTip}>
                {t.installId}
                <HelpTip label={t.installId}>{t.newInstallIdHint}</HelpTip>
              </span>
            }
          >
            {settings.installId === null ? (
              <span className={styles.hint}>{t.installIdNone}</span>
            ) : (
              <span className={own.idRow}>
                <code className={styles.path} dir="ltr">
                  {settings.installId}
                </code>
                <Button
                  size="small"
                  variant="ghost"
                  disabled={!settings.writable}
                  aria-disabled={renew.pending || undefined}
                  onClick={() => {
                    if (!renew.pending) void renew.run();
                  }}
                >
                  {t.newInstallId}
                </Button>
              </span>
            )}
          </Fact>
        </Facts>
        {renew.error !== null && <Notice tone="danger">{renew.error}</Notice>}
      </Panel>
      <LogShareHistory />
    </>
  );
}
