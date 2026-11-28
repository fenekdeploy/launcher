import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Dialog } from '../../components/Dialog';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import {
  CATALOG_CATEGORIES,
  type BasedOn,
  CATALOG_LICENSE,
  type CatalogCategory,
  type SkinsProblem,
  WARDROBE_NAME_CHARS,
} from '../../lib/contracts';
import { ipc, skinsProblem } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { isCategory, sentProblemText } from './catalogEntries';
import { firstChars, wardrobeName } from './closet';
import styles from './Skins.module.css';

/** What is sent: a wardrobe item or set, by its id. */
export interface ToSend {
  from: 'item' | 'set';
  id: string;
  /** Its name in the wardrobe, to start the catalog's from. */
  name: string;
  /** A remix's base: the catalog names both authors. */
  basedOn: BasedOn | null;
}

interface Props {
  what: ToSend;
  onSent: () => void;
  onClose: () => void;
}

/**
 * Sends a wardrobe skin, cape or set to the catalog: a name, a style, the
 * author's nick or none, and the licence the author gives, which must be ticked.
 * The moderators look at it before anyone else sees it.
 */
export function SendToCatalog({ what, onSent, onClose }: Props) {
  const c = strings.accounts.skins.catalog;
  const t = c.send;
  const [text, setText] = useState(what.name);
  const [category, setCategory] = useState<CatalogCategory>('simple');
  const [byNick, setByNick] = useState(true);
  const [licensed, setLicensed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<SkinsProblem | null>(null);
  const leadId = useId();
  const styleId = useId();
  const title = wardrobeName(text);
  const ready = title !== null && title !== '' && licensed;
  return (
    <Dialog title={t.title} onClose={onClose} describedBy={leadId} closable={!busy}>
      <form
        className={forms.form}
        onSubmit={(event) => {
          event.preventDefault();
          if (!ready || busy) return;
          setBusy(true);
          setProblem(null);
          ipc
            .skinsCatalogMine({
              action: 'send',
              from: what.from,
              id: what.id,
              title,
              category,
              byNick,
              license: CATALOG_LICENSE,
            })
            .then(onSent)
            .catch((e: unknown) => {
              setProblem(skinsProblem(e));
            })
            .finally(() => {
              setBusy(false);
            });
        }}
      >
        <p id={leadId} className={styles.hint}>
          {t.lead}
        </p>
        {what.basedOn !== null && (
          <p className={styles.hint} dir="auto">
            {t.remix({ title: what.basedOn.title })}
          </p>
        )}
        <Field label={t.name}>
          {(props) => (
            <input
              {...props}
              className={forms.input}
              value={text}
              dir="auto"
              autoComplete="off"
              spellCheck={false}
              aria-invalid={title === null || title === ''}
              onChange={(event) => {
                // Cut by characters, so a cut never splits one.
                setText(firstChars(event.target.value, WARDROBE_NAME_CHARS + 1));
              }}
            />
          )}
        </Field>
        {(title === null || title === '') && (
          <p className={styles.bad}>{strings.accounts.skins.problems.bad_name}</p>
        )}
        <div className={styles.sendStyle}>
          <label id={styleId} className={styles.label} htmlFor={`${styleId}-select`}>
            {t.style}
          </label>
          <select
            id={`${styleId}-select`}
            className={forms.select}
            value={category}
            onChange={(event) => {
              if (isCategory(event.target.value)) setCategory(event.target.value);
            }}
          >
            {CATALOG_CATEGORIES.map((item) => (
              <option key={item} value={item}>
                {c.categories[item]}
              </option>
            ))}
          </select>
        </div>
        <Choice
          type="checkbox"
          checked={byNick}
          title={t.byNick}
          tip={t.byNickHint}
          onChange={(event) => {
            setByNick(event.target.checked);
          }}
        />
        <Choice
          type="checkbox"
          checked={licensed}
          required
          title={what.basedOn === null ? t.license : t.licenseRemix}
          tip={t.licenseHint}
          onChange={(event) => {
            setLicensed(event.target.checked);
          }}
        />
        {problem !== null && <Notice tone="warning">{sentProblemText(problem, 'send')}</Notice>}
        <div className={forms.actions}>
          <Button
            type="submit"
            variant="primary"
            disabled={!ready}
            aria-disabled={busy || undefined}
          >
            {t.send}
          </Button>
          <Button disabled={busy} onClick={onClose}>
            {strings.accounts.skins.cancel}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
