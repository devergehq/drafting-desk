<script setup lang="ts">
import type { Stage, StageKey } from '~/utils/projectView'

// The six stages from loaded keys to a document ready to export, with one "now".
defineProps<{ stages: Stage[], current: StageKey | null }>()
</script>

<template>
  <ol class="rail" data-test="journey">
    <li
      v-for="(s, i) in stages" :key="s.key" :data-stage="s.key"
      :class="{ complete: s.complete, now: s.key === current }"
    >
      <span class="step mono">{{ i + 1 }} · {{ s.label }}<b v-if="s.key === current" class="nowtag">now</b></span>
      <span class="val">{{ s.value }}</span>
      <span class="bar"><span :style="{ width: `${s.total ? Math.min(100, (100 * s.done) / s.total) : 0}%` }" /></span>
      <span class="note faint">{{ s.note }}</span>
    </li>
  </ol>
</template>

<style scoped>
.rail { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(6, minmax(0, 1fr)); gap: 8px }
.rail li { background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius); padding: 10px 12px; display: grid; gap: 5px; align-content: start }
.rail li.complete { border-color: var(--accept) }
.rail li.now { border: 2px solid var(--open); padding: 9px 11px }
.step { font-size: 11px; color: var(--faint); display: flex; justify-content: space-between; gap: 6px }
.complete .step { color: var(--accept) }
.now .step { color: var(--open) }
.nowtag { font: 600 10px var(--mono); text-transform: uppercase; letter-spacing: .06em }
.val { font-size: 21px; font-weight: 600; font-variant-numeric: tabular-nums; white-space: nowrap }
.bar { height: 5px; border-radius: 3px; background: var(--panel-2); overflow: hidden }
.bar span { display: block; height: 100%; background: var(--accept) }
.now .bar span { background: var(--open) }
.note { font-size: 12px; line-height: 1.3 }
@media (max-width: 900px) { .rail { grid-template-columns: repeat(2, minmax(0, 1fr)) } }
</style>
