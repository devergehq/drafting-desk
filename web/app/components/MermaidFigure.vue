<script setup lang="ts">
import { safeMermaid } from '~/utils/desk'

const props = defineProps<{ source: string, id: string, title?: string }>()
const el = ref<HTMLElement | null>(null)
const failed = ref<string | null>(null)
const drawn = ref('')
const full = ref(false)

let mermaidReady: Promise<typeof import('mermaid').default> | null = null
function loadMermaid() {
  mermaidReady ??= import('mermaid').then((m) => {
    // Strict: no script in labels, no click handlers, no init directives from the source.
    m.default.initialize({ startOnLoad: false, securityLevel: 'strict', theme: 'neutral', secure: ['securityLevel', 'theme', 'startOnLoad'] })
    return m.default
  })
  return mermaidReady
}

async function draw() {
  if (!el.value || !props.source.trim()) return
  try {
    const mermaid = await loadMermaid()
    const { svg } = await mermaid.render(`mmd-${props.id.replace(/[^a-zA-Z0-9]/g, '')}-${Date.now()}`, safeMermaid(props.source))
    el.value.innerHTML = svg
    drawn.value = svg
    failed.value = null
  }
  catch (e) {
    failed.value = e instanceof Error ? e.message : String(e)
  }
}

onMounted(draw)
watch(() => props.source, draw)
</script>

<template>
  <figure class="mmd">
    <div
      ref="el" class="drawing" :class="{ zoomable: !!drawn }" data-test="mermaid" :role="drawn ? 'button' : undefined"
      :tabindex="drawn ? 0 : undefined" :title="drawn ? 'Open full screen' : undefined"
      @click="drawn && (full = true)" @keydown.enter="drawn && (full = true)"
    />
    <!-- Below the drawing, so it never covers a node. -->
    <div v-if="drawn" class="bar"><button class="open btn quiet" data-test="diagram-open" @click="full = true">⤢ Full screen</button></div>
    <DiagramOverlay v-if="full" :svg="drawn" :title="title" @close="full = false" />
    <figcaption v-if="failed" class="failed">
      This diagram did not render: {{ failed }}
      <pre>{{ source }}</pre>
    </figcaption>
  </figure>
</template>

<style scoped>
.mmd { margin: 0; overflow-x: auto; position: relative }
.zoomable { cursor: zoom-in }
.bar { display: flex; justify-content: flex-end; margin-top: 6px }
.open { font-size: 12px; padding: 3px 8px }
.drawing { display: flex; justify-content: center }
.drawing :deep(svg) { max-width: 100%; height: auto }
.failed { color: var(--gap); font-size: 12.5px }
.failed pre { color: var(--muted); white-space: pre-wrap }
</style>
