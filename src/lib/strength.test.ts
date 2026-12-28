import { describe, expect, it } from 'vitest';
import { checkPasswordStrength } from './strength';

describe('checkPasswordStrength', () => {
  it('rejects short passwords', () => {
    const r = checkPasswordStrength('a1!');
    expect(r.ok).toBe(false);
    expect(r.label).toBe('弱');
    expect(r.hint).toContain('12');
    expect(r.width).toBe('33%');
  });

  it('rejects single-variety passwords under 12 chars', () => {
    const r = checkPasswordStrength('abcdefgh');
    expect(r.ok).toBe(false);
    expect(r.label).toBe('弱');
  });

  it('rejects two-variety passwords under 12 chars', () => {
    const r = checkPasswordStrength('abcdefgh1');
    expect(r.ok).toBe(false);
    expect(r.label).toBe('弱');
  });

  it('accepts two-variety 12+ char passwords as medium', () => {
    const r = checkPasswordStrength('abcdefghijkl1');
    expect(r.ok).toBe(true);
    expect(r.label).toBe('中');
    expect(r.width).toBe('66%');
  });

  it('rates three-variety 16+ char passwords as strong', () => {
    const r = checkPasswordStrength('Abcdefghijklmno1');
    expect(r.ok).toBe(true);
    expect(r.label).toBe('强');
    expect(r.width).toBe('100%');
  });

  it('rates two-variety long passwords as medium', () => {
    // lowercase + ASCII symbol (space counts) = 2 varieties, 14 chars
    const r = checkPasswordStrength('correct horse!');
    expect(r.ok).toBe(true);
    expect(r.label).toBe('中');
  });

  it('non-ASCII chars (Chinese) do NOT count as symbol variety', () => {
    // 12 chars but only one variety (lowercase + non-ASCII, non-ASCII excluded)
    const r = checkPasswordStrength('abcdefghijk中');
    expect(r.ok).toBe(false);
    expect(r.label).toBe('弱');
  });

  it('ASCII space counts as symbol variety', () => {
    // lowercase + space = 2 varieties, 12 chars
    const r = checkPasswordStrength('abcdefghijk ');
    expect(r.ok).toBe(true);
  });

  it('emoji counts as one code point, matching Rust chars().count() (S7)', () => {
    // '🔑' is one Unicode code point but pw.length === 2 (UTF-16 surrogate pair).
    // 11 ASCII lower + 1 emoji = 12 code points; with digit variety added → ok.
    const r = checkPasswordStrength('abcdefghijk1🔑');
    // 13 code points, two varieties → medium (not weak)
    expect(r.ok).toBe(true);
  });
});
