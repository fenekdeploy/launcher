import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { strings } from '../../../lib/strings';
import type { Picture } from './picture';
import { type EditorStart, SkinEditor } from './SkinEditor';
import { blankSkin } from './template';

// The test page draws nothing: the editor's own figure then says it needs WebGL.
beforeEach(() => {
  Element.prototype.scrollIntoView = () => undefined;
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      disconnect() {}
    },
  );
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
  vi.spyOn(HTMLCanvasElement.prototype, 'toDataURL').mockReturnValue('data:image/png;base64,iVBO');
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const t = strings.accounts.skins.editor;

function show(start: Partial<EditorStart> = {}) {
  const picture: Picture = blankSkin(64, false);
  const onSave = vi.fn();
  render(
    <SkinEditor
      texts={t}
      start={{ picture, slim: false, name: 'Fox', ...start }}
      busy={false}
      time={() => '12:00'}
      onDownload={vi.fn()}
      onSave={onSave}
    />,
  );
  return onSave;
}

describe('SkinEditor', () => {
  it('shows its tools, the parts with both layers, and the settings of each tool', () => {
    show({ notes: ['legacy', 'shrunk'] });
    expect(screen.getByText(t.opened.legacy)).toBeVisible();
    for (const tool of [t.eraser, t.fill, t.picker, t.pencil])
      fireEvent.click(screen.getByRole('button', { name: tool }));
    fireEvent.click(screen.getByRole('button', { name: `Help: ${t.keys}` }));
    expect(screen.getByRole('tooltip')).toHaveTextContent(t.keysHint);
    expect(screen.getAllByText(t.partNames.leftLeg)[0]).toBeVisible();
  });

  it('paints glow in place of colour', () => {
    show();
    fireEvent.click(screen.getByRole('radio', { name: t.glow.title }));
    expect(screen.getByText(t.glow.none)).toBeVisible();
  });

  it('opens another skin or a draft', () => {
    show();
    fireEvent.click(screen.getByRole('button', { name: t.more }));
    fireEvent.click(screen.getByRole('menuitem', { name: t.openMenu }));
    const menu = screen.getByRole('region', { name: t.openMenu });
    expect(within(menu).getByText(t.noDrafts)).toBeVisible();
  });

  it('makes an animation of repeated frames and plays it', async () => {
    show();
    fireEvent.click(screen.getByRole('button', { name: t.frames.repeat }));
    await waitFor(() => {
      expect(
        within(screen.getByRole('list', { name: t.frames.list })).getAllByRole('listitem'),
      ).toHaveLength(2);
    });
    fireEvent.click(screen.getByRole('button', { name: t.frames.play }));
    expect(screen.getByRole('button', { name: t.frames.pause })).toBeVisible();
  });

  it('asks before the arms or the size change what is drawn', () => {
    show();
    fireEvent.click(screen.getByRole('radio', { name: t.slim }));
    expect(screen.getByText(t.armsHint)).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: '128' }));
    fireEvent.click(screen.getByRole('radio', { name: '64' }));
    expect(screen.getByRole('button', { name: 'Make it 64' })).toBeVisible();
  });
});
