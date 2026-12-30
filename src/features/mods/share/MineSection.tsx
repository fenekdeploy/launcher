// "Mine" in Mods (stage 4): what the player shared, with "Changed" and
// "Update" when its installation changed since, what they could share next,
// and their requests to the catalog.
import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { MoreMenu, type MenuItem } from '../../../app/MoreMenu';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import { InstanceTile } from '../../../components/InstanceTile';
import { Loading } from '../../../components/Loading';
import { Panel } from '../../../components/Panel';
import { Tag } from '../../../components/Tag';
import type { Mine, MineReady, MineShared } from '../../../lib/contracts';
import { ipc } from '../../../lib/ipc';
import { formatBytes } from '../../../lib/format';
import { sharePageOf } from '../../../lib/siteLinks';
import { language, strings } from '../../../lib/strings';
import { onPhone } from '../../instances/onPhone';
import { RequestsSection, SignInNotice } from '../AddToCatalog';
import catalog from '../Catalog.module.css';
import { ourPicture } from '../helpers';
import s from './Mine.module.css';
import { Letter } from './ShareSide';

/** Where a row leads: the share screen for an installation or one of its files. */
export interface MineTarget {
  instanceId: string;
  path: string | null;
}

export function MineSection({
  onShare,
  onOpen,
}: {
  onShare: (target: MineTarget) => void;
  onOpen: (projectId: string) => void;
}) {
  const t = strings.mods.mine;
  const [mine, setMine] = useState<Mine | null>(null);
  const [error, setError] = useState<unknown>(null);
  const emptyId = useId();
  const [noRequests, setNoRequests] = useState(false);
  // Why hiding or showing a pack failed, kept apart so a reload does not hide it.
  const [failed, setFailed] = useState<unknown>(null);
  // Only the latest load's answer lands: an older, slower one is dropped.
  const loads = useRef(0);
  const load = useCallback(async () => {
    const asked = ++loads.current;
    await ipc
      .modsMine()
      .then((found) => {
        if (asked !== loads.current) return;
        setError(null);
        setMine(found);
      })
      .catch((e: unknown) => {
        if (asked === loads.current) setError(e);
      });
  }, []);
  useEffect(() => {
    void load();
  }, [load]);

  return (
    <div className={s.mine}>
      {error !== null && <SignInNotice error={error} />}
      {failed !== null && <SignInNotice error={failed} />}
      {mine === null ? (
        error === null && <Loading label={strings.mods.loading} />
      ) : (
        <>
          {mine.shared.length === 0 && mine.ready.length === 0 && noRequests && (
            <section className={catalog.choose} aria-labelledby={emptyId}>
              <span className={catalog.emptyPicture} aria-hidden="true">
                <InstanceTile
                  id="mine"
                  size={56}
                  look={{ kind: 'art', key: 'chest', ground: null }}
                />
              </span>
              <h3 id={emptyId} className={catalog.emptyTitle}>
                {t.sharedNone}
              </h3>
              <p className={catalog.chooseHint}>{t.sharedHelp}</p>
            </section>
          )}
          {mine.shared.length > 0 && (
            <Panel title={t.shared} count={mine.shared.length} level={3} help={t.sharedHelp}>
              <ul className={s.list}>
                {mine.shared.map((row) => (
                  <SharedRow
                    key={row.project}
                    row={row}
                    onShare={onShare}
                    onOpen={onOpen}
                    onChanged={(e) => {
                      setFailed(e ?? null);
                      void load();
                    }}
                  />
                ))}
              </ul>
            </Panel>
          )}
          {mine.ready.length > 0 && (
            <Panel title={t.ready} count={mine.ready.length} level={3} help={t.readyHelp}>
              <ul className={s.list}>
                {mine.ready.map((row) => (
                  <ReadyRow
                    key={`${row.instanceId}:${row.path ?? ''}`}
                    row={row}
                    onShare={onShare}
                  />
                ))}
              </ul>
            </Panel>
          )}
        </>
      )}
      {/* Signed out, the notice above says it once for the whole screen. */}
      {error === null && <RequestsSection onOpen={onOpen} onNone={setNoRequests} />}
    </div>
  );
}

function Picture({ icon, title }: { icon: string | null; title: string }) {
  const shown = ourPicture(icon);
  return shown === null ? (
    <Letter name={title} className={s.picture} />
  ) : (
    <img className={s.picture} src={shown} alt="" />
  );
}

