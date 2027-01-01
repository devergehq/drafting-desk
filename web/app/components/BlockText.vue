<script setup lang="ts">
import { renderBlock } from '~/utils/markdown'

// Agent prose that may run to several lines: a point's context, an option's summary or what
// it costs, a decision's context and its options. The chat's rules and its sanitiser: bold,
// italic, code, lists, paragraphs and links (new tab; http, https and mailto only), and tables.
// The stored text is untouched; this is display only.
defineProps<{ text: string }>()
</script>

<template>
  <!-- eslint-disable-next-line vue/no-v-html -- sanitised in renderBlock -->
  <div class="block-md" data-md="block" v-html="renderBlock(text)" />
</template>

<style scoped>
.block-md { overflow-wrap: anywhere; min-width: 0; overflow-x: auto }
.block-md :deep(table) { margin: 6px 0 0; overflow-wrap: break-word }
.block-md :deep(p) { margin: 0 }
.block-md :deep(p + p), .block-md :deep(ul), .block-md :deep(ol), .block-md :deep(pre), .block-md :deep(blockquote) { margin: 6px 0 0 }
.block-md :deep(ul), .block-md :deep(ol) { padding-left: 18px }
.block-md :deep(li + li) { margin-top: 2px }
.block-md :deep(strong) { font-weight: 650; color: var(--ink) }
.block-md :deep(a) { color: var(--agent); text-decoration: underline; text-underline-offset: 2px }
.block-md :deep(code) { font-family: var(--mono); font-size: .92em; background: var(--panel-2); border-radius: 4px; padding: 0 3px }
.block-md :deep(pre) { background: var(--panel-2); border-radius: 6px; padding: 8px 10px; overflow-x: auto }
.block-md :deep(pre code) { background: none; padding: 0 }
.block-md :deep(blockquote) { border-left: 2px solid var(--line); padding-left: 10px; color: var(--muted) }
</style>
