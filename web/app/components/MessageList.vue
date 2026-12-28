<script setup lang="ts">
import { sectionLabel, verdictLabel } from '~/utils/board'
import type { Message } from '~/utils/types'
import { messageLabel, pointLabel, readState } from '~/utils/words'
import { sinceMarker } from '~/utils/focus'
import { plainText, renderChat } from '~/utils/markdown'
import { outcomeWord, suggestion, SUGGEST_CLOSE } from '~/utils/close'
import type { Outcome } from '~/utils/types'
import { fromText } from '~/utils/writer'

// A thread: the agent's messages, the developer's, and proposals the developer can accept.
// `since`: the newest id seen on the last visit; a line marks where the new ones start.
const props = defineProps<{ messages: Message[], showTie?: boolean, since?: number | null }>()
const marker = computed(() => sinceMarker(props.messages, props.since ?? null))
const s = useSession()
// Each proposal keeps its own words until they are sent. Its form is open while it holds some,
// unless the reader opened or closed it. One they write in stays, also when it is emptied.
const drafts = useDrafts()
const keyOf = (id: number) => s.draftKey(`change:${id}`)
const toggled = reactive<Record<string, boolean>>({})
const isOpen = (id: number) => toggled[keyOf(id)] ?? drafts.has(keyOf(id))
useUnsent(() => props.messages.some(m => m.kind === 'proposal' && isOpen(m.id) && drafts.has(keyOf(m.id))))

const replies = computed(() => {
  const m = new Map<number, Message[]>()
  for (const x of props.messages) if (x.kind === 'reply' && x.reply_to !== null) m.set(x.reply_to, [...(m.get(x.reply_to) ?? []), x])
  return m
})
const shown = computed(() => props.messages.filter(m => m.kind !== 'reply'))

// Why each agent message is there: the agent's label, or one worked out from the record.
function label(m: Message): string {
  return s.desk.value ? messageLabel(m, s.desk.value.messages, s.desk.value) : m.label
}
function tie(m: Message): string {
  const d = s.desk.value
  if (!d) return ''
  const parts = [m.section === 'board' ? '' : sectionLabel(d, m.section), m.ref ?? ''].filter(Boolean)
  return parts.join(' · ')
}
function when(iso: string) {
  const d = new Date(iso)
  return d.toDateString() === new Date().toDateString() ? 'today' : d.toLocaleDateString(undefined, { day: 'numeric', month: 'short' })
}
// The agent's suggestion to close stands until the session is closed or reopened after it.
function stands(m: Message): boolean {
  const d = s.desk.value
  return !!d && suggestion(d, s.closed.value)?.message.id === m.id
}
function write(id: number, text: string) {
  toggled[keyOf(id)] = true
  drafts.set(keyOf(id), text)
}
async function sendChange(id: number) {
  const key = keyOf(id)
  const sent = drafts.get(key)
  if (!sent.trim()) return
  if (!await s.reply(id, 'change', sent.trim())) return
  // Only the form that was sent, and only its words: the reader may be in another by now.
  if (drafts.get(key) !== sent) return
  drafts.set(key, '')
  toggled[key] = false
}
</script>

