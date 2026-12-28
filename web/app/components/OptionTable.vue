<script setup lang="ts">
import { bullets } from '~/utils/board'
import { plainText } from '~/utils/markdown'
import type { Point } from '~/utils/types'

// The back-end template's option table: what each option costs and how hard it is to undo.
defineProps<{ point: Point }>()
const s = useSession()
</script>

<template>
  <section v-shows="readOf(s.slug.value, [{ ref: point.ref, hash: point.content_hash }])" class="panel ot" :data-option-table="point.ref">
    <header>
      <h3 class="mono">{{ point.label }} · {{ plainText(point.title) }}</h3>
      <span class="tag" :class="point.state === 'resolved' ? 'ok' : point.state === 'withdrawn' ? '' : 'open'">
        {{ point.state === 'resolved' ? `Resolved · ${point.resolved_by}` : point.state === 'answered' ? `You chose ${point.answer?.option}` : point.state === 'withdrawn' ? 'Withdrawn' : 'Open · yours' }}
      </span>
    </header>
    <p class="q">{{ plainText(point.question) }}</p>
    <WrittenBy :of="s.pkg.value?.writers?.[point.ref]" class="tn" />
    <OpenAgain :point="point" class="tn" />
    <HeardNote :point="point" class="tn" />
    <WithdrawNote :point="point" class="tn" />
    <TrailNote v-if="point.state === 'answered' || point.state === 'resolved'" :point="point.ref" class="tn" />
    <ChangedNote v-if="s.developer.value && point.state === 'open'" :items="readOf(s.slug.value, [{ ref: point.ref, hash: point.content_hash }])" then="choose" />
    <div class="scroll-x">
      <table>
        <thead><tr><th>Option</th><th>What it costs</th><th>How hard to undo</th><th /></tr></thead>
        <tbody>
          <tr v-for="o in point.options" :key="o.label" :data-option="o.label">
            <td class="lab"><span class="eyebrow">Option {{ o.label }}</span><b>{{ plainText(o.title) }}</b><BlockText v-if="o.summary" class="muted" data-field="option-summary" :text="o.summary" /></td>
            <td><ul v-if="bullets(o.cost).length" data-field="option-cost"><li v-for="c in bullets(o.cost)" :key="c"><InlineText :text="c" /></li></ul><i v-else class="faint">Not written down yet.</i></td>
            <td><BlockText v-if="o.undo" data-field="option-undo" :text="o.undo" /><i v-else class="faint">Not written down yet.</i></td>
            <td class="choose">
              <button
                v-if="s.developer.value && point.state === 'open'" class="btn accept"
                :data-busy="s.busy.value || null" :data-choose="`${point.ref}:${o.label}`" v-signs:choose-option="{ on: o.label, items: readOf(s.slug.value, [{ ref: point.ref, hash: point.content_hash }]) }" @click="s.choose(point.ref, o.label, point.content_hash)"
              >✓ Choose {{ o.label }}</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <SignOffWhy v-if="s.canWrite.value && point.state === 'open'" class="tn" />
  </section>
</template>

<style scoped>
.ot { overflow: hidden }
header { display: flex; justify-content: space-between; align-items: center; padding: 10px 14px; gap: 8px }
header h3 { font-size: 12.5px; text-transform: uppercase; letter-spacing: .06em }
.q { padding: 0 14px 10px; color: var(--muted) }
.tn { margin: 0 14px 10px }
.lab { display: grid; gap: 2px; min-width: 180px }
ul { margin: 0; padding-left: 16px }
.choose { width: 1%; white-space: nowrap }
</style>
