<script setup lang="ts">
import { closedLine } from '~/utils/close'

// A quiet line under the top bar while the session is closed, with Reopen.
const s = useSession()
</script>

<template>
  <p v-if="s.closed.value" class="banner" :class="s.closed.value.outcome" role="status" data-test="closed-banner">
    <span data-test="closed-line">{{ closedLine(s.closed.value) }}</span>
    <span class="faint">Read-only: the agent can read it but not change it, and nothing can be answered or confirmed.</span>
    <button v-if="s.signedIn.value" class="btn small" :data-busy="s.busy.value || null" data-test="reopen" v-signs:reopen="s.slug.value" @click="s.reopen()">Reopen</button>
    <SignOffWhy v-else />
  </p>
</template>

<style scoped>
.banner { margin: 10px 14px 0; display: flex; gap: 12px; align-items: center; flex-wrap: wrap; font-size: 13px; padding: 7px 12px; border-radius: 8px; background: var(--panel-2); border: 1px solid var(--line) }
.banner.shipped { border-left: 3px solid var(--accept) }
.banner.dropped { border-left: 3px solid var(--muted) }
.banner > span:first-child { font-weight: 600 }
.faint { flex: 1; min-width: 200px }
.btn.small { font-size: 12.5px; padding: 4px 12px }
</style>
