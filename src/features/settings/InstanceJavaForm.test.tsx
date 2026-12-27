import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { JavaCheck } from '../../lib/contracts';
import type { ComponentProps } from 'react';
import { SaveGroup } from '../../components/SaveGroup';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { InstanceJavaForm as Form } from './InstanceJavaForm';

/** The form under its section's bar, as Settings → Installations shows it. */
function InstanceJavaForm(props: ComponentProps<typeof Form>) {
  return (
    <SaveGroup>
      <Form {...props} />
    </SaveGroup>
  );
}

const installed = instanceFixture({
  health: 'ready',
  java: { provider: 'mojang', major: 21, release: '21.0.7' },
});

function backend(check: Partial<JavaCheck> = {}) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'check_java') {
      return {
        path: '/opt/jdk-17/bin/java',
        javaVersion: '17.0.9',
        major: 17,
        vendor: 'Eclipse Adoptium',
        arch: 'amd64',
        requiredMajor: 21,
        issues: ['older'],
        ...check,
      } satisfies JavaCheck;
    }
    if (cmd === 'set_instance_java') return installed;
    if (cmd === 'repair_instance') return { operationId: 'op-1' };
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    return null;
  });
  return calls;
}

const saved = (calls: { cmd: string; args: unknown }[]) =>
  calls.filter((c) => c.cmd === 'set_instance_java').at(-1)?.args;

