// The Noto fonts' notice (OFL 1.1) for About: the packages share one license text and
// differ only in their copyright line, so the lines come first and the text once.
import notoLicense from '@fontsource-variable/noto-sans/LICENSE?raw';
import arabicLicense from '@fontsource-variable/noto-sans-arabic/LICENSE?raw';
import bengaliLicense from '@fontsource-variable/noto-sans-bengali/LICENSE?raw';
import devanagariLicense from '@fontsource-variable/noto-sans-devanagari/LICENSE?raw';
import georgianLicense from '@fontsource-variable/noto-sans-georgian/LICENSE?raw';
import gujaratiLicense from '@fontsource-variable/noto-sans-gujarati/LICENSE?raw';
import hebrewLicense from '@fontsource-variable/noto-sans-hebrew/LICENSE?raw';
import khmerLicense from '@fontsource-variable/noto-sans-khmer/LICENSE?raw';
import laoLicense from '@fontsource-variable/noto-sans-lao/LICENSE?raw';
import malayalamLicense from '@fontsource-variable/noto-sans-malayalam/LICENSE?raw';
import myanmarLicense from '@fontsource-variable/noto-sans-myanmar/LICENSE?raw';
import sinhalaLicense from '@fontsource-variable/noto-sans-sinhala/LICENSE?raw';
import tamilLicense from '@fontsource-variable/noto-sans-tamil/LICENSE?raw';
import teluguLicense from '@fontsource-variable/noto-sans-telugu/LICENSE?raw';
import thaiLicense from '@fontsource-variable/noto-sans-thai/LICENSE?raw';

const all = [
  notoLicense,
  arabicLicense,
  bengaliLicense,
  devanagariLicense,
  georgianLicense,
  gujaratiLicense,
  hebrewLicense,
  khmerLicense,
  laoLicense,
  malayalamLicense,
  myanmarLicense,
  sinhalaLicense,
  tamilLicense,
  teluguLicense,
  thaiLicense,
];
const firstLine = (text: string) => text.split('\n', 1)[0] ?? '';

export const notoLicenses = [
  ...new Set(all.map(firstLine)),
  all[0]?.slice(firstLine(all[0]).length) ?? '',
].join('\n');
