import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { forgetTrusted, trust, trustedBuild } from '../servers/trusted';
import { TrustedServers } from './TrustedServers';

afterEach(() => {
  cleanup();
  forgetTrusted();
});

describe('TrustedServers', () => {
  it('shows nothing until a server is trusted', () => {
    const { container } = render(<TrustedServers />);
    expect(container).toBeEmptyDOMElement();
  });

  it('lists the trusted servers, removes one and asks for all', () => {
    trust({ server: '7', build: 1, name: 'Block Town', buildName: 'Full', address: 'b.example' });
    trust({ server: '9', build: 2, name: 'Sky', buildName: 'Lite', address: 's.example' });
    render(<TrustedServers />);
    const list = screen.getByRole('list');
    expect(
      within(list)
        .getAllByRole('listitem')
        .map((row) => row.textContent),
    ).toEqual([expect.stringContaining('Sky'), expect.stringContaining('Block Town')]);
    fireEvent.click(screen.getByRole('button', { name: 'Remove Sky' }));
    expect(screen.queryByText('Sky')).toBeNull();
    expect(trustedBuild('9', null)).toBeNull();
    expect(trustedBuild('7', null)).toBe(1);
    fireEvent.click(screen.getByRole('switch', { name: 'Always ask' }));
    expect(trustedBuild('7', null)).toBeNull();
    expect(screen.getByText('Block Town')).toBeInTheDocument();
  });
});
