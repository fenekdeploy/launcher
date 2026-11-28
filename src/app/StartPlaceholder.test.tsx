import { render } from '@testing-library/react';
import indexHtml from '../../index.html?raw';
import { StartBar, StartScreen } from './StartPlaceholder';

function fromIndex(selector: string): Element {
  const page = new DOMParser().parseFromString(indexHtml, 'text/html');
  const element = page.querySelector(selector);
  if (element === null) throw new Error(`index.html has no ${selector}`);
  return element;
}

describe('start placeholder', () => {
  it("shows the launcher's loading before the interface: the mark and the crafting grid", () => {
    expect(fromIndex('.boot .boot-mark').getAttribute('src')).toBe('./shared/brand/mark.svg');
    expect(fromIndex('.boot .boot-grid').children).toHaveLength(9);
  });

  it('is hidden from assistive technology', () => {
    expect(fromIndex('.boot').getAttribute('aria-hidden')).toBe('true');
    const { container } = render(
      <>
        <StartScreen />
        <StartBar />
      </>,
    );
    for (const element of Array.from(container.children)) {
      expect(element).toHaveAttribute('aria-hidden', 'true');
    }
  });
});
