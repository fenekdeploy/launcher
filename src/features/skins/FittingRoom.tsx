import { onPhone } from '../instances/onPhone';
import { type ReactNode, useId, useMemo, useState } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Icon, type IconName } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Screen } from '../../components/Screen';
import { Segmented } from '../../components/Segmented';
import forms from '../../components/forms.module.css';
import type {
  CatalogEntry,
  LauncherAccountView,
  McPerson,
  McSkinProblem,
  McSkinSource,
  PickedTexture,
  ProfileRef,
  SkinKind,
  SkinsProblem,
} from '../../lib/contracts';
import { ipc, skinsProblem } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { LauncherSignIn } from '../accounts/LauncherSignIn';
import { NICK } from './ByNick';
import { Catalog } from './Catalog';
import { DecorPicker } from './Decor';
import { decorTitle, handOverDecor, useDecorCatalog, useStageDecor } from './decorData';
import { textureOf } from './closet';
import { pickedOf } from './draft';
import { MinecraftTab } from './MinecraftTab';
import {
  firstMcAccount,
  mcProblemText,
  mcSkinProblem,
  shrinksForMinecraft,
  wearInMinecraft,
} from './minecraft';
import { pickFixed } from './takeFixed';
import { SkinPreview } from './SkinPreview';
import { type Outfit, SkinStage } from './SkinStage';
import styles from './Skins.module.css';
import { type Texture, plainSkin } from './textures';
import bee from './showcase/bee.png?inline';
import ember from './showcase/ember.png?inline';
import fox from './showcase/fox.png?inline';
import frost from './showcase/frost.png?inline';
import gardener from './showcase/gardener.png?inline';
import knight from './showcase/knight.png?inline';
import leaf from './showcase/leaf.png?inline';
import mage from './showcase/mage.png?inline';
import night from './showcase/night.png?inline';
import stars from './showcase/stars.png?inline';
import tide from './showcase/tide.png?inline';

type ShowcaseKey = keyof typeof strings.accounts.skins.tryOn.names;

/** A skin or cape drawn for this screen (our own, made by code), to try on at once. */
interface Showcase {
  key: ShowcaseKey;
  kind: SkinKind;
  src: string;
  width: number;
  height: number;
  frames: number;
}

const skin = (key: ShowcaseKey, src: string, size: number, frames = 1): Showcase => ({
  key,
  kind: 'skin',
  src,
  width: size,
  height: size * frames,
  frames,
});
const cape = (key: ShowcaseKey, src: string): Showcase => ({
  key,
  kind: 'cape',
  src,
  width: 64,
  height: 32,
  frames: 1,
});

const SHOWCASE: Record<SkinKind, readonly Showcase[]> = {
  skin: [
    skin('fox', fox, 64),
    skin('knight', knight, 128),
    skin('bee', bee, 64, 2),
    skin('mage', mage, 128),
    skin('gardener', gardener, 64),
    skin('night', night, 64, 3),
  ],
  cape: [
    cape('leaf', leaf),
    cape('ember', ember),
    cape('tide', tide),
    cape('stars', stars),
    cape('frost', frost),
  ],
};

/** What is tried on: one of ours, a catalog entry, or a file the core picked and
 * keeps. */
interface Choice {
  name: string;
  texture: Texture;
  showcase: Showcase | null;
  picked: PickedTexture | null;
  entry: CatalogEntry | null;
}

/** Where the cards come from: our own few, the shared catalog, the player's
 * Minecraft account or the 3D cosmetics. */
type Source = 'ours' | 'catalog' | 'minecraft' | 'decor';

function textureOfShowcase(item: Showcase): Texture {
  return {
    src: item.src,
    kind: item.kind,
    slim: false,
    width: item.width,
    height: item.height,
    frames: item.frames,
    frameMs: [],
  };
}

