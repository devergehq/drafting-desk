<script setup lang="ts">
import { cardNote, trails } from '~/utils/trail'

// Once he has chosen, a question card shows one line instead of its options: where the
// choice is now, and a way to it. In flight it opens the trail in the agent panel; once
// confirmed it goes to the decision.
const props = defineProps<{ point: string }>()
const s = useSession()
const trail = computed(() => s.desk.value && s.pkg.value ? trails(s.desk.value, s.pkg.value).find(t => t.point.ref === props.point) ?? null : null)
function go() {
  const t = trail.value
  if (!t) return
  if (t.stage === 'done' && t.decision) s.openItem('decisions', t.decision.ref)
  else s.openTrail(t.point.ref)
}
</script>

<template>
  <button v-if="trail" class="note" :class="trail.stage" data-test="trail-note" :data-trail-note="point" @click="go">{{ cardNote(trail) }}</button>
</template>

<style scoped>
.note { font: inherit; font-size: 13px; text-align: left; border: 1px dashed var(--agent-line); background: var(--agent-soft); color: var(--agent); border-radius: 8px; padding: 6px 10px; cursor: pointer }
.note.waiting { border-color: var(--open); background: var(--open-soft); color: var(--open) }
.note.done { border-color: var(--line-strong); background: none; color: var(--muted) }
</style>
