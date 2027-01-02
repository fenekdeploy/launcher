import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { InstanceLabel } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { SettingsView } from './SettingsView';

const labels: InstanceLabel[] = [
  { id: 'l1', name: 'With friends', color: 'green' },
  { id: 'l2', name: 'Shaders', color: 'blue' },
];

function show(own: InstanceLabel[], fail = false) {
  const sent: unknown[] = [];
  mockIPC((cmd, args) => {
    if (cmd !== 'set_instance_labels') return null;
    sent.push((args as { request: { payload: unknown } }).request.payload);
    if (fail) throw new Error('The labels could not be saved.');
    return own;
  });
  const snapshot = snapshotFixture({
    instances: [instanceFixture({ labels: ['l1'] })],
  });
  render(
    <SettingsView
      snapshot={{ ...snapshot, settings: { ...snapshot.settings, instanceLabels: own } }}
      section="installations"
      onSection={() => undefined}
    />,
  );
  return sent;
}

describe('LabelsSettings', () => {
  it('says where labels come from while there are none', () => {
    show([]);
    expect(screen.getByRole('heading', { name: 'Labels' })).toBeVisible();
    expect(screen.getByText(/^No labels yet/)).toBeVisible();
  });

  it('refuses a name another label has', () => {
    const sent = show(labels);
    const name = screen.getByDisplayValue('Shaders');
    fireEvent.change(name, { target: { value: 'with friends' } });
    expect(name).toHaveAttribute('aria-invalid', 'true');
    expect(screen.getByText('A label with this name already exists.')).toBeVisible();
    fireEvent.blur(name);
    expect(sent).toEqual([]);
  });

  it('asks before a delete, and says why it failed', async () => {
    const sent = show(labels, true);
    const [first] = screen.getAllByRole('button', { name: 'Delete' });
    if (first === undefined) throw new Error('no Delete');
    fireEvent.click(first);
    expect(sent).toEqual([]);
    const question = screen.getByRole('alertdialog', { name: 'With friends' });
    expect(question).toHaveTextContent('off 1 installation');
    fireEvent.click(within(question).getByRole('button', { name: 'Delete' }));
    await waitFor(() => {
      expect(sent).toHaveLength(1);
    });
    expect(await screen.findByText(/could not be saved/)).toBeVisible();
  });
});
