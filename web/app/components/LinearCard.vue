<script setup lang="ts">
import { hasTicketOrGap, linearRows, readAt } from '~/utils/linear'
import type { LinearSource } from '~/utils/linear'
import type { LinearMirror } from '~/utils/types'

// The Linear block on the item under review: the tickets that exist for it and the ones that
// need to. A sheet or decision shows its own links; a requirement shows those of the items
// that answer it, each saying which item it came through.
const props = defineProps<{ mirror: LinearMirror, area: string, sources: LinearSource[], rollup?: boolean }>()
const counts = computed(() => props.mirror.areas.find(a => a.area === props.area) ?? null)
const groups = computed(() => linearRows(props.mirror.links, props.sources))
const covered = computed(() => hasTicketOrGap(groups.value))
</script>

<template>
  <div class="card" data-slot="linear-links">
    <h3>Linear<span v-if="counts?.fetched_at" class="read">states read {{ readAt(counts.fetched_at) }}</span></h3>
    <p v-if="!counts?.imported_at" class="faint small">No links are imported for {{ area }} yet.</p>
    <template v-else>
      <p v-if="!covered" class="missing" data-test="no-ticket">
        <span class="tag gap">no ticket linked</span>
        <span class="small">{{ rollup && !sources.length ? 'Nothing in this area answers it yet.' : `No ticket builds ${rollup ? 'what answers it' : 'it'}, and none is marked as needed.` }}</span>
      </p>
      <section v-for="g in groups" :key="g.role" :data-role="g.role">
        <h4>{{ g.label }} <span class="faint">{{ g.rows.length }}</span></h4>
        <ul>
          <li v-for="(r, i) in g.rows" :key="i" :data-link="r.link.linear ?? 'none'">
            <span v-if="r.link.role === 'needs-ticket'" class="need">Needs a ticket</span>
            <LinearTicket v-else-if="r.link.linear" :link="r.link" />
            <span v-else class="tag gap none">no ticket</span>
            <span v-for="(n, j) in r.notes.filter(n => rollup || n.note || n.blocks)" :key="j" class="small note">
              <template v-if="rollup"><span class="faint">via</span>{{ ' ' }}<span v-for="(s, k) in n.via" :key="s.ref" class="mono via" :title="s.title">{{ s.label }}{{ k < n.via.length - 1 ? ', ' : '' }}</span><template v-if="n.note || n.blocks">: </template></template>
              <InlineText v-if="n.note" :text="n.note" />
              <span v-if="n.blocks"> Holds up: <InlineText :text="n.blocks" /></span>
            </span>
          </li>
        </ul>
      </section>
    </template>
  </div>
</template>

<style scoped>
.card { display: grid; gap: 10px }
h3 { margin: 0; font: 500 12px var(--mono); color: var(--faint); text-transform: uppercase; letter-spacing: .05em; display: flex; justify-content: space-between; gap: 8px }
.read { text-transform: none; letter-spacing: 0; font-size: 11px }
h4 { margin: 0 0 4px; font-size: 13px; font-weight: 600 }
ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 10px }
li { display: grid; gap: 3px; border-left: 3px solid var(--line); padding-left: 10px }
[data-role="needs-ticket"] li { border-left-color: var(--gap) }
.need { color: var(--gap); font-weight: 600; font-size: 13.5px }
.none { justify-self: start }
.small { font-size: 12.5px }
.note { color: var(--muted); overflow-wrap: anywhere }
.via { color: var(--agent); font-size: 11.5px }
.missing { margin: 0; display: flex; flex-wrap: wrap; gap: 8px; align-items: center }
</style>
