import { ErrorLine } from '../../../components/ErrorLine';
import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../../components/Button';
import { Confirm } from '../../../components/Confirm';
import { Fact, Facts } from '../../../components/Facts';
import { Icon } from '../../../components/Icon';
import { Loading } from '../../../components/Loading';
import { LoadFailed } from '../../../components/LoadFailed';
import { Notice } from '../../../components/Notice';
import { ProgressBar } from '../../../components/ProgressBar';
import { Screen } from '../../../components/Screen';
import { StateDot } from '../../../components/StateDot';
import { Switch } from '../../../components/Switch';
import { TabPanel, Tabs } from '../../../components/Tabs';
import { Tag, type TagTone } from '../../../components/Tag';
import forms from '../../../components/forms.module.css';
import type {
  AppSnapshot,
  JoinTag,
  JoinWord,
  LauncherNumbers,
  MonitorClaim,
  MonitorProblem,
  MonitorState,
  MyServer,
  MyServers as Mine,
} from '../../../lib/contracts';
import { ipc, monitorProblem, saidAs } from '../../../lib/ipc';
import { isolate, numberLocale, strings } from '../../../lib/strings';
import { LauncherSignIn } from '../../accounts/LauncherSignIn';
import { ServerIcon } from '../ServerIcon';
import { AddServer } from './AddServer';
import { BuildsTab } from './BuildsTab';
import { markSeen, unseenDecisions, type Decision } from './decisions';
import { changesOf, dateOf, fieldsProblem, type Fields } from './monitor';
import { Preview } from './Preview';
import { ServerFields } from './ServerFields';
import { Sparkline } from './Sparkline';
import { useReleases } from './useMonitor';
import styles from './Monitor.module.css';

const m = strings.monitor;
const y = strings.monitor.mine;

const count = (value: number) => new Intl.NumberFormat(numberLocale()).format(value);

const TONES: Record<MonitorState, TagTone> = {
  draft: 'outline',
  pending: 'warning',
  live: 'success',
  rejected: 'outline',
  hidden: 'neutral',
};

type Tab = 'about' | 'look' | 'stats' | 'builds' | 'people';

const fieldsOf = (server: MyServer): Fields => ({
  name: server.name,
  text: server.text,
  from: server.oldest,
  to: server.newest,
  langs: server.langs,
  tags: server.tags,
  modded: server.modded,
});

/** What was said already: the server, with a name or text waiting for a moderator. */
function saidOf(server: MyServer): Fields {
  const waiting = (field: 'name' | 'text') =>
    server.changes.find((change) => change.field === field)?.value ?? null;
  return {
    ...fieldsOf(server),
    name: waiting('name') ?? server.name,
    text: waiting('text') ?? server.text,
  };
}

/** Why a moderator turned the server down last, if they did. */
function lastReason(server: MyServer): string | null {
  const event = server.history.find((one) => one.event === 'rejected');
  return event?.reason == null ? null : y.reasons[event.reason];
}

/** The server's state; a live one shown only by its link says so. */
function StateTag({ server }: { server: MyServer }) {
  return server.state === 'live' && !server.listed ? (
    <Tag tone="neutral">{y.linkOnly}</Tag>
  ) : (
    <Tag tone={TONES[server.state]}>{y.states[server.state]}</Tag>
  );
}

/**
 * "Show in the server catalog": off, the server leaves the catalog's lists and
 * search, and opens only by its link or QR code. It changes at once.
 */