function SharedRow({
  row,
  onShare,
  onOpen,
  onChanged,
}: {
  row: MineShared;
  onShare: (target: MineTarget) => void;
  onOpen: (projectId: string) => void;
  /** After a change, with why it failed when it did. */
  onChanged: (error?: unknown) => void;
}) {
  const t = strings.mods.mine;
  const [copied, setCopied] = useState(false);
  // Hiding or showing is on its way: a second press waits for it.
  const [busy, setBusy] = useState(false);
  const phone = onPhone();
  const who = t[row.who];
  const facts = [
    t.kinds[row.kind],
    row.latest,
    row.status === 'room' ? null : t.installs({ count: row.downloads }),
  ].filter((f): f is string => f !== null);
  const target: MineTarget | null =
    row.instanceId === null ? null : { instanceId: row.instanceId, path: row.path };
  const entries: MenuItem[] = [];
  if (row.status === 'ready' || row.status === 'hidden') {
    entries.push({
      kind: 'item',
      key: 'open',
      label: t.open,
      onSelect: () => {
        onOpen(row.project);
      },
    });
  }
  if (target !== null) {
    entries.push({
      kind: 'item',
      key: 'who',
      label: t.whoChange,
      onSelect: () => {
        onShare(target);
      },
    });
  }
  const code = row.code;
  if (code !== null) {
    entries.push({
      kind: 'item',
      key: 'link',
      label: copied ? t.copied : t.copyLink,
      onSelect: () => {
        navigator.clipboard.writeText(sharePageOf(code, language())).then(
          () => {
            setCopied(true);
          },
          // Refused by the system: the menu keeps "Copy link" to try again.
          () => {
            setCopied(false);
          },
        );
      },
    });
  }
  if (row.kind === 'modpack' && (row.status === 'ready' || row.status === 'hidden')) {
    const hide = row.status === 'ready';
    entries.push({
      kind: 'item',
      key: 'hide',
      label: hide ? t.hide : t.show,
      onSelect: () => {
        if (busy) return;
        setBusy(true);
        void ipc
          .modsPackHidden(row.project, hide)
          .then(
            () => {
              onChanged();
            },
            (e: unknown) => {
              onChanged(e);
            },
          )
          .finally(() => {
            setBusy(false);
          });
      },
    });
  }
  return (
    <li className={s.row}>
      <Picture icon={row.icon} title={row.title} />
      <span className={s.text}>
        <span className={s.name}>
          {row.title}
          {row.checking && <Tag tone="neutral">{t.checking}</Tag>}
          {row.status === 'hidden' && <Tag tone="neutral">{t.hidden}</Tag>}
          {row.changed && <Tag tone="warning">{t.changed}</Tag>}
        </span>
        <span className={s.muted}>
          {facts.join(' · ')}
          {phone ? ` · ${who}` : ''}
        </span>
      </span>
      <span className={[s.muted, s.who].join(' ')}>{who}</span>
      <span className={s.acts}>
        {row.changed && target !== null && (
          <Button
            size="small"
            variant="primary"
            aria-label={phone ? t.update : undefined}
            onClick={() => {
              onShare(target);
            }}
          >
            <Icon name="refresh" size={16} />
            {!phone && t.update}
          </Button>
        )}
        {entries.length > 0 && (
          <MoreMenu
            label={t.more}
            iconOnly
            icon={<Icon name="more" size={18} />}
            caret={false}
            current={false}
            buttonClassName={catalog.smallButton}
            entries={entries}
          />
        )}
      </span>
    </li>
  );
}

function ReadyRow({ row, onShare }: { row: MineReady; onShare: (target: MineTarget) => void }) {
  const t = strings.mods.mine;
  const phone = onPhone();
  const line =
    row.path === null
      ? [
          t.installation,
          t.files({ count: row.files }),
          row.own > 0 ? t.yours({ count: row.own }) : null,
        ]
      : [t.kinds[row.kind], formatBytes(row.size)];
  return (
    <li className={s.row}>
      <Letter name={row.title} className={s.picture} />
      <span className={s.text}>
        <span className={s.name}>{row.title}</span>
        <span className={s.muted}>{line.filter((f): f is string => f !== null).join(' · ')}</span>
      </span>
      <span className={s.who} />
      <span className={s.acts}>
        <Button
          size="small"
          aria-label={phone ? t.share : undefined}
          onClick={() => {
            onShare({ instanceId: row.instanceId, path: row.path });
          }}
        >
          <Icon name="share" size={16} />
          {!phone && t.share}
        </Button>
      </span>
    </li>
  );
}
