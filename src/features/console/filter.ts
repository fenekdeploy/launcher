import { holds, type Row } from './rows';

/** Which rows show. */
export interface Filter {
  source: 'all' | 'launcher' | 'game';
  level: 'all' | 'warn' | 'error';
  query: string;
}

export const EVERYTHING: Filter = { source: 'all', level: 'all', query: '' };

/** The words looked for, as `holds` takes them. */
export const needleOf = (filter: Filter) => filter.query.trim().toLowerCase();

export function filtered(rows: readonly Row[], filter: Filter): readonly Row[] {
  const needle = needleOf(filter);
  if (filter.source === 'all' && filter.level === 'all' && needle === '') return rows;
  return rows.filter(
    (row) =>
      (filter.source === 'all' || row.first.source === filter.source) &&
      (filter.level === 'all' ||
        (filter.level === 'warn' ? row.level !== 'info' : row.level === 'error')) &&
      (needle === '' || holds(row, needle)),
  );
}

/** The time of a line, by the second; a copied line has the milliseconds too. */
export function clock(at: string): string {
  const date = new Date(at);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}
