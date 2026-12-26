<script setup lang="ts">
// The words sent are ones the desk already has from an earlier try. Only the reader knows whether
// that is what they wanted, or whether they mean to say the same once more.
defineProps<{ busy: boolean }>()
defineEmits<{ again: [], once: [] }>()
</script>

<template>
  <div class="ask" data-test="ask-again">
    <p role="status">The desk already has these words, from an earlier try. Do you want to send them a second time?</p>
    <div class="acts">
      <button type="button" class="btn" :data-busy="busy || null" data-test="send-again" v-signs:send-again="'again'" @click="$emit('again')">Send them again</button>
      <button type="button" class="btn quiet" :data-busy="busy || null" data-test="once-is-enough" v-signs:once-is-enough="'once'" @click="$emit('once')">No, once is enough</button>
    </div>
  </div>
</template>

<style scoped>
.ask { display: grid; gap: 6px; border-left: 3px solid var(--open); background: var(--open-soft); border-radius: 6px; padding: 8px 10px; font-size: 13px }
.ask p { margin: 0 }
.acts { display: flex; flex-wrap: wrap; gap: 6px }
</style>
