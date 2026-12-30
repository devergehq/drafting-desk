<script setup lang="ts">
import { affectsText, changeOn, changeText, confirmFirst, editedTexts, noLabel, onlyNo, yesLabel } from '~/utils/changes'
import type { Change } from '~/utils/changes'

// On an item that would replace a confirmed one, or that the agent asks to edit or to withdraw:
// the question and its two answers, one at a time. On an item in force that another would replace:
// where the question is. On any other item: nothing.
const props = defineProps<{
  item: string
  /** As a list that stays as it was opened shows it. Without it, as it is now. */
  shown?: Change
  /** What the page does around the answer, such as going to the next item. */
  around?: (send: () => Promise<boolean>) => Promise<boolean>
  /** In the list of many edits: what stands in the slot takes the place of the yes. */
  row?: boolean
}>()
const s = inject(CHANGES)!
const c = computed(() => props.shown ?? (s.pkg.value ? changeOn(s.pkg.value, props.item) : null))
const by = computed(() => {
  const p = s.pkg.value
  return p ? [...p.sheets, ...p.decisions].find(x => x.ref === props.item)?.waiting?.by ?? null : null
})
const first = computed(() => s.pkg.value && c.value ? confirmFirst(s.pkg.value, c.value) : [])
const no = computed(() => c.value ? onlyNo(c.value) : '')
const texts = computed(() => c.value ? editedTexts(c.value) : [])
const wordsOf = (ref: string) => s.pkg.value?.requirements.find(r => r.ref === ref)?.text ?? ''
const items = computed(() => c.value ? readChange(s.slug.value, c.value) : [])
const drafts = useDrafts()
const key = computed(() => s.keepKey(props.item))
const note = useDraft(() => key.value)
useUnsent(() => !!c.value && !!note.value.trim())

// Reports itself while its answers are on the screen: what was not saved is then said here.
const unsaved = computed(() => c.value ? s.unsaved.on(c.value.old.ref) : '')
watch([s.slug, () => s.developer.value ? c.value?.old.ref : undefined], ([, ref], _, gone) => {
  if (ref) gone(s.unsaved.asked(ref))
}, { immediate: true })

async function answer(agreed: boolean) {
  const change = c.value
  if (!change) return
  const at = key.value
  const sent = note.value
  const asked = readAsked(s.slug.value, change)
  const send = () => s.answerChange(change, agreed, agreed ? '' : sent.trim())
  const ok = await (props.around ? props.around(send) : send())
  // Whatever is asked here next is new, and not this one changed.
  if (ok) useShown().forget(asked.id)
  // Words typed since are not the ones that were sent.
  if (ok && drafts.get(at) === sent) drafts.set(at, '')
}
</script>