function textureOfPicked(picked: PickedTexture): Texture {
  return {
    src: picked.preview,
    kind: picked.kind,
    slim: picked.kind === 'skin' && picked.slim === true,
    width: picked.width,
    height: picked.height,
    frames: picked.frames,
    frameMs: picked.frameMs,
  };
}

const ofShowcase = (item: Showcase): Choice => ({
  name: strings.accounts.skins.tryOn.names[item.key],
  texture: textureOfShowcase(item),
  showcase: item,
  picked: null,
  entry: null,
});

const FIRST = SHOWCASE.skin[0];
/** Nothing is worn before the account: the stage compares with the standard look. */
const NOTHING: Outfit = { skin: null, cape: null };

interface Props {
  account: LauncherAccountView;
  /** What to open in the wardrobe once the account is signed in: the file the core
   * keeps for it. */
  onHandOver: (picked: PickedTexture | null) => void;
  /** What to open in the wardrobe's catalog once signed in: the entry tried on. */
  onHandOverEntry: (entry: CatalogEntry) => void;
  /** The screen's one-time hint, under the head. */
  hint?: ReactNode;
  /** The saved Microsoft accounts: a skin tried on can go to Minecraft itself. */
  mcAccounts?: readonly McPerson[];
  played?: ProfileRef | null;
}

/**
 * The Skins tab before the launcher account is signed in (variant 3 of the
 * first-run board): a fitting room. Our own skins and capes, a player's by nick or a
 * file are tried on the character at once; "Sign in and wear" opens the account's
 * window and, once signed in, the wardrobe opens on what was tried.
 */
