import { expect, it, vi } from 'vitest'
import { multiEndpoints, multiPayload } from '../src/main/multi-api'
import { ApiService } from '../src/main/service'
import type { RoomPlayback, RoomQueueEntry, Song } from '../src/shared/types'
import { RoomQueuePages } from '../src/renderer/src/room-queue-pages'
import {
  currentMemberRecommendation,
  currentRecommendationOwner,
  loadMemberRecommendations,
  memberRecommendationGroups,
  mergeQueueEntries,
  parseMemberDirectory,
  parseMemberRecommendation,
  refreshPlayedHistory,
} from '../src/renderer/src/member-recommendations'

const song: Song = {
  id: '1',
  name: '同一首歌',
  artist: '歌手',
  album: '',
  cover: '',
  duration: 30_000,
}
function entry(bizId: string, uid = '9'): RoomQueueEntry {
  return {
    songId: '1',
    songBizId: bizId,
    songRcmdUid: uid,
    track: song,
    recommender: '推荐人',
    selfRecommended: uid === '9',
    uped: false,
    upCount: 4,
    liked: false,
    likeCount: 2,
  }
}
const playback: RoomPlayback = {
  song: { songId: '1', songBizId: '101', songRcmdUid: '9' },
  nextSongs: [],
  version: 1,
  playedTime: 0,
  duration: 30_000,
  sampledAt: 0,
  forceSync: false,
  waitSongCount: 1,
  likeCount: 12,
}
const page = (bizIds: string[], cursor?: string) => ({
  data: {
    songLists: bizIds.map((bizId) => ({
      songInfo: { resourceId: '1', bizId, title: song.name, artistName: ['歌手'] },
      rcmdUid: '9',
    })),
    page: { more: !!cursor, cursor },
  },
})

it('builds the official room member endpoints', () => {
  expect(multiEndpoints.multiRoomUserInfo).toBe('/api/listen/together/multi/match/room/user/info')
  expect(multiPayload('multiRoomUserInfo', { roomId: 'room', userId: '42', cursor: 'c' })).toEqual({
    roomId: 'room',
    userId: '42',
    page: '{"size":1000,"cursor":"c"}',
  })
  expect(multiPayload('multiRoomUserList', { roomId: 'room' })).toEqual({ roomId: 'room' })
})

it('parses the complete member directory with server-side recommendation counts', () => {
  const parsed = parseMemberDirectory({
    data: {
      totalUserNum: 2,
      multiLtRoomUserDTOList: [
        { userId: 42, nickname: '成员', rcmdSongCount: 3, likeCount: 7, leave: false },
        { userId: 43, nickname: '另一位', rcmdSongCount: 0, likeCount: 0, leave: true },
      ],
    },
  })
  expect(parsed.total).toBe(2)
  expect(parsed.members.map((member) => [member.uid, member.rcmdSongCount])).toEqual([
    ['42', 3],
    ['43', 0],
  ])
})

it('separates the official member response into waiting and played groups', () => {
  const parsed = parseMemberRecommendation(
    {
      data: {
        multiLtRoomUserDTO: {
          userId: 42,
          nickname: '成员',
          avatarUrl: '',
          rcmdSongCount: 2,
          likeCount: 5,
          follow: true,
          leave: false,
        },
        songInfoVo: {
          songLists: [
            {
              status: 0,
              songInfo: { resourceId: '101', bizId: '201', title: '待播', artistName: ['A'] },
            },
            {
              status: 2,
              songInfo: { resourceId: '102', bizId: '202', title: '已播', artistName: ['B'] },
            },
          ],
          page: { more: false, cursor: '30' },
        },
      },
    },
    '42',
  )
  expect(parsed.user).toMatchObject({ uid: '42', rcmdSongCount: 2, likeCount: 5 })
  expect(parsed.waiting.map((row) => row.songBizId)).toEqual(['201'])
  expect(parsed.played.map((row) => row.songBizId)).toEqual(['202'])
  expect(parsed.more).toBe(false)
})

it('allows the optional member page size to be omitted', async () => {
  const invoke = vi.fn(async () => ({ body: { code: 200 } })),
    service = new ApiService(invoke)
  service.restore('MUSIC_U=test')
  const reply = await service.call({
    method: 'multiRoomUserInfo',
    args: { roomId: 'room', userId: '42' },
  })
  expect(reply.ok).toBe(true)
  expect(invoke).toHaveBeenCalledTimes(1)
})

