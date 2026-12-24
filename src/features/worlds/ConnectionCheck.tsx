import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { Button } from '../../components/Button';
import a11y from '../../components/a11y.module.css';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Icon } from '../../components/Icon';
import { Loading } from '../../components/Loading';
import { ProgressBar } from '../../components/ProgressBar';
import { Segmented } from '../../components/Segmented';
import { StateDot } from '../../components/StateDot';
import type { WorldsConnection, WorldsPlace } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { motionReduced } from '../../lib/theme';
import { isolate } from '../mods/helpers';
import {
  LOOK_EVERY_MS,
  aspectOf,
  connectionReport,
  fine,
  landBlocks,
  measuredText,
  nearestFirst,
  placeWords,
  pointOf,
  tripSeconds,
  viewOf,
  whyText,
  windowsFor,
  type Guest,
  type HostView,
  type Look,
  type Side,
  type View,
  type Window,
} from './connectionFacts';
import { EUROPE, WORLD } from './landDots';
import { cityOf, countryOf } from './relayPlaces';
import { onPhone } from '../instances/onPhone';
import styles from './ConnectionCheck.module.css';

const t = strings.worlds.check;

/** How long a number takes to count to its new value, and the map to zoom. */
const COUNT_MS = 700;
const ZOOM_MS = 650;

/** A number that counts to its new value instead of jumping; still when motion is off. */
function useCounted(target: number | null): number | null {
  const [shown, setShown] = useState<number | null>(null);
  const from = useRef(0);
  const still = motionReduced();
  useEffect(() => {
    if (target === null) return;
    if (still) {
      from.current = target;
      return;
    }
    const start = from.current;
    const began = performance.now();
    let frameId = 0;
    const step = (now: number) => {
      const p = Math.min(1, (now - began) / COUNT_MS);
      const value = Math.round(start + (target - start) * (1 - (1 - p) ** 3));
      from.current = value;
      setShown(value);
      if (p < 1) frameId = requestAnimationFrame(step);
    };
    frameId = requestAnimationFrame(step);
    return () => {
      cancelAnimationFrame(frameId);
    };
  }, [target, still]);
  return target === null ? null : still ? target : shown;
}

function Ms({ ms, about = false }: { ms: number | null; about?: boolean }) {
  const shown = useCounted(ms);
  if (shown === null) return null;
  return <span className={styles.ms}>{about ? t.about({ ms: shown }) : t.ms({ ms: shown })}</span>;
}

/** How long a packet takes to cross a leg on screen: quicker for a lower ping. */
const tripOf = (ms: number | null): CSSProperties =>
  ({ '--trip': `${String(tripSeconds(ms))}s` }) as CSSProperties;

function Packets() {
  return (
    <span className={styles.packets} aria-hidden="true">
      <i />
      <i />
      <i />
    </span>
  );
}

