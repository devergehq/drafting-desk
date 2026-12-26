<script setup lang="ts">
import type { OtherChoice } from '~/utils/types'

// A decision can replace the one that was written from the reader's choice, and choose another
// option. Said wherever they confirm it: nobody should have to notice that alone.
defineProps<{ of?: OtherChoice[] }>()
</script>

<template>
  <p v-for="o in of" :key="o.point" class="other" data-test="other-choice">
    <template v-if="o.decides">You chose {{ o.chose }} on point {{ o.point }}. This decision chooses {{ o.decides }}. Confirm it only if you agree with the change.</template>
    <template v-else>You chose {{ o.chose }} on point {{ o.point }}. This decision doesn't say which option it chooses. Confirm it only if it says what you meant.</template>
  </p>
</template>

<style scoped>
.other { margin: 0; font-size: 13px; color: var(--open); overflow-wrap: anywhere }
</style>
