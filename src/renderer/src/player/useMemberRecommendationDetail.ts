import { useCallback, useEffect, useRef, useState } from 'react'
import { t } from '../../../shared/ui-language'
import type { RoomQueueEntry } from '../../../shared/types'
import type { ApiCall } from '../music-data'
import { parseMemberRecommendation, type MemberRecommendationUser } from '../member-recommendations'

function appendEntries(previous: RoomQueueEntry[], next: RoomQueueEntry[]) {
  const seen = new Set(previous.map((entry) => entry.songBizId))
  return previous.concat(
    next.filter((entry) => {
      if (seen.has(entry.songBizId)) return false
      seen.add(entry.songBizId)
      return true
    }),
  )
}

export function useMemberRecommendationDetail(
  api: ApiCall,
  roomId: string | undefined,
  uid: string | undefined,
  version: number | undefined,
  actionRevision: number,
) {
  const [user, setUser] = useState<MemberRecommendationUser | null>(null)
  const [played, setPlayed] = useState<RoomQueueEntry[]>([])
  const [waiting, setWaiting] = useState<RoomQueueEntry[]>([])
  const [ready, setReady] = useState(false)
  const [complete, setComplete] = useState(false)
  const [hasMore, setHasMore] = useState(false)
  const [loading, setLoading] = useState(false)
  const [loadingMore, setLoadingMore] = useState(false)
  const [error, setError] = useState('')
  const [revision, setRevision] = useState(0)
  const epoch = useRef(0)
  const cursor = useRef('')
  const more = useRef(false)
  const requesting = useRef(false)
  const latestApi = useRef(api)
  latestApi.current = api

  useEffect(() => {
    const run = ++epoch.current
    setUser(null)
    setPlayed([])
    setWaiting([])
    setReady(false)
    setComplete(false)
    setHasMore(false)
    setLoadingMore(false)
    requesting.current = false
    setError('')
    cursor.current = ''
    more.current = false
    if (!roomId || !uid) {
      setLoading(false)
      return
    }
    const current = () => epoch.current === run
    setLoading(true)
    latestApi
      .current('multiRoomUserInfo', { roomId, userId: uid })
      .then((body) => {
        if (!current()) return
        const page = parseMemberRecommendation(body, uid)
        setUser(page.user)
        setPlayed(page.played)
        setWaiting(page.waiting)
        setReady(true)
        setComplete(!page.more)
        setHasMore(page.more)
        cursor.current = page.cursor
        more.current = page.more
      })
      .catch((failure) => {
        if (current())
          setError(
            failure instanceof Error
              ? failure.message
              : t('memberRecommendations.couldntLoadRecommendationsTryAgain'),
          )
      })
      .finally(() => {
        if (current()) setLoading(false)
      })
    return () => {
      epoch.current++
    }
  }, [roomId, uid, version, actionRevision, revision])

  const loadMore = useCallback(async () => {
    if (!roomId || !uid || !ready || !more.current || requesting.current) return
    const run = epoch.current
    requesting.current = true
    setLoadingMore(true)
    setError('')
    try {
      const body = await latestApi.current('multiRoomUserInfo', {
        roomId,
        userId: uid,
        ...(cursor.current ? { cursor: cursor.current } : {}),
      })
      if (run !== epoch.current) return
      const page = parseMemberRecommendation(body, uid)
      setUser(page.user)
      setPlayed((previous) => appendEntries(previous, page.played))
      setWaiting((previous) => appendEntries(previous, page.waiting))
      cursor.current = page.cursor
      more.current = page.more
      setComplete(!page.more)
      setHasMore(page.more)
    } catch (failure) {
      if (run === epoch.current)
        setError(
          failure instanceof Error
            ? failure.message
            : t('memberRecommendations.couldntLoadRecommendationsTryAgain'),
        )
    } finally {
      requesting.current = false
      if (run === epoch.current) setLoadingMore(false)
    }
  }, [ready, roomId, uid])

  return {
    user,
    played,
    waiting,
    ready,
    complete,
    more: hasMore,
    loading,
    loadingMore,
    error,
    loadMore,
    refresh: () => setRevision((value) => value + 1),
  }
}
