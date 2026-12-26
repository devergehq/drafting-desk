<script setup lang="ts">
import { boardTiles } from '~/utils/board'
import { plainText } from '~/utils/markdown'

// The whole record on one screen: the count chips, then one tile per visible section.
const s = useSession()
const tiles = computed(() => s.desk.value && s.pkg.value ? boardTiles(s.desk.value, s.pkg.value) : [])
const top = computed(() => tiles.value.filter(t => t.group === 'top'))
const shape = computed(() => tiles.value.filter(t => t.group === 'shape'))
const before = computed(() => top.value.filter(t => ['problem', 'today', 'decisions'].includes(t.key)))
const reqs = computed(() => top.value.filter(t => t.key === 'requirements'))
const after = computed(() => top.value.filter(t => ['plan', 'delivery'].includes(t.key)))
const review = ref<{ show: () => void } | null>(null)
const hidden = computed(() => s.desk.value?.sections.filter(x => x.hidden).map(x => x.label) ?? [])
</script>

<template>
  <div v-if="s.pkg.value && s.desk.value" class="board" data-test="board">
    <header class="head">
      <span class="eyebrow">Board / the whole record</span>
      <h1>Everything we know about {{ s.pkg.value.session.source_ref ?? plainText(s.pkg.value.session.title) }}</h1>
      <CountChips :counts="s.desk.value.counts" :can-review="s.developer.value" :closed="!!s.closed.value" @review="review?.show()" />
      <ReviewPanel ref="review" />
    </header>

    <div class="grid three">
      <BoardTile v-for="t in before" :key="t.key" :tile="t" />
    </div>
    <div v-if="shape.length || reqs.length" class="grid split">
      <section v-if="shape.length" class="panel shape">
        <h2>Shape <span class="eyebrow">{{ shape.length }} areas · the agent picks a template for each</span></h2>
        <div class="grid shapes" data-test="shape-grid" :style="{ '--n': shape.length }">
          <BoardTile v-for="t in shape" :key="t.key" :tile="t" inner />
        </div>
      </section>
      <BoardTile v-for="t in reqs" :key="t.key" :tile="t" />
    </div>
    <div class="grid three">
      <template v-for="t in after" :key="t.key">
        <!-- Delivery carries the PR beside its tile: a link can't sit inside the tile's button. -->
        <div v-if="t.key === 'delivery' && s.pkg.value.session.pr_url" class="stack">
          <BoardTile :tile="t" />
          <PrCard compact />
        </div>
        <BoardTile v-else :tile="t" />
      </template>
      <div v-if="hidden.length" class="hiddenbox">
        <span class="eyebrow">Hidden for this session</span>
        <p class="faint">{{ hidden.join(', ') }}. The agent hides what isn't needed, so a bug fix gets a smaller board.</p>
      </div>
    </div>
  </div>
</template>

<style scoped>
.board { display: grid; gap: 14px; align-content: start }
.head { display: grid; gap: 10px; margin-bottom: 4px }
.grid { display: grid; gap: 14px }
.three { grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)) }
.split { grid-template-columns: minmax(0, 2.6fr) minmax(260px, 1fr) }
/* The Shape area sizes its own tiles: four across when it has the room, two by two when
   its content box is under 640 px (the panel widened to about 500 or more, or a smaller window). Docked at 1440 it is about 695. */
.shape { padding: 14px; display: grid; gap: 12px; align-content: start; container-type: inline-size }
.shapes { grid-template-columns: repeat(var(--n), minmax(0, 1fr)) }
@container (max-width: 640px) { .shapes { grid-template-columns: repeat(2, minmax(0, 1fr)) } }
.shape h2 { display: flex; gap: 10px; align-items: baseline }
.stack { display: grid; gap: 8px; grid-template-rows: 1fr auto; min-width: 0 }
.hiddenbox { border: 1px dashed var(--line-strong); border-radius: var(--radius); padding: 14px; display: grid; gap: 6px; align-content: start }
@media (max-width: 1100px) { .split { grid-template-columns: minmax(0, 1fr) } }
</style>
