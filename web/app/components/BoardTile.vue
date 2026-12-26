<script setup lang="ts">
import type { Tile } from '~/utils/board'

defineProps<{ tile: Tile, inner?: boolean }>()
const s = useSession()
</script>

<template>
  <button class="tile" :class="{ inner }" :data-tile="tile.key" @click="s.openSection(tile.key)">
    <header>
      <h3>{{ tile.label }}</h3>
      <span class="badges"><span v-for="b in tile.badges" :key="b.text" class="tag" :class="s.closed.value ? '' : b.tone" data-test="tile-badge">{{ b.text }}</span></span>
    </header>
    <ul v-if="tile.lines.length">
      <li v-for="(l, i) in tile.lines" :key="i" :data-ref="l.ref" :class="{ waiting: l.waiting, said: l.said }" :data-tile-summary="l.said ? '' : undefined"><span class="dot" :class="l.tone" /><InlineText class="clamp" data-field="tile-line" :text="l.text" nolinks /></li>
    </ul>
    <p v-else class="faint">Nothing yet. Fills in as the agent works.</p>
    <span v-if="tile.more" class="more" data-test="tile-more">and {{ tile.more }} more →</span>
  </button>
</template>

<style scoped>
.tile { text-align: left; font: inherit; color: inherit; background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius); padding: 14px; display: flex; flex-direction: column; gap: 10px; cursor: pointer; min-width: 0; height: 100% }
.tile:hover { border-color: var(--agent-line) }
.tile.inner { background: var(--panel-2); padding: 12px }
header { display: flex; justify-content: space-between; gap: 8px; align-items: flex-start; flex-wrap: wrap }
.badges { display: flex; gap: 4px; flex-wrap: wrap }
ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px }
li { display: grid; grid-template-columns: 8px 1fr; gap: 9px; align-items: baseline; color: var(--muted); font-size: 13px }
li .dot { transform: translateY(-1px) }
/* One line of text is at most two rows, so a tile's height is bounded by its line cap. */
.clamp { display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden }
li.waiting { color: var(--ink) }
li.said { color: var(--ink); font-weight: 500 }
.more { font-size: 12.5px; color: var(--agent); margin-top: auto }
</style>
