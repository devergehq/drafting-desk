<script setup lang="ts">
import { plainText } from '~/utils/markdown'
import type { About } from '~/utils/types'

// What is running, from the desk itself: version, store, server and the session.
const props = withDefaults(defineProps<{ slug?: string | null }>(), { slug: null })
const { about } = useDesk()
const open = ref(false)
const info = ref<About | null>(null)
const error = ref<string | null>(null)
const root = ref<HTMLElement | null>(null)

async function toggle() {
  open.value = !open.value
  if (!open.value) return
  try {
    info.value = await about(props.slug)
    error.value = null
  }
  catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}
function when(iso: string) {
  return new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
}
function outside(e: MouseEvent) {
  if (open.value && root.value && !root.value.contains(e.target as Node)) open.value = false
}
function esc(e: KeyboardEvent) {
  if (e.key === 'Escape') open.value = false
}
onMounted(() => {
  document.addEventListener('mousedown', outside)
  document.addEventListener('keydown', esc)
})
onUnmounted(() => {
  document.removeEventListener('mousedown', outside)
  document.removeEventListener('keydown', esc)
})
</script>

<template>
  <div ref="root" class="about">
    <button class="btn" data-test="about-open" :aria-expanded="open" @click="toggle">About</button>
    <section v-if="open" class="pop" role="dialog" aria-label="About this desk" data-test="about">
      <p class="eyebrow">About</p>
      <p v-if="error" class="err">{{ error }}</p>
      <dl v-else-if="info">
        <dt>Version</dt>
        <dd data-test="about-version"><span class="mono">{{ info.version }}</span><span v-if="info.commit" class="mono faint"> · {{ info.commit }}</span></dd>
        <template v-if="info.session">
          <dt>Session</dt>
          <dd data-test="about-session">{{ plainText(info.session.title) }}</dd>
          <dt>Slug</dt>
          <dd class="mono">{{ info.session.slug }}</dd>
          <dt>Source</dt>
          <dd>{{ info.session.source_kind }}<span v-if="info.session.source_ref" class="mono"> · {{ info.session.source_ref }}</span></dd>
        </template>
        <dt>Store</dt>
        <dd class="mono path" data-test="about-store">{{ info.store }}</dd>
        <dt>Schema</dt>
        <dd class="mono">v{{ info.schema }}</dd>
        <dt>Server</dt>
        <dd><span class="mono">{{ info.address }}</span></dd>
        <dt>Started</dt>
        <dd>{{ when(info.started_at) }}</dd>
      </dl>
      <p v-else class="muted">Loading…</p>
    </section>
  </div>
</template>

<style scoped>
.about { position: relative }
.btn { font: 500 12.5px var(--body); border: 1px solid var(--line); background: var(--panel); color: var(--muted); padding: 5px 11px; border-radius: 8px; cursor: pointer }
.btn:hover, .btn[aria-expanded="true"] { color: var(--ink); border-color: var(--line-strong) }
.pop { position: absolute; top: calc(100% + 8px); right: 0; width: 400px; background: var(--panel); border: 1px solid var(--line-strong); border-radius: var(--radius); box-shadow: 0 8px 24px rgb(0 0 0 / .12); padding: 14px 16px; z-index: 20 }
dl { display: grid; grid-template-columns: 76px minmax(0, 1fr); gap: 7px 12px; margin: 10px 0 0; font-size: 13px }
dt { color: var(--muted) }
dd { margin: 0; min-width: 0 }
.path { overflow-wrap: anywhere }
.err { color: var(--gap) }
</style>
