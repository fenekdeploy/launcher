import { type RefObject, useEffect, useState } from 'react';

/** True once the element has come into view, or within `ahead` of it in the list that
 * scrolls it; at once where that cannot be told. */
export function useSeen(element: RefObject<HTMLElement | null>, ahead = '0px'): boolean {
  const [seen, setSeen] = useState(() => typeof IntersectionObserver === 'undefined');
  useEffect(() => {
    const node = element.current;
    if (seen || node === null) return;
    const options: IntersectionObserverInit & { scrollMargin: string } = { scrollMargin: ahead };
    const observer = new IntersectionObserver((records) => {
      if (records.some((record) => record.isIntersecting)) setSeen(true);
    }, options);
    observer.observe(node);
    return () => {
      observer.disconnect();
    };
  }, [element, seen, ahead]);
  return seen;
}
