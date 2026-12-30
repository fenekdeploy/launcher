import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { OpenedAnswer } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { askOpened } from './askOpened';
import { OpenedSheet } from './OpenedSheet';
import { installationsFor } from './installationsFor';

const vanilla = instanceFixture({
  id: '11111111-1111-4111-8111-111111111111',
  displayName: 'Vanilla',
  versionId: '1.21.4',
});
const fabric = instanceFixture({
  id: '22222222-2222-4222-8222-222222222222',
  displayName: 'Modded',
  versionId: '1.21.1',
  loader: { kind: 'fabric', version: '0.16.0' },
});
const quilt = instanceFixture({
  id: '33333333-3333-4333-8333-333333333333',
  displayName: 'Quilted',
  versionId: '1.21.1',
  loader: { kind: 'quilt', version: '0.27.0' },
});
const SHA = 'a'.repeat(40);

function file(fields: Partial<Extract<OpenedAnswer, { problem: 'file' }>>): OpenedAnswer {
  return {
    problem: 'file',
    name: 'sodium.jar',
    bytes: 2048,
    kind: 'mod',
    loader: 'fabric',
    sha1: SHA,
    pack: null,
    inCatalog: false,
    ...fields,
  };
}

function opened(answer: OpenedAnswer | null) {
  const calls: { cmd: string; args: unknown }[] = [];
  let given = false;
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'phone_opened_file') {
      // Once, as the core gives it.
      if (given) return null;
      given = true;
      return answer;
    }
    if (cmd === 'phone_opened_add') return 'sodium.jar';
    return null;
  });
  return calls;
}

describe('OpenedSheet', () => {
  it('asks again when the import dialog hands a file over', async () => {
    let waits: OpenedAnswer | null = null;
    mockIPC((cmd) => (cmd === 'phone_opened_file' ? waits : null));
    render(
      <OpenedSheet
        instances={[vanilla]}
        onOpenPack={() => undefined}
        onOpenSkins={() => undefined}
      />,
    );
    waits = file({ name: 'Home.zip', kind: 'world', loader: null });
    askOpened();
    expect(await screen.findByRole('button', { name: 'Add world' })).toBeInTheDocument();
    waits = { problem: 'bedrockWorld' };
    askOpened();
    expect(await screen.findByText(/Java Edition can’t open it/)).toBeInTheDocument();
  });

  it('puts a mod only where the player presses, a fitting installation first', async () => {
    const calls = opened(file({}));
    render(
      <OpenedSheet
        instances={[vanilla, fabric]}
        onOpenPack={() => undefined}
        onOpenSkins={() => undefined}
      />,
    );
    expect(await screen.findByText(/sodium\.jar, 2/)).toBeInTheDocument();
    expect(screen.getByText('Not from the catalog')).toBeInTheDocument();
    expect(screen.getByRole('radio', { name: /^Modded/ })).toBeChecked();
    expect(calls.some((c) => c.cmd === 'phone_opened_add')).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'Add mod' }));
    expect(await screen.findByText('Added as sodium.jar.')).toBeInTheDocument();
    expect(calls.find((c) => c.cmd === 'phone_opened_add')?.args).toEqual({
      sha1: SHA,
      instanceId: fabric.id,
    });
  });

  it('opens a modpack the catalog knows there, and says so of one it does not', async () => {
    opened(
      file({
        kind: 'pack',
        loader: null,
        name: 'pack.mrpack',
        pack: { projectId: 'P1', title: 'Fabulous' },
      }),
    );
    let pack: string | null = null;
    const { unmount } = render(
      <OpenedSheet
        instances={[vanilla]}
        onOpenPack={(id) => {
          pack = id;
        }}
        onOpenSkins={() => undefined}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Open the modpack in the catalog' }));
    await waitFor(() => {
      expect(pack).toBe('P1');
    });
    unmount();
    opened(file({ kind: 'pack', loader: null, name: 'pack.mrpack' }));
    render(
      <OpenedSheet
        instances={[vanilla]}
        onOpenPack={() => undefined}
        onOpenSkins={() => undefined}
      />,
    );
    expect(await screen.findByText(/This modpack isn’t in the/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Open the modpack in the catalog' })).toBeNull();
  });

  it('says plainly when a file is not one the launcher opens, and drops a cancelled one', async () => {
    opened({ problem: 'notOpened' });
    const { unmount } = render(
      <OpenedSheet
        instances={[vanilla]}
        onOpenPack={() => undefined}
        onOpenSkins={() => undefined}
      />,
    );
    expect(
      await screen.findByText("The launcher can't open this kind of file."),
    ).toBeInTheDocument();
    unmount();
    const calls = opened(file({ kind: 'world', loader: null, name: 'Base.zip' }));
    render(
      <OpenedSheet instances={[]} onOpenPack={() => undefined} onOpenSkins={() => undefined} />,
    );
    expect(await screen.findByText('Create an installation first.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'phone_opened_drop')).toBe(true);
    });
  });

  it('adds a shader pack into the chosen installation', async () => {
    const calls = opened(
      file({
        kind: 'shaderPack',
        loader: null,
        name: 'BSL.zip',
      }),
    );
    render(
      <OpenedSheet
        instances={[vanilla, fabric]}
        onOpenPack={() => undefined}
        onOpenSkins={() => undefined}
      />,
    );
    expect(await screen.findByText(/Shader pack/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Add shader pack' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'phone_opened_add')).toBe(true);
    });
  });

  it('lists Quilt with Fabric for a Fabric mod', () => {
    expect(installationsFor([vanilla, quilt, fabric], 'fabric').map((i) => i.displayName)).toEqual([
      'Quilted',
      'Modded',
      'Vanilla',
    ]);
    expect(installationsFor([vanilla, fabric], null).map((i) => i.displayName)).toEqual([
      'Vanilla',
      'Modded',
    ]);
  });

  it('blocks harmful files and shows structural risk findings from the unified safety gate', async () => {
    opened(
      file({
        name: 'evil.jar',
        safety: {
          name: 'evil.jar',
          bytes: 2048,
          sha1: SHA,
          level: 'blocked',
          findings: [],
          inCatalog: false,
          hasProgram: false,
        },
      }),
    );
    const { unmount } = render(
      <OpenedSheet
        instances={[vanilla, fabric]}
        onOpenPack={() => undefined}
        onOpenSkins={() => undefined}
      />,
    );
    expect(await screen.findByText(/on the list of harmful mods/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Add mod' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Add anyway' })).toBeNull();
    unmount();

    opened(
      file({
        name: 'risky.jar',
        safety: {
          name: 'risky.jar',
          bytes: 2048,
          sha1: SHA,
          level: 'structuralRisk',
          findings: [{ kind: 'embeddedProgram', entry: 'bin/drop.exe' }],
          inCatalog: false,
          hasProgram: true,
        },
      }),
    );
    render(
      <OpenedSheet
        instances={[vanilla, fabric]}
        onOpenPack={() => undefined}
        onOpenSkins={() => undefined}
      />,
    );
    expect(
      await screen.findByText('Built-in program or script (bin/drop.exe)'),
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Cancel' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Add anyway' })).toBeInTheDocument();
  });
});
