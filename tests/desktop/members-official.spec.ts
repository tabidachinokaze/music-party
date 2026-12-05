import { createChineseProfile, openTool, panelPage } from './windows'
import {
  test,
  expect,
  _electron as electron,
  type ElectronApplication,
  type Page,
} from '@playwright/test'
import { createServer, type Server } from 'node:http'
import { rm } from 'node:fs/promises'

function silenceServer() {
  const wav = Buffer.alloc(44 + 8000 * 2 * 30)
  wav.write('RIFF')
  wav.writeUInt32LE(wav.length - 8, 4)
  wav.write('WAVEfmt ', 8)
  wav.writeUInt32LE(16, 16)
  wav.writeUInt16LE(1, 20)
  wav.writeUInt16LE(1, 22)
  wav.writeUInt32LE(8000, 24)
  wav.writeUInt32LE(16000, 28)
  wav.writeUInt16LE(2, 32)
  wav.writeUInt16LE(16, 34)
  wav.write('data', 36)
  wav.writeUInt32LE(wav.length - 44, 40)
  const server = createServer((_request, response) => {
    response.setHeader('Content-Type', 'audio/wav')
    response.end(wav)
  })
  return new Promise<{ server: Server; url: string }>((resolve) =>
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      resolve({
        server,
        url: `http://127.0.0.1:${address && typeof address === 'object' ? address.port : 0}/audio.wav`,
      })
    }),
  )
}

