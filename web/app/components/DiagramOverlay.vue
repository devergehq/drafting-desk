<script setup lang="ts">
import { fit, pan, STEP, svgSize, wheelFactor, zoomAt } from '~/utils/zoom'
import type { View } from '~/utils/zoom'

// A diagram full screen: drag to pan, wheel or pinch to zoom around the pointer, + − and
// Fit, and Esc to close. The drawing is the one already rendered on the page, in strict
// mode, so nothing new is parsed here.
const props = defineProps<{ svg: string, title?: string }>()
const emit = defineEmits<{ close: [] }>()
const stage = ref<HTMLElement | null>(null)
const holder = ref<HTMLElement | null>(null)
const view = ref<View>({ x: 0, y: 0, scale: 1 })
let size = { w: 0, h: 0 }

function stageBox() {
  const r = stage.value!.getBoundingClientRect()
  return { w: r.width, h: r.height, left: r.left, top: r.top }
}
function fitNow() {
  if (!stage.value) return
  view.value = fit(size, stageBox())
}
function zoomBy(f: number) {
  const b = stageBox()
  view.value = zoomAt(view.value, f, b.w / 2, b.h / 2)
}

onMounted(() => {
  const svg = holder.value?.querySelector('svg')
  if (svg) {
    size = svgSize(svg)
    // Mermaid sizes the drawing to its container; here it is drawn at its own size and scaled.
    svg.removeAttribute('style')
    svg.setAttribute('width', String(size.w))
    svg.setAttribute('height', String(size.h))
  }
  fitNow()
  window.addEventListener('keydown', onKey)
  stage.value?.focus()
})
onUnmounted(() => window.removeEventListener('keydown', onKey))

function onKey(e: KeyboardEvent) {
  if (e.key === 'Escape') { e.preventDefault(); emit('close') }
  else if (e.key === '+' || e.key === '=') zoomBy(STEP)
  else if (e.key === '-' || e.key === '_') zoomBy(1 / STEP)
  else if (e.key === '0') fitNow()
}

function onWheel(e: WheelEvent) {
  e.preventDefault()
  const b = stageBox()
  view.value = zoomAt(view.value, wheelFactor(e.deltaY, e.ctrlKey), e.clientX - b.left, e.clientY - b.top)
}

// Pointers: one drags, two pinch.
const pointers = new Map<number, { x: number, y: number }>()
let pinchFrom = 0
function onDown(e: PointerEvent) {
  stage.value?.setPointerCapture(e.pointerId)
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY })
  if (pointers.size === 2) pinchFrom = spread()
}
function spread() {
  const [a, b] = [...pointers.values()]
  return a && b ? Math.hypot(a.x - b.x, a.y - b.y) : 0
}
function onMove(e: PointerEvent) {
  const was = pointers.get(e.pointerId)
  if (!was) return
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY })
  if (pointers.size === 1) {
    view.value = pan(view.value, e.clientX - was.x, e.clientY - was.y)
  }
  else if (pointers.size === 2 && pinchFrom > 0) {
    const now = spread()
    const [a, b] = [...pointers.values()]
    const box = stageBox()
    view.value = zoomAt(view.value, now / pinchFrom, (a!.x + b!.x) / 2 - box.left, (a!.y + b!.y) / 2 - box.top)
    pinchFrom = now
  }
}
function onUp(e: PointerEvent) {
  pointers.delete(e.pointerId)
  pinchFrom = pointers.size === 2 ? spread() : 0
}
</script>

<template>
  <Teleport to="body">
    <div class="overlay" role="dialog" aria-modal="true" :aria-label="title ?? 'Diagram'" data-test="diagram-overlay" :data-scale="view.scale.toFixed(3)">
      <header>
        <span class="title">{{ title }}</span>
        <span class="tools">
          <button class="btn quiet" aria-label="Zoom out" data-test="diagram-zoom-out" @click="zoomBy(1 / STEP)">−</button>
          <span class="mono pct" data-test="diagram-scale">{{ Math.round(view.scale * 100) }}%</span>
          <button class="btn quiet" aria-label="Zoom in" data-test="diagram-zoom-in" @click="zoomBy(STEP)">+</button>
          <button class="btn quiet" data-test="diagram-fit" @click="fitNow">Fit</button>
          <button class="btn" aria-label="Close" data-test="diagram-close" @click="emit('close')">✕ Close</button>
        </span>
      </header>
      <div
        ref="stage" class="stage" tabindex="-1" data-test="diagram-stage"
        @wheel="onWheel" @pointerdown="onDown" @pointermove="onMove" @pointerup="onUp" @pointercancel="onUp"
      >
        <!-- eslint-disable-next-line vue/no-v-html -- the SVG Mermaid rendered on the page, strict mode -->
        <div ref="holder" class="holder" :style="{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.scale})` }" v-html="props.svg" />
      </div>
      <footer class="faint">Drag to move · wheel or pinch to zoom · Esc to close</footer>
    </div>
  </Teleport>
</template>

<style scoped>
.overlay { position: fixed; inset: 0; z-index: 60; background: var(--bg); display: grid; grid-template-rows: auto minmax(0, 1fr) auto }
header { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 10px 14px; border-bottom: 1px solid var(--line); background: var(--panel) }
.title { font-weight: 600 }
.tools { display: flex; gap: 6px; align-items: center }
.pct { min-width: 4.5ch; text-align: center; font-size: 12px; color: var(--muted) }
.stage { position: relative; overflow: hidden; cursor: grab; touch-action: none; outline: none; background: var(--panel) }
.stage:active { cursor: grabbing }
.holder { position: absolute; left: 0; top: 0; transform-origin: 0 0; will-change: transform }
.holder :deep(svg) { display: block; max-width: none }
footer { padding: 6px 14px; font-size: 12px; border-top: 1px solid var(--line) }
</style>
