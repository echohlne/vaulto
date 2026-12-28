// Shared password-strength classifier used by the master-password screens
// and the generator preview. Kept dependency-free so vitest can import it.

export interface StrengthResult {
  ok: boolean;
  hint: string;
  label: string;
  color: string;
  /** Strength-bar fill width, kept beside the label so the template never
   *  re-derives grading levels from label strings. */
  width: string;
}

/** ASCII symbol classification — mirrors Rust `!c.is_ascii_alphanumeric() && c.is_ascii()`,
 *  so non-ASCII characters (e.g. Chinese) never count as symbol variety. */
function hasAsciiSymbol(pw: string): boolean {
  for (let i = 0; i < pw.length; i++) {
    const c = pw.charCodeAt(i);
    if (c <= 0x7f && !/[A-Za-z0-9]/.test(pw[i])) return true;
  }
  return false;
}

export function checkPasswordStrength(pw: string): StrengthResult {
  const hasUpper = /[A-Z]/.test(pw);
  const hasLower = /[a-z]/.test(pw);
  const hasDigit = /[0-9]/.test(pw);
  const hasSymbol = hasAsciiSymbol(pw);
  const variety = [hasUpper, hasLower, hasDigit, hasSymbol].filter(Boolean).length;
  // Use Unicode code-point count ([...pw].length) to match Rust chars().count()
  // so passwords containing emoji or multi-byte chars pass the same threshold (S7).
  const len = [...pw].length;
  if (len < 12 || variety < 2) {
    return {
      ok: false,
      hint: '主密码至少 12 位，且需包含大小写、数字或符号中的至少 2 种',
      label: '弱',
      color: '#dc2626',
      width: '33%',
    };
  }
  if (len < 16 || variety < 3) {
    return { ok: true, hint: '', label: '中', color: '#d97706', width: '66%' };
  }
  return { ok: true, hint: '', label: '强', color: '#16a34a', width: '100%' };
}
