import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

// Nuxt hands `ref` to the page's code by itself; here it is given by hand.
vi.stubGlobal('ref', (value: unknown) => ({ value }))
const { SETTLE_MS, spendPress, usePresses } = await import('../app/composables/usePresses')

describe('what one press may send', () => {
  beforeEach(() => { vi.spyOn(console, 'error').mockImplementation(() => {}) })
  afterEach(() => { vi.restoreAllMocks() })
  const press = () => new MouseEvent('click', { detail: 0 })
  const longThere = () => performance.now() - SETTLE_MS - 1000

  it('is one request, not two', () => {
    expect(usePresses().takes(press(), longThere())).toBe(true)
    expect(spendPress).not.toThrow()
    expect(spendPress).toThrow('Nothing was saved.')
  })

  it('is nothing once the press is over', async () => {
    expect(usePresses().takes(press(), longThere())).toBe(true)
    await new Promise(r => setTimeout(r, 5))
    expect(spendPress).toThrow('Nothing was saved.')
  })

  it('is nothing for a press that was refused', () => {
    expect(usePresses().takes(press(), performance.now())).toBe(false)
    expect(spendPress).toThrow('Nothing was saved.')
  })
})
