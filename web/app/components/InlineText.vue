<script setup lang="ts">
import { renderChatInline } from '~/utils/markdown'

// One line of agent text inside a tight layout: a note, a states row, a requirement, a tile
// line, a caption. Bold, italic, inline code and links (new tab; http, https and mailto
// only), and no block elements, so the line keeps its place. `nolinks` for a line inside a
// button: the link's words stay, its anchor goes. Display only.
const props = defineProps<{ text: string, nolinks?: boolean }>()
const html = computed(() => renderChatInline(props.text, { links: !props.nolinks }))
</script>

<template>
  <!-- eslint-disable-next-line vue/no-v-html -- sanitised in renderChatInline -->
  <span class="inline-md" data-md="inline" v-html="html" />
</template>

<style scoped>
.inline-md :deep(a) { color: var(--agent); text-decoration: underline; text-underline-offset: 2px; overflow-wrap: anywhere }
.inline-md :deep(strong) { font-weight: 650 }
.inline-md :deep(code) { font-family: var(--mono); font-size: .92em; background: var(--panel-2); border-radius: 4px; padding: 0 3px }
</style>
