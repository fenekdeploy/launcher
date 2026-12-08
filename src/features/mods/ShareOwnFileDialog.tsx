// "Share" for a file the player made: a mod (often made with an AI), a resource
// pack or shaders, with friends, by a link or with everyone in the catalog. Fenek fills
// the form from the file; the player may change the words and the picture (one found
// in the file, one picked or dropped). The catalog checks the file again and answers
// with its code, the catalog's own project for a file it has, or why it refused, which
// Fenek words with a line for the player's AI.
import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Dialog } from '../../components/Dialog';
import { Field } from '../../components/Field';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Tag } from '../../components/Tag';
import forms from '../../components/forms.module.css';
import type {
  InstanceSummary,
  ModsOwnFileDraft,
  ModsOwnFileShared,
  ModsOwnFileWho,
} from '../../lib/contracts';
import { useFileDrop } from '../../lib/fileDrop';
import { formatBytes, gameVersionName } from '../../lib/format';
import { describeIpcError, emailNotConfirmed, ipc } from '../../lib/ipc';
import { sharePageOf, shownShareCode } from '../../lib/siteLinks';
import { language, strings } from '../../lib/strings';
import { ConfirmEmail } from '../accounts/ConfirmEmail';
import { FenekAvatar } from '../friends/FenekChat';
import { FriendsPart, LinkPart } from '../friends/ShareWithFriends';
import { onPhone } from '../instances/onPhone';
import { refusalWords } from './ownFileWords';
import styles from './ShareOwnFileDialog.module.css';

/** The largest picture of the player's own (the catalog's limit). */
const MAX_PICTURE = 512 * 1024;
const PICTURE_TYPES: Record<string, string> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  webp: 'image/webp',
};

type Step =
  | { step: 'reading' }
  | { step: 'form'; draft: ModsOwnFileDraft }
  | { step: 'sending'; draft: ModsOwnFileDraft }
  | { step: 'answer'; draft: ModsOwnFileDraft; shared: ModsOwnFileShared }
  | { step: 'failed'; message: string }
  /** The catalog refused it: the account's email is not confirmed yet. */
  | { step: 'unconfirmed'; draft: ModsOwnFileDraft; message: string };

export function ShareOwnFileDialog({
  instance,
  path,
  onClose,
  onOpenProject,
}: {
  instance: InstanceSummary;
  /** `<folder>/<file name>` in the installation. */
  path: string;
  onClose: () => void;
  onOpenProject: (projectId: string) => void;
}) {
  const t = strings.mods.ownShare;
  const [step, setStep] = useState<Step>({ step: 'reading' });

  useEffect(() => {
    let live = true;
    ipc
      .modsOwnFileDraft(instance.id, path)
      .then((draft) => {
        if (live) setStep({ step: 'form', draft });
      })
      .catch((e: unknown) => {
        if (live) setStep({ step: 'failed', message: describeIpcError(e) });
      });
    return () => {
      live = false;
    };
  }, [instance.id, path]);

  const kind = step.step === 'reading' || step.step === 'failed' ? 'mod' : step.draft.kind;
  const title =
    kind === 'mod' ? t.titleMod : kind === 'resourcepack' ? t.titleResourcepack : t.titleShader;

  if (step.step === 'answer' && step.shared.outcome === 'shared') {
    return (
      <Done
        draft={step.draft}
        code={step.shared.code}
        checking={step.shared.checking}
        instance={instance}
        onClose={onClose}
      />
    );
  }
  return (
    <Dialog title={title} onClose={onClose} sheet>
      <div className={styles.body}>
        {step.step === 'reading' && (
          <p className={styles.fenekLine} role="status">
            <FenekAvatar size={20} />
            <span>{t.reading}</span>
          </p>
        )}
        {step.step === 'failed' && <Notice tone="warning">{step.message}</Notice>}
        {step.step === 'unconfirmed' && (
          <>
            <ConfirmEmail
              text={step.message}
              onConfirmed={() => {
                setStep({ step: 'form', draft: step.draft });
              }}
            />
          </>
        )}
        {(step.step === 'form' || step.step === 'sending') && (
          <Form
            draft={step.draft}
            instance={instance}
            sending={step.step === 'sending'}
            onCancel={onClose}
            onSend={(form) => {
              const draft = step.draft;
              setStep({ step: 'sending', draft });
              ipc
                .modsOwnFileShare({ instanceId: instance.id, path, form })
                .then((shared) => {
                  setStep({ step: 'answer', draft: { ...draft, title: form.title }, shared });
                })
                .catch((e: unknown) => {
                  const message = describeIpcError(e);
                  setStep(
                    emailNotConfirmed(e)
                      ? { step: 'unconfirmed', draft, message }
                      : { step: 'failed', message },
                  );
                });
            }}
          />
        )}
        {step.step === 'answer' && step.shared.outcome === 'inCatalog' && (
          <InCatalog
            shared={step.shared}
            onOpen={() => {
              if (step.shared.outcome === 'inCatalog') onOpenProject(step.shared.projectId);
              onClose();
            }}
          />
        )}
        {step.step === 'answer' && step.shared.outcome === 'refused' && (
          <Refused
            draft={step.draft}
            instance={instance}
            code={step.shared.code}
            paths={step.shared.paths}
            onClose={onClose}
          />
        )}
      </div>
    </Dialog>
  );
}

