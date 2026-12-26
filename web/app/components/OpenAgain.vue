<script setup lang="ts">
import type { Point } from '~/utils/types'

// A question that a decision had settled, until that decision was withdrawn: which one, and why.
const props = defineProps<{ point: Point }>()
const last = computed(() => props.point.state === 'open' || props.point.state === 'answered' ? props.point.settled_before.at(-1) ?? null : null)
</script>

<template>
  <p v-if="last" class="again" data-test="open-again">{{ last.decision }} settled this and was withdrawn: <InlineText :text="last.reason" /></p>
</template>

<style scoped>
.again { margin: 0; font-size: 12.5px; color: var(--muted) }
</style>
