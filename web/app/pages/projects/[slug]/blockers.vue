<script setup lang="ts">
import { plainText } from '~/utils/markdown'
import { safeUrl, whoText } from '~/utils/project'
import { blockers, chaseText, isAgentConflict, staleByTarget } from '~/utils/projectView'
import type { ProjectQuestion } from '~/utils/types'

// Blockers, sorted by who has to act: your questions first (the conflicts the area agents
// raised on top), then the owners to chase, then the agents' own work, then what waits
// outside the project. Open questions do not stop the export; they hold keys open.
const route = useRoute()
const slug = computed(() => String(route.params.slug))
const { view: v, error, load } = useProject(slug)
const desk = useDesk()
const { developer, developerName } = desk

/** Keys a question holds open that are still open (not yet varied or as spec). */
const openKeys = computed(() => new Set(v.value?.requirements.filter(r => r.spec_status === 'open').map(r => r.key) ?? []))
const holds = (q: ProjectQuestion) => q.keys.filter(k => openKeys.value.has(k)).length
const areasOf = (q: ProjectQuestion) => [...new Set(q.keys.map(k => v.value?.requirements.find(r => r.key === k)?.area).filter(Boolean) as string[])]
const b = computed(() => v.value ? blockers(v.value.questions, developerName.value, holds) : null)
const stale = computed(() => v.value ? staleByTarget(v.value.check) : [])
/** Questions that left the lists because an agent recorded an answer, not because you gave one here. */
const broughtIn = computed(() => v.value?.questions.filter(q => v.value!.came_in?.[`question ${q.ref}`]?.by === 'agent') ?? [])
const held = computed(() => v.value?.areas.filter(a => a.hold_reason) ?? [])
/** How many distinct questions the open-but-settled places lean on. */
const settledOn = computed(() => new Set(v.value?.check.open_but_settled.map(o => o.question) ?? []).size)

// Kept until they are sent, each with its own box: see useDrafts.
const drafts = useDrafts()
const answersOf = computed(() => `answer:${slug.value}:`)
const keyOf = (q: ProjectQuestion) => answersOf.value + q.ref
useUnsent(() => drafts.under(answersOf.value).length > 0)
/** Boxes opened or closed by hand, or written in, so that one that is emptied stays. Otherwise
 *  one is open while it holds words. */
const toggled = reactive<Record<string, boolean>>({})
const isOpen = (q: ProjectQuestion) => toggled[keyOf(q)] ?? drafts.has(keyOf(q))
/** Answers to questions that are not waiting on this person any more. */
const left = computed(() => b.value
  ? drafts.under(answersOf.value).filter(k => !b.value!.mine.some(q => keyOf(q) === k)).map(key => ({ key, label: key.slice(answersOf.value.length), text: drafts.get(key) }))
  : [])
function write(q: ProjectQuestion, text: string) {
  toggled[keyOf(q)] = true
  drafts.set(keyOf(q), text)
}
const status = ref<{ ok: boolean, text: string } | null>(null)
const busy = ref(false)
async function answer(q: ProjectQuestion) {
  const key = keyOf(q)
  const sent = drafts.get(key)
  const text = sent.trim()
  if (!text) return
  busy.value = true
  try {
    const r = await desk.answerQuestion(slug.value, q, text)
    status.value = { ok: true, text: saved(r, `Answered ${q.ref}. It is recorded as ruling ${q.ref}, so the agents can vary its keys by it.`) }
    // Only the box that was sent, and only its words: they may be writing in another by now.
    if (drafts.get(key) === sent) {
      drafts.set(key, '')
      toggled[key] = false
    }
    await load()
  }
  catch (e) {
    status.value = { ok: false, text: failed('Not recorded', e) }
    await readAgain(e, [readQuestion(slug.value, q)], load)
  }
  finally { busy.value = false }
}
const copied = ref<string | null>(null)
async function copy(owner: string, qs: ProjectQuestion[]) {
  await navigator.clipboard?.writeText(chaseText(owner, qs)).catch(() => {})
  copied.value = owner
  setTimeout(() => { if (copied.value === owner) copied.value = null }, 2000)
}
const SHOW = 6
const expanded = ref(new Set<string>())
const more = (o: string) => { const s = new Set(expanded.value); s.add(o); expanded.value = s }
</script>

