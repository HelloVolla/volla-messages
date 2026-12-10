<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { goto } from "$app/navigation";
  import ButtonIconBare from "$lib/ButtonIconBare.svelte";
  import { takeOverBack } from "$lib/androidBack";

  export let back: boolean = false;
  export let backUrl: string | undefined = undefined;
  export let title: string | undefined = undefined;
  /**
   * Asked first when Android's back gesture arrives; returns true when the
   * page handled it itself (e.g. by closing an open menu), so the page stays.
   */
  export let interceptBack: (() => boolean) | undefined = undefined;

  function gotoBack() {
    if (backUrl !== undefined) {
      goto(backUrl);
    } else {
      history.back();
    }
  }

  // Android's back gesture does what the back arrow does. A page without a
  // back arrow leaves it alone, so there it sends the app to the background
  // (see $lib/androidBack).
  let releaseBack: (() => void) | undefined;

  onMount(() => {
    if (backUrl === undefined && !back) return;
    releaseBack = takeOverBack(() => {
      if (interceptBack?.()) return;
      gotoBack();
    });
  });

  onDestroy(() => releaseBack?.());
</script>

<div class="flex w-full items-center">
  <div class="min-w-14 flex-none">
    <slot name="left">
      {#if backUrl !== undefined || back}
        <ButtonIconBare
          on:click={gotoBack}
          icon="caretLeft"
          moreClasses="!h-[16px] !w-[16px] text-base"
          moreClassesButton="p-4"
        />
      {/if}
    </slot>
  </div>

  <div class="flex grow items-center justify-center">
    <slot name="center">
      {#if title !== undefined}
        <h1 class="py-2">{title}</h1>
      {/if}
    </slot>
  </div>

  <div class="min-w-14 flex-none">
    <slot name="right"></slot>
  </div>
</div>