/** You, the relay when one is used, and the host, joined by legs with their pings. */
function Route({ guest, relay, host }: { guest: Guest; relay: Look | null; host: string }) {
  const total = fine(guest.ms);
  const path = guest.path;
  const toRelay = path === 'relay' ? fine(relay?.ms) : null;
  const rest = total !== null && toRelay !== null && total >= toRelay ? total - toRelay : null;
  const lost = guest.lostTenths !== null && guest.lostTenths > 0 ? guest.lostTenths / 10 : null;
  const viaRelay = path === 'relay';
  const phone = onPhone();
  // A phone has no room for words under the marks: they make one line below.
  const facts = [
    path === 'direct' && t.direct,
    viaRelay && total !== null && t.total({ ms: total }),
    lost !== null && t.lost({ percent: lost }),
  ].filter((fact) => typeof fact === 'string');
  const route = (
    <ol className={styles.route} data-path={path ?? 'searching'}>
      <li className={styles.node}>
        <span className={styles.nodeMark}>
          <Icon name="account" />
        </span>
        <span className={styles.nodeName}>{t.you}</span>
      </li>
      <li className={styles.leg} style={tripOf(viaRelay ? toRelay : total)}>
        <span className={styles.legLine}>{path !== null && <Packets />}</span>
        <span className={styles.legText}>
          {path === null ? (
            t.searching
          ) : path === 'direct' ? (
            <>
              {!phone && `${t.direct} · `}
              <Ms ms={total} />
            </>
          ) : (
            <Ms ms={toRelay} />
          )}
        </span>
      </li>
      <li
        className={[styles.node, styles.fold].join(' ')}
        aria-hidden={!viaRelay || undefined}
        data-folded={!viaRelay || undefined}
      >
        <span className={[styles.nodeMark, styles.nodeRelay].join(' ')}>
          <Icon name="server" />
        </span>
        <span className={styles.nodeName}>
          {relay?.place != null ? cityOf(relay.place) : t.relayNode}
        </span>
        <span className={styles.nodeHint}>{t.relayNode}</span>
      </li>
      <li
        className={[styles.leg, styles.fold].join(' ')}
        style={tripOf(rest)}
        aria-hidden={!viaRelay || undefined}
        data-folded={!viaRelay || undefined}
      >
        <span className={styles.legLine}>{viaRelay && <Packets />}</span>
        <span className={styles.legText}>{viaRelay && <Ms ms={rest} about />}</span>
      </li>
      <li className={styles.node}>
        <span className={styles.nodeMark}>
          <Icon name="house" />
        </span>
        <span className={styles.nodeName}>{t.host({ nick: isolate(host) })}</span>
        {!phone && total !== null && path !== null && (
          <span className={styles.nodeHint}>{t.total({ ms: total })}</span>
        )}
        {!phone && lost !== null && (
          <span className={styles.nodeHint}>{t.lost({ percent: lost })}</span>
        )}
      </li>
    </ol>
  );
  if (!phone) return route;
  return (
    <div className={styles.routeCard}>
      {route}
      {facts.length > 0 && <p className={styles.routeFacts}>{facts.join(' · ')}</p>}
    </div>
  );
}

