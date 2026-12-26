<script setup lang="ts">
// Beside the confirm button: why the last shortcut did nothing. It goes by itself.
defineProps<{ text: string | null }>()
</script>

<template>
  <p class="shortcut-note" role="alert" data-test="shortcut-note">{{ text }}</p>
</template>

<style scoped>
.shortcut-note { flex-basis: 100%; margin: 0; font-size: 13px; border-left: 3px solid var(--agent); padding: 4px 10px }
.shortcut-note:empty { padding: 0; border: 0 }
</style>
