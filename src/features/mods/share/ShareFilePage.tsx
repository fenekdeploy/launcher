// "Share" for a file the player made or a world of theirs, on
// the same screen as a pack: what Fenek found and the screenshots for its page
// on the left, the catalog card and who gets it on the right. Fenek fills the
// card from the file; the player may change the words and the picture. The
// catalog checks the file again and answers with its code, the catalog's own
// project for a file it has, or why it refused, which Fenek words with a line
// for the player's AI. A world goes as a map, without its players' data.
import { useEffect, useRef, useState } from 'react';
import { Button } from '../../../components/Button';
import { HelpTip } from '../../../components/HelpTip';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { Panel } from '../../../components/Panel';
import { Screen } from '../../../components/Screen';
import { Tag } from '../../../components/Tag';
import forms from '../../../components/forms.module.css';
import type {
  InstanceSummary,
  LauncherAccountView,
  ModsOwnFileDraft,
  ModsOwnFileShared,
  ModsOwnFileWho,
  Screenshot,
} from '../../../lib/contracts';
import { useFileDrop } from '../../../lib/fileDrop';
import { formatBytes, gameVersionName } from '../../../lib/format';
import { describeIpcError, emailNotConfirmed, ipc } from '../../../lib/ipc';
import { sharePageOf, shownShareCode } from '../../../lib/siteLinks';
import { language, strings } from '../../../lib/strings';
import heart from '../../achievements/icons/community.webp';
import { ConfirmEmail } from '../../accounts/ConfirmEmail';
import { FenekAvatar } from '../../friends/FenekAvatar';
import { FriendsPart, LinkPart } from '../../friends/ShareWithFriends';
import { galleryUrl } from '../../gallery/galleryUrl';
import { onPhone } from '../../instances/onPhone';
import catalog from '../Catalog.module.css';
import { refusalWords } from '../ownFileWords';
import { NO_EDITS, type Edits } from './edits';
import styles from './ShareFile.module.css';
import s from './SharePage.module.css';
import { PICTURE_TYPES } from './pictures';
import { PreviewCard, WhoCard } from './ShareSide';

/** Screenshots a share carries for its page (the catalog's limit). */
const MAX_SHOTS = 6;
/** A picked screenshot's bytes at most (the catalog's limit). */
const MAX_SHOT = 2 * 1024 * 1024;
/** The installation's screenshots offered, newest first. */
const OFFERED = 12;
/** Paths named in a list at most. */
const SHOWN = 10;

/** A screenshot of the page: one of the installation's, or a picture the player picked. */
type Shot = { kind: 'game'; shot: Screenshot } | { kind: 'mine'; src: string };

function shotKey(shot: Shot): string {
  return shot.kind === 'game' ? `screenshot:${shot.shot.file}` : shot.src;
}

type Step =
  | { step: 'reading' }
  | { step: 'form'; draft: ModsOwnFileDraft }
  | { step: 'failed'; message: string }
  | { step: 'answer'; draft: ModsOwnFileDraft; shared: ModsOwnFileShared };

function titleOf(kind: ModsOwnFileDraft['kind'] | null): string {
  const t = strings.mods.ownShare;
  switch (kind) {
    case 'world':
      return t.titleWorld;
    case 'resourcepack':
      return t.titleResourcepack;
    case 'shader':
      return t.titleShader;
    default:
      return t.titleMod;
  }
}

function kindName(kind: ModsOwnFileDraft['kind']): string {
  const t = strings.mods.ownShare;
  switch (kind) {
    case 'world':
      return t.kindWorld;
    case 'resourcepack':
      return t.kindResourcepack;
    case 'shader':
      return t.kindShader;
    default:
      return t.kindMod;
  }
}

function loaderOf(draft: ModsOwnFileDraft, instance: InstanceSummary): string | undefined {
  return draft.kind === 'mod' && instance.loader !== null
    ? (strings.loaders.names as Record<string, string>)[instance.loader.kind]
    : undefined;
}

/** The grey line under the card's words. */
function facts(draft: ModsOwnFileDraft, instance: InstanceSummary): string {
  return [
    kindName(draft.kind),
    strings.loaders.game({ version: gameVersionName(instance.versionId) }),
    loaderOf(draft, instance),
    formatBytes(draft.size),
  ]
    .filter((x): x is string => x !== undefined && x !== '')
    .join(' · ');
}