function facts(draft: ModsOwnFileDraft, instance: InstanceSummary): string {
  const t = strings.mods.ownShare;
  const kind =
    draft.kind === 'mod'
      ? t.kindMod
      : draft.kind === 'resourcepack'
        ? t.kindResourcepack
        : t.kindShader;
  const loader =
    draft.kind === 'mod' && instance.loader !== null
      ? (strings.loaders.names as Record<string, string>)[instance.loader.kind]
      : undefined;
  return [
    kind,
    strings.loaders.game({ version: gameVersionName(instance.versionId) }),
    loader,
    formatBytes(draft.size),
  ]
    .filter((x): x is string => x !== undefined && x !== '')
    .join(' · ');
}

function Picture({ src, className }: { src: string | null; className: string | undefined }) {
  return src === null ? (
    <span className={className} aria-hidden="true">
      <Icon name="image" size={24} />
    </span>
  ) : (
    <img src={src} alt="" className={className} />
  );
}

function Form({
  draft,
  instance,
  sending,
  onCancel,
  onSend,
}: {
  draft: ModsOwnFileDraft;
  instance: InstanceSummary;
  sending: boolean;
  onCancel: () => void;
  onSend: (form: {
    title: string;
    summary: string;
    who: ModsOwnFileWho;
    picture: string | null;
  }) => void;
}) {
  const t = strings.mods.ownShare;
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState(draft.title);
  const [summary, setSummary] = useState(draft.summary);
  const [picture, setPicture] = useState<string | null>(draft.pictures[0] ?? null);
  const [mine, setMine] = useState<string | null>(null);
  const [who, setWho] = useState<ModsOwnFileWho>('friends');
  const choices: { value: ModsOwnFileWho; title: string; tip: string }[] = [
    { value: 'friends', title: t.friends, tip: t.friendsTip },
    { value: 'link', title: t.link, tip: t.linkTip },
    { value: 'all', title: t.all, tip: t.allTip },
  ];
  return (
    <form
      className={styles.body}
      onSubmit={(event) => {
        event.preventDefault();
        onSend({ title: name, summary, who, picture });
      }}
    >
      {editing ? (
        <>
          <PicturePicker
            found={draft.pictures}
            picked={picture}
            mine={mine}
            onPick={setPicture}
            onMine={(src) => {
              setMine(src);
              setPicture(src);
            }}
            onRemoveMine={() => {
              setMine(null);
              setPicture(draft.pictures[0] ?? null);
            }}
          />
          <Field label={t.nameLabel}>
            {(props) => (
              <input
                {...props}
                className={forms.input}
                maxLength={80}
                dir="auto"
                required
                value={name}
                onChange={(e) => {
                  setName(e.target.value);
                }}
              />
            )}
          </Field>
          <Field label={t.summaryLabel}>
            {(props) => (
              <textarea
                {...props}
                className={forms.input}
                rows={2}
                maxLength={300}
                dir="auto"
                value={summary}
                onChange={(e) => {
                  setSummary(e.target.value);
                }}
              />
            )}
          </Field>
          <p className={styles.undoLine}>
            <Button
              size="small"
              variant="ghost"
              onClick={() => {
                setName(draft.title);
                setSummary(draft.summary);
                setPicture(draft.pictures[0] ?? null);
                setMine(null);
                setEditing(false);
              }}
            >
              <FenekAvatar size={20} />
              {t.undo}
            </Button>
          </p>
        </>
      ) : (
        <>
          <div className={styles.card}>
            <Picture src={picture} className={styles.icon} />
            <div className={styles.cardText}>
              <p className={styles.name}>
                <bdi>{name}</bdi>
              </p>
              <p className={styles.muted}>{facts(draft, instance)}</p>
              {summary !== '' && <p className={styles.line}>{summary}</p>}
            </div>
          </div>
          <p className={styles.fenekLine}>
            <FenekAvatar size={20} />
            <span>{t.fenek}</span>
            <Button
              size="small"
              variant="ghost"
              aria-label={t.edit}
              title={t.edit}
              onClick={() => {
                setEditing(true);
              }}
            >
              <Icon name="edit" size={16} />
            </Button>
          </p>
        </>
      )}
      <fieldset className={forms.choices} disabled={sending}>
        <legend>{t.who}</legend>
        {choices.map((c) => (
          <Choice
            key={c.value}
            type="radio"
            name="who"
            title={c.title}
            tip={c.tip}
            checked={who === c.value}
            onChange={() => {
              setWho(c.value);
            }}
          />
        ))}
      </fieldset>
      <div className={forms.actions}>
        <Button type="submit" variant="primary" disabled={sending || name.trim().length < 2}>
          <Icon name="share" size={16} />
          {sending ? t.sharing : t.share}
        </Button>
        <Button onClick={onCancel} disabled={sending}>
          {t.cancel}
        </Button>
      </div>
    </form>
  );
}

