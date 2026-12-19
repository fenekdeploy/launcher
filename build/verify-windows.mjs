#!/usr/bin/env node
// Compares Windows programs the developers signed with the public build's (VERIFY.md).
// Node 18 or later, on any system; it changes no file.
//
//   node build/verify-windows.mjs same <signed.exe> <unsigned.exe>
//     The signed program is the unsigned one with an Authenticode signature added and
//     nothing else: the same bytes, but for the header's checksum and the entry that
//     points at the signature, then at most 7 zero bytes, then the signature itself:
//     one WIN_CERTIFICATE holding one PKCS#7 SignedData, then at most 7 zero bytes, so
//     nothing rides in the signature table that the signature does not cover.
//     The one other change allowed is the mark Tauri's bundler writes into the program it
//     packages: "__TAURI_BUNDLE_TYPE_VAR_UNK" becomes "..._NSS" (the NSIS package), so
//     the program can tell how it was installed. The public build's package carries the
//     same mark; the program the build leaves beside it does not.
//   node build/verify-windows.mjs holds <installer.exe> <package.exe>
//     The installer carries the package inside, byte for byte.
//
// Prints "same" or "holds" and ends with 0, or says what differs and ends with 1.
import { readFileSync } from 'node:fs';

function fail(message) {
  console.error(`verify-windows: ${message}`);
  process.exit(1);
}

// Where a PE file keeps its checksum and its signature's directory entry, and the
// signature table the entry points at (offset and size; 0 and 0 when unsigned).
function layout(bytes, name) {
  if (bytes.length < 0x40 || bytes.readUInt16LE(0) !== 0x5a4d)
    fail(`${name} is not a Windows program`);
  const pe = bytes.readUInt32LE(0x3c);
  if (pe + 26 > bytes.length || bytes.readUInt32LE(pe) !== 0x4550) fail(`${name} has no PE header`);
  const optional = pe + 24;
  const magic = bytes.readUInt16LE(optional);
  const directories = magic === 0x20b ? optional + 112 : magic === 0x10b ? optional + 96 : -1;
  if (directories < 0) fail(`${name} has an unknown optional header`);
  if (directories > bytes.length) fail(`${name} is cut short`);
  const count = bytes.readUInt32LE(directories - 4);
  if (count < 5) fail(`${name} has no certificate directory`);
  const entry = directories + 4 * 8;
  if (entry + 8 > bytes.length) fail(`${name} is cut short`);
  return {
    checksum: optional + 64,
    entry,
    offset: bytes.readUInt32LE(entry),
    size: bytes.readUInt32LE(entry + 4),
  };
}

// The signature table holds one WIN_CERTIFICATE (revision 2.0, PKCS#7 SignedData) whose
// DER SEQUENCE ends the table but for at most 7 zero bytes: Windows checks only the first
// signature and ignores bytes after it, so anything more could be carried unchecked.
function oneSignature(table, name) {
  if (table.length < 8 + 2) fail(`${name}'s signature table is cut short`);
  const length = table.readUInt32LE(0);
  if (table.readUInt16LE(4) !== 0x0200 || table.readUInt16LE(6) !== 0x0002)
    fail(`${name}'s signature is not a PKCS#7 Authenticode signature`);
  if (length < 8 + 2 || length > table.length) fail(`${name}'s signature has a wrong length`);
  const der = table.subarray(8, length);
  if (der[0] !== 0x30) fail(`${name}'s signature is not a DER sequence`);
  let size;
  let head;
  if (der[1] < 0x80) {
    size = der[1];
    head = 2;
  } else {
    const n = der[1] & 0x7f;
    if (n === 0 || n > 4 || der.length < 2 + n) fail(`${name}'s signature has a wrong DER length`);
    size = 0;
    for (let i = 0; i < n; i += 1) size = size * 256 + der[2 + i];
    head = 2 + n;
  }
  const end = 8 + head + size;
  if (end > length) fail(`${name}'s signature is longer than its table entry`);
  if (table.length - end > 7) fail(`${name} carries more than its signature in the table`);
  if (table.subarray(end).some((b) => b !== 0)) fail(`${name} carries bytes after its signature`);
}

// Where the unsigned program holds Tauri's package-type mark, if it holds it once.
const MARK = Buffer.from('__TAURI_BUNDLE_TYPE_VAR_');
const UNKNOWN = Buffer.concat([MARK, Buffer.from('UNK')]);
function markAt(bytes) {
  const at = bytes.indexOf(UNKNOWN);
  if (at < 0) return -1;
  if (bytes.indexOf(UNKNOWN, at + 1) >= 0)
    fail('the unsigned program holds the package-type mark twice');
  return at + MARK.length;
}

// The bytes with the checksum and the certificate entry set to zero.
function blanked(bytes, at) {
  const copy = Buffer.from(bytes);
  copy.fill(0, at.checksum, at.checksum + 4);
  copy.fill(0, at.entry, at.entry + 8);
  return copy;
}

function same(signedPath, unsignedPath) {
  const signed = readFileSync(signedPath);
  const unsigned = readFileSync(unsignedPath);
  const s = layout(signed, signedPath);
  const u = layout(unsigned, unsignedPath);
  if (u.offset !== 0 || u.size !== 0) fail(`${unsignedPath} is already signed`);
  if (s.offset === 0 || s.size === 0) fail(`${signedPath} has no signature`);
  if (s.offset + s.size !== signed.length) fail(`${signedPath} has bytes after its signature`);
  if (s.offset < unsigned.length || s.offset - unsigned.length > 7) {
    fail(`${signedPath}'s signature does not start where ${unsignedPath} ends`);
  }
  if (s.checksum !== u.checksum || s.entry !== u.entry)
    fail('the two programs have different headers');
  const head = blanked(signed.subarray(0, unsigned.length), s);
  const plain = blanked(unsigned, u);
  const mark = markAt(unsigned);
  if (mark >= 0 && head.subarray(mark, mark + 3).toString('latin1') === 'NSS') {
    plain.write('NSS', mark, 'latin1');
  }
  if (!head.equals(plain)) fail(`${signedPath} differs from ${unsignedPath} outside the signature`);
  if (signed.subarray(unsigned.length, s.offset).some((b) => b !== 0)) {
    fail(`${signedPath} has more than padding before its signature`);
  }
  oneSignature(signed.subarray(s.offset), signedPath);
  console.log('same');
}

function holds(outerPath, innerPath) {
  const outer = readFileSync(outerPath);
  const inner = readFileSync(innerPath);
  if (inner.length === 0 || outer.indexOf(inner) < 0)
    fail(`${outerPath} does not carry ${innerPath}`);
  console.log('holds');
}

const [mode, a, b] = process.argv.slice(2);
if (!a || !b)
  fail(
    'usage: verify-windows.mjs same <signed.exe> <unsigned.exe> | holds <installer.exe> <package.exe>',
  );
if (mode === 'same') same(a, b);
else if (mode === 'holds') holds(a, b);
else fail(`unknown check: ${mode}`);
