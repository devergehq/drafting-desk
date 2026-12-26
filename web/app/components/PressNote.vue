<script setup lang="ts">
// Over everything, dialogs too: why a press on a button did nothing. See usePresses.
const text = refusedPress
</script>

<template>
  <p class="press-note" role="alert" data-test="press-note">{{ text }}</p>
</template>

<style scoped>
.press-note { position: fixed; left: 50%; bottom: 20px; transform: translateX(-50%); z-index: 100; margin: 0; max-width: calc(100vw - 32px); padding: 10px 16px; border-radius: 8px; background: var(--ink); color: var(--panel); font-size: 14px; pointer-events: none }
.press-note:empty { padding: 0 }
</style>
