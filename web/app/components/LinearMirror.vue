<script setup lang="ts">
import { linearGroups, readAt } from '~/utils/linear'
import type { LinearMirror } from '~/utils/types'

// One area's Linear links as a summary, closed until asked for (or linked to): by role, gaps
// first. The item under review shows its own in LinearCard.
const props = defineProps<{ mirror: LinearMirror, area: string }>()
const route = useRoute()
const open = ref(route.hash === '#linear')
const groups = computed(() => linearGroups(props.mirror.links))
const counts = computed(() => props.mirror.areas.find(a => a.area === props.area) ?? null)
</script>

<template>
  <details id="linear" class="panel mirror" :open="open" data-test="linear-mirror" @toggle="open = ($event.target as HTMLDetailsElement).open">
    <summary class="mh">
      <h2>All Linear links in {{ area }}</h2>
      <span v-if="counts?.gaps" class="tag gap">{{ counts.gaps }} need a ticket</span>
      <span v-if="counts?.links" class="faint small" data-test="linear-read">
        {{ counts.links }} links, {{ counts.tickets }} tickets.
        <template v-if="counts.fetched_at">States read {{ readAt(counts.fetched_at) }}.</template>
        <template v-if="counts.with_state < counts.tickets"> {{ counts.tickets - counts.with_state }} not read yet.</template>
      </span>
    </summary>
    <p v-if="!groups.length" class="faint small">No links to tickets imported for {{ area }}.</p>
    <details v-for="g in groups" :key="g.role" class="role" open :data-role="g.role">
      <summary><b>{{ g.label }}</b> <span class="tag" :class="g.role === 'needs-ticket' || g.role === 'conflicts-with' ? 'gap' : ''">{{ g.links.length }}</span> <span class="faint small">{{ g.hint }}</span></summary>
      <LinearLinks :links="g.links" />
    </details>
  </details>
</template>

<style scoped>
.mirror { padding: 12px 18px; scroll-margin-top: 64px }
.mh h2 { display: inline; margin: 0 8px 0 0; font-size: 15px }
.mh .small { margin-left: 8px }
.small { font-size: 12.5px; margin: 0 }
.role { border-top: 1px solid var(--line); padding-top: 10px; margin-top: 10px }
summary { cursor: pointer; font-size: 14px }
</style>
