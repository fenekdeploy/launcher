// "Share" for an installation: one full screen instead of the old publish and
// code windows. On the left, what goes (the catalog's files, the player's own mods that
// ride along, mod settings, ticked worlds, game settings, what is left out); on the
// right, the pack's card as others will see it, filled in by Fenek and changed with
// the pencil, who sees it and one button. Friends and a link get a code; everyone gets
// it in the catalog's lists.
import { useEffect, useMemo, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { HelpTip } from '../../../components/HelpTip';
import { Icon, type IconName } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { Panel } from '../../../components/Panel';
import { Screen } from '../../../components/Screen';
import { Segmented } from '../../../components/Segmented';
import { Switch } from '../../../components/Switch';
import { Tag } from '../../../components/Tag';
import fieldStyles from '../../../components/Field.module.css';
import forms from '../../../components/forms.module.css';
import { MoreMenu } from '../../../app/MoreMenu';
import type {
  ContentItem,
  GraphicsChoice,
  InstanceSummary,
  LauncherAccountView,
  ModsChanges,
  ModsOwnFileDraft,
  ModsOwnFileWho,
  ModsPublishCheck,
  ModsPublished,
  ModsShareLook,
  ModsVersion,
  SaveSummary,
} from '../../../lib/contracts';
import { formatBytes, gameVersionName } from '../../../lib/format';
import { backendNames } from '../../../lib/graphics';
import { describeIpcError, emailNotConfirmed, ipc, onModsProgress } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import heart from '../../achievements/icons/community.webp';
import { ConfirmEmail } from '../../accounts/ConfirmEmail';
import { FenekAvatar } from '../../friends/FenekAvatar';
import { onPhone } from '../../instances/onPhone';
import catalog from '../Catalog.module.css';
import { ExportDialog } from '../ExportDialog';
import { changesText } from '../changesText';
import { PackChanges } from '../PackChanges';
import { PackDialog } from '../PackDialog';
import { CodeCard, Members } from '../ShareCodeDialog';
import shareStyles from './ShareFile.module.css';
import { refusalWords } from '../ownFileWords';
import s from './SharePage.module.css';
import { NO_EDITS, type Edits } from './edits';
import { AuthorsPanel } from './ShareAuthors';
import { HistoryPage, HistoryPanel } from './ShareHistory';
import { useShareHistory } from './useShareHistory';
import { Letter, PreviewCard, WhoCard } from './ShareSide';

/** Paths named in a list at most; the rest are counted. */
const SHOWN = 10;
/** Pictures and names read from jars at most (the core reads 16). */
const LOOKS = 12;
/** Catalog mods named in Fenek's description. */
const NAMED = 5;
/** Icons in a row's stack. */
const STACK = 4;

const GROUPS: { folder: 'mods' | 'resourcepacks' | 'shaderpacks'; icon: IconName }[] = [
  { folder: 'mods', icon: 'mods' },
  { folder: 'resourcepacks', icon: 'palette' },
  { folder: 'shaderpacks', icon: 'sun' },
];

type Result =
  | { step: 'form' }
  | { step: 'done'; published: Extract<ModsPublished, { outcome: 'published' }> }
  | { step: 'refused'; refused: Extract<ModsPublished, { outcome: 'refused' }> }
  | { step: 'ownRefused'; refused: Extract<ModsPublished, { outcome: 'ownRefused' }> };

function listOf(names: string[]): string {
  try {
    return new Intl.ListFormat(document.documentElement.lang || undefined, {
      type: 'conjunction',
    }).format(names);
  } catch {
    return names.join(', ');
  }
}

function plainTitle(item: ContentItem | undefined, path: string): string {
  if (item?.title != null && item.title !== '') return item.title;
  return (path.split('/').pop() ?? path).replace(/\.(jar|zip)$/i, '');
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

function Row({
  icon,
  pics,
  name,
  fact,
  tip,
  children,
}: {
  icon: IconName;
  pics?: string[];
  name: string;
  fact: string;
  tip?: string;
  children?: React.ReactNode;
}) {
  return (
    <li className={s.row}>
      <span className={s.rowIcon} aria-hidden="true">
        <Icon name={icon} size={20} />
      </span>
      <span className={s.rowText}>
        <span className={s.rowName}>
          {name}
          {tip !== undefined && <HelpTip label={name}>{tip}</HelpTip>}
        </span>
        <span className={s.muted}>{fact}</span>
      </span>
      {pics !== undefined && pics.length > 0 && (
        <span className={s.stack} aria-hidden="true">
          {pics.map((p) => (
            <img key={p} src={p} alt="" />
          ))}
        </span>
      )}
      {children}
    </li>
  );
}

/** The graphics rows of a pack for 26.2+, in a small window from "⋯". */
function GraphicsDialog({
  pc,
  phone,
  onPc,
  onPhone: onPhoneChoice,
  onClose,
}: {
  pc: GraphicsChoice;
  phone: GraphicsChoice;
  onPc: (choice: GraphicsChoice) => void;
  onPhone: (choice: GraphicsChoice) => void;
  onClose: () => void;
}) {
  const t = strings.mods.content;
  const w = strings.mods.sharePack;
  return (
    <Dialog title={w.graphics} onClose={onClose}>
      <div className={fieldStyles.field}>
        <div className={s.graphicsRows}>
          <span>{t.publishGraphicsPc}</span>
          <Segmented
            label={t.publishGraphicsPc}
            options={[
              { value: 'game', label: strings.details.graphicsGame },
              { value: 'opengl', label: backendNames.opengl },
              { value: 'vulkan', label: backendNames.vulkan },
            ]}
            value={pc}
            compact
            onChange={onPc}
          />
          <span>{t.publishGraphicsPhone}</span>
          <Segmented
            label={t.publishGraphicsPhone}
            options={[
              { value: 'game', label: t.publishGraphicsSmooth },
              { value: 'opengl', label: backendNames.opengl },
              { value: 'vulkan', label: backendNames.vulkan },
            ]}
            value={phone}
            compact
            onChange={onPhoneChoice}
          />
        </div>
        <p className={fieldStyles.hint}>{t.publishGraphicsHint}</p>
      </div>
      <div className={forms.actions}>
        <Button variant="primary" onClick={onClose}>
          {w.doneEditing}
        </Button>
      </div>
    </Dialog>
  );
}

export function SharePage({
  instance,
  nick,
  account,
  onBack,
  onOpen,
}: {
  instance: InstanceSummary;
  /** The player's launcher nick, the pack's author on its card. */
  nick: string | null;
  /** The launcher account: signed out, the screen asks to sign in in place of the button. */
  account: LauncherAccountView;
  onBack: () => void;
  onOpen: (projectId: string) => void;
}) {
  const t = strings.mods.sharePack;
  const phone = onPhone();
  const [content, setContent] = useState<ContentItem[]>([]);
  const [saves, setSaves] = useState<SaveSummary[]>([]);
  const [ticked, setTicked] = useState<string[]>([]);
  const [options, setOptions] = useState(false);
  const [check, setCheck] = useState<ModsPublishCheck | null>(null);
  const [checkedFor, setCheckedFor] = useState<string | null>(null);
  const [looks, setLooks] = useState<ModsShareLook[]>([]);
  // What an update changes, and for whom it was read: everyone (true) or the code's
  // friends, as which player (a guest's answer is not a signed-in player's).
  const [changesFor, setChangesFor] = useState<{
    listed: boolean;
    nick: string | null;
    again: number;
    changes: ModsChanges | null;
  } | null>(null);
  const [who, setWho] = useState<ModsOwnFileWho | null>(null);
  const [edits, setEdits] = useState<Edits>(NO_EDITS);
  const [editing, setEditing] = useState(false);
  const [asNew, setAsNew] = useState(false);
  const offered = instance.graphics.offered === true;
  const [pcGraphics, setPcGraphics] = useState<GraphicsChoice>(instance.graphics.choice ?? 'game');
  const [phoneGraphics, setPhoneGraphics] = useState<GraphicsChoice>(
    instance.graphics.forOther ?? 'game',
  );
  const [graphicsOpen, setGraphicsOpen] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [working, setWorking] = useState(false);
  const [sending, setSending] = useState<{ bytes: number; total: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<string | null>(null);
  const [result, setResult] = useState<Result>({ step: 'form' });
  const [hiding, setHiding] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  // A co-author takes the version someone else put out first.
  const [taking, setTaking] = useState<ModsVersion | null>(null);
  const [fetching, setFetching] = useState(false);
  // Read the check again: after an update someone else beat, or one taken.
  const [again, setAgain] = useState(0);

  useEffect(
    () =>
      onModsProgress((p) => {
        if (p.instanceId === instance.id && p.phase === 'uploading') {
          setSending({ bytes: p.bytes, total: p.totalBytes });
        }
      }),
    [instance.id],
  );

  // What is installed (names and icons of the rows) and the worlds to tick.
  useEffect(() => {
    let live = true;
    ipc
      .modsContent(instance.id)
      .then((view) => {
        if (live) setContent(view.items);
      })
      .catch(() => undefined);
    ipc
      .instanceSaves(instance.id)
      .then((found) => {
        if (live) setSaves(found.worlds);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [instance.id]);

  // Signing in on this screen checks again: a signed-out check fails.
  // A version brought back (`again`) checks again too: what was checked before is old.
  const choiceKey = `${ticked.join('\u0000')}/${String(options)}/${nick ?? ''}/${String(again)}`;
  const checking = checkedFor !== choiceKey;
  useEffect(() => {
    let live = true;
    const key = `${ticked.join('\u0000')}/${String(options)}/${nick ?? ''}/${String(again)}`;
    ipc
      .modsPublishCheck(instance.id, { worlds: ticked.length > 0, options, saves: ticked })
      .then((found) => {
        if (!live) return;
        setCheck(found);
        setError(null);
      })
      .catch((e: unknown) => {
        if (live) setError(describeIpcError(e));
      })
      .finally(() => {
        if (live) setCheckedFor(key);
      });
    return () => {
      live = false;
    };
  }, [instance.id, ticked, options, nick, again]);

  // Names and logos read from the jars: the player's own first, then the catalog's.
  const lookPaths = useMemo(() => {
    if (check === null) return [];
    const mods = check.check.linkedPaths.filter((p) => p.startsWith('mods/'));
    return [...check.check.own, ...mods].slice(0, LOOKS);
  }, [check]);
  useEffect(() => {
    if (lookPaths.length === 0) return;
    let live = true;
    ipc
      .modsShareLooks(instance.id, lookPaths)
      .then((found) => {
        if (live) setLooks(found);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [instance.id, lookPaths]);

  const byPath = useMemo(() => new Map(content.map((item) => [item.path, item])), [content]);
  const lookOf = useMemo(() => new Map(looks.map((l) => [l.path, l])), [looks]);

  const chosen: ModsOwnFileWho = who ?? check?.who ?? 'friends';
  const listed = chosen === 'all';
  // What the update changes for whom it goes to: everyone's pack, or the code's.
  useEffect(() => {
    let live = true;
    ipc
      .modsShareChanges(instance.id, listed)
      .then((found) => {
        if (live) setChangesFor({ listed, nick, again, changes: found });
      })
      .catch(() => {
        // Unread changes leave the notes empty rather than hold the update.
        if (live) setChangesFor({ listed, nick, again, changes: null });
      });
    return () => {
      live = false;
    };
  }, [instance.id, listed, nick, again]);
  // An update waits for its changes, so its notes never go out empty for want of time.
  const changesRead =
    changesFor?.listed === listed && changesFor.nick === nick && changesFor.again === again;
  const changes = changesRead ? changesFor.changes : null;
  const pack = check?.pack ?? null;
  const author = check?.author ?? null;
  const behind = author?.behind ?? null;
  const removed = pack?.status === 'removed';
  // The code friends have the pack by, for its history and who installed it.
  const shared = nick !== null && !listed && check?.code != null ? check.code : null;
  // A version brought back moves the code: what the check said of it is old.
  const history = useShareHistory(shared, () => {
    setAgain((n) => n + 1);
  });
  const updating = !asNew && (listed ? pack !== null && !removed : (check?.code ?? null) !== null);
  const version = asNew
    ? '1.0.0'
    : listed
      ? (check?.nextForAll ?? '1.0.0')
      : (check?.nextForCode ?? '1.0.0');
  const game = gameVersionName(instance.versionId);
  const loaderName =
    instance.loader === null
      ? null
      : ((strings.loaders.names as Record<string, string>)[instance.loader.kind] ?? null);

  const ownTitles = (check?.check.own ?? []).map(
    (path) => lookOf.get(path)?.title ?? plainTitle(undefined, path),
  );
  const modPaths = (check?.check.linkedPaths ?? []).filter((p) => p.startsWith('mods/'));
  const modCount = modPaths.length + ownTitles.length;
  const named = modPaths.slice(0, NAMED).map((p) => plainTitle(byPath.get(p), p));
  // An update for everyone keeps the page's own words and picture until the
  // player changes them; Fenek fills in only a new pack's.
  const kept = updating && listed ? (check?.words ?? null) : null;
  const keptIcon = updating && listed ? (pack?.icon ?? null) : null;
  const fenek = {
    title: (updating && listed ? pack?.title : null) ?? instance.displayName,
    summary: kept?.summary ?? t.autoSummary({ game, count: modCount }),
    body:
      kept?.body ??
      [
        named.length > 0
          ? t.autoBody({ names: listOf(named), more: Math.max(0, modPaths.length - named.length) })
          : '',
        ownTitles.length > 0 ? t.autoOwn({ names: listOf(ownTitles) }) : '',
      ]
        .filter((line) => line !== '')
        .join('\n\n'),
  };
  const found = [...new Set(looks.flatMap((l) => (l.picture === null ? [] : [l.picture])))].slice(
    0,
    4,
  );
  const title = edits.title ?? fenek.title;
  const summary = edits.summary ?? fenek.summary;
  const body = edits.body ?? fenek.body;
  // No picture sent keeps the page's icon.
  const picture = edits.picture ?? edits.mine ?? (keptIcon !== null ? null : (found[0] ?? null));
  const changed = edits.title !== null || edits.summary !== null || edits.body !== null;

  const nothing = check !== null && check.check.linked === 0 && check.check.own.length === 0;
  const left =
    check === null ? [] : [...check.check.refused, ...check.check.tooBig].filter((p) => p !== '*');
  const tooMuch = check?.check.tooBig.includes('*') ?? false;
  const ready = check !== null && check.check.missing.length === 0 && !tooMuch && !checking;

  const start = () => {
    setWorking(true);
    setError(null);
    setConfirm(null);
    setSending(null);
    ipc
      .modsPublish({
        instanceId: instance.id,
        form: {
          title,
          summary,
          body,
          version,
          changes: updating && changes !== null ? changesText(changes) : '',
          choice: { worlds: ticked.length > 0, options, saves: ticked },
          ...(offered ? { graphics: { pc: pcGraphics, phone: phoneGraphics } } : {}),
        },
        who: chosen,
        picture,
        asNew: asNew || removed,
      })
      .then((answer) => {
        if (answer.outcome === 'published') setResult({ step: 'done', published: answer });
        else if (answer.outcome === 'refused') setResult({ step: 'refused', refused: answer });
        else if (answer.outcome === 'ownRefused')
          setResult({ step: 'ownRefused', refused: answer });
        // Someone else updated first: the check says who, with "Take".
        else setAgain((n) => n + 1);
      })
      .catch((e: unknown) => {
        if (emailNotConfirmed(e)) setConfirm(describeIpcError(e));
        else setError(describeIpcError(e));
      })
      .finally(() => {
        setWorking(false);
      });
  };

  const take = () => {
    setFetching(true);
    setError(null);
    ipc
      .modsPackNewest(instance.id)
      .then((newest) => {
        if (newest.state === 'newer') setTaking(newest.version);
        else setError(strings.mods.packAuthor.takeFailed);
      })
      .catch(() => {
        setError(strings.mods.packAuthor.takeFailed);
      })
      .finally(() => {
        setFetching(false);
      });
  };

  const toggleHidden = () => {
    if (pack === null || hiding) return;
    setHiding(true);
    setError(null);
    ipc
      .modsPackHidden(pack.id, pack.status !== 'hidden')
      .then((status) => {
        setCheck((now) => (now?.pack == null ? now : { ...now, pack: { ...now.pack, status } }));
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setHiding(false);
      });
  };

  const entries = [
    ...(offered
      ? [
          {
            kind: 'item' as const,
            key: 'graphics',
            label: t.graphics,
            onSelect: () => {
              setGraphicsOpen(true);
            },
          },
        ]
      : []),
    {
      kind: 'item' as const,
      key: 'file',
      label: t.toFile,
      onSelect: () => {
        setExporting(true);
      },
    },
    ...(pack !== null && !removed
      ? [
          {
            kind: 'item' as const,
            key: 'open',
            label: t.openPage,
            onSelect: () => {
              onOpen(pack.id);
            },
          },
          {
            kind: 'item' as const,
            key: 'hide',
            label: pack.status === 'hidden' ? t.show : t.hide,
            onSelect: toggleHidden,
          },
        ]
      : []),
    ...(updating && author === null
      ? [
          {
            kind: 'item' as const,
            key: 'new',
            label: t.asNew,
            onSelect: () => {
              setAsNew(true);
            },
          },
        ]
      : []),
  ];

  // Someone else updated the pack first: on top of the screen, also on a phone.
  const behindNotice = behind !== null && (
    <Notice
      tone="warning"
      actions={
        <Button variant="primary" size="small" disabled={fetching || working} onClick={take}>
          <Icon name="downloads" size={16} />
          {strings.mods.packAuthor.take({ number: behind.number })}
        </Button>
      }
    >
      <p>
        {behind.nick !== null && !behind.mine
          ? strings.mods.packAuthor.behind({ nick: behind.nick, number: behind.number })
          : strings.mods.packAuthor.behindYou({ number: behind.number })}{' '}
        <HelpTip>{strings.mods.packAuthor.behindHelp({ number: behind.number })}</HelpTip>
      </p>
    </Notice>
  );

  const back = (
    <button type="button" className={s.back} onClick={onBack} disabled={working}>
      <Icon name="back" size={18} className={catalog.mirror} />
      {t.back}
    </button>
  );

  const groupRows = GROUPS.map(({ folder, icon }) => {
    const paths = (check?.check.linkedPaths ?? []).filter((p) => p.startsWith(`${folder}/`));
    if (paths.length === 0) return null;
    const pics = paths
      .map((p) => byPath.get(p)?.icon ?? null)
      .filter((p): p is string => p !== null)
      .slice(0, STACK);
    return (
      <Row
        key={folder}
        icon={icon}
        name={t[folder]({ count: paths.length })}
        fact={t.fromCatalog}
        pics={pics}
      />
    );
  });

  if (result.step === 'done') {
    const code = result.published.code;
    return (
      <Screen title={updating ? t.titleUpdate : t.title} top={back} onBack={onBack}>
        <div className={s.done}>
          <img src={heart} alt="" className={s.donePic} />
          <h3 className={s.doneTitle}>{code === null ? t.doneAll : t.doneCode}</h3>
          <p className={s.muted}>{code === null ? t.doneAllFacts : t.doneCodeFacts}</p>
          {code !== null && <CodeCard code={code} instance={instance} />}
          <div className={forms.actions}>
            <Button variant="primary" onClick={onBack}>
              {t.done}
            </Button>
            {code === null && (
              <Button
                onClick={() => {
                  onOpen(result.published.projectId);
                }}
              >
                {t.openPage}
              </Button>
            )}
          </div>
        </div>
      </Screen>
    );
  }

  const ownRefusal =
    result.step === 'ownRefused'
      ? (() => {
          const draft: ModsOwnFileDraft = {
            kind: 'mod',
            fileName: result.refused.file.split('/').pop() ?? result.refused.file,
            size: 0,
            title: result.refused.title,
            summary: '',
            pictures: [],
            leftOut: [],
          };
          return refusalWords(result.refused.code, result.refused.paths, draft, instance);
        })()
      : null;

  if (historyOpen && shared !== null) {
    return (
      <HistoryPage
        state={history}
        backLabel={updating ? t.titleUpdate : t.title}
        onBack={() => {
          setHistoryOpen(false);
        }}
      />
    );
  }

  return (
    <Screen
      title={updating ? t.titleUpdate : t.title}
      top={back}
      onBack={working ? () => false : onBack}
      aside={
        author !== null ? (
          <Tag>{strings.mods.packAuthor.tag}</Tag>
        ) : pack?.status === 'hidden' && listed && !asNew ? (
          <Tag>{t.hidden}</Tag>
        ) : undefined
      }
      actions={
        <MoreMenu
          label={t.more}
          iconOnly={phone}
          icon={<Icon name="more" size={18} />}
          caret={false}
          current={false}
          buttonClassName={catalog.smallButton}
          entries={entries}
        />
      }
    >
      {phone && behindNotice}
      <div className={s.studio}>
        <div className={s.what}>
          {!phone && behindNotice}
          {updating && changes !== null && (
            <Panel title={strings.mods.changes.show} level={3}>
              <PackChanges changes={changes} />
            </Panel>
          )}
          <Panel title={t.whatGoes} level={3} help={t.whatGoesHelp}>
            {check === null && error === null && <p role="status">{t.checking}</p>}
            {check !== null && nothing && <p className={s.muted}>{t.nothing}</p>}
            {check !== null && !nothing && (
              <ul className={s.rows}>
                {groupRows[0]}
                {check.check.own.length > 0 && (
                  <Row
                    icon="wand"
                    name={t.yourMods({ count: check.check.own.length })}
                    fact={t.yourModsFact}
                    tip={t.yourModsTip}
                  >
                    <span className={s.own}>
                      {check.check.own.slice(0, STACK).map((path) => {
                        const look = lookOf.get(path);
                        return look?.picture != null ? (
                          <img key={path} className={s.letter} src={look.picture} alt="" />
                        ) : (
                          <Letter
                            key={path}
                            className={s.letter}
                            name={look?.title ?? plainTitle(undefined, path)}
                          />
                        );
                      })}
                    </span>
                  </Row>
                )}
                {groupRows[1]}
                {groupRows[2]}
                {check.check.bundled > 0 && (
                  <Row
                    icon="sliders"
                    name={t.configs}
                    fact={`${t.files({ count: check.check.bundled })} · ${formatBytes(check.check.bytes)}`}
                  />
                )}
              </ul>
            )}
            {left.length > 0 && (
              <p className={s.leftOut}>
                <Icon name="minus" size={16} />
                {t.leftOut({ count: left.length })}
                <HelpTip label={t.leftOut({ count: left.length })}>
                  {t.leftTip}
                  <Paths paths={left} />
                </HelpTip>
              </p>
            )}
            {check !== null && check.check.missing.length > 0 && (
              <Notice tone="warning">
                <p className={s.rowName}>
                  {t.missing}
                  <HelpTip label={t.missing}>{t.missingTip}</HelpTip>
                </p>
                <Paths paths={check.check.missing} />
              </Notice>
            )}
            {tooMuch && <Notice tone="warning">{t.tooMuch}</Notice>}
          </Panel>

          {saves.length > 0 && (
            <Panel
              title={t.worlds}
              level={3}
              help={t.worldsHelp}
              count={ticked.length > 0 ? ticked.length : undefined}
            >
              <div className={s.worlds}>
                {saves.map((save) => {
                  const on = ticked.includes(save.folder);
                  return (
                    <button
                      key={save.folder}
                      type="button"
                      role="checkbox"
                      aria-checked={on}
                      className={s.worldTile}
                      disabled={working}
                      onClick={() => {
                        setTicked((now) =>
                          on ? now.filter((f) => f !== save.folder) : [...now, save.folder],
                        );
                      }}
                    >
                      {save.icon !== null ? (
                        <img src={save.icon} alt="" />
                      ) : (
                        <span className={s.worldBlank} aria-hidden="true">
                          <Icon name="worlds" size={28} />
                        </span>
                      )}
                      <span className={s.worldName}>
                        <bdi>{save.name}</bdi>
                      </span>
                      {on && (
                        <span className={s.tick}>
                          <Icon name="check" size={14} />
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>
            </Panel>
          )}

          <div className={s.switchCard}>
            <Switch
              label={t.options}
              hint={t.optionsTip}
              checked={options}
              disabled={working}
              onChange={setOptions}
            />
          </div>

          {shared !== null && <AuthorsPanel code={shared} />}
          {shared !== null && (
            <HistoryPanel
              state={history}
              onAll={() => {
                setHistoryOpen(true);
              }}
            />
          )}
          {shared !== null && author === null && <Members code={shared} />}
        </div>

        <section className={s.result} aria-label={t.preview}>
          <PreviewCard
            edits={edits}
            setEdits={setEdits}
            editing={editing}
            setEditing={setEditing}
            found={found}
            picture={picture ?? keptIcon}
            title={title}
            summary={summary}
            body={body}
            changed={changed}
            nick={nick}
            facts={['Minecraft ' + game, loaderName, t.version({ version })]
              .filter((part) => part !== null)
              .join(' · ')}
            working={working}
          />
          <WhoCard
            fixed={author !== null ? version : null}
            chosen={chosen}
            onWho={setWho}
            working={working}
            nick={nick}
            account={account}
            go={{
              label: updating ? t.updateAll : t.share,
              icon: updating ? 'refresh' : 'share',
              disabled:
                working ||
                hiding ||
                !ready ||
                nothing ||
                editing ||
                behind !== null ||
                (updating && !changesRead),
              onClick: start,
            }}
          >
            {asNew && <p className={s.muted}>{t.asNewOn}</p>}
            {listed && removed && <p className={s.muted}>{t.removedNote}</p>}
            {working && (
              <p role="status" className={s.muted}>
                {sending === null
                  ? t.sharing
                  : t.sending({
                      sent: formatBytes(sending.bytes),
                      total: formatBytes(sending.total),
                    })}
              </p>
            )}
            {result.step === 'refused' && (
              <Notice tone="danger">
                <p>
                  {(t.refused as Record<string, string | undefined>)[result.refused.code] ??
                    t.refused.other}
                </p>
                <Paths paths={result.refused.paths} />
              </Notice>
            )}
            {ownRefusal !== null && result.step === 'ownRefused' && (
              <div className={shareStyles.fenekSays}>
                <FenekAvatar size={40} />
                <div className={shareStyles.bubble}>
                  <p>{t.ownRefused({ title: result.refused.title })}</p>
                  <p>{ownRefusal.says}</p>
                </div>
              </div>
            )}
            {error !== null && <Notice tone="danger">{error}</Notice>}
            {confirm !== null && <ConfirmEmail text={confirm} onConfirmed={start} />}
          </WhoCard>
        </section>
      </div>
      {graphicsOpen && (
        <GraphicsDialog
          pc={pcGraphics}
          phone={phoneGraphics}
          onPc={setPcGraphics}
          onPhone={setPhoneGraphics}
          onClose={() => {
            setGraphicsOpen(false);
          }}
        />
      )}
      {taking !== null && (
        <PackDialog
          title={instance.displayName}
          version={taking}
          updating={instance}
          share={check?.code ?? null}
          onClose={() => {
            setTaking(null);
          }}
          onDone={() => {
            setTaking(null);
            setAgain((n) => n + 1);
          }}
        />
      )}
      {exporting && (
        <ExportDialog
          instance={instance}
          onClose={() => {
            setExporting(false);
          }}
        />
      )}
    </Screen>
  );
}
