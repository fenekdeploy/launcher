import mark from '../../../../shared/brand/mark.svg?raw';
import { qrOf, qrSvgOf } from '../../../lib/qr';

/** The code as an SVG with our logo in the middle (level H keeps it readable). */
export function serverQrSvg(link: string, size: number, title: string): string | null {
  const matrix = qrOf(link, undefined, 'H');
  return matrix === null ? null : qrSvgOf(matrix, size, title, mark);
}
