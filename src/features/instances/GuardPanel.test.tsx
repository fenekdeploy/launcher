import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { Guarded } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { GuardPanel } from './GuardPanel';
import { stoppedText } from './stoppedText';

const bare = (text: string) => text.replace(/[⁨⁩]/g, '');

const guarded: Guarded = {
  at: '2026-11-15T20:00:00Z',
  items: [
    {
      kind: 'entity',
      id: 'minecraft:pig',
      dimension: 'minecraft:overworld',
      x: 53,
      y: 70,
      z: 33,
      error: 'java.lang.IllegalStateException',
      count: 75,
    },
    { kind: 'block', id: 'minecraft:brewing_stand', x: -1, y: 73, z: 6, count: 1 },
  ],
};

describe('GuardPanel', () => {
  it('shows nothing while the guard is off and stopped nothing', () => {
    const { container } = render(<GuardPanel instance={instanceFixture()} busy={false} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('reads what was stopped in words', () => {
    const [pig, stand] = guarded.items;
    if (pig === undefined || stand === undefined) throw new Error('fixture');
    expect(bare(stoppedText(pig).what)).toBe('75 creatures minecraft:pig');
    expect(bare(stoppedText(pig).where)).toBe('minecraft:overworld, 53, 70, 33');
    expect(bare(stoppedText(stand).what)).toBe('Block minecraft:brewing_stand');
    expect(bare(stoppedText(stand).where)).toBe('-1, 73, 6');
  });

  it('puts away what it stopped and turns the guard off', async () => {
    const calls: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'set_instance_guard') calls.push(args);
      return instanceFixture();
    });
    render(
      <GuardPanel instance={instanceFixture({ id: 'i-1', guard: true, guarded })} busy={false} />,
    );
    expect(screen.getAllByRole('listitem')).toHaveLength(2);
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    await waitFor(() => {
      expect(calls).toHaveLength(1);
    });
    // The button takes no click until the first change is answered.
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Turn off' })).toBeEnabled();
    });
    fireEvent.click(screen.getByRole('button', { name: 'Turn off' }));
    await waitFor(() => {
      expect(calls).toHaveLength(2);
    });
    expect(calls[0]).toMatchObject({ request: { payload: { instanceId: 'i-1', seen: true } } });
    expect(calls[1]).toMatchObject({ request: { payload: { instanceId: 'i-1', on: false } } });
  });
});
