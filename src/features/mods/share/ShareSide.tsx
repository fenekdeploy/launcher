// The right side of the Share screen: the catalog card as others will
// see it, filled in by Fenek, with the pencil that edits it, and who sees it
// with the one button. A pack and a single file share it.
import type { ReactNode } from 'react';
import { Button } from '../../../components/Button';
import { Choice } from '../../../components/Choice';
import { Field } from '../../../components/Field';
import { HelpTip } from '../../../components/HelpTip';
import { Icon, type IconName } from '../../../components/Icon';
import forms from '../../../components/forms.module.css';
import type { LauncherAccountView, ModsOwnFileWho } from '../../../lib/contracts';
import { strings } from '../../../lib/strings';
import { LauncherSignIn } from '../../accounts/LauncherSignIn';
import { FenekAvatar } from '../../friends/FenekAvatar';
import { avatarTone, initial } from '../../feed/mosaic';
import catalog from '../Catalog.module.css';
import { PicturePicker } from './PicturePicker';
import shareStyles from './ShareFile.module.css';
import s from './SharePage.module.css';
import { NO_EDITS, type Edits } from './edits';

const TONES = [catalog.tone0, catalog.tone1, catalog.tone2, catalog.tone3, catalog.tone4];

/** A name's first letter on a color of its own, as the catalog shows a project without a picture. */
export function Letter({ name, className }: { name: string; className: string | undefined }) {
  return (
    <span
      className={[className, catalog.letter, TONES[avatarTone(name)]].join(' ')}
      aria-hidden="true"
    >
      {initial(name)}
    </span>
  );
}

/** The catalog card as others will see it, and the pencil that edits it. */
export function PreviewCard({
  edits,
  setEdits,
  editing,
  setEditing,
  found,
  picture,
  title,
  summary,
  body,
  changed,
  nick,
  facts,
  working,
}: {
  edits: Edits;
  setEdits: (change: (now: Edits) => Edits) => void;
  editing: boolean;
  setEditing: (on: boolean) => void;
  /** Pictures Fenek found, the best first. */
  found: string[];
  picture: string | null;
  title: string;
  summary: string;
  /** The page's longer text; `null` when this kind has none. */
  body: string | null;
  changed: boolean;
  nick: string | null;
  /** The grey line under the summary: game, loader, version. */
  facts: string;
  working: boolean;
}) {
  const t = strings.mods.sharePack;
  return (
    <div className={s.card}>
      {editing ? (
        <div className={s.editGrid}>
          <PicturePicker
            found={found}
            picked={picture}
            mine={edits.mine}
            onPick={(src) => {
              setEdits((now) => ({ ...now, picture: src }));
            }}
            onMine={(src) => {
              setEdits((now) => ({ ...now, mine: src, picture: src }));
            }}
            onRemoveMine={() => {
              setEdits((now) => ({ ...now, mine: null, picture: null }));
            }}
          />
          <Field label={t.name}>
            {(props) => (
              <input
                {...props}
                className={forms.input}
                value={title}
                maxLength={80}
                onChange={(e) => {
                  setEdits((now) => ({ ...now, title: e.target.value }));
                }}
              />
            )}
          </Field>
          <Field label={t.summary}>
            {(props) => (
              <textarea
                {...props}
                className={forms.input}
                value={summary}
                maxLength={300}
                rows={2}
                onChange={(e) => {
                  setEdits((now) => ({ ...now, summary: e.target.value }));
                }}
              />
            )}
          </Field>
          {body !== null && (
            <Field label={t.body}>
              {(props) => (
                <textarea
                  {...props}
                  className={forms.input}
                  value={body}
                  maxLength={65536}
                  rows={5}
                  onChange={(e) => {
                    setEdits((now) => ({ ...now, body: e.target.value }));
                  }}
                />
              )}
            </Field>
          )}
          <div className={forms.actions}>
            <Button
              variant="primary"
              size="small"
              onClick={() => {
                setEditing(false);
              }}
            >
              {t.doneEditing}
            </Button>
            {changed && (
              <Button
                size="small"
                variant="ghost"
                onClick={() => {
                  setEdits(() => NO_EDITS);
                }}
              >
                <FenekAvatar size={20} />
                {t.undo}
              </Button>
            )}
          </div>
        </div>
      ) : (
        <>
          <p className={s.subHead}>{t.preview}</p>
          <article className={[catalog.tile, s.previewTile].join(' ')}>
            <div className={catalog.tileHead}>
              {picture !== null ? (
                <img className={catalog.tileIcon} src={picture} alt="" />
              ) : (
                <Letter className={catalog.tileIcon} name={title} />
              )}
              <h4 className={catalog.tileTitle}>
                <bdi>{title}</bdi>
              </h4>
              {nick !== null && (
                <span className={catalog.author}>
                  <bdi>{nick}</bdi>
                </span>
              )}
            </div>
            <p className={catalog.summary}>{summary}</p>
            <p className={s.muted}>{facts}</p>
          </article>
          <p className={shareStyles.fenekLine}>
            <FenekAvatar size={20} />
            <span>{changed ? t.edited : t.fenek}</span>
            <Button
              size="small"
              variant="ghost"
              aria-label={t.edit}
              title={t.edit}
              disabled={working}
              onClick={() => {
                setEditing(true);
              }}
            >
              <Icon name="edit" size={16} />
            </Button>
          </p>
        </>
      )}
    </div>
  );
}

/** Who sees it, what the catalog answered, and the one button. */
export function WhoCard({
  fixed = null,
  chosen,
  onWho,
  working,
  nick,
  account,
  go,
  children,
}: {
  chosen: ModsOwnFileWho;
  onWho: (who: ModsOwnFileWho) => void;
  working: boolean;
  nick: string | null;
  account: LauncherAccountView;
  go: { label: string; icon: IconName; disabled: boolean; onClick: () => void };
  /** A co-author's update: the owner chose who gets it, so only the new
   * version's number shows. */
  fixed?: string | null;
  /** Notes, progress and refusals, between the choice and the button. */
  children?: ReactNode;
}) {
  const t = strings.mods.sharePack;
  return (
    <div className={s.card}>
      {fixed !== null ? (
        <p className={s.fixed}>
          <span className={s.muted}>{strings.mods.packAuthor.newVersion}</span>
          <bdi dir="ltr">{fixed}</bdi>
          <HelpTip>{strings.mods.packAuthor.whoFixed}</HelpTip>
        </p>
      ) : (
        <fieldset className={forms.choices} disabled={working}>
          <legend>{t.who}</legend>
          {(
            [
              ['friends', t.friends, t.friendsTip],
              ['link', t.link, t.linkTip],
              ['all', t.all, t.allTip],
            ] as const
          ).map(([value, label, tip]) => (
            <Choice
              key={value}
              type="radio"
              name="share-who"
              title={label}
              tip={tip}
              checked={chosen === value}
              onChange={() => {
                onWho(value);
              }}
            />
          ))}
        </fieldset>
      )}
      {children}
      {nick === null ? (
        <LauncherSignIn account={account} signInLabel={t.signInToShare} />
      ) : (
        <Button
          variant="primary"
          size="large"
          className={s.go}
          disabled={go.disabled}
          onClick={go.onClick}
        >
          <Icon name={go.icon} size={18} />
          {go.label}
        </Button>
      )}
    </div>
  );
}
