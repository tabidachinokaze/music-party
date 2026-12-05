import { t } from '../../../shared/ui-language'
import { useEffect, useRef, useState } from 'react'
import type { RoomQueueEntry } from '../../../shared/types'
import type { ApiCall } from '../music-data'
import { loadMemberRecommendations, refreshPlayedHistory } from '../member-recommendations'

export function useMemberRecommendations(
  api: ApiCall,
  roomId: string | undefined,
  version: number | undefined,
  membersKey: string,
  actionRevision: number,
) {
  const [records, setRecords] = useState<{ played: RoomQueueEntry[]; waiting: RoomQueueEntry[] }>({
    played: [],
    waiting: [],
  })
  const [complete, setComplete] = useState(false),
    [loading, setLoading] = useState(false),
    [error, setError] = useState(''),
    [revision, setRevision] = useState(0)
  const epoch = useRef(0),
    latestApi = useRef(api)
  const playedCache = useRef<RoomQueueEntry[]>([])
  const cachedRoom = useRef<string | undefined>(undefined)
  const lastMembers = useRef(membersKey)
  const lastAction = useRef(actionRevision)
  const lastRevision = useRef(0)
  latestApi.current = api
  useEffect(() => {
    setRecords({ played: [], waiting: [] })
    setComplete(false)
  }, [roomId])
  useEffect(() => {
    const run = ++epoch.current
    if (!roomId) return
    const current = () => epoch.current === run
    const roomChanged = cachedRoom.current !== roomId
    if (roomChanged) {
      playedCache.current = []
      cachedRoom.current = roomId
    }
    // Song changes only need the newest played page; membership changes, local actions
    // and manual refreshes still reconcile against the complete history.
    const full =
      roomChanged ||
      lastMembers.current !== membersKey ||
      lastAction.current !== actionRevision ||
      lastRevision.current !== revision ||
      !playedCache.current.length
    lastMembers.current = membersKey
    lastAction.current = actionRevision
    lastRevision.current = revision
    setLoading(true)
    setError('')
    Promise.all([
      full
        ? loadMemberRecommendations(latestApi.current, roomId, current, 'multiPlayed')
        : refreshPlayedHistory(latestApi.current, roomId, current, playedCache.current),
      loadMemberRecommendations(latestApi.current, roomId, current, 'multiQueue'),
    ])
      .then(([played, waiting]) => {
        if (!current()) return
        playedCache.current = played
        setRecords({ played, waiting })
        setComplete(true)
      })
      .catch((failure) => {
        if (current())
          setError(failure.message || t('memberRecommendations.couldntLoadRecommendationsTryAgain'))
      })
      .finally(() => {
        if (current()) setLoading(false)
      })
    return () => {
      epoch.current++
    }
  }, [roomId, version, membersKey, actionRevision, revision])
  return {
    ...records,
    complete,
    loading,
    error,
    refresh: () => setRevision((value) => value + 1),
  }
}