<template>
  <section v-if="c" v-shows="items" class="change" :class="{ row }" data-test="change" :data-change="c.old.ref">
    <p v-if="!c.by && !c.edit" data-test="change-text">The agent asks to withdraw this: <InlineText :text="c.reason" /> {{ changeText(c) }}</p>
    <p v-else-if="!row" data-test="change-text">{{ changeText(c) }}</p>
    <p v-if="c.by" class="old"><span class="mono">{{ c.old.ref }}</span> <InlineText :text="c.old.title" /></p>
    <div v-if="c.edit" class="edit" data-test="change-edit">
      <dl v-for="t in texts" :key="t.key" :data-edited="t.key">
        <div v-for="side in (['was', 'now'] as const)" :key="side">
          <dt>{{ side === 'was' ? 'In force' : 'New' }}<template v-if="t.name"> · {{ t.name }}</template></dt>
          <dd :data-test="`edit-${side}`"><template v-for="(p, i) in t[side]" :key="i"><del v-if="p.op === 'del'">{{ p.text }}</del><ins v-else-if="p.op === 'add'">{{ p.text }}</ins><template v-else>{{ p.text }}</template></template><i v-if="!t[side].length">Nothing</i></dd>
        </div>
      </dl>
      <dl v-if="c.edit.to.mermaid !== undefined" data-edited="mermaid">
        <div v-for="[name, source] in [['In force', c.edit.was.mermaid], ['New', c.edit.to.mermaid]]" :key="name">
          <dt>{{ name }} · The drawing</dt>
          <dd><MermaidFigure v-if="source" :id="`${c.old.ref}-${name}`" :source="source" :title="`${c.old.ref}, ${name}`" /><i v-else>Nothing</i></dd>
        </div>
      </dl>
      <p v-for="l in c.edit.to.links" :key="l.requirement" data-test="edit-link">New link: <span class="mono">{{ l.requirement }}</span><template v-if="l.role === 'illustrates'"> (illustrates)</template><template v-if="wordsOf(l.requirement)">{{ ' ' }}<InlineText :text="wordsOf(l.requirement)" /></template><template v-if="l.rationale"> · <InlineText :text="l.rationale" /></template></p>
      <p v-for="r in c.edit.to.refs" :key="r.to" data-test="edit-ref">New reference: {{ r.role }} <span class="mono">{{ r.to }}</span></p>
      <p v-for="(w, i) in c.edit.to.why" :key="i" data-test="edit-why">Why: <InlineText :text="w.reason" /><span v-if="w.ruling || w.cause === 'spec'" class="faint"> · {{ w.ruling ? `ruling ${w.ruling}` : 'the spec changed' }}</span></p>
      <p v-if="affectsText(c)" class="first" data-test="change-affects">{{ affectsText(c) }}</p>
    </div>
    <template v-if="s.developer.value">
      <ChangedNote :items="items" :then="row ? 'tick it' : 'answer'" />
      <p v-if="no" class="first" data-test="change-only-no">{{ no }}</p>
      <p v-else-if="first.length" class="first" data-test="change-first">Confirm {{ first.join(', ') }} first: {{ c.by?.ref ?? c.old.ref }} answers {{ first.length === 1 ? 'it' : 'them' }}.</p>
      <p v-if="unsaved" class="unsaved" role="alert" data-test="change-unsaved">{{ unsaved }}</p>
      <div class="acts">
        <slot>
          <button class="btn" data-test="change-yes" :disabled="!!no || !!first.length" :data-busy="s.busy.value || null" v-signs:change-yes="{ on: 'yes', items }" @click="answer(true)">{{ yesLabel(c) }}</button>
        </slot>
        <button class="btn" data-test="change-no" :data-busy="s.busy.value || null" v-signs:change-no="{ on: 'no', items }" @click="answer(false)">{{ noLabel(c) }}</button>
      </div>
      <label class="note">
        <span>Why keep {{ c.old.ref }}{{ c.edit ? ' as it is' : '' }}? The agent reads this. (optional)</span>
        <input v-model="note" data-test="change-note">
      </label>
    </template>
    <SignOffWhy v-else />
  </section>
  <p v-else-if="by" class="change quiet" data-test="change-elsewhere">In force. {{ by }} would replace this, and waits for your answer.</p>
</template>

<style scoped>
.change { display: grid; gap: 8px; margin: 0; padding: 10px 12px; border: 1px solid var(--open); border-radius: 8px; font-size: 13px }
.change.quiet { border-color: var(--line); color: var(--muted) }
p { margin: 0 }
.old { color: var(--muted) }
.old .mono { color: var(--agent) }
.first { color: var(--open) }
.unsaved { padding: 6px 8px; border-radius: 6px; background: var(--gap-soft); color: var(--gap) }
.edit, .edit dl { display: grid; gap: 8px; margin: 0; min-width: 0 }
.edit dt { font-size: 12px; color: var(--muted) }
.edit dd { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.55 }
.edit del { color: var(--gap); text-decoration-color: var(--gap); background: var(--gap-soft); border-radius: 3px }
.edit ins { text-decoration: none; color: var(--accept); background: var(--accept-soft); border-radius: 3px }
.edit .mono { color: var(--agent) }
.acts { display: flex; gap: 8px; flex-wrap: wrap }
.acts .btn { white-space: normal }
.change.row { padding: 0; border: 0 }
.row .acts { justify-content: space-between; align-items: center }
@media (min-width: 700px) { .row .edit dl { grid-template-columns: 1fr 1fr } }
.note { display: grid; gap: 3px; font-size: 12px; color: var(--muted) }
.note input { font: inherit; width: 100%; border: 1px solid var(--line-strong); border-radius: 8px; padding: 5px 8px }
</style>
