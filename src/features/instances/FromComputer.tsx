import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import forms from '../../components/forms.module.css';
import type {
  BackAsk,
  BackWorld,
  HomeState,
  InstanceSummary,
  RememberedPhone,
  TakeEvent,
  UpdateOffer,
} from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import {
  describeIpcError,
  ipc,
  isLauncherError,
  onTransferBackAsk,
  onTransferTake,
} from '../../lib/ipc';
import { isolate, listOf, strings } from '../../lib/strings';
import { daysAgo } from '../../lib/time';
import styles from './ToPhone.module.css';

const t = strings.fromComputer;

/** "Wi-Fi" never breaks at its hyphen. */
const wifi = (text: string): string => text.replaceAll('Wi-Fi', 'Wi‑Fi');

function problem(error: unknown, computer: string): { text: string; notFound: boolean } {
  // The computer is not at home: the window says it with its name.
  if (isLauncherError(error) && error.safeDetails?.transferProblem === 'not_found') {
    return { text: wifi(t.notFound({ computer: isolate(computer) })), notFound: true };
  }
  return { text: describeIpcError(error), notFound: false };
}

/** The line under the installation's head: a world that waits, or what moves now. */
export function HomeLine({
  instanceId,
  home,
  onChanged,
}: {
  instanceId: string;
  home: HomeState;
  onChanged: () => void;
}) {
  const now = home.now;
  if (now !== null && now.phase === 'running') {
    const sizes = { done: formatBytes(now.bytes), total: formatBytes(now.totalBytes) };
    const text =
      now.role === 'taking'
        ? t.homeTaking({
            world: isolate(now.world ?? ''),
            computer: isolate(now.device),
            ...sizes,
          })
        : now.role === 'back'
          ? strings.toPhone.phoneBack({
              world: isolate(now.world ?? ''),
              phone: isolate(now.device),
              ...sizes,
            })
          : strings.toPhone.phoneGiving({ phone: isolate(now.device), ...sizes });
    return (
      <div role="status" className={styles.homeBar}>
        <p className={styles.line}>
          <Icon name={now.role === 'taking' ? 'house' : 'phone'} size={16} />
          {text}
        </p>
        <ProgressBar
          value={now.totalBytes === 0 ? null : now.bytes}
          max={now.totalBytes}
          label={text}
        />
      </div>
    );
  }
  if (home.waiting.length === 0) return null;
  const bytes = home.waiting.reduce((sum, w) => sum + w.bytes, 0);
  const first = home.waiting[0];
  return (
    <div className={styles.home}>
      <p className={styles.line}>
        <Icon name="house" size={16} />
        {wifi(
          home.waiting.length === 1 && first !== undefined
            ? t.waitLine({ world: isolate(first.folder), size: formatBytes(bytes) })
            : t.waitLineMany({ count: home.waiting.length, size: formatBytes(bytes) }),
        )}
      </p>
      <Button
        variant="ghost"
        className={styles.homeAction}
        onClick={() => {
          void ipc
            .transferStopWaiting(instanceId)
            .catch(() => undefined)
            .finally(onChanged);
        }}
      >
        {t.dontWait}
      </Button>
    </div>
  );
}

/** The bar of `transfer://take` while a dialog takes or gives. */
function useTakeBar(): [TakeEvent | null, (bar: TakeEvent | null) => void] {
  const [bar, setBar] = useState<TakeEvent | null>(null);
  useEffect(() => onTransferTake(setBar), []);
  return [bar, setBar];
}

/** "4 mods, 12 configs" in the interface language. */
function parts(offer: UpdateOffer): string {
  const list = [
    ...(offer.mods > 0 ? [t.changeMods({ count: offer.mods })] : []),
    ...(offer.configs > 0 ? [t.changeConfigs({ count: offer.configs })] : []),
    ...(offer.others > 0 ? [t.changeOthers({ count: offer.others })] : []),
  ];
  return listOf(list);
}

/**
 * "Update from the computer" on the phone (stage 7): finds the computer at home,
 * says what changed there, and takes only that; the phone's worlds stay as they are.
 */
