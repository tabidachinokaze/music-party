import type { MessageKey, StaticMessageKey } from './ui-language'
import type { ProjectLink, UpdateState } from './updates'
import type {
  DesktopInfo,
  WindowAction,
  NavigationDirection,
  DesktopMediaState,
  PlayerCommand,
  PreferencesUpdate,
  PreparedPlayerBackground,
} from './desktop'
import type { MediaRequest, MediaReply, MediaProgress } from './media'
import type { PrivateNotificationBatch } from './private-notices'
import type { LtMemberUpdate } from './lt-members'
import type { MiniNotice } from '../main/mini-notifications'
import type { StickerImageRequest } from './sticker-actions'
export type Method =
  | 'account'
  | 'qrCreate'
  | 'qrCheck'
  | 'logout'
  | 'search'
  | 'song'
  | 'stream'
  | 'playlists'
  | 'playlist'
  | 'playlistAdd'
  | 'albums'
  | 'album'
  | 'likes'
  | 'like'
  | 'lyrics'
  | 'artistSongs'
  | 'multiPreview'
  | 'multiCreate'
  | 'multiJoin'
  | 'multiStatus'
  | 'multiHeartbeat'
  | 'multiRoomUserInfo'
  | 'multiRoomUserList'
  | 'multiPlayed'
  | 'multiQueue'
  | 'multiSongInfo'
  | 'multiRemove'
  | 'multiUp'
  | 'multiLike'
  | 'multiRedHeart'
  | 'multiMatch'
  | 'multiMatchCancel'
  | 'multiRematchLeave'
  | 'multiAdd'
  | 'multiNext'
  | 'multiLeave'
  | 'multiChatHistory'
  | 'multiChatSend'
  | 'privateConversations'
  | 'privateHistory'
  | 'privateRead'
  | 'privateSend'
  | 'privateInvite'
  | 'privateSticker'
  | 'privatePresence'
  | 'stickerGroups'
  | 'stickerPage'
  | 'stickerCollect'
  | 'stickerRemove'
  | 'follows'
export interface Request {
  method: Method
  args?: Record<string, unknown>
}
export interface Trace {
  id: number
  time: string
  method: string
  duration: number
  ok: boolean
  request: unknown
  response: unknown
}
export interface Reply {
  ok: boolean
  data?: any
  error?: string
  code?: number
  deliveryUnknown?: boolean
  trace?: Trace
}
export interface Bridge {
  call(request: Request): Promise<Reply>
  onTrace(callback: (trace: Trace) => void): () => void
  exportTrace(): Promise<boolean>
  sessionInfo(): Promise<{ persistent: boolean; reason: string; version: string }>
  copy(text: string): Promise<void>
  openProject(link: ProjectLink): Promise<void>
  openMessageLink(url: string): Promise<void>
  sendMedia(request: MediaRequest): Promise<MediaReply>
  saveStickerImage(request: StickerImageRequest): Promise<MediaReply>
  cancelMedia(requestId: string): Promise<void>
  onMediaProgress(callback: (progress: MediaProgress) => void): () => void
  requestMicrophone(): Promise<void>
  updateState(): Promise<UpdateState>
  updateAction(action: 'check' | 'download' | 'install'): Promise<UpdateState>
  onUpdate(callback: (state: UpdateState) => void): () => void
  windowAction(action: WindowAction): Promise<void>
  onNavigate(callback: (direction: NavigationDirection) => void): () => void
  desktopInfo(): Promise<DesktopInfo>
  setFullScreen(value: boolean | 'toggle'): Promise<DesktopInfo>
  updatePreferences(value: PreferencesUpdate): Promise<DesktopInfo>
  preparePlayerBackground(bytes: Uint8Array): Promise<PreparedPlayerBackground>
  updateMedia(value: DesktopMediaState): Promise<void>
  quit(): Promise<void>
  onDesktopInfo(callback: (info: DesktopInfo) => void): () => void
  onPlayerCommand(callback: (command: PlayerCommand) => void): () => void
  onLifecycle(callback: (event: 'suspend' | 'resume') => void): () => void
  privateNotifications(cursor?: number, session?: string): Promise<AccountNotifications>
  onPrivateNotifications(callback: (batch: AccountNotifications) => void): () => void
  onRoomMembers(callback: (update: LtMemberUpdate) => void): () => void
  matchOpen(id: string): Promise<void>
  matchPoll(id: string): Promise<MiniNotice[]>
  matchClose(id?: string): Promise<void>
  joinImChatroom(chatroomId: string): Promise<void>
  leaveImChatroom(): Promise<void>
}
export type AccountNotifications = PrivateNotificationBatch & { accountUid: string }
export interface MusicianCredit {
  name: string
  id?: string
}
export interface Song {
  id: string
  name: string
  artist: string
  artists?: MusicianCredit[]
  composers?: MusicianCredit[]
  album: string
  albumId?: string
  cover: string
  duration: number
}
export interface Album {
  id: string
  name: string
  cover: string
  artist: string
  count: number
}
export interface MultiInvitation {
  roomId: string
  inviterUid: string
  isFLT: false
}
export interface Room {
  roomId: string
  tags?: string[]
  creatorUid?: string
  creatorName?: string
  inviterUid: string
  role: 'host' | 'guest' | 'unknown'
  chatRoomId?: string | null
  roomBizType?: number | string | null
}
export interface QueueSong {
  songId: string
  songBizId: string
  songRcmdUid: string
}
export interface RoomQueueEntry extends QueueSong {
  track: Song
  recommender: string
  selfRecommended: boolean
  uped: boolean
  upCount: number
  upCountKnown?: boolean
  liked: boolean
  likeCount: number
}
export interface RoomPlayback {
  song: QueueSong | null
  nextSongs: QueueSong[]
  version: number
  playedTime: number
  duration: number
  sampledAt: number
  forceSync: boolean
  waitSongCount: number
  likeCount?: number
}
export interface Member {
  uid: string
  nickname: string
  avatar: string
}
export interface RoomSnapshot {
  roomId: string
  tags?: string[]
  creatorUid?: string
  creatorName?: string
  playback: RoomPlayback | null
  members: Member[]
  membersKnown: boolean
  onlineCount: number | null
  chatRoomId: string | null
  roomBizType?: number | string | null
}
declare global {
  interface Window {
    together: Bridge
  }
}

