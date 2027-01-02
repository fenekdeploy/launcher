import { FailedCard, RetryButton } from '../../../components/LoadFailed';
import { useEffect, useId, useRef, useState } from 'react';
import { usePhoneBack } from '../../../app/useBackCloses';
import { Button } from '../../../components/Button';
import { Choice } from '../../../components/Choice';
import { Icon, type IconName } from '../../../components/Icon';
import { InstanceTile } from '../../../components/InstanceTile';
import { Loading } from '../../../components/Loading';
import { Notice } from '../../../components/Notice';
import { Segmented } from '../../../components/Segmented';
import { Switch } from '../../../components/Switch';
import type { InstanceSummary, RtxOffer, RtxVersion } from '../../../lib/contracts';
import { formatBytes, gameVersionName } from '../../../lib/format';
import { ipc } from '../../../lib/ipc';
import { numberLocale, strings } from '../../../lib/strings';
import { useCommand } from '../../../lib/useCommand';
import create from '../CreateInstance.module.css';
import { GROUNDS } from '../icons/installIcon';
import styles from './Rtx.module.css';
import {
  downloadOf,
  pickLoader,
  type RtxChoice,
  useRtxOffer,
  versionOf,
  versionOptions,
} from './useRtxOffer';

const t = strings.rtx;
const GIB = 1024 ** 3;
/** NVIDIA's advice for the computer's memory, GiB. */
const ADVISED_RAM_GIB = 16;
/** What the install takes at its peak: the archive, the jar and the runtime, GiB. */
const NEEDED_DISK_GIB = 5;
/** What the core gives the game (`rtx::HEAP_MIB`), GiB. */
const GAME_GIB = 2;

/** "16 GiB": a whole number in the launcher's own unit. */
function gib(count: number): string {
  const value = new Intl.NumberFormat(numberLocale(), { maximumFractionDigits: 0 }).format(count);
  return strings.units.GiB({ value });
}

function Check({
  ok,
  icon,
  title,
  hint,
}: {
  ok: boolean;
  icon: IconName;
  title: string;
  hint: string;
}) {
  return (
    <li className={[styles.check, ok ? '' : styles.bad].filter(Boolean).join(' ')}>
      <span className={styles.mark} aria-hidden="true">
        <Icon name={ok ? 'check' : icon} size={18} />
      </span>
      <span className={styles.checkText}>
        <bdi className={styles.checkTitle}>{title}</bdi>
        <span className={styles.muted}>{hint}</span>
      </span>
    </li>
  );
}

function Fact({ icon, title, hint }: { icon: IconName; title: string; hint: string }) {
  return (
    <li className={create.fact}>
      <span className={create.factIcon} aria-hidden="true">
        <Icon name={icon} size={18} />
      </span>
      <span className={create.factText}>
        <strong>{title}</strong>
        <span className={create.factHint}>{hint}</span>
      </span>
    </li>
  );
}

/**
 * Makes RTX Remix's installation: 1.21.1 with Fabric, the core's set-up with the
 * player's version, pack and world, their choice about NVIDIA's reports, then its
 * install. A retry after a later step failed does not make a second installation.
 */
function useMakeRtx() {
  const made = useRef<InstanceSummary | null>(null);
  return useCommand(async (requestId: string, offer: RtxVersion, choice: RtxChoice) => {
    const { reports } = choice;
    let instance = made.current;
    if (instance === null) {
      const versions = await ipc.listLoaderVersions('fabric', offer.game);
      const loader = pickLoader(versions, offer.fabricLoader);
      if (loader === null) {
        throw new Error(
          t.noLoader({ version: offer.fabricLoader, game: gameVersionName(offer.game) }),
        );
      }
      instance = await ipc.createInstance(
        {
          displayName: t.name,
          versionId: offer.game,
          loader: { kind: 'fabric', version: loader },
        },
        requestId,
      );
      made.current = instance;
      await ipc
        .setInstanceIcon({
          instanceId: instance.id,
          icon: { kind: 'art', key: 'beacon', ground: GROUNDS[0] },
        })
        .catch(() => undefined);
    }
    const id = instance.id;
    const ready = await ipc.rtxSetUp({
      instanceId: id,
      version: offer.version,
      materials: choice.materials && offer.materialsBytes !== null,
      world: choice.world && offer.worldBytes !== null,
    });
    if (reports !== (ready.rtx?.reports ?? false)) {
      await ipc.rtxReports({ instanceId: id, reports });
    }
    await ipc.setAppSettings({ selectedInstanceId: id });
    await ipc.installInstance(id);
    made.current = null;
    return ready;
  });
}

