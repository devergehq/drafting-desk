<script setup lang="ts">
import { plainText } from '~/utils/markdown'
import type { LinearLink } from '~/utils/types'

// The area panel's rows: each link with the item it was recorded on and the agent's note.
defineProps<{ links: LinearLink[] }>()
</script>

<template>
  <ul class="links">
    <li v-for="(l, i) in links" :key="i" :data-link="l.linear ?? 'none'">
      <span class="item">
        <span class="mono il">{{ l.alias ?? l.current ?? l.item }}<template v-if="l.alias"> · {{ l.current ?? l.item }}</template></span>
        <span class="it">{{ plainText(l.title) }}</span>
        <span v-if="!l.current" class="faint small">withdrawn since</span>
        <span v-else-if="l.current !== l.item" class="faint small">recorded on {{ l.item }}, since superseded</span>
      </span>
      <span class="what">
        <LinearTicket v-if="l.linear" :link="l" />
        <span v-else class="tag gap none">no ticket</span>
        <span v-if="l.blocks" class="small">Holds up: <InlineText :text="l.blocks" /></span>
        <span v-if="l.note" class="small note"><InlineText :text="l.note" /></span>
      </span>
    </li>
  </ul>
</template>

<style scoped>
.links { list-style: none; margin: 0; padding: 0; display: grid }
.links li { display: flex; gap: 16px; padding: 9px 0; border-top: 1px solid var(--line) }
.links li:first-child { border-top: 0 }
.item { flex: 0 0 260px; display: grid; gap: 2px; align-content: start }
.il { font-size: 11px; color: var(--agent) }
.it { font-size: 13px }
.what { display: grid; gap: 3px; min-width: 0; align-content: start }
.none { justify-self: start }
.small { font-size: 12.5px }
.note { color: var(--muted); max-width: 90ch; overflow-wrap: anywhere }
@media (max-width: 760px) { .links li { flex-direction: column; gap: 4px } .item { flex-basis: auto } }
</style>
