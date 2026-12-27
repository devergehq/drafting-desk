<script setup lang="ts">
import { confirmPlan } from '~/utils/decisions'
import { plainText } from '~/utils/markdown'
import { shownHash } from '~/utils/shown'
import { clock, switchable } from '~/utils/trail'
import type { Opened, Trail } from '~/utils/trail'

// One Choose → Confirm trail: your choice, the agent's write-up, your confirm, each with
// its owner. When the write-up is in, it opens under the last stop so it is read before it
// is agreed: ✓ Confirm (bound to the hash shown) or "That's not why", which sends it back
// with a note and never reopens the choice. Until the write-up lands, the choice can change.
// `open`: show the write-up under the last stop. With several in flight each starts
// folded to one line that opens it, so every trail stays in view.
// `opened`: what is open in the card. The panel keeps it, since the card leaves the page when it folds.
const props = withDefaults(defineProps<{ trail: Trail, open?: boolean, opened: Opened }>(), { open: true })
const { shown, toggled } = toRefs(props.opened)
const s = useSession()
const t = computed(() => props.trail)
const plan = computed(() => s.pkg.value && t.value.decision && t.value.stage === 'waiting' ? confirmPlan(s.pkg.value, { kind: 'decision', item: t.value.decision }) : null)
const others = computed(() => switchable(t.value))
// The words are kept until they are sent, and the form is open while it holds some.
// Once they write in it, it stays, also when it is emptied.
const note = useDraft(() => s.draftKey(`not-why:${t.value.decision?.ref}`))
const writing = computed(() => toggled.value ?? !!note.value.trim())
// In one step, and not beside a `v-model`: the page is drawn between two listeners, so an emptied
// box would go for a moment, and the cursor with it.
function write(text: string) {
  toggled.value = true
  note.value = text
}
if (props.open || writing.value) shown.value = true
watch(() => props.open, (o) => { if (o) shown.value = true })
useUnsent(() => writing.value && !!note.value.trim())
const OWNER: Record<string, string> = { agents: 'Agent\'s', waiting: 'Waiting on you' }

async function sendBack() {
  const d = t.value.decision
  if (!d) return
  const sent = note.value
  if (!await s.notWhy(d.ref, shownHash(d), sent.trim())) return
  if (note.value !== sent) return
  toggled.value = false
  note.value = ''
}
</script>

