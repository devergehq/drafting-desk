<script setup lang="ts">
import { plainText } from '~/utils/markdown'
import type { Point } from '~/utils/types'

// What the agent noted as the reader's answer from the conversation: the yes or no that makes it
// their answer, or not. Any option can still be chosen beside it.
const props = defineProps<{ point: Point }>()
const s = useSession()
const h = computed(() => props.point.heard)
const title = computed(() => props.point.options.find(o => o.label === h.value?.option)?.title ?? '')
const items = computed(() => readHeard(s.slug.value, props.point))

async function answer(agreed: boolean) {
  const asked = items.value.at(-1)
  // Whatever is noted here next is new, and not this one changed.
  if (await s.answerHeard(props.point, agreed) && asked) useShown().forget(asked.id)
}
</script>

<template>
  <section v-if="h" v-shows="items" class="heard" data-test="heard" :data-heard="point.ref">
    <span class="tag open">Said in the conversation</span>
    <p data-test="heard-text">The agent noted that you chose {{ h.option }}: {{ plainText(title) }}. It counts once you confirm it.</p>
    <p class="words" data-test="heard-words">The agent noted: “<InlineText :text="h.words" />”</p>
    <template v-if="s.developer.value">
      <ChangedNote :items="items" then="answer" />
      <div class="acts">
        <button class="btn" data-test="heard-yes" :data-busy="s.busy.value || null" v-signs:heard-yes="{ on: 'yes', items }" @click="answer(true)">✓ Yes, I chose {{ h.option }}</button>
        <button class="btn" data-test="heard-no" :data-busy="s.busy.value || null" v-signs:heard-no="{ on: 'no', items }" @click="answer(false)">No, that's not my answer</button>
      </div>
    </template>
    <SignOffWhy v-else-if="s.canWrite.value" />
  </section>
</template>

<style scoped>
.heard { display: grid; gap: 8px; justify-items: start; padding: 10px 12px; border: 1px solid var(--open); border-radius: 8px; font-size: 13px }
p { margin: 0; overflow-wrap: anywhere }
.words { color: var(--muted) }
.acts { display: flex; gap: 8px; flex-wrap: wrap }
.acts .btn { white-space: normal }
</style>
