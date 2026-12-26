<script setup lang="ts">
// "N new ↓": messages that arrived while you were reading further up. Sits at the bottom
// of the scroll area it is in, and takes you to the newest when clicked.
defineProps<{ count: number }>()
const emit = defineEmits<{ jump: [] }>()
</script>

<template>
  <button v-if="count > 0" class="newpill" data-test="new-pill" @click="emit('jump')">{{ count }} new ↓</button>
</template>

<style scoped>
.newpill { position: sticky; bottom: 8px; justify-self: center; align-self: end; z-index: 2; font: 500 12px var(--body); color: var(--agent-ink, #fff); background: var(--agent); border: 0; border-radius: 999px; padding: 5px 12px; cursor: pointer; box-shadow: 0 4px 12px rgb(0 0 0 / 18%) }
.newpill:hover { filter: brightness(1.08) }
</style>
