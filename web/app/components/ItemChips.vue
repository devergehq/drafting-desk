<script setup lang="ts">
import { isCrossArea, linkChip, refChip } from '~/utils/project'
import type { Chip } from '~/utils/project'
import type { ItemRef, Link } from '~/utils/types'

// Project mode: what an item points at outside its own session. Refs to rules, decisions
// and sheets ("I-15 · timetables"), and links to requirements in other areas, pinned to a
// revision. Read-only; a stale ref or a newer revision is flagged, never reconfirmed.
const props = defineProps<{ refs?: ItemRef[] | null, links?: Link[] | null }>()
// `label`, not `text`: these are the dashboard's own words, never the agent's.
const chipOf = (c: Chip) => ({ label: c.text, title: c.title, flag: c.flag })
const chips = computed(() => [
  ...(props.refs ?? []).map(r => ({ ...chipOf(refChip(r)), kind: 'ref' })),
  ...(props.links ?? []).filter(isCrossArea).map(l => ({ ...chipOf(linkChip(l)), kind: 'link' })),
])
</script>

<template>
  <p v-if="chips.length" class="chips" data-test="item-chips">
    <span v-for="c in chips" :key="c.kind + c.label" class="chip mono" :class="{ flagged: c.flag }" :title="c.title" :data-chip="c.kind" :data-flag="c.flag ?? undefined">
      {{ c.label }}<b v-if="c.flag" class="flag">{{ c.flag }}</b>
    </span>
  </p>
</template>

<style scoped>
.chips { display: flex; flex-wrap: wrap; gap: 5px; margin: 0 }
.chip { font-size: 11px; color: var(--agent); background: var(--agent-soft); border: 1px solid var(--agent-line); border-radius: 5px; padding: 1px 6px; white-space: nowrap; display: inline-flex; gap: 6px; align-items: center }
.chip.flagged { color: var(--open); background: var(--open-soft); border-color: var(--open) }
.flag { font-weight: 500; text-transform: uppercase; letter-spacing: .05em; font-size: 10px }
</style>