<template>
  <article v-shows="readOf(s.slug.value, [{ ref: t.point.ref, hash: t.point.content_hash }])" class="trail" :class="t.stage" :data-trail="t.point.ref" :data-stage="t.stage">
    <header>
      <span class="tag open n">{{ t.point.label }}</span>
      <b class="title">{{ plainText(t.point.title) }}</b>
      <span v-if="t.onIt" class="tag agent" data-test="trail-on-it">agent on it</span>
    </header>
    <ol class="stops">
      <li v-for="st in t.stops" :key="st.key" :class="st.owner" :data-stop="st.key" :data-owner="st.owner">
        <span class="mark" />
        <span class="body">
          <span class="st">{{ st.title }}<span v-if="OWNER[st.owner]" class="tag" :class="st.owner === 'agents' ? 'agent' : 'open'">{{ OWNER[st.owner] }}</span></span>
          <span v-if="st.detail" class="faint d">{{ st.detail }}</span>
        </span>
      </li>
    </ol>
    <ChangedNote v-if="others.length && s.developer.value" :items="readOf(s.slug.value, [{ ref: t.point.ref, hash: t.point.content_hash }])" then="choose" />
    <p v-if="others.length && s.developer.value" class="switch">
      <template v-for="o in others" :key="o">
        <button class="linkish" :data-switch="`${t.point.ref}:${o}`" v-signs:switch="{ on: o, items: readOf(s.slug.value, [{ ref: t.point.ref, hash: t.point.content_hash }]) }" :data-busy="s.busy.value || null" @click="s.choose(t.point.ref, o, t.point.content_hash)">Switch to {{ o }}?</button>
      </template>
      <span class="faint"> You can until the write-up lands.</span>
    </p>

    <button v-if="t.decision && t.stage === 'waiting' && !shown" class="linkish more" :data-read="t.decision.ref" @click="shown = true">Read {{ t.decision.ref }}'s write-up and confirm ▸</button>
    <div v-if="t.decision && t.stage === 'waiting' && shown" v-shows="readOf(s.slug.value, [{ ref: t.decision.ref, hash: shownHash(t.decision) }])" class="writeup" data-test="trail-writeup">
      <h4><span class="mono ref">{{ t.decision.ref }}</span> {{ plainText(t.decision.title) }}</h4>
      <div class="opt chosen"><span class="eyebrow okc">Chosen · {{ t.decision.chosen.label }}</span><BlockText data-field="decision-reason" :text="t.decision.chosen.summary || t.decision.chosen.label" /></div>
      <div v-for="o in t.decision.rejected" :key="o.label" class="opt"><span class="eyebrow">Rejected · {{ o.label }}</span><i data-field="rejected-reason">Lost because: <InlineText :text="o.rejected_reason ?? ''" /></i></div>
      <p class="mono faint small">Answers {{ t.decision.links.map(l => l.requirement).join(', ') }} · settles open point {{ t.point.label }}<template v-if="!t.decision.other_choice?.length"> · written from your choice at {{ clock(t.chosenAt) }}</template></p>
      <ChangedNote v-if="s.developer.value && plan" :items="readOf(s.slug.value, plan.items)" />
      <OtherChoice :of="t.decision.other_choice" />
      <ItemChange :item="t.decision.ref" />
      <div v-if="s.developer.value" class="acts">
        <button v-if="plan" class="btn accept small" :data-busy="s.busy.value || null" :data-trail-confirm="t.decision.ref" v-signs:trail-confirm="{ items: readOf(s.slug.value, plan.items) }" @click="s.confirm(plan.items)">✓ {{ plan.label }}</button>
        <button class="btn small" :data-not-why="t.decision.ref" @click="toggled = !writing">That's not why</button>
        <span v-if="note.trim()" class="tag open" data-test="unsent">Not sent</span>
      </div>
      <SignOffWhy v-else-if="s.canWrite.value" />
      <form v-if="writing" class="why" @submit.prevent="sendBack">
        <input :value="note" placeholder="What was the reason? (optional)" aria-label="Why you chose it" data-test="not-why-note" @input="write(($event.target as HTMLInputElement).value)">
        <button class="btn small" :disabled="!s.developer.value" :data-busy="s.busy.value || null" data-test="not-why-send" v-signs:not-why="{ items: readOf(s.slug.value, [{ ref: t.decision.ref, hash: shownHash(t.decision) }]) }">Send back</button>
      </form>
    </div>
    <p v-if="t.stage === 'done' && t.decision" class="faint small">Folded into {{ t.decision.ref }}'s history</p>
  </article>
</template>

<style scoped>
.trail { border: 1px solid var(--line); border-radius: var(--radius); background: var(--panel); padding: 10px 12px; display: grid; gap: 8px }
.trail.waiting { border-color: var(--open) }
header { display: flex; gap: 8px; align-items: center }
.title { flex: 1; min-width: 0 }
.stops { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px }
.stops li { display: grid; grid-template-columns: 14px 1fr; gap: 8px; align-items: start; font-size: 13px }
.mark { width: 12px; height: 12px; border-radius: 50%; margin-top: 3px; border: 2px solid var(--line-strong) }
.stops li.done .mark { background: var(--accept); border-color: var(--accept) }
.stops li.agents .mark { background: var(--agent); border-color: var(--agent) }
.stops li.waiting .mark { background: var(--open); border-color: var(--open) }
.stops li.todo { color: var(--faint) }
.body { display: grid; gap: 1px; min-width: 0 }
.st { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; font-weight: 500 }
.d { font-size: 12px; overflow-wrap: anywhere }
.switch { font-size: 12.5px; margin: 0 }
.more { font-size: 12.5px; text-align: left }
.linkish { font: inherit; color: var(--agent); background: none; border: 0; padding: 0; cursor: pointer; margin-right: 6px }
.writeup { border-top: 1px solid var(--line); padding-top: 8px; display: grid; gap: 6px }
.writeup h4 { font-size: 13.5px; margin: 0 }
.ref { color: var(--agent) }
.opt { border: 1px solid var(--line); border-radius: 8px; padding: 6px 8px; display: grid; gap: 2px; font-size: 12.5px }
.opt.chosen { border-color: var(--accept); background: var(--accept-soft) }
.okc { color: var(--accept) }
.small { font-size: 11.5px }
.btn.small { font-size: 12px; padding: 4px 10px }
.acts { display: flex; gap: 6px; flex-wrap: wrap }
.why { display: flex; gap: 6px }
.why input { flex: 1; font: inherit; font-size: 12.5px; border: 1px solid var(--line-strong); border-radius: 8px; padding: 4px 8px }
</style>
