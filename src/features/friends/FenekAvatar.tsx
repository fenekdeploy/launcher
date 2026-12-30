import { FENEK_PICTURE } from './fenekStore';
import styles from './Friends.module.css';

/** Fenek's picture, in the list and the chat. */
export function FenekAvatar({ size }: { size: number }) {
  return (
    <img
      src={FENEK_PICTURE}
      alt=""
      aria-hidden="true"
      width={size}
      height={size}
      decoding="async"
      draggable={false}
      className={styles.fenekAvatar}
    />
  );
}
