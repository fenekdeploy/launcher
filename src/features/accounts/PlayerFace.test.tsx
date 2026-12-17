import { render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { iconPaths } from '../../test/icons';
import { PlayerFace } from './PlayerTag';

describe('PlayerFace', () => {
  it('shows the head, the name and the default star on a computer', () => {
    const { container } = render(
      <PlayerFace
        player={{ kind: 'notoken', name: 'Alex' }}
        isDefault
        texture={null}
        head={null}
        headOnly={false}
      />,
    );
    expect(container).toHaveTextContent('Alex');
    expect(container.innerHTML).toContain(iconPaths('star'));
  });

  it('shows the head alone on a phone: the name and the star stay in the list', () => {
    const { container } = render(
      <PlayerFace
        player={{ kind: 'notoken', name: 'Alex' }}
        isDefault
        texture={null}
        head={null}
        headOnly
      />,
    );
    expect(container).not.toHaveTextContent('Alex');
    expect(container.innerHTML).not.toContain(iconPaths('star'));
    expect(container.querySelectorAll('svg')).toHaveLength(1);
  });
});
