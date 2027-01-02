import { useEffect, useRef, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import dialog from '../../../components/Dialog.module.css';
import forms from '../../../components/forms.module.css';
import { Icon } from '../../../components/Icon';
import { StateDot } from '../../../components/StateDot';
import { Tag } from '../../../components/Tag';
import type { BuildConsent, MonitorDetails, ServerBuild } from '../../../lib/contracts';
import { formatBytes } from '../../../lib/format';
import { strings } from '../../../lib/strings';
import { ServerIcon } from '../ServerIcon';
import type { BuildFacts } from './buildFacts';
import styles from './Builds.module.css';

const b = strings.monitor.build;

function factsLine(facts: BuildFacts, build: ServerBuild) {
  const known = facts[build.n];
  if (known?.mods == null || known.bytes === null) return b.factsLoading;
  return b.facts({ mods: known.mods, size: formatBytes(known.bytes) });
}

/** A build's picture, or its first letter on a plain tile while it has none. */
function Picture({ build }: { build: ServerBuild }) {
  if (build.picture !== null)
    return <img className={styles.picture} src={build.picture} alt="" width={32} height={32} />;
  return (
    <span className={styles.letter} aria-hidden="true">
      {Array.from(build.name)[0] ?? ''}
    </span>
  );
}

/** The builds of a server as rows with pictures; the chosen one marked (variant B). */
export function BuildRows({
  builds,
  facts,
  value,
  advised,
  onChange,
  disabled = false,
}: {
  builds: readonly ServerBuild[];
  facts: BuildFacts;
  value: number;
  advised: number | null;
  onChange: (n: number) => void;
  disabled?: boolean;
}) {
  return (
    <div className={styles.rows} role="radiogroup" aria-label={b.title}>
      {builds.map((build) => {
        const on = build.n === value;
        return (
          <button
            key={build.n}
            type="button"
            role="radio"
            aria-checked={on}
            className={styles.row}
            disabled={disabled}
            onClick={() => {
              onChange(build.n);
            }}
          >
            <Picture build={build} />
            <span className={styles.text}>
              <span className={styles.name}>
                <bdi>{build.name}</bdi>
                {build.n === advised && <Tag tone="success">{b.advised}</Tag>}
              </span>
              <span className={styles.facts}>{factsLine(facts, build)}</span>
            </span>
            <span className={styles.check} aria-hidden="true">
              {on && <Icon name="check" size={18} />}
            </span>
          </button>
        );
      })}
    </div>
  );
}

/**
 * The first Play of a server with builds: which build, what it downloads, and Play,
 * which agrees to install it. Nothing is installed before.
 */
export function BuildDialog({
  details,
  facts,
  chosen,
  advised,
  online,
  onPlay,
  onClose,
}: {
  details: MonitorDetails;
  facts: BuildFacts;
  chosen: number;
  advised: number | null;
  online: string | null;
  /**
   * Play of `build` agrees to `version`, the one its facts show; `trusted` is
   * "Join right away from now on", links to the server then join at once.
   */
  onPlay: (build: ServerBuild, version: string, trusted: boolean) => void;
  onClose: () => void;
}) {
  const { server, builds } = details;
  const [value, setValue] = useState(chosen);
  const [trusted, setTrusted] = useState(false);
  const build = builds.find((one) => one.n === value) ?? builds[0];
  const version = build === undefined ? undefined : facts[build.n]?.version;
  return (
    <Dialog title={b.dialogTitle} onClose={onClose}>
      {server.banner !== null && (
        <div className={styles.bannerBox}>
          <img className={styles.banner} src={server.banner} alt="" />
          <span className={styles.bannerIcon}>
            <ServerIcon name={server.name} icon={server.icon} size="large" />
          </span>
        </div>
      )}
      <div className={styles.head}>
        {server.banner === null && (
          <ServerIcon name={server.name} icon={server.icon} size="large" />
        )}
        <div className={styles.headName}>
          <bdi className={styles.serverName}>{server.name}</bdi>
          <span className={styles.address} dir="ltr">
            {server.address}
          </span>
        </div>
        {online !== null && <StateDot tone="success" label={online} />}
      </div>
      <BuildRows
        builds={builds}
        facts={facts}
        value={value}
        advised={advised}
        onChange={setValue}
      />
      <label className={forms.choice}>
        <input
          type="checkbox"
          checked={trusted}
          onChange={(event) => {
            setTrusted(event.target.checked);
          }}
        />
        {b.trust}
      </label>
      <div className={styles.actions}>
        <Button
          variant="primary"
          size="large"
          className={styles.grow}
          disabled={build === undefined || version === undefined}
          onClick={() => {
            if (build !== undefined && version !== undefined) onPlay(build, version, trusted);
          }}
        >
          <Icon name="play" size={18} />
          {b.play}
        </Button>
        <Button variant="secondary" size="large" onClick={onClose}>
          {b.cancel}
        </Button>
      </div>
    </Dialog>
  );
}

/** A loader's name as players know it. */
function loaderName(kind: BuildConsent['loader']): string {
  return strings.loaders.names[kind];
}

/** A later version of a build that changes much: what changed, update or not now. */
export function ChangedDialog({
  consent,
  onUpdate,
  onClose,
}: {
  consent: BuildConsent;
  onUpdate: () => void;
  onClose: () => void;
}) {
  const lines = [
    consent.newGame ? b.newGame({ game: consent.game, loader: loaderName(consent.loader) }) : null,
    consent.moreMods > 0 ? b.moreMods({ count: consent.moreMods }) : null,
    consent.moreBytes > 0 ? b.moreBytes({ size: formatBytes(consent.moreBytes) }) : null,
  ].filter((line) => line !== null);
  const text =
    lines.length > 0
      ? lines.join(' ')
      : b.facts({ mods: consent.mods, size: formatBytes(consent.bytes) });
  return (
    <Dialog title={b.changedTitle} onClose={onClose}>
      <p className={dialog.hint}>{text}</p>
      <div className={dialog.actions}>
        <Button variant="primary" onClick={onUpdate}>
          <Icon name="play" size={16} />
          {b.update}
        </Button>
        <Button variant="secondary" onClick={onClose}>
          {b.notNow}
        </Button>
      </div>
    </Dialog>
  );
}

/** The seconds a link to a trusted server waits before the game starts. */
export const COUNTDOWN_SECONDS = 3;

/**
 * A link to a server the player trusts: the game starts in three seconds unless
 * Cancel; "Join now" starts it at once. At the foot of the screen, over the
 * launch bar's place.
 */
export function Countdown({
  serverName,
  buildName,
  icon,
  onGo,
  onCancel,
}: {
  serverName: string;
  buildName: string;
  icon: string | null;
  onGo: () => void;
  onCancel: () => void;
}) {
  const [left, setLeft] = useState(COUNTDOWN_SECONDS);
  useEffect(() => {
    const timer = window.setInterval(() => {
      setLeft((now) => Math.max(0, now - 1));
    }, 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, []);
  // Once, at zero or on "Join now".
  const gone = useRef(false);
  useEffect(() => {
    if (left > 0 || gone.current) return;
    gone.current = true;
    onGo();
  }, [left, onGo]);
  return (
    <section className={styles.countdown} aria-live="polite" aria-label={b.joinNow}>
      <ServerIcon name={serverName} icon={icon} size="large" />
      <div className={styles.countdownText}>
        <span className={styles.countdownWords}>
          <strong>{b.countdown({ seconds: left })}</strong>{' '}
          <span className={styles.countdownWhat}>
            <bdi>{serverName}</bdi> · <bdi>{buildName}</bdi>
          </span>
        </span>
        <span className={styles.countdownTrack} aria-hidden="true">
          <span className={styles.countdownFill} />
        </span>
      </div>
      <Button
        variant="primary"
        size="large"
        onClick={() => {
          if (gone.current) return;
          gone.current = true;
          onGo();
        }}
      >
        <Icon name="play" size={18} />
        {b.joinNow}
      </Button>
      <Button variant="secondary" size="large" onClick={onCancel}>
        {b.cancel}
      </Button>
    </section>
  );
}
