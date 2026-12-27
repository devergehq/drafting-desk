<script setup lang="ts">
// The bar on every screen: brand, the ticket, what the agent is doing, the three views,
// who you are, and About. In project mode, "Project › area" leads back up to the project.
const props = defineProps<{ ticket?: string | null, title?: string, view?: 'board' | 'conversation' | 'workbook' | null, slug?: string | null, crumb?: { slug: string, project: string, area: string | null } | null }>()
const emit = defineEmits<{ view: ['board' | 'conversation' | 'workbook'] }>()
const { developer, signed, known, signInHow } = useDesk()
// What stays in place below the bar starts at its height, and a narrow window gives it more rows.
const bar = ref<HTMLElement | null>(null)
const width = ref(Infinity)
// An area has the project's name in its bar as well, so it needs the second row sooner.
const two = computed(() => width.value <= (props.crumb ? 1500 : 1240))
let seen: ResizeObserver | undefined
let frame = 0
onMounted(() => {
  // In the next frame: a second row changes the size that is being looked at, which Safari reports as an error.
  seen = new ResizeObserver(() => {
    cancelAnimationFrame(frame)
    frame = requestAnimationFrame(() => {
      if (!bar.value) return
      width.value = bar.value.offsetWidth
      document.documentElement.style.setProperty('--top', `${bar.value.offsetHeight}px`)
    })
  })
  seen.observe(bar.value!)
})
onUnmounted(() => {
  seen?.disconnect()
  cancelAnimationFrame(frame)
})
const VIEWS = [['board', 'Board'], ['conversation', 'Conversation'], ['workbook', 'Workbook']] as const
</script>

<template>
  <header ref="bar" class="top" :class="{ two }">
    <NuxtLink to="/" class="brand">Drafting Desk</NuxtLink>
    <template v-if="crumb">
      <span class="rule" />
      <nav class="crumb" aria-label="Project" data-test="crumb">
        <NuxtLink :to="`/projects/${crumb.slug}`" class="up" :title="crumb.project">{{ crumb.project }}</NuxtLink><template v-if="crumb.area"><span class="faint sep">›</span><span class="mono area" :title="crumb.area">{{ crumb.area }}</span></template>
      </nav>
    </template>
    <template v-if="title">
      <span class="rule" />
      <span v-if="ticket" class="ticket mono">{{ ticket }}</span>
      <span class="title" :title="title">{{ title }}</span>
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
      <SignOffWhy v-else-if="signed" short />
      <span v-else-if="known" class="tag" :title="`To answer and confirm, ${signInHow}`">Read-only</span>
    </span>
    <AboutPanel :slug="slug ?? null" />
  </header>
</template>

<style scoped>
.top { min-height: 52px; display: flex; align-items: center; gap: 12px; padding: 0 18px; background: var(--panel); border-bottom: 1px solid var(--line); position: sticky; top: 0; z-index: 10 }
.brand, .ticket, .rule, .views, .who, .about { flex: none }
.brand { font-weight: 600; font-size: 15px; text-decoration: none; color: var(--ink) }
.rule { width: 1px; height: 22px; background: var(--line-strong) }
.ticket { color: var(--agent); font-size: 12.5px }
.title { font-size: 14px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 48px; flex-shrink: 1000 }
.grow { flex: 1 }
.crumb { min-width: 0; flex-shrink: 1000; display: flex; align-items: center; gap: 6px; font-size: 13px; white-space: nowrap }
.up, .area { overflow: hidden; text-overflow: ellipsis; min-width: 0 }
.up { color: var(--muted); text-decoration: none }
.up:hover { color: var(--agent); text-decoration: underline }
.sep { font-size: 14px }
.area { color: var(--ink); font-size: 12px }
.views { display: flex; background: var(--panel-2); border: 1px solid var(--line); border-radius: 9px; padding: 3px; gap: 2px }
.views button { font: 500 13px var(--body); border: 0; background: transparent; color: var(--muted); padding: 5px 14px; border-radius: 7px; cursor: pointer }
.views button[aria-selected="true"] { background: var(--panel); color: var(--ink); box-shadow: 0 1px 2px rgb(0 0 0 / .08) }
/* Two rows: where you are above, what you can do below. */
.two { flex-wrap: wrap; gap: 4px 12px; padding: 8px 18px }
.two :is(.brand, .rule, .crumb, .ticket, .title) { order: -2 }
.two .title { flex: 1 1 0 }
.two .crumb { max-width: 38% }
.two :is(.who, .about) { order: -1 }
.two .who { margin-left: auto }
.two .grow { flex: 0 0 100% }
.two :deep(.strip) { flex: 1 1 240px; max-width: max-content }
.two .views { margin-left: auto }
/* One row, and little room in it. The whole text is in the tooltip. */
@media (max-width: 1700px) { .top:not(.two) :deep(.chip) { max-width: 72px } }
.top:not(.two) .crumb { min-width: 180px }
</style>
