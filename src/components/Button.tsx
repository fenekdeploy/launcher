import { Children, isValidElement, type ButtonHTMLAttributes, type Ref } from 'react';
import { Icon } from './Icon';
import styles from './Button.module.css';

type ButtonProps = Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'type'> & {
  /** "ghost" is a quiet action drawn as text, with no fill or border until hovered;
   * "danger" one that deletes or stops, drawn in the danger color, never filled. */
  variant?: 'primary' | 'secondary' | 'ghost' | 'danger';
  /** "large" is for the screen's main call to action, such as Play; "small" for the
   * actions of a row in a list. */
  size?: 'small' | 'normal' | 'large';
  /** Defaults to "button" so a button never submits a form by accident. */
  type?: 'button' | 'submit';
  ref?: Ref<HTMLButtonElement>;
};

/** The name of the icon at one end of a button's content beside words, if one is there:
 * its drawing keeps a margin inside its box, so the button pulls it to the edge to look
 * centered (Button.module.css). An icon alone is centered as it is. */
function edgeIcon(children: ButtonHTMLAttributes<HTMLButtonElement>['children'], last: boolean) {
  const parts = Children.toArray(children);
  if (parts.length < 2) return undefined;
  const part = parts[last ? parts.length - 1 : 0];
  return isValidElement<{ name: string }>(part) && part.type === Icon ? part.props.name : undefined;
}

export function Button({
  variant = 'secondary',
  size = 'normal',
  type = 'button',
  className,
  ...rest
}: ButtonProps) {
  const classes = [styles.button, styles[variant], size !== 'normal' && styles[size], className]
    .filter(Boolean)
    .join(' ');
  return (
    <button
      type={type}
      className={classes}
      data-icon-start={edgeIcon(rest.children, false)}
      data-icon-end={edgeIcon(rest.children, true)}
      {...rest}
    />
  );
}
