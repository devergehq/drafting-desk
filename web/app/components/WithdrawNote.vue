<script setup lang="ts">
import type { Point } from '~/utils/types'

// The agent asks to withdraw a question that the reader has answered: their yes or no. Until then
// the question and the answer stand.
const props = defineProps<{ point: Point }>()
const s = useSession()
const w = computed(() => props.point.withdrawal)
const items = computed(() => readWithdrawal(s.slug.value, props.point))
const drafts = useDrafts()
const key = computed(() => s.keepKey(props.point.ref))
const note = useDraft(() => key.value)
useUnsent(() => !!w.value && !!note.value.trim())

async function answer(agreed: boolean) {
  const asked = items.value.at(-1)
  const [at, sent] = [key.value, note.value]
  if (!await s.answerWithdrawal(props.point, agreed, agreed ? '' : sent.trim())) return
  // Whatever is asked here next is new, and not this one changed.
  if (asked) useShown().forget(asked.id)
  // Words typed since are not the ones that were sent.
  if (drafts.get(at) === sent) drafts.set(at, '')
}
</script>

<template>
  <section v-if="w" v-shows="items" class="withdraw" data-test="withdraw" :data-withdraw="point.ref">
    <p data-test="withdraw-text">The agent asks to withdraw this question: <InlineText :text="w.reason" /></p>
    <p data-test="withdraw-stays">Your answer {{ point.answer?.option }} stays until you agree.</p>
    <template v-if="s.developer.value">
      <ChangedNote :items="items" then="answer" />
      <div class="acts">
        <button class="btn" data-test="withdraw-yes" :data-busy="s.busy.value || null" v-signs:withdraw-yes="{ on: 'yes', items }" @click="answer(true)">Withdraw {{ point.ref }}</button>
        <button class="btn" data-test="withdraw-no" :data-busy="s.busy.value || null" v-signs:withdraw-no="{ on: 'no', items }" @click="answer(false)">Keep {{ point.ref }}</button>
      </div>
      <label class="why">
        <span>Why keep {{ point.ref }}? The agent reads this. (optional)</span>
        <input v-model="note" data-test="withdraw-note">
      </label>
    </template>
    <SignOffWhy v-else-if="s.canWrite.value" />
  </section>
</template>

<style scoped>
.withdraw { display: grid; gap: 8px; padding: 10px 12px; border: 1px solid var(--open); border-radius: 8px; font-size: 13px }
p { margin: 0; overflow-wrap: anywhere }
.acts { display: flex; gap: 8px; flex-wrap: wrap }
.acts .btn { white-space: normal }
.why { display: grid; gap: 3px; font-size: 12px; color: var(--muted) }
.why input { font: inherit; width: 100%; border: 1px solid var(--line-strong); border-radius: 8px; padding: 5px 8px }
</style>
