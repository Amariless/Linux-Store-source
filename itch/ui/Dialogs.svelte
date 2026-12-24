<script lang="ts">
  import { itch } from "./itch.svelte";
  import Options from "./Options.svelte";
  import Remove from "./Remove.svelte";
  import Setup from "./Setup.svelte";
</script>

{#if itch.setup}{#key itch.setup}<Setup page={itch.setup.page} />{/key}{/if}
{#if itch.options}<Options game={itch.options} />{/if}
{#if itch.removing}<Remove game={itch.removing} />{/if}
