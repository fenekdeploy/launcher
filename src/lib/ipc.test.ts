import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import { BACKEND_EVENT_NAMES } from './contracts';
import {
  describeIpcError,
  emailNotConfirmed,
  ipc,
  isLauncherError,
  subscribeBackendEvents,
} from './ipc';
import { strings } from './strings';

describe('describeIpcError', () => {
  it('uses the message of a typed backend error', () => {
    const error = { code: 'APP_BUSY', message: 'Busy.', retryable: true, diagnosticId: 'd' };
    expect(isLauncherError(error)).toBe(true);
    expect(describeIpcError(error)).toBe('Busy.');
  });

  it('passes through string rejections and Error messages', () => {
    expect(describeIpcError('not allowed')).toBe('not allowed');
    expect(describeIpcError('Command install_rosetta not allowed by ACL')).toBe(
      strings.bootstrap.refused,
    );
    expect(describeIpcError('Command missing_one not found')).toBe(strings.bootstrap.refused);
    expect(describeIpcError(new Error('boom'))).toBe('boom');
  });

  it('falls back to a generic message for unknown values', () => {
    expect(describeIpcError(undefined)).toBe('The launcher core didn’t respond.');
    expect(describeIpcError({})).toBe('The launcher core didn’t respond.');
    expect(describeIpcError('')).toBe('The launcher core didn’t respond.');
  });
});

describe('emailNotConfirmed', () => {
  const core = (safeDetails?: Record<string, string>) => ({
    code: 'AUTH_FORBIDDEN',
    message: 'No.',
    retryable: false,
    diagnosticId: 'd',
    safeDetails,
  });

  it('knows the refusal as a problem word and as a core error', () => {
    expect(emailNotConfirmed('email_not_confirmed')).toBe(true);
    expect(emailNotConfirmed(core({ refusal: 'email_not_confirmed' }))).toBe(true);
  });

  it('is false for anything else', () => {
    for (const other of [
      'signed_out',
      'email',
      'EMAIL_NOT_CONFIRMED',
      undefined,
      null,
      {},
      core(),
      core({ refusal: 'other' }),
      core({ catalogError: 'email_not_confirmed' }),
      { safeDetails: { refusal: 'email_not_confirmed' } },
    ]) {
      expect(emailNotConfirmed(other)).toBe(false);
    }
  });
});

describe('mutating commands', () => {
  it('wrap payloads in a MutationRequest with a request id', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return null;
    });
    await ipc.createInstance({ displayName: 'A', versionId: '1.21.1' }, 'req-1');
    await ipc.setAppSettings({ theme: 'dark' });
    expect(calls[0]).toEqual({
      cmd: 'create_instance',
      args: { request: { requestId: 'req-1', payload: { displayName: 'A', versionId: '1.21.1' } } },
    });
    const second = calls[1]?.args as { request: { requestId: string } };
    expect(second.request.requestId).toMatch(/^[0-9a-f-]{36}$/);
  });
});

describe('subscribeBackendEvents', () => {
  it('registers one listener per event and removes them with the last subscriber', async () => {
    const commands: string[] = [];
    mockIPC((cmd) => {
      commands.push(cmd);
      return commands.length;
    });
    const first = subscribeBackendEvents(() => undefined);
    const second = subscribeBackendEvents(() => undefined);
    await Promise.all([first.ready, second.ready]);
    const listens = () => commands.filter((c) => c === 'plugin:event|listen').length;
    const unlistens = () => commands.filter((c) => c === 'plugin:event|unlisten').length;
    expect(listens()).toBe(BACKEND_EVENT_NAMES.length);

    first.unsubscribe();
    first.unsubscribe();
    await Promise.resolve();
    expect(unlistens()).toBe(0);

    second.unsubscribe();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(unlistens()).toBe(BACKEND_EVENT_NAMES.length);
  });
});

describe('the first screen', () => {
  it('holds the extras until the screen is drawn, the screen’s own calls never', async () => {
    vi.resetModules();
    const fresh = await import('./ipc');
    const asked: string[] = [];
    mockIPC((cmd) => {
      asked.push(cmd);
      return cmd === 'earn_view' ? {} : null;
    });
    const earn = fresh.ipc.earnView(false);
    await fresh.ipc.getAppSnapshot();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(asked).toEqual(['get_app_snapshot']);
    fresh.firstScreenDrawn();
    await earn;
    expect(asked).toEqual(['get_app_snapshot', 'earn_view']);
  });

  it('lets them go after a while when no screen is drawn', async () => {
    vi.useFakeTimers();
    try {
      vi.resetModules();
      const fresh = await import('./ipc');
      const asked: string[] = [];
      mockIPC((cmd) => {
        asked.push(cmd);
        return null;
      });
      const voice = fresh.ipc.voiceState();
      await vi.advanceTimersByTimeAsync(2900);
      expect(asked).toEqual([]);
      await vi.advanceTimersByTimeAsync(200);
      await voice;
      expect(asked).toEqual(['voice_state']);
    } finally {
      vi.useRealTimers();
    }
  });
});
