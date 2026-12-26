// Shared password-strength classifier used by the master-password screens
// and the generator preview. Kept dependency-free so vitest can import it.

export interface StrengthResult {
  ok: boolean;
  hint: string;
  label: string;
  color: string;
}

export function checkPasswordStrength(pw: string): StrengthResult {
  const hasUpper = /[A-Z]/.test(pw);
  const hasLower = /[a-z]/.test(pw);
  const hasDigit = /[0-9]/.test(pw);
  const hasSymbol = /[^A-Za-z0-9]/.test(pw);
  const variety = [hasUpper, hasLower, hasDigit, hasSymbol].filter(Boolean).length;
  if (pw.length < 8 || variety < 2) {
    return {
      ok: false,
      hint: '主密码至少 8 位，且需包含大小写、数字或符号中的至少 2 种',
      label: '弱',
      color: '#dc2626',
    };
  }
  if (pw.length < 12 || variety < 3) {
    return { ok: true, hint: '', label: '中', color: '#d97706' };
  }
  return { ok: true, hint: '', label: '强', color: '#16a34a' };
}