/** The guests in the world this computer hosts, each with their path and ping. */
function Guests({ host }: { host: HostView }) {
  if (!host.open) return <p className={styles.lead}>{t.hostClosed}</p>;
  if (host.guests.length === 0) return <p className={styles.lead}>{t.hostEmpty}</p>;
  return (
    <section className={styles.side} aria-label={t.guests}>
      <p className={styles.lead}>{t.hostLead}</p>
      <h3 className={styles.sub}>{t.guests}</h3>
      <ul className={styles.guests}>
        {host.guests.map((guest) => {
          const ms = fine(guest.ms);
          return (
            <li key={guest.nick} className={styles.guest}>
              <bdi className={styles.guestNick}>{guest.nick}</bdi>
              <StateDot
                tone={guest.path === 'direct' ? 'success' : 'neutral'}
                label={
                  guest.path === null ? t.searchingGuest : strings.worlds.memberPath[guest.path]
                }
              />
              <span className={styles.guestMs}>{ms !== null && <Ms ms={ms} />}</span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

interface PinsProps {
  relays: readonly Look[];
  used: string | null;
  hot: string | null;
  measuring: boolean;
  onHot: (name: string | null) => void;
  onPick: (place: WorldsPlace) => void;
  stateOf: (relay: Look) => string;
}

/** The words of a pin, in pixels, as `placeWords` reckons them. */
const wordsSize = (city: string, full: boolean) =>
  full ? { w: (city.length + 7) * 7.5 + 18, h: 24 } : { w: 30, h: 16 };

/**
 * Land as blocks and our relays on it, the one in use marked; zooms into Europe and back.
 * Each pin says its ping; the one in use also its city, and so does a pin pointed at. On a
 * phone the map is taller, only pings are written and the scale switch sits under it.
 */
function RelayMap({
  view,
  onView,
  ...pins
}: PinsProps & { view: View; onView: (view: View) => void }) {
  const phone = onPhone();
  const windows = windowsFor(phone);
  const aspect = aspectOf(phone);
  const box = useRef<HTMLDivElement>(null);
  const land = useRef<SVGSVGElement>(null);
  const at = useRef<Window>(windows[view]);
  const [sides, setSides] = useState<Record<string, Side>>({});
  const placed = pins.relays.filter((r): r is Look & { place: WorldsPlace } => r.place !== null);

  useEffect(() => {
    const node = box.current;
    const svg = land.current;
    if (node === null || svg === null) return;
    const put = (w: Window) => {
      at.current = w;
      const h = w.w / aspect;
      svg.setAttribute('viewBox', `${String(w.x)} ${String(w.y)} ${String(w.w)} ${String(h)}`);
      node.style.setProperty('--x', String(w.x));
      node.style.setProperty('--y', String(w.y));
      node.style.setProperty('--w', String(w.w));
      node.style.setProperty('--h', String(h));
    };
    const to = windows[view];
    if (motionReduced()) {
      put(to);
      return;
    }
    const from = at.current;
    const began = performance.now();
    let frameId = 0;
    const step = (now: number) => {
      const p = Math.min(1, (now - began) / ZOOM_MS);
      const e = p < 0.5 ? 4 * p ** 3 : 1 - (-2 * p + 2) ** 3 / 2;
      put({
        x: from.x + (to.x - from.x) * e,
        y: from.y + (to.y - from.y) * e,
        w: from.w + (to.w - from.w) * e,
      });
      if (p < 1) frameId = requestAnimationFrame(step);
    };
    frameId = requestAnimationFrame(step);
    return () => {
      cancelAnimationFrame(frameId);
    };
  }, [view, windows, aspect]);

  // Words go where they cover nothing, worked out for the view zoomed to and the map's
  // size, again when either changes.
  const key = placed.map((r) => `${r.name}:${String(fine(r.ms))}`).join(',');
  useLayoutEffect(() => {
    const node = box.current;
    if (node === null) return;
    const place = () => {
      const width = node.clientWidth;
      const height = node.clientHeight;
      const w = windows[view];
      const order = [...placed].sort(
        (a, b) => Number(b.name === pins.used) - Number(a.name === pins.used),
      );
      setSides(
        placeWords(
          order.map((r) => {
            const p = pointOf(r.place);
            const full = !phone && r.name === pins.used;
            return {
              name: r.name,
              x: ((p.x - w.x) / w.w) * width,
              y: ((p.y - w.y) / (w.w / aspect)) * height,
              ...wordsSize(cityOf(r.place), full),
              gap: full ? 12 : 9,
              first: full ? ('above' as const) : undefined,
            };
          }),
          width,
          height,
          // The scale switch's corner: the right one, the left one right to left.
          phone
            ? []
            : [
                document.documentElement.dir === 'rtl'
                  ? { l: 0, t: 0, r: 200, b: 52 }
                  : { l: width - 200, t: 0, r: width, b: 52 },
              ],
        ),
      );
    };
    place();
    if (typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(place);
    watch.observe(node);
    return () => {
      watch.disconnect();
    };
    // `placed` is read through its key: a new array each render must not place again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view, key, pins.used, windows, aspect, phone]);

  const zoom = (
    <div className={phone ? styles.zoomBelow : styles.zoom}>
      <Segmented
        label={t.zoom}
        compact
        value={view}
        options={[
          { value: 'world', label: t.world },
          { value: 'europe', label: t.europe },
        ]}
        onChange={onView}
      />
    </div>
  );
  return (
    <figure className={styles.map} aria-label={t.map} data-view={view}>
      <div ref={box} className={styles.viewport} style={{ aspectRatio: `${String(aspect)} / 1` }}>
        <svg
          ref={land}
          viewBox={`${String(windows[view].x)} ${String(windows[view].y)} ${String(windows[view].w)} ${String(windows[view].w / aspect)}`}
          preserveAspectRatio="xMidYMid slice"
          className={styles.land}
          aria-hidden="true"
          focusable="false"
        >
          <path className={styles.landWorld} d={landBlocks(WORLD, 2)} />
          <path className={styles.landNear} d={landBlocks(EUROPE, 1)} />
        </svg>
        {placed.map((relay, index) => {
          const p = pointOf(relay.place);
          const inUse = relay.name === pins.used;
          const ms = fine(relay.ms);
          const hot = pins.hot === relay.name;
          // A city's words: the one in use on a computer, and any pin pointed at.
          const named = hot || (inUse && !phone);
          const classes = [
            styles.pin,
            styles[sides[relay.name] ?? 'right'],
            inUse ? styles.pinUsed : ms === null ? styles.pinSilent : styles.pinSpare,
            hot && styles.pinHot,
            pins.measuring && styles.pinMeasuring,
          ]
            .filter(Boolean)
            .join(' ');
          return (
            <button
              key={relay.name}
              type="button"
              className={classes}
              // The map is geography: it does not turn over right to left, its words do.
              style={{ '--px': p.x, '--py': p.y, '--i': index } as CSSProperties}
              aria-label={t.pin({
                city: cityOf(relay.place),
                country: countryOf(relay.place),
                ping: ms === null ? t.silent : t.ms({ ms }),
                state: pins.stateOf(relay),
              })}
              onMouseEnter={() => {
                pins.onHot(relay.name);
              }}
              onMouseLeave={() => {
                pins.onHot(null);
              }}
              onFocus={() => {
                pins.onHot(relay.name);
                // A pin out of sight takes the whole world back into view.
                if (view !== 'world' && viewOf(relay.place) !== view) onView('world');
              }}
              onBlur={() => {
                pins.onHot(null);
              }}
              onClick={() => {
                pins.onPick(relay.place);
              }}
            >
              {inUse && <span className={styles.ring} aria-hidden="true" />}
              <span className={styles.dot} aria-hidden="true" />
              {named ? (
                <span className={styles.label} aria-hidden="true" dir="auto">
                  <span>{cityOf(relay.place)}</span>
                  {ms !== null && <Ms ms={ms} />}
                </span>
              ) : (
                ms !== null && (
                  <span className={styles.ping} aria-hidden="true">
                    {ms}
                  </span>
                )
              )}
            </button>
          );
        })}
        {!phone && zoom}
      </div>
      {phone && zoom}
    </figure>
  );
}

/** Our relays, nearest first, with the ping from here as a bar; no addresses. */
function RelayList({ relays, used, hot, onHot, onPick, stateOf }: Omit<PinsProps, 'measuring'>) {
  const most = Math.max(1, ...relays.map((r) => fine(r.ms) ?? 0));
  return (
    <ul className={styles.relays}>
      {relays.map((relay) => {
        const inUse = relay.name === used;
        const ms = fine(relay.ms);
        return (
          <li
            key={relay.name}
            className={[
              styles.relay,
              inUse && styles.relayUsed,
              hot === relay.name && styles.relayHot,
            ]
              .filter(Boolean)
              .join(' ')}
          >
            <button
              type="button"
              className={styles.relayButton}
              onMouseEnter={() => {
                onHot(relay.name);
              }}
              onMouseLeave={() => {
                onHot(null);
              }}
              onFocus={() => {
                onHot(relay.name);
              }}
              onBlur={() => {
                onHot(null);
              }}
              onClick={() => {
                if (relay.place !== null) onPick(relay.place);
              }}
            >
              <span className={styles.relayName}>
                {relay.place === null ? (
                  t.relayNode
                ) : (
                  <>
                    <span dir="auto">{cityOf(relay.place)}</span>
                    {countryOf(relay.place) !== cityOf(relay.place) && (
                      <span className={styles.country}>{countryOf(relay.place)}</span>
                    )}
                  </>
                )}
              </span>
              <ProgressBar
                value={ms ?? 0}
                max={most}
                label={relay.place === null ? t.relayNode : cityOf(relay.place)}
                className={styles.bar}
              />
              <span className={styles.relayMs}>{ms === null ? '' : <Ms ms={ms} />}</span>
              <span className={styles.relayState} data-spare={(!inUse && ms !== null) || undefined}>
                <StateDot
                  tone={inUse ? 'success' : ms === null ? 'warning' : 'neutral'}
                  label={stateOf(relay)}
                />
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/**
 * "Connection check" (variant "Route"): the route to the host with its pings, our
 * relays on a map and in a list, nearest first, and why the game does not go direct.
 */
export function ConnectionCheck({
  room,
  host,
  hosting = null,
  onClose,
}: {
  room: string;
  /** The host's nick: the room's owner, whose computer keeps the world. */
  host: string;
  /** The owner's check: the world this computer hosts and its guests, in place of a route. */
  hosting?: HostView | null;
  onClose: () => void;
}) {
  const [seen, setSeen] = useState<WorldsConnection | null>(null);
  const [measuring, setMeasuring] = useState(false);
  const [copied, setCopied] = useState(false);
  const [hot, setHot] = useState<string | null>(null);
  const [view, setView] = useState<View>('world');

  useEffect(() => {
    let live = true;
    let timer = 0;
    const look = () => {
      ipc
        .worldsConnection(false)
        .then((connection) => {
          if (live) setSeen(connection);
        })
        .catch(() => undefined)
        .finally(() => {
          if (live) timer = window.setTimeout(look, LOOK_EVERY_MS);
        });
    };
    look();
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, []);

  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => {
      setCopied(false);
    }, 2500);
    return () => {
      window.clearTimeout(timer);
    };
  }, [copied]);

  const again = () => {
    if (measuring) return;
    setMeasuring(true);
    ipc
      .worldsConnection(true)
      .then(setSeen)
      .catch(() => undefined)
      .finally(() => {
        setMeasuring(false);
      });
  };

  const copy = () => {
    if (seen === null) return;
    void navigator.clipboard
      .writeText(connectionReport(seen, room, new Date(), hosting))
      .then(() => {
        setCopied(true);
      })
      .catch(() => undefined);
  };

  const relays = seen === null ? [] : nearestFirst(seen.relays);
  const guest = hosting === null && seen?.guest?.room === room ? seen.guest : null;
  // A guest on a relay: the owner's network may be why.
  const hostRelayed = hosting?.open === true && hosting.guests.some((g) => g.path === 'relay');
  const used = guest?.path === 'relay' ? guest.relay : null;
  const usedLook = relays.find((r) => r.name === used) ?? null;
  const stateOf = (relay: Look) =>
    relay.name === used ? t.used : fine(relay.ms) === null ? t.silent : t.spare;
  const pick = (place: WorldsPlace) => {
    setView((now) => (now === 'world' ? viewOf(place) : now));
  };
  const phone = onPhone();
  const pins = { relays, used, hot, onHot: setHot, onPick: pick, stateOf };

  return (
    <Dialog
      title={t.title}
      onClose={onClose}
      wide
      screen
      initialFocus={phone ? 'dialog' : undefined}
    >
      {seen === null ? (
        <Loading label={t.measuring} />
      ) : (
        <div className={styles.body}>
          {hosting !== null ? (
            <Guests host={hosting} />
          ) : guest === null ? (
            <p className={styles.lead}>{t.notPlaying}</p>
          ) : (
            <Route guest={guest} relay={usedLook} host={host} />
          )}
          <RelayMap {...pins} measuring={measuring} view={view} onView={setView} />
          <section className={styles.side} aria-label={t.relays}>
            <h3 className={styles.sub}>{t.relays}</h3>
            <RelayList {...pins} />
            <p className={styles.muted} role="status">
              {measuring ? t.measuring : measuredText(seen.measuredSecs)}
            </p>
          </section>
          {guest?.path === 'relay' && (
            <p className={styles.why}>
              <strong>{t.why}. </strong>
              {whyText(seen.network)}
            </p>
          )}
          {hostRelayed && (
            <p className={styles.why}>
              <strong>{t.hostWhy}. </strong>
              {whyText(seen.network, true)}
            </p>
          )}
          {guest?.path === 'direct' && <p className={styles.why}>{t.reserve}</p>}
        </div>
      )}
      <div className={[dialog.actions, styles.actions].join(' ')}>
        <Button onClick={again} disabled={seen === null} aria-busy={measuring || undefined}>
          <Icon name="refresh" className={measuring ? styles.spinning : undefined} />
          {t.again}
        </Button>
        <Button
          variant={phone ? 'secondary' : 'ghost'}
          title={t.copyHint}
          onClick={copy}
          disabled={seen === null}
        >
          <Icon name={copied ? 'check' : 'copy'} />
          <span role="status" className={phone ? a11y.visuallyHidden : undefined}>
            {copied ? t.copied : t.copy}
          </span>
        </Button>
      </div>
    </Dialog>
  );
}
