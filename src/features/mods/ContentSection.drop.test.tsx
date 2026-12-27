import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { ModsContentDropReport } from '../../lib/contracts';
import { dropOn } from '../../test/fileDrop';
import { instanceFixture } from '../../test/fixtures';
import { ContentSection } from './ContentSection';

const fabric = instanceFixture({
  id: '22222222-2222-4222-8222-222222222222',
  displayName: 'Modded',
  versionId: '1.21.1',
  loader: { kind: 'fabric', version: '0.16.0' },
});

function setup(dropReport: ModsContentDropReport) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      switch (cmd) {
        case 'mods_content':
          return { items: [], pack: null };
        case 'mods_content_drop':
          return dropReport;
        case 'mods_import_report':
          return null;
        case 'mods_folder_check':
          return {
            problems: [],
            unused: [],
            own: [],
          };
        case 'mods_identify':
          return [];
        case 'mods_harmful':
          return [];
        case 'mods_kept_at':
          return null;
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  const rendered = render(
    <ContentSection
      instance={fabric}
      onOpen={() => undefined}
      onUpdate={() => undefined}
      onBrowse={() => undefined}
      onShare={() => undefined}
      onShareFile={() => undefined}
      revision={0}
    />,
  );
  return { calls, ...rendered };
}

describe('ContentSection desktop drag-and-drop', () => {
  it('highlights on file drag, drops files through the core, reloads and shows a dismissible notice', async () => {
    const { calls, container } = setup({
      added: ['sodium.jar', 'jei-forge.jar'],
      wrongLoader: ['jei-forge.jar'],
      blocked: ['evil.jar'],
      unsupported: ['readme.txt'],
    });
    await screen.findByText('Open mods folder');
    const root = container.firstElementChild as HTMLElement;

    // Folders alone are ignored.
    await dropOn(root, { items: 1, folders: 1, zips: 0 }, { hold: true });
    expect(root).not.toHaveAttribute('data-over');
    expect(screen.queryByText('Drop to add mods, resource packs or shaders')).toBeNull();

    // Dragging files shows the drop highlight and hint.
    await dropOn(root, { items: 4, folders: 0, zips: 1 }, { hold: true });
    expect(root).toHaveAttribute('data-over', 'true');
    expect(screen.getByText('Drop to add mods, resource packs or shaders')).toBeVisible();

    const contentBefore = calls.filter((c) => c.cmd === 'mods_content').length;
    await dropOn(root, { items: 4, folders: 0, zips: 1 });

    expect(await screen.findByText(/Added 2 files:/)).toBeVisible();
    expect(screen.getByText(/made for a different mod loader:/)).toBeVisible();
    expect(screen.getByText(/Blocked as harmful by the catalog:/)).toBeVisible();
    expect(screen.getByText(/Skipped unsupported file:/)).toBeVisible();

    expect(calls.filter((c) => c.cmd === 'mods_content_drop')).toEqual([
      { cmd: 'mods_content_drop', args: { instanceId: fabric.id } },
    ]);
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'mods_content').length).toBeGreaterThan(contentBefore);
    });

    // Notice can be dismissed.
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByText(/Added 2 files:/)).toBeNull();
  });

  it('opens ModSafetyDialog when dropped files are staged and commits after confirmation', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC(
      (cmd, args) => {
        calls.push({ cmd, args });
        switch (cmd) {
          case 'mods_content':
            return { items: [], pack: null };
          case 'mods_content_drop':
            return {
              added: [],
              blocked: [],
              wrongLoader: [],
              unsupported: [],
              pending: {
                token: 'drop-tok-1',
                instanceId: fabric.id,
                level: 'unverified',
                sandboxOffered: true,
                offlineSandboxOffered: true,
                files: [
                  {
                    name: 'custom.jar',
                    bytes: 4096,
                    sha1: 'a'.repeat(40),
                    level: 'unverified',
                    findings: [],
                    inCatalog: false,
                    hasProgram: false,
                  },
                ],
              },
            };
          case 'mods_safety_confirm':
            return {
              kind: 'contentDrop',
              report: {
                added: ['custom.jar'],
                blocked: [],
                wrongLoader: [],
                unsupported: [],
              },
            };
          case 'mods_import_report':
            return null;
          case 'mods_folder_check':
            return { problems: [], unused: [], own: [] };
          case 'mods_identify':
            return [];
          case 'mods_harmful':
            return [];
          case 'mods_kept_at':
            return null;
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );

    const { container } = render(
      <ContentSection
        instance={fabric}
        onOpen={() => undefined}
        onUpdate={() => undefined}
        onBrowse={() => undefined}
        onShare={() => undefined}
        onShareFile={() => undefined}
        revision={0}
      />,
    );
    await screen.findByText('Open mods folder');
    const root = container.firstElementChild as HTMLElement;

    await dropOn(root, { items: 1, folders: 0, zips: 1 });

    expect(
      await screen.findByRole('dialog', { name: 'Mod not from the catalog' }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Turn on sandbox and add' }));

    expect(await screen.findByText(/Added:.*custom\.jar/)).toBeVisible();
    expect(calls.find((c) => c.cmd === 'mods_safety_confirm')?.args).toEqual({
      token: 'drop-tok-1',
      choice: 'enableSandbox',
    });
  });

  it('still tells what happened to the other dropped files when the safety question is cancelled', async () => {
    const calls: string[] = [];
    mockIPC(
      (cmd) => {
        calls.push(cmd);
        switch (cmd) {
          case 'mods_content':
            return { items: [], pack: null };
          case 'mods_content_drop':
            return {
              added: ['sodium.jar'],
              blocked: ['evil.jar'],
              wrongLoader: [],
              unsupported: [],
              pending: {
                token: 'drop-tok-2',
                instanceId: fabric.id,
                level: 'unverified',
                sandboxOffered: true,
                offlineSandboxOffered: true,
                files: [
                  {
                    name: 'custom.jar',
                    bytes: 4096,
                    sha1: 'b'.repeat(40),
                    level: 'unverified',
                    findings: [],
                    inCatalog: false,
                    hasProgram: false,
                  },
                ],
              },
            };
          case 'mods_safety_confirm':
            return { kind: 'cancelled' };
          case 'mods_folder_check':
            return { problems: [], unused: [], own: [] };
          case 'mods_identify':
          case 'mods_harmful':
            return [];
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    const { container } = render(
      <ContentSection
        instance={fabric}
        onOpen={() => undefined}
        onUpdate={() => undefined}
        onBrowse={() => undefined}
        onShare={() => undefined}
        onShareFile={() => undefined}
        revision={0}
      />,
    );
    await screen.findByText('Open mods folder');
    await dropOn(container.firstElementChild as HTMLElement, { items: 3, folders: 0, zips: 3 });
    const dialog = await screen.findByRole('dialog', { name: 'Mod not from the catalog' });
    expect(screen.queryByText(/Blocked as harmful by the catalog:/)).toBeNull();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
    expect(await screen.findByText(/Blocked as harmful by the catalog:/)).toBeVisible();
    expect(screen.getByText(/sodium\.jar/)).toBeVisible();
    expect(calls).toContain('mods_safety_confirm');
  });
});
