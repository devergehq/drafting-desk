<script setup lang="ts">
import { COMPOSER_ROWS } from '~/utils/focus'
import type { Had } from '~/utils/once'

// Where the developer writes to the agent. The message goes to the server's developer
// path; the agent reads it with `drafting-desk inbox` and answers here.
// It grows a row at a time to COMPOSER_ROWS, then scrolls inside itself. What is
// typed is kept until it is sent, under `draftKey`, or else under what it is about.
// `room`: the most height all of this may take, where that is less than eight rows need.
const props = withDefaults(defineProps<{ section: string, refId?: string | null, placeholder: string, withNotYet?: boolean, takesDrafts?: boolean, draftKey?: string | null, room?: number | null }>(), { refId: null, withNotYet: false, takesDrafts: false, draftKey: null, room: null })
/** All of its height but the text's own: it changes with the question above the box. */
/** `wants`: the height it takes with room for all it may show. Its own height follows the room a
 *  frame later, and must not decide what else has room. */
const emit = defineEmits<{ frame: [px: number], wants: [px: number] }>()
const s = useSession()
const { signInHow, answered } = useDesk()
const drafts = useDrafts()
const key = () => s.draftKey(props.draftKey ?? `point:${props.refId}`)
const text = useDraft(key)
useUnsent(() => !!text.value.trim())
const lines = computed(() => text.value ? text.value.split('\n').length : 0)
const box = ref<HTMLTextAreaElement | null>(null)
const all = ref<HTMLElement | null>(null)
const frame = ref(0)
/** What `room` leaves for the text: all but the frame, the line below, and the question above. */
const textRoom = computed(() => props.room === null ? null : props.room - frame.value)
function measure() {
  const e = box.value
  if (!all.value || !e) return
  frame.value = all.value.offsetHeight - e.offsetHeight
  emit('frame', frame.value)
  const most = COMPOSER_ROWS * parseFloat(getComputedStyle(e).lineHeight) + 8
  emit('wants', frame.value + Math.min(e.scrollHeight, Math.round(most)))
}
useSizes(() => [all.value], measure)
// A row more changes no size where the box is as high as it may be.
watch(text, measure, { flush: 'post' })
// Enter presses this button, so it is judged as one press like any other.
const go = ref<HTMLButtonElement | null>(null)

// "Ask the agent to revisit" leaves words here; nothing is sent until the developer sends.
watch(() => s.drafted.value, (d) => {
  if (!props.takesDrafts || d === null) return
  text.value = d
  s.drafted.value = null
  nextTick(() => {
    const e = box.value
    if (!e) return
    e.focus()
    e.setSelectionRange(e.value.length, e.value.length)
  })
}, { immediate: true })

/** The desk already had these words. Asked only while they are the ones in the box. */
const had = ref<Had | null>(null)
const place = computed(() => `${props.section} ${props.refId}`)
watch(place, () => { had.value = null })
async function send() {
  const body = text.value.trim()
  if (!body || s.busy.value) return
  const [from, at, words] = [key(), place.value, text.value]
  // The box stays open meanwhile: closed, it would lose the focus, and the next words would act as keys.
  const r = await s.say(props.section, props.refId ?? null, body)
  const same = drafts.get(from) === words
  if (r.sent) had.value = null
  if (r.sent && same) drafts.set(from, '')
  if (!r.had) return
  if (same && key() === from && place.value === at) had.value = { words, press: r.had }
  // They have gone on, and are not asked about words they no longer see.
  else s.notice.value = saved({ again: true }, '')
}
/** What the reader answered. Its button goes away, so the box takes the focus: see above. */
function answer(again: boolean) {
  const h = had.value
  if (!h) return
  answered(h.press)
  box.value?.focus()
  if (again) return void send()
  had.value = null
  if (text.value === h.words) text.value = ''
}
</script>

<template>
  <div ref="all" class="composer">
    <AskAgain v-if="had && had.words === text && s.canWrite.value" :busy="s.busy.value" @again="answer(true)" @once="answer(false)" />
    <form class="box" @submit.prevent="send">
      <textarea
        ref="box" v-model="text" rows="1" :placeholder="s.canWrite.value ? placeholder : s.closed.value ? 'Closed: reopen the session to write to the agent.' : `Read-only: ${signInHow} to write.`"
        :disabled="!s.canWrite.value" data-test="composer" :aria-label="placeholder"
        :style="{ '--rows': COMPOSER_ROWS, '--room': textRoom === null ? undefined : `${textRoom}px` }"
        @keydown.enter.exact.prevent="go?.click()"
      />
      <button v-if="props.withNotYet === true" type="button" class="btn quiet" :disabled="!s.developer.value" :data-busy="s.busy.value || null" data-test="not-yet" v-signs:not-yet="`${section} ${refId}`" @click="s.notYet(section, refId ?? null)">Not yet</button>
      <button ref="go" v-signs:send="`${section} ${refId}`" type="submit" class="send" :disabled="!s.canWrite.value || !text.trim()" :data-busy="s.busy.value || null" data-test="send" aria-label="Send to the agent">
        <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M12 19V5M5 12l7-7 7 7" /></svg>
      </button>
    </form>
    <p v-if="text" class="foot mono" data-test="composer-hint"><span>Shift-Enter new line · Enter sends</span><span>{{ lines }} line{{ lines === 1 ? '' : 's' }}</span></p>
    <p v-else-if="s.canWrite.value && !s.developer.value" class="foot mono" data-test="no-approval">What you write from here is no approval.</p>
    <p v-else class="foot mono">The agent makes every change. You decide.</p>
  </div>
</template>

<style scoped>
.composer { display: grid; gap: 6px }
.box { display: flex; align-items: flex-end; gap: 6px; border: 1px solid var(--line-strong); background: var(--panel-2); border-radius: var(--radius); padding: 6px 6px 6px 12px }
/* Grows with what is typed, a row at a time, to --rows rows; then it scrolls. */
textarea { flex: 1; border: 0; background: transparent; font: inherit; line-height: 1.45; resize: none; min-height: 28px; max-height: min(calc(var(--rows) * 1lh + 8px), var(--room, 100vh)); overflow-y: auto; padding: 4px 0; color: var(--ink); field-sizing: content }
textarea:focus { outline: none }
.send { border: 0; background: transparent; color: var(--agent); cursor: pointer; padding: 6px; border-radius: 6px }
.send:disabled, .send[data-busy] { color: var(--faint); cursor: not-allowed }
.foot { font-size: 10.5px; color: var(--faint); letter-spacing: .04em; display: flex; justify-content: space-between; gap: 8px }
</style>
