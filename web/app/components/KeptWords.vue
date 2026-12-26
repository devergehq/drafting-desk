<script setup lang="ts">
// Words typed about something that is not on this page any more: shown, so that they can be
// copied, and dropped only by the person who wrote them.
defineProps<{ words: { key: string, label: string, text: string }[] }>()
const drafts = useDrafts()
</script>

<template>
  <section v-if="words.length" class="panel kept" data-test="kept-words">
    <h2>Not sent</h2>
    <p class="faint small">You wrote this for something that no longer needs you here. Copy anything you want to keep.</p>
    <div v-for="w in words" :key="w.key" class="one" :data-kept="w.label">
      <span class="mono small">{{ w.label }}</span>
      <p class="text">{{ w.text }}</p>
      <!-- The second half of a double click would drop the next one. -->
      <button class="btn quiet small" @click="$event.detail > 1 || drafts.set(w.key, '')">Delete these words</button>
    </div>
  </section>
</template>

<style scoped>
.kept { padding: 12px 14px; display: grid; gap: 8px; border-color: var(--open) }
.kept h2 { margin: 0; font-size: 15px }
.kept p { margin: 0 }
.small { font-size: 12px }
.one { border-top: 1px solid var(--line); padding-top: 8px; display: grid; gap: 4px; justify-items: start }
.text { white-space: pre-wrap; overflow-wrap: anywhere }
</style>
