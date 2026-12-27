<script setup lang="ts">
import { outcomeWord, suggestion } from '~/utils/close'
import { prLabel, safePr } from '~/utils/links'
import { plainText } from '~/utils/markdown'

// The session's close-out controls in the top bar: its PR, the agent's suggestion to close
// (a chip that opens the Close sheet pre-filled), and Close itself.
const s = useSession()
const pr = computed(() => safePr(s.pkg.value?.session.pr_url))
const suggested = computed(() => s.desk.value ? suggestion(s.desk.value, s.closed.value) : null)
</script>

<template>
  <span class="controls">
    <a v-if="pr" class="pr mono" :href="pr" target="_blank" rel="noopener noreferrer" data-test="top-pr" :title="pr">{{ prLabel(pr) }} ↗</a>
    <button
      v-if="suggested && s.signedIn.value" class="chip" data-test="suggest-chip" :title="`Agent suggests closing: ${outcomeWord(suggested.outcome)}. ${plainText(suggested.reason)}`"
      @click="s.closing.value = { outcome: suggested.outcome }"
    >Agent suggests closing: {{ outcomeWord(suggested.outcome) }}</button>
    <span v-else-if="suggested" class="chip static" data-test="suggest-chip" :title="`Agent suggests closing: ${outcomeWord(suggested.outcome)}. ${plainText(suggested.reason)}`">Agent suggests closing: {{ outcomeWord(suggested.outcome) }}</span>
    <button v-if="s.signedIn.value && !s.closed.value" class="btn small" data-test="close-open" @click="s.closing.value = { outcome: null }">Close…</button>
  </span>
</template>

<style scoped>
.controls { display: inline-flex; gap: 8px; align-items: center; flex: none }
.pr, .btn { flex: none }
.pr { font-size: 12px; color: var(--agent); text-decoration: none; white-space: nowrap }
.pr:hover { text-decoration: underline }
.chip { font: 500 12px var(--body); color: var(--agent); background: var(--agent-soft); border: 1px solid var(--agent-line); border-radius: 999px; padding: 3px 10px; cursor: pointer; white-space: nowrap; min-width: 0; overflow: hidden; text-overflow: ellipsis }
.chip.static { cursor: default }
.btn.small { font-size: 12.5px; padding: 4px 10px }
</style>
