import { describe, expect, it } from 'vitest';
import { formatTs, errMsg, errCode, localDayStart, localDayEnd, tsToMs, filterLogs } from './api';

describe('formatTs', () => {
  it('parses unix: epoch seconds into local time', () => {
    const out = formatTs('unix:0');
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
    const secs = 1798185600;
    const d = new Date(secs * 1000);
    const pad = (n: number) => String(n).padStart(2, '0');
    const expected = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
    expect(formatTs(`unix:${secs}`)).toBe(expected);
  });
});

describe('errMsg — structured error (N1)', () => {
  it('extracts message from {code,message} payload', () => {
    const payload = { code: 'wrong_password', message: '主密码错误（剩余尝试次数：3）' };
    expect(errMsg(payload)).toBe('主密码错误（剩余尝试次数：3）');
  });

  it('extracts message from {code,message} throttled payload', () => {
    const payload = { code: 'throttled', message: '尝试次数过多，请 30 秒后再试' };
    expect(errMsg(payload)).toBe('尝试次数过多，请 30 秒后再试');
  });

  it('falls back gracefully for plain strings', () => {
    expect(errMsg('操作失败')).toBe('操作失败');
  });

  it('falls back for Error objects', () => {
    expect(errMsg(new Error('something broke'))).toBe('something broke');
  });

  it('returns default message for null/undefined', () => {
    expect(errMsg(null)).toBe('操作失败');
    expect(errMsg(undefined)).toBe('操作失败');
  });
});

describe('errCode — structured error (N1)', () => {
  it('extracts code from structured payload', () => {
    expect(errCode({ code: 'file_exists', message: '…' })).toBe('file_exists');
    expect(errCode({ code: 'locked', message: '…' })).toBe('locked');
  });

  it('returns empty string for non-structured values', () => {
    expect(errCode('some string')).toBe('');
    expect(errCode(new Error('x'))).toBe('');
    expect(errCode(null)).toBe('');
  });
});

describe('localDayStart / localDayEnd', () => {
  it('parses YYYY-MM-DD as local midnight', () => {
    const d = new Date(localDayStart('2026-12-18'));
    expect(d.getFullYear()).toBe(2026);
    expect(d.getMonth()).toBe(11); // 0-indexed
    expect(d.getDate()).toBe(18);
    expect(d.getHours()).toBe(0);
    expect(d.getMinutes()).toBe(0);
  });

  it('localDayEnd is 23:59:59.999 of the same day', () => {
    const d = new Date(localDayEnd('2026-12-18'));
    expect(d.getDate()).toBe(18);
    expect(d.getHours()).toBe(23);
    expect(d.getMinutes()).toBe(59);
    expect(d.getSeconds()).toBe(59);
  });

  it('end is strictly after start of the same day', () => {
    expect(localDayEnd('2026-12-18')).toBeGreaterThan(localDayStart('2026-12-18'));
  });

  it('returns 0 / Infinity for invalid input', () => {
    expect(localDayStart('invalid')).toBe(0);
    expect(localDayEnd('bad')).toBe(Infinity);
  });
});

describe('tsToMs', () => {
  it('parses unix: format', () => {
    expect(tsToMs('unix:1766044800')).toBe(1766044800000);
  });
  it('parses ISO-8601 fallback', () => {
    const ms = tsToMs('2026-12-18T00:00:00.000Z');
    expect(typeof ms).toBe('number');
    expect(ms).toBeGreaterThan(0);
  });
  it('returns null for unparseable input', () => {
    expect(tsToMs('unix:notanumber')).toBeNull();
    expect(tsToMs('garbage')).toBeNull();
  });
});

describe('filterLogs', () => {
  const make = (ts: string, action = 'unlocked') =>
    ({ ts, action, detail: '', label: '' });

  // Three entries spread across different days
  const day17 = `unix:${Math.floor(new Date(2026, 11, 17).getTime() / 1000)}`;
  const day18 = `unix:${Math.floor(new Date(2026, 11, 18).getTime() / 1000)}`;
  const day19 = `unix:${Math.floor(new Date(2026, 11, 19).getTime() / 1000)}`;
  const logs = [make(day17), make(day18, 'entry_added'), make(day19)];

  it('no filters returns all in reverse order', () => {
    const r = filterLogs(logs, 'all', '', '');
    expect(r).toHaveLength(3);
    // newest first
    expect(r[0].ts).toBe(day19);
  });

  it('only dateFrom filters out earlier entries', () => {
    const r = filterLogs(logs, 'all', '2026-12-18', '');
    expect(r).toHaveLength(2);
    expect(r.some(l => l.ts === day17)).toBe(false);
  });

  it('only dateTo filters out later entries', () => {
    const r = filterLogs(logs, 'all', '', '2026-12-18');
    expect(r).toHaveLength(2);
    expect(r.some(l => l.ts === day19)).toBe(false);
  });

  it('both dateFrom and dateTo narrows to single day', () => {
    const r = filterLogs(logs, 'all', '2026-12-18', '2026-12-18');
    expect(r).toHaveLength(1);
    expect(r[0].ts).toBe(day18);
  });

  it('action filter works independently', () => {
    const r = filterLogs(logs, 'entry_added', '', '');
    expect(r).toHaveLength(1);
    expect(r[0].action).toBe('entry_added');
  });

  it('action filter combined with date', () => {
    // entry_added is on day18; asking for day19 should return nothing
    const r = filterLogs(logs, 'entry_added', '2026-12-19', '');
    expect(r).toHaveLength(0);
  });

  it('unparseable timestamp excluded when date filter is active', () => {
    const bad = [make('garbage'), make(day18)];
    const r = filterLogs(bad, 'all', '2026-12-18', '2026-12-18');
    expect(r).toHaveLength(1); // garbage excluded
  });

  it('unparseable timestamp included when no date filter', () => {
    const bad = [make('garbage'), make(day18)];
    const r = filterLogs(bad, 'all', '', '');
    expect(r).toHaveLength(2); // garbage included
  });
});
