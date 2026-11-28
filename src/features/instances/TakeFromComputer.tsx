import { Fragment, useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, TakeEvent, TakeOffer } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc, onTransferTake } from '../../lib/ipc';
import { isolate, listOf, strings } from '../../lib/strings';
import { gameLabel } from './loaderLabel';
import styles from './ToPhone.module.css';

const t = strings.takeFromComputer;

/** Room the phone keeps free beyond what it takes. */
const SPACE_MARGIN = 64 * 1024 * 1024;

/** "Wi-Fi" never breaks at its hyphen. */
const wifi = (text: string): string => text.replaceAll('Wi-Fi', 'Wi\u2011Fi');

/**
 * The chosen worlds that wait for the home network on the relay (stage 7), as the core
 * counts them: in the list's order, a world comes now while it and the ones before fit
 * in the relay's share.
 */
function waitingWorlds(offer: TakeOffer, worlds: readonly string[]): string[] {
  if (!offer.relay) return [];
  let now = 0;
  const waiting: string[] = [];
  for (const world of offer.worlds.filter((w) => worlds.includes(w.folder))) {
    if (now + world.bytes > offer.relayLimit) waiting.push(world.folder);
    else now += world.bytes;
  }
  return waiting;
}

/** What the chosen worlds take with everything else, less what came before. */
function takeBytes(offer: TakeOffer, worlds: readonly string[]): number {
  const later = waitingWorlds(offer, worlds);
  const chosen = offer.worlds
    .filter((w) => worlds.includes(w.folder) && !later.includes(w.folder))
    .reduce((sum, w) => sum + w.bytes, 0);
  return Math.max(0, offer.bytes + chosen - offer.heldBytes);
}

/**
 * "Take from the computer" on the phone, opened by the camera's link: it
 * connects and waits for "Give" on the computer, then shows the installation, its
 * worlds to tick, mods not checked on phones and the space; "Take" brings it with a
 * bar, and "Play" plays it.
 */
