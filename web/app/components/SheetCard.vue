<script setup lang="ts">
import { confirmPlan } from '~/utils/decisions'
import { isLive } from '~/utils/desk'
import { plainText } from '~/utils/markdown'
import { isCrossArea } from '~/utils/project'
import type { Sheet } from '~/utils/types'

// `bare`: shown inside the Decisions detail, which has its own Confirm. Otherwise a click on its
// title opens and closes it. Closed, it has no Confirm: nobody has its words before them.
const props = defineProps<{ sheet: Sheet, bare?: boolean, closed?: boolean }>()
const emit = defineEmits<{ toggle: [open: boolean] }>()
const open = computed(() => props.bare || !props.closed)
const s = useSession()
// As everywhere: a requirement still waiting is confirmed with it ("Confirm R-1, then S-1").
const local = computed(() => props.sheet.links.filter(l => !isCrossArea(l)))
const plan = computed(() => s.pkg.value ? confirmPlan(s.pkg.value, { kind: 'sheet', item: props.sheet }) : null)
</script>

<template>
  <article v-shows="open ? readOf(s.slug.value, [{ ref: sheet.ref, hash: sheet.content_hash }]) : []" class="sheet panel" :data-ref="sheet.ref" :class="{ gone: !isLive(sheet.status), closed: !open }" @open-card="emit('toggle', true)">
    <header>
      <h3 v-if="bare"><span class="mono ref">{{ sheet.ref }}</span><span v-if="sheet.alias" class="mono alias" data-test="alias">{{ sheet.alias }}</span> {{ plainText(sheet.title) }}</h3>
      <h3 v-else>
        <button class="fold" :aria-expanded="open" :data-fold="sheet.ref" @click="emit('toggle', !open)">
          <span class="arrow" aria-hidden="true">{{ open ? '▾' : '▸' }}</span>
          <span class="mono ref">{{ sheet.ref }}</span><span v-if="sheet.alias" class="mono alias" data-test="alias">{{ sheet.alias }}</span> {{ plainText(sheet.title) }}
        </button>
      </h3>
      <div class="act">
        <StatusPill :status="sheet.status" />
        <button
          v-if="!bare && open && s.developer.value && plan" class="btn accept" :data-busy="s.busy.value || null"
          :data-confirm="sheet.ref" v-signs:sheet-confirm="{ items: readOf(s.slug.value, plan.items) }" @click="s.confirm(plan.items)"
        >✓ {{ plan.label }}</button>
        <span v-else-if="!bare && !open && s.developer.value && plan" class="faint hint">Open it to confirm</span>
        <SignOffWhy v-else-if="!bare && s.canWrite.value && plan" short />
      </div>
    </header>
    <ChangedNote v-if="!bare && open && s.developer.value && plan" :items="readOf(s.slug.value, plan.items)" />
    <ItemChange v-if="!bare && open" :item="sheet.ref" />
    <div v-if="open" class="body">
      <SheetBody v-if="sheet.body" :text="sheet.body" />
      <ItemChips :refs="sheet.refs" :links="sheet.links" />
      <MermaidFigure v-if="sheet.mermaid" :id="sheet.ref" :source="sheet.mermaid" :title="`${sheet.ref} ${plainText(sheet.title)}`" />
    </div>
    <footer v-if="open" class="mono">
      {{ sheet.kind }} · answers {{ local.map(l => l.role === 'satisfies' ? l.requirement : `(${l.requirement})`).join(', ') }} · r{{ sheet.revision }}<template v-if="sheet.superseded_by"> · superseded by {{ sheet.superseded_by }}</template>
      <WrittenBy :of="s.pkg.value?.writers?.[sheet.ref]" />
    </footer>
  </article>
</template>

<style scoped>
.sheet { display: grid }
header { display: flex; justify-content: space-between; gap: 10px; flex-wrap: wrap; align-items: center; padding: 10px 14px; border-bottom: 1px solid var(--line) }
.ref { color: var(--agent); margin-right: 4px }
.alias { color: var(--ink); background: var(--panel-2); border-radius: 4px; padding: 0 5px; margin-right: 4px }
.act { display: flex; gap: 8px; align-items: center }
.body { padding: 14px; display: grid; gap: 12px; overflow-x: auto }
.closed header { border-bottom: 0 }
.fold { font: inherit; letter-spacing: inherit; color: inherit; text-align: left; background: none; border: 0; padding: 4px 0; cursor: pointer }
.fold:hover { text-decoration: underline; text-underline-offset: 3px }
.arrow { display: inline-block; width: 1.1em; color: var(--muted) }
.hint { font-size: 12.5px }
footer { font-size: 11px; color: var(--faint); padding: 7px 14px; border-top: 1px solid var(--line) }
.gone { opacity: .55 }
</style>
