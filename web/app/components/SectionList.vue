<script setup lang="ts">
import type { SectionKey } from '~/utils/types'
import { navStat } from '~/utils/words'

// The ten sections as one list, in Workbook order with Shape's four areas under it, each
// with the words for what waits there. The Workbook's section nav and the pinned column in
// Focus (the Board's tiles, the Workbook's sections) are all this list.
const props = withDefaults(defineProps<{ current?: SectionKey | null, here?: string, open?: SectionKey | null }>(), { current: null, here: '', open: null })
const emit = defineEmits<{ pick: [key: SectionKey] }>()
const s = useSession()
const rows = computed(() => {
  const d = s.desk.value
  const p = s.pkg.value
  if (!d || !p) return []
  return d.sections.filter(x => !x.hidden).map(x => ({ ...x, stat: navStat(d, p, x.key) }))
})
</script>

<template>
  <div class="slist" data-test="section-list">
    <template v-for="(r, i) in rows" :key="r.key">
      <p v-if="r.group === 'shape' && rows[i - 1]?.group !== 'shape'" class="group">Shape</p>
      <button
        class="row" :class="{ on: props.current === r.key, nested: r.group === 'shape', opened: props.open === r.key }" :data-section="r.key"
        :aria-current="props.current === r.key ? 'page' : undefined" :aria-expanded="props.open === null ? undefined : props.open === r.key"
        @click="emit('pick', r.key)"
      >
        <span class="dot" :class="s.closed.value ? 'muted' : r.stat.tone" />
        <span class="lbl">{{ r.label }}</span>
        <span v-if="props.here && props.current === r.key" class="stat mono here" data-test="nav-here">{{ props.here }}</span>
        <span v-else class="stat mono" :class="s.closed.value ? 'muted' : r.stat.tone" :title="r.stat.all.join(' · ')" data-test="nav-stat">{{ r.stat.text }}</span>
      </button>
      <slot name="after" :section="r.key" />
    </template>
  </div>
</template>

<style scoped>
.slist { display: grid; gap: 2px; align-content: start }
.group { margin: 6px 0 2px 12px; font-weight: 500 }
/* The label keeps its line; a count too long to sit beside it wraps under it, right-aligned. */
.row { display: flex; flex-wrap: wrap; column-gap: 10px; align-items: center; font: inherit; color: var(--ink); background: transparent; border: 0; border-radius: 8px; padding: var(--row) 12px; cursor: pointer; text-align: left }
.row.nested { padding-left: 24px }
.row:hover { background: var(--panel-2) }
.row.on, .row.opened { background: var(--panel); box-shadow: 0 1px 2px rgb(0 0 0 / .06) }
.lbl { flex: 1 0 auto }
.row .dot { flex: none }
.stat { font-size: 11px; color: var(--faint); white-space: nowrap; margin-left: auto }
.stat.open { color: var(--open) }
.stat.gap { color: var(--gap) }
.stat.here { color: var(--ink) }
</style>
