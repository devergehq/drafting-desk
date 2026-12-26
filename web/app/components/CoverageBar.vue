<script setup lang="ts">
import { coverageText } from '~/utils/desk'
import type { Coverage } from '~/utils/types'

const props = defineProps<{ coverage: Coverage }>()
const c = computed(() => coverageText(props.coverage))
</script>

<template>
  <div class="cov" :aria-label="`${c.label} requirements covered`">
    <div class="bar"><i :class="{ full: c.complete }" :style="{ width: `${Math.round(c.fraction * 100)}%` }" /></div>
    <span class="num">{{ c.label }}</span>
  </div>
</template>

<style scoped>
.cov { display: grid; grid-template-columns: 110px auto; gap: 8px; align-items: center }
.bar { height: 6px; background: var(--line); border-radius: 3px; position: relative; overflow: hidden }
.bar i { position: absolute; inset: 0 auto 0 0; background: var(--open) }
.bar i.full { background: var(--accept) }
</style>
