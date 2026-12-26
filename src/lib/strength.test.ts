import { describe, expect, it } from 'vitest';
import { checkPasswordStrength } from './strength';

describe('checkPasswordStrength', () => {
  it('rejects short passwords', () => {
    const r = checkPasswordStrength('a1!');
    expect(r.ok).toBe(false);
    expect(r.label).toBe('弱');
    expect(r.hint).toContain('8');
  });

  it('rejects long single-variety passwords', () => {
    const r = checkPasswordStrength('abcdefgh');
    expect(r.ok).toBe(false);
    expect(r.label).toBe('弱');
  });

  it('rates two-variety 8+ char passwords as medium', () => {
    const r = checkPasswordStrength('abcdefgh1');
    expect(r.ok).toBe(true);
    expect(r.label).toBe('中');
  });

  it('rates three-variety 12+ char passwords as strong', () => {
    const r = checkPasswordStrength('Abcdefghijkl1');
    expect(r.ok).toBe(true);
    expect(r.label).toBe('强');
  });

  it('rates two-variety long passwords as medium even with symbols', () => {
    // lowercase + symbol = 2 varieties — below the strong threshold.
    const r = checkPasswordStrength('correct horse!');
    expect(r.ok).toBe(true);
    expect(r.label).toBe('中');
  });
});
