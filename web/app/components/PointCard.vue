<script setup lang="ts">
import { asksYou } from '~/utils/board'
import { plainText } from '~/utils/markdown'
import type { Point } from '~/utils/types'

// An open point in the agent panel: the question, its options as radios, and a green
// Confirm that sends the answer to the agent, bound to the point as shown.
const props = defineProps<{ point: Point }>()
const s = useSession()
const p = computed(() => props.point)
const picked = computed({
  get: () => s.picked.value?.option ?? null,
  set: (option) => { s.picked.value = option === null ? null : { hash: p.value.content_hash, option } },
})
// If the question changed while its card was out of the page, nothing is picked on it.
if (s.picked.value?.hash !== p.value.content_hash) s.picked.value = null
// If it changes in front of the reader, the option stays, and the first press says what happened.
watch(() => p.value.content_hash, (hash) => { if (s.picked.value) s.picked.value = { ...s.picked.value, hash } })
</script>

<template>
  <div v-shows="readOf(s.slug.value, [{ ref: p.ref, hash: p.content_hash }])" class="card" :data-point="p.ref">
    <div class="ph">
      <span class="eyebrow agentc">{{ p.kind === 'scope' ? 'Scope question' : 'Question for you' }} · {{ p.label }}</span>
      <span v-if="asksYou(p)" class="tag open">Waiting for you</span>
      <span v-else-if="p.state === 'answered'" class="tag agent">Answered · agent recording</span>
      <span v-else-if="p.state === 'resolved'" class="tag ok">Resolved · {{ p.resolved_by }}</span>
    </div>
    <h3>{{ plainText(p.question) }}</h3>
    <WrittenBy :of="s.pkg.value?.writers?.[p.ref]" />
    <OpenAgain :point="p" />
    <HeardNote :point="p" />
    <WithdrawNote :point="p" />
    <!-- Once chosen, one line instead of the options: the trail carries it from here. -->
    <TrailNote v-if="p.state !== 'open'" :point="p.ref" />
    <template v-if="p.state === 'open'">
      <label v-for="o in p.options" :key="o.label" class="opt" :class="{ on: picked === o.label, was: p.answer?.option === o.label }">
        <input v-model="picked" type="radio" :name="`pick-${p.ref}`" :value="o.label" :disabled="!s.developer.value">
        <span><b class="mono">{{ o.label }}</b> {{ plainText(o.title) }}</span>
      </label>
      <ChangedNote v-if="s.developer.value" :items="readOf(s.slug.value, [{ ref: p.ref, hash: p.content_hash }])" then="choose" />
      <div v-if="s.developer.value" class="row">
        <button class="btn accept" :disabled="!picked" :data-busy="s.busy.value || null" data-test="choose-confirm" v-signs:choose="{ on: picked ?? '', items: readOf(s.slug.value, [{ ref: p.ref, hash: p.content_hash }]) }" @click="s.choose(p.ref, picked!, p.content_hash)">✓ Confirm</button>
        <span v-if="!picked" class="why" data-test="choose-why">Pick an option first</span>
        <button class="btn quiet" @click="s.openPoint(p.ref)">Open the conversation</button>
      </div>
      <p v-else-if="s.closed.value" class="why" data-test="closed-why">Closed: reopen the session to answer</p>
      <SignOffWhy v-else />
    </template>
  </div>
</template>

<style scoped>
.card { border: 1px solid var(--agent-line); border-radius: var(--radius); padding: 12px; display: grid; gap: 8px; background: var(--panel) }
.ph { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap }
.agentc { color: var(--agent) }
.small { font-size: 12.5px }
.opt { display: flex; gap: 10px; align-items: center; border: 1px solid var(--line); border-radius: 8px; padding: 7px 10px; cursor: pointer }
.opt.on { border-color: var(--accept); background: var(--accept-soft) }
.opt.was { border-style: dashed; border-color: var(--accept) }
.opt input { accent-color: var(--accept) }
.row { display: flex; gap: 6px; flex-wrap: wrap; align-items: center }
.why { font-size: 12.5px; color: var(--open) }
</style>
