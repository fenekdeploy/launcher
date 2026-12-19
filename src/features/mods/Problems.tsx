import type { ReactNode } from 'react';
import { Button } from '../../components/Button';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import type { ModsFix, ModsSetProblem } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { describeProblem, isolate } from './helpers';
import styles from './Mods.module.css';

/** Problems listed at most; the rest are counted. */
const SHOWN = 8;

/** What a problem's row can do about it: the catalog's mod that puts it right. */
export interface ProblemFixes {
  /** By the mod ID a problem names. */
  found: ReadonlyMap<string, ModsFix>;
  onFix: (fix: ModsFix) => void;
  /** A mod version known to break the game with no version that works: turn it off. */
  onTurnOff?: (problem: ModsSetProblem) => void;
  /** Under the list: "Install all missing". */
  footer?: ReactNode;
  /** A fix is being put in: the buttons wait. */
  busy?: boolean;
  /** The installation's loader by name, for "Replace with the Forge version". */
  loader?: string;
}

/**
 * What the mods' jars say may stop the game: a warning, not a block. Plain when it is
 * the whole question of a dialog; in a warning notice beside other things. With
 * `fixes`, a mod the catalog has gets "Install …" or "Update …" on its row.
 */
export function Problems({
  problems,
  plain = false,
  fixes,
  known = false,
}: {
  problems: ModsSetProblem[];
  plain?: boolean;
  /** Only versions known to break the game, in the window before Play: the rows say it
   * alone, and the window's own button puts them right. */
  known?: boolean;
  fixes?: ProblemFixes | undefined;
}) {
  if (problems.length === 0) return null;
  const t = strings.mods.problems;
  const rest = problems.length - SHOWN;
  // One button per mod, on the first row that names it.
  const offered = new Set<string>();
  const list = (
    <>
      {!known && (
        <p className={plain ? dialog.hint : undefined}>
          {problems.every((p) => p.kind === 'known_broken') ? t.knownIntro : t.intro}
        </p>
      )}
      <ul className={plain ? dialog.list : undefined}>
        {problems.slice(0, SHOWN).map((problem, index) => {
          const fixable =
            problem.kind === 'missing' ||
            problem.kind === 'wrong' ||
            problem.kind === 'other_loader' ||
            (problem.kind === 'known_broken' && !known);
          const fix =
            fixable && !offered.has(problem.id) ? fixes?.found.get(problem.id) : undefined;
          if (fix !== undefined) offered.add(problem.id);
          // Nothing that works here: the mod is turned off.
          const off =
            (problem.kind === 'known_broken' && !known && problem.fix === 'off') ||
            (problem.kind === 'other_loader' && fix === undefined && problem.file !== undefined);
          if (off && fixes?.onTurnOff !== undefined) {
            const turnOff = fixes.onTurnOff;
            return (
              <li key={index} className={styles.problemRow}>
                <span>{describeProblem(problem)}</span>
                <Button
                  size="small"
                  aria-disabled={fixes.busy === true || undefined}
                  onClick={() => {
                    if (fixes.busy !== true) turnOff(problem);
                  }}
                >
                  {t.turnOff}
                </Button>
              </li>
            );
          }
          return (
            <li key={index} className={fix === undefined ? undefined : styles.problemRow}>
              <span>{describeProblem(problem)}</span>
              {fix !== undefined && (
                <Button
                  size="small"
                  aria-disabled={fixes?.busy === true || undefined}
                  onClick={() => {
                    if (fixes?.busy !== true) fixes?.onFix(fix);
                  }}
                >
                  {problem.kind === 'other_loader'
                    ? t.replace({ loader: fixes?.loader ?? '' })
                    : problem.kind === 'known_broken'
                      ? (problem.fix === 'older' ? t.rollBack : t.updateTo)({
                          number: isolate(fix.number),
                        })
                      : (fix.installed === null ? t.install : t.update)({
                          title: isolate(fix.title),
                        })}
                </Button>
              )}
            </li>
          );
        })}
      </ul>
      {rest > 0 && <p className={plain ? dialog.hint : undefined}>{t.more({ count: rest })}</p>}
      {fixes?.footer}
    </>
  );
  return plain ? list : <Notice tone="warning">{list}</Notice>;
}
