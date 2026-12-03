import { useCallback, useEffect, useState, type ReactNode } from 'react';
import type { MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { RefreshButton } from '../../components/RefreshButton';
import type { AppSnapshot, Outage, OutageService } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { Cell } from './Card';
import { hide, isHidden } from './hiddenOutages';
import { PersonalFrame } from './PersonalFrame';
import styles from './Personal.module.css';
import { clockTime } from './when';

const SERVICES: readonly OutageService[] = [
  'microsoft',
  'sessions',
  'files',
  'oauth',
  'updates',
  'friends',
  'worlds',
  'mods',
  'skins',
];

/** What the outage cards can open. */
export interface OutageActions {
  /** Accounts, to sign in again. */
  onOpenAccounts: () => void;
}

/**
 * Services seen down in this run, so the feed shown again after one came back says
 * so once ("until the next look at the feed").
 */
const seenDown = new Set<OutageService>();

/** For tests: nothing seen down. */
export function forgetSeenDown() {
  seenDown.clear();
}

/** Only outages of services the launcher knows, each once. */
function known(list: unknown): Outage[] {
  if (!Array.isArray(list)) return [];
  const out: Outage[] = [];
  for (const item of list as Partial<Outage>[]) {
    const service = SERVICES.find((s) => s === item.service);
    if (
      service !== undefined &&
      typeof item.since === 'string' &&
      !Number.isNaN(Date.parse(item.since)) &&
      !out.some((o) => o.service === service)
    ) {
      out.push({ service, since: item.since });
    }
  }
  return out;
}

/**
 * The card standing first in the feed while Microsoft's sign-in, Mojang's servers or
 * our own services are down, and the green one once they work again. Asked
 * for with the feed, on Refresh and every few minutes while the feed shows; nothing
 * when the setting is off.
 */
export function useOutageCells(
  snapshot: AppSnapshot,
  refreshes: number,
  ticks: number,
  { onOpenAccounts }: OutageActions,
): ReactNode[] {
  const on = snapshot.settings.feed.alerts;
  const [outages, setOutages] = useState<Outage[]>([]);
  const [back, setBack] = useState<OutageService[]>([]);
  // Hiding draws the cards again.
  const [, setChanged] = useState(0);

  const take = useCallback((list: unknown) => {
    const now = known(list);
    const down = new Set(now.map((o) => o.service));
    const recovered = [...seenDown].filter((service) => !down.has(service));
    for (const service of recovered) seenDown.delete(service);
    for (const service of down) seenDown.add(service);
    setOutages(now);
    setBack((shown) => [
      ...shown.filter((service) => !down.has(service)),
      ...recovered.filter((service) => !shown.includes(service)),
    ]);
  }, []);

  useEffect(() => {
    if (!on) return;
    let live = true;
    ipc
      .feedOutages(refreshes > 0)
      .then((list) => {
        if (live) take(list);
      })
      .catch(() => {
        // The feed's own problem shows; no card says anything about it.
        if (live) setOutages([]);
      });
    return () => {
      live = false;
    };
  }, [on, refreshes, ticks, take]);

  if (!on) return [];
  const t = strings.feed.outages;
  const cells: ReactNode[] = [];
  const shown = outages.filter((o) => !isHidden(o));
  if (shown.length > 0) {
    const first = shown.reduce((a, b) => (Date.parse(b.since) < Date.parse(a.since) ? b : a));
    const single = shown.length === 1 ? shown[0] : undefined;
    const title = single !== undefined ? t.down[single.service] : t.severalTitle;
    const menu: MenuItem[] = [
      {
        kind: 'item',
        key: 'hide',
        label: t.hide,
        onSelect: () => {
          hide(shown);
          setChanged((n) => n + 1);
        },
      },
      { kind: 'separator', key: 's' },
      {
        kind: 'item',
        key: 'off',
        label: t.turnOff,
        onSelect: () => {
          void ipc.setAppSettings({ feed: { alerts: false } }).catch(() => undefined);
        },
      },
    ];
    cells.push(
      <Cell key={`outages:${shown.map((o) => o.service).join(',')}`}>
        <PersonalFrame
          when={t.since({ time: clockTime(first.since) })}
          menu={menu}
          picture={
            <span className={styles.statusIcon} aria-hidden="true">
              <Icon name="warn" size={22} />
            </span>
          }
          title={title}
          line={single !== undefined ? t.meaning[single.service] : t.severalLine}
        >
          {single === undefined && (
            <ul className={styles.outageList}>
              {shown.map((o) => (
                <li key={o.service}>
                  {t.row({
                    name: t.name[o.service],
                    since: t.since({ time: clockTime(o.since) }),
                  })}
                </li>
              ))}
            </ul>
          )}
          <div className={styles.actions}>
            <RefreshButton
              kind="check"
              label={t.checkAgain}
              onRefresh={() => ipc.feedOutages(true).then(take)}
            />
          </div>
        </PersonalFrame>
      </Cell>,
    );
  }
  if (back.length > 0) {
    const signIn = back.includes('microsoft') && snapshot.account.loginError !== null;
    cells.push(
      <Cell key={`outages:back:${back.join(',')}`}>
        <PersonalFrame
          when=""
          menu={[
            {
              kind: 'item',
              key: 'hide',
              label: t.hide,
              onSelect: () => {
                setBack([]);
              },
            },
          ]}
          picture={
            <span className={styles.statusIcon} data-tone="success" aria-hidden="true">
              <Icon name="check" size={22} />
            </span>
          }
          title={t.backTitle({ names: back.map((service) => t.name[service]).join(', ') })}
          line={t.backLine}
        >
          {signIn && (
            <div className={styles.actions}>
              <Button variant="primary" onClick={onOpenAccounts}>
                {t.signIn}
              </Button>
            </div>
          )}
        </PersonalFrame>
      </Cell>,
    );
  }
  return cells;
}
