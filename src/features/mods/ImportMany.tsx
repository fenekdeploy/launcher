// Many builds of one launcher in the bring-in window: the list to check, the copy
// queue and the result, inside the dialog's frame (ImportDialog).
import { useEffect, useRef } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import forms from '../../components/forms.module.css';
import { Tag } from '../../components/Tag';
import type { ModsImportFound } from '../../lib/contracts';
import { formatBytes, gameVersionName } from '../../lib/format';
import { strings } from '../../lib/strings';
import { autoKey } from '../instances/icons/installIcon';
import { gameLabel } from '../instances/loaderLabel';
import { onPhone } from '../instances/onPhone';
import own from './ImportDialog.module.css';
import type { Row } from './importRows';

/** "Fabric 1.20.1", or "Minecraft 1.20.1" without a loader. */
function foundLabel(found: ModsImportFound, game: string): string {
  const t = strings.loaders;
  const name = gameVersionName(game);
  return found.loader === null ? t.game({ version: name }) : `${t.names[found.loader]} ${name}`;
}

/** The picture the new installation gets, the same before and after it is made. */
function FoundTile({ row, size }: { row: Row; size: 32 | 40 }) {
  const loader = row.found.loader === null ? null : { kind: row.found.loader, version: '' };
  const id = row.instance?.id ?? row.found.name;
  return (
    <InstanceTile
      id=""
      size={size}
      look={{ kind: 'art', key: autoKey({ id, versionId: row.game, loader }), ground: null }}
    />
  );
}

/** The builds of a launcher's folder with checkboxes; a version to choose where none was found. */
export function ManyList({
  rows,
  from,
  skipped,
  games,
  onRows,
}: {
  rows: Row[];
  /** The launcher, as the source line names it. */
  from: string;
  skipped: number;
  games: string[];
  onRows: (rows: Row[]) => void;
}) {
  const t = strings.mods.bringIn;
  const chosen = rows.filter((r) => r.on).length;
  // Builds already brought in stay out of "all".
  const open = rows.filter((r) => r.state !== 'done').length;
  const all = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (all.current !== null) all.current.indeterminate = chosen > 0 && chosen < open;
  }, [chosen, open]);
  // On a phone it stands under the name, which keeps the row's width.
  const phone = onPhone();
  const mark = (row: Row) =>
    row.state === 'done' ? (
      <Tag tone="success">{t.added}</Tag>
    ) : row.had ? (
      <Tag tone="neutral">{t.had}</Tag>
    ) : null;
  const lacking = rows.some((r) => r.on && r.game === '');

  return (
    <>
      <div className={own.srcLine}>
        <InstanceTile id="" size={32} look={{ kind: 'art', key: 'chest', ground: null }} />
        <span className={own.who}>
          <strong>
            <bdi>{from}</bdi>
          </strong>
          <span className={own.muted}>{t.inFolder({ count: rows.length })}</span>
        </span>
      </div>
      <div className={own.listBar}>
        <label className={own.allBox}>
          <input
            ref={all}
            type="checkbox"
            checked={chosen === open}
            onChange={() => {
              const on = chosen < open;
              onRows(rows.map((r) => (r.state === 'done' ? r : { ...r, on })));
            }}
          />
          {t.all}
        </label>
        <span className={[own.muted, own.count].join(' ')}>
          {t.chosen({ count: chosen, total: rows.length })}
        </span>
      </div>
      <ul className={own.packs}>
        {rows.map((row) => (
          <li key={row.found.key} data-off={!row.on || undefined}>
            <label className={own.packPick}>
              <input
                type="checkbox"
                checked={row.on}
                disabled={row.state === 'done'}
                onChange={() => {
                  onRows(rows.map((r) => (r === row ? { ...r, on: !r.on } : r)));
                }}
              />
              <FoundTile row={row} size={40} />
              <span className={own.packName}>
                <strong>
                  <bdi>{row.found.name}</bdi>
                </strong>
                <span className={own.packLine}>
                  {row.found.game === null ? (
                    <Tag tone="warning">{t.noVersion}</Tag>
                  ) : (
                    <Tag>
                      <bdi>{foundLabel(row.found, row.game)}</bdi>
                    </Tag>
                  )}
                  <span className={own.small}>
                    {row.catalog !== null && row.catalog.total > 0
                      ? t.report.perBuild(row.catalog)
                      : t.mods({ count: row.found.mods })}{' '}
                    · <bdi>{formatBytes(row.found.bytes)}</bdi>
                  </span>
                  {row.found.shared && <span className={own.small}>{t.shared}</span>}
                  {phone && row.found.game !== null && mark(row) !== null && (
                    <span data-mark>{mark(row)}</span>
                  )}
                </span>
              </span>
            </label>
            {row.found.game === null ? (
              <select
                className={[forms.select, own.mini].join(' ')}
                aria-label={t.chooseVersion}
                value={row.game}
                onChange={(event) => {
                  const game = event.target.value;
                  onRows(
                    rows.map((r) => (r === row ? { ...r, game, on: game !== '' || r.on } : r)),
                  );
                }}
              >
                <option value="">{t.chooseVersion}</option>
                {games.map((g) => (
                  <option key={g} value={g}>
                    {g}
                  </option>
                ))}
              </select>
            ) : (
              !phone && mark(row)
            )}
          </li>
        ))}
      </ul>
      {lacking && (
        <p className={own.note} data-tone="warning">
          <Icon name="warn" size={16} />
          <span>{t.needVersion}</span>
        </p>
      )}
      {skipped > 0 && (
        <p className={own.note}>
          <Icon name="info" size={16} />
          <span>{t.skipped({ count: skipped })}</span>
        </p>
      )}
    </>
  );
}

