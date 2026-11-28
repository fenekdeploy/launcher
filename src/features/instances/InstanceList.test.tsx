import { fireEvent, render, screen, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { InstanceLabel, InstanceSummary } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { InstanceList } from './InstanceList';

const labels: InstanceLabel[] = [
  { id: 'pvp', name: 'PvP', color: 'red' },
  { id: 'rec', name: 'Записываю', color: 'violet' },
];

function instance(n: number, overrides: Partial<InstanceSummary> = {}): InstanceSummary {
  return instanceFixture({
    id: `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`,
    displayName: `Install ${String(n)}`,
    ...overrides,
  });
}

function backend() {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    return snapshotFixture().settings;
  });
  return calls;
}

function list(instances: InstanceSummary[], collapsedGroups: string[] = []) {
  return render(
    <InstanceList
      instances={instances}
      selectedId={null}
      onSelect={() => undefined}
      disabled={false}
      shelf={{ instanceLabels: labels, collapsedGroups }}
    />,
  );
}

describe('InstanceList groups and labels', () => {
  it('looks as before while nobody has a group or a label', () => {
    backend();
    list([instance(1), instance(2)]);
    expect(screen.queryByRole('heading')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Labels' })).toBeNull();
    expect(screen.getAllByRole('listitem')).toHaveLength(2);
  });

  it('shows groups with their counts and the ungrouped last', () => {
    backend();
    list([instance(1, { group: 'Packs' }), instance(2), instance(3, { group: 'Packs' })]);
    const headings = screen.getAllByRole('heading').map((h) => h.textContent);
    expect(headings).toEqual(['Packs· 2', 'No group· 1']);
    const packs = screen.getByRole('list', { name: 'Packs' });
    expect(within(packs).getAllByRole('listitem')).toHaveLength(2);
  });

  it('folds a group from the keyboard and keeps it in the settings', () => {
    const calls = backend();
    list([instance(1, { group: 'Packs' }), instance(2)]);
    const toggle = screen.getByRole('button', { name: /Packs/ });
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByRole('button', { name: /Install 1/ })).toBeNull();
    expect(calls.find((c) => c.cmd === 'set_group_collapsed')?.args).toMatchObject({
      request: { payload: { group: 'Packs', collapsed: true } },
    });
  });

  it('opens folded groups while searching', () => {
    backend();
    const many = Array.from({ length: 8 }, (_, i) => instance(i + 1, { group: 'Packs' }));
    list(many, ['Packs']);
    expect(screen.queryByRole('button', { name: /Install 1$/ })).toBeNull();
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'Install 1' } });
    expect(screen.getByRole('button', { name: /Install 1/ })).toBeInTheDocument();
  });

  it('shows labels on rows and filters by one', () => {
    backend();
    list([
      instance(1, { labels: ['pvp', 'rec', 'gone'] }),
      instance(2, { labels: ['rec'] }),
      instance(3),
    ]);
    const first = screen.getByRole('button', { name: /Install 1/ });
    expect(first).toHaveTextContent('PvP');
    expect(first).toHaveTextContent('Записываю');
    fireEvent.click(screen.getByRole('button', { name: 'Labels' }));
    fireEvent.click(
      within(screen.getByRole('group', { name: /with this label/ })).getByText('PvP'),
    );
    expect(screen.getAllByRole('listitem')).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: /Show all installations/ }));
    expect(screen.getAllByRole('listitem')).toHaveLength(3);
  });
});

describe('InstanceList create row', () => {
  it('keeps "New installation" when the last group is folded', () => {
    backend();
    render(
      <InstanceList
        instances={[instance(1, { group: 'Packs' }), instance(2, { group: 'Packs' })]}
        selectedId={null}
        onSelect={() => undefined}
        onCreate={() => undefined}
        disabled={false}
        shelf={{ instanceLabels: labels, collapsedGroups: ['Packs'] }}
      />,
    );
    expect(screen.queryByRole('button', { name: /Install 1/ })).toBeNull();
    expect(screen.getByRole('button', { name: /New installation/ })).toBeVisible();
  });
});