/** The RTX Remix page: what this computer has, what comes, one button. */
export function RtxSetup({
  physicalMib,
  onDone,
}: {
  /** The computer's memory; null when unknown. */
  physicalMib: number | null;
  onDone: () => void;
}) {
  const headingId = useId();
  const headingRef = useRef<HTMLHeadingElement>(null);
  const { offer, error, retry } = useRtxOffer();
  const [choice, setChoice] = useState<Omit<RtxChoice, 'version'> & { version: string | null }>({
    version: null,
    materials: true,
    world: true,
    reports: false,
  });
  const make = useMakeRtx();
  usePhoneBack(
    true,
    () => {
      if (make.pending) return false;
      onDone();
    },
    'subscreen',
  );

  // The page replaces what was on screen: start reading it from its title.
  useEffect(() => {
    headingRef.current?.focus();
  }, []);

  return (
    <section className={create.page} aria-labelledby={headingId}>
      <header className={create.header}>
        <button
          type="button"
          className={create.back}
          aria-label={strings.createForm.back}
          title={strings.createForm.back}
          aria-disabled={make.pending || undefined}
          onClick={() => {
            if (!make.pending) onDone();
          }}
        >
          <Icon name="back" size={18} className={create.backIcon} />
        </button>
        <span className={styles.headText}>
          <h2 id={headingId} ref={headingRef} tabIndex={-1} className={create.title}>
            {t.title}
          </h2>
          <span className={styles.lead}>{t.lead}</span>
        </span>
      </header>
      {offer === null ? (
        error === null ? (
          <Loading label={strings.loaders.loading} />
        ) : (
          <FailedCard
            title={strings.loadFailed.title}
            text={t.failed}
            report={{ category: 'install' }}
            actions={<RetryButton onRetry={retry} />}
          />
        )
      ) : (
        <Offer
          offer={offer}
          physicalMib={physicalMib}
          choice={{ ...choice, version: choice.version ?? offer.versions[0]?.version ?? '' }}
          onChoice={(next) => {
            setChoice((old) => ({ ...old, ...next }));
          }}
          pending={make.pending}
          error={make.error}
          onCreate={(release, chosen) => {
            void make.run(release, chosen).then((made) => {
              if (made !== undefined) onDone();
            });
          }}
        />
      )}
    </section>
  );
}

