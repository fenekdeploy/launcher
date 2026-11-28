import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { PhoneJava } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { PhoneJavas } from './PhoneJavas';

const four: PhoneJava[] = [
  {
    major: 8,
    state: 'downloaded',
    javaVersion: '1.8.0_482',
    bytes: 95 * 1024 * 1024,
    installations: 2,
  },
  {
    major: 17,
    state: 'offered',
    javaVersion: '17.0.21',
    bytes: 44 * 1024 * 1024,
    installations: 0,
  },
  { major: 21, state: 'unavailable', javaVersion: null, bytes: null, installations: 0 },
  { major: 25, state: 'builtin', javaVersion: null, bytes: null, installations: 1 },
];

describe('PhoneJavas', () => {
  it('lists the four Javas and removes a downloaded one', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'phone_javas') return four;
      if (cmd === 'remove_phone_java') {
        return [{ ...four[0], state: 'offered', bytes: 40 * 1024 * 1024 }, ...four.slice(1)];
      }
      return null;
    });
    render(<PhoneJavas instances={[instanceFixture()]} />);
    expect(await screen.findByText(/Downloaded · 95/)).toBeVisible();
    expect(screen.getByText(/2 installations/)).toBeVisible();
    expect(screen.getByText(/Downloads when needed · 44/)).toBeVisible();
    expect(screen.getByText(/Coming in an app update/)).toBeVisible();
    expect(screen.getByText(/Built into the app · 1 installation/)).toBeVisible();
    // Only the downloaded one has Remove.
    fireEvent.click(screen.getByRole('button', { name: 'Remove' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'remove_phone_java')?.args).toEqual({
        payload: { major: 8 },
      });
    });
    expect(await screen.findByText(/Downloads when needed · 40/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Remove' })).toBeNull();
  });
});
