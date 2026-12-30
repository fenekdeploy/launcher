import { onPhone } from '../instances/onPhone';
import { type KeyboardEvent, useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { MoreMenu } from '../../app/MoreMenu';
import { Icon, type IconName } from '../../components/Icon';
import type {
  AppSnapshot,
  InstanceSummary,
  ModsKind,
  ModsProject,
  ModsVersion,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { AddDialog, type AddTarget } from './AddDialog';
import { AddToCatalog } from './AddToCatalog';
import { ContentSection } from './ContentSection';
import { MineSection } from './share/MineSection';
import { ShareFilePage } from './share/ShareFilePage';
import { SharePage } from './share/SharePage';
import { InstallationSelect } from '../instances/InstallationSelect';
import { LinkConfirm } from './LinkConfirm';
import { PackDialog } from './PackDialog';
import { OpenCodeDialog } from './ShareCodeDialog';
import { ProjectPage, type QuickTarget } from './ProjectPage';
import { ChooseInstallation } from './ChooseInstallation';
import { SearchSection } from './SearchSection';
import { WorldDialog } from './WorldDialog';
import { installKind } from './helpers';
import { bestVersion } from './versions';
import { ScreenHint } from '../welcome/ScreenHint';
import catalog from './Catalog.module.css';
import { scrollPageTo } from '../../lib/pageScroll';
import { FavouritesSection } from './favs/FavouritesSection';
import { FavsLayer } from './favs/FavsLayer';
import { loadFavs, savedCount, useFavs } from './favs/store';

export type ModsSection = ModsKind | 'installed' | 'mine' | 'favourites';

/** The tabs, with their icons; "Favourites" and "Mine" open from the top end instead. */
const TABS: { section: Exclude<ModsSection, 'mine' | 'favourites'>; icon: IconName }[] = [
  { section: 'mod', icon: 'mods' },
  { section: 'resourcepack', icon: 'palette' },
  { section: 'shader', icon: 'sun' },
  { section: 'datapack', icon: 'db' },
  { section: 'modpack', icon: 'layers' },
  { section: 'world', icon: 'map' },
  { section: 'installed', icon: 'check' },
];

/** Requests still on their way into the catalog. */
const WAITING = new Set(['queued', 'choosing', 'importing']);

interface Props {
  snapshot: AppSnapshot;
  /** The installation to start with, e.g. from its details. */
  instanceId: string | null;
  section: ModsSection;
  onSection: (section: ModsSection) => void;
  onInstance: (instanceId: string | null) => void;
  /** A project whose page opens first, e.g. from the command palette (key the view by request). */
  initialProject?: string | null | undefined;
  /**
   * The first project came from a website link: its page takes no click for a
   * second, so a click meant for the browser cannot land on «Add».
   */
  linked?: boolean | undefined;
  /** A pack's code from a link (`fenek://share/<code>`): its dialog opens first. */
  initialShare?: string | null | undefined;
  /** The friend who shared the code in a chat. */
  initialShareFrom?: string | null | undefined;
  /** A favourites folder shown first, e.g. "Waiting for a version" from the feed. */
  initialFolder?: string | null | undefined;
  /** A file of the installation whose Share screen opens first: a world from its
   * installation's page (`saves/<folder>`). */
  initialShareFile?: string | null | undefined;
  /** Leaves that Share screen for the page it came from. */
  onShareFileBack?: (() => void) | undefined;
}

/** How long a page opened by a website link takes no click. */
export const LINK_HOLD_MS = 1000;

/**
 * The catalog of mods at mods.lapi.sh: search by kind, a project's
 * page, adding to an installation, "Add to the catalog" with its requests,
 * and what an installation holds.
 */
export function ModsView({
  snapshot,
  instanceId,
  section,
  onSection,
  onInstance,
  initialProject = null,
  linked = false,
  initialShare = null,
  initialShareFrom = null,
  initialFolder = null,
  initialShareFile = null,
  onShareFileBack,
}: Props) {
  const t = strings.mods;
  const selectId = useId();
  const headingId = useId();
  const tabsId = useId();
  const instance = snapshot.instances.find((i) => i.id === instanceId) ?? null;
  const [project, setProject] = useState<string | null>(initialProject);
  const [held, setHeld] = useState(linked && initialProject !== null);
  useEffect(() => {
    if (!held) return;
    const timer = window.setTimeout(() => {
      setHeld(false);
    }, LINK_HOLD_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [held]);
  const [adding, setAdding] = useState<AddTarget | null>(null);
  /** The Share screen: an installation, or one of its files (`path`). */
  const [sharing, setSharing] = useState<{ instance: InstanceSummary; path: string | null } | null>(
    instance !== null && initialShareFile !== null ? { instance, path: initialShareFile } : null,
  );
  const sharedFromPage = sharing?.path != null && sharing.path === initialShareFile;
  const [packing, setPacking] = useState<{ project: ModsProject; version: ModsVersion } | null>(
    null,
  );
  const [catalogText, setCatalogText] = useState<string | null>(null);
  // The code dialog: open with a code from a link, or empty from its button.
  const [coding, setCoding] = useState<{ code: string | null; from: string | null } | null>(
    initialShare === null ? null : { code: initialShare, from: initialShareFrom },
  );
  const [link, setLink] = useState<string | null>(null);
  // Read the folder again after an install.
  const [revision, setRevision] = useState(0);
  // A favourites folder to show first, after a code was followed or saved.
  const [favFolder, setFavFolder] = useState<{ id: string; key: number } | null>(
    initialFolder === null ? null : { id: initialFolder, key: 0 },
  );
  // Requests still on their way, for the count beside "My requests".
  const [waitingRaw, setWaitingRaw] = useState(0);
  const draftText = useRef('');
  const tabs = useRef<HTMLDivElement>(null);
  // The latest quick add; an answer to an earlier one, or one from before the player
  // moved on, opens nothing.
  const quick = useRef(0);
  const favs = useFavs();
  const saved = savedCount(favs);
  useEffect(() => {
    void loadFavs(true);
  }, []);

  const launcherAccount = snapshot.account.launcherAccount;
  const signedIn = launcherAccount.id !== null && !launcherAccount.needsSignIn;
  const waiting = signedIn ? waitingRaw : 0;
  useEffect(() => {
    if (!signedIn) return;
    let live = true;
    ipc
      .modsImports()
      .then((list) => {
        if (live && Array.isArray(list)) {
          setWaitingRaw(list.filter((request) => WAITING.has(request.state)).length);
        }
      })
      .catch(() => {
        // Signed out or offline: no count.
      });
    return () => {
      live = false;
    };
  }, [signedIn]);

  const open = (projectId: string) => {
    setCatalogText(null);
    setProject(projectId);
  };

  // A project's page starts at the top. In a layout effect, after the catalog that
  // closes has kept how far down it was.
  useLayoutEffect(() => {
    if (project !== null) scrollPageTo(0);
  }, [project]);

  // Before any answer can come in: another screen or dialog makes a pending quick add stale.
  const asking = catalogText !== null;
  useLayoutEffect(() => {
    quick.current += 1;
  }, [instance?.id, section, project, asking]);

  const choose = (next: ModsSection) => {
    setProject(null);
    onSection(next);
  };

  /**
   * Adds the newest version made for the installation's game version and loader, or
   * opens the project when none is. A dependency on a project's page is a mod.
   */
  const quickAdd = async (hit: QuickTarget, datapacks = section === 'datapack') => {
    if (instance === null) return;
    const asked = ++quick.current;
    let chosen: ModsVersion | undefined;
    try {
      const versions = await ipc.modsVersions(hit.id, null, null);
      chosen = bestVersion(
        hit.kind,
        Array.isArray(versions) ? versions : [],
        instance,
        datapacks,
        true,
      );
    } catch {
      chosen = undefined;
    }
    if (asked !== quick.current) return;
    if (chosen === undefined) {
      open(hit.id);
      return;
    }
    const target: AddTarget = {
      instance,
      versionId: chosen.id,
      title: hit.title || hit.slug,
      kind: installKind(hit.kind, chosen),
      replaces: null,
      world: null,
    };
    // An open dialog keeps its project.
    setAdding((now) => now ?? target);
  };

  // Arrow keys move between the tabs, Home and End to the first and last.
  const onTabKey = (event: KeyboardEvent<HTMLDivElement>) => {
    const keys = ['ArrowLeft', 'ArrowRight', 'Home', 'End'];
    if (!keys.includes(event.key)) return;
    const buttons = Array.from(
      tabs.current?.querySelectorAll<HTMLButtonElement>('[role="tab"]') ?? [],
    );
    const at = buttons.findIndex((button) => button === document.activeElement);
    if (at < 0) return;
    event.preventDefault();
    const rtl = getComputedStyle(event.currentTarget).direction === 'rtl';
    const forward = (event.key === 'ArrowRight') !== rtl;
    const next =
      event.key === 'Home'
        ? 0
        : event.key === 'End'
          ? buttons.length - 1
          : (at + (forward ? 1 : -1) + buttons.length) % buttons.length;
    const target = buttons[next];
    const item = TABS[next];
    if (target === undefined || item === undefined) return;
    target.focus();
    choose(item.section);
  };

  const searching =
    project === null && section !== 'installed' && section !== 'mine' && section !== 'favourites';
  const current = TABS.findIndex((item) => item.section === section && project === null);
  const tabId = (item: ModsSection) => `${tabsId}-${item}`;

  if (sharing?.path != null) {
    return (
      <ShareFilePage
        key={`${sharing.instance.id}/${sharing.path}`}
        instance={sharing.instance}
        path={sharing.path}
        nick={signedIn ? launcherAccount.nick : null}
        account={launcherAccount}
        back={
          sharedFromPage && onShareFileBack !== undefined
            ? strings.nav.home
            : strings.mods.sharePack.back
        }
        onBack={() => {
          if (sharedFromPage && onShareFileBack !== undefined) onShareFileBack();
          else setSharing(null);
        }}
        onOpenProject={(projectId) => {
          setSharing(null);
          open(projectId);
        }}
      />
    );
  }
  if (sharing !== null) {
    return (
      <SharePage
        key={sharing.instance.id}
        instance={sharing.instance}
        nick={signedIn ? launcherAccount.nick : null}
        account={launcherAccount}
        onBack={() => {
          setSharing(null);
        }}
        onOpen={(projectId) => {
          setSharing(null);
          open(projectId);
        }}
      />
    );
  }

  return (
    <section
      className={catalog.screen}
      aria-labelledby={project === null ? headingId : undefined}
      aria-label={project === null ? undefined : t.title}
    >
      <div className={catalog.frame}>
        {project !== null ? (
          <div className={catalog.held} inert={held}>
            <ProjectPage
              key={project}
              projectRef={project}
              instance={instance}
              instances={snapshot.instances}
              labels={snapshot.settings.instanceLabels}
              onInstance={onInstance}
              datapacks={section === 'datapack'}
              revision={revision}
              onBack={() => {
                setProject(null);
              }}
              onLink={setLink}
              onOpen={open}
              onAdd={(found, version, replaces) => {
                if (instance === null) return;
                setAdding({
                  instance,
                  versionId: version.id,
                  title: found.title || found.slug,
                  kind: installKind(found.kind, version),
                  replaces,
                  world: null,
                });
              }}
              onInstallPack={(found, version) => {
                setPacking({ project: found, version });
              }}
              onAddToCatalog={setCatalogText}
              onQuickAdd={(target) => {
                void quickAdd(target, false);
              }}
            />
          </div>
        ) : (
          <>
            <header className={catalog.pageHead}>
              <h2 id={headingId} className={catalog.pageTitle}>
                {t.title}
              </h2>
              <InstallationSelect
                id={selectId}
                label={t.installation}
                none={t.noInstallation}
                instances={snapshot.instances}
                labels={snapshot.settings.instanceLabels}
                value={instance?.id ?? null}
                onChange={onInstance}
              />
              <div className={catalog.requests} role="group" aria-label={t.catalog.requestsGroup}>
                <button
                  type="button"
                  className={catalog.smallButton}
                  aria-pressed={section === 'favourites'}
                  aria-label={onPhone() ? t.sections.favourites : undefined}
                  title={onPhone() ? t.sections.favourites : undefined}
                  onClick={() => {
                    choose('favourites');
                  }}
                >
                  <Icon name="bookmark" size={18} />
                  {!onPhone() && t.sections.favourites}
                  {saved > 0 && ' '}
                  {saved > 0 && (
                    <span className={catalog.chip}>
                      <span aria-hidden="true">
                        {saved > 999 ? '999+' : saved.toLocaleString(numberLocale())}
                      </span>
                      <span className={catalog.visuallyHidden}>
                        {t.favs.savedCount({ count: saved })}
                      </span>
                    </span>
                  )}
                </button>
                {/* Mine: what the player shared, could share and asked for. */}
                <button
                  type="button"
                  className={catalog.smallButton}
                  aria-pressed={section === 'mine'}
                  aria-label={onPhone() ? t.sections.mine : undefined}
                  title={onPhone() ? t.sections.mine : undefined}
                  onClick={() => {
                    choose('mine');
                  }}
                >
                  <Icon name="inbox" size={18} />
                  {!onPhone() && t.sections.mine}
                  {waiting > 0 && ' '}
                  {waiting > 0 && (
                    <span className={[catalog.chip, catalog.chipSuccess].join(' ')}>
                      <span aria-hidden="true">
                        {waiting > 99 ? '99+' : waiting.toLocaleString(numberLocale())}
                      </span>
                      <span className={catalog.visuallyHidden}>
                        {t.catalog.requestsWaiting({ count: waiting })}
                      </span>
                    </span>
                  )}
                </button>
                <MoreMenu
                  label={strings.nav.more}
                  iconOnly={onPhone()}
                  icon={<Icon name="more" size={18} />}
                  caret={false}
                  current={false}
                  buttonClassName={catalog.smallButton}
                  entries={[
                    {
                      kind: 'item',
                      key: 'add',
                      label: t.addToCatalog,
                      onSelect: () => {
                        setCatalogText(draftText.current.trim());
                      },
                    },
                    {
                      kind: 'item',
                      key: 'code',
                      label: t.code.button,
                      onSelect: () => {
                        setCoding({ code: null, from: null });
                      },
                    },
                  ]}
                />
              </div>
            </header>
            {snapshot.network !== 'offline' && (
              <ScreenHint screen="mods" onboarding={snapshot.settings.onboarding} />
            )}

            <div
              className={[catalog.body, searching && !onPhone() && catalog.withSide]
                .filter(Boolean)
                .join(' ')}
            >
              <div
                ref={tabs}
                role="tablist"
                aria-label={t.sectionsLabel}
                className={catalog.tabs}
                onKeyDown={onTabKey}
              >
                {TABS.map((item, index) => (
                  <button
                    key={item.section}
                    id={tabId(item.section)}
                    type="button"
                    role="tab"
                    aria-selected={index === current}
                    tabIndex={index === (current < 0 ? 0 : current) ? 0 : -1}
                    className={catalog.tab}
                    onClick={() => {
                      choose(item.section);
                    }}
                  >
                    <Icon name={item.icon} size={22} />
                    {t.sections[item.section]}
                  </button>
                ))}
              </div>

              {section === 'installed' ? (
                <div role="tabpanel" aria-labelledby={tabId('installed')} className={catalog.panel}>
                  {instance === null ? (
                    <ChooseInstallation instances={snapshot.instances} onInstance={onInstance} />
                  ) : (
                    <ContentSection
                      key={instance.id}
                      instance={instance}
                      revision={revision}
                      onOpen={open}
                      onBrowse={choose}
                      onShare={() => {
                        setSharing({ instance, path: null });
                      }}
                      onShareFile={(path) => {
                        setSharing({ instance, path });
                      }}
                      onUpdate={(update, title, world) => {
                        setAdding({
                          instance,
                          versionId: update.toVersionId,
                          title,
                          // Only a data pack's kind matters here: it goes into a world.
                          kind: world === null ? 'mod' : 'datapack',
                          replaces: update.path,
                          world,
                        });
                      }}
                    />
                  )}
                </div>
              ) : section === 'favourites' ? (
                <div role="region" aria-label={t.sections.favourites} className={catalog.panel}>
                  <FavouritesSection
                    key={favFolder?.key ?? 0}
                    initialFolder={favFolder?.id ?? null}
                    instance={instance}
                    revision={revision}
                    onOpen={open}
                    onAdd={(card) => {
                      if (instance === null || card.fit === null) return;
                      setAdding({
                        instance,
                        versionId: card.fit.versionId,
                        title: card.title || card.slug,
                        kind: card.kind,
                        replaces: null,
                        world: null,
                      });
                    }}
                    onInstalled={() => {
                      setRevision((r) => r + 1);
                    }}
                    onShare={(shared) => {
                      setSharing({ instance: shared, path: null });
                    }}
                  />
                </div>
              ) : section === 'mine' ? (
                <div role="region" aria-label={t.sections.mine} className={catalog.panel}>
                  <MineSection
                    key={signedIn ? (launcherAccount.id ?? 'in') : 'out'}
                    onOpen={open}
                    onShare={(target) => {
                      const found = snapshot.instances.find((i) => i.id === target.instanceId);
                      if (found !== undefined) setSharing({ instance: found, path: target.path });
                    }}
                  />
                </div>
              ) : (
                <SearchSection
                  network={snapshot.network}
                  key={`${section}:${instance?.id ?? ''}`}
                  kind={section}
                  instance={instance}
                  onOpen={open}
                  onSiteLink={(link) => {
                    if (link.kind !== section) onSection(link.kind);
                    open(link.slug);
                  }}
                  onAddToCatalog={setCatalogText}
                  onQuickAdd={quickAdd}
                  draftTextRef={draftText}
                  tabId={tabId(section)}
                />
              )}
            </div>
          </>
        )}
      </div>

      {adding?.kind === 'world' && (
        <WorldDialog
          key={`${adding.instance.id}:${adding.versionId}`}
          target={adding}
          onClose={() => {
            setAdding(null);
          }}
          onDone={() => {
            setRevision((r) => r + 1);
          }}
        />
      )}
      {adding !== null && adding.kind !== 'world' && (
        <AddDialog
          key={`${adding.instance.id}:${adding.versionId}:${adding.replaces ?? ''}`}
          target={adding}
          onClose={() => {
            setAdding(null);
          }}
          onDone={() => {
            setRevision((r) => r + 1);
          }}
        />
      )}
      {packing !== null && (
        <PackDialog
          title={packing.project.title || packing.project.slug}
          version={packing.version}
          onClose={() => {
            setPacking(null);
          }}
          onDone={(id) => {
            onInstance(id);
          }}
        />
      )}
      {coding !== null && (
        <OpenCodeDialog
          initialCode={coding.code}
          from={coding.from}
          instances={snapshot.instances}
          onClose={() => {
            setCoding(null);
          }}
          onInstance={(id) => {
            onInstance(id);
          }}
          onFolder={(id) => {
            setFavFolder((now) => ({ id, key: (now?.key ?? 0) + 1 }));
            choose('favourites');
          }}
        />
      )}
      {catalogText !== null && (
        <AddToCatalog
          initial={catalogText}
          onClose={() => {
            setCatalogText(null);
          }}
          onOpen={open}
        />
      )}
      <FavsLayer />
      {link !== null && (
        <LinkConfirm
          url={link}
          onClose={() => {
            setLink(null);
          }}
        />
      )}
    </section>
  );
}