export function FittingRoom({
  account,
  onHandOver,
  onHandOverEntry,
  hint,
  mcAccounts = [],
  played = null,
}: Props) {
  const s = strings.accounts.skins;
  const t = s.tryOn;
  const c = s.catalog;
  const [tab, setTab] = useState<SkinKind>('skin');
  const [source, setSource] = useState<Source>('ours');
  const [outfit, setOutfit] = useState<Record<SkinKind, Choice | null>>({
    skin: FIRST === undefined ? null : ofShowcase(FIRST),
    cape: null,
  });
  const [nick, setNick] = useState('');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<SkinsProblem | null>(null);
  const [mcProblem, setMcProblem] = useState<McSkinProblem | null>(null);
  const [mcDone, setMcDone] = useState<string | null>(null);
  const [mcChosen, setMcChosen] = useState<string | null>(() => firstMcAccount(mcAccounts, played));
  const [mcChanges, setMcChanges] = useState(0);
  const [mcOutfit, setMcOutfit] = useState<Outfit | null>(null);
  const [decorTried, setDecorTried] = useState<string[]>([]);
  const decorCatalog = useDecorCatalog(source === 'decor' || decorTried.length > 0);
  const mcAccount =
    mcAccounts.find((a) => a.id === mcChosen) ??
    mcAccounts.find((a) => a.id === firstMcAccount(mcAccounts, played)) ??
    null;
  const stageId = useId();
  const pathId = useId();
  const plain = useMemo(() => plainSkin().toDataURL('image/png'), []);

  const shown = outfit[tab] ?? outfit[tab === 'skin' ? 'cape' : 'skin'];
  const stageDecor = useStageDecor(
    typeof decorCatalog === 'object' ? decorCatalog : null,
    decorTried,
    outfit.skin?.texture.src ?? plain,
    outfit.skin?.texture.slim ?? false,
  );
  const decorShown = source === 'decor' && decorTried.length > 0;
  const stageOutfit: Outfit = {
    skin: outfit.skin?.texture ?? null,
    cape: outfit.cape?.texture ?? null,
  };

  const wear = (kind: SkinKind, choice: Choice | null) => {
    setProblem(null);
    setMcProblem(null);
    setMcDone(null);
    setOutfit((old) => ({ ...old, [kind]: choice }));
  };

  /** Asks the core for a file or a nick's texture and tries it on. */
  const fetchChoice = async (
    kind: SkinKind,
    ask: () => Promise<unknown>,
    name: (picked: PickedTexture) => string,
  ) => {
    if (busy) return;
    setBusy(true);
    setProblem(null);
    try {
      const answer = await ask();
      if (answer === null) return;
      const picked = pickedOf(answer);
      if (picked === null) {
        setProblem('server');
        return;
      }
      wear(kind, {
        name: name(picked),
        texture: textureOfPicked(picked),
        showcase: null,
        picked,
        entry: null,
      });
    } catch (e) {
      setProblem(skinsProblem(e));
    } finally {
      setBusy(false);
    }
  };

  const pickFile = () =>
    fetchChoice(
      tab,
      () =>
        pickFixed(
          tab,
          tab === 'skin' ? strings.windowTitles.pickSkin : strings.windowTitles.pickCape,
        ),
      (picked) => picked.name,
    );

  const tryNick = () =>
    fetchChoice(
      tab,
      () => ipc.skinsByNick(tab, nick),
      () => (tab === 'skin' ? t.byNickTried({ nick }) : t.byNickCape({ nick })),
    );

  /** Before the account's window opens: what is shown goes with it to the wardrobe,
   * kept by the core as that kind's picked file. */
  const handOver = () => {
    handOverDecor(decorTried);
    const choice = shown;
    if (choice === null) {
      onHandOver(null);
      return;
    }
    if (choice.picked !== null) {
      onHandOver(choice.picked);
      return;
    }
    // A catalog entry is not a file: the wardrobe wears or keeps it with no upload.
    if (choice.entry !== null) {
      onHandOverEntry(choice.entry);
      return;
    }
    const item = choice.showcase;
    if (item === null) return;
    const data = item.src.slice(item.src.indexOf(',') + 1);
    ipc
      .skinsTake(item.kind, `${item.key}.png`, data)
      .then((answer: unknown) => {
        onHandOver(pickedOf(answer));
      })
      // The wardrobe then opens as it is; the file can be tried again there.
      .catch(() => {
        onHandOver(null);
      });
  };

  /** Puts the skin tried on in Minecraft itself: a catalog entry by its hash,
   * anything else taken by the core as the picked skin first. */
  const wearMc = async () => {
    const choice = outfit.skin;
    if (busy || choice === null || mcAccount === null) return;
    setBusy(true);
    setProblem(null);
    setMcProblem(null);
    setMcDone(null);
    try {
      let source: McSkinSource;
      if (choice.entry !== null) {
        source = { from: 'texture', hash: choice.entry.texture.hash, slim: choice.texture.slim };
      } else {
        const { src } = choice.texture;
        await ipc.skinsTake('skin', 'skin.png', src.slice(src.indexOf(',') + 1));
        source = { from: 'picked', slim: choice.texture.slim };
      }
      const worn = await wearInMinecraft(mcAccount, mcAccounts.length > 1, source);
      setMcDone(worn.line);
      setMcChanges((n) => n + 1);
    } catch (e) {
      setMcProblem(mcSkinProblem(e));
    } finally {
      setBusy(false);
    }
  };

  const chipOf = (item: Showcase): string | null => {
    if (item.kind === 'cape') return null;
    if (item.frames > 1) return t.animated;
    return item.width > 64 ? t.hd : t.classic;
  };

  const card = (
    key: string,
    name: string,
    texture: Texture | null,
    chosen: boolean,
    chip: string | null,
    onPick: () => void,
  ) => (
    <li key={key} className={styles.card} data-trying={chosen || undefined}>
      <button
        type="button"
        className={styles.cardTry}
        aria-pressed={chosen}
        aria-label={t.tryOn({ name })}
        onClick={onPick}
      >
        <span className={styles.cardPicture} aria-hidden="true">
          {texture !== null && <SkinPreview {...texture} frame={0} small label="" />}
        </span>
        <span className={styles.cardName}>
          <span className={styles.cardNameText}>{name}</span>
        </span>
      </button>
      {(chosen || chip !== null) && (
        <span className={chosen ? styles.wornTag : styles.fitTag}>{chosen ? t.trying : chip}</span>
      )}
    </li>
  );

  const current = outfit[tab];
  /** From here to the game: what the account adds, step by step; the first is now. */
  const steps: { icon: IconName; title: string; text: string }[] = [
    { icon: 'wand', title: t.path.tryTitle, text: t.path.tryText },
    { icon: 'key', title: t.path.signTitle, text: t.path.signText },
    { icon: 'skins', title: t.path.wearTitle, text: t.path.wearText },
    { icon: 'users', title: t.path.playTitle, text: t.path.playText },
  ];
  const plainTexture: Texture = {
    src: plain,
    kind: 'skin',
    slim: false,
    width: 64,
    height: 64,
    frames: 1,
    frameMs: [],
  };

  return (
    <Screen title={strings.nav.skins}>
      {hint}
      <div className={styles.wardrobeColumns}>
        <section className={styles.fitStage} aria-labelledby={stageId}>
          <SkinStage
            worn={NOTHING}
            trial={
              source === 'minecraft' && mcAccount !== null
                ? mcOutfit
                : stageOutfit.skin === null && stageOutfit.cape === null
                  ? null
                  : stageOutfit
            }
            nick={null}
            frame={null}
            decor={stageDecor}
            below={
              <div className={styles.fitWear}>
                <p className={styles.fitName}>
                  <span id={stageId} className={styles.fitTitle} dir="auto">
                    {decorShown ? decorTitle(decorTried) : (shown?.name ?? t.standard)}
                  </span>
                  {shown !== null && !decorShown && (
                    <span className={styles.hint}>
                      {t.size({
                        width: String(shown.texture.width),
                        height: String(shown.texture.height / shown.texture.frames),
                      })}
                    </span>
                  )}
                </p>
                {mcAccount !== null && outfit.skin !== null && (
                  <>
                    <Button
                      variant="primary"
                      aria-disabled={busy || undefined}
                      onClick={() => void wearMc()}
                    >
                      <Icon name="cube" size={18} />
                      {s.minecraft.wear}
                    </Button>
                    {shrinksForMinecraft(outfit.skin.texture) && (
                      <p className={styles.hint}>{s.minecraft.smaller}</p>
                    )}
                  </>
                )}
                <p role="status" className={styles.hint}>
                  {mcDone}
                </p>
                {mcProblem !== null && <Notice tone="warning">{mcProblemText(mcProblem)}</Notice>}
                <LauncherSignIn
                  account={account}
                  signInLabel={account.needsSignIn ? undefined : t.wear}
                  onOpen={handOver}
                />
              </div>
            }
          />
        </section>

        <div className={styles.fitPick}>
          <form
            className={styles.fitNick}
            aria-label={t.byNick}
            onSubmit={(event) => {
              event.preventDefault();
              if (NICK.test(nick)) void tryNick();
            }}
          >
            <Field label={t.byNick}>
              {(props) => (
                <input
                  {...props}
                  className={forms.input}
                  value={nick}
                  dir="ltr"
                  maxLength={16}
                  placeholder={t.byNickPlaceholder}
                  autoComplete="off"
                  autoCapitalize="off"
                  spellCheck={false}
                  onChange={(event) => {
                    setNick(event.target.value.slice(0, 16));
                  }}
                />
              )}
            </Field>
            <Button
              type="submit"
              aria-disabled={busy || !NICK.test(nick) || undefined}
              aria-label={onPhone() ? t.tryNick : undefined}
              title={onPhone() ? t.tryNick : undefined}
            >
              {onPhone() ? <Icon name="wand" size={18} /> : t.tryNick}
            </Button>
          </form>

          {/* One choice of what to try: our skins, our capes, the
              catalog or the Minecraft account's, with the own file beside our two. */}
          <div className={styles.fitBar}>
            <Segmented
              label={t.tabsLabel}
              options={[
                { value: 'skin', label: s.wardrobe.tabs.skin },
                { value: 'cape', label: s.wardrobe.tabs.cape },
                { value: 'decor', label: s.decor.tab },
                { value: 'catalog', label: c.tab },
                ...(mcAccount === null
                  ? []
                  : [{ value: 'minecraft' as const, label: s.minecraft.tab }]),
              ]}
              value={source === 'ours' ? tab : source}
              onChange={(value) => {
                if (value === 'skin' || value === 'cape') {
                  setSource('ours');
                  setTab(value);
                } else setSource(value);
              }}
            />
            {source === 'ours' && (
              <Button
                variant="ghost"
                aria-disabled={busy || undefined}
                onClick={() => {
                  void pickFile();
                }}
              >
                <Icon name="upload" size={18} />
                {t.ownFile}
              </Button>
            )}
          </div>

          {source === 'minecraft' && mcAccount !== null ? (
            <MinecraftTab
              onShow={setMcOutfit}
              account={mcAccount.id}
              accounts={mcAccounts}
              onChoose={setMcChosen}
              changes={mcChanges}
              onDone={setMcDone}
            />
          ) : source === 'decor' ? (
            decorCatalog === 'failed' ? (
              <Notice tone="warning">{s.problems.network}</Notice>
            ) : decorCatalog === null ? null : (
              <DecorPicker
                catalog={decorCatalog}
                tried={decorTried}
                open={null}
                onTry={setDecorTried}
              />
            )
          ) : source === 'catalog' ? (
            <>
              <p className={styles.hint}>{c.signIn}</p>
              <Catalog
                tried={current?.entry?.id ?? null}
                onTry={(entry, src) => {
                  const texture = textureOf(entry.kind, entry.texture, src);
                  // The picture is still on its way: the card is tried once it came.
                  if (texture === null) return;
                  setTab(entry.kind);
                  wear(entry.kind, {
                    name: entry.title,
                    texture,
                    showcase: null,
                    picked: null,
                    entry,
                  });
                }}
              />
            </>
          ) : (
            <>
              {problem !== null && <Notice tone="warning">{s.problems[problem]}</Notice>}

              <ul className={styles.grid} aria-label={s.wardrobe.tabs[tab]}>
                {SHOWCASE[tab].map((item) =>
                  card(
                    item.key,
                    t.names[item.key],
                    textureOfShowcase(item),
                    current?.showcase?.key === item.key,
                    chipOf(item),
                    () => {
                      wear(item.kind, ofShowcase(item));
                    },
                  ),
                )}
                {current !== null &&
                  current.showcase === null &&
                  current.entry === null &&
                  card('picked', current.name, current.texture, true, null, () => undefined)}
                {tab === 'skin'
                  ? card('standard', t.standard, plainTexture, current === null, null, () => {
                      wear('skin', null);
                    })
                  : card('none', t.noCape, null, current === null, null, () => {
                      wear('cape', null);
                    })}
              </ul>
            </>
          )}

          <section className={styles.fitPath} aria-labelledby={pathId}>
            <h3 id={pathId} className={styles.fitPathTitle}>
              {t.path.pathTitle}
            </h3>
            <ol className={styles.fitSteps}>
              {steps.map((step, index) => (
                <li
                  key={step.icon}
                  className={styles.fitStep}
                  aria-current={index === 0 ? 'step' : undefined}
                >
                  <span className={styles.fitStepHead}>
                    <span className={styles.fitStepIcon} aria-hidden="true">
                      <Icon name={step.icon} size={20} />
                    </span>
                    <span className={styles.fitStepNumber} aria-hidden="true">
                      {(index + 1).toLocaleString(numberLocale())}
                    </span>
                    {index === 0 && <span className={styles.fitStepNow}>{t.path.now}</span>}
                  </span>
                  <span className={styles.fitStepTitle}>{step.title}</span>
                  <span className={styles.fitStepText}>{step.text}</span>
                </li>
              ))}
            </ol>
          </section>
        </div>
      </div>
    </Screen>
  );
}