function Offer({
  offer,
  physicalMib,
  choice,
  onChoice,
  pending,
  error,
  onCreate,
}: {
  offer: RtxOffer;
  physicalMib: number | null;
  choice: RtxChoice;
  onChoice: (next: Partial<RtxChoice>) => void;
  pending: boolean;
  error: string | null;
  onCreate: (release: RtxVersion, choice: RtxChoice) => void;
}) {
  const { card } = offer;
  const release = versionOf(offer, choice.version);
  const hasMaterials = release?.materialsBytes != null;
  const hasWorld = release?.worldBytes != null;
  const download =
    release === undefined
      ? 0
      : downloadOf(release, choice.materials && hasMaterials, choice.world && hasWorld);
  const hasCard = card.fit === 'ready' || card.fit === 'old_driver';
  const ramGib = physicalMib === null ? null : Math.round(physicalMib / 1024);
  // A "16 GB" computer reports a little less than 16 GiB.
  const ramLow = ramGib !== null && ramGib < ADVISED_RAM_GIB - 1;
  const diskLow = offer.freeBytes !== null && offer.freeBytes < NEEDED_DISK_GIB * GIB;
  const ready = card.fit === 'ready' && !diskLow && release !== undefined;
  const note =
    card.fit === 'old_driver'
      ? t.noteDriver
      : !hasCard
        ? t.noteCard
        : diskLow
          ? t.noteDisk
          : t.note;
  return (
    <form
      className={create.layout}
      onSubmit={(e) => {
        e.preventDefault();
        if (ready && !pending) onCreate(release, choice);
      }}
    >
      <div className={[create.card, styles.card].join(' ')}>
        <section className={styles.section} aria-labelledby="rtx-computer">
          <h3 id="rtx-computer" className={styles.sectionTitle}>
            {t.computer}
          </h3>
          <ul className={styles.checks}>
            <Check
              ok={hasCard}
              icon="warn"
              title={card.card ?? t.noCard}
              hint={hasCard ? t.card : t.cardNeed}
            />
            {hasCard && (
              <Check
                ok={card.fit === 'ready'}
                icon="update"
                title={card.driver === null ? t.driverUnknown : t.driver({ version: card.driver })}
                hint={
                  card.fit === 'old_driver'
                    ? t.driverOld
                    : t.driverNeed({ version: card.needs ?? '' })
                }
              />
            )}
            {hasCard && ramGib !== null && (
              <Check
                ok={!ramLow}
                icon="memory"
                title={t.ram({ size: gib(ramGib) })}
                hint={
                  ramLow
                    ? t.ramLow({ size: gib(ADVISED_RAM_GIB) })
                    : t.ramHint({ size: gib(ADVISED_RAM_GIB) })
                }
              />
            )}
            {hasCard && offer.freeBytes !== null && (
              <Check
                ok={!diskLow}
                icon="folder"
                title={t.disk({ size: formatBytes(offer.freeBytes) })}
                hint={
                  diskLow
                    ? t.diskLow({ size: gib(NEEDED_DISK_GIB) })
                    : t.diskHint({ size: gib(NEEDED_DISK_GIB) })
                }
              />
            )}
          </ul>
        </section>
        {hasCard && release !== undefined && (
          <section className={styles.section} aria-labelledby="rtx-what">
            <h3 id="rtx-what" className={styles.sectionTitle}>
              {t.what}
            </h3>
            {offer.versions.length > 1 && (
              <div className={styles.versions}>
                <span className={styles.muted}>{t.version}</span>
                <Segmented
                  label={t.version}
                  options={versionOptions(offer)}
                  value={release.version}
                  pending={pending}
                  onChange={(version) => {
                    onChoice({ version });
                  }}
                />
              </div>
            )}
            <div className={styles.extras}>
              <Choice
                type="checkbox"
                title={t.materials}
                hint={
                  hasMaterials
                    ? t.materialsHint({ size: formatBytes(release.materialsBytes ?? 0) })
                    : t.notInVersion
                }
                checked={choice.materials && hasMaterials}
                disabled={pending || !hasMaterials}
                onChange={(e) => {
                  onChoice({ materials: e.target.checked });
                }}
              />
              <Choice
                type="checkbox"
                title={t.world}
                hint={
                  hasWorld
                    ? t.worldHint({ size: formatBytes(release.worldBytes ?? 0) })
                    : t.notInVersion
                }
                checked={choice.world && hasWorld}
                disabled={pending || !hasWorld}
                onChange={(e) => {
                  onChoice({ world: e.target.checked });
                }}
              />
            </div>
          </section>
        )}
        {hasCard && (
          <Switch
            label={t.reports}
            hint={t.reportsHint}
            checked={choice.reports}
            disabled={pending}
            onChange={(on) => {
              onChoice({ reports: on });
            }}
          />
        )}
      </div>
      <aside className={create.summary} aria-label={t.result}>
        <div className={create.preview}>
          <InstanceTile id="new" size={56} look={{ kind: 'art', key: 'beacon', ground: null }} />
          <span className={create.previewText}>
            <strong className={create.previewName}>{t.name}</strong>
            <bdi className={create.muted} dir="ltr">
              {`Minecraft ${gameVersionName(release?.game ?? '')} · RTX Remix ${release?.version ?? ''}`}
            </bdi>
          </span>
        </div>
        <ul className={create.facts}>
          {download === 0 ? (
            <Fact icon="check" title={t.downloaded} hint={t.downloadedHint} />
          ) : (
            <Fact
              icon="downloads"
              title={t.download({ size: formatBytes(download) })}
              hint={t.downloadHint}
            />
          )}
          <Fact icon="memory" title={t.memory({ size: gib(GAME_GIB) })} hint={t.memoryHint} />
          <Fact icon="java" title={t.java} hint={t.javaHint} />
        </ul>
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={create.summaryFoot}>
          <Button
            variant="primary"
            size="large"
            type="submit"
            className={create.create}
            disabled={!ready}
            aria-busy={pending || undefined}
          >
            <Icon name="plus" size={18} />
            {pending ? t.creating : t.create}
          </Button>
          <p className={create.note}>{note}</p>
        </div>
      </aside>
    </form>
  );
}

/** "Have an NVIDIA RTX graphics card? Minecraft with ray tracing" on the new
 * installation page, on Windows only. */
export function RtxEntry({ onOpen }: { onOpen: () => void }) {
  const { offer } = useRtxOffer();
  if (offer === null || offer.card.fit === 'not_windows') return null;
  return (
    <p className={styles.entry}>
      <span>{t.entry}</span>
      <button type="button" className={styles.entryLink} onClick={onOpen}>
        <Icon name="sunHalf" size={16} />
        {t.entryOpen}
      </button>
    </p>
  );
}
