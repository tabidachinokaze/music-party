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
  const cache = useRef<{
    played: RoomQueueEntry[]
    membersKey: string
    actionRevision: number
    revision: number
  } | null>(null)
  latestApi.current = api
  useEffect(() => {
    cache.current = null
    setRecords({ played: [], waiting: [] })
    setComplete(false)
  }, [roomId])
  useEffect(() => {
    const run = ++epoch.current
    if (!roomId) {
      setLoading(false)
      setError('')
      return
    }
    const current = () => epoch.current === run
    // Only a successful reconciliation establishes a boundary for later song changes.
    const previous = cache.current
    const known =
      previous?.membersKey === membersKey &&
      previous.actionRevision === actionRevision &&
      previous.revision === revision
        ? previous.played
        : []
    setLoading(true)
    setError('')
    Promise.all([
      refreshPlayedHistory(latestApi.current, roomId, current, known),
      loadMemberRecommendations(latestApi.current, roomId, current, 'multiQueue'),
    ])
      .then(([played, waiting]) => {
        if (!current()) return
        cache.current = { played, membersKey, actionRevision, revision }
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
