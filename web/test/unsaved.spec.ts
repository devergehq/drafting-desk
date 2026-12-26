import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { Ref } from 'vue'

// Nuxt hands these to the page's code by itself; here they are given by hand.
const ref = <T>(value: T) => ({ value }) as Ref<T>
vi.stubGlobal('ref', ref)
const { NoAnswer, failed } = await import('../app/utils/call')
vi.stubGlobal('failed', failed)
const { makeUnsaved } = await import('../app/composables/useChanges')

const old = { ref: 'D-1', hash: 'd1', title: 'Steel', confirmed_at: null }
const edit = { id: 7, old, by: null, reason: '' }
const full = new Error('The disk is full.')
const silent = new NoAnswer('The desk did not answer within 10 seconds. It may or may not be saved: check before you press again.', 'unreachable')

describe('an answer that was not saved', () => {
  const slug = ref('stops')
  const page = vi.fn()
  beforeEach(() => { page.mockClear(); slug.value = 'stops' })

  it('is said by its question, and the page keeps quiet', () => {
    const u = makeUnsaved(slug, page)
    const gone = u.asked('D-1')
    u.say(u.of(edit), full)
    expect(u.on('D-1')).toBe('Nothing was saved: The disk is full.')
    expect(page).toHaveBeenLastCalledWith(null)
    // The same number in another area.
    slug.value = 'depots'
    expect(u.on('D-1')).toBe('')
    slug.value = 'stops'
    gone()
    expect(u.on('D-1')).toBe('')
  })

  it('is said by the page, with the item, when the question is not on the screen', () => {
    const u = makeUnsaved(slug, page)
    u.asked('D-1')()
    u.say(u.of(edit), full)
    expect(page).toHaveBeenLastCalledWith('Your answer on D-1 was not saved: The disk is full.')
    expect(u.on('D-1')).toBe('')
    // A replacement is asked and answered on the new one.
    u.say(u.of({ ...edit, by: { ...old, ref: 'D-2' } }), full)
    expect(page).toHaveBeenLastCalledWith('Your answer on D-2 was not saved: The disk is full.')
  })

  it('is named as well when nobody knows whether it was saved, and is not called unsaved', () => {
    const u = makeUnsaved(slug, page)
    u.say(u.of(edit), silent)
    expect(page).toHaveBeenLastCalledWith('Your answer on D-1: The desk did not answer within 10 seconds. It may or may not be saved: check before you press again.')
    // Its own box stands on the item already.
    u.asked('D-1')
    u.say(u.of(edit), silent)
    expect(u.on('D-1')).toBe('The desk did not answer within 10 seconds. It may or may not be saved: check before you press again.')
  })

  it('stays while the question is on the screen in another place', () => {
    const u = makeUnsaved(slug, page)
    const list = u.asked('D-1')
    u.asked('D-1')
    u.say(u.of(edit), full)
    list()
    expect(u.on('D-1')).toBe('Nothing was saved: The disk is full.')
  })
})
