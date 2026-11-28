import { HelpTip } from '../../components/HelpTip';
import { useId, useState, type ReactNode } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { AppSnapshot, VersionView } from '../../lib/contracts';
import { formatBytes, gameVersionName } from '../../lib/format';
import { strings } from '../../lib/strings';
import { ServerAdTile } from '../feed/ServerAdTile';
import { useServerAds } from '../feed/useServerAds';
import type { CreateRequest } from './InstancesView';
import { useRecommendation } from '../settings/memoryLabel';
import type { InstallIconKey } from './icons/art';
import { autoKey } from './icons/installIcon';
import { IconPicks } from './IconPicks';
import { LoaderPills } from './LoaderPills';
import { MoodCard } from './moods/MoodCard';
import { PopularPacks } from './PopularPacks';
import { useCreateInstallation } from './useCreateInstallation';
import { defaultName, useNewInstallation } from './useNewInstallation';
import { usePlanEstimate } from './usePlanEstimate';
import styles from './InstallationsStart.module.css';

const t = strings.instances.start;
const tl = strings.loaders;
/** The core accepts 1–64 characters (src-tauri/src/validation.rs). */
const NAME_MAX_LENGTH = 64;
/** Server ads in the row under the two ways in. */
const ADS_SHOWN = 4;
const MIB = 1024 * 1024;

/** Play on the latest release, run by the app so the launch bar shows it. */
export interface QuickStart {
  play: (version: string) => void;
  pending: boolean;
  error: string | null;
}

interface Props {
  snapshot: AppSnapshot;
  headingId: string;
  /** The whole new-installation page, opened on what is chosen here. */
  onAllSettings: (request: CreateRequest) => void;
  /** Bring in from another launcher. */
  onBringIn: () => void;
  /** The card of a move from another phone launcher, under the title. */
  moveCard?: ReactNode;
  quickPlay?: QuickStart | undefined;
  /** The catalog's modpacks, or one of them by its project ID. */
  onOpenPacks?: ((projectId?: string) => void) | undefined;
  /** An installation by mood, the builder opened on this mood. */
  onOpenMood?: ((mood: string) => void) | undefined;
}

/** Versions in the short list: releases, and the latest snapshot. */
function shortList(versions: VersionView[], latestSnapshot: string | null): VersionView[] {
  return versions.filter(
    (v) => v.special == null && (v.versionType === 'release' || v.id === latestSnapshot),
  );
}

/**
 * Installations with none yet (variant 3b of the first-run board): an own
 * installation made right on the screen (version, mod loader, name and picture),
 * the latest release with Play beside it and the catalog's most downloaded modpacks
 * under that, and servers from the server ads (place `installs`) under them all.
 */
