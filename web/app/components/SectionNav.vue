<script setup lang="ts">
import type { SectionKey } from '~/utils/types'

defineProps<{ current: SectionKey }>()
const s = useSession()
</script>

<template>
  <nav class="nav" aria-label="Sections" data-test="sections">
    <p class="eyebrow">Sections</p>
    <SectionList :current="current" @pick="s.openSection" />
    <p class="eyebrow note">Not a fixed step list</p>
    <p class="faint small">The agent can hide sections a bug fix doesn't need.</p>
  </nav>
</template>

<style scoped>
/* A real gap to the page: 14 px of grid gap plus this. */
.nav { display: grid; gap: 2px; align-content: start; position: sticky; top: calc(var(--top) + 14px); margin-right: 10px }
/* In one column (see the session page) it stands above the page, and would lie over it while you scroll. */
@media (max-width: 1100px) { .nav { position: static } }
.eyebrow { margin-bottom: 6px }
.note { margin-top: 18px }
.small { font-size: 12.5px }
</style>
