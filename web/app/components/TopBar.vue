<script setup lang="ts">
// The bar on every screen: brand, the ticket, what the agent is doing, the three views,
// who you are, and About. In project mode, "Project › area" leads back up to the project.
defineProps<{ ticket?: string | null, title?: string, view?: 'board' | 'conversation' | 'workbook' | null, slug?: string | null, crumb?: { slug: string, project: string, area: string | null } | null }>()
const emit = defineEmits<{ view: ['board' | 'conversation' | 'workbook'] }>()
const { developer, known, signInHow } = useDesk()
const VIEWS = [['board', 'Board'], ['conversation', 'Conversation'], ['workbook', 'Workbook']] as const
</script>

<template>
  <header class="top">
    <NuxtLink to="/" class="brand">Drafting Desk</NuxtLink>
    <template v-if="crumb">
      <span class="rule" />
      <nav class="crumb" aria-label="Project" data-test="crumb">
        <NuxtLink :to="`/projects/${crumb.slug}`" class="up">{{ crumb.project }}</NuxtLink><template v-if="crumb.area"><span class="faint sep">›</span><span class="mono area">{{ crumb.area }}</span></template>
      </nav>
    </template>
    <template v-if="title">
      <span class="rule" />
      <span v-if="ticket" class="ticket mono">{{ ticket }}</span>
      <span class="title">{{ title }}</span>
    </template>
    <span class="grow" />
    <slot name="activity" />
    <slot name="actions" />
    <nav v-if="view" class="views" role="tablist" aria-label="Views">
      <button
        v-for="[k, label] in VIEWS" :key="k" role="tab" :aria-selected="view === k" :data-test="`view-${k}`"
        @click="emit('view', k)"
      >{{ label }}</button>
    </nav>
    <span class="who" data-test="who">
      <span v-if="developer" class="tag ok" title="You can answer, accept and confirm">Signed in</span>
      <span v-else-if="known" class="tag" :title="`To answer and confirm, ${signInHow}`">Read-only</span>
    </span>
    <AboutPanel :slug="slug ?? null" />
  </header>
</template>

<style scoped>
.top { height: var(--top); display: flex; align-items: center; gap: 12px; padding: 0 18px; background: var(--panel); border-bottom: 1px solid var(--line); position: sticky; top: 0; z-index: 10 }
.brand { font-weight: 600; font-size: 15px; text-decoration: none; color: var(--ink) }
.rule { width: 1px; height: 22px; background: var(--line-strong) }
.ticket { color: var(--agent); font-size: 12.5px }
.title { font-size: 14px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0 }
.grow { flex: 1 }
.crumb { display: flex; align-items: center; gap: 6px; font-size: 13px; white-space: nowrap }
.up { color: var(--muted); text-decoration: none }
.up:hover { color: var(--agent); text-decoration: underline }
.sep { font-size: 14px }
.area { color: var(--ink); font-size: 12px }
.views { display: flex; background: var(--panel-2); border: 1px solid var(--line); border-radius: 9px; padding: 3px; gap: 2px }
.views button { font: 500 13px var(--body); border: 0; background: transparent; color: var(--muted); padding: 5px 14px; border-radius: 7px; cursor: pointer }
.views button[aria-selected="true"] { background: var(--panel); color: var(--ink); box-shadow: 0 1px 2px rgb(0 0 0 / .08) }
</style>
