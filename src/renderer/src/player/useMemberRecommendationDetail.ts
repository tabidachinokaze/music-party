import { useEffect, useRef, useState } from 'react'
import { t } from '../../../shared/ui-language'
import type { RoomQueueEntry } from '../../../shared/types'
import type { ApiCall } from '../music-data'
import { parseMemberRecommendation, type MemberRecommendationUser } from '../member-recommendations'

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
  const [complete, setComplete] = useState(false)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const [revision, setRevision] = useState(0)
  const epoch = useRef(0)
  const latestApi = useRef(api)
  latestApi.current = api

  useEffect(() => {
    const run = ++epoch.current
    setUser(null)
    setPlayed([])
    setWaiting([])
    setComplete(false)
    setError('')
    if (!roomId || !uid) {
      setLoading(false)
      return
    }
    const current = () => epoch.current === run
    setLoading(true)
    const seen = new Set<string>([''])
    let cursor = ''
    const nextPlayed: RoomQueueEntry[] = []
    const nextWaiting: RoomQueueEntry[] = []
    let nextUser: MemberRecommendationUser | null = null
    const read = async (): Promise<void> => {
      for (;;) {
        const body = await latestApi.current('multiRoomUserInfo', {
          roomId,
          userId: uid,
          ...(cursor ? { cursor } : {}),
        })
        if (!current()) return
        const page = parseMemberRecommendation(body, uid)
        nextUser = page.user
        for (const entry of page.played) nextPlayed.push(entry)
        for (const entry of page.waiting) nextWaiting.push(entry)
        if (!page.more) break
        if (!page.cursor || seen.has(page.cursor) || seen.size >= 1000)
          throw new Error(t('roomQueuePages.theListStoppedLoadingRefreshAndTryAgain'))
        seen.add(page.cursor)
        cursor = page.cursor
      }
      if (!current()) return
      setUser(nextUser)
      setPlayed(nextPlayed)
      setWaiting(nextWaiting)
      setComplete(true)
    }
    read()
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

  return {
    user,
    played,
    waiting,
    complete,
    loading,
    error,
    refresh: () => setRevision((value) => value + 1),
  }
}
