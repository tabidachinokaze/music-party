import { t } from '../../shared/ui-language'
// SPDX-License-Identifier: AGPL-3.0-only
// Adapted from folium-mod-music-party/src/client/member-recommendations.ts and room-data.ts
// at b01525f. See THIRD_PARTY_NOTICES.md.
import type { Member, RoomPlayback, RoomQueueEntry, Song } from '../../shared/types'
import type { ApiCall } from './music-data'
import { parseRoomQueue } from '../../shared/playback-queue'
import { RoomQueuePages, type RoomQueueMethod } from './room-queue-pages'

export async function loadMemberRecommendations(
  api: ApiCall,
  roomId: string,
  current: () => boolean,
  method: RoomQueueMethod,
): Promise<RoomQueueEntry[]> {
  const pages = new RoomQueuePages()
  while (current() && !pages.complete) await pages.next(api, roomId, method)
  return current() ? [...pages.rows.values()] : []
}

/** Newest rows win; rows only present in the older list are kept so loaded history never disappears. */
export function mergeQueueEntries(
  newest: readonly RoomQueueEntry[],
  previous: readonly RoomQueueEntry[],
): RoomQueueEntry[] {
  const seen = new Set(newest.map((entry) => entry.songBizId))
  return newest.concat(previous.filter((entry) => !seen.has(entry.songBizId)))
}

/**
 * Refresh only the newest played pages until the previously known top business ID shows up.
 * The played list is requested with `sort=2` (playEnd, newest first), so a version change
 * normally costs one page instead of walking the complete room history.
 */
export async function refreshPlayedHistory(
  api: ApiCall,
  roomId: string,
  current: () => boolean,
  known: readonly RoomQueueEntry[],
): Promise<RoomQueueEntry[]> {
  if (!known.length) return loadMemberRecommendations(api, roomId, current, 'multiPlayed')
  const boundary = known[0].songBizId
  const fresh: RoomQueueEntry[] = []
  let cursor = ''
  while (current()) {
    const page = parseRoomQueue(await api('multiPlayed', { roomId, ...(cursor ? { cursor } : {}) }))
    fresh.push(...page.entries)
    if (!page.more || fresh.some((entry) => entry.songBizId === boundary)) break
    // A repeated or empty cursor can never advance to older pages.
    if (!page.cursor || page.cursor === cursor) break
    cursor = page.cursor
  }
  return mergeQueueEntries(fresh, known)
}

export interface MemberRecommendationUser extends Member {
  rcmdSongCount: number
  likeCount: number
  follow: boolean
  leave: boolean
}

export interface RoomMemberSummary extends Member {
  rcmdSongCount: number
  likeCount: number
  follow: boolean
  leave: boolean
}

export function parseMemberDirectory(body: any): {
  members: RoomMemberSummary[]
  total: number
} {
  const data = body?.data
  if (!Array.isArray(data?.multiLtRoomUserDTOList))
    throw new Error(t('memberRecommendations.couldntLoadRecommendationsTryAgain'))
  const members = data.multiLtRoomUserDTOList
    .map((dto: any): RoomMemberSummary => ({
      uid: String(dto?.userId ?? ''),
      nickname: dto?.nickname || t('common.listener'),
      avatar: dto?.avatarUrl || '',
      rcmdSongCount: Math.max(0, Number(dto?.rcmdSongCount) || 0),
      likeCount: Math.max(0, Number(dto?.likeCount) || 0),
      follow: dto?.follow === true,
      leave: dto?.leave === true,
    }))
    .filter((member: RoomMemberSummary) => /^\d{1,24}$/.test(member.uid))
  return {
    members,
    total: Math.max(members.length, Number(data.totalUserNum) || 0),
  }
}

export interface MemberRecommendationPage {
  user: MemberRecommendationUser
  waiting: RoomQueueEntry[]
  played: RoomQueueEntry[]
  cursor: string
  more: boolean
}

