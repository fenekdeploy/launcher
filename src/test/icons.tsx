import { render } from '@testing-library/react';
import { Icon, type IconName } from '../components/Icon';

/** The drawing of an icon, to tell which picture a button shows. */
export function iconPaths(name: IconName): string {
  const { container, unmount } = render(<Icon name={name} />);
  const drawn = container.querySelector('svg')?.innerHTML ?? '';
  unmount();
  return drawn;
}