/** The builds being brought in, one after another. */
export function ManyQueue({ rows }: { rows: Row[] }) {
  const t = strings.mods.bringIn;
  return (
    <ul className={own.queue}>
      {rows.map((row) => (
        <li key={row.found.key} data-state={row.state}>
          <FoundTile row={row} size={32} />
          <bdi className={own.queueName}>{row.found.name}</bdi>
          <span className={own.queueState}>
            {row.state === 'done' && <Icon name="check" size={16} />}
            {row.state === 'done'
              ? t.ready
              : row.state === 'now'
                ? t.now
                : row.state === 'failed'
                  ? t.failed
                  : row.state === 'halt'
                    ? t.halt
                    : t.waiting}
          </span>
        </li>
      ))}
    </ul>
  );
}

/** What came of it: Play for each build brought in, the reason and Retry for the others. */
export function ManyResults({
  rows,
  onPlay,
  onRetry,
}: {
  rows: Row[];
  onPlay?: ((instanceId: string) => void) | undefined;
  onRetry: (key: number) => void;
}) {
  const t = strings.mods.bringIn;
  const done = rows.filter((r) => r.state === 'done').length;
  return (
    <>
      <div className={own.doneHead} data-bad={done === 0 || undefined}>
        <span className={own.doneMark}>
          <Icon name={done === 0 ? 'warn' : 'check'} size={20} />
        </span>
        <span className={own.who} role="status">
          <strong>{t.doneMany({ count: done, total: rows.length })}</strong>
          <span className={own.muted}>{t.doneManyLine}</span>
        </span>
      </div>
      <ul className={own.results}>
        {rows.map((row) => (
          <li key={row.found.key} data-bad={row.state !== 'done' || undefined}>
            <FoundTile row={row} size={32} />
            <span className={own.packName}>
              <strong>
                <bdi>{row.instance?.displayName ?? row.found.name}</bdi>
              </strong>
              {row.state === 'done' && row.instance !== null ? (
                <span className={own.small}>
                  <bdi>{gameLabel(row.instance)}</bdi>
                </span>
              ) : (
                <span className={own.warnLine}>
                  <Icon name="warn" size={14} />
                  <span>
                    {row.state === 'halt' ? t.halt : t.failed}
                    {row.error !== null && <>: {row.error}</>}
                  </span>
                </span>
              )}
            </span>
            {row.state === 'done' && row.instance !== null ? (
              onPlay !== undefined && (
                <Button
                  size="small"
                  variant="ghost"
                  onClick={() => {
                    if (row.instance !== null) onPlay(row.instance.id);
                  }}
                >
                  <Icon name="play" size={16} />
                  {t.play}
                </Button>
              )
            ) : (
              <Button
                size="small"
                onClick={() => {
                  onRetry(row.found.key);
                }}
              >
                <Icon name="refresh" size={16} />
                {t.retry}
              </Button>
            )}
          </li>
        ))}
      </ul>
    </>
  );
}
