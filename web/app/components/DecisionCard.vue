<script setup lang="ts">
import { confirmPlan } from '~/utils/decisions'
import { isLive } from '~/utils/desk'
import { plainText } from '~/utils/markdown'
import { isCrossArea, KIND_LABEL } from '~/utils/project'
import { shownHash } from '~/utils/shown'
import type { Decision } from '~/utils/types'

const props = defineProps<{ decision: Decision }>()
const s = useSession()
// The same Confirm as the Decisions page and the trail: a requirement still waiting comes
// with it ("Confirm R-1, then D-1"), so the button is never disabled with a hidden reason.
const plan = computed(() => s.pkg.value ? confirmPlan(s.pkg.value, { kind: 'decision', item: props.decision }) : null)
// Project mode: a rule or a pattern is a decision of that kind, with its handle (I-15, P-04).
const special = computed(() => props.decision.kind === 'rule' || props.decision.kind === 'pattern' ? props.decision.kind : null)
const local = computed(() => props.decision.links.filter(l => !isCrossArea(l)))
const resolves = computed(() => s.desk.value?.points.find(p => p.resolved_by === props.decision.ref))
</script>

<template>
  <article v-shows="readOf(s.slug.value, [{ ref: decision.ref, hash: shownHash(decision) }])" class="decision panel" :data-ref="decision.ref" :class="{ gone: !isLive(decision.status) }">
    <header>
      <h3>
        <span class="mono ref">{{ decision.ref }}</span>
        <span v-if="decision.alias" class="mono alias" data-test="alias">{{ decision.alias }}</span>
        <span v-if="special" class="tag agent kind" :data-kind="special">{{ KIND_LABEL[special] }}</span>
        {{ plainText(decision.title) }}
      </h3>
      <div class="act">
        <StatusPill :status="decision.status" />
        <button
          v-if="s.developer.value && plan" class="btn accept" :data-busy="s.busy.value || null"
          :data-confirm="decision.ref" v-signs:card-confirm="{ items: readOf(s.slug.value, plan.items) }" @click="s.confirm(plan.items)"
        >✓ {{ plan.label }}</button>
        <SignOffWhy v-else-if="s.canWrite.value && plan" short />
      </div>
    </header>
    <ChangedNote v-if="s.developer.value && plan" :items="readOf(s.slug.value, plan.items)" />
    <OtherChoice :of="decision.other_choice" />
    <ItemChange :item="decision.ref" />
    <dl v-if="special && (decision.layer || decision.mechanism || decision.prevents)" class="rule" data-test="rule-fields">
      <template v-if="decision.layer"><dt>Layer</dt><dd class="mono">{{ decision.layer }}</dd></template>
      <template v-if="decision.mechanism"><dt>Mechanism</dt><dd><InlineText :text="decision.mechanism" /></dd></template>
      <template v-if="decision.prevents"><dt>Prevents</dt><dd><InlineText :text="decision.prevents" /></dd></template>
    </dl>
    <BlockText v-if="decision.context" class="muted" data-field="decision-context" :text="decision.context" />
    <p v-if="resolves" class="mono faint small">Settles open point {{ resolves.label }} · {{ plainText(resolves.title) }}</p>
    <div class="opts">
      <div class="opt chosen"><span class="eyebrow okc">Chosen</span><span class="ot">{{ decision.chosen.label }}</span><BlockText data-field="decision-reason" :text="decision.chosen.summary" /></div>
      <div v-for="o in decision.rejected" :key="o.label" class="opt rejected">
        <span class="eyebrow">Rejected</span><span class="ot">{{ o.label }}</span><BlockText data-field="decision-reason" :text="o.summary" />
        <span class="lost" data-field="rejected-reason">Lost because: <InlineText :text="o.rejected_reason ?? ''" /></span>
      </div>
    </div>
    <ItemChips :refs="decision.refs" :links="decision.links" />
    <p class="mono faint small">Answers {{ local.map(l => l.requirement).join(', ') || 'nothing in this area' }}<template v-if="decision.repo"> · lands in {{ decision.repo }}</template><template v-if="decision.supersedes && !decision.replaces"> · supersedes {{ decision.supersedes }}</template><template v-if="decision.superseded_by"> · superseded by {{ decision.superseded_by }}</template></p>
    <WrittenBy :of="s.pkg.value?.writers?.[decision.ref]" />
  </article>
</template>

<style scoped>
.decision { padding: 12px 14px; display: grid; gap: 10px }
header { display: flex; justify-content: space-between; gap: 10px; flex-wrap: wrap; align-items: center }
.ref { color: var(--agent); margin-right: 4px }
.alias { color: var(--ink); background: var(--panel-2); border-radius: 4px; padding: 0 5px; margin-right: 4px }
.kind { margin-right: 4px; vertical-align: 2px }
.rule { display: grid; grid-template-columns: max-content 1fr; gap: 3px 12px; margin: 0; font-size: 13px; border-left: 3px solid var(--agent-line); padding-left: 10px }
.rule dt { font: 500 10.5px var(--mono); text-transform: uppercase; letter-spacing: .08em; color: var(--faint); padding-top: 2px }
.rule dd { margin: 0 }
.act { display: flex; gap: 8px; align-items: center }
.opts { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 10px }
.opt { border: 1px solid var(--line); border-radius: 8px; padding: 10px; display: grid; gap: 3px; align-content: start; font-size: 13px }
.opt.chosen { border-color: var(--accept); background: var(--accept-soft) }
.opt.rejected { color: var(--muted) }
.opt.rejected .ot { text-decoration: line-through; text-decoration-color: var(--gap) }
.ot { font-weight: 600; color: var(--ink) }
.okc { color: var(--accept) }
.lost { font-style: italic }
.small { font-size: 11px }
.gone { opacity: .55 }
</style>