<template>
  <TopBar ticket="Project" :title="v ? plainText(v.project.title) : undefined" />
  <main class="page">
    <p v-if="error" class="state error panel" data-test="page-error">{{ error }}</p>
    <p v-if="!error && (!v || !b)" class="state panel">Loading the project…</p>
    <template v-else-if="v && b">
      <section class="head">
        <span class="eyebrow">Project · {{ v.project.slug }}</span>
        <h1>Blockers, by who has to act</h1>
      </section>
      <ProjectTabs :slug="slug" active="blockers" :blockers="b.mine.length" />

      <div class="tiles" data-test="blocker-tiles">
        <div class="tile you"><b>{{ b.mine.length }}</b><span>only you can answer</span></div>
        <div class="tile"><b>{{ b.othersTotal }}</b><span>with {{ b.others.length }} other owner{{ b.others.length === 1 ? '' : 's' }}</span></div>
        <div class="tile agent"><b>{{ v.check.stale_refs.length }}</b><span>stale refs for the agents</span></div>
        <div class="tile"><b>{{ held.length }}</b><span>area{{ held.length === 1 ? '' : 's' }} held outside</span></div>
      </div>
      <p class="rule panel">Open questions don't stop the export: an item is designed to the spec text and cites the question. They hold keys open. Unconfirmed items and stale refs stop the export.</p>
      <p v-if="v.check.open_but_settled.length" class="warn panel" data-test="open-but-settled">
        <b>{{ v.check.open_but_settled.length }}</b> places treat an open question as settled, across {{ settledOn }} questions. This is a warning: it doesn't stop the export. Answering those questions clears them.
      </p>
      <p v-if="status" class="status" :class="status.ok ? 'ok' : 'bad'" role="status">{{ status.text }}</p>

      <KeptWords :words="left" />

      <section class="panel" data-test="mine">
        <header class="ph">
          <h2>Yours to answer <span class="faint n">{{ b.mine.length }}</span></h2>
          <span class="faint small">An answer is recorded on the question and as a ruling with the same ref.</span>
        </header>
        <p v-if="!developerName" class="faint empty">This desk doesn't say who you are, so your questions can't be picked out. Every open question is listed by owner below.</p>
        <div v-else class="scroll-x">
          <table>
            <thead><tr><th>Question</th><th>From</th><th class="num" title="Open keys it holds.">Holds open</th><th>Areas</th><th /></tr></thead>
            <tbody>
              <template v-for="q in b.mine" :key="q.ref">
                <tr v-shows="[readQuestion(slug, q)]" :data-question="q.ref">
                  <td class="txt">
                    <span class="mono qref"><a v-if="safeUrl(q.url)" :href="safeUrl(q.url)!" target="_blank" rel="noopener noreferrer" class="alink">{{ q.ref }}</a><template v-else>{{ q.ref }}</template></span>
                    <InlineText :text="q.question" />
                    <WrittenBy :of="v?.writers?.[`question ${q.ref}`]" />
                  </td>
                  <td><span class="tag" :class="isAgentConflict(q) ? 'agent' : ''">{{ isAgentConflict(q) ? 'area agent' : q.state === 'draft' ? 'not raised' : 'raised' }}</span></td>
                  <td class="num">{{ holds(q) }}</td>
                  <td class="mono small">{{ areasOf(q).join(' ') || '—' }}</td>
                  <td><button v-if="developer" class="btn" :data-answer="q.ref" @click="toggled[keyOf(q)] = !isOpen(q)">Answer</button><SignOffWhy v-else short /><span v-if="drafts.has(keyOf(q))" class="tag open" data-test="unsent">Not sent</span></td>
                </tr>
                <tr v-if="isOpen(q)" class="answer-row">
                  <td colspan="5">
                    <div class="form">
                      <label class="small" :for="`a-${q.ref}`">Your answer to {{ q.ref }}</label>
                      <ChangedNote :items="[readQuestion(slug, q)]" then="answer" />
                      <textarea :id="`a-${q.ref}`" :value="drafts.get(keyOf(q))" rows="3" :data-answer-text="q.ref" @input="write(q, ($event.target as HTMLTextAreaElement).value)" />
                      <div><button class="btn accept" :disabled="!drafts.has(keyOf(q))" :data-busy="busy || null" :data-answer-go="q.ref" v-signs:answer="{ items: [readQuestion(slug, q)] }" @click="answer(q)">Record the answer and ruling {{ q.ref }}</button></div>
                    </div>
                  </td>
                </tr>
              </template>
            </tbody>
          </table>
          <p v-if="!b.mine.length" class="faint empty">Nothing waits on you.</p>
        </div>
      </section>

      <section v-if="broughtIn.length" class="panel" data-test="brought-in">
        <header class="ph">
          <h2>Answers an agent brought in <span class="faint n">{{ broughtIn.length }}</span></h2>
          <span class="faint small">Not answered here. Who decided is what the agent wrote: read the source, and tell the agent if one is wrong.</span>
        </header>
        <ul class="stale">
          <li v-for="q in broughtIn" :key="q.ref" :data-question="q.ref">
            <span class="mono qref">{{ q.ref }}</span> <InlineText :text="q.question" nolinks />
            <span class="sub"><InlineText v-if="q.answer" :text="q.answer" nolinks /><i v-else class="faint">Marked as answered, without an answer</i></span>
            <span class="sub"><span class="faint small">{{ [whoText(q.answered_by, v.came_in![`question ${q.ref}`]), q.answered_on].filter(Boolean).join(', ') }}</span> <BroughtIn :of="v.came_in![`question ${q.ref}`]" :url="q.url" /></span>
          </li>
        </ul>
      </section>

      <div class="cols">
        <section class="panel" data-test="others">
          <header class="ph"><h2>Owners to chase <span class="faint n">{{ b.othersTotal }}</span></h2></header>
          <div v-for="o in b.others" :key="o.owner" class="owner" :data-owner="o.owner">
            <div class="oh">
              <h3>{{ o.owner }} <span class="faint n">{{ o.questions.length }}</span></h3>
              <button class="btn quiet small" @click="copy(o.owner, o.questions)">{{ copied === o.owner ? 'Copied' : 'Copy chase list' }}</button>
            </div>
            <ul>
              <li v-for="q in (expanded.has(o.owner) ? o.questions : o.questions.slice(0, SHOW))" :key="q.ref" :data-question="q.ref">
                <span class="mono qref"><a v-if="safeUrl(q.url)" :href="safeUrl(q.url)!" target="_blank" rel="noopener noreferrer" class="alink">{{ q.ref }}</a><template v-else>{{ q.ref }}</template></span>
                <InlineText :text="q.question" nolinks />
                <span class="faint small">holds {{ holds(q) }} open<template v-if="q.owner !== o.owner"> · {{ q.owner }}</template></span>
              </li>
            </ul>
            <button v-if="o.questions.length > SHOW && !expanded.has(o.owner)" class="btn quiet small" @click="more(o.owner)">{{ o.questions.length - SHOW }} more</button>
          </div>
          <p v-if="!b.others.length" class="faint empty">No one else owes an answer.</p>
        </section>

        <div class="side">
          <section class="panel" data-test="stale">
            <header class="ph"><h2>Stale refs <span class="faint n">{{ v.check.stale_refs.length }}</span></h2></header>
            <p class="faint small pad">The area agents repoint these to the item that replaced them. Nothing to do here but watch it go to zero.</p>
            <ul class="stale">
              <li v-for="s in stale" :key="s.to"><span class="mono">{{ s.to }}</span> <span class="tag">{{ s.why }}</span> <span class="faint small">{{ s.from.length }} ref{{ s.from.length === 1 ? '' : 's' }} from {{ s.areas.join(', ') || 'this area' }}</span></li>
            </ul>
            <p v-if="!stale.length" class="faint empty">None.</p>
          </section>
          <section v-if="held.length" class="panel" data-test="held">
            <header class="ph"><h2>Held outside the project</h2></header>
            <ul class="stale">
              <li v-for="a in held" :key="a.slug"><b>{{ plainText(a.title) }}</b> <span class="faint small">{{ a.keys }} keys stay open</span><span class="small sub"><InlineText :text="a.hold_reason!" nolinks /></span></li>
            </ul>
          </section>
        </div>
      </div>
    </template>
  </main>