async function launchWithOfficialMembers() {
  const { server, url } = await silenceServer()
  const profile = await createChineseProfile('music-party-members-official-')
  const app = await electron.launch({
    args: [
      '.',
      `--ozone-platform=${process.env.WAYLAND_DISPLAY ? 'wayland' : 'x11'}`,
      '--password-store=basic',
    ],
    env: {
      ...process.env,
      MUSIC_PARTY_API_URL: 'http://127.0.0.1:9',
      MUSIC_PARTY_PROFILE: profile,
      ELECTRON_RENDERER_URL: '',
    },
  })
  const player = await app.firstWindow()
  const errors: string[] = []
  player.on('pageerror', (error) => errors.push(error.message))
  await app.evaluate(({ ipcMain }, audioUrl) => {
    const state = {
      calls: [] as any[],
      version: 1,
      summaryLimit: undefined as number | undefined,
      legacyAvailable: false,
      members: [
        { uid: 123, nickname: '测试用户' },
        { uid: 9, nickname: 'Alice' },
        { uid: 456, nickname: 'Bob' },
      ],
      counts: { '9': 5, '456': 2, '123': 1 } as Record<string, number>,
      hold: {} as Record<string, boolean>,
      release: {} as Record<string, () => void>,
      failOnce: {} as Record<string, boolean>,
    }
    ;(globalThis as any).__membersTest = state
    const track = (id: string) => ({
      id,
      name: `歌曲${id}`,
      ar: [{ name: '测试歌手' }],
      al: { name: '测试专辑', picUrl: '' },
      dt: 30000,
    })
    const playback = () => ({
      playSong: { songId: '111', songBizId: '101', songRcmdUid: '9' },
      nextSongs: [],
      version: state.version,
      playedTime: 0,
      songDuration: 30000,
      playingSongZanCnt: 12,
    })
    const snapshot = () => ({
      roomId: 'members-room',
      roomPlaySongInfo: playback(),
      multiRoomInfoDTO: { chatRoomId: '8877', roomBizType: 2 },
      multiLtRoomUserAgg: {
        onlineNums: state.members.length,
        onlineUserInfos: state.members.slice(0, state.summaryLimit),
      },
    })
    const row = (bizId: string, uid: string, songId: string, status: number) => ({
      status,
      rcmdUid: Number(uid),
      nickname: uid === '9' ? 'Alice' : uid === '456' ? 'Bob' : '测试用户',
      songInfo: {
        bizId,
        resourceId: songId,
        title: `歌曲${songId}`,
        artistName: ['测试歌手'],
        zanCnt: 2,
        upCnt: 0,
      },
    })
    const detailPage = (uid: string, cursor: string) => {
      if (uid === '9') {
        if (cursor === 'a3')
          return { songLists: [row('204', '9', '114', 2)], page: { cursor: '', more: false } }
        if (cursor === 'a2')
          return { songLists: [row('203', '9', '113', 2)], page: { cursor: 'a3', more: true } }
        return {
          // The current song is still listed as waiting by the official member endpoint.
          songLists: [
            row('101', '9', '111', 0),
            row('201', '9', '112', 0),
            row('202', '9', '113', 2),
          ],
          page: { cursor: 'a2', more: true },
        }
      }
      if (uid === '456') {
        if (cursor === 'b2')
          // Same cursor and still more=true: the client must stop instead of looping.
          return { songLists: [row('303', '456', '116', 2)], page: { cursor: 'b2', more: true } }
        return { songLists: [row('301', '456', '115', 0)], page: { cursor: 'b2', more: true } }
      }
      return { songLists: [], page: { cursor: '', more: false } }
    }
    const waitIfHeld = async (key: string) => {
      if (state.hold[key]) await new Promise<void>((resolve) => (state.release[key] = resolve))
    }
    ipcMain.removeHandler('api')
    ipcMain.handle('api', async (_event, request) => {
      const { method, args = {} } = request
      state.calls.push(request)
      let body: any = { code: 200 }
      if (method === 'account') body = { data: { profile: { userId: 123, nickname: '测试用户' } } }
      if (method === 'playlists') body = { playlist: [], more: false }
      if (method === 'albums') body = { data: [], hasMore: false }
      if (method === 'likes') body = { ids: [] }
      if (method === 'song') body = { songs: String(args.ids).split(',').map(track) }
      if (method === 'stream') body = { data: [{ url: audioUrl }] }
      if (method === 'lyrics') body = { lrc: { lyric: '' } }
      if (method === 'privateConversations') body = { msgs: [], more: false }
      if (method === 'multiStatus') body = { data: { multiLtRoomSnapshot: snapshot() } }
      if (method === 'multiHeartbeat')
        body = { data: { heartBeatDuration: 1, roomPlaySongInfo: playback() } }
      if (method === 'multiSongInfo') body = { data: { liked: false, songInfo: {} } }
      if (method === 'multiChatHistory') body = { data: { records: [], page: { more: false } } }
      if (method === 'multiRoomUserList') {
        await waitIfHeld('directory')
        body = {
          data: {
            totalUserNum: state.members.length,
            multiLtRoomUserDTOList: state.members.map((member) => ({
              userId: member.uid,
              nickname: member.nickname,
              avatarUrl: '',
              rcmdSongCount: state.counts[String(member.uid)] ?? 0,
              likeCount: 0,
              follow: false,
              leave: false,
            })),
          },
        }
      }
      if (method === 'multiRoomUserInfo') {
        const uid = String(args.userId),
          cursor = String(args.cursor || ''),
          key = `${uid}:${cursor || 'top'}`
        await waitIfHeld(key)
        if (state.failOnce[key]) {
          state.failOnce[key] = false
          return { ok: false, error: '成员历史暂时不可用' }
        }
        body = {
          data: {
            multiLtRoomUserDTO: {
              userId: Number(uid),
              nickname: uid === '9' ? 'Alice' : 'Bob',
              avatarUrl: '',
              rcmdSongCount: state.counts[uid] ?? 0,
              likeCount: 0,
              follow: false,
              leave: false,
            },
            songInfoVo: detailPage(uid, cursor),
          },
        }
      }
      if (method === 'multiPlayed' || method === 'multiQueue') {
        if (!state.legacyAvailable) return { ok: false, error: '推荐记录暂时不可用' }
        body = {
          data: {
            songLists: method === 'multiPlayed' ? [row('199', '9', '110', 2)] : [],
            page: { more: false },
          },
        }
      }
      return { ok: true, data: body }
    })
  }, url)
  await player.reload()
  return { app, player, errors, profile, server }
}

async function cleanup(context: Awaited<ReturnType<typeof launchWithOfficialMembers>>) {
  await context.app.close()
  await new Promise<void>((resolve) => context.server.close(() => resolve()))
  await rm(context.profile, { recursive: true, force: true })
}

async function openMembers(app: ElectronApplication, player: Page) {
  await openTool(app, player, 'room')
  await player.getByRole('button', { name: '恢复当前房间' }).click()
  await player.getByRole('button', { name: '查看房间成员' }).click()
  return panelPage(app, 'members')
}

