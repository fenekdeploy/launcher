import { act, fireEvent, render, screen } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { ModsSetProblem } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { FixableProblems } from './FixableProblems';

const broken: ModsSetProblem = {
  kind: 'known_broken',
  titles: ['Sodium'],
  id: 'sodium',
  versions: ['0.6.1'],
  found: '0.6.0',
  from: null,
  loader: null,
  fix: 'newer',
  file: 'sodium-0.6.0.jar',
};

describe('FixableProblems', () => {
  it('turns nothing off before the catalog says what it has', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      // The catalog never answers here.
      if (cmd === 'mods_fix') return new Promise(() => undefined);
      return null;
    });
    render(
      <FixableProblems
        instance={instanceFixture()}
        problems={[broken]}
        onChanged={() => undefined}
        known={{ actions: null }}
      />,
    );
    await act(async () => {
      await Promise.resolve();
    });
    const primary = screen.getByRole('button', { name: 'Turn it off and play' });
    expect(primary.getAttribute('aria-disabled')).toBe('true');
    fireEvent.click(primary);
    expect(calls).not.toContain('mods_set_enabled_many');
  });
});
