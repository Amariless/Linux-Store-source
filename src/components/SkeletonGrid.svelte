<script lang="ts">
  let { count = 12 }: { count?: number } = $props();
</script>

<div class="grid">
  {#each Array(count) as _, i}
    <div class="sk card" style="animation-delay:{i * 40}ms">
      <div class="skeleton ico"></div>
      <div class="lines">
        <div class="skeleton l1"></div>
        <div class="skeleton l2"></div>
        <div class="skeleton l3"></div>
      </div>
    </div>
  {/each}
</div>

<style>
  .sk {
    display: flex;
    gap: 14px;
    padding: 14px;
    align-items: center;
    animation: fade 300ms var(--ease) both;
    /* Sin sombra: sin GPU, WebKit la dejaba pintada al quitar el esqueleto. */
    box-shadow: none;
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  .ico {
    width: 56px;
    height: 56px;
    border-radius: 16px;
    flex: none;
  }
  .lines {
    flex: 1;
    display: grid;
    gap: 8px;
  }
  .l1 {
    height: 14px;
    width: 60%;
  }
  .l2 {
    height: 11px;
    width: 90%;
  }
  .l3 {
    height: 11px;
    width: 35%;
  }
</style>
