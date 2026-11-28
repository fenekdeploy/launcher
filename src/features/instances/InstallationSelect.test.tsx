import { fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { InstanceSummary } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { InstallationSelect } from './InstallationSelect';

const instance = (n: number, overrides: Partial<InstanceSummary> = {}) =>
  instanceFixture({ id: `i${String(n)}`, displayName: `Install ${String(n)}`, ...overrides });

describe('InstallationSelect groups and labels', () => {
  it('puts installations under their groups and narrows them by a label', () => {
    render(
      <InstallationSelect
        id="pick"
        label="Installation"
        instances={[
          instance(1, { group: 'Packs', labels: ['pvp'] }),
          instance(2),
          instance(3, { group: 'Packs' }),
        ]}
        labels={[{ id: 'pvp', name: 'PvP', color: 'red' }]}
        value="i3"
        onChange={() => undefined}
      />,
    );
    const select = screen.getByRole('combobox', { name: 'Installation' });
    const groups = within(select).getAllByRole('group');
    expect(groups.map((g) => g.getAttribute('label'))).toEqual(['Packs', 'No group']);
    fireEvent.change(screen.getByRole('combobox', { name: 'Label' }), {
      target: { value: 'pvp' },
    });
    // The chosen one stays.
    expect(
      within(select)
        .getAllByRole('option')
        .map((o) => o.textContent),
    ).toEqual([expect.stringContaining('Install 1'), expect.stringContaining('Install 3')]);
  });

  it('shows no label choice while no installation carries one', () => {
    render(
      <InstallationSelect
        id="pick"
        label="Installation"
        instances={[instance(1)]}
        labels={[{ id: 'pvp', name: 'PvP', color: 'red' }]}
        value="i1"
        onChange={() => undefined}
      />,
    );
    expect(screen.queryByRole('combobox', { name: 'Label' })).toBeNull();
    expect(within(screen.getByRole('combobox')).queryAllByRole('group')).toHaveLength(0);
  });
});
