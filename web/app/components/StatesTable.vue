<script setup lang="ts">
import { liveEntries, tagTone } from '~/utils/board'
import { plainText } from '~/utils/markdown'
import type { SectionKey } from '~/utils/types'

const props = defineProps<{ section: SectionKey }>()
const s = useSession()
const rows = computed(() => s.desk.value ? liveEntries(s.desk.value, props.section, 'state') : [])
const count = (t: string) => rows.value.filter(r => r.tag === t).length
</script>

<template>
  <section v-if="rows.length" class="panel states" data-test="states">
    <header>
      <h3 class="mono">States and interactions</h3>
      <span class="mono faint">{{ count('agreed') }} agreed · {{ count('open') }} open · {{ count('gap') }} gap</span>
    </header>
    <table>
      <tbody>
        <tr v-for="(e, i) in rows" :key="e.ref" :class="e.tag === 'open' ? 'open' : e.tag === 'gap' ? 'gap' : ''" :data-ref="e.ref">
          <td class="num faint">{{ String(i + 1).padStart(2, '0') }}</td>
          <td><InlineText :text="e.text" /> <WrittenBy :of="s.pkg.value?.writers?.[e.ref]" /></td>
          <td class="muted">
            <button v-if="e.point" class="linkish" @click="s.openPoint(e.point)">{{ plainText(e.detail) || e.point }}</button>
            <InlineText v-else :text="e.detail" />
          </td>
          <td class="st"><span v-if="e.tag" class="tag" :class="tagTone(e.tag)">{{ e.tag }}</span></td>
        </tr>
      </tbody>
    </table>
    <p class="foot mono faint">Labels are the agent's reading, not confirmations.</p>
  </section>
</template>

<style scoped>
.states { overflow: hidden }
header { display: flex; justify-content: space-between; align-items: center; padding: 10px 14px; border-bottom: 1px solid var(--line) }
header h3 { font-size: 12px; text-transform: uppercase; letter-spacing: .08em }
.st { text-align: right; width: 1% }
.linkish { font: inherit; color: inherit; background: none; border: 0; padding: 0; text-decoration: underline; text-decoration-color: var(--line-strong); cursor: pointer; text-align: left }
.foot { font-size: 10.5px; padding: 7px 14px }
</style>