function ListedSwitch({ server, onSaved }: { server: MyServer; onSaved: () => void }) {
  // What the owner just chose, shown before the list comes back; null: the server's own.
  const [chosen, setChosen] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const listed = chosen ?? server.listed;
  const change = async (on: boolean) => {
    setChosen(on);
    setBusy(true);
    setFailed(false);
    try {
      await ipc.monitorEdit(server.id, { listed: on });
      onSaved();
    } catch (e) {
      saidAs(y.listedFailed, e);
      setChosen(null);
      setFailed(true);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div>
      <Switch
        label={y.listed}
        hint={y.listedHint}
        checked={listed}
        pending={busy}
        onChange={(on) => void change(on)}
      />
      {failed && <ErrorLine className={styles.error}>{y.listedFailed}</ErrorLine>}
    </div>
  );
}

/** "Description": what the server says about itself, saved as one edit from the bar. */
function AboutTab({
  server,
  fields,
  onFields,
  onSaved,
}: {
  server: MyServer;
  fields: Fields;
  onFields: (fields: Fields) => void;
  onSaved: () => void;
}) {
  const releases = useReleases();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<MonitorProblem | null>(null);
  const [saved, setSaved] = useState<'saved' | 'waiting' | 'sent' | null>(null);
  const name = server.changes.find((change) => change.field === 'name');
  const text = server.changes.find((change) => change.field === 'text');
  const rejected = server.state === 'rejected';
  // What is waiting for a moderator counts as said: it is not sent again.
  const was = saidOf(server);
  const form = changesOf(was, fields);
  const changed = Object.keys(form).length;
  // A new name or text of a server players see waits for a moderator.
  const reviewed =
    server.state !== 'pending' && !rejected && (form.name !== undefined || form.text !== undefined);

  const save = async () => {
    const wrong = fieldsProblem(fields, releases);
    if (wrong !== null) {
      setProblem(wrong);
      return;
    }
    setBusy(true);
    setProblem(null);
    setSaved(null);
    try {
      const { waiting } = await ipc.monitorEdit(server.id, form);
      setSaved(
        rejected
          ? 'sent'
          : waiting.includes('name') || waiting.includes('text')
            ? 'waiting'
            : 'saved',
      );
      onSaved();
    } catch (error) {
      setProblem(monitorProblem(error));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className={forms.form}>
      {rejected && (
        <Notice tone="warning" live={false}>
          {lastReason(server) === null
            ? y.rejectedFix
            : y.rejectedFixWhy({ reason: lastReason(server) ?? '' })}
        </Notice>
      )}
      {name?.value != null && (
        <Notice tone="info" live={false}>
          {y.waitingName({ name: name.value })}
        </Notice>
      )}
      {text !== undefined && (
        <Notice tone="info" live={false}>
          {y.waitingText}
        </Notice>
      )}
      {server.state === 'live' && <ListedSwitch server={server} onSaved={onSaved} />}
      <ServerFields
        fields={fields}
        releases={releases}
        disabled={busy}
        onChange={(change) => {
          onFields({ ...fields, ...change });
          setProblem(null);
          setSaved(null);
        }}
      />
      {problem !== null && <ErrorLine className={styles.error}>{m.problems[problem]}</ErrorLine>}
      <div className={styles.saveBar}>
        <p className={styles.saveText} role="status">
          {saved === 'sent' ? (
            y.savedSent
          ) : saved === 'waiting' ? (
            y.savedWaiting
          ) : saved === 'saved' ? (
            y.saved
          ) : changed === 0 ? (
            y.noChanges
          ) : (
            <>
              <strong>{y.changes({ count: changed })}</strong>
              {reviewed && <span className={styles.muted}> {y.changesReviewed}</span>}
            </>
          )}
        </p>
        <Button
          disabled={busy || changed === 0}
          onClick={() => {
            onFields(was);
            setProblem(null);
          }}
        >
          {y.undo}
        </Button>
        <Button variant="primary" disabled={busy || changed === 0} onClick={() => void save()}>
          {busy ? y.saving : rejected ? y.sendAgain : y.save}
        </Button>
      </div>
    </div>
  );
}

/** "Look": the banner, and the new one while a moderator looks at it. */
function LookTab({ server, onSaved }: { server: MyServer; onSaved: () => void }) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<MonitorProblem | null>(null);
  const waiting = server.changes.find((change) => change.field === 'banner');
  const act = async (work: () => Promise<unknown>) => {
    setBusy(true);
    setProblem(null);
    try {
      const done = await work();
      if (done !== null) onSaved();
    } catch (error) {
      setProblem(monitorProblem(error));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className={forms.form}>
      <div className={styles.bannerBox}>
        {server.banner !== null ? (
          <img className={styles.banner} src={server.banner} alt={y.banner} />
        ) : (
          <p className={styles.muted}>{y.noBanner}</p>
        )}
      </div>
      {waiting !== undefined && (
        <div className={styles.bannerBox}>
          <Notice tone="info" live={false}>
            {y.waitingBanner}
          </Notice>
          {waiting.value !== null && waiting.value.startsWith('data:image/') && (
            <img className={styles.banner} src={waiting.value} alt={y.banner} />
          )}
        </div>
      )}
      <p className={styles.hint}>{y.bannerHint}</p>
      {problem !== null && <ErrorLine className={styles.error}>{m.problems[problem]}</ErrorLine>}
      <div className={forms.actions}>
        <Button
          variant="primary"
          disabled={busy}
          onClick={() => void act(() => ipc.monitorBannerPick(server.id, y.bannerTitle))}
        >
          <Icon name="image" size={16} />
          {y.pickBanner}
        </Button>
        {server.banner !== null && (
          <Button
            variant="ghost"
            disabled={busy}
            onClick={() => void act(() => ipc.monitorBannerRemove(server.id))}
          >
            {y.removeBanner}
          </Button>
        )}
      </div>
    </div>
  );
}

/** "Statistics": the numbers of the catalog, the week and what happened. */
/** What launchers counted of the server: its row seen, opened, run, joined, stayed. */
function FromLauncher({ server }: { server: MyServer }) {
  const numbers = server.launcher;
  const labels = [
    y.launcherShown,
    y.launcherOpened,
    y.launcherPlayed,
    y.launcherJoined,
    y.launcherStayed,
  ];
  return (
    <div>
      <h4 className={styles.subTitle}>{y.fromLauncher}</h4>
      {numbers === null ? (
        <p className={styles.muted}>{y.launcherUnavailable}</p>
      ) : (
        <>
          <Facts>
            {labels.map((label, index) => (
              <Fact key={label} term={label}>
                {count(numbers.total[index] ?? 0)}
              </Fact>
            ))}
          </Facts>
          <p className={styles.launcherHint}>{y.fromLauncherHint}</p>
        </>
      )}
    </div>
  );
}

/** The join with the server's pack: its page on our site, then the launcher's
 * steps, what else players did, and where they came from. Shown once anything counted. */
function FromJoin({ funnel }: { funnel: LauncherNumbers['funnel'] }) {
  const n = (word: JoinWord) => funnel[word] ?? 0;
  if (Object.values(funnel).every((v) => !v)) return null;
  const site: [string, JoinWord][] = [
    [y.joinPage, 'page'],
    [y.joinPageLaunch, 'page_launch'],
    [y.joinPageDownload, 'page_download'],
  ];
  const steps: [string, JoinWord][] = [
    [y.joinAsked, 'pack_asked'],
    [y.joinInstalled, 'pack_installed'],
    [y.joinUpdated, 'pack_updated'],
    [y.joinPlay, 'pack_play'],
  ];
  const more: [string, number][] = (
    [
      [y.joinTrusted, n('pack_trusted')],
      [y.joinCancelled, n('pack_cancelled')],
      [y.joinShortcut, n('pack_shortcut')],
      [y.joinFirstStart, n('pack_first_start')],
      ...PACKS.map(([pack, word]): [string, number] => [y.joinPack({ pack }), n(word)]),
    ] as [string, number][]
  ).filter(([, v]) => v > 0);
  const from: [string, string][] = [];
  for (const tag of TAGS) {
    const page = n(`page_from_${tag}`);
    const launcher = n(`from_${tag}`);
    if (page > 0 || launcher > 0) {
      from.push([y.joinSources[tag], y.joinFromBoth({ page, launcher })]);
    }
  }
  for (const word of ['link', 'catalog', 'shortcut', 'friend'] as const) {
    if (n(`from_${word}`) > 0) from.push([y.joinSources[word], count(n(`from_${word}`))]);
  }
  if (n('page_from_none') > 0) from.push([y.joinSources.none, count(n('page_from_none'))]);
  return (
    <div>
      <h4 className={styles.subTitle}>{y.joinTitle}</h4>
      {(
        [
          [y.joinOnSite, site],
          [y.joinInLauncher, steps],
        ] as const
      ).map(([part, words]) => (
        <div key={part}>
          <h5 className={styles.joinPart}>{part}</h5>
          <Facts>
            {words.map(([label, word]) => (
              <Fact key={word} term={label}>
                {count(n(word))}
              </Fact>
            ))}
          </Facts>
        </div>
      ))}
      {more.length > 0 && (
        <>
          <h5 className={styles.joinPart}>{y.joinMore}</h5>
          <Facts>
            {more.map(([label, v]) => (
              <Fact key={label} term={label}>
                {count(v)}
              </Fact>
            ))}
          </Facts>
        </>
      )}
      {from.length > 0 && (
        <>
          <h5 className={styles.joinPart}>{y.joinFrom}</h5>
          <Facts>
            {from.map(([label, v]) => (
              <Fact key={label} term={label}>
                {v}
              </Fact>
            ))}
          </Facts>
        </>
      )}
      <p className={styles.launcherHint}>{y.joinHint}</p>
    </div>
  );
}

const PACKS: [number, JoinWord][] = [
  [1, 'pack_1'],
  [2, 'pack_2'],
  [3, 'pack_3'],
  [4, 'pack_4'],
];
const TAGS: JoinTag[] = ['site', 'discord', 'youtube', 'telegram', 'vk', 'qr'];

function StatsTab({ server }: { server: MyServer }) {
  const [range, setRange] = useState<'week' | 'month'>('week');
  const hasMonth = server.hours.length > 7 * 24;
  const shownHours = range === 'month' ? server.hours : server.hours.slice(-7 * 24);
  return (
    <div className={forms.form}>
      <Facts>
        <Fact term={y.online}>
          {server.up === false
            ? server.downSince !== null
              ? y.downSince({ since: dateOf(server.downSince, true) })
              : m.down
            : server.online === null
              ? '—'
              : count(server.online)}
        </Fact>
        <Fact term={y.votes}>{count(server.votes)}</Fact>
        <Fact term={y.uptime}>
          {server.uptime === null ? '—' : m.uptimeValue({ uptime: server.uptime })}
        </Fact>
        <Fact term={y.place}>
          {server.inCatalog && server.place > 0 && server.category !== null
            ? m.place({ place: server.place, category: m.category[server.category] })
            : server.inCatalog && !server.listed
              ? y.linkOnly
              : y.notInCatalog}
        </Fact>
      </Facts>
      <FromLauncher server={server} />
      {server.launcher !== null && <FromJoin funnel={server.launcher.funnel} />}
      {shownHours.length > 1 && (
        <div>
          <div className={forms.actions}>
            <h4 className={styles.subTitle}>{range === 'month' ? y.month : y.week}</h4>
            {hasMonth && (
              <>
                <Button
                  size="small"
                  variant={range === 'week' ? 'primary' : 'ghost'}
                  onClick={() => {
                    setRange('week');
                  }}
                >
                  {y.periodWeek}
                </Button>
                <Button
                  size="small"
                  variant={range === 'month' ? 'primary' : 'ghost'}
                  onClick={() => {
                    setRange('month');
                  }}
                >
                  {y.periodMonth}
                </Button>
              </>
            )}
          </div>
          <Sparkline hours={shownHours} period={range} />
        </div>
      )}
      {server.history.length > 0 && (
        <div>
          <h4 className={styles.subTitle}>{y.history}</h4>
          <ol className={styles.history}>
            {server.history.map((event, index) => (
              <li key={`${String(event.at)}:${String(index)}`}>
                <span className={styles.muted}>{dateOf(event.at, true)}</span>
                <span>
                  {y.events[event.event]}
                  {event.reason !== null && <> · {y.reason({ reason: y.reasons[event.reason] })}</>}
                </span>
                {event.note !== null && (
                  <span className={styles.note}>{y.note({ note: isolate(event.note) })}</span>
                )}
              </li>
            ))}
          </ol>
        </div>
      )}
    </div>
  );
}

/** "Owners": who runs the server; the owner can configure Discord alerts or take it off the catalog. */
function PeopleTab({
  server,
  onChanged,
  onRemoved,
}: {
  server: MyServer;
  onChanged: () => void;
  onRemoved: () => void;
}) {
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<MonitorProblem | null>(null);
  const [webhook, setWebhook] = useState('');
  const [alertBusy, setAlertBusy] = useState(false);
  const [alertNotice, setAlertNotice] = useState<string | null>(null);
  const [alertProblem, setAlertProblem] = useState<MonitorProblem | null>(null);
  const webhookId = useId();
  const remove = async () => {
    setBusy(true);
    setProblem(null);
    try {
      await ipc.monitorRemove(server.id);
      setAsking(false);
      onRemoved();
    } catch (error) {
      setProblem(monitorProblem(error));
    } finally {
      setBusy(false);
    }
  };
  const saveWebhook = async () => {
    setAlertBusy(true);
    setAlertProblem(null);
    setAlertNotice(null);
    try {
      await ipc.monitorSetAlerts(server.id, webhook.trim());
      setWebhook('');
      setAlertNotice(y.alertsSaved);
      onChanged();
    } catch (error) {
      setAlertProblem(monitorProblem(error));
    } finally {
      setAlertBusy(false);
    }
  };
  const testWebhook = async () => {
    setAlertBusy(true);
    setAlertProblem(null);
    setAlertNotice(null);
    try {
      await ipc.monitorTestAlerts(server.id);
      setAlertNotice(y.alertsTested);
    } catch (error) {
      setAlertProblem(monitorProblem(error));
    } finally {
      setAlertBusy(false);
    }
  };
  const removeWebhook = async () => {
    setAlertBusy(true);
    setAlertProblem(null);
    setAlertNotice(null);
    try {
      await ipc.monitorDeleteAlerts(server.id);
      setAlertNotice(y.alertsRemoved);
      onChanged();
    } catch (error) {
      setAlertProblem(monitorProblem(error));
    } finally {
      setAlertBusy(false);
    }
  };
  return (
    <div className={forms.form}>
      <ul className={styles.people}>
        {server.people.map((person) => (
          <li key={person.account}>
            <Icon name="account" size={16} />
            <span>{person.me ? y.you : y.account({ id: person.account.slice(0, 8) })}</span>
            <Tag tone="neutral">{y.roles[person.role]}</Tag>
            <span className={styles.muted}>{dateOf(person.since)}</span>
          </li>
        ))}
      </ul>
      {server.role === 'owner' && (
        <div className={forms.form}>
          <label htmlFor={webhookId} className={styles.subTitle}>
            {y.alertsTitle}
          </label>
          <p className={styles.muted}>{y.alertsHint}</p>
          {server.alerts.enabled && server.alerts.masked !== null && (
            <p className={styles.muted}>
              {y.alertsActive({ masked: isolate(server.alerts.masked) })}
            </p>
          )}
          <input
            id={webhookId}
            type="url"
            dir="ltr"
            className={forms.input}
            value={webhook}
            placeholder={y.alertsPlaceholder}
            disabled={alertBusy}
            onChange={(event) => {
              setWebhook(event.target.value);
              setAlertProblem(null);
              setAlertNotice(null);
            }}
          />
          <div className={forms.actions}>
            <Button
              size="small"
              disabled={alertBusy || webhook.trim() === ''}
              onClick={() => void saveWebhook()}
            >
              {y.alertsSave}
            </Button>
            {server.alerts.enabled && (
              <>
                <Button
                  size="small"
                  variant="ghost"
                  disabled={alertBusy}
                  onClick={() => void testWebhook()}
                >
                  {y.alertsTest}
                </Button>
                <Button
                  size="small"
                  variant="ghost"
                  disabled={alertBusy}
                  onClick={() => void removeWebhook()}
                >
                  {y.alertsRemove}
                </Button>
              </>
            )}
          </div>
          {alertNotice !== null && (
            <p className={styles.saveText} role="status">
              {alertNotice}
            </p>
          )}
          {alertProblem !== null && (
            <ErrorLine className={styles.error}>{m.problems[alertProblem]}</ErrorLine>
          )}
        </div>
      )}
      {server.role === 'owner' &&
        (asking ? (
          <Confirm
            label={y.removeTitle}
            action={y.removeConfirm}
            cancel={y.cancel}
            pending={busy}
            onYes={() => void remove()}
            onNo={() => {
              setAsking(false);
            }}
          >
            <p>
              <strong>{y.removeTitle}</strong>
            </p>
            <p>{y.removeText}</p>
          </Confirm>
        ) : (
          <div className={forms.actions}>
            <Button
              variant="ghost"
              onClick={() => {
                setAsking(true);
              }}
            >
              {y.remove}
            </Button>
          </div>
        ))}
      {problem !== null && <ErrorLine className={styles.error}>{m.problems[problem]}</ErrorLine>}
    </div>
  );
}

/** One server of the player's, in full, with its tabs, and on the side the card as
 * players will see it once the edit is saved. */
function Details({
  server,
  initialTab,
  onChanged,
  onRemoved,
}: {
  server: MyServer;
  initialTab: Tab;
  onChanged: () => void;
  onRemoved: () => void;
}) {
  const id = useId();
  const [tab, setTab] = useState<Tab>(initialTab);
  const [fields, setFields] = useState<Fields>(() => saidOf(server));
  const tabs: { value: Tab; label: string }[] = [
    { value: 'about', label: y.about },
    { value: 'look', label: y.look },
    { value: 'stats', label: y.stats },
    // Builds are given only by a server proved the owners'.
    ...(server.verified ? [{ value: 'builds' as const, label: y.builds.tab }] : []),
    { value: 'people', label: y.people },
  ];
  const banner = server.changes.find((change) => change.field === 'banner');
  const shownBanner =
    banner?.value != null && banner.value.startsWith('data:image/') ? banner.value : server.banner;
  return (
    <div className={styles.stack}>
      <div className={styles.vitrina}>
        <section className={styles.mineDetails} aria-label={server.name}>
          <header className={styles.mineHead}>
            <ServerIcon name={server.name} icon={server.icon} size="small" />
            <div className={styles.mineName}>
              <bdi className={styles.name}>{server.name}</bdi>
              <span className={styles.address} dir="ltr">
                {server.address}
              </span>
            </div>
            <StateTag server={server} />
          </header>
          <Tabs label={y.tabs} id={id} items={tabs} value={tab} onChange={setTab} />
          {tabs.map((item) => (
            <TabPanel
              key={item.value}
              id={id}
              value={item.value}
              shown={item.value === tab}
              className={styles.tabPanel}
            >
              {item.value === tab &&
                (tab === 'about' ? (
                  <AboutTab
                    server={server}
                    fields={fields}
                    onFields={setFields}
                    onSaved={onChanged}
                  />
                ) : tab === 'look' ? (
                  <LookTab server={server} onSaved={onChanged} />
                ) : tab === 'stats' ? (
                  <StatsTab server={server} />
                ) : tab === 'builds' ? (
                  <BuildsTab server={server} onSaved={onChanged} />
                ) : (
                  <PeopleTab server={server} onChanged={onChanged} onRemoved={onRemoved} />
                ))}
            </TabPanel>
          ))}
        </section>
        <Preview
          label={y.afterSave}
          server={{
            address: server.address,
            icon: server.icon,
            banner: shownBanner,
            up: server.up,
            online: server.online,
            max: server.max,
            licensed: server.licensed,
          }}
          fields={fields}
          named
          note={y.afterSaveNote}
        />
      </div>
    </div>
  );
}

/** A server of the player's as a card: its banner and state, its numbers, what waits. */
function MineCard({ server, onOpen }: { server: MyServer; onOpen: (tab: Tab) => void }) {
  const reason = lastReason(server);
  return (
    <li className={styles.mineCard}>
      <div className={styles.mineTop}>
        {server.banner !== null ? (
          <img className={styles.mineBanner} src={server.banner} alt="" />
        ) : (
          <div className={styles.mineBannerEmpty}>
            <ServerIcon name={server.name} icon={server.icon} size="large" />
          </div>
        )}
        <span className={styles.mineState}>
          <StateTag server={server} />
        </span>
      </div>
      <div className={styles.mineCardBody}>
        <div className={styles.mineCardHead}>
          <ServerIcon name={server.name} icon={server.icon} size="small" />
          <div className={styles.previewTitle}>
            <button
              type="button"
              className={styles.cardOpen}
              onClick={() => {
                onOpen('about');
              }}
            >
              <bdi>{server.name}</bdi>
            </button>
            <span className={styles.address} dir="ltr">
              {server.address}
            </span>
          </div>
        </div>
        {server.state === 'live' && (
          <>
            <div className={styles.mineNumbers}>
              {server.up === false ? (
                <StateDot tone="neutral" label={m.down} />
              ) : (
                <StateDot
                  tone="success"
                  label={y.onlineNow({ count: count(server.online ?? 0) })}
                />
              )}
              <span>
                <Icon name="heart" size={14} />
                {m.votesCount({ count: server.votes })}
              </span>
            </div>
            {server.inCatalog && server.place > 0 && server.category !== null && (
              <p className={styles.muted}>
                {m.place({ place: server.place, category: m.category[server.category] })}
              </p>
            )}
            {server.hours.length > 1 && <Sparkline hours={server.hours.slice(-7 * 24)} week />}
          </>
        )}
        {server.state === 'pending' && (
          <>
            <ProgressBar value={null} label={y.pendingBar} />
            <p className={styles.muted}>{y.pendingNote}</p>
          </>
        )}
        {server.state === 'rejected' && (
          <>
            <p className={styles.reason}>
              {reason === null ? y.rejectedShort : y.reason({ reason })}
            </p>
            <Button
              size="small"
              className={styles.overCard}
              onClick={() => {
                onOpen('about');
              }}
            >
              {y.fixAndSend}
            </Button>
          </>
        )}
        {server.state === 'hidden' && <p className={styles.muted}>{y.hiddenNote}</p>}
        {server.changes.length > 0 && server.state !== 'pending' && (
          <p className={styles.waitNote}>{y.waitingShort}</p>
        )}
      </div>
    </li>
  );
}

/** What a moderator decided, in one line. */
function decisionText({ server, event }: Decision): string {
  const name = isolate(server.name);
  switch (event.event) {
    case 'published':
      return y.news.published({ name });
    case 'rejected':
      return event.reason === null
        ? y.news.rejected({ name })
        : y.news.rejectedWhy({ name, reason: y.reasons[event.reason] });
    case 'changed':
      return y.news.changed({ name });
    case 'change_rejected':
      return event.reason === null
        ? y.news.changeRejected({ name })
        : y.news.changeRejectedWhy({ name, reason: y.reasons[event.reason] });
    case 'hidden':
      return y.news.hidden({ name });
    default:
      return y.news.shown({ name });
  }
}

/**
 * "My servers": the player's servers as cards, with their state, numbers and
 * what waits for a moderator, and what a moderator decided since the last look; an
 * unfinished code says where to go on. A card opens the server with its description,
 * banner, numbers and people, beside the card players will see.
 */
export function MyServers({
  snapshot,
  onBack,
  onAdd,
}: {
  snapshot: AppSnapshot;
  onBack: () => void;
  /** Adding a server; with an address, going on with its open code. */
  onAdd: (address?: string) => void;
}) {
  const [mine, setMine] = useState<Mine | null>(null);
  const [problem, setProblem] = useState<MonitorProblem | null>(null);
  const [loads, setLoads] = useState(0);
  const [chosen, setChosen] = useState<{ id: string; tab: Tab } | null>(null);
  const [news, setNews] = useState<Decision[]>([]);
  const heading = useRef<HTMLHeadingElement>(null);
  const accountId = snapshot.account.launcherAccount.id;
  const signedIn = accountId !== null;

  useEffect(() => {
    heading.current?.focus();
  }, []);

  // Another account sees none of the last one's servers, numbers or notes.
  const [shownFor, setShownFor] = useState(accountId);
  if (shownFor !== accountId) {
    setShownFor(accountId);
    setMine(null);
    setNews([]);
    setChosen(null);
    setProblem(null);
  }

  useEffect(() => {
    if (accountId === null) return;
    let live = true;
    ipc
      .monitorMine()
      .then((found) => {
        if (!live) return;
        setMine(found);
        setProblem(null);
        // What a moderator decided shows once, then counts as seen.
        const fresh = unseenDecisions(found);
        if (fresh.length > 0) setNews(fresh);
        markSeen(found);
      })
      .catch((error: unknown) => {
        if (live) setProblem(monitorProblem(error));
      });
    return () => {
      live = false;
    };
  }, [accountId, loads]);

  const reload = () => {
    setLoads((n) => n + 1);
  };
  const servers = mine?.servers ?? [];
  const open = chosen === null ? undefined : servers.find((server) => server.id === chosen.id);
  // Codes not proved yet: the adding was left before its last step.
  const unfinished: MonitorClaim[] = (mine?.claims ?? []).filter(
    (claim) => !servers.some((server) => server.address === claim.address),
  );

  // None yet: the screen is the adding itself, under its own name.
  if (signedIn && mine !== null && servers.length === 0 && unfinished.length === 0) {
    return (
      <AddServer
        snapshot={snapshot}
        title={y.title}
        intro={y.emptyIntro}
        after={y.emptyAfter}
        backLabel={y.back}
        onBack={onBack}
        onMine={reload}
      />
    );
  }

  return (
    <Screen
      title={open === undefined ? y.title : open.name}
      headingRef={heading}
      onBack={
        open === undefined
          ? onBack
          : () => {
              setChosen(null);
              return false;
            }
      }
      back={
        // An opened server goes back to the list; the list, to the catalog.
        <button
          type="button"
          className={styles.back}
          onClick={
            open === undefined
              ? onBack
              : () => {
                  setChosen(null);
                }
          }
        >
          <Icon name="back" size={18} mirror />
          {open === undefined ? y.back : y.toList}
        </button>
      }
      actions={
        // An empty list has its own button, and so does the grid.
        signedIn && mine !== null && open === undefined && servers.length > 0 ? (
          <Button
            variant="primary"
            size="small"
            onClick={() => {
              onAdd();
            }}
          >
            <Icon name="plus" size={16} />
            {y.add}
          </Button>
        ) : undefined
      }
    >
      <div className={styles.page} data-wide={mine !== null && servers.length > 0 ? '' : undefined}>
        {!signedIn ? (
          <>
            <Notice tone="info">{m.add.signIn}</Notice>
            <LauncherSignIn account={snapshot.account.launcherAccount} />
          </>
        ) : problem !== null && mine === null ? (
          <LoadFailed
            network={snapshot.network}
            text={m.problems[problem]}
            report={
              problem === 'signed_out' ? null : { category: 'feed', subcategory: 'servers_catalog' }
            }
            onRetry={reload}
          />
        ) : mine === null ? (
          <Loading label={y.loading} />
        ) : open !== undefined && chosen !== null ? (
          <Details
            key={open.id}
            server={open}
            initialTab={chosen.tab}
            onChanged={reload}
            onRemoved={() => {
              setChosen(null);
              reload();
            }}
          />
        ) : (
          <>
            {news.map((decision) => (
              <Notice
                key={`${decision.server.id}:${String(decision.event.at)}`}
                tone={
                  decision.event.event === 'published' ||
                  decision.event.event === 'changed' ||
                  decision.event.event === 'shown'
                    ? 'info'
                    : 'warning'
                }
              >
                {decisionText(decision)}
              </Notice>
            ))}
            {unfinished.map((claim) => (
              <Notice key={claim.id} tone="info" live={false}>
                <span className={styles.noticeRow}>
                  {y.unfinished({
                    address: isolate(claim.address),
                    date: dateOf(claim.expires, true),
                  })}
                  <Button
                    size="small"
                    onClick={() => {
                      onAdd(claim.address);
                    }}
                  >
                    {y.goOn}
                  </Button>
                </span>
              </Notice>
            ))}
            <ul className={styles.mineGrid} aria-label={y.list}>
              {servers.map((server) => (
                <MineCard
                  key={server.id}
                  server={server}
                  onOpen={(tab) => {
                    setChosen({ id: server.id, tab });
                  }}
                />
              ))}
              <li>
                <button
                  type="button"
                  className={styles.addTile}
                  onClick={() => {
                    onAdd();
                  }}
                >
                  <Icon name="plus" size={24} />
                  {y.add}
                  <span className={styles.muted}>{y.addNote}</span>
                </button>
              </li>
            </ul>
          </>
        )}
      </div>
    </Screen>
  );
}
