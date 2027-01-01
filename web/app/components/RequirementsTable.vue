<script setup lang="ts">
import { CRITERION_LABEL, criterionTone } from '~/utils/board'
import { plainText } from '~/utils/markdown'
import { asksEdit, asksOut } from '~/utils/changes'
import { isLive, needsYou } from '~/utils/desk'
import { requirementOrigin } from '~/utils/project'

// The criteria: covered, open or gap, with where each is covered, and whether the developer
// agreed the wording. Status only: confirming happens in Review and confirm and on the
// Decisions page, so twelve green buttons don't crowd the table.
const s = useSession()
const rows = computed(() => {
  const p = s.pkg.value
  const d = s.desk.value
  if (!p || !d) return []
  return p.requirements.filter(r => isLive(r.status)).map(r => ({ r, c: d.criteria.find(c => c.ref === r.ref)! }))
})
const n = (st: string) => rows.value.filter(x => x.c?.state === st).length
const withdrawn = computed(() => s.pkg.value?.requirements.filter(r => !isLive(r.status)) ?? [])
// A row that needs him says where to go: Review and confirm, opened at that row.
const review = ref<{ show: (at?: string) => void } | null>(null)
</script>

<template>
  <section class="panel reqs" data-test="requirements">
    <header>
      <span class="tag ok">{{ n('covered') }} covered</span>
      <span class="tag open">{{ n('open') }} open</span>
      <span class="tag gap">{{ n('gap') }} gap{{ n('gap') === 1 ? '' : 's' }}</span>
    </header>
    <div class="scroll-x">
      <table>
        <thead><tr><th>#</th><th>Criterion</th><th>Where it's covered</th><th class="st">Status</th></tr></thead>
        <tbody>
          <tr v-for="{ r, c } in rows" :key="r.ref" :class="c?.state === 'covered' ? '' : c?.state" v-shows="readOf(s.slug.value, [{ ref: r.ref, hash: r.content_hash }])" :data-ref="r.ref" :data-criterion="c?.state">
            <td class="num faint">{{ r.ref }}</td>
            <td class="txt">
              <span v-if="r.key" class="keyline"><span class="mono key" data-test="req-key">{{ r.key }}</span><SpecChip v-if="r.spec_status" :status="r.spec_status" /></span>
              <InlineText data-field="requirement" :text="r.text" />
              <span class="meta">{{ r.spec_kind ?? r.kind }} · from {{ requirementOrigin(r) }}<template v-if="r.original_text"> · {{ r.origin === 'ticket' && !r.key ? 'ticket' : r.key ? 'spec' : 'first' }} said <s>{{ r.original_text }}</s></template></span>
              <details v-if="r.spec_text && r.spec_text !== r.text" class="spec">
                <summary class="meta">The spec says</summary>
                <InlineText :text="r.spec_text" />
              </details>
              <span v-if="r.intent" class="meta">Read by intent: <InlineText :text="r.intent" /></span>
              <WrittenBy :of="s.pkg.value?.writers?.[r.ref]" />
            </td>
            <td class="muted where">
              <template v-for="(w, i) in c?.where ?? []" :key="w.ref">
                <button v-if="w.ref.startsWith('Q-')" class="linkish" @click="s.openPoint(w.ref)">Open point {{ s.desk.value?.points.find(p => p.ref === w.ref)?.label }}: {{ plainText(w.title) }}</button>
                <span v-else>{{ w.ref }} · {{ plainText(w.title) }}</span><template v-if="i < (c?.where.length ?? 0) - 1">; </template>
              </template>
              <i v-if="!c?.where.length">Nothing yet</i>
            </td>
            <td class="st">
              <!-- Coverage, then whether you agreed the wording: stacked, so the row fits the
                   column between the section nav and the agent panel. -->
              <div class="stack">
                <span class="tag" :class="criterionTone(c?.state ?? 'gap')">{{ CRITERION_LABEL[c?.state ?? 'gap'] }}</span>
                <StatusPill :status="r.status" />
                <button v-if="s.developer.value && needsYou(r)" class="linkish go" :data-review-at="r.ref" @click="review?.show(r.ref)">{{ asksOut(r) ? 'The agent asks to withdraw it: answer' : asksEdit(r) ? 'The agent wants to change it: answer' : 'Confirm' }} in Review and confirm →</button>
                <SignOffWhy v-else-if="s.canWrite.value && needsYou(r)" short />
              </div>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <ReviewPanel ref="review" bare />
    <p v-if="withdrawn.length" class="foot faint">Withdrawn: <template v-for="(r, i) in withdrawn" :key="r.ref">{{ r.ref }} (<InlineText :text="r.withdrawn_reason ?? ''" />)<template v-if="i < withdrawn.length - 1">; </template></template></p>
  </section>
</template>

<style scoped>
.reqs { overflow: hidden }
header { display: flex; gap: 6px; padding: 10px 14px; justify-content: flex-end }
table { table-layout: fixed }
th:first-child, td.num { width: 52px; white-space: nowrap }
/* Wide enough for the longest pill, "Needs reconfirm", with the cell's padding. */
.st { width: 160px }
.txt, .where { overflow-wrap: anywhere }
.meta { display: block; font-size: 11.5px; color: var(--faint) }
.meta s { color: var(--gap) }
.keyline { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; margin-bottom: 2px }
.key { color: var(--agent); font-size: 11.5px }
.spec summary { cursor: pointer; display: list-item }
.spec { font-size: 12.5px; color: var(--muted) }
.stack { display: grid; gap: 5px; justify-items: start }
.linkish { font: inherit; color: inherit; background: none; border: 0; padding: 0; text-decoration: underline; text-decoration-color: var(--line-strong); cursor: pointer; text-align: left }
.foot { padding: 8px 14px; font-size: 12px }
.go { font-size: 11.5px; color: var(--agent); text-decoration: none }
.go:hover { text-decoration: underline }
</style>