export interface Playlist {
  id: string
  name: string
  cover: string
  count: number
  creatorId: string
  creator: string
  specialType: number
}
export interface Artist {
  id: string
  name: string
  cover: string
  aliases: string[]
}
export type SearchKind = 'songs' | 'playlists' | 'artists'

export type MessageFallback =
  | StaticMessageKey
  | {
      key: Extract<MessageKey, 'chat.sharedSong' | 'chat.sharedPlaylist' | 'chat.sharedAlbum'>
      name: string
    }

export interface ChatMessage {
  id: string
  roomId: string
  uid: string
  nickname: string
  avatar: string
  time: number
  text: string
  fallbackText?: MessageFallback
  previewOnlyText?: boolean
  kind: 'text' | 'notice' | 'image' | 'resource' | 'interaction'
  interactType?: number
  attachments?: MessageAttachment[]
  richText?: MessageTextPart[]
  emoji?: ChatEmoji
  delivery?: 'sending' | 'submitted' | 'failed' | 'uncertain'
  error?: string
  echoAfter?: number
}
export interface ChatPage {
  messages: ChatMessage[]
  more: boolean
  cursor: string | null
}

export interface Conversation {
  uid: string
  nickname: string
  avatar: string
  preview: string
  fallbackPreview?: MessageFallback
  time: number
  unread: number
  online?: boolean | null
}
export interface PrivateMessage {
  id: string
  senderId: string
  recipientId: string
  time: number
  text: string
  fallbackText?: MessageFallback
  previewOnlyText?: boolean
  invitations: MultiInvitation[]
  attachments?: MessageAttachment[]
  richText?: MessageTextPart[]
  delivery?: 'sending' | 'submitted' | 'failed' | 'uncertain'
  error?: string
  echoAfter?: number
}
export interface ChatEmoji {
  emojiId: string
  emojiGroupId: string
  emojiName: string
  emojiImgUrl: string
  width: number
  height: number
  format: string
}
export interface MessageTextPart {
  text: string
  emphasized: boolean
  url?: string
}
export interface MessageAttachment {
  kind: 'image' | 'audio' | 'video' | 'resource' | 'file'
  title: string
  /** Only labels generated by the app carry translation keys. */
  fallbackTitle?: StaticMessageKey
  fallbackSubtitle?: StaticMessageKey
  subtitle?: string
  url?: string
  cover?: string
  resourceType?: string
  resourceId?: string
  actionUrl?: string
  width?: number
  height?: number
  emoji?: ChatEmoji
}
export interface PrivatePage {
  messages: PrivateMessage[]
  more: boolean
  before: number | null
}
