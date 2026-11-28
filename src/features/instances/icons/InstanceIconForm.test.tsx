import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import { instanceFixture, snapshotFixture } from '../../../test/fixtures';
import { InstanceIconForm } from './InstanceIconForm';

function recording(extra: (cmd: string) => unknown = () => null) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'set_instance_icon') return instanceFixture();
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    return extra(cmd);
  });
  return calls;
}

const sent = (calls: { cmd: string; args: unknown }[]) =>
  calls.filter((c) => c.cmd === 'set_instance_icon').map((c) => c.args);

describe('InstanceIconForm', () => {
  it('says the launcher chose the picture and saves a chosen one on its ground', async () => {
    const calls = recording();
    const instance = instanceFixture({ loader: { kind: 'fabric', version: '0.16.14' } });
    render(<InstanceIconForm instance={instance} />);
    expect(screen.getByText('Chosen by the launcher: Spool')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Anvil' }));
    await waitFor(() => {
      expect(sent(calls)).toMatchObject([
        {
          request: {
            payload: {
              instanceId: instance.id,
              icon: { kind: 'art', key: 'anvil', ground: '#eef2ec' },
            },
          },
        },
      ]);
    });
  });

  it('changes only the ground of a chosen picture and goes back to the launcher’s choice', async () => {
    const calls = recording();
    const instance = instanceFixture({ icon: { kind: 'art', key: 'sand', ground: '#eef2ec' } });
    const { container } = render(<InstanceIconForm instance={instance} />);
    expect(screen.getByText('Current: Sand')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Sand' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: 'Light' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Lilac' }));
    await waitFor(() => {
      expect(sent(calls)).toHaveLength(1);
    });
    // A choice made while the last one is still being saved is not taken.
    await waitFor(() => {
      expect(container.querySelector('[aria-busy]')).toBeNull();
    });
    fireEvent.click(screen.getByRole('button', { name: 'Choose for me' }));
    await waitFor(() => {
      expect(sent(calls)).toMatchObject([
        { request: { payload: { icon: { kind: 'art', key: 'sand', ground: '#e7e2f4' } } } },
        { request: { payload: { icon: { kind: 'auto' } } } },
      ]);
    });
  });

  it('picks any colour from its own panel or by its code, and closes on Escape', async () => {
    const calls = recording();
    const instance = instanceFixture({ icon: { kind: 'art', key: 'sand', ground: '#eef2ec' } });
    render(<InstanceIconForm instance={instance} />);
    const palette = screen.getByRole('button', { name: 'Any colour' });
    expect(palette).toHaveAttribute('aria-expanded', 'false');
    expect(palette).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(palette);
    const panel = await screen.findByRole('dialog', { name: 'Any colour' });
    const code = within(panel).getByRole('textbox', { name: 'Colour code' });
    expect(code).toHaveFocus();
    // Junk is refused before anything is sent.
    for (const junk of ['#12345g', 'red', '#1234', '"><img src=x>']) {
      fireEvent.change(code, { target: { value: junk } });
      expect(within(panel).getByRole('button', { name: 'Done' })).toBeDisabled();
    }
    fireEvent.change(code, { target: { value: 'F0A' } });
    expect(code).not.toHaveAttribute('aria-invalid');
    fireEvent.click(within(panel).getByRole('button', { name: 'Done' }));
    await waitFor(() => {
      expect(sent(calls)).toMatchObject([
        { request: { payload: { icon: { kind: 'art', key: 'sand', ground: '#ff00aa' } } } },
      ]);
    });
    expect(screen.queryByRole('dialog', { name: 'Any colour' })).toBeNull();
    expect(palette).toHaveFocus();
    // The palette waits while the colour is being saved.
    await waitFor(() => {
      expect(palette).toBeEnabled();
    });

    fireEvent.click(palette);
    const colours = within(await screen.findByRole('dialog', { name: 'Any colour' })).getAllByRole(
      'button',
      { pressed: false },
    );
    expect(colours.length).toBeGreaterThanOrEqual(48);
    fireEvent.keyDown(colours[0] as HTMLElement, { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: 'Any colour' })).toBeNull();
    fireEvent.click(palette);
    const first = within(await screen.findByRole('dialog', { name: 'Any colour' })).getAllByRole(
      'button',
    )[0] as HTMLElement;
    const name = first.getAttribute('aria-label');
    expect(name).toMatch(/^#[0-9a-f]{6}$/);
    fireEvent.click(first);
    await waitFor(() => {
      expect(sent(calls)).toHaveLength(2);
    });
    expect(sent(calls)[1]).toMatchObject({
      request: { payload: { icon: { kind: 'art', key: 'sand', ground: name } } },
    });
  });

  it('refuses a picture file over 5 MB without sending it', () => {
    const calls = recording();
    const { container } = render(<InstanceIconForm instance={instanceFixture()} />);
    const input = container.querySelector('input[type="file"]') as HTMLInputElement;
    const big = new File([new Uint8Array(5 * 1024 * 1024 + 1)], 'big.png', { type: 'image/png' });
    fireEvent.change(input, { target: { files: [big] } });
    expect(screen.getByText('This picture is over 5 MB.')).toBeInTheDocument();
    expect(sent(calls)).toHaveLength(0);
  });

  it('offers only this installation’s worlds that have a picture', async () => {
    const instance = instanceFixture();
    recording((cmd) =>
      cmd === 'worlds_importable'
        ? [
            {
              instanceId: instance.id,
              instanceName: 'x',
              minecraft: '1.21.1',
              loader: null,
              saves: ['Island', 'No picture', 'Bad'],
              sizes: [1, 1, 1],
              icons: ['data:image/png;base64,iVBORw0KGgo=', null, 'javascript:alert(1)'],
            },
            {
              instanceId: 'other',
              instanceName: 'y',
              minecraft: '1.21.1',
              loader: null,
              saves: ['Elsewhere'],
              sizes: [1],
              icons: ['data:image/png;base64,iVBORw0KGgo='],
            },
          ]
        : null,
    );
    render(<InstanceIconForm instance={instance} />);
    fireEvent.click(screen.getByRole('button', { name: 'World picture' }));
    const list = await screen.findByRole('list', { name: 'Worlds in this installation' });
    expect(list.querySelectorAll('li')).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'Island' })).toBeInTheDocument();
  });
});