<template>
  <ol class="thread" data-test="thread">
    <template v-for="m in shown" :key="m.id">
    <li v-if="marker && marker.before === m.id" class="since mono" data-test="since-marker"><span>New since you looked · {{ marker.count }}</span></li>
    <li :class="['msg', m.author, m.kind]" :data-message="m.id">
      <template v-if="m.kind === 'proposal'">
        <div class="proposal" data-test="proposal">
          <div class="ph">
            <span class="eyebrow agentc">Proposed change</span>
            <span v-if="m.answered" class="tag" :class="m.answered === 'accept' ? 'ok' : ''">{{ verdictLabel(m.answered) }}</span>
            <span v-else class="tag open">Waiting for you</span>
          </div>
          <h3>{{ plainText(m.title) }}</h3>
          <!-- eslint-disable-next-line vue/no-v-html -- sanitised in renderChat -->
          <div v-if="m.body" class="body md" data-test="message-body" v-html="renderChat(m.body)" />
          <p v-if="m.touches.length && s.desk.value" class="touches mono">Touches <span>{{ m.touches.map(t => sectionLabel(s.desk.value!, t)).join(' · ') }}</span></p>
          <div v-if="!m.answered && s.developer.value" class="row">
            <button class="btn accept" :data-busy="s.busy.value || null" data-test="accept" v-signs:accept="m.id" @click="s.reply(m.id, 'accept')">✓ Accept</button>
            <button class="btn" :disabled="s.busy.value" @click="toggled[keyOf(m.id)] = !isOpen(m.id)">Change it</button>
            <button v-signs:not-now="m.id" class="btn quiet" :data-busy="s.busy.value || null" @click="s.reply(m.id, 'not_now')">Not now</button>
            <span v-if="drafts.has(keyOf(m.id))" class="tag open" data-test="unsent">Not sent</span>
          </div>
          <SignOffWhy v-else-if="!m.answered && s.canWrite.value" />
          <form v-if="isOpen(m.id)" class="change" @submit.prevent="sendChange(m.id)">
            <input :value="drafts.get(keyOf(m.id))" placeholder="What should change?" aria-label="What should change?" @input="write(m.id, ($event.target as HTMLInputElement).value)">
            <button v-signs:change="m.id" class="btn" :disabled="!s.developer.value || !drafts.has(keyOf(m.id))" :data-busy="s.busy.value || null">Send</button>
          </form>
          <p v-for="r in replies.get(m.id) ?? []" :key="r.id" class="verdict">You: {{ verdictLabel(r.verdict) }}<template v-if="r.body"> — {{ r.body }}</template><template v-if="fromText(r)"> · {{ fromText(r) }}</template></p>
          <WrittenBy :of="s.pkg.value?.writers?.[`M-${m.id}`]" />
        </div>
      </template>
      <template v-else-if="m.author === 'agent' && m.intent === SUGGEST_CLOSE">
        <div class="suggest" data-test="suggest-card">
          <div class="ph">
            <span class="eyebrow agentc">Agent suggests closing · {{ when(m.created_at) }}</span>
            <span v-if="stands(m)" class="tag agent">Your call</span>
          </div>
          <h3>Close as {{ outcomeWord(m.option as Outcome) }}?</h3>
          <BlockText class="reason" data-field="suggest-reason" :text="m.body" />
          <div v-if="stands(m) && s.signedIn.value" class="row">
            <button class="btn" :class="{ accept: m.option === 'shipped' }" data-test="suggest-review" @click="s.closing.value = { outcome: m.option as Outcome }">Review and close…</button>
          </div>
          <SignOffWhy v-else-if="stands(m)" />
          <p v-else class="faint small">No longer open: the session was closed or reopened since.</p>
        </div>
      </template>
      <template v-else-if="m.author === 'agent'">
        <AgentMark />
        <div class="content">
          <span class="eyebrow agentc">Agent<template v-if="label(m)"> · <span class="label" :class="{ own: m.label }" data-test="message-label">{{ plainText(label(m)) }}</span></template><template v-if="showTie && tie(m)"> · {{ tie(m) }}</template> · {{ when(m.created_at) }}</span>
          <!-- eslint-disable-next-line vue/no-v-html -- sanitised in renderChat -->
          <div class="body md" data-test="message-body" v-html="renderChat(m.body)" />
          <WrittenBy :of="s.pkg.value?.writers?.[`M-${m.id}`]" />
        </div>
      </template>
      <template v-else>
        <span class="you mono">You</span>
        <div class="content">
          <span class="eyebrow">
            <template v-if="m.kind === 'choice'">Your answer · {{ s.desk.value ? pointLabel(m.ref, s.desk.value) : m.ref }}</template>
            <template v-else-if="m.intent === 'not_why'">You sent {{ m.ref }} back · that's not why</template>
            <template v-else>You<template v-if="showTie && tie(m)"> · {{ tie(m) }}</template></template>
            · <span data-test="read-state">{{ s.desk.value ? readState(m, s.desk.value) : m.read ? 'read by the agent' : 'not read yet' }}</span><span v-if="fromText(m)" data-test="from-mac"> · {{ fromText(m) }}</span>
          </span>
          <p class="body" :class="{ chosen: m.kind === 'choice' }">{{ m.body }}</p>
        </div>
      </template>
    </li>
    </template>
  </ol>
