import { Problems } from './Problems';
import { strings } from '../../lib/strings';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { ModsFix, ModsSetProblem } from '../../lib/contracts';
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

describe('every problem the mods’ files tell', () => {
  const base: ModsSetProblem = {
    kind: 'missing',
    titles: ['Create'],
    id: 'cloth-config',
    versions: ['15.0'],
    found: null,
    from: null,
    loader: null,
  };
  it('says each kind, and what puts it right', async () => {
    mockIPC((cmd) => (cmd === 'mods_fix' ? null : null));
    const names = Object.keys(strings.mods.problems.names);
    const problems: ModsSetProblem[] = [
      { ...base, kind: 'wrong', found: '14.0', from: 'Fabric API' },
      { ...base, kind: 'breaks', found: '14.0', from: 'Sodium' },
      { ...base, kind: 'breaks', id: 'optifine', found: '1.0' },
      { ...base, kind: 'twice', titles: ['sodium-1.jar', 'sodium-2.jar'], id: 'sodium' },
      { ...base, kind: 'other_loader', loader: 'forge', file: 'create.jar' },
      { ...base, kind: 'pc_only' },
      { ...base, kind: 'other_platform' },
      { ...broken, versions: ['0.6.3'] },
      ...names.map((id) => ({ ...base, kind: 'wrong' as const, id, found: '1.0' })),
    ];
    const { rerender } = render(<Problems problems={problems.slice(0, 8)} />);
    expect(screen.getAllByRole('listitem')).toHaveLength(8);
    rerender(<Problems problems={problems.slice(8)} />);
    expect(screen.getAllByRole('listitem').length).toBeGreaterThan(3);
    // More than are listed: the rest are counted.
    rerender(<Problems problems={[...problems, ...problems]} />);
    expect(screen.getAllByRole('listitem')).toHaveLength(8);
    rerender(<Problems problems={[broken]} plain />);
    expect(screen.getByText(strings.mods.problems.knownIntro)).toBeInTheDocument();
    await act(async () => {
      await Promise.resolve();
    });
  });

  it('puts right what the catalog has, one by one or all at once', () => {
    const fix = (modId: string, installed: string | null): ModsFix => ({
      modId,
      projectId: '00000000-0000-4000-8000-0000000000c1',
      title: modId,
      icon: null,
      versionId: '00000000-0000-4000-8000-0000000000c2',
      number: '15.0',
      installed,
      replaces: null,
    });
    const found = new Map([
      ['cloth-config', fix('cloth-config', null)],
      ['fabric-api', fix('fabric-api', '0.90')],
      ['create', fix('create', '1.0')],
      ['sodium', fix('sodium', '0.6.0')],
    ]);
    const fixes = { found, onFix: () => undefined, onTurnOff: () => undefined, loader: 'Fabric' };
    const problems: ModsSetProblem[] = [
      base,
      { ...base, kind: 'wrong', id: 'fabric-api', found: '0.90', from: 'Fabric API' },
      { ...base, kind: 'other_loader', id: 'create', loader: 'forge', file: 'create.jar' },
      broken,
      { ...broken, id: 'old', fix: 'older', versions: ['1.0'], file: 'old.jar' },
      { ...broken, id: 'off', fix: 'off', versions: [], file: 'off.jar' },
    ];
    const { rerender } = render(<Problems problems={problems} fixes={fixes} />);
    expect(screen.getAllByRole('button').length).toBeGreaterThan(3);
    rerender(<Problems problems={problems} fixes={fixes} asRows />);
    expect(screen.getAllByRole('button').length).toBeGreaterThan(2);
  });
});
