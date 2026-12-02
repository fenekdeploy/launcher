import { Button } from '../../../components/Button';
import { Fact, Facts } from '../../../components/Facts';
import { Icon } from '../../../components/Icon';
import { StateDot } from '../../../components/StateDot';
import { Tag } from '../../../components/Tag';
import { languageName } from '../../../lib/languageName';
import { numberLocale, strings } from '../../../lib/strings';
import { ServerIcon } from '../ServerIcon';
import type { Fields, PreviewServer } from './monitor';
import styles from './Monitor.module.css';

const m = strings.monitor;
const a = strings.monitor.add;
const s = strings.feed.serverAd;

const count = (value: number) => new Intl.NumberFormat(numberLocale()).format(value);

/** How players will see the server, filled as the owner types. */
export function Preview({
  label,
  server,
  fields,
  named,
  note,
}: {
  label: string;
  server: PreviewServer;
  fields: Fields;
  /** The name and text are written: the skeleton goes. */
  named: boolean;
  note?: string | undefined;
}) {
  const name = fields.name.trim();
  const text = fields.text.trim();
  const versions =
    fields.from === fields.to || fields.from === ''
      ? fields.to
      : a.versionRange({ from: fields.from, to: fields.to });
  return (
    <aside className={styles.preview} aria-label={label}>
      <p className={styles.previewLabel}>
        <Icon name="eye" size={16} />
        {label}
      </p>
      <div className={styles.previewCard}>
        {server.banner !== null && (
          <img className={styles.previewBanner} src={server.banner} alt="" />
        )}
        <div className={styles.previewHead}>
          <ServerIcon name={name === '' ? server.address : name} icon={server.icon} size="large" />
          <div className={styles.previewTitle}>
            {named && name !== '' ? (
              <bdi className={styles.name}>{name}</bdi>
            ) : (
              <span className={styles.skeleton} data-size="title" />
            )}
            <span className={styles.address} dir="ltr">
              {server.address === '' ? 'play.example.net' : server.address}
            </span>
          </div>
          {server.up === true ? (
            <StateDot
              tone="success"
              label={a.onlineOf({
                online: count(server.online ?? 0),
                max: count(server.max ?? 0),
              })}
            />
          ) : server.up === false ? (
            <StateDot tone="neutral" label={m.down} />
          ) : null}
        </div>
        {named && text !== '' ? (
          <p className={styles.previewText} dir="auto">
            {text}
          </p>
        ) : (
          <div className={styles.skeletonLines} aria-hidden="true">
            <span className={styles.skeleton} />
            <span className={styles.skeleton} data-size="short" />
          </div>
        )}
        {fields.tags.length > 0 && (
          <span className={styles.chips}>
            {fields.tags.map((tag) => (
              <Tag key={tag} tone="neutral">
                {s.tags[tag]}
              </Tag>
            ))}
          </span>
        )}
        <Facts>
          {versions !== '' && (
            <Fact term={m.versions} dir="ltr">
              {versions}
            </Fact>
          )}
          {server.licensed !== null && (
            <Fact term={m.license}>{server.licensed ? m.licenseNeeded : a.licenseNot}</Fact>
          )}
          {fields.langs.length > 0 && (
            <Fact term={m.lang}>{fields.langs.map(languageName).join(', ')}</Fact>
          )}
          {fields.modded && <Fact term={a.modsTerm}>{m.modded}</Fact>}
        </Facts>
        <Button variant="primary" className={styles.wide} aria-disabled="true" tabIndex={-1}>
          <Icon name="play" size={16} />
          {a.play}
        </Button>
      </div>
      {note !== undefined && <p className={styles.previewNote}>{note}</p>}
    </aside>
  );
}
