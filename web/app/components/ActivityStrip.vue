<script setup lang="ts">
import { ACTIVITY_HINT, ACTIVITY_LABEL, placeLabel, queueLabel, targetFor } from '~/utils/activity'
import type { Target } from '~/utils/activity'
import { plainText } from '~/utils/markdown'
import { activityWho, listeningOn } from '~/utils/writer'

// The strip in the top bar, the same on every view: what state the agent is in, what it
// is handling, and what you sent that it has not picked up yet.
const s = useSession()
const a = computed(() => s.desk.value!.activity)
const open = ref(false)
const root = ref<HTMLElement | null>(null)

function go(t: Target) {
  open.value = false
  if (t.kind === 'point') s.openPoint(t.ref)
  else if (t.kind === 'section') s.openSection(t.key as never)
  else s.openBoard()
}
const onPlace = computed(() => a.value.on ? placeLabel(s.desk.value!, a.value.on.section, a.value.on.ref) : null)
const on = computed(() => listeningOn(a.value))
const waiting = computed(() => queueLabel(a.value.queue))

function outside(e: MouseEvent) {
  if (open.value && root.value && !root.value.contains(e.target as Node)) open.value = false
}
function esc(e: KeyboardEvent) {
  if (e.key === 'Escape') open.value = false
}
onMounted(() => {
  document.addEventListener('mousedown', outside)
  document.addEventListener('keydown', esc)
})
onUnmounted(() => {
  document.removeEventListener('mousedown', outside)
  document.removeEventListener('keydown', esc)
})
</script>

<template>
  <div ref="root" class="strip" :class="a.state" data-test="activity" :data-state="a.state">
    <span class="state" :title="[ACTIVITY_HINT[a.state], activityWho(a)].filter(Boolean).join(' ')" data-test="activity-state">
      <span class="ind" :class="{ pulse: a.state === 'working' }" aria-hidden="true" />
      {{ ACTIVITY_LABEL[a.state] }}<span v-if="on" class="macs" data-test="listening-on">{{ on }}</span>
    </span>
    <button
      v-if="a.on" class="on" data-test="activity-on" :title="a.on.source === 'activity' ? plainText(a.on.text) : a.on.text"
      @click="go(targetFor(s.desk.value!, a.on.section, a.on.ref))"
    >
      <span class="place mono">{{ onPlace }}</span>
      <InlineText v-if="a.on.source === 'activity'" class="what" data-field="activity" :text="a.on.text" nolinks />
      <span v-else class="what">{{ a.on.text }}</span>
    </button>
    <button
      v-if="waiting" class="queue" data-test="activity-queue" :aria-expanded="open"
      @click="open = !open"
    >{{ waiting }}</button>
    <div v-if="open" class="pop" role="menu" data-test="activity-queue-list">
      <p class="eyebrow">Sent, not picked up yet</p>
      <button
        v-for="q in a.queue" :key="q.id" role="menuitem" class="item" :data-queue-item="q.id"
        @click="go(targetFor(s.desk.value!, q.section, null))"
      >
        <span class="place mono">{{ placeLabel(s.desk.value!, q.section, q.ref) }}</span>
        <span class="what">{{ q.text }}</span>
      </button>
      <p v-if="!a.listening" class="hint">{{ ACTIVITY_HINT.not_listening }}</p>
    </div>
  </div>
</template>

<style scoped>
.strip { position: relative; display: flex; align-items: center; gap: 8px; min-width: 108px; max-width: 460px; height: 32px; padding: 0 4px 0 10px; border: 1px solid var(--line); border-radius: 9px; background: var(--panel-2); font-size: 12.5px }
.strip:has(.queue) { min-width: 240px }
.state, .queue { flex: none }
.state { display: inline-flex; align-items: center; gap: 6px; font-weight: 600; white-space: nowrap }
.ind { width: 8px; height: 8px; border-radius: 50%; background: var(--faint) }
.working .ind { background: var(--agent) }
.working .state { color: var(--agent) }
.waiting_for_you .ind { background: var(--open) }
.waiting_for_you .state { color: var(--open) }
.not_listening .ind { background: var(--gap) }
.not_listening .state { color: var(--gap) }
.idle .state { color: var(--muted) }
.pulse { animation: pulse 1.2s ease-in-out infinite }
@keyframes pulse { 0%, 100% { box-shadow: 0 0 0 0 rgb(79 70 229 / .45) } 50% { box-shadow: 0 0 0 5px rgb(79 70 229 / 0) } }
@media (prefers-reduced-motion: reduce) { .pulse { animation: none } }
button { font: inherit; border: 0; background: transparent; cursor: pointer; color: inherit }
.on { display: flex; gap: 6px; align-items: baseline; min-width: 0; padding: 4px 6px; border-radius: 6px; text-align: left }
.on:hover, .item:hover { background: var(--panel) }
.place { color: var(--agent); white-space: nowrap; font-size: 11.5px; min-width: 0; overflow: hidden; text-overflow: ellipsis }
.what { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; color: var(--ink) }
.macs { font-weight: 400; color: var(--muted); max-width: 120px; overflow: hidden; text-overflow: ellipsis }
.queue { white-space: nowrap; padding: 3px 9px; border-radius: 999px; background: var(--open-soft); color: var(--open); font-weight: 600 }
.not_listening .queue { background: var(--gap-soft); color: var(--gap) }
.pop { position: absolute; top: calc(100% + 6px); right: 0; width: 380px; background: var(--panel); border: 1px solid var(--line-strong); border-radius: var(--radius); box-shadow: 0 8px 24px rgb(0 0 0 / .12); padding: 10px; display: grid; gap: 4px; z-index: 20 }
.item { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 8px; align-items: baseline; padding: 6px 8px; border-radius: 6px; text-align: left }
.hint { font-size: 12px; color: var(--gap); border-top: 1px solid var(--line); padding-top: 8px; margin-top: 4px }
</style>