export function InstallationsStart({
  snapshot,
  headingId,
  onAllSettings,
  onBringIn,
  moveCard,
  quickPlay,
  onOpenPacks,
  onOpenMood,
}: Props) {
  const ownId = useId();
  const quickId = useId();
  const serversId = useId();
  // Switched off with the feed, like everything the launcher asks the feed for.
  const ads = useServerAds('installs', ADS_SHOWN, 0, snapshot.settings.feed.enabled);
  const choice = useNewInstallation({
    initialVersion: null,
    initialLoader: null,
    network: snapshot.network,
  });
  const { catalog, versionId, loaderKind, loaderGames, loader } = choice;
  const [typedName, setTypedName] = useState<string | null>(null);
  /** A pixel picture chosen; null keeps the launcher's own. */
  const [picture, setPicture] = useState<InstallIconKey | null>(null);
  const create = useCreateInstallation();

  const latest = catalog?.latestRelease ?? null;
  const shown =
    catalog === null
      ? []
      : shortList(catalog.versions, catalog.latestSnapshot).filter(
          (v) => loaderGames === null || loaderGames.has(v.id),
        );
  // The chosen version stays in the list even when it is not a release.
  const listed =
    versionId !== '' && !shown.some((v) => v.id === versionId)
      ? [...(catalog?.versions.filter((v) => v.id === versionId) ?? []), ...shown]
      : shown;
  const name = typedName ?? (versionId === '' ? '' : defaultName(choice.versionName, loaderKind));
  const auto = autoKey({
    id: 'new',
    versionId,
    loader: loaderKind === 'none' ? null : { kind: loaderKind },
  });
  const versionLabel = (v: VersionView) =>
    v.id === latest
      ? t.release({ version: v.id })
      : v.id === catalog?.latestSnapshot
        ? t.snapshot({ version: v.id })
        : v.id;
  const ready = name.trim() !== '' && versionId !== '' && choice.loaderReady && !choice.unsupported;
  // What it takes, counted by itself: "About 486 MiB · Java 21 · 4.0 GiB of memory".
  const { plan } = usePlanEstimate(versionId, loader, ready && choice.availability === 'available');
  const fixedHeapMib = snapshot.settings.defaultMaxHeapMib;
  const recommendation = useRecommendation(
    fixedHeapMib === null && versionId !== '' ? { versionId, modded: loader !== null } : null,
  );
  const memoryMib = fixedHeapMib ?? recommendation?.mib ?? null;
  const takes = [
    plan === null
      ? null
      : t.about({ size: formatBytes(plan.missingGameBytes + (plan.runtimeBytes ?? 0)) }),
    plan === null ? null : strings.createForm.javaTitle({ major: plan.javaMajor }),
    memoryMib === null
      ? null
      : strings.createForm.memoryTitle({ size: formatBytes(memoryMib * MIB) }),
  ].filter((part) => part !== null);

  return (
    <section className={styles.screen} aria-labelledby={headingId}>
      <header className={styles.head}>
        <div className={styles.headText}>
          <div className={styles.titleRow}>
            <h2 id={headingId} className={styles.title}>
              {t.title}
            </h2>
            <HelpTip label={t.title}>{t.lead}</HelpTip>
          </div>
        </div>
        <Button variant="ghost" disabled={!snapshot.settings.writable} onClick={onBringIn}>
          <Icon name="import" size={18} className={styles.mirror} />
          {strings.mods.bringIn.button}
        </Button>
      </header>
      {moveCard}

      <div className={styles.ways}>
        <form
          className={styles.own}
          aria-labelledby={ownId}
          onSubmit={(event) => {
            event.preventDefault();
            if (!ready || create.pending) return;
            void create.run({ name, versionId, loader, picture, launcherSkins: true });
          }}
        >
          <div className={styles.ownHead}>
            <InstanceTile
              id="new"
              size={56}
              look={{ kind: 'art', key: picture ?? auto, ground: null }}
            />
            <span className={styles.ownTitles}>
              <h3 id={ownId} className={styles.ownTitle}>
                {t.ownTitle}
              </h3>
              <span className={styles.muted}>{t.ownText}</span>
            </span>
          </div>
          <div className={styles.fields}>
            <Field label={t.version}>
              {(props) => (
                <select
                  {...props}
                  className={forms.select}
                  value={versionId}
                  disabled={catalog === null}
                  onChange={(event) => {
                    choice.setVersionId(event.target.value);
                  }}
                >
                  {catalog === null && <option value="">{tl.loading}</option>}
                  {listed.map((v) => (
                    <option key={v.id} value={v.id}>
                      {versionLabel(v)}
                    </option>
                  ))}
                </select>
              )}
            </Field>
            <Field label={t.name}>
              {(props) => (
                <input
                  {...props}
                  className={forms.input}
                  value={name}
                  maxLength={NAME_MAX_LENGTH}
                  required
                  autoComplete="off"
                  spellCheck={false}
                  dir="auto"
                  onChange={(event) => {
                    setTypedName(event.target.value.slice(0, NAME_MAX_LENGTH));
                  }}
                />
              )}
            </Field>
          </div>
          <LoaderPills
            value={loaderKind}
            options={choice.loaderOptions}
            onChange={choice.chooseLoader}
            note={
              loaderKind !== 'none' && choice.unsupported
                ? tl.noVersions({
                    loader: tl.names[loaderKind],
                    version: gameVersionName(versionId),
                  })
                : null
            }
          />
          {choice.shownError !== null && (
            <div className={styles.problem}>
              <Notice tone="danger">{choice.shownError}</Notice>
              <Button onClick={choice.retryLoader}>
                <Icon name="refresh" size={16} />
                {strings.createForm.retry}
              </Button>
            </div>
          )}
          <IconPicks auto={auto} value={picture} onChange={setPicture} />
          {create.error !== null && <Notice tone="danger">{create.error}</Notice>}
          <div className={styles.actions}>
            <Button
              variant="primary"
              size="large"
              type="submit"
              aria-disabled={create.pending || !ready || undefined}
            >
              <Icon name="plus" size={18} />
              {create.pending ? t.creating : t.create}
            </Button>
            {/* All settings beside the main button, as an icon. */}
            <Button
              size="large"
              className={styles.allSettings}
              aria-label={t.allSettings}
              title={t.allSettings}
              onClick={() => {
                onAllSettings({
                  version: versionId === '' ? null : versionId,
                  loader: loaderKind === 'none' ? null : loaderKind,
                });
              }}
            >
              <Icon name="sliders" size={20} />
            </Button>
            {/* Its room is kept while it is counted, so nothing moves when it comes. */}
            <span className={styles.takes}>{takes.join(' · ')}</span>
          </div>
        </form>

        <div className={styles.side}>
          <section className={styles.quick} aria-labelledby={quickId}>
            <span className={styles.kicker}>{t.quickTitle}</span>
            <div className={styles.latest}>
              <InstanceTile
                id="latest"
                size={56}
                look={{ kind: 'art', key: 'grass_block', ground: null }}
              />
              <span className={styles.ownTitles}>
                {/* The same two lines while the version list is read. */}
                <h3 id={quickId} className={styles.latestTitle}>
                  {t.latest({ version: latest ?? '…' })}
                </h3>
                <span className={styles.muted}>{t.latestText}</span>
              </span>
            </div>
            {quickPlay?.error != null && <Notice tone="danger">{quickPlay.error}</Notice>}
            <div className={styles.quickActions}>
              {quickPlay !== undefined && (
                <Button
                  variant="primary"
                  size="large"
                  aria-disabled={quickPlay.pending || latest === null || undefined}
                  onClick={() => {
                    if (latest !== null) quickPlay.play(latest);
                  }}
                >
                  <Icon name="play" size={18} className={styles.filled} />
                  {t.play}
                </Button>
              )}
            </div>
          </section>
          {onOpenPacks !== undefined && <PopularPacks onOpen={onOpenPacks} />}
        </div>
      </div>

      {onOpenMood !== undefined && <MoodCard onOpen={onOpenMood} />}

      {ads.length > 0 && (
        <section className={styles.servers} aria-labelledby={serversId}>
          <div className={styles.serversHead}>
            <h3 id={serversId} className={styles.serversTitle}>
              {t.serversTitle}
            </h3>
            <span className={styles.muted}>{t.serversHint}</span>
          </div>
          <div className={styles.ads}>
            {ads.map((ad) => (
              <ServerAdTile key={ad.id} ad={ad} snapshot={snapshot} />
            ))}
          </div>
        </section>
      )}
    </section>
  );
}