</template>

<style scoped>
.page { margin: 0; padding: 28px 20px 64px; display: grid; gap: 14px }
.head { display: grid; gap: 6px }
.head h1 { margin: 0 }
.state { padding: 24px; margin: 0 }
.state.error { color: var(--gap) }
.tiles { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 10px }
.tile { background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius); padding: 12px 14px; display: grid }
.tile b { font-size: 28px; font-variant-numeric: tabular-nums }
.tile span { color: var(--muted); font-size: 13px }
.tile.you { border: 2px solid var(--open) }
.tile.you b { color: var(--open) }
.tile.agent b { color: var(--agent) }
.rule, .warn { margin: 0; padding: 10px 14px; font-size: 13.5px }
.warn { background: var(--open-soft); border-color: var(--open) }
.status { margin: 0; padding: 8px 12px; border-radius: 8px }
.status.ok { background: var(--accept-soft); color: var(--accept) }
.status.bad { background: var(--gap-soft); color: var(--gap) }
.ph { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; padding: 12px 14px 6px; flex-wrap: wrap }
.ph h2 { font-size: 15px; margin: 0 }
.n { font-weight: 400; font-size: 13px }
.small { font-size: 12px }
.pad { padding: 0 14px; margin: 0 }
.empty { padding: 12px 14px; margin: 0 }
table { width: 100%; border-collapse: collapse; font-size: 13.5px }
th, td { text-align: left; padding: 8px 10px; border-top: 1px solid var(--line); vertical-align: top }
th { font-weight: 500; color: var(--faint); font-size: 12px }
.num { text-align: right; font-variant-numeric: tabular-nums }
.txt { overflow-wrap: anywhere; min-width: 30ch }
.qref { display: block; font-size: 11.5px; color: var(--agent) }
.alink { color: var(--agent); text-decoration: none }
.alink:hover { text-decoration: underline }
.answer-row td { background: var(--panel-2) }
.form { display: grid; gap: 6px }
.form textarea { font: 13px var(--body); border: 1px solid var(--line-strong); border-radius: 6px; padding: 6px 8px; background: var(--panel); color: var(--ink); width: 100% }
.cols { display: grid; grid-template-columns: minmax(0, 1fr) 380px; gap: 14px; align-items: start }
.side { display: grid; gap: 14px }
.owner { border-top: 1px solid var(--line); padding: 10px 14px }
.oh { display: flex; justify-content: space-between; align-items: center; gap: 8px }
.oh h3 { margin: 0; font-size: 14px }
.owner ul { list-style: none; margin: 6px 0 0; padding: 0; display: grid; gap: 8px; font-size: 13px }
.owner li { display: grid; gap: 2px }
.stale { list-style: none; margin: 0; padding: 8px 14px 12px; display: grid; gap: 6px; font-size: 13px }
.sub { display: block; color: var(--muted) }
@media (max-width: 1000px) { .cols, .tiles { grid-template-columns: minmax(0, 1fr) } }
</style>
