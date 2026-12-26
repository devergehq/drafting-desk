import type { InjectionKey, Ref } from 'vue'
import type { Change } from '~/utils/changes'
import type { Package } from '~/utils/types'

/** What a page gives to the questions on its items: a session's page and an area's have their own. */
export interface ChangesCtx {
  slug: Readonly<Ref<string>>
  pkg: Readonly<Ref<Package | null>>
  developer: Readonly<Ref<boolean>>
  busy: Readonly<Ref<boolean>>
  /** True once it is recorded. While it is false, keep what was typed. */
  answerChange: (c: Change, agreed: boolean, note: string) => Promise<boolean>
  unsaved: Unsaved
  /** Where the words typed with an item are kept until they are sent. */
  keepKey: (ref: string) => string
}

export type Unsaved = ReturnType<typeof makeUnsaved>
/** An answer that was not saved is said by its own question, above the two answers, until the
 *  reader leaves it. When no such question is on the screen, `page` says it and names the item, so
 *  that it is never left out. Each question reports itself, by session and item in force: `S-1` is in many areas. */
export function makeUnsaved(slug: Readonly<Ref<string>>, page: (text: string | null) => void) {
  const last = ref<{ at: string, text: string } | null>(null)
  const shown: string[] = []
  const at = (ref: string) => `${slug.value}/${ref}`
  return {
    /** Which question an answer is for. Take it when the answer is sent. */
    of: (c: Change) => ({ at: at(c.old.ref), item: c.by?.ref ?? c.old.ref }),
    /** What the question on this item has to say. */
    on: (ref: string) => last.value?.at === at(ref) ? last.value.text : '',
    /** A question is on the screen, with its answers. Returns what to call when it no longer is. */
    asked(ref: string) {
      const it = at(ref)
      shown.push(it)
      return () => {
        shown.splice(shown.indexOf(it), 1)
        if (last.value?.at === it && !shown.includes(it)) last.value = null
      }
    },
    say(q: { at: string, item: string }, e: unknown) {
      const here = shown.includes(q.at)
      last.value = here ? { at: q.at, text: failed('Nothing was saved', e) } : null
      page(here ? null : failed(`Your answer on ${q.item} was not saved`, e, q.item))
    },
    clear() { last.value = null },
  }
}
export const CHANGES: InjectionKey<ChangesCtx> = Symbol('changes')
