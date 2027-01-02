import { useEffect, useId, useMemo, useState } from 'react';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import type { McPerson, McSkinProblem, McSkinView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { shortWhen } from '../../lib/time';
import { mcProblemText, mcSkinProblem, pngSize } from './minecraft';
import { SkinPreview } from './SkinPreview';
import styles from './Skins.module.css';
import type { Outfit } from './SkinStage';
import { type Texture, plainSkin } from './textures';

function mojangTexture(kind: 'skin' | 'cape', src: string, slim: boolean): Texture | null {
  const size = pngSize(src);
  if (size === null) return null;
  return { src, kind, slim, ...size, frames: 1, frameMs: [] };
}

interface Props {
  /** The account changes go to; the tab may choose another. */
  account: string;
  accounts: readonly McPerson[];
  onChoose: (id: string) => void;
  /** Counts changes made outside the tab (the try bars): the tab asks again. */
  changes: number;
  /** A line said in the wardrobe's status region. */
  onDone: (line: string) => void;
  /** What the character shows: the skin worn in Minecraft, or one pressed in the list,
   * with the cape worn there. */
  onShow: (outfit: Outfit | null) => void;
}

/**
 * The wardrobe's "Minecraft" tab: what a Microsoft account wears in Minecraft
 * itself, the skins it wore before (kept on this computer) with "Put back", and its
 * capes from Mojang with "No cape".
 */
export function MinecraftTab({ account, accounts, onChoose, changes, onDone, onShow }: Props) {
  const m = strings.accounts.skins.minecraft;
  const [view, setView] = useState<McSkinView | null>(null);
  const [problem, setProblem] = useState<McSkinProblem | null>(null);
  const [busy, setBusy] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const skinId = useId();
  const capeId = useId();
  const plain = useMemo(() => plainSkin().toDataURL('image/png'), []);
  /** The skin on the character: 'now', or the key of one it wore before. */
  const [looking, setLooking] = useState('now');
  // Another account: its own state, not the last one's problem or picked skin.
  const [stateOf, setStateOf] = useState(account);
  if (stateOf !== account) {
    setStateOf(account);
    setProblem(null);
    setLooking('now');
  }

  useEffect(() => {
    let live = true;
    ipc
      .mcSkinState(account)
      .then((next) => {
        if (!live) return;
        setView(next);
        setProblem(null);
      })
      .catch((e: unknown) => {
        if (!live) return;
        setView(null);
        setProblem(mcSkinProblem(e));
      });
    return () => {
      live = false;
    };
  }, [account, attempt, changes]);

  const act = async (call: () => Promise<McSkinView>, line: string | null) => {
    if (busy) return;
    setBusy(true);
    setProblem(null);
    try {
      setView(await call());
      if (line !== null) onDone(line);
    } catch (e) {
      setProblem(mcSkinProblem(e));
    } finally {
      setBusy(false);
    }
  };

  const shown = view?.account.id === account ? view : null;
  const chosen = accounts.find((a) => a.id === account) ?? null;

  useEffect(() => {
    if (shown === null) {
      onShow(null);
      return;
    }
    const kept = shown.history.find((h) => h.key === looking);
    const skin =
      kept !== undefined
        ? mojangTexture('skin', kept.src, kept.slim)
        : shown.skin === null
          ? mojangTexture('skin', plain, false)
          : shown.skin.src === null
            ? null
            : mojangTexture('skin', shown.skin.src, shown.skin.slim);
    const worn = shown.capes.find((c) => c.worn);
    const cape =
      worn === undefined || worn.src === null ? null : mojangTexture('cape', worn.src, false);
    onShow({ skin, cape });
  }, [shown, looking, plain, onShow]);

  useEffect(
    () => () => {
      onShow(null);
    },
    [onShow],
  );

  const accountRow = (
    <div className={styles.mcAccount}>
      <span className={styles.hint}>{m.account}</span>
      {accounts.length > 1 && chosen !== null ? (
        <MoreMenu
          label={chosen.name}
          ariaLabel={`${m.account}: ${chosen.name}`}
          caret
          current={false}
          buttonClassName={styles.mcAccountButton}
          entries={accounts.map((a): MenuItem => ({
            kind: 'item',
            key: a.id,
            label: a.name,
            current: a.id === account,
            onSelect: () => {
              if (!busy && a.id !== account) onChoose(a.id);
            },
          }))}
        />
      ) : (
        <bdi className={styles.mcAccountName} dir="ltr">
          {chosen?.name ?? ''}
        </bdi>
      )}
    </div>
  );

  if (shown === null) {
    return (
      <div className={styles.mcTab}>
        {accountRow}
        {problem === null ? (
          <Loading label={m.loading} />
        ) : (
          <Notice
            tone="warning"
            actions={
              <Button
                size="small"
                onClick={() => {
                  setProblem(null);
                  setAttempt((n) => n + 1);
                }}
              >
                {m.retry}
              </Button>
            }
          >
            {mcProblemText(problem)}
          </Notice>
        )}
      </div>
    );
  }

  const worn: Texture | null =
    shown.skin === null
      ? mojangTexture('skin', plain, false)
      : shown.skin.src === null
        ? null
        : mojangTexture('skin', shown.skin.src, shown.skin.slim);
  const capeWorn = shown.capes.some((c) => c.worn);

  return (
    <div className={styles.mcTab}>
      {accountRow}
      {shown.changedElsewhere && (
        <div className={styles.mcChanged}>
          <Notice tone="info">{m.changed}</Notice>
          <Button
            size="small"
            aria-disabled={busy || undefined}
            onClick={() => void act(() => ipc.mcSkinSeen(account), null)}
          >
            {m.changedOk}
          </Button>
        </div>
      )}
      <section className={styles.mcSection} aria-labelledby={skinId}>
        <h3 id={skinId} className={styles.mcHeading}>
          {m.skin}
        </h3>
        <ul className={styles.grid}>
          <li className={styles.card} data-trying={looking === 'now' || undefined}>
            <button
              type="button"
              className={styles.cardTry}
              aria-pressed={looking === 'now'}
              onClick={() => {
                setLooking('now');
              }}
            >
              <span className={styles.cardPicture} aria-hidden="true">
                {worn !== null && <SkinPreview {...worn} frame={0} small label="" />}
              </span>
              <span className={styles.cardName}>
                <span className={styles.cardNameText}>
                  {shown.skin === null ? m.defaultSkin : m.now}
                </span>
              </span>
            </button>
            <span className={styles.wornTag}>{strings.accounts.skins.wardrobe.wornTag}</span>
          </li>
          {shown.history.map((kept) => {
            const texture = mojangTexture('skin', kept.src, kept.slim);
            const when = m.keptAt({ date: shortWhen(new Date(kept.at * 1000).toISOString()) });
            return (
              <li
                key={kept.key}
                className={styles.card}
                data-trying={looking === kept.key || undefined}
              >
                <button
                  type="button"
                  className={styles.cardTry}
                  aria-pressed={looking === kept.key}
                  onClick={() => {
                    setLooking(kept.key);
                  }}
                >
                  <span className={styles.cardPicture} aria-hidden="true">
                    {texture !== null && <SkinPreview {...texture} frame={0} small label="" />}
                  </span>
                  <span className={styles.cardName}>
                    <span className={styles.cardNameText}>{when}</span>
                  </span>
                </button>
                <div className={styles.cardFoot}>
                  <Button
                    size="small"
                    aria-disabled={busy || undefined}
                    aria-label={`${m.putBack}: ${when}`}
                    onClick={() =>
                      void act(
                        () =>
                          ipc.mcSkinRestore(account, kept.key).then((next) => {
                            // Put back, it is what is worn now.
                            setLooking('now');
                            return next;
                          }),
                        m.putBackDone,
                      )
                    }
                  >
                    <Icon name="undo" size={16} className={styles.mirror} />
                    {m.putBack}
                  </Button>
                </div>
              </li>
            );
          })}
        </ul>
        <p className={styles.hint}>{m.historyHint}</p>
      </section>
      <section className={styles.mcSection} aria-labelledby={capeId}>
        <h3 id={capeId} className={styles.mcHeading}>
          {m.cape}
        </h3>
        {shown.capes.length === 0 ? (
          <p className={styles.hint}>{m.noCapes}</p>
        ) : (
          <ul className={styles.grid}>
            <li className={styles.card} data-trying={!capeWorn || undefined}>
              <button
                type="button"
                className={styles.cardTry}
                aria-pressed={!capeWorn}
                aria-disabled={busy || undefined}
                onClick={() => {
                  if (capeWorn) void act(() => ipc.mcSkinCape(account, null), m.capeOff);
                }}
              >
                <span className={styles.cardPicture} aria-hidden="true">
                  <Icon name="x" size={32} className={styles.mcNoCape} />
                </span>
                <span className={styles.cardName}>
                  <span className={styles.cardNameText}>{m.noCape}</span>
                </span>
              </button>
              {!capeWorn && (
                <span className={styles.wornTag}>{strings.accounts.skins.wardrobe.wornTag}</span>
              )}
            </li>
            {shown.capes.map((cape) => {
              const texture = cape.src === null ? null : mojangTexture('cape', cape.src, false);
              return (
                <li key={cape.id} className={styles.card} data-trying={cape.worn || undefined}>
                  <button
                    type="button"
                    className={styles.cardTry}
                    aria-pressed={cape.worn}
                    aria-disabled={busy || undefined}
                    onClick={() => {
                      if (!cape.worn) void act(() => ipc.mcSkinCape(account, cape.id), m.capeWorn);
                    }}
                  >
                    <span className={styles.cardPicture} aria-hidden="true">
                      {texture !== null && <SkinPreview {...texture} frame={0} small label="" />}
                    </span>
                    <span className={styles.cardName}>
                      <bdi className={styles.cardNameText} dir="ltr">
                        {cape.name}
                      </bdi>
                    </span>
                  </button>
                  {cape.worn && (
                    <span className={styles.wornTag}>
                      {strings.accounts.skins.wardrobe.wornTag}
                    </span>
                  )}
                </li>
              );
            })}
          </ul>
        )}
        <p className={styles.hint}>{m.capeRule}</p>
      </section>
      <p className={styles.hint}>{m.separate}</p>
      {problem !== null && <Notice tone="warning">{mcProblemText(problem)}</Notice>}
    </div>
  );
}

/**
 * "In Minecraft" and "Wear everywhere" on a fitting: the skin tried on goes to
 * Minecraft itself, or to the launcher and Minecraft at once.
 */
export function McTryButtons({
  busy,
  onWear,
  onEverywhere,
  everywhereDisabled = false,
}: {
  busy: boolean;
  onWear: () => void;
  /** None where the launcher cannot wear it (no launcher account). */
  onEverywhere?: (() => void) | undefined;
  everywhereDisabled?: boolean;
}) {
  const m = strings.accounts.skins.minecraft;
  return (
    <>
      <Button
        aria-disabled={busy || undefined}
        onClick={() => {
          if (!busy) onWear();
        }}
      >
        <Icon name="cube" size={18} />
        {m.wear}
      </Button>
      {onEverywhere !== undefined && (
        <Button
          disabled={everywhereDisabled}
          aria-disabled={busy || undefined}
          onClick={() => {
            if (!busy) onEverywhere();
          }}
        >
          <Icon name="cube" size={18} />
          {m.wearEverywhere}
        </Button>
      )}
    </>
  );
}
