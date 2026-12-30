// Mods of an installation the catalog did not have: their names in a line, and the
// whole list with where each one's search stands.

import { useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import type { WorldsMissingMod } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { isolate } from '../mods/helpers';
import buttons from '../../components/ButtonRow.module.css';
import { modOfJar, showMods } from './modOfJar';
import styles from './StateBand.module.css';

/** Names in a line before the rest go behind "and 11 more". */
const NAMED = 3;

/** The first names; the rest behind words that open the whole list. */
export function ModNames({
  mods,
  instanceId,
  states = true,
}: {
  mods: readonly WorldsMissingMod[];
  instanceId: string;
  /** Mods the catalog blocks have no search to tell of. */
  states?: boolean;
}) {
  const [all, setAll] = useState(false);
  const t = strings.worlds.missing;
  const names = mods.map((m) => isolate(modOfJar(m.name)));
  const rest = names.length - NAMED;
  return (
    <>
      {names.slice(0, NAMED).join(', ')}
      {rest > 0 && (
        <>
          {' '}
          <button
            type="button"
            className={styles.more}
            aria-haspopup="dialog"
            onClick={() => {
              setAll(true);
            }}
          >
            {t.more({ count: rest })}
          </button>
        </>
      )}
      {all && (
        <Dialog
          title={
            states
              ? t.title({ count: mods.length })
              : strings.worlds.solo.harmfulMany({ count: mods.length })
          }
          onClose={() => {
            setAll(false);
          }}
        >
          <ul className={styles.list}>
            {mods.map((mod, index) => (
              <li key={`${String(index)}:${mod.name}`}>
                <bdi>{mod.name}</bdi>
                {states && <span>{t.states[mod.state]}</span>}
              </li>
            ))}
          </ul>
          <div className={buttons.row}>
            <Button
              onClick={() => {
                showMods(instanceId);
              }}
            >
              <Icon name="folder" size={16} />
              {strings.worlds.solo.showFiles}
            </Button>
          </div>
        </Dialog>
      )}
    </>
  );
}
