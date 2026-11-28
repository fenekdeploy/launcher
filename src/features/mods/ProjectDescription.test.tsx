import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { DocNode, ModsProject, ModsReview, ModsTranslation } from '../../lib/contracts';
import { ProjectDescription } from './ProjectDescription';

const text = (words: string): DocNode[] => [{ k: 'p', c: [{ k: 'text', text: words }] }];

const project: ModsProject = {
  id: '00000000-0000-4000-8000-000000000001',
  kind: 'mod',
  slug: 'create',
  title: 'Create',
  summary: 'Aesthetic technology',
  body: text('English words'),
  license: 'MIT',
  icon: null,
  clientSide: 'required',
  serverSide: 'required',
  status: 'ready',
  downloads: 1,
  followers: 0,
  published: 0,
  updated: 0,
  goneAt: null,
  authors: [],
  categories: [],
  categoryIds: [],
  sources: [{ source: 'modrinth', url: null }],
  gallery: [],
};

const machine = (partial = false): ModsTranslation => ({
  state: 'machine',
  lang: 'ru',
  summary: 'Эстетичные технологии',
  body: text('Русские слова'),
  partial,
  at: 1_800_000_000,
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const review: ModsReview = {
  at: 1_800_000_000,
  lang: 'en',
  summary: 'Our short words.',
  sections: [
    {
      heading: 'What it adds',
      list: false,
      claims: [
        { text: 'It adds <b>gears</b>.', lead: true },
        { text: 'They turn.', lead: false },
      ],
      pictures: [
        {
          caption: 'A gear',
          after: 0,
          thumb: 'https://files-mods.lapi.sh/i/a.jpg',
          full: 'https://files-mods.lapi.sh/i/b.jpg',
          anim: null,
        },
      ],
      tables: [],
    },
  ],
  table: [{ label: 'Frames', plain: '60', with: '58', change: '-3%', clear: true, tone: 'worse' }],
  tableAt: 0,
};

describe('ProjectDescription', () => {
  it('shows our review first and the author’s text behind the switch', () => {
    const authors = {
      ...project,
      gallery: [
        {
          url: 'https://files-mods.lapi.sh/i/c.jpg',
          thumb: 'https://files-mods.lapi.sh/i/c.jpg',
          title: 'The author’s picture',
          description: '',
        },
      ],
    };
    render(<ProjectDescription project={authors} review={review} onLink={vi.fn()} />);
    expect(screen.getByRole('radio', { name: 'Review' }).getAttribute('aria-checked')).toBe('true');
    expect(screen.getByText('Our short words.')).toBeDefined();
    // Text stays text.
    expect(screen.getByText('It adds <b>gears</b>.').tagName).toBe('STRONG');
    expect(screen.getByText('A gear')).toBeDefined();
    expect(screen.getByText('-3%')).toBeDefined();
    expect(screen.queryByText('English words')).toBeNull();
    fireEvent.click(screen.getByRole('radio', { name: 'From the author' }));
    expect(screen.getByText('English words')).toBeDefined();
    expect(screen.queryByText('Our short words.')).toBeNull();
    // Our pictures stand in for the author's gallery.
    expect(screen.getByRole('button', { name: /A gear/ })).toBeDefined();
    expect(screen.queryByRole('button', { name: /The author’s picture/ })).toBeNull();
  });

  it('shows the author’s text alone without a review', () => {
    render(<ProjectDescription project={project} onLink={vi.fn()} />);
    expect(screen.queryByRole('radio', { name: 'Review' })).toBeNull();
    expect(screen.getByText('English words')).toBeDefined();
  });

  it('shows a machine translation, marked, with the original a click away', () => {
    render(
      <ProjectDescription project={{ ...project, translation: machine() }} onLink={vi.fn()} />,
    );
    expect(screen.getByText('Русские слова').closest('[lang]')?.getAttribute('lang')).toBe('ru');
    expect(screen.getByText('Machine translation')).toBeDefined();
    expect(screen.queryByText('English words')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Show original' }));
    expect(screen.getByText('English words')).toBeDefined();
    expect(screen.queryByText('Русские слова')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Show translation' }));
    expect(screen.getByText('Русские слова')).toBeDefined();
  });

  it('says when some of the translation stayed untranslated', () => {
    render(
      <ProjectDescription project={{ ...project, translation: machine(true) }} onLink={vi.fn()} />,
    );
    expect(screen.getByText('Machine translation, some parts are still in English')).toBeDefined();
  });

  it('says nothing without a translation', () => {
    render(<ProjectDescription project={{ ...project, translation: null }} onLink={vi.fn()} />);
    expect(screen.getByText('English words')).toBeDefined();
    expect(screen.queryByText('Machine translation')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Show original' })).toBeNull();
  });

  it('waits for a translation being made, and offers it without replacing the text', async () => {
    vi.useFakeTimers();
    let asks = 0;
    mockIPC((cmd, args) => {
      if (cmd !== 'mods_project') return null;
      asks += 1;
      expect((args as { project: string }).project).toBe(project.id);
      return {
        ...project,
        translation: asks < 2 ? { ...machine(), state: 'pending', body: [] } : machine(),
      };
    });
    const pending: ModsTranslation = { ...machine(), state: 'pending', summary: '', body: [] };
    render(<ProjectDescription project={{ ...project, translation: pending }} onLink={vi.fn()} />);
    expect(screen.getByText('Translating the description…')).toBeDefined();
    expect(asks).toBe(0);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(asks).toBe(1);
    expect(screen.getByText('Translating the description…')).toBeDefined();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(asks).toBe(2);
    // The player was reading the original: it stays until they ask for the translation.
    expect(screen.getByText('English words')).toBeDefined();
    expect(screen.getByText('Translation ready')).toBeDefined();
    fireEvent.click(screen.getByRole('button', { name: 'Show translation' }));
    expect(screen.getByText('Русские слова')).toBeDefined();
    expect(screen.getByText('Machine translation')).toBeDefined();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(60_000);
    });
    expect(asks).toBe(2);
  });

  it('stops asking after three minutes, or when the catalog cannot be reached', async () => {
    vi.useFakeTimers();
    let asks = 0;
    let failAt = 3;
    mockIPC((cmd) => {
      if (cmd !== 'mods_project') return null;
      asks += 1;
      if (asks === failAt) throw new Error('offline');
      return { ...project, translation: { ...machine(), state: 'pending', body: [] } };
    });
    const pending: ModsTranslation = { ...machine(), state: 'pending', summary: '', body: [] };
    const wait = async (steps: number) => {
      for (let n = 0; n < steps; n += 1) {
        await act(async () => {
          await vi.advanceTimersByTimeAsync(10_000);
        });
      }
    };
    render(<ProjectDescription project={{ ...project, translation: pending }} onLink={vi.fn()} />);
    await wait(10);
    expect(asks).toBe(3);
    expect(screen.queryByText('Translating the description…')).toBeNull();
    expect(screen.getByText('English words')).toBeDefined();
    cleanup();

    asks = 0;
    failAt = 0;
    render(<ProjectDescription project={{ ...project, translation: pending }} onLink={vi.fn()} />);
    await wait(30);
    expect(asks).toBe(18);
    expect(screen.queryByText('Translating the description…')).toBeNull();
  });
});
