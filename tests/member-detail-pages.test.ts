import { expect, it } from 'vitest'
import { parseMemberRecommendation } from '../src/renderer/src/member-recommendations'
import { MemberDetailPages } from '../src/renderer/src/player/member-detail-pages'

function page(played: string[], waiting: string[], cursor = '', more = !!cursor) {
  const rows = (ids: string[], status: number) =>
    ids.map((bizId) => ({ status, songInfo: { resourceId: '1', bizId } }))
  return parseMemberRecommendation(
    {
      data: {
        multiLtRoomUserDTO: { userId: 9 },
        songInfoVo: {
          songLists: rows(played, 2).concat(rows(waiting, 0)),
          page: { cursor, more },
        },
      },
    },
    '9',
  )
}

it('keeps the first page when the service says more without a cursor', () => {
  const pages = new MemberDetailPages()
  const result = pages.accept(page(['1'], [], '', true), '')
  expect(result.played.map((row) => row.songBizId)).toEqual(['1'])
  expect(result.more).toBe(false)
})

it('stops circular cursors without losing any successfully loaded rows', () => {
  const pages = new MemberDetailPages()
  pages.accept(page(['1'], [], 'a'), '')
  pages.accept(page(['2'], [], 'b'), 'a')
  const result = pages.accept(page(['3'], [], 'a'), 'b')
  expect(result.cursor).toBe('')
  expect(result.more).toBe(false)
  expect(result.played.map((row) => row.songBizId)).toEqual(['1', '2', '3'])
})

it('refreshes the first page while preserving tail entries, changed statuses and the next cursor', () => {
  const pages = new MemberDetailPages()
  pages.accept(page(['1'], ['2', '3'], 'a'), '')
  pages.accept(page(['4'], ['5', '6'], 'b'), 'a')
  const refreshed = pages.accept(page(['5', '2'], ['1', '7'], 'a'), '')
  expect(refreshed.played.map((row) => row.songBizId)).toEqual(['5', '2', '4'])
  expect(refreshed.waiting.map((row) => row.songBizId)).toEqual(['1', '7', '6'])
  expect(refreshed.cursor).toBe('b')

  const final = pages.accept(page(['6', '8'], ['2'], ''), 'b')
  expect(final.played.map((row) => row.songBizId)).toEqual(['5', '2', '4', '8'])
  expect(final.waiting.map((row) => row.songBizId)).toEqual(['1', '7', '6'])
  expect(final.more).toBe(false)
})

it('reconciles pending songs and starts a new cursor chain when the whole list fits on the first page', () => {
  const pages = new MemberDetailPages()
  pages.accept(page(['1'], [], 'a'), '')
  pages.accept(page([], ['2'], 'b'), 'a')
  const refreshed = pages.accept(page(['1'], []), '')
  expect(refreshed.waiting).toEqual([])
  expect(refreshed.more).toBe(false)
  expect(pages.accept(page(['3'], [], 'a'), '').cursor).toBe('a')
})