it('uses the official played-list route, sort and cursor with closed service validation', async () => {
  expect(multiEndpoints.multiPlayed).toBe('/api/listen/together/multi/match/played/song/list')
  expect(multiPayload('multiPlayed', { roomId: 'room', cursor: 'next' })).toEqual({
    roomId: 'room',
    sort: 2,
    page: '{"size":20,"cursor":"next"}',
  })
  const invoke = vi.fn(async (_method: string, _args: Record<string, unknown>) => ({
      body: { code: 200, ...page(['100']) },
    })),
    service = new ApiService(invoke)
  expect((await service.call({ method: 'multiPlayed', args: { roomId: 'room' } })).ok).toBe(false)
  expect(invoke).not.toHaveBeenCalled()
  service.restore('MUSIC_U=test')
  expect(
    (await service.call({ method: 'multiPlayed', args: { roomId: 'room', cursor: 'next' } })).ok,
  ).toBe(true)
  expect(invoke.mock.calls[0]?.[0]).toBe('multiPlayed')
  expect(
    (
      await service.call({
        method: 'multiPlayed',
        args: { roomId: 'room', cursor: '', uri: '/anything' },
      })
    ).ok,
  ).toBe(false)
})

it('includes current playback before history catches up and keeps occurrences distinct', () => {
  const current = currentMemberRecommendation(playback, [], song)!
  expect(current.track).toEqual(song)
  expect(current.likeCount).toBe(12)
  const groups = memberRecommendationGroups(
    '9',
    [entry('101'), entry('100'), entry('102')],
    [entry('101'), entry('102'), entry('102'), entry('103', '8')],
    current,
  )
  expect(groups.played.map((row) => [row.songBizId, row.likeCount])).toEqual([
    ['101', 12],
    ['100', 2],
  ])
  expect(groups.waiting.map((row) => row.songBizId)).toEqual(['102'])
})

it('keeps system and departed recommenders distinct and rejects stale owner metadata', () => {
  const departed = currentMemberRecommendation(playback, [entry('101')], null)!
  expect(currentRecommendationOwner([], departed)).toEqual({
    uid: '9',
    nickname: '推荐人',
    avatar: '',
  })
  const changed = currentMemberRecommendation(playback, [entry('101', '8')], null)!
  expect(currentRecommendationOwner([], changed)?.nickname).toBe('听友')
  const system = currentMemberRecommendation(
    { ...playback, song: { ...playback.song!, songRcmdUid: '0' } },
    [],
    { ...song, id: '2', name: '另一首歌' },
  )!
  expect(system.track.name).toBe('正在读取房间歌曲…')
  expect(currentRecommendationOwner([], system)?.nickname).toBe('系统推荐')
  expect(memberRecommendationGroups('9', [], [], system).played).toEqual([])
  expect(currentMemberRecommendation(null, [], song)).toBeNull()
})

it.each(['multiQueue', 'multiPlayed'] as const)(
  'loads every %s page by business ID, accepting an advancing empty page',
  async (method) => {
    const api = vi.fn(async (_method, args) =>
      !args?.cursor
        ? page(['101', '102'], 'empty')
        : args.cursor === 'empty'
          ? page([], 'tail')
          : page(['102', '103']),
    )
    const result = await loadMemberRecommendations(api, 'room', () => true, method)
    expect(result.map((row) => row.songBizId)).toEqual(['101', '102', '103'])
    expect(api.mock.calls.map(([name, args]) => [name, args?.cursor || ''])).toEqual([
      [method, ''],
      [method, 'empty'],
      [method, 'tail'],
    ])
  },
)

it('stops a repeated cursor and discards a late response after a room or account change', async () => {
  const repeat = vi.fn(async () => page(['101'], 'same'))
  await expect(
    loadMemberRecommendations(repeat, 'room', () => true, 'multiPlayed'),
  ).rejects.toThrow('继续前进')
  expect(repeat).toHaveBeenCalledTimes(2)
  let active = true,
    resolve!: (value: any) => void
  const api = vi.fn(
    () =>
      new Promise((done) => {
        resolve = done
      }),
  )
  const pending = loadMemberRecommendations(api, 'room', () => active, 'multiPlayed')
  active = false
  resolve(page(['101'], 'next'))
  expect(await pending).toEqual([])
  expect(api).toHaveBeenCalledTimes(1)
})

