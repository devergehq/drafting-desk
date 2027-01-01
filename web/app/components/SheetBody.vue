<script setup lang="ts">
import { renderMarkdown } from '~/utils/markdown'

// What a sheet says, wherever it is shown: its text with headings and tables. One place, so the
// same sheet reads the same in its session and in the review of its area.
defineProps<{ text: string }>()
</script>

<template>
  <!-- eslint-disable-next-line vue/no-v-html -- sanitised in renderMarkdown -->
  <div class="sheet-md" data-md="sheet" v-html="renderMarkdown(text)" />
</template>

<style scoped>
.sheet-md { overflow-x: auto; min-width: 0; overflow-wrap: break-word }
.sheet-md :deep(p) { margin: 0 0 8px; max-width: 75ch }
.sheet-md :deep(table) { margin: 0 0 10px }
.sheet-md :deep(th) { white-space: normal }
</style>
