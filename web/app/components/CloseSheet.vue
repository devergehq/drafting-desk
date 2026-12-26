<script setup lang="ts">
import { closeLabel, outcomeWord, unfinished } from '~/utils/close'
import type { Unfinished } from '~/utils/close'
import type { Outcome } from '~/utils/types'

// Close the session out: what is still unfinished (each a link to where it lives), how it
// ended, and an optional one-line note. Closing with items listed is allowed; the button
// says what is left. The developer's alone: the agent can only suggest it.
const s = useSession()
const outcome = ref<Outcome | null>(s.closing.value?.outcome ?? null)
const note = useDraft(() => s.draftKey('close'))
useUnsent(() => !!note.value.trim())
/** Why it was not closed. The page's own notice is behind this sheet. */
const refused = ref<string | null>(null)
const left = computed(() => s.desk.value && s.pkg.value ? unfinished(s.desk.value, s.pkg.value) : [])
const WHY: Record<Unfinished['why'], string> = { 'unconfirmed': 'open', 'needs reconfirm': 'open', 'to be withdrawn': 'open', 'to be changed': 'open', 'open point': 'open', 'gap': 'gap' }

// The list of what is left is part of what they agree to.
const list = computed(() => ({ id: `${s.slug.value}/close`, label: 'The list of what is unfinished', hash: left.value.map(i => `${i.why} ${i.ref} ${i.hash}`).join('\n') }))
useShown().forget(list.value.id)

function close() { s.closing.value = null }
function go(i: Unfinished) {
  close()
  if (i.point) s.openPoint(i.ref)
  else s.openItem(i.section, i.ref)
}
async function submit() {
  if (!outcome.value) return
  const sent = note.value
  const ok = await s.closeSession(outcome.value, sent.trim(), left.value, [list.value])
  if (ok && note.value === sent) note.value = ''
  refused.value = ok ? null : s.notice.value
}
function onKey(e: KeyboardEvent) { if (e.key === 'Escape') close() }
onMounted(() => window.addEventListener('keydown', onKey))
onUnmounted(() => window.removeEventListener('keydown', onKey))
</script>

<template>
  <Teleport to="body">
    <div class="scrim" @click.self="close">
      <section class="sheet panel" role="dialog" aria-modal="true" aria-labelledby="close-title" data-test="close-sheet">
        <header>
          <div>
            <h2 id="close-title">Close this session</h2>
            <p class="muted">Record how it ended. A closed session is read-only to the agent until you reopen it.</p>
          </div>
          <button class="btn quiet" aria-label="Cancel" data-test="close-cancel" @click="close">✕</button>
        </header>
        <div class="main">
          <p v-if="!left.length" class="clear" data-test="close-clear">Nothing is left unfinished.</p>
          <template v-else>
            <p class="eyebrow">Still unfinished · {{ left.length }}</p>
            <ul class="left" data-test="close-unfinished">
              <li v-for="i in left" :key="`${i.why}-${i.ref}`" :data-unfinished="i.ref">
                <span class="tag" :class="WHY[i.why]">{{ i.why }}</span>
                <span class="mono ref">{{ i.ref }}</span>
                <InlineText class="text" data-field="close-row" :text="i.text" />
                <button class="link" :data-unfinished-go="i.ref" @click="go(i)">open →</button>
              </li>
            </ul>
          </template>
          <fieldset class="outcome">
            <legend class="eyebrow">How it ended</legend>
            <label v-for="o in (['shipped', 'dropped'] as const)" :key="o" class="pick" :class="[o, { on: outcome === o }]">
              <input v-model="outcome" type="radio" name="outcome" :value="o" :data-outcome="o">
              <b>{{ outcomeWord(o) }}</b>
              <span class="muted">{{ o === 'shipped' ? 'The work went out.' : 'Not doing it, or not now.' }}</span>
            </label>
          </fieldset>
          <label class="note">
            <span class="eyebrow">Note (optional)</span>
            <input v-model="note" maxlength="200" placeholder="e.g. PR #18 merged" data-test="close-note">
          </label>
        </div>
        <footer>
          <ChangedNote class="wide" :items="[list]" then="close" />
          <button
            class="btn" :class="{ accept: outcome === 'shipped' }" :disabled="!outcome" :data-busy="s.busy.value || null" data-test="close-submit" v-signs:close="{ on: outcome ?? '', items: [list] }" @click="submit"
          >{{ closeLabel(left, outcome ?? 'shipped') }}</button>
          <span v-if="!outcome" class="why" data-test="close-why">Pick Shipped or Dropped first</span>
          <button class="btn quiet" @click="close">Not yet</button>
          <span v-if="refused" class="why refused" role="status" data-test="close-refused">{{ refused }}</span>
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.wide { flex-basis: 100% }
.scrim { position: fixed; inset: 0; background: rgb(23 24 27 / 40%); display: grid; place-items: start center; padding: 8vh 16px; z-index: 50; overflow: auto }
.sheet { width: min(640px, 100%); max-height: 84vh; display: grid; grid-template-rows: auto minmax(0, 1fr) auto; box-shadow: 0 18px 48px rgb(0 0 0 / 22%) }
header { display: flex; justify-content: space-between; gap: 12px; padding: 14px 16px; border-bottom: 1px solid var(--line) }
header h2 { margin: 0 0 4px }
header p { margin: 0; font-size: 13px }
.main { overflow: auto; padding: 12px 16px; display: grid; gap: 12px; align-content: start }
.main p { margin: 0 }
.clear { color: var(--accept) }
.left { list-style: none; margin: 0; padding: 0; display: grid; gap: 4px; max-height: 32vh; overflow: auto }
.left li { display: grid; grid-template-columns: auto auto minmax(0, 1fr) auto; gap: 8px; align-items: baseline; font-size: 13px; padding: 4px 0; border-bottom: 1px solid var(--line) }
.text { overflow: hidden; text-overflow: ellipsis; white-space: nowrap }
.ref { color: var(--agent) }
.link { font: inherit; font-size: 12.5px; color: var(--agent); background: none; border: 0; padding: 0; cursor: pointer; white-space: nowrap }
.outcome { border: 0; margin: 0; padding: 0; display: grid; grid-template-columns: 1fr 1fr; gap: 8px }
.outcome legend { margin-bottom: 6px }
.pick { border: 1px solid var(--line-strong); border-radius: 10px; padding: 8px 10px; display: grid; grid-template-columns: auto 1fr; gap: 2px 8px; cursor: pointer }
.pick input { grid-row: span 2; margin-top: 3px }
.pick .muted { font-size: 12.5px }
.pick.shipped.on { border-color: var(--accept); background: var(--accept-soft) }
.pick.dropped.on { border-color: var(--muted); background: var(--panel-2) }
.note { display: grid; gap: 4px }
.note input { font: inherit; border: 1px solid var(--line-strong); border-radius: 8px; padding: 6px 8px }
footer { display: flex; gap: 8px; align-items: center; padding: 12px 16px; border-top: 1px solid var(--line); flex-wrap: wrap }
.why { font-size: 12.5px; color: var(--muted) }
.refused { color: var(--ink) }
</style>