export function UpdateFromComputer({
  instance,
  computer,
  onClose,
}: {
  instance: InstanceSummary;
  computer: string;
  onClose: () => void;
}) {
  const leadId = useId();
  const [offer, setOffer] = useState<UpdateOffer | null>(null);
  const [error, setError] = useState<{ text: string; notFound: boolean } | null>(null);
  const [updating, setUpdating] = useState(false);
  const [done, setDone] = useState<InstanceSummary | null>(null);
  const [bar, setBar] = useTakeBar();
  const stopped = useRef(false);

  useEffect(() => {
    let live = true;
    ipc
      .transferUpdateOpen(instance.id)
      .then((found) => {
        if (live) setOffer(found);
      })
      .catch((e: unknown) => {
        if (live) setError(problem(e, computer));
      });
    return () => {
      live = false;
    };
  }, [instance.id, computer]);

  const close = () => {
    if (done === null) void ipc.transferTakeStop().catch(() => undefined);
    onClose();
  };

  const update = () => {
    stopped.current = false;
    setBar(null);
    setUpdating(true);
    setError(null);
    ipc
      .transferUpdate()
      .then(setDone)
      .catch((e: unknown) => {
        setError(
          stopped.current
            ? { text: strings.takeFromComputer.stopped, notFound: false }
            : problem(e, computer),
        );
      })
      .finally(() => {
        setUpdating(false);
      });
  };

  let body;
  if (done !== null) {
    body = (
      <Notice tone="info">
        <p id={leadId}>{t.updated({ name: isolate(done.displayName) })}</p>
      </Notice>
    );
  } else if (updating) {
    const text = t.updating({
      done: formatBytes(bar?.bytes ?? 0),
      total: formatBytes(bar?.totalBytes ?? offer?.bytes ?? 0),
    });
    body = (
      <div role="status" className={styles.body} id={leadId}>
        <p>{text}</p>
        <ProgressBar
          value={bar === null || bar.totalBytes === 0 ? null : bar.bytes}
          max={bar?.totalBytes ?? 0}
          label={t.update}
        />
      </div>
    );
  } else if (error !== null) {
    body = (
      <Notice
        tone={error.notFound ? 'warning' : 'danger'}
        error={error.notFound ? null : error.text}
      >
        <p id={leadId}>{error.text}</p>
      </Notice>
    );
  } else if (offer === null) {
    body = (
      <div className={styles.body} id={leadId}>
        <Loading label={t.looking({ computer: isolate(computer) })} />
      </div>
    );
  } else if (offer.nothing) {
    body = (
      <div className={styles.body} id={leadId}>
        <p className={styles.line}>
          <Icon name="check" size={16} />
          {t.nothing({ computer: isolate(offer.computer) })}
        </p>
      </div>
    );
  } else {
    body = (
      <div className={styles.body} id={leadId}>
        <p className={styles.line}>
          <Icon name="import" size={16} />
          {t.changes({
            computer: isolate(offer.computer),
            parts: parts(offer),
            size: formatBytes(offer.bytes),
          })}
        </p>
        <p className={styles.hint}>{t.worldsKept}</p>
      </div>
    );
  }

  const canUpdate = offer !== null && !offer.nothing && error === null && done === null;
  return (
    <Dialog title={t.update} describedBy={leadId} closable={!updating} onClose={close}>
      {body}
      <div className={forms.actions}>
        {updating ? (
          <Button
            onClick={() => {
              stopped.current = true;
              void ipc.transferTakeStop().catch(() => undefined);
            }}
          >
            {strings.takeFromComputer.stop}
          </Button>
        ) : (
          <>
            {canUpdate && (
              <Button variant="primary" onClick={update}>
                {t.doUpdate}
              </Button>
            )}
            {(canUpdate || (offer === null && error === null)) && (
              <Button onClick={close}>{strings.takeFromComputer.cancel}</Button>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}

/**
 * "Give a world to the computer" on the phone (stage 7): one world; the computer
 * asks its player, backs its own world up, and takes only the changed parts.
 */
export function WorldToComputer({
  instance,
  computer,
  onClose,
}: {
  instance: InstanceSummary;
  computer: string;
  onClose: () => void;
}) {
  const leadId = useId();
  const [worlds, setWorlds] = useState<BackWorld[] | null>(null);
  const [world, setWorld] = useState<string | null>(null);
  const [error, setError] = useState<{ text: string; notFound: boolean } | null>(null);
  const [giving, setGiving] = useState(false);
  const [given, setGiven] = useState<string | null>(null);
  const [bar, setBar] = useTakeBar();
  const stopped = useRef(false);

  useEffect(() => {
    let live = true;
    ipc
      .transferBackWorlds(instance.id)
      .then((found) => {
        if (!live) return;
        const newest = [...(Array.isArray(found) ? found : [])].sort(
          (a, b) => (b.changed ?? 0) - (a.changed ?? 0),
        );
        setWorlds(newest);
        setWorld(newest[0]?.folder ?? null);
      })
      .catch((e: unknown) => {
        if (live) setError(problem(e, computer));
      });
    return () => {
      live = false;
    };
  }, [instance.id, computer]);

  const close = () => {
    if (giving) void ipc.transferTakeStop().catch(() => undefined);
    onClose();
  };

  const give = () => {
    if (world === null) return;
    stopped.current = false;
    setBar(null);
    setGiving(true);
    setError(null);
    ipc
      .transferGiveBack(instance.id, world)
      .then(() => {
        setGiven(world);
      })
      .catch((e: unknown) => {
        setError(
          stopped.current
            ? { text: strings.takeFromComputer.stopped, notFound: false }
            : problem(e, computer),
        );
      })
      .finally(() => {
        setGiving(false);
      });
  };

  let body;
  if (given !== null) {
    body = (
      <Notice tone="info">
        <p id={leadId}>{t.given({ world: isolate(given), computer: isolate(computer) })}</p>
      </Notice>
    );
  } else if (giving) {
    body =
      bar === null || bar.totalBytes === 0 ? (
        <div className={styles.body} id={leadId}>
          <Loading label={strings.takeFromComputer.confirm} />
        </div>
      ) : (
        <div role="status" className={styles.body} id={leadId}>
          <p>{t.giving({ done: formatBytes(bar.bytes), total: formatBytes(bar.totalBytes) })}</p>
          <ProgressBar value={bar.bytes} max={bar.totalBytes} label={t.back} />
        </div>
      );
  } else if (worlds === null) {
    body =
      error === null ? (
        <div className={styles.body} id={leadId}>
          <Loading label={strings.takeFromComputer.connecting} />
        </div>
      ) : null;
  } else if (worlds.length === 0) {
    body = (
      <p className={styles.hint} id={leadId}>
        {t.noWorlds}
      </p>
    );
  } else {
    body = (
      <div className={styles.body} id={leadId}>
        <fieldset className={styles.worlds}>
          <legend>{t.world}</legend>
          {worlds.map((w) => (
            <Choice
              key={w.folder}
              type="radio"
              name={`${leadId}-world`}
              title={w.folder}
              hint={
                w.changed === null
                  ? formatBytes(w.bytes)
                  : t.changed({ when: daysAgo(w.changed), size: formatBytes(w.bytes) })
              }
              checked={world === w.folder}
              onChange={() => {
                setWorld(w.folder);
              }}
            />
          ))}
        </fieldset>
        <p className={styles.line}>
          <Icon name="copies" size={16} />
          {t.backAsk({ computer: isolate(computer) })}
        </p>
        <p className={styles.hint}>{t.backParts}</p>
      </div>
    );
  }

  const canGive = given === null && !giving && worlds !== null && world !== null;
  return (
    <Dialog title={t.back} describedBy={leadId} onClose={close}>
      {body}
      {error !== null && (
        <Notice
          tone={error.notFound ? 'warning' : 'danger'}
          error={error.notFound ? null : error.text}
        >
          <p>{error.text}</p>
        </Notice>
      )}
      <div className={forms.actions}>
        {canGive && (
          <Button variant="primary" onClick={give}>
            {t.give}
          </Button>
        )}
        {given === null && (error === null || worlds !== null) && (
          <Button
            onClick={() => {
              if (giving) stopped.current = true;
              close();
            }}
          >
            {strings.takeFromComputer.cancel}
          </Button>
        )}
      </div>
    </Dialog>
  );
}

/**
 * "Take the world from the phone?" on the computer (stage 7), whatever page is
 * open: the phone waits for the answer, and "Take the world" backs this computer's own
 * world up first.
 */
export function WorldFromPhone() {
  const leadId = useId();
  const [ask, setAsk] = useState<BackAsk | null>(null);
  useEffect(() => onTransferBackAsk(setAsk), []);
  if (ask === null) return null;
  const answer = (take: boolean) => {
    setAsk(null);
    void ipc.transferBackAnswer(take).catch(() => undefined);
  };
  return (
    <Dialog
      title={strings.toPhone.backTitle}
      describedBy={leadId}
      onClose={() => {
        answer(false);
      }}
    >
      <p id={leadId}>
        {strings.toPhone.backAsk({
          phone: isolate(ask.phone),
          world: isolate(ask.world),
          size: formatBytes(ask.bytes),
          name: isolate(ask.name),
        })}
      </p>
      <div className={forms.actions}>
        <Button
          variant="primary"
          onClick={() => {
            answer(true);
          }}
        >
          {strings.toPhone.takeWorld}
        </Button>
        <Button
          onClick={() => {
            answer(false);
          }}
        >
          {strings.toPhone.no}
        </Button>
      </div>
    </Dialog>
  );
}

/** The phones this computer remembers for an installation, each with "Forget". */
export function RememberedPhones({ instanceId, round }: { instanceId: string; round: number }) {
  const [phones, setPhones] = useState<RememberedPhone[]>([]);
  const load = useCallback(() => {
    ipc
      .transferPhones(instanceId)
      .then((list) => {
        setPhones(Array.isArray(list) ? list : []);
      })
      .catch(() => {
        setPhones([]);
      });
  }, [instanceId]);
  useEffect(() => {
    load();
  }, [load, round]);
  return phones.map((phone) => (
    <div key={phone.id} className={styles.remembered}>
      <p className={styles.note}>
        <Icon name="phone" size={16} />
        {strings.toPhone.remembered({ phone: isolate(phone.phone) })}
      </p>
      <Button
        variant="ghost"
        className={styles.homeAction}
        onClick={() => {
          void ipc
            .transferForget(phone.id)
            .catch(() => undefined)
            .finally(load);
        }}
      >
        {strings.toPhone.forget}
      </Button>
    </div>
  ));
}
