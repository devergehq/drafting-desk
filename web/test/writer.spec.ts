import { describe, expect, it } from 'vitest'

import { activityWho, fromText, listeningOn, writerText, writtenText } from '../app/utils/writer'

const laptop = { mac: '3', mac_name: 'Laptop' }
const agent = { ...laptop, project: 'bakery', workspace: '9f2c1a7b', session: '5f0e1d2c-0000' }

describe('who wrote it', () => {
  it('names the workspace, or else the session, or only the Mac', () => {
    expect(writerText(agent)).toBe('bakery/9f2c1a7b on Laptop')
    expect(writerText({ ...laptop, workspace: '9f2c1a7b' })).toBe('9f2c1a7b on Laptop')
    expect(writerText({ ...laptop, project: 'bakery', session: '5f0e1d2c-0000' })).toBe('bakery · session 5f0e1d2c on Laptop')
    expect(writerText(laptop)).toBe('on Laptop')
    expect(writerText({ ...laptop, page: true })).toBe('you on Laptop')
  })
  it('names who changed it last beside who made it', () => {
    expect(writtenText(laptop)).toBe('on Laptop')
    expect(writtenText({ ...laptop, changed_by: agent })).toBe('on Laptop · changed by bakery/9f2c1a7b on Laptop')
  })
  it('says what is no approval, and nothing where no Mac is known', () => {
    expect(fromText({ mac_name: 'Laptop', approval: false })).toBe('from Laptop, no approval')
    expect(fromText({ mac_name: 'Laptop' })).toBe('from Laptop')
    expect(fromText({})).toBe('')
  })
  it('names each Mac that listens once', () => {
    expect(listeningOn({ listeners: [agent, laptop, { mac: 'c', mac_name: 'Tower' }] })).toBe('Laptop, Tower')
    expect(listeningOn({})).toBe('')
    expect(activityWho({ listeners: [agent], said_by: laptop })).toBe('Listening: bakery/9f2c1a7b on Laptop. Said on Laptop.')
    expect(activityWho({})).toBe('')
  })
})
