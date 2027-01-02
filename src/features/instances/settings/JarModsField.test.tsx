import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { createRef } from 'react';
import { describe, expect, it, vi } from 'vitest';
import type { JarModsView } from '../../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../../test/fixtures';
import { InstanceSettings } from '../InstanceSettings';

const old = instanceFixture({ displayName: 'Beta', versionId: 'b1.7.3' });
const none: JarModsView = { offered: true, fixed: [], own: [] };
const two: JarModsView = {
  offered: true,
  fixed: [{ kind: 'forge', version: '1.0.6' }],
  own: [
    { sha1: 'a'.repeat(40), name: 'ModLoader.zip', size: 90_000, known: 'ModLoader b1.7.3' },
    { sha1: 'b'.repeat(40), name: 'TooManyItems.zip', size: 60_000, known: null },
  ],
};

function show(first: JarModsView, answers: Record<string, () => unknown> = {}) {
  const calls: string[] = [];
  mockIPC((cmd) => {
    calls.push(cmd);
    if (answers[cmd] !== undefined) return answers[cmd]();
    return cmd === 'instance_jar_mods' ? first : null;
  });
  render(
    <InstanceSettings
      instance={old}
      memory={snapshotFixture().memory}
      queued={false}
      headingRef={createRef<HTMLHeadingElement>()}
      onBack={vi.fn()}
    />,
  );
  return calls;
}
const field = () => screen.findByRole('group', { name: 'Jar mods' });

describe('JarModsField', () => {
  it('adds the first archive, and says why one could not be added', async () => {
    let tries = 0;
    show(none, {
      instance_jar_mods_add: () => {
        tries += 1;
        if (tries === 1) throw new Error('The file is not an archive.');
        return two;
      },
    });
    const own = await field();
    expect(within(own).queryByRole('list')).toBeNull();
    fireEvent.click(within(own).getByRole('button', { name: /Add/ }));
    expect(await within(own).findByRole('alert')).toBeVisible();
    fireEvent.click(within(own).getByRole('button', { name: /Add/ }));
    expect(await within(own).findByText('ModLoader b1.7.3')).toBeVisible();
    expect(within(own).queryByRole('alert')).toBeNull();
  });

  it('moves and removes the own ones, never the loader’s', async () => {
    const calls = show(two, {
      instance_jar_mods_move: () => ({ ...two, own: [...two.own].reverse() }),
      instance_jar_mods_remove: () => ({ ...two, own: two.own.slice(1) }),
    });
    const own = await field();
    const remove = () => within(own).getByRole('button', { name: /Remove ModLoader/ });
    expect(within(own).getAllByRole('listitem')).toHaveLength(3);
    expect(within(own).getAllByRole('button', { name: /ModLoader/ })).toHaveLength(3);
    fireEvent.click(within(own).getByRole('button', { name: 'Move TooManyItems.zip up' }));
    await waitFor(() => {
      expect(within(own).getAllByRole('listitem')[1]).toHaveTextContent('TooManyItems');
      expect(remove()).not.toHaveAttribute('aria-disabled');
    });
    fireEvent.click(remove());
    await waitFor(() => {
      expect(within(own).getAllByRole('listitem')).toHaveLength(2);
    });
    expect(calls).toContain('instance_jar_mods_remove');
  });

  it('asks before an archive the catalog does not know', async () => {
    show(none, {
      instance_jar_mods_add: () => ({
        ...none,
        pendingSafety: {
          token: 'tok-1',
          instanceId: old.id,
          level: 'unverified',
          sandboxOffered: true,
          offlineSandboxOffered: true,
          files: [
            {
              name: 'OldMod.zip',
              bytes: 84_000,
              sha1: 'c'.repeat(40),
              level: 'unverified',
              findings: [],
              inCatalog: false,
              hasProgram: false,
            },
          ],
        },
      }),
    });
    fireEvent.click(within(await field()).getByRole('button', { name: /Add/ }));
    expect(await screen.findByRole('dialog')).toHaveTextContent('OldMod.zip');
  });
});
