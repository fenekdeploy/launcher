import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { OwnTheme } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { decodeTheme, encodeTheme, type SharedTheme } from './code';
import { MiniTheme } from './Preview';
import { ownLook } from './palette';
import styles from './Themes.module.css';

const t = strings.themes;

/** The longest text the paste field keeps: a code is at most 600 characters, more
 * is told as too long rather than cut. */
const PASTE_MAX = 2000;

/** A theme as a code, to send to a friend. */
export function ShareDialog({ theme, onClose }: { theme: OwnTheme; onClose: () => void }) {
  const textId = useId();
  const code = encodeTheme(theme);
  const [copied, setCopied] = useState<'no' | 'yes' | 'failed'>('no');
  const field = useRef<HTMLTextAreaElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(
    () => () => {
      clearTimeout(timer.current);
    },
    [],
  );
  return (
    <Dialog title={t.shareTitle({ name: theme.name })} describedBy={textId} onClose={onClose}>
      <p id={textId}>{t.shareText}</p>
      <textarea
        ref={field}
        className={[forms.input, styles.code].join(' ')}
        value={code}
        readOnly
        rows={4}
        dir="ltr"
        spellCheck={false}
        aria-label={t.codeLabel}
        onFocus={(event) => {
          event.currentTarget.select();
        }}
      />
      {copied === 'failed' && <Notice tone="warning">{t.copyFailed}</Notice>}
      <div className={dialog.actions}>
        <Button
          variant="primary"
          size="small"
          onClick={() => {
            void navigator.clipboard
              .writeText(code)
              .then(
                () => {
                  setCopied('yes');
                },
                () => {
                  setCopied('failed');
                  field.current?.focus();
                },
              )
              .finally(() => {
                clearTimeout(timer.current);
                timer.current = setTimeout(() => {
                  setCopied((now) => (now === 'yes' ? 'no' : now));
                }, 2000);
              });
          }}
        >
          <Icon name={copied === 'yes' ? 'check' : 'copy'} size={16} />
          {copied === 'yes' ? t.copied : t.copyCode}
        </Button>
        <Button size="small" onClick={onClose}>
          {t.close}
        </Button>
      </div>
    </Dialog>
  );
}

/** A friend's code: what it holds is shown before it is added. */
export function PasteDialog({
  full,
  error,
  onAdd,
  onClose,
}: {
  full: boolean;
  error: string | null;
  onAdd: (theme: SharedTheme) => Promise<boolean>;
  onClose: () => void;
}) {
  const textId = useId();
  const problemId = useId();
  const [text, setText] = useState('');
  const read = text.trim() === '' ? null : decodeTheme(text);
  const theme = read !== null && 'theme' in read ? read.theme : null;
  const problem = read !== null && 'problem' in read ? t.problems[read.problem] : null;
  return (
    <Dialog title={t.pasteTitle} describedBy={textId} onClose={onClose} wide>
      <p id={textId}>{t.pasteText}</p>
      <textarea
        className={[forms.input, styles.code].join(' ')}
        value={text}
        rows={4}
        dir="ltr"
        spellCheck={false}
        autoComplete="off"
        placeholder="theme1:…"
        aria-label={t.codeLabel}
        aria-invalid={problem === null ? undefined : true}
        aria-describedby={problem === null ? undefined : problemId}
        onChange={(event) => {
          setText(event.currentTarget.value.slice(0, PASTE_MAX));
        }}
      />
      {problem !== null && (
        <p id={problemId} className={styles.problem}>
          {problem}
        </p>
      )}
      {theme !== null && (
        <div className={styles.found}>
          <div className={styles.foundMinis}>
            <MiniTheme
              look={ownLook({ ...theme, id: 'x' }, false)}
              dark={false}
              corners={theme.corners}
            />
            <MiniTheme look={ownLook({ ...theme, id: 'x' }, true)} dark corners={theme.corners} />
          </div>
          <div className={styles.foundText}>
            <bdi className={styles.foundName}>{theme.name}</bdi>
            <span className={styles.hint}>{t.foundAbout({ base: t.presets[theme.base] })}</span>
          </div>
        </div>
      )}
      {full && <Notice tone="warning">{t.full({ max: 30 })}</Notice>}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={dialog.actions}>
        <Button
          variant="primary"
          size="small"
          disabled={theme === null || full}
          onClick={() => {
            if (theme !== null) void onAdd(theme);
          }}
        >
          {t.add}
        </Button>
        <Button size="small" onClick={onClose}>
          {t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}
