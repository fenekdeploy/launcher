import { Icon } from '../../components/Icon';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import styles from './Worlds.module.css';

/** "I accept the Minecraft EULA", and a question mark beside it that opens the EULA. */
export function EulaCheck({
  checked,
  onChange,
}: {
  checked: boolean;
  onChange: (accepted: boolean) => void;
}) {
  return (
    <div className={styles.eula}>
      <label className={styles.check}>
        <input
          type="checkbox"
          checked={checked}
          onChange={(event) => {
            onChange(event.target.checked);
          }}
        />
        {strings.worlds.form.eula}
      </label>
      <button
        type="button"
        className={styles.eulaHelp}
        aria-label={strings.worlds.readEula}
        title={strings.worlds.readEula}
        onClick={() => {
          void ipc.openExternal('minecraft_eula').catch(() => undefined);
        }}
      >
        <Icon name="help" size={18} />
      </button>
    </div>
  );
}
