<script setup lang="ts">
import { confirmPlan } from '~/utils/decisions'
import { isLive } from '~/utils/desk'
import { plainText, renderMarkdown } from '~/utils/markdown'
import { isCrossArea } from '~/utils/project'
import type { Sheet } from '~/utils/types'

// `bare`: shown inside the Decisions detail, which has its own Confirm.
const props = defineProps<{ sheet: Sheet, bare?: boolean }>()
const s = useSession()
// As everywhere: a requirement still waiting is confirmed with it ("Confirm R-1, then S-1").
const local = computed(() => props.sheet.links.filter(l => !isCrossArea(l)))
const plan = computed(() => s.pkg.value ? confirmPlan(s.pkg.value, { kind: 'sheet', item: props.sheet }) : null)
</script>

<template>
  <article v-shows="readOf(s.slug.value, [{ ref: sheet.ref, hash: sheet.content_hash }])" class="sheet panel" :data-ref="sheet.ref" :class="{ gone: !isLive(sheet.status) }">
    <header>
      <h3><span class="mono ref">{{ sheet.ref }}</span><span v-if="sheet.alias" class="mono alias" data-test="alias">{{ sheet.alias }}</span> {{ plainText(sheet.title) }}</h3>
      <div class="act">
        <StatusPill :status="sheet.status" />
        <button
          v-if="!bare && s.developer.value && plan" class="btn accept" :data-busy="s.busy.value || null"
          :data-confirm="sheet.ref" v-signs:sheet-confirm="{ items: readOf(s.slug.value, plan.items) }" @click="s.confirm(plan.items)"
        >✓ {{ plan.label }}</button>
        <SignOffWhy v-else-if="!bare && s.canWrite.value && plan" short />
      </div>
    </header>
    <ChangedNote v-if="!bare && s.developer.value && plan" :items="readOf(s.slug.value, plan.items)" />
    <ItemChange v-if="!bare" :item="sheet.ref" />
    <div class="body">
      <!-- eslint-disable-next-line vue/no-v-html -- sanitised in renderMarkdown -->
      <div v-if="sheet.body" class="md" v-html="renderMarkdown(sheet.body)" />
      <ItemChips :refs="sheet.refs" :links="sheet.links" />
      <MermaidFigure v-if="sheet.mermaid" :id="sheet.ref" :source="sheet.mermaid" :title="`${sheet.ref} ${plainText(sheet.title)}`" />
    </div>
    <footer class="mono">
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
.md :deep(p) { margin: 0 0 8px; max-width: 75ch }
footer { font-size: 11px; color: var(--faint); padding: 7px 14px; border-top: 1px solid var(--line) }
.gone { opacity: .55 }
</style>
