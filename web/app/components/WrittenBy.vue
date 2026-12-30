<script setup lang="ts">
import type { Written } from '~/utils/types'
import { writtenText } from '~/utils/writer'

// Which agent wrote this, and on which Mac. Nothing, where no Mac was ever joined to another.
const props = defineProps<{ of: Written | undefined }>()
const text = computed(() => props.of ? writtenText(props.of) : '')
</script>

<template>
  <span v-if="text" class="mono faint by" data-test="written-by">{{ text }}</span>
</template>

<style scoped>
.by { font-size: 11px; overflow-wrap: anywhere }
</style>