/**
 * The picture: one Fenek found in the file, or the player's own, picked or dropped on
 * the block. The block lights up while a picture is dragged over it.
 */
function PicturePicker({
  found,
  picked,
  mine,
  onPick,
  onMine,
  onRemoveMine,
}: {
  found: string[];
  picked: string | null;
  mine: string | null;
  onPick: (src: string) => void;
  onMine: (src: string) => void;
  onRemoveMine: () => void;
}) {
  const t = strings.mods.ownShare;
  const block = useRef<HTMLDivElement>(null);
  const [bad, setBad] = useState(false);
  const phone = onPhone();
  const over = useFileDrop(block, {
    enabled: !phone,
    accepts: (carried) => carried.items === 1 && carried.folders === 0,
    onDrop: () => {
      void ipc
        .droppedFiles(MAX_PICTURE, 0)
        .then((files) => {
          const file = files[0];
          const extension = /\.([a-z0-9]+)$/i.exec(file?.name ?? '')?.[1]?.toLowerCase() ?? '';
          const type = PICTURE_TYPES[extension];
          if (file?.data == null || file.tail || type === undefined) {
            setBad(true);
            return;
          }
          setBad(false);
          onMine(`data:${type};base64,${file.data}`);
        })
        .catch(() => {
          setBad(true);
        });
    },
  });
  const dragging = over !== null;
  const shown = found.slice(0, mine === null ? 4 : 3);
  return (
    <div className={styles.pickerWrap}>
      <div ref={block} className={styles.picker} data-drag={dragging ? '' : undefined}>
        <span className={styles.current}>
          <Picture src={picked} className={styles.currentPicture} />
        </span>
        <div className={styles.side}>
          <p className={styles.pickHead}>
            <span>{t.picture}</span>
            <HelpTip label={t.picture}>{t.pictureTip}</HelpTip>
          </p>
          <div className={styles.thumbs} role="radiogroup" aria-label={t.picture}>
            {mine !== null && (
              <span className={styles.thumbWrap}>
                <button
                  type="button"
                  role="radio"
                  aria-checked={picked === mine}
                  aria-label={t.pictureOwn}
                  className={styles.thumb}
                  onClick={() => {
                    onPick(mine);
                  }}
                >
                  <img src={mine} alt="" />
                </button>
                <button
                  type="button"
                  className={styles.thumbRemove}
                  aria-label={t.pictureRemove}
                  title={t.pictureRemove}
                  onClick={onRemoveMine}
                >
                  <Icon name="x" size={12} />
                </button>
              </span>
            )}
            {shown.map((src, i) => (
              <button
                key={src}
                type="button"
                role="radio"
                aria-checked={picked === src}
                aria-label={`${t.picture} ${String(i + 1)}`}
                className={styles.thumb}
                onClick={() => {
                  onPick(src);
                }}
              >
                <img src={src} alt="" />
              </button>
            ))}
            <button
              type="button"
              className={styles.addThumb}
              aria-label={t.pictureOwn}
              title={t.pictureOwn}
              onClick={() => {
                void ipc
                  .modsPublishIcon(t.pictureOwn)
                  .then((icon) => {
                    if (icon === null) return;
                    setBad(false);
                    onMine(icon.preview);
                  })
                  .catch(() => {
                    setBad(true);
                  });
              }}
            >
              <Icon name="upload" size={18} />
            </button>
          </div>
          {dragging ? (
            <p className={styles.dropNote}>
              <Icon name="upload" size={16} />
              {t.pictureDrop}
            </p>
          ) : (
            <p className={styles.pickNote}>{phone ? t.pictureFoundPhone : t.pictureFound}</p>
          )}
        </div>
      </div>
      {bad && <Notice tone="warning">{t.pictureBad}</Notice>}
    </div>
  );
}