it('shares the current page request and resumes a history cursor without re-reading previous pages', async () => {
  let resolve!: (value: ReturnType<typeof page>) => void
  const api = vi.fn(async (_method, args) =>
    args?.cursor
      ? page(['101', '100'])
      : await new Promise<ReturnType<typeof page>>((done) => {
          resolve = done
        }),
  )
  const list = new RoomQueuePages()
  const request = list.next(api, 'room', 'multiPlayed')
  expect(list.next(api, 'room', 'multiPlayed')).toBe(request)
  resolve(page(['101'], 'older'))
  await request
  expect(list.complete).toBe(false)
  expect(api).toHaveBeenCalledTimes(1)
  await list.next(api, 'room', 'multiPlayed')
  await list.next(api, 'room', 'multiPlayed')
  expect(api).toHaveBeenCalledTimes(2)
  expect(api).toHaveBeenLastCalledWith('multiPlayed', { roomId: 'room', cursor: 'older' })
  expect([...list.rows.keys()]).toEqual(['101', '100'])
  expect(list.complete).toBe(true)
})

it('refreshes only the newest played pages until the previously known top row', async () => {
  const known = [entry('104'), entry('103')]
  const api = vi.fn(async (_method: string, args?: Record<string, unknown>) =>
    args?.cursor ? page(['104', '103'], 'older') : page(['106', '105'], 'next'),
  )
  const result = await refreshPlayedHistory(api, 'room', () => true, known)
  expect(result.map((row) => row.songBizId)).toEqual(['106', '105', '104', '103'])
  expect(api.mock.calls.map(([, args]) => args?.cursor || '')).toEqual(['', 'next'])
})

it('stops a played-history refresh on the first page when the known top is already there', async () => {
  const response = page(['106', '105'])
  // There is no need to follow or validate the next cursor once we reach the known top.
  response.data.page.more = true
  const api = vi.fn(async () => response)
  const result = await refreshPlayedHistory(api, 'room', () => true, [entry('105'), entry('104')])
  expect(api).toHaveBeenCalledTimes(1)
  expect(result.map((row) => row.songBizId)).toEqual(['106', '105', '104'])
})

it('bounds an incremental history scan even when every cursor is unique', async () => {
  let calls = 0
  const api = vi.fn(async () => page([], String(++calls)))
  await expect(refreshPlayedHistory(api, 'room', () => true, [entry('104')])).rejects.toThrow(
    '继续前进',
  )
  expect(calls).toBe(1000)
})

it.each([
  ['empty', ['']],
  ['repeated', ['a', 'a']],
  ['cyclic', ['a', 'b', 'a']],
] as const)(
  'rejects an incomplete played refresh with a %s cursor and recovers the gap',
  async (_name, cursors) => {
    const known = [entry('104'), entry('103')]
    const api = vi.fn(async (): Promise<ReturnType<typeof page>> => {
      throw new Error('unexpected extra page')
    })
    for (const cursor of cursors) {
      const response = page(['107'], cursor)
      response.data.page.more = true
      api.mockResolvedValueOnce(response)
    }
    await expect(refreshPlayedHistory(api, 'room', () => true, known)).rejects.toThrow('继续前进')
    expect(api).toHaveBeenCalledTimes(cursors.length)
    api.mockResolvedValueOnce(page(['108', '107', '106'], 'recovered'))
    api.mockResolvedValueOnce(page(['106', '105', '104'], 'older'))
    const result = await refreshPlayedHistory(api, 'room', () => true, known)
    expect(result.map((row) => row.songBizId)).toEqual(['108', '107', '106', '105', '104', '103'])
  },
)

it('keeps the newest copy of a repeated business ID and appends unknown older rows', () => {
  const fresh = [{ ...entry('102'), likeCount: 9 }]
  const merged = mergeQueueEntries(fresh, [entry('102'), entry('101')])
  expect(merged.map((row) => [row.songBizId, row.likeCount])).toEqual([
    ['102', 9],
    ['101', 2],
  ])
})