function memberRecommendationEntry(
  item: any,
  uid: string,
  nickname: string,
): RoomQueueEntry | null {
  const song = item?.songInfo
  const songId = String(song?.resourceId ?? '')
  const songBizId = String(song?.bizId ?? '')
  if (!/^\d{1,24}$/.test(songId) || !/^\d{1,24}$/.test(songBizId)) return null
  const upCount = Number(song.upCnt)
  return {
    songId,
    songBizId,
    songRcmdUid: uid,
    recommender: nickname,
    selfRecommended: false,
    uped: song.uped === true,
    upCount: Number.isSafeInteger(upCount) && upCount >= 0 ? upCount : 0,
    upCountKnown: Number.isSafeInteger(upCount) && upCount >= 0,
    liked: item.liked === true,
    likeCount: Math.max(0, Number(song.zanCnt) || 0),
    track: {
      id: songId,
      name: song.title || t('common.unknownTrack'),
      artist: Array.isArray(song.artistName) ? song.artistName.join(' / ') : '',
      cover: song.coverUrl || '',
      album: '',
      duration: 0,
    },
  }
}

export function parseMemberRecommendation(
  body: any,
  fallbackUid: string,
): MemberRecommendationPage {
  const data = body?.data
  if (!data?.multiLtRoomUserDTO || !data?.songInfoVo)
    throw new Error(t('memberRecommendations.couldntLoadRecommendationsTryAgain'))
  const dto = data.multiLtRoomUserDTO
  const uid = String(dto.userId || fallbackUid)
  const nickname = dto.nickname || t('common.listener')
  const waiting: RoomQueueEntry[] = []
  const played: RoomQueueEntry[] = []
  for (const item of Array.isArray(data.songInfoVo.songLists) ? data.songInfoVo.songLists : []) {
    const entry = memberRecommendationEntry(item, uid, nickname)
    if (!entry) continue
    if (Number(item.status) === 0) waiting.push(entry)
    else played.push(entry)
  }
  return {
    user: {
      uid,
      nickname,
      avatar: dto.avatarUrl || '',
      rcmdSongCount: Math.max(0, Number(dto.rcmdSongCount) || 0),
      likeCount: Math.max(0, Number(dto.likeCount) || 0),
      follow: dto.follow === true,
      leave: dto.leave === true,
    },
    waiting,
    played,
    cursor: typeof data.songInfoVo.page?.cursor === 'string' ? data.songInfoVo.page.cursor : '',
    more: data.songInfoVo.page?.more === true,
  }
}

/** The current occurrence may precede its appearance in the played-history endpoint. */
export function currentMemberRecommendation(
  playback: RoomPlayback | null,
  entries: readonly RoomQueueEntry[],
  metadata: Song | null,
): RoomQueueEntry | null {
  const current = playback?.song
  if (!current) return null
  const known = entries.find((entry) => entry.songBizId === current.songBizId),
    song = metadata?.id === current.songId ? metadata : null
  return {
    ...current,
    track: known?.track ||
      song || {
        id: current.songId,
        name: t('memberRecommendations.loadingRoomSong'),
        artist: '',
        album: '',
        cover: '',
        duration: playback?.duration || 0,
      },
    recommender: known?.songRcmdUid === current.songRcmdUid ? known.recommender : '',
    selfRecommended: known?.selfRecommended || false,
    uped: known?.uped || false,
    upCount: known?.upCount || 0,
    liked: known?.liked || false,
    likeCount: playback?.likeCount ?? known?.likeCount ?? 0,
  }
}

export function currentRecommendationOwner(
  members: readonly Member[],
  current: RoomQueueEntry | null,
): Member | null {
  if (!current) return null
  return (
    members.find((member) => member.uid === current.songRcmdUid) || {
      uid: current.songRcmdUid,
      nickname:
        current.songRcmdUid === '0'
          ? t('common.systemRecommendation')
          : current.recommender || t('common.listener'),
      avatar: '',
    }
  )
}

/** Keep repeated recordings separate by business ID and classify current playback as played. */
export function memberRecommendationGroups(
  uid: string,
  played: readonly RoomQueueEntry[],
  waiting: readonly RoomQueueEntry[],
  current: RoomQueueEntry | null,
) {
  const pending = new Map(
    waiting
      .filter((entry) => entry.songBizId !== current?.songBizId)
      .map((entry) => [entry.songBizId, entry]),
  )
  const history = new Map(
    [...(current ? [current] : []), ...played]
      .filter((entry) => !pending.has(entry.songBizId))
      .map((entry) => [entry.songBizId, entry]),
  )
  if (current) history.set(current.songBizId, current)
  return {
    waiting: [...pending.values()].filter((entry) => entry.songRcmdUid === uid),
    played: [...history.values()].filter((entry) => entry.songRcmdUid === uid),
  }
}