test('official member list follows live pushes, shows server counts and merges the current song', async () => {
  const context = await launchWithOfficialMembers()
  const { app, player, errors } = context
  try {
    const members = await openMembers(app, player)
    await expect(
      members.getByRole('button', { name: '查看 Alice 的推荐', exact: true }),
    ).toContainText('推荐 5 首')
    await expect(
      members.getByRole('button', { name: '查看 Bob 的推荐', exact: true }),
    ).toContainText('推荐 2 首')
    // The legacy played/queue requests fail, but the official counts keep the rows usable.
    await expect(members.getByRole('alert')).toHaveCount(0)
    await app.evaluate(({ BrowserWindow }) => {
      const state = (globalThis as any).__membersTest
      state.summaryLimit = state.members.length
      state.members.push({ uid: 789, nickname: 'Carol' })
      state.counts['789'] = 3
      state.hold.directory = true
      // Only the live count has advanced. The snapshot still has the same song and three UIDs.
      BrowserWindow.getAllWindows()[0].webContents.send('room-members', {
        roomId: 'members-room',
        version: 200,
        onlineCount: 4,
        members: state.members
          .slice(0, state.summaryLimit)
          .map((m: { uid: number; nickname: string }) => ({
            uid: String(m.uid),
            nickname: m.nickname,
            avatar: '',
          })),
      })
    })
    await expect(player.locator('.adaptive-player-bar .footer-room')).toHaveAccessibleDescription(
      '4 人一起听',
    )
    await expect(members.locator('.member-pending')).toHaveCount(1)
    await expect
      .poll(() => app.evaluate(() => !!(globalThis as any).__membersTest.release.directory))
      .toBe(true)
    await app.evaluate(() => {
      const state = (globalThis as any).__membersTest
      state.hold.directory = false
      state.release.directory()
    })
    await expect(
      members.getByRole('button', { name: '查看 Carol 的推荐', exact: true }),
    ).toContainText('推荐 3 首')
    await expect(members.locator('.member-pending')).toHaveCount(0)
    const listCalls = await app.evaluate(
      () =>
        (globalThis as any).__membersTest.calls.filter(
          (request: any) => request.method === 'multiRoomUserList',
        ).length,
    )
    expect(listCalls).toBeGreaterThanOrEqual(2)
    await app.evaluate(() => {
      ;(globalThis as any).__membersTest.hold['9:top'] = true
    })
    await members.getByRole('button', { name: '查看 Alice 的推荐', exact: true }).click()
    await expect(members.getByText('共推荐 5 首', { exact: true })).toBeVisible()
    await expect
      .poll(() => app.evaluate(() => !!(globalThis as any).__membersTest.release['9:top']))
      .toBe(true)
    await app.evaluate(() => {
      const state = (globalThis as any).__membersTest
      state.hold['9:top'] = false
      state.release['9:top']()
    })
    const waiting = members.getByRole('region', { name: '待播歌曲', exact: true }),
      played = members.getByRole('region', { name: '已播歌曲', exact: true })
    await expect(played.locator('[data-biz-id="101"]')).toContainText('正在播放')
    await expect(waiting.locator('[data-biz-id="101"]')).toHaveCount(0)
    await expect(members.getByRole('alert')).toHaveCount(0)
    expect(errors).toEqual([])
  } finally {
    await cleanup(context)
  }
})

test('first detail request interrupted by a song change retains fallback rows and can retry in place', async () => {
  const context = await launchWithOfficialMembers()
  const { app, player } = context
  try {
    await app.evaluate(() => {
      const state = (globalThis as any).__membersTest
      state.legacyAvailable = true
      state.hold['9:top'] = true
    })
    const members = await openMembers(app, player)
    await members.getByRole('button', { name: '查看 Alice 的推荐', exact: true }).click()
    const played = members.getByRole('region', { name: '已播歌曲', exact: true })
    await expect(played.locator('[data-biz-id="199"]')).toBeVisible()
    await expect
      .poll(() => app.evaluate(() => !!(globalThis as any).__membersTest.release['9:top']))
      .toBe(true)
    await app.evaluate(() => {
      const state = (globalThis as any).__membersTest
      state.hold['9:top'] = false
      state.failOnce['9:top'] = true
      state.version++
    })
    const alert = members.getByRole('alert')
    await expect(alert).toContainText('成员历史暂时不可用')
    await app.evaluate(() => (globalThis as any).__membersTest.release['9:top']())
    await expect(members.getByText('共推荐 5 首', { exact: true })).toBeVisible()
    await expect(played.locator('[data-biz-id="199"]')).toBeVisible()
    await alert.getByRole('button', { name: '重试', exact: true }).click()
    await expect(played.locator('[data-biz-id="202"]')).toBeVisible()
    await expect(played.locator('[data-biz-id="199"]')).toHaveCount(0)
    await expect(alert).toHaveCount(0)
  } finally {
    await cleanup(context)
  }
})