function Paths({ paths }: { paths: string[] }) {
  return (
    <ul className={s.paths}>
      {paths.slice(0, SHOWN).map((path) => (
        <li key={path}>
          <bdi dir="ltr">{path}</bdi>
        </li>
      ))}
      {paths.length > SHOWN && (
        <li>{strings.mods.project.andMore({ count: paths.length - SHOWN })}</li>
      )}
    </ul>
  );
}

export function ShareFilePage({
  instance,
  path,
  nick,
  account,
  back,
  onBack,
  onOpenProject,
}: {
  instance: InstanceSummary;
  /** `<folder>/<file name>` in the installation, or `saves/<world>` for a map. */
  path: string;
  /** The player's launcher nick, the author on the card. */
  nick: string | null;
  /** The launcher account: signed out, the screen asks to sign in in place of the button. */
  account: LauncherAccountView;
  /** The words of the way back: the screen it was opened from. */
  back: string;
  onBack: () => void;
  onOpenProject: (projectId: string) => void;
}) {
  const t = strings.mods.ownShare;
  const [step, setStep] = useState<Step>({ step: 'reading' });
  const [edits, setEdits] = useState<Edits>(NO_EDITS);
  const [editing, setEditing] = useState(false);
  const [who, setWho] = useState<ModsOwnFileWho>('friends');
  const [offered, setOffered] = useState<Shot[]>([]);
  const [picked, setPicked] = useState<string[]>([]);
  const [shotBad, setShotBad] = useState(false);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<string | null>(null);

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
    ipc
      .listScreenshots()
      .then((gallery) => {
        if (!live) return;
        const mine = gallery.installations.find((i) => i.instanceId === instance.id);
        // Pictures the player already added from disk stay first.
        setOffered((now) => [
          ...now.filter((o) => o.kind === 'mine'),
          ...(mine?.screenshots ?? [])
            .slice(0, OFFERED)
            .map((shot) => ({ kind: 'game' as const, shot })),
        ]);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [instance.id, path]);

  const draft = step.step === 'form' || step.step === 'answer' ? step.draft : null;
  const title = edits.title ?? draft?.title ?? '';
  const summary = edits.summary ?? draft?.summary ?? '';
  const found = draft?.pictures ?? [];
  const picture = edits.picture ?? edits.mine ?? found[0] ?? null;
  const changed = edits.title !== null || edits.summary !== null;

  const addMine = (src: string) => {
    setShotBad(false);
    setOffered((now) =>
      now.some((o) => o.kind === 'mine' && o.src === src) ? now : [{ kind: 'mine', src }, ...now],
    );
    setPicked((now) => (now.length < MAX_SHOTS && !now.includes(src) ? [...now, src] : now));
  };

  const send = () => {
    if (draft === null) return;
    setSending(true);
    setError(null);
    setConfirm(null);
    ipc
      .modsOwnFileShare({
        instanceId: instance.id,
        path,
        form: { title, summary, who, picture, shots: picked },
      })
      .then((shared) => {
        // The draft stays Fenek's, so "Undo" still brings back its words.
        setStep({ step: 'answer', draft, shared });
      })
      .catch((e: unknown) => {
        if (emailNotConfirmed(e)) setConfirm(describeIpcError(e));
        else setError(describeIpcError(e));
      })
      .finally(() => {
        setSending(false);
      });
  };

  const backButton = (
    <button type="button" className={s.back} onClick={onBack} disabled={sending}>
      <Icon name="back" size={18} className={catalog.mirror} />
      {back}
    </button>
  );
  const screenTitle = titleOf(draft?.kind ?? null);

  if (step.step === 'answer' && step.shared.outcome === 'shared') {
    return (
      <Screen title={screenTitle} top={backButton} onBack={onBack}>
        <Done
          draft={{ ...step.draft, title }}
          code={step.shared.code}
          checking={step.shared.checking}
          instance={instance}
          onBack={onBack}
        />
      </Screen>
    );
  }

  const refused = step.step === 'answer' && step.shared.outcome === 'refused' ? step.shared : null;
  const inCatalog =
    step.step === 'answer' && step.shared.outcome === 'inCatalog' ? step.shared : null;

  return (
    <Screen title={screenTitle} top={backButton} onBack={sending ? () => false : onBack}>
      {step.step === 'reading' && (
        <p className={styles.fenekLine} role="status">
          <FenekAvatar size={20} />
          <span>{t.reading}</span>
        </p>
      )}
      {step.step === 'failed' && <Notice tone="warning">{step.message}</Notice>}
      {draft !== null && (
        <div className={s.studio}>
          <div className={s.what}>
            {draft.kind === 'world' ? (
              <WorldFound draft={draft} instance={instance} />
            ) : (
              <FileFound draft={draft} instance={instance} />
            )}
            <Shots
              instanceId={instance.id}
              offered={offered}
              picked={picked}
              disabled={sending}
              bad={shotBad}
              onToggle={(key) => {
                setPicked((now) =>
                  now.includes(key)
                    ? now.filter((k) => k !== key)
                    : now.length < MAX_SHOTS
                      ? [...now, key]
                      : now,
                );
              }}
              onMine={addMine}
              onBad={() => {
                setShotBad(true);
              }}
            />
          </div>
          <section className={s.result} aria-label={strings.mods.sharePack.preview}>
            <PreviewCard
              edits={edits}
              setEdits={setEdits}
              editing={editing}
              setEditing={setEditing}
              found={found}
              picture={picture}
              title={title}
              summary={summary}
              body={null}
              changed={changed}
              nick={nick}
              facts={facts(draft, instance)}
              working={sending}
            />
            <WhoCard
              chosen={who}
              onWho={setWho}
              working={sending}
              nick={nick}
              account={account}
              go={{
                label: t.share,
                icon: 'share',
                disabled: sending || editing || title.trim().length < 2,
                onClick: send,
              }}
            >
              {sending && (
                <p role="status" className={s.muted}>
                  {t.sharing}
                </p>
              )}
              {inCatalog !== null && (
                <InCatalog
                  shared={inCatalog}
                  onOpen={() => {
                    onOpenProject(inCatalog.projectId);
                  }}
                />
              )}
              {refused !== null && (
                <Refused
                  draft={draft}
                  instance={instance}
                  code={refused.code}
                  paths={refused.paths}
                />
              )}
              {error !== null && <Notice tone="danger">{error}</Notice>}
              {confirm !== null && <ConfirmEmail text={confirm} onConfirmed={send} />}
            </WhoCard>
          </section>
        </div>
      )}
    </Screen>
  );
}

/** What Fenek found in a mod or pack: its file and what it runs on. */
function FileFound({ draft, instance }: { draft: ModsOwnFileDraft; instance: InstanceSummary }) {
  const t = strings.mods.ownShare;
  const loader = loaderOf(draft, instance);
  return (
    <Panel title={t.found} level={3}>
      <dl className={s.facts}>
        <dt>{t.file}</dt>
        <dd>
          <bdi dir="ltr">{draft.fileName}</bdi> · {formatBytes(draft.size)}
        </dd>
        {loader !== undefined && (
          <>
            <dt>{t.loader}</dt>
            <dd>{loader}</dd>
          </>
        )}
        <dt>{t.game}</dt>
        <dd>Minecraft {gameVersionName(instance.versionId)}</dd>
      </dl>
    </Panel>
  );
}

/** A world shared as a map: its picture and facts, and what stays out of it. */
function WorldFound({ draft, instance }: { draft: ModsOwnFileDraft; instance: InstanceSummary }) {
  const t = strings.mods.ownShare;
  const p = strings.mods.sharePack;
  const icon = draft.pictures[0] ?? null;
  return (
    <Panel title={t.world} level={3}>
      <div className={s.worldHead}>
        {icon !== null ? (
          <img className={s.worldPicture} src={icon} alt="" />
        ) : (
          <span className={[s.worldPicture, s.worldBlank].join(' ')} aria-hidden="true">
            <Icon name="worlds" size={32} />
          </span>
        )}
        <dl className={s.facts}>
          <dt>{t.nameLabel}</dt>
          <dd>
            <bdi>{draft.title}</bdi>
          </dd>
          <dt>{t.game}</dt>
          <dd>Minecraft {gameVersionName(instance.versionId)}</dd>
          <dt>{t.size}</dt>
          <dd>{formatBytes(draft.size)}</dd>
        </dl>
      </div>
      <p className={s.leftOut}>
        <Icon name="minus" size={16} />
        {t.worldLeft}
        <HelpTip label={t.worldLeft}>{t.worldLeftTip}</HelpTip>
      </p>
      {draft.leftOut.length > 0 && (
        <p className={s.leftOut}>
          <Icon name="minus" size={16} />
          {p.leftOut({ count: draft.leftOut.length })}
          <HelpTip label={p.leftOut({ count: draft.leftOut.length })}>
            {t.mapLeftTip}
            <Paths paths={draft.leftOut} />
          </HelpTip>
        </p>
      )}
    </Panel>
  );
}

/**
 * The screenshots for the page: the installation's own and pictures the player
 * adds (picked, or dropped on the block); up to six ticked, the first the cover.
 */
function Shots({
  instanceId,
  offered,
  picked,
  disabled,
  bad,
  onToggle,
  onMine,
  onBad,
}: {
  instanceId: string;
  offered: Shot[];
  picked: string[];
  disabled: boolean;
  bad: boolean;
  onToggle: (key: string) => void;
  onMine: (src: string) => void;
  onBad: () => void;
}) {
  const t = strings.mods.ownShare;
  const block = useRef<HTMLDivElement>(null);
  const phone = onPhone();
  const over = useFileDrop(block, {
    enabled: !phone && !disabled,
    accepts: (carried) => carried.items === 1 && carried.folders === 0,
    onDrop: () => {
      void ipc
        .droppedFiles(MAX_SHOT, 0)
        .then((files) => {
          const file = files[0];
          const extension = /\.([a-z0-9]+)$/i.exec(file?.name ?? '')?.[1]?.toLowerCase() ?? '';
          const type = Object.hasOwn(PICTURE_TYPES, extension)
            ? PICTURE_TYPES[extension]
            : undefined;
          if (file?.data == null || file.tail || type === undefined) {
            onBad();
            return;
          }
          onMine(`data:${type};base64,${file.data}`);
        })
        .catch(onBad);
    },
  });
  return (
    <Panel
      title={t.shots}
      level={3}
      help={t.shotsTip}
      count={picked.length > 0 ? picked.length : undefined}
    >
      <div ref={block} className={s.shots} data-drag={over !== null ? '' : undefined}>
        {offered.map((shot) => {
          const key = shotKey(shot);
          const at = picked.indexOf(key);
          const src = shot.kind === 'game' ? galleryUrl('thumb', instanceId, shot.shot) : shot.src;
          return (
            <button
              key={key}
              type="button"
              role="checkbox"
              aria-checked={at >= 0}
              aria-label={shot.kind === 'game' ? shot.shot.file : t.pictureOwn}
              className={s.worldTile}
              disabled={disabled}
              onClick={() => {
                onToggle(key);
              }}
            >
              <img src={src} alt="" />
              {/* The order the page shows them in; the first is its cover. */}
              {at >= 0 && <span className={[s.tick, s.order].join(' ')}>{at + 1}</span>}
            </button>
          );
        })}
        <button
          type="button"
          className={s.addShot}
          disabled={disabled}
          onClick={() => {
            void ipc
              .modsPublishIcon(t.addShot, true)
              .then((picture) => {
                if (picture !== null) onMine(picture.preview);
              })
              .catch(onBad);
          }}
        >
          <Icon name="upload" size={20} />
          {t.addShot}
        </button>
      </div>
      {bad && <Notice tone="warning">{t.shotBad}</Notice>}
    </Panel>
  );
}

/** The last step: who it goes to. */
function Done({
  draft,
  code,
  checking,
  instance,
  onBack,
}: {
  draft: ModsOwnFileDraft;
  code: string;
  checking: boolean;
  instance: InstanceSummary;
  onBack: () => void;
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
    <div className={s.done}>
      <img src={heart} alt="" className={s.donePic} />
      <h3 className={s.doneTitle}>
        {draft.kind === 'mod' ? t.doneMod : draft.kind === 'world' ? t.doneMap : t.doneOther}
      </h3>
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
      <div className={forms.actions}>
        <Button variant="primary" onClick={onBack}>
          {strings.mods.sharePack.done}
        </Button>
      </div>
    </div>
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
}: {
  draft: ModsOwnFileDraft;
  instance: InstanceSummary;
  code: string;
  paths: string[];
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
    </>
  );
}
