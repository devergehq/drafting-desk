<script setup lang="ts">
import { prLabel, prRepo, safePr } from '~/utils/links'

// The pull request that delivers the session, when the agent has set one
// (`drafting-desk session set --pr`). Opens in a new tab.
defineProps<{ compact?: boolean }>()
const s = useSession()
const url = computed(() => safePr(s.pkg.value?.session.pr_url))
</script>

<template>
  <a v-if="url" class="prcard" :class="{ compact }" :href="url" target="_blank" rel="noopener noreferrer" data-test="pr-card">
    <span class="eyebrow">Pull request</span>
    <b class="mono">{{ prLabel(url) }} ↗</b>
    <span v-if="prRepo(url)" class="faint mono repo">{{ prRepo(url) }}</span>
  </a>
</template>

<style scoped>
.prcard { justify-self: start; min-width: 220px; display: grid; gap: 2px; text-decoration: none; color: inherit; border: 1px solid var(--agent-line); background: var(--agent-soft); border-radius: var(--radius); padding: 10px 14px }
.prcard b { color: var(--agent); font-size: 14px }
.prcard:hover b { text-decoration: underline }
.prcard.compact { padding: 8px 12px; justify-self: stretch; min-width: 0 }
.repo { font-size: 11.5px; overflow-wrap: anywhere }
</style>
