import { Channel, invoke } from '@tauri-apps/api/core'

export interface Settings {
  name: string
  relays: boolean
  startAtLogin: boolean
  autoUpdate: boolean
  tray: boolean
  notifications: boolean
  power: 'balanced' | 'saver' | 'fast'
}

export interface Person {
  id: string
  name: string
  os: string
}
export interface Device extends Person {
  paired: boolean
  online: boolean
  lastSeen: number
}
export interface LinkRequest extends Person {
  check: string
}
export interface Member extends Person {
  state: string
  folder: string | null
}
export interface ServerFolder {
  folder: string | null
  available: number | null
  version: string
}
export interface Invitation {
  code: string
  expiresAt: number
}
export interface Offer {
  id: string
  owner: string
  name: string
  members: Device[]
}
export interface SkipSummary {
  skipped: number
  skippedSample: { path: string; reason: string; source: string | null }[]
}
export interface RuleMatch {
  source: string | null
  excluded: boolean
  pattern: string | null
  line: number | null
}
export interface Preview extends SkipSummary {
  path: string
  files: number
  folders: number
  bytes: number
  rules: string
}
export interface Transfer {
  peer: string
  path: string
  done: number
  total: number
  sending: boolean
  bytesPerSecond: number
}
export interface Workspace extends SkipSummary {
  id: string
  name: string
  path: string
  state: string
  owner: string
  paused: boolean
  revoked: boolean
  scanning: boolean
  scanChecked: number
  files: number
  bytes: number
  members: Member[]
  transfers: Transfer[]
  problem: string | null
  warning: string | null
  rules: string
  review: { peer: string; text: string } | null
  deletions: { count: number; sample: string[]; token: string } | null
  notifyPeer: string | null
}
export interface Activity {
  id: number
  at: number
  space: string | null
  kind: string
  message: string
}
export interface Snapshot {
  device: Device
  settings: Settings
  relaysActive: boolean
  devices: Device[]
  workspaces: Workspace[]
  invitations: Offer[]
  incoming: LinkRequest | null
  outgoing: LinkRequest | null
  activity: Activity[]
}

export type Action =
  | { type: 'settings'; settings: Settings }
  | { type: 'create'; name: string; path: string; peers: string[] }
  | { type: 'join'; id: string; path: string }
  | { type: 'setMembers'; id: string; peers: string[] }
  | { type: 'dismiss' | 'leave' | 'unlink' | 'rescan' | 'copyPath'; id: string }
  | { type: 'pause'; id: string; paused: boolean }
  | { type: 'rules'; id: string; text: string; original: string }
  | { type: 'approveDeletions'; id: string; token: string }
  | { type: 'resolveRules' | 'approve'; id: string; accept: boolean }
  | { type: 'folder'; id: string; recovery: boolean }
  | { type: 'watch'; id: string; peer: string | null }
  | { type: 'cancelLink'; check: string }
  | { type: 'cancelInvite' | 'clearActivity' }

export const api = {
  updateStatus: () => invoke<string>('update_status'),
  updateGuard: (busy: boolean) => invoke<void>('update_guard', { busy }),
  startupWarning: () => invoke<string | null>('startup_warning'),
  snapshot: () => invoke<Snapshot>('snapshot'),
  action: (action: Action) => invoke<string | null>('action', { action }),
  invitation: () => invoke<Invitation>('invitation'),
  link: (code: string) => invoke<void>('link', { code }),
  serverFolder: (peer: string, id: string, create: string | null = null) =>
    invoke<ServerFolder>('server_folder', { peer, id, create }),
  choose: () => invoke<string | null>('pick_folder'),
  preview: (path: string, report: (checked: number) => void) => {
    const progress = new Channel<number>(report)
    return {
      result: invoke<Preview>('preview_folder', { path, progress }),
      stop: () => invoke<void>('stop_preview', { id: progress.id }),
    }
  },
  testRules: (id: string, text: string, path: string) => invoke<RuleMatch>('test_rules', { id, text, path }),
  copy: (code: string) => invoke<void>('copy_code', { code }),
  restart: () => invoke<void>('restart'),
}

export function size(bytes: number) {
  if (bytes < 1024) return bytes + ' B'
  const i = Math.min(4, Math.floor(Math.log(bytes) / Math.log(1024)))
  return (
    (bytes / Math.pow(1024, i)).toLocaleString(undefined, { maximumFractionDigits: 1 }) +
    ' ' +
    ['B', 'KB', 'MB', 'GB', 'TB'][i]
  )
}
export const platform = (os: string) =>
  ({ windows: 'Windows', macos: 'macOS', linux: 'Linux', server: 'Server' })[os] ?? os
export const quantity = (n: number, noun: string) => n.toLocaleString() + ' ' + noun + (n === 1 ? '' : 's')
export function time(at: number) {
  if (!at) return 'No connection yet'
  const d = new Date(at * 1000)
  return (
    d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' }) +
    ' · ' +
    d.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })
  )
}
