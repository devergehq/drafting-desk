<script setup lang="ts">
import type { Counts } from '~/utils/types'

// One count map, used by every screen. "Need you" is the store's one rule: open points
// nobody has answered, plus everything still to confirm.
// `closed`: the session is closed, so nothing here is a call to action: the counts stay,
// in neutral, as what was left open at close.
const props = defineProps<{ counts: Counts, canReview?: boolean, closed?: boolean }>()
const emit = defineEmits<{ review: [] }>()
const toAnswer = computed(() => props.counts.needs_you - props.counts.to_confirm)
const parts = computed(() => {
  const out: string[] = []
  const n = toAnswer.value
  if (n) out.push(`${n} open point${n === 1 ? '' : 's'}${props.closed ? '' : ' to answer'}`)
  if (props.counts.to_confirm) out.push(`${props.counts.to_confirm} ${props.closed ? 'unconfirmed' : 'to confirm'}`)
  return out.join(' · ')
})
</script>

<template>
  <div class="chips" data-test="chips">
    <component
      :is="!closed && canReview && counts.to_confirm ? 'button' : 'span'" class="chip needs" :class="{ live: !closed && counts.needs_you > 0, click: !closed && canReview && counts.to_confirm }"
      data-test="chip-needs-you" :data-closed="closed ? '' : undefined" @click="!closed && canReview && counts.to_confirm && emit('review')"
    >
      <template v-if="closed"><span class="dot" /><b>{{ counts.needs_you }}</b> left open at close</template>
      <template v-else><span class="dot" :class="counts.needs_you ? 'open' : 'ok'" /><b>{{ counts.needs_you }}</b> need{{ counts.needs_you === 1 ? 's' : '' }} you</template>
      <span v-if="parts" class="faint parts">{{ parts }}</span>
    </component>
    <span class="chip" data-test="chip-decisions"><span class="dot ok" /><b>{{ counts.decisions }}</b> decision{{ counts.decisions === 1 ? '' : 's' }}</span>
    <span v-if="counts.scope_questions" class="chip" data-test="chip-scope"><span class="dot open" /><b>{{ counts.scope_questions }}</b> scope question{{ counts.scope_questions === 1 ? '' : 's' }}</span>
    <span class="chip" data-test="chip-gaps"><span class="dot gap" /><b>{{ counts.gaps }}</b> {{ counts.gaps === 1 ? 'criterion' : 'criteria' }} with nothing on {{ counts.gaps === 1 ? 'it' : 'them' }}</span>
    <span class="chip" data-test="chip-covered"><span class="dot" /><b>{{ counts.covered }} / {{ counts.total }}</b> criteria covered</span>
  </div>
</template>

<style scoped>
.chips { display: flex; flex-wrap: wrap; gap: 8px }
.chip { display: inline-flex; align-items: center; gap: 8px; background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius); padding: 7px 12px; color: var(--muted); font: inherit }
.chip b { font-size: 18px; color: var(--ink); font-variant-numeric: tabular-nums }
.needs.live { border-color: var(--open) }
.needs.click { cursor: pointer }
.needs.click:hover { border-color: var(--agent-line) }
.parts { font-size: 12px }
</style>
