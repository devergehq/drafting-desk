<script setup lang="ts">
import { isTooLongToDraw, tooLongNote } from '~/utils/diagramLimit'
import { drawDiagram } from '~/utils/drawing'

const props = defineProps<{ source: string, id: string, title?: string }>()
const el = ref<HTMLElement | null>(null)
const failed = ref<string | null>(null)
const tooLong = computed(() => isTooLongToDraw(props.source))
const drawn = ref('')
const full = ref(false)

/** What stands here now. An earlier drawing always goes: it shows another text. */
function show(svg: string, why: string | null = null) {
  if (!el.value) return
  if (!svg) full.value = false
  el.value.innerHTML = svg
  drawn.value = svg
  failed.value = why
}

async function draw() {
  const { source } = props
  if (!source.trim()) return show('')
  let svg = ''
  let why: string | null = null
  try {
    svg = await drawDiagram(`mmd-${props.id.replace(/[^a-zA-Z0-9]/g, '')}-${Date.now()}`, source) ?? ''
  }
  catch (e) {
    why = e instanceof Error ? e.message : String(e)
  }
  // If the text changed while this was drawn, what it says now has its own call.
  if (source === props.source) show(svg, why)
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
    <!-- `failed` here too: What changed waits for a drawing or for that class. -->
    <figcaption v-if="tooLong" class="failed" data-test="diagram-too-long">
      {{ tooLongNote(source) }}
      <pre>{{ source }}</pre>
    </figcaption>
    <figcaption v-else-if="failed" class="failed">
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
