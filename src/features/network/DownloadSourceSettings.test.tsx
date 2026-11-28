import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import { snapshotFixture } from '../../test/fixtures';
import { DownloadSourceSettings } from './DownloadSourceSettings';
import { sourceNames } from './sourceNames';

describe('DownloadSourceSettings', () => {
  it('switches the download source and says which sites the mirror stands in for', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    render(
      <DownloadSourceSettings
        settings={snapshotFixture().settings}
        mirroredHosts={[
          'maven.minecraftforge.net',
          'piston-data.mojang.com',
          'libraries.minecraft.net',
        ]}
        publicMirror={false}
      />,
    );
    expect(screen.getByRole('radio', { name: /Automatic/ })).toBeChecked();
    expect(
      screen.getByText(
        'Down or slower than the mirror right now: Forge, Mojang. Downloading from the launcher’s mirror instead.',
      ),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: /Mirror first/ }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { downloadSource: 'mirror_first' } },
      });
    });
  });

  it('turns the public mirrors off and on, and off with original sites only', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const settings = snapshotFixture().settings;
    const { rerender } = render(
      <DownloadSourceSettings settings={settings} mirroredHosts={[]} publicMirror />,
    );
    const toggle = screen.getByRole('switch', { name: /Public mirrors of game files/ });
    expect(toggle).toBeChecked();
    expect(screen.getByText('Some game files come from BMCLAPI, a public mirror.')).toBeVisible();
    fireEvent.click(toggle);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { publicMirrors: false } },
      });
    });
    rerender(
      <DownloadSourceSettings
        settings={{ ...settings, downloadSource: 'origin_only' }}
        mirroredHosts={[]}
        publicMirror
      />,
    );
    const off = screen.getByRole('switch', { name: /Public mirrors of game files/ });
    expect(off).not.toBeChecked();
    expect(off).toBeDisabled();
    expect(
      screen.getByText('Off while downloads only come from the original sites.'),
    ).toBeVisible();
    expect(screen.queryByText(/a public mirror\./)).toBeNull();
  });

  it('names each site once', () => {
    expect(
      sourceNames([
        'api.adoptium.net',
        'github.com',
        'meta.fabricmc.net',
        'maven.fabricmc.net',
        'maven.quiltmc.org',
        'maven.neoforged.net',
        'example.org',
      ]),
    ).toEqual(['Adoptium (Java)', 'Fabric', 'Quilt', 'NeoForge', 'example.org']);
  });
});
