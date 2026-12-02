import { Button } from '../../../components/Button';
import { Icon, type IconName } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { Segmented } from '../../../components/Segmented';
import { Switch } from '../../../components/Switch';
import { Tag } from '../../../components/Tag';
import type { InstanceSummary, RtxRecord } from '../../../lib/contracts';
import { ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { useCommand } from '../../../lib/useCommand';
import info from '../InfoCard.module.css';
import styles from './Rtx.module.css';
import { atLeast, useRtxOffer, versionOf, versionOptions } from './useRtxOffer';

const t = strings.rtx;

function Part({ icon, title, hint }: { icon: IconName; title: string; hint: string }) {
  return (
    <li className={info.part}>
      <strong>
        <Icon name={icon} size={16} />
        <bdi>{title}</bdi>
      </strong>
      <span className={info.muted}>{hint}</span>
    </li>
  );
}

/** RTX Remix on the installation page, in place of Smooth play. */
export function RtxCard({ instance, record }: { instance: InstanceSummary; record: RtxRecord }) {
  const id = instance.id;
  const reports = useCommand((requestId: string, on: boolean) =>
    ipc.rtxReports({ instanceId: id, reports: on }, requestId),
  );
  // Another version, or the pack or the world on or off: the core takes the choice,
  // then the install fetches and places what it needs.
  const change = useCommand(
    async (requestId: string, next: { version: string; materials: boolean; world: boolean }) => {
      const moved = await ipc.rtxSwitch({ instanceId: id, ...next }, requestId);
      await ipc.installInstance(id);
      return moved;
    },
  );
  const { offer } = useRtxOffer();
  const release = offer === null ? undefined : versionOf(offer, record.version);
  const locked = instance.busy || reports.pending || change.pending;
  // A newer release reached the launcher (the signed list on the update server):
  // one press moves to it with the same choices.
  const newest = offer?.versions[0];
  const newer =
    newest !== undefined &&
    newest.version !== record.version &&
    atLeast(newest.version, record.version)
      ? newest.version
      : null;
  const choose = (next: Partial<{ version: string; materials: boolean; world: boolean }>) => {
    if (locked) return;
    void change.run({
      version: record.version,
      materials: record.materials,
      world: record.world,
      ...next,
    });
  };
  return (
    <section className={info.card} aria-labelledby={`rtx-${id}`}>
      <div className={info.head}>
        <span className={info.icon} aria-hidden="true">
          <Icon name="sunHalf" size={18} />
        </span>
        <span className={info.title}>
          <strong id={`rtx-${id}`}>{t.cardTitle}</strong>
          <span className={info.muted}>{t.cardIntro({ version: record.version })}</span>
        </span>
      </div>
      {newer !== null && (
        <Notice tone="info" dismissKey={`rtx.update:${newer}`}>
          <strong>{t.updateOut({ version: newer })}</strong>
          <p>{t.updateHint}</p>
          <div className={styles.actions}>
            <Button
              variant="primary"
              size="small"
              aria-disabled={locked || undefined}
              onClick={() => {
                choose({ version: newer });
              }}
            >
              {t.update}
            </Button>
          </div>
        </Notice>
      )}
      <ul className={info.parts}>
        <Part icon="key" title={t.menuKey} hint={t.menuHint} />
        <Part icon="clock" title={t.firstRun} hint={t.firstRunHint} />
        <Part icon="mods" title={t.speedMods} hint={t.speedModsHint} />
      </ul>
      {offer !== null && offer.versions.length > 1 && (
        <div className={styles.versions}>
          <span className={info.muted}>{t.version}</span>
          <Segmented
            label={t.version}
            options={versionOptions(offer)}
            value={record.version}
            disabled={instance.busy}
            pending={locked}
            onChange={(version) => {
              choose({ version });
            }}
          />
        </div>
      )}
      {release?.materialsBytes != null && (
        <Switch
          label={t.materials}
          hint={t.materialsCardHint}
          checked={record.materials}
          disabled={instance.busy}
          pending={locked}
          onChange={(on) => {
            choose({ materials: on });
          }}
        />
      )}
      {release?.worldBytes != null && (
        <Switch
          label={t.world}
          hint={t.worldCardHint}
          checked={record.world}
          disabled={instance.busy}
          pending={locked}
          onChange={(on) => {
            choose({ world: on });
          }}
        />
      )}
      {change.error !== null && <Notice tone="danger">{change.error}</Notice>}
      <Switch
        label={t.reports}
        hint={t.reportsHint}
        checked={record.reports}
        disabled={instance.busy}
        pending={reports.pending}
        onChange={(on) => {
          if (!locked) void reports.run(on);
        }}
      />
      {reports.error !== null && <Notice tone="danger">{reports.error}</Notice>}
    </section>
  );
}

/** "RTX · beta" by the installation's name. */
export function RtxTag() {
  return <Tag tone="outline">{t.tag}</Tag>;
}