export function TakeFromComputer({
  link,
  onPlay,
  onClose,
}: {
  link: string;
  onPlay: (instance: InstanceSummary) => void;
  onClose: () => void;
}) {
  const leadId = useId();
  const [offer, setOffer] = useState<TakeOffer | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [worlds, setWorlds] = useState<string[]>([]);
  const [taking, setTaking] = useState(false);
  const [bar, setBar] = useState<TakeEvent | null>(null);
  const [made, setMade] = useState<InstanceSummary | null>(null);
  const stopped = useRef(false);

  useEffect(() => onTransferTake(setBar), []);

  useEffect(() => {
    let live = true;
    ipc
      .transferTakeOpen(link)
      .then((found) => {
        if (!live) return;
        setOffer(found);
        setWorlds(found.lastWorld === null ? [] : [found.lastWorld]);
      })
      .catch((e: unknown) => {
        if (live) setError(describeIpcError(e));
      });
    return () => {
      live = false;
    };
  }, [link]);

  const close = () => {
    if (made === null) void ipc.transferTakeStop().catch(() => undefined);
    onClose();
  };

  const take = () => {
    stopped.current = false;
    setTaking(true);
    setError(null);
    ipc
      .transferTake(worlds)
      .then(setMade)
      .catch((e: unknown) => {
        setError(stopped.current ? t.stopped : describeIpcError(e));
      })
      .finally(() => {
        setTaking(false);
      });
  };

  const stop = () => {
    stopped.current = true;
    void ipc.transferTakeStop().catch(() => undefined);
  };

  const size = offer === null ? 0 : takeBytes(offer, worlds);
  const later = offer === null ? [] : waitingWorlds(offer, worlds);
  const relayLine = offer?.relay === true && (
    <p className={styles.line}>
      <Icon name="cloud" size={16} />
      {t.relay}
    </p>
  );
  const short = offer !== null && offer.freeBytes !== null && offer.freeBytes < size + SPACE_MARGIN;

  let body;
  if (made !== null) {
    body = (
      <Notice tone="info">
        <p id={leadId}>{t.done({ name: isolate(made.displayName) })}</p>
        {later.length > 0 && (
          <p>
            {wifi(
              later.length === 1
                ? t.donePending({ world: isolate(later[0] ?? '') })
                : t.donePendingMany({ count: later.length }),
            )}
          </p>
        )}
      </Notice>
    );
  } else if (taking) {
    body = (
      <div role="status" className={styles.body} id={leadId}>
        <p>
          {t.taking({
            done: formatBytes(bar?.bytes ?? 0),
            total: formatBytes(bar?.totalBytes ?? size),
          })}
        </p>
        <ProgressBar
          value={bar === null || bar.totalBytes === 0 ? null : bar.bytes}
          max={bar?.totalBytes ?? 0}
          label={t.title}
        />
        {relayLine}
        <p className={styles.hint}>{t.resume}</p>
      </div>
    );
  } else if (offer === null) {
    body =
      error === null ? (
        <div className={styles.body} id={leadId}>
          <Loading label={t.connecting} />
          <p className={styles.hint}>{t.confirm}</p>
        </div>
      ) : null;
  } else {
    const facts = [
      gameLabel({ versionId: offer.game, loader: offer.loader }),
      ...(offer.mods > 0 ? [t.mods({ count: offer.mods })] : []),
      formatBytes(offer.bytes + offer.worlds.reduce((sum, w) => sum + w.bytes, 0)),
    ];
    body = (
      <div className={styles.body} id={leadId}>
        <div className={styles.head}>
          <p className={styles.name}>
            <bdi>{offer.name}</bdi>
          </p>
          <p className={styles.hint}>
            {facts.map((fact, i) => (
              <Fragment key={fact}>
                {i > 0 && ' · '}
                <bdi>{fact}</bdi>
              </Fragment>
            ))}
          </p>
        </div>
        {offer.computer !== null && (
          <p className={styles.line}>
            <Icon name="import" size={16} />
            {t.from({ computer: isolate(offer.computer) })}
          </p>
        )}
        {relayLine}
        {offer.worlds.length > 0 && (
          <fieldset className={styles.worlds}>
            <legend>{t.worlds}</legend>
            {offer.worlds.map((world) => (
              <Choice
                key={world.folder}
                type="checkbox"
                title={world.folder}
                hint={
                  later.includes(world.folder)
                    ? wifi(
                        t.bigWorld({
                          size: formatBytes(world.bytes),
                          limit: formatBytes(offer.relayLimit),
                        }),
                      )
                    : formatBytes(world.bytes)
                }
                checked={worlds.includes(world.folder)}
                onChange={(event) => {
                  const on = event.target.checked;
                  setWorlds((now) =>
                    on ? [...now, world.folder] : now.filter((w) => w !== world.folder),
                  );
                }}
              />
            ))}
          </fieldset>
        )}
        {offer.unchecked !== null && offer.mods > 0 && (
          <p className={styles.line}>
            <Icon name="phone" size={16} />
            {offer.unchecked === 0 ? t.allChecked : t.unchecked({ count: offer.unchecked })}
          </p>
        )}
        {offer.pcOnly.length > 0 && (
          <p className={styles.line}>
            <Icon name="warn" size={16} />
            {t.pcOnly({
              count: offer.pcOnly.length,
              list: listOf(offer.pcOnly.map((name) => isolate(name))),
            })}
          </p>
        )}
        {offer.heldBytes > 0 && (
          <p className={styles.hint}>{t.held({ size: formatBytes(offer.heldBytes) })}</p>
        )}
        {short && offer.freeBytes !== null ? (
          <Notice tone="danger">
            {t.noSpace({ size: formatBytes(size), free: formatBytes(offer.freeBytes) })}
          </Notice>
        ) : (
          offer.freeBytes !== null && (
            <p className={styles.hint}>{t.free({ free: formatBytes(offer.freeBytes) })}</p>
          )
        )}
      </div>
    );
  }

  return (
    <Dialog title={t.title} describedBy={leadId} closable={!taking} onClose={close}>
      {body}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={forms.actions}>
        {made !== null ? (
          <>
            <Button
              variant="primary"
              onClick={() => {
                onPlay(made);
              }}
            >
              {t.play}
            </Button>
            <Button onClick={onClose}>{t.close}</Button>
          </>
        ) : taking ? (
          <Button onClick={stop}>{t.stop}</Button>
        ) : (
          <>
            {offer !== null && error === null && (
              <Button variant="primary" disabled={short} onClick={take}>
                {t.take}
              </Button>
            )}
            <Button onClick={close}>{error === null ? t.cancel : t.close}</Button>
          </>
        )}
      </div>
    </Dialog>
  );
}
