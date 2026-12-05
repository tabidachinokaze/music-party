import { useEffect, useRef, useState } from 'react'
import { t } from '../../../shared/ui-language'
import type { Member } from '../../../shared/types'
import type { ApiCall } from '../music-data'
import { parseMemberDirectory, type RoomMemberSummary } from '../member-recommendations'

export function useRoomMemberDirectory(
  api: ApiCall,
  roomId: string | undefined,
  version: number | undefined,
  fallback: readonly Member[],
) {
  const [members, setMembers] = useState<RoomMemberSummary[]>([])
  const [total, setTotal] = useState(0)
  const [complete, setComplete] = useState(false)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const [revision, setRevision] = useState(0)
  const epoch = useRef(0)
  const latestApi = useRef(api)
  latestApi.current = api
  // Join/leave pushes update the fallback list; refresh the official directory then too.
  const membersKey = fallback.map((member) => member.uid).join(',')

  useEffect(() => {
    const run = ++epoch.current
    setMembers([])
    setTotal(0)
    setComplete(false)
    setError('')
    if (!roomId) {
      setLoading(false)
      return
    }
    const current = () => epoch.current === run
    setLoading(true)
    latestApi
      .current('multiRoomUserList', { roomId })
      .then((body) => {
        if (!current()) return
        const page = parseMemberDirectory(body)
        setMembers(page.members)
        setTotal(page.total)
        setComplete(true)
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
  }, [roomId, version, membersKey, revision])

  return {
    members: complete && members.length ? members : fallback,
    total: total || fallback.length,
    complete,
    loading,
    error,
    refresh: () => setRevision((value) => value + 1),
  }
}