</template>

<style scoped>
.since { display: flex; align-items: center; gap: 10px; font-size: 10.5px; letter-spacing: .06em; color: var(--agent); text-transform: uppercase }
.since::before, .since::after { content: ''; flex: 1; border-top: 1px solid var(--agent-line) }
.thread { list-style: none; margin: 0; padding: 0; display: grid; gap: 14px }
.msg { display: flex; gap: 10px; align-items: flex-start }
.content { display: grid; gap: 2px; min-width: 0 }
.agentc { color: var(--agent) }
.label { color: var(--muted) }
.label.own { color: var(--open) }
.body { white-space: pre-wrap; overflow-wrap: anywhere }
/* Agent text, as basic markdown, fitted to the panel. */
.body.md { white-space: normal; font-size: 13.5px; line-height: 1.5; min-width: 0 }
.md :deep(p), .md :deep(ul), .md :deep(ol), .md :deep(pre) { margin: 0 0 6px }
.md :deep(> :first-child) { margin-top: 0 }
.md :deep(> :last-child) { margin-bottom: 0 }
.md :deep(ul), .md :deep(ol) { padding-left: 20px }
.md :deep(li) { margin: 0 }
.md :deep(li > p) { margin: 0 }
.md :deep(a) { color: var(--agent); text-decoration: underline; text-underline-offset: 2px; overflow-wrap: anywhere }
.md :deep(code) { font-family: var(--mono, ui-monospace, monospace); font-size: 12.5px; background: var(--panel-2); border-radius: 4px; padding: 0 3px; overflow-wrap: anywhere }
.md :deep(pre) { background: var(--panel-2); border: 1px solid var(--line); border-radius: 6px; padding: 6px 8px; overflow-x: auto; max-width: 100% }
.md :deep(pre code) { background: none; padding: 0; overflow-wrap: normal; white-space: pre }
.md :deep(blockquote) { margin: 0 0 6px; padding-left: 8px; border-left: 2px solid var(--line-strong); color: var(--muted) }
.md :deep(hr) { border: 0; border-top: 1px solid var(--line); margin: 6px 0 }
.you { width: 26px; height: 26px; border-radius: 7px; background: var(--panel-2); border: 1px solid var(--line); display: inline-grid; place-items: center; font-size: 9px; flex: none; color: var(--muted) }
.chosen { font-weight: 600; color: var(--accept) }
.msg.proposal { display: block }
.proposal { border: 1px solid var(--agent-line); border-radius: var(--radius); padding: 12px; display: grid; gap: 8px; background: var(--panel) }
.ph { display: flex; justify-content: space-between; align-items: center; gap: 8px }
.touches { color: var(--faint); font-size: 11px }
.touches span { color: var(--muted) }
.row { display: flex; gap: 6px; flex-wrap: wrap }
.change { display: flex; gap: 6px }
.change input { flex: 1; font: inherit; border: 1px solid var(--line-strong); border-radius: 8px; padding: 5px 8px }
.verdict { font-size: 12.5px; color: var(--muted) }
.msg.say:has(.suggest) { display: block }
.suggest { border: 1px solid var(--agent-line); border-radius: var(--radius); padding: 12px; display: grid; gap: 6px; background: var(--agent-soft) }
.suggest h3 { margin: 0; font-size: 14px }
.reason { margin: 0 }
.small { font-size: 12px; margin: 0 }
</style>