test('member history keeps loaded pages, retries failed pages and survives the interleaved A/B race', async () => {
  const context = await launchWithOfficialMembers()
  const { app, player, errors } = context
  try {
    const members = await openMembers(app, player)
    await members.getByRole('button', { name: '查看 Alice 的推荐', exact: true }).click()
    const played = members.getByRole('region', { name: '已播歌曲', exact: true })
    await expect(played.locator('[data-biz-id="202"]')).toHaveCount(1)
    // A failed next page keeps the first page and offers a retry at the end of the list.
    await app.evaluate(() => {
      ;(globalThis as any).__membersTest.failOnce['9:a2'] = true
    })
    await members.getByRole('button', { name: '加载更多', exact: true }).click()
    await expect(members.getByRole('alert')).toContainText('成员历史暂时不可用')
    await expect(played.locator('[data-biz-id="202"]')).toHaveCount(1)
    await members.getByRole('alert').getByRole('button', { name: '重试', exact: true }).click()
    await expect(played.locator('[data-biz-id="203"]')).toHaveCount(1)
    // A song change refreshes the newest page without dropping the page the user loaded.
    const topRequests = () =>
      app.evaluate(
        () =>
          (globalThis as any).__membersTest.calls.filter(
            (request: any) =>
              request.method === 'multiRoomUserInfo' &&
              String(request.args.userId) === '9' &&
              !request.args.cursor,
          ).length,
      )
    const topBefore = await topRequests()
    await app.evaluate(() => {
      ;(globalThis as any).__membersTest.version++
    })
    await expect.poll(topRequests).toBeGreaterThan(topBefore)
    await expect(played.locator('[data-biz-id="203"]')).toHaveCount(1)
    // Hold Alice's next page, then switch to Bob and hold his page too.
    await app.evaluate(() => {
      const state = (globalThis as any).__membersTest
      state.hold['9:a3'] = true
      state.hold['456:b2'] = true
    })
    await members.getByRole('button', { name: '加载更多', exact: true }).click()
    await expect
      .poll(() =>
        app.evaluate(() =>
          (globalThis as any).__membersTest.calls.some(
            (request: any) =>
              request.method === 'multiRoomUserInfo' && request.args.cursor === 'a3',
          ),
        ),
      )
      .toBe(true)
    await members.getByRole('button', { name: '返回成员列表', exact: true }).click()
    await members.getByRole('button', { name: '查看 Bob 的推荐', exact: true }).click()
    await expect(members.getByText('共推荐 2 首', { exact: true })).toBeVisible()
    await members.getByRole('button', { name: '加载更多', exact: true }).click()
    const bobCursorRequests = () =>
      app.evaluate(
        () =>
          (globalThis as any).__membersTest.calls.filter(
            (request: any) =>
              request.method === 'multiRoomUserInfo' &&
              String(request.args.userId) === '456' &&
              request.args.cursor === 'b2',
          ).length,
      )
    expect(await bobCursorRequests()).toBe(1)
    // Let Alice's stale page resolve, then trigger Bob's load again: the same cursor must stay single-flight.
    await app.evaluate(() => (globalThis as any).__membersTest.release['9:a3']())
    await members.locator('.member-recommendation-list').evaluate((element) => {
      element.dispatchEvent(new Event('scroll', { bubbles: true }))
    })
    await player.waitForTimeout(300)
    expect(await bobCursorRequests()).toBe(1)
    await app.evaluate(() => (globalThis as any).__membersTest.release['456:b2']())
    // The repeated cursor ends pagination instead of looping on the same page.
    const bobPlayed = members.getByRole('region', { name: '已播歌曲', exact: true })
    await expect(bobPlayed.locator('[data-biz-id="303"]')).toHaveCount(1)
    await expect(members.getByRole('button', { name: '加载更多', exact: true })).toHaveCount(0)
    await members.locator('.member-recommendation-list').evaluate((element) => {
      element.dispatchEvent(new Event('scroll', { bubbles: true }))
    })
    await player.waitForTimeout(300)
    expect(await bobCursorRequests()).toBe(1)
    expect(errors).toEqual([])
  } finally {
    await cleanup(context)
  }
})
