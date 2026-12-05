import { useCallback, useEffect, useRef, useState } from 'react'
import { t } from '../../../shared/ui-language'
import type { RoomQueueEntry } from '../../../shared/types'
import type { ApiCall } from '../music-data'
import {
  mergeQueueEntries,
  parseMemberRecommendation,
  type MemberRecommendationUser,
} from '../member-recommendations'
import { MemberDetailRequestGate } from './member-detail-request-gate'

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
  const gate = useRef<MemberDetailRequestGate | null>(null)
  if (!gate.current) gate.current = new MemberDetailRequestGate()
  const cursor = useRef('')
  const more = useRef(false)
  const pages = useRef(0)
  const refreshing = useRef(false)
  const identity = useRef('')
  const lastAction = useRef(actionRevision)
  const lastRevision = useRef(0)
  const latestApi = useRef(api)
  latestApi.current = api

  useEffect(() => {
    const requestGate = gate.current!
    const run = requestGate.begin()
    const nextIdentity = `${roomId ?? ''}:${uid ?? ''}`
    // A new song only refreshes the newest page; switching member or acting on the
    // room starts over, so the user keeps the history they already paged through.
    const reset =
      identity.current !== nextIdentity ||
      lastAction.current !== actionRevision ||
      lastRevision.current !== revision
    identity.current = nextIdentity
    lastAction.current = actionRevision
    lastRevision.current = revision

    if (!roomId || !uid) {
      setUser(null)
      setPlayed([])
      setWaiting([])
      setReady(false)
      setComplete(false)
      setHasMore(false)
      setLoading(false)
      setLoadingMore(false)
      setError('')
      cursor.current = ''
      more.current = false
      pages.current = 0
      refreshing.current = false
      return
    }

    const current = () => requestGate.isCurrent(run)
    // A newer run supersedes any page fetch that was still pending.
    setLoadingMore(false)
    if (reset) {
      setUser(null)
      setPlayed([])
      setWaiting([])
      setReady(false)
      setComplete(false)
      setHasMore(false)
      setError('')
      cursor.current = ''
      more.current = false
      pages.current = 0
    }
    // A background refresh keeps the list visible; this only drives the first-load state.
    setLoading(true)
    refreshing.current = true
    latestApi
      .current('multiRoomUserInfo', { roomId, userId: uid })
      .then((body) => {
        if (!current()) return
        const page = parseMemberRecommendation(body, uid)
        setUser(page.user)
        setReady(true)
        if (reset) {
          pages.current = 1
          setPlayed(page.played)
          setWaiting(page.waiting)
          cursor.current = page.cursor
          more.current = page.more
          setComplete(!page.more)
          setHasMore(page.more)
        } else {
          setPlayed((previous) => mergeQueueEntries(page.played, previous))
          // The newest page owns the waiting list; older loaded pages only hold history.
          setWaiting(page.waiting)
          if (pages.current <= 1) {
            cursor.current = page.cursor
            more.current = page.more
            setComplete(!page.more)
            setHasMore(page.more)
          }
        }
        setError('')
      })
      .catch((failure) => {
        if (current() && reset)
          setError(
            failure instanceof Error
              ? failure.message
              : t('memberRecommendations.couldntLoadRecommendationsTryAgain'),
          )
      })
      .finally(() => {
        if (current()) {
          refreshing.current = false
          setLoading(false)
        }
      })
    return () => requestGate.invalidate()
  }, [roomId, uid, version, actionRevision, revision])

  const loadMore = useCallback(async () => {
    // A render with a new member can still see the previous member's ready state.
    if (identity.current !== `${roomId ?? ''}:${uid ?? ''}`) return
    if (!roomId || !uid || !ready || !more.current || refreshing.current) return
    const requestGate = gate.current!,
      run = requestGate.tryStart()
    if (run === null) return
    setLoadingMore(true)
    setError('')
    try {
      const body = await latestApi.current('multiRoomUserInfo', {
        roomId,
        userId: uid,
        ...(cursor.current ? { cursor: cursor.current } : {}),
      })
      if (!requestGate.isCurrent(run)) return
      const page = parseMemberRecommendation(body, uid)
      pages.current += 1
      setUser(page.user)
      setPlayed((previous) => appendEntries(previous, page.played))
      setWaiting((previous) => appendEntries(previous, page.waiting))
      const repeated = page.more && (!page.cursor || page.cursor === cursor.current)
      if (!page.more || repeated) {
        // A repeated or empty cursor can never advance; stop auto-loading instead.
        more.current = false
        setComplete(true)
        setHasMore(false)
      } else {
        cursor.current = page.cursor
        more.current = true
        setComplete(false)
        setHasMore(true)
      }
    } catch (failure) {
      if (requestGate.isCurrent(run))
        setError(
          failure instanceof Error
            ? failure.message
            : t('memberRecommendations.couldntLoadRecommendationsTryAgain'),
        )
    } finally {
      requestGate.finish(run)
      if (requestGate.isCurrent(run)) setLoadingMore(false)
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
