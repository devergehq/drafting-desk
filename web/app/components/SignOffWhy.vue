<script setup lang="ts">
// In the place of the buttons that decide, on a Mac that may not sign off: where that is changed.
// `short`: for a card in a list. The whole text is in the tooltip then.
defineProps<{ short?: boolean }>()
const { signed, noSignOff } = useSignIn()
</script>

<template>
  <span v-if="signed && noSignOff && short" class="tag" data-test="no-sign-off" :title="noSignOff">No sign-off on this Mac</span>
  <p v-else-if="signed && noSignOff" class="faint small" data-test="no-sign-off">{{ noSignOff }}</p>
</template>

<style scoped>
.small { font-size: 12.5px; margin: 0 }
</style>
