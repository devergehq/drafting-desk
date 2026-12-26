<script setup lang="ts">
import type { Read, Then } from '~/utils/shown'

// Beside a control that signs something: says that it changed since the reader looked, and that
// the next press will not count yet.
const props = withDefaults(defineProps<{ items: Read[], then?: Then }>(), { then: 'confirm' })
const shown = useShown()
const text = computed(() => {
  const now = shown.changed(props.items)
  return now.length ? shown.text(now, props.then) : ''
})
</script>

<template>
  <p v-if="text" class="changed" role="alert" data-test="changed-note">{{ text }}</p>
</template>

<style scoped>
.changed { margin: 0; padding: 6px 10px; border-radius: 8px; font-size: 12.5px; color: var(--open); background: var(--open-soft) }
</style>
