<script lang="ts">
  import { api, type GenerateOptions } from './api';

  let { onUse }: { onUse: (pw: string) => void } = $props();

  let length = $state(16);
  let useUpper = $state(true);
  let useLower = $state(true);
  let useDigit = $state(true);
  let useSymbol = $state(false);
  let result = $state('');
  let error = $state('');

  async function generate() {
    error = '';
    try {
      result = await api.generatePassword({ length, useUpper, useLower, useDigit, useSymbol });
    } catch (e) {
      error = String(e);
    }
  }

  function strength(pw: string): { label: string; color: string } {
    if (!pw) return { label: '', color: '' };
    const hasUpper = /[A-Z]/.test(pw);
    const hasLower = /[a-z]/.test(pw);
    const hasDigit = /[0-9]/.test(pw);
    const hasSymbol = /[^A-Za-z0-9]/.test(pw);
    const variety = [hasUpper, hasLower, hasDigit, hasSymbol].filter(Boolean).length;
    if (pw.length < 8 || variety < 2) return { label: '弱', color: '#dc2626' };
    if (pw.length < 12 || variety < 3) return { label: '中', color: '#d97706' };
    return { label: '强', color: '#16a34a' };
  }

  let sw = $derived(strength(result));
</script>

<div class="generator">
  <div class="controls">
    <label>
      长度 <strong>{length}</strong>
      <input type="range" min="4" max="64" bind:value={length} />
    </label>
    <label><input type="checkbox" bind:checked={useUpper} /> 大写 A–Z</label>
    <label><input type="checkbox" bind:checked={useLower} /> 小写 a–z</label>
    <label><input type="checkbox" bind:checked={useDigit} /> 数字 0–9</label>
    <label><input type="checkbox" bind:checked={useSymbol} /> 符号 !@#…</label>
  </div>

  <button class="btn-primary" onclick={generate}>生成</button>

  {#if result}
    <div class="result-row">
      <code class="result">{result}</code>
      {#if sw.label}
        <span class="strength" style:color={sw.color}>{sw.label}</span>
      {/if}
    </div>
    <button class="btn-secondary" onclick={() => onUse(result)}>使用此密码</button>
  {/if}

  {#if error}<p class="error">{error}</p>{/if}
</div>

<style>
  .generator { display: flex; flex-direction: column; gap: .6rem; }
  .controls { display: flex; flex-direction: column; gap: .35rem; font-size: .88rem; }
  label { display: flex; align-items: center; gap: .5rem; }
  input[type=range] { flex: 1; accent-color: #2563eb; }
  .result-row { display: flex; align-items: center; gap: .6rem; }
  .result {
    flex: 1; background: #f1f5f9; border: 1px solid #e2e8f0;
    border-radius: 6px; padding: .3rem .5rem;
    font-size: .9rem; word-break: break-all;
  }
  .strength { font-size: .8rem; font-weight: 600; white-space: nowrap; }
  .btn-primary {
    background: #2563eb; color: #fff; border: none;
    padding: .42rem .95rem; border-radius: 6px; cursor: pointer; font-size: .9rem;
    transition: background .1s;
  }
  .btn-primary:hover { background: #1d4ed8; }
  .btn-primary:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .btn-secondary {
    background: #f1f5f9; border: 1px solid #cbd5e1;
    padding: .35rem .8rem; border-radius: 6px; cursor: pointer; font-size: .85rem;
    transition: background .1s;
  }
  .btn-secondary:hover { background: #e2e8f0; }
  .btn-secondary:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .error { color: #dc2626; font-size: .85rem; margin: 0; }
</style>