/** The last step: who it goes to. */
function Done({
  draft,
  code,
  checking,
  instance,
  onClose,
}: {
  draft: ModsOwnFileDraft;
  code: string;
  checking: boolean;
  instance: InstanceSummary;
  onClose: () => void;
}) {
  const t = strings.mods.ownShare;
  const plain = code.replace(/-/g, '');
  const url = sharePageOf(plain, language());
  const words = {
    ...strings.servers.share,
    title: t.inviteTitle,
    lead: t.inviteLead,
    noFriends: t.inviteNoFriends,
    noLauncherHint: t.inviteNoLauncherHint,
  };
  return (
    <Dialog title={draft.kind === 'mod' ? t.doneMod : t.doneOther} onClose={onClose} sheet>
      <div className={styles.body}>
        <div className={styles.card}>
          <span className={styles.icon} aria-hidden="true">
            <Icon name="check" size={24} />
          </span>
          <div className={styles.cardText}>
            <p className={styles.name}>
              <bdi>{draft.title}</bdi>
              {checking && (
                <span className={styles.tagTip}>
                  <Tag>{t.checking}</Tag>
                  <HelpTip label={t.checking}>{t.checkingTip}</HelpTip>
                </span>
              )}
            </p>
            <p className={styles.muted}>
              {facts(draft, instance)} · <span dir="ltr">{shownShareCode(plain)}</span>
            </p>
          </div>
        </div>
        <FriendsPart
          share={{
            send: (room) => ipc.friendsSendPack(room, plain),
            url,
            name: draft.title,
            detail: '',
            detailLtr: false,
            icon: null,
            words,
          }}
        />
        <LinkPart url={url} words={words} />
      </div>
    </Dialog>
  );
}

function InCatalog({ shared, onOpen }: { shared: { title: string }; onOpen: () => void }) {
  const t = strings.mods.ownShare;
  return (
    <>
      <Notice tone="info">
        <strong>{t.sameTitle}</strong>
        <br />
        {t.same({ title: shared.title })}
      </Notice>
      <div className={forms.actions}>
        <Button variant="primary" onClick={onOpen}>
          {t.openCatalog}
        </Button>
      </div>
    </>
  );
}

function Refused({
  draft,
  instance,
  code,
  paths,
  onClose,
}: {
  draft: ModsOwnFileDraft;
  instance: InstanceSummary;
  code: string;
  paths: string[];
  onClose: () => void;
}) {
  const t = strings.mods.ownShare;
  const { says, prompt } = refusalWords(code, paths, draft, instance);
  const [copied, setCopied] = useState(false);
  return (
    <>
      <div className={styles.fenekSays}>
        <FenekAvatar size={40} />
        <div className={styles.bubble}>
          <p>{says}</p>
          {prompt !== null && (
            <>
              <p className={styles.say}>{t.sayAi}</p>
              <div className={styles.prompt}>
                <p dir="auto">{prompt}</p>
                <Button
                  size="small"
                  variant="ghost"
                  onClick={() => {
                    void navigator.clipboard
                      .writeText(prompt)
                      .then(() => {
                        setCopied(true);
                      })
                      .catch(() => undefined);
                  }}
                >
                  <Icon name={copied ? 'check' : 'copy'} size={16} />
                  {copied ? t.copied : t.copy}
                </Button>
              </div>
            </>
          )}
        </div>
      </div>
      <div className={forms.actions}>
        <Button variant="primary" onClick={onClose}>
          {t.gotIt}
        </Button>
      </div>
    </>
  );
}
