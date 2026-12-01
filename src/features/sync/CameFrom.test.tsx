import { render, screen } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { SyncView } from '../../lib/contracts';
import { CameFrom } from './CameFrom';

const PHONE = 'BBBBBBBBBBBBBBBBBBBBBB';
const view: SyncView = {
  on: true,
  device: 'AAAAAAAAAAAAAAAAAAAAAA',
  devices: [{ id: PHONE, name: 'Honor 200', kind: 'phone', created: 1, seen: 2 }],
  last: 1,
  problem: null,
  parts: { settings: true, installs: true, worlds: false },
  came: { 'inst-1': PHONE, 'inst-2': 'CCCCCCCCCCCCCCCCCCCCCC' },
  cloudProblem: null,
  cloud: null,
  moving: null,
  transfer: null,
};

function answer(v: SyncView) {
  mockIPC((cmd) => (cmd === 'sync_state' ? v : null));
}

describe('CameFrom', () => {
  it('names the device an installation came from until it is played', async () => {
    answer(view);
    const { unmount } = render(<CameFrom instanceId="inst-1" played={false} />);
    expect(await screen.findByText(/From phone/)).toHaveTextContent('Honor 200');
    expect(screen.getByText('Your own mods from that device aren’t synced.')).toBeVisible();
    unmount();
    const { container } = render(<CameFrom instanceId="inst-1" played />);
    await Promise.resolve();
    expect(container).toBeEmptyDOMElement();
  });

  it('says another device when the account no longer lists it, and nothing for its own', async () => {
    answer(view);
    render(<CameFrom instanceId="inst-2" played={false} />);
    expect(await screen.findByText('From another of your devices')).toBeVisible();
    answer(view);
    const { container } = render(<CameFrom instanceId="inst-3" played={false} />);
    await Promise.resolve();
    expect(container).toBeEmptyDOMElement();
  });
});
