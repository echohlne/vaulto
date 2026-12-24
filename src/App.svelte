<script lang="ts">
  import { api } from "./lib/api";
  let status: "Loading" | "Uninitialized" | "Locked" | "Unlocked" = $state("Loading");
  let masterPassword = $state("");
  let error = $state("");

  async function refreshStatus() {
    status = await api.vaultStatus();
  }

  async function createVault() {
    error = "";
    try {
      await api.createVault(masterPassword);
      masterPassword = "";
      await refreshStatus();
    } catch (e) {
      error = String(e);
    }
  }

  async function unlock() {
    error = "";
    try {
      await api.unlock(masterPassword);
      masterPassword = "";
      await refreshStatus();
    } catch (e) {
      error = String(e);
    }
  }

  $effect(() => {
    refreshStatus();
  });
</script>

<main class="vaulto-root">
  <h1>Vaulto</h1>

  {#if status === "Loading"}
    <p>加载中…</p>
  {:else if status === "Uninitialized"}
    <form on:submit|preventDefault={createVault}>
      <p>首次使用，请设置主密码：</p>
      <input type="password" bind:value={masterPassword} placeholder="主密码" />
      <button type="submit">创建密码库</button>
    </form>
  {:else if status === "Locked"}
    <form on:submit|preventDefault={unlock}>
      <p>输入主密码解锁：</p>
      <input type="password" bind:value={masterPassword} placeholder="主密码" />
      <button type="submit">解锁</button>
    </form>
  {:else}
    <p>已解锁。</p>
  {/if}

  {#if error}
    <p class="error">{error}</p>
  {/if}
</main>

<style>
  .vaulto-root {
    font-family: system-ui, sans-serif;
    max-width: 24rem;
    margin: 4rem auto;
    padding: 2rem;
    border: 1px solid #ddd;
    border-radius: 8px;
  }
  .error { color: #c0392b; }
</style>
