<script setup lang="ts">
// The project's screens: Home (where you are, what's next), Blockers (who has to act),
// Document (what would export now), Registers (every key, rule, ruling and question).
const props = defineProps<{ slug: string, active: 'home' | 'blockers' | 'document' | 'registers' | 'area', blockers?: number, ready?: string }>()
const base = computed(() => `/projects/${encodeURIComponent(props.slug)}`)
</script>

<template>
  <nav class="ptabs" aria-label="Project screens" data-test="project-tabs">
    <NuxtLink :to="base" :aria-current="active === 'home' || active === 'area' ? 'page' : undefined" data-test="tab-home">Home</NuxtLink>
    <NuxtLink :to="`${base}/blockers`" :aria-current="active === 'blockers' ? 'page' : undefined" data-test="tab-blockers">
      Blockers <span v-if="blockers" class="n">{{ blockers }}</span>
    </NuxtLink>
    <NuxtLink :to="`${base}/document`" :aria-current="active === 'document' ? 'page' : undefined" data-test="tab-document">
      Document <span v-if="ready" class="n">{{ ready }}</span>
    </NuxtLink>
    <NuxtLink :to="`${base}/registers`" :aria-current="active === 'registers' ? 'page' : undefined" data-test="tab-registers">Registers</NuxtLink>
  </nav>
</template>

<style scoped>
.ptabs { display: flex; flex-wrap: wrap; gap: 2px; border-bottom: 1px solid var(--line) }
.ptabs a { padding: 8px 14px; color: var(--muted); text-decoration: none; font-weight: 500; border-bottom: 2px solid transparent; margin-bottom: -1px }
.ptabs a:hover { color: var(--ink) }
.ptabs a[aria-current="page"] { color: var(--ink); border-bottom-color: var(--ink) }
.n { font: 500 11px var(--mono); color: var(--faint); margin-left: 4px }
</style>