describe('InstanceJavaForm', () => {
  it('switches the private runtime source and offers the repair that downloads it', async () => {
    const calls = backend();
    const { rerender } = render(<InstanceJavaForm instance={installed} />);
    expect(screen.getByText('Current: Mojang · Java 21 (21.0.7)')).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: /from Eclipse Temurin/ }));
    fireEvent.change(screen.getByLabelText('JVM options'), {
      target: { value: '-XX:+UseG1GC' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(saved(calls)).toMatchObject({
        request: {
          payload: {
            java: { kind: 'managed', provider: 'temurin' },
            jvmArguments: '-XX:+UseG1GC',
            acceptIssues: false,
          },
        },
      });
    });
    rerender(<InstanceJavaForm instance={{ ...installed, javaProvider: 'temurin' }} />);
    expect(
      screen.getByText(/Java from Eclipse Temurin \(Adoptium\) will be downloaded/),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Repair now' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'repair_instance')).toBe(true);
    });
  });

  it('warns about an unsuitable Java and saves it only after confirmation', async () => {
    const calls = backend();
    render(<InstanceJavaForm instance={installed} />);
    fireEvent.click(screen.getByRole('radio', { name: /My own Java/ }));
    fireEvent.change(screen.getByLabelText('Path to the Java program'), {
      target: { value: '/opt/jdk-17/bin/java' },
    });
    const path = screen.getByLabelText('Path to the Java program');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    // The warnings ask: the focus goes to their Cancel, and back to the path when
    // they go. The bar keeps the change.
    expect(await screen.findByText(/older than Java 21, which the game needs/)).toBeVisible();
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
    });
    expect(screen.getByText('Unsaved changes')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(path).toHaveFocus();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/older than Java 21, which the game needs/)).toBeVisible();
    expect(
      screen.getByText('Java 17.0.9 (Eclipse Adoptium, amd64). The game is made for Java 21.'),
    ).toBeVisible();
    expect(calls.some((c) => c.cmd === 'set_instance_java')).toBe(false);
    const useAnyway = screen.getByRole('button', { name: 'Use anyway' });
    useAnyway.focus();
    fireEvent.click(useAnyway);
    await waitFor(() => {
      expect(saved(calls)).toMatchObject({
        request: {
          payload: {
            java: { kind: 'custom', path: '/opt/jdk-17/bin/java' },
            acceptIssues: true,
          },
        },
      });
    });
    expect(await screen.findByText('Saved')).toBeVisible();
  });

  it("puts the launcher's own Java back and empties the options", async () => {
    const calls = backend();
    render(
      <InstanceJavaForm
        instance={{
          ...installed,
          jvmArguments: '-XX:+UseZGC',
          customJava: {
            path: '/opt/jdk-25/bin/java',
            javaVersion: '25.0.1',
            major: 25,
            accepted: [],
          },
        }}
        defaultProvider="temurin"
      />,
    );
    fireEvent.click(
      screen.getByRole('button', {
        name: 'Reset to The launcher’s own Java from Eclipse Temurin (Adoptium)',
      }),
    );
    expect(screen.getByRole('radio', { name: /from Eclipse Temurin/ })).toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: 'Reset to empty' }));
    expect(screen.getByLabelText('JVM options')).toHaveValue('');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(saved(calls)).toMatchObject({
        request: { payload: { java: { kind: 'managed', provider: 'temurin' }, jvmArguments: '' } },
      });
    });
  });

  it('saves a matching Java without asking', async () => {
    const calls = backend({ major: 21, javaVersion: '21.0.5', issues: [] });
    render(<InstanceJavaForm instance={installed} />);
    fireEvent.click(screen.getByRole('radio', { name: /My own Java/ }));
    fireEvent.change(screen.getByLabelText('Path to the Java program'), {
      target: { value: '/opt/jdk-17/bin/java' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(saved(calls)).toMatchObject({ request: { payload: { acceptIssues: false } } });
    });
    expect(screen.queryByRole('button', { name: 'Use anyway' })).toBeNull();
  });

  it('shows the chosen Java and its accepted warning', () => {
    backend();
    render(
      <InstanceJavaForm
        instance={{
          ...installed,
          customJava: {
            path: '/opt/jdk-25/bin/java',
            javaVersion: '25.0.1',
            major: 25,
            accepted: ['newer'],
          },
        }}
      />,
    );
    expect(screen.getByText('Current: Your own Java 25.0.1')).toBeVisible();
    expect(screen.getByRole('radio', { name: /My own Java/ })).toBeChecked();
    expect(screen.getByLabelText('Path to the Java program')).toHaveValue('/opt/jdk-25/bin/java');
    expect(screen.getByText(/newer than Java 21/)).toBeVisible();
    // Another path is not the Java whose warning was accepted.
    fireEvent.change(screen.getByLabelText('Path to the Java program'), {
      target: { value: '/opt/jdk-21/bin/java' },
    });
    expect(screen.queryByText(/newer than Java 21/)).toBeNull();
  });

  it('shows the source from Settings for an installation not installed yet', () => {
    backend();
    render(<InstanceJavaForm instance={instanceFixture()} defaultProvider="temurin" />);
    expect(screen.getByRole('radio', { name: /Temurin/ })).toBeChecked();
  });

  it('asks to install first before choosing an own Java', () => {
    backend();
    render(<InstanceJavaForm instance={instanceFixture()} />);
    expect(screen.getByRole('radio', { name: /My own Java/ })).toBeDisabled();
    expect(screen.getByText(/Install this version first/)).toBeVisible();
  });

  it("chooses one of the phone's Javas and repairs to put it in", async () => {
    const agent = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Linux; Android 15)');
    const phone = instanceFixture({
      health: 'ready',
      java: { provider: 'mojang', major: 8, release: 'app-8u482-1', phone: true },
    });
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'phone_java_choice') return { asks: 8, auto: 8, newer: [17, 21, 25] };
      if (cmd === 'use_launcher_java') return phone;
      if (cmd === 'repair_instance') return { operationId: 'op-1' };
      return null;
    });
    render(<InstanceJavaForm instance={phone} />);
    expect(screen.getByText('Current: Java 8 for your phone')).toBeVisible();
    // No source to choose and no own Java on a phone.
    expect(screen.queryByRole('radio', { name: /Temurin/ })).toBeNull();
    expect(screen.queryByRole('radio', { name: /My own Java/ })).toBeNull();
    expect(await screen.findByRole('radio', { name: /Auto: Java 8/ })).toBeChecked();
    fireEvent.click(screen.getByRole('radio', { name: 'Java 17' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.map((c) => c.cmd)).toContain('repair_instance');
    });
    expect(calls.find((c) => c.cmd === 'use_launcher_java')?.args).toMatchObject({
      request: { payload: { instanceId: phone.id, major: 17 } },
    });
    expect(calls.some((c) => c.cmd === 'set_instance_java')).toBe(false);
    agent.mockRestore();
  });
});
