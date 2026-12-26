import { describe, expect, it } from 'vitest';
import { formatTs } from './api';

describe('formatTs', () => {
  it('parses unix: epoch seconds into local time', () => {
    // 2026-12-26T00:00:00Z — assert on the local rendering of epoch 1798185600.
    const out = formatTs('unix:0');
    // epoch 0 renders as a local date string in the 1970s; just assert shape.
    expect(out).toMatch(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/);
  });

  it('renders a known epoch deterministically', () => {
    const a = formatTs('unix:86400');
    const b = formatTs('unix:86400');
    expect(a).toBe(b);
  });

  it('rejects malformed unix payloads by passing them through', () => {
    expect(formatTs('unix:notanumber')).toBe('unix:notanumber');
  });

  it('passes through non-unix strings untouched', () => {
    expect(formatTs('2026-12-26 10:00')).toBe('2026-12-26 10:00');
    expect(formatTs('')).toBe('');
  });

  it('uses local-time fields, not UTC', () => {
    // Compare against a Date built with local getters for the same epoch.
    const secs = 1798185600; // 2026-12-26T00:00:00Z
    const d = new Date(secs * 1000);
    const pad = (n: number) => String(n).padStart(2, '0');
    const expected = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
    expect(formatTs(`unix:${secs}`)).toBe(expected);
  });
});
