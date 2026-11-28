import { type ReactNode, useId, useState } from 'react';
import { Icon, type IconName } from '../../components/Icon';
import rows from './Rows.module.css';

interface OptionRowProps {
  icon: IconName;
  /** A warning's icon on its warm ground. */
  warn?: boolean;
  title: string;
  /** The id of the title, which names the row. */
  titleId: string;
  /** One quiet line under the title: the state now. */
  line?: ReactNode;
  /** The action at the end: a button or a switch. */
  end?: ReactNode;
  /** What it does and what it changed, shown when the row is opened. */
  children?: ReactNode;
  /** Under the row, always: a notice, a question to confirm. */
  after?: ReactNode;
}

/**
 * One thing the installation does in the game: icon, name, one line
 * and the action; a press on the row opens what it does and what it changed.
 */
export function OptionRow({
  icon,
  warn = false,
  title,
  titleId,
  line,
  end,
  children,
  after,
}: OptionRowProps) {
  const bodyId = useId();
  const [open, setOpen] = useState(false);
  const opens = children !== undefined && children !== null && children !== false;
  const head = (
    <>
      <span className={warn ? [rows.icon, rows.warn].join(' ') : rows.icon} aria-hidden="true">
        <Icon name={icon} size={18} />
      </span>
      <span className={rows.text}>
        <span className={rows.title}>
          <strong id={titleId}>{title}</strong>
          {opens && <Icon name="chev" size={16} className={open ? rows.chevOpen : rows.chev} />}
        </span>
        {line !== undefined && line !== null && <span className={rows.line}>{line}</span>}
      </span>
    </>
  );
  return (
    <section className={rows.row} aria-labelledby={titleId}>
      {opens ? (
        <button
          type="button"
          className={rows.toggle}
          aria-expanded={open}
          aria-controls={bodyId}
          onClick={() => {
            setOpen(!open);
          }}
        >
          {head}
        </button>
      ) : (
        <span className={rows.toggle}>{head}</span>
      )}
      {end !== undefined && <span className={rows.end}>{end}</span>}
      {opens && open && (
        <div id={bodyId} className={[rows.full, rows.body].join(' ')}>
          {children}
        </div>
      )}
      {after !== undefined && after !== null && after !== false && (
        <div className={rows.full}>{after}</div>
      )}
    </section>
  );
}
