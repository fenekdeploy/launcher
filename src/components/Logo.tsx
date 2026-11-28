import { useContext } from 'react';
import { MarkContext } from './mark';
import styles from './Logo.module.css';

/** Product mark: the app's icon. Decorative; the product name is the text next to it. */
export function Logo({ className }: { className?: string | undefined }) {
  return (
    <img
      className={[styles.logo, className].filter(Boolean).join(' ')}
      src={useContext(MarkContext)}
      alt=""
      aria-hidden="true"
      draggable={false}
    />
  );
}
